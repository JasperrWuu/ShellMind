//! Each session owns one transport at a time. The directory never waits for I/O.
pub mod config;
mod remote;
use config::{Config, Store};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub session: u32,
    pub attempt: u32,
}
pub enum Event {
    Trust(String, String),
    Ready,
    Bytes(u32, Vec<u8>),
    End(Option<String>),
}
enum Action {
    Answer(bool),
    Input(Vec<u8>),
    Size(PtySize),
    Ack(u32),
}
struct Handle {
    phase: Arc<AtomicU8>,
    attempt: u32,
    tx: SyncSender<Action>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    next: u32,
}
const STARTING: u8 = 0;
const TRUST: u8 = 1;
const ONLINE: u8 = 2;
#[derive(Default)]
pub struct Sessions(Mutex<HashMap<u32, Handle>>);
fn size(cols: u16, rows: u16) -> Result<PtySize> {
    if !(2..=1000).contains(&cols) || !(1..=500).contains(&rows) {
        return Err("终端尺寸无效".into());
    }
    Ok(PtySize {
        cols,
        rows,
        ..Default::default()
    })
}
impl Sessions {
    fn reserve(
        &self,
        t: Target,
    ) -> Result<(mpsc::Receiver<Action>, Arc<AtomicBool>, Arc<AtomicBool>)> {
        let mut map = self.0.lock().unwrap();
        if let Some(h) = map.get(&t.session) {
            if !h.done.load(Ordering::Acquire) || h.attempt.checked_add(1) != Some(t.attempt) {
                return Err("会话仍在运行或请求已过期".into());
            }
        } else if t.attempt != 1 || map.len() >= 32 {
            return Err("会话不可用或已达标签上限".into());
        }
        let (tx, rx) = mpsc::sync_channel(64);
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        map.insert(
            t.session,
            Handle {
                phase: Arc::new(AtomicU8::new(STARTING)),
                attempt: t.attempt,
                tx,
                stop: stop.clone(),
                done: done.clone(),
                next: 1,
            },
        );
        Ok((rx, stop, done))
    }
    pub fn open(
        &self,
        t: Target,
        cols: u16,
        rows: u16,
        cwd: Option<String>,
        emit: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<()> {
        self.connect(
            t,
            (cols, rows),
            Config::Terminal {
                shell: "PowerShell".into(),
                cwd: cwd.unwrap_or_default(),
            },
            String::new(),
            Store(Default::default()),
            emit,
        )
    }
    pub fn answer(&self, t: Target, accept: bool) -> Result<()> {
        self.send(t, Action::Answer(accept), None)
    }
    pub fn connect(
        &self,
        t: Target,
        (cols, rows): (u16, u16),
        config: Config,
        secret: String,
        store: Store,
        emit: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<()> {
        config.validate()?;
        let initial = size(cols, rows)?;
        let (rx, stop, done) = self.reserve(t)?;
        let phase = self.0.lock().unwrap()[&t.session].phase.clone();
        thread::spawn(move || {
            let emit = Arc::new(move |event: Event| {
                match event {
                    Event::Ready => phase.store(ONLINE, Ordering::Release),
                    Event::Trust(..) => phase.store(TRUST, Ordering::Release),
                    _ => {}
                }
                emit(event)
            });
            let err = match config {
                Config::Terminal { shell, cwd } => {
                    run(initial, Some(cwd), shell == "cmd", rx, stop, &*emit)
                }
                other => remote::run(initial, other, secret, store, rx, stop, emit.clone()),
            }
            .err();
            done.store(true, Ordering::Release);
            emit(Event::End(err));
        });
        Ok(())
    }
    fn send(&self, t: Target, action: Action, seq: Option<u32>) -> Result<()> {
        let mut map = self.0.lock().unwrap();
        let h = map
            .get_mut(&t.session)
            .filter(|h| {
                h.attempt == t.attempt
                    && !h.stop.load(Ordering::Acquire)
                    && !h.done.load(Ordering::Acquire)
            })
            .ok_or("连接已结束")?;
        let answering = matches!(action, Action::Answer(_));
        if h.phase.load(Ordering::Acquire) != if answering { TRUST } else { ONLINE } {
            return Err("当前连接状态不允许此操作".into());
        }
        if let Some(n) = seq {
            if n < h.next {
                return Ok(());
            }
            if n != h.next {
                return Err("输入序号不连续".into());
            }
        }
        h.tx.try_send(action).map_err(|_| "终端繁忙或已关闭")?;
        if answering {
            h.phase.store(STARTING, Ordering::Release)
        }
        if seq.is_some() {
            h.next += 1
        }
        Ok(())
    }
    pub fn input(&self, t: Target, n: u32, bytes: Vec<u8>) -> Result<()> {
        if bytes.len() > 32768 {
            return Err("单次输入超过 32 KiB".into());
        }
        self.send(t, Action::Input(bytes), Some(n))
    }
    pub fn resize(&self, t: Target, cols: u16, rows: u16) -> Result<()> {
        self.send(t, Action::Size(size(cols, rows)?), None)
    }
    pub fn ack(&self, t: Target, n: u32) -> Result<()> {
        self.send(t, Action::Ack(n), None)
    }
    pub fn stop(&self, t: Target, remove: bool) -> Result<()> {
        let done = {
            let map = self.0.lock().unwrap();
            let h = map
                .get(&t.session)
                .filter(|h| h.attempt == t.attempt)
                .ok_or("会话已过期")?;
            h.stop.store(true, Ordering::Release);
            h.done.clone()
        };
        let start = Instant::now();
        while !done.load(Ordering::Acquire) {
            if start.elapsed() > Duration::from_secs(5) {
                return Err("仍在清理会话，请稍后再试".into());
            }
            thread::sleep(Duration::from_millis(10))
        }
        if remove {
            let mut map = self.0.lock().unwrap();
            if map.get(&t.session).is_some_and(|h| h.attempt == t.attempt) {
                map.remove(&t.session);
            }
        }
        Ok(())
    }
    pub fn shutdown(&self) {
        let targets: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(&session, h)| {
                h.stop.store(true, Ordering::Release);
                Target {
                    session,
                    attempt: h.attempt,
                }
            })
            .collect();
        for t in targets {
            let _ = self.stop(t, true);
        }
    }
}

// Reader and writer must stay independent even while ClosePseudoConsole blocks.
fn run(
    initial: PtySize,
    cwd: Option<String>,
    is_cmd: bool,
    rx: mpsc::Receiver<Action>,
    stop: Arc<AtomicBool>,
    emit: &impl Fn(Event) -> bool,
) -> Result<()> {
    let mut cmd = CommandBuilder::new(
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法找到 Windows")?).join(
            if is_cmd {
                r"System32\cmd.exe"
            } else {
                r"System32\WindowsPowerShell\v1.0\powershell.exe"
            },
        ),
    );
    if is_cmd {
        cmd.arg("/d");
    } else {
        cmd.args(["-NoLogo", "-NoProfile"]);
    }
    let dir = cwd
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok())
        .ok_or("找不到主目录")?;
    if !std::path::Path::new(&dir).is_dir() {
        return Err("起始目录不存在".into());
    }
    cmd.cwd(dir);
    let pair = native_pty_system()
        .openpty(initial)
        .map_err(|_| "无法创建 Windows 伪控制台")?;
    let mut reader = pair.master.try_clone_reader().map_err(|_| "无法打开输出")?;
    let mut writer = pair.master.take_writer().map_err(|_| "无法打开输入")?;
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|_| "无法启动本地终端")?;
    drop(pair.slave);
    let (out, output) = mpsc::sync_channel(8);
    let read = thread::spawn(move || {
        let mut buf = [0; 32768];
        let mut draining = false;
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            if !draining && out.send(buf[..n].to_vec()).is_err() {
                draining = true
            }
        }
    });
    let (tx, input) = mpsc::sync_channel::<Vec<u8>>(32);
    let cancelled = stop.clone();
    let write = thread::spawn(move || {
        while let Ok(data) = input.recv() {
            if cancelled.load(Ordering::Acquire) || writer.write_all(&data).is_err() {
                break;
            }
        }
    });
    let mut master = Some(pair.master);
    let mut closer = None;
    let result = (|| {
        if stop.load(Ordering::Acquire) || !emit(Event::Ready) {
            return Ok(());
        }
        let (mut sent, mut acked) = (0, 0);
        let mut progress = Instant::now();
        let mut eof = false;
        while !stop.load(Ordering::Acquire) {
            if master.is_some() && child.try_wait().map_err(|_| "无法查询进程")?.is_some() {
                // Close can generate a final frame. Keep consuming the reader concurrently.
                let p = master.take().unwrap();
                closer = Some(thread::spawn(move || drop(p)));
            }
            if sent > acked && progress.elapsed() > Duration::from_secs(10) {
                return Err("终端未响应，输出可能不完整".to_string());
            }
            if eof && sent == acked {
                break;
            }
            let mut busy = false;
            if !eof && sent - acked < 16 {
                match output.try_recv() {
                    Ok(data) => {
                        if sent == acked {
                            progress = Instant::now()
                        }
                        sent += 1;
                        if !emit(Event::Bytes(sent, data)) {
                            return Err("终端视图已关闭".into());
                        }
                        busy = true
                    }
                    Err(mpsc::TryRecvError::Disconnected) => eof = true,
                    _ => {}
                }
            }
            match rx.recv_timeout(if busy {
                Duration::ZERO
            } else {
                Duration::from_millis(3)
            }) {
                Ok(Action::Ack(n)) if n > acked && n <= sent => {
                    acked = n;
                    progress = Instant::now()
                }
                Ok(Action::Input(bytes)) => {
                    tx.try_send(bytes).map_err(|_| "输入繁忙，写入结果未知")?
                }
                Ok(Action::Size(s)) => {
                    if let Some(p) = &master {
                        p.resize(s).map_err(|_| "调整终端尺寸失败")?
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        Ok(())
    })();
    stop.store(true, Ordering::Release);
    drop(output);
    drop(tx);
    let _ = child.kill();
    drop(master);
    let _ = child.wait();
    let _ = read.join();
    if let Some(closer) = closer {
        let _ = closer.join();
    }
    let _ = write.join();
    result
}
pub fn ports() -> Result<Vec<String>> {
    tokio_serial::available_ports()
        .map(|v| v.into_iter().map(|p| p.port_name).collect())
        .map_err(|_| "无法枚举串口".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mock_transport_orders_input_and_rejects_stale_messages() {
        let sessions = Sessions::default();
        let t = Target {
            session: 3,
            attempt: 1,
        };
        let (rx, stop, done) = sessions.reserve(t).unwrap();
        assert!(sessions.answer(t, true).is_err());
        assert!(sessions.input(t, 1, vec![1]).is_err());
        sessions.0.lock().unwrap()[&t.session]
            .phase
            .store(ONLINE, Ordering::Release);
        assert!(sessions.reserve(t).is_err());
        assert!(sessions.input(t, 2, vec![2]).is_err());
        for n in [1, 1, 2] {
            sessions.input(t, n, vec![n as u8]).unwrap();
        }
        for n in [1, 2] {
            assert!(matches!(rx.try_recv(),Ok(Action::Input(b)) if b==[n]));
        }
        assert!(rx.try_recv().is_err());
        stop.store(true, Ordering::Release);
        assert!(sessions.input(t, 3, vec![3]).is_err());
        done.store(true, Ordering::Release);
        let newer = Target { attempt: 2, ..t };
        let (_rx, _, _) = sessions.reserve(newer).unwrap();
        assert!(sessions.ack(t, 5).is_err());
        assert!(sessions.resize(t, 80, 30).is_err());
        assert!(sessions.stop(t, true).is_err());
    }
    #[test]
    fn repeated_mock_cleanup() {
        let sessions = Sessions::default();
        for session in 1..=100 {
            let target = Target {
                session,
                attempt: 1,
            };
            let (_rx, _, done) = sessions.reserve(target).unwrap();
            done.store(true, Ordering::Release);
            sessions.stop(target, true).unwrap();
        }
        assert!(sessions.0.lock().unwrap().is_empty());
    }
}
