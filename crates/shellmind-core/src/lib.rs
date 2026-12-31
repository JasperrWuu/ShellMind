//! Each session owns one transport at a time. The directory never waits for I/O.
pub mod config;
mod remote;
use config::{Config, Repository, Store};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc as queue, watch};
use tokio::time::{Instant as Deadline, sleep_until};

pub type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
    Automation(Vec<u8>, Arc<AtomicBool>),
    Size(PtySize),
    Ack(u32),
}
struct Handle {
    phase: Arc<AtomicU8>,
    attempt: u32,
    tx: queue::Sender<Action>,
    stop: watch::Sender<bool>,
    done: Arc<AtomicBool>,
    next: u32,
}
struct Worker {
    rx: queue::Receiver<Action>,
    stop: watch::Receiver<bool>,
    phase: Arc<AtomicU8>,
    done: Arc<AtomicBool>,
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
    fn reserve(&self, t: Target) -> Result<Worker> {
        let mut map = self.0.lock().unwrap();
        if let Some(h) = map.get(&t.session) {
            if !h.done.load(Ordering::Acquire) || h.attempt.checked_add(1) != Some(t.attempt) {
                return Err("会话仍在运行或请求已过期".into());
            }
        } else if t.attempt != 1 || map.len() >= 32 {
            return Err("会话不可用或已达标签上限".into());
        }
        let (tx, rx) = queue::channel(64);
        let (stop, cancel) = watch::channel(false);
        let done = Arc::new(AtomicBool::new(false));
        let phase = Arc::new(AtomicU8::new(STARTING));
        map.insert(
            t.session,
            Handle {
                phase: phase.clone(),
                attempt: t.attempt,
                tx,
                stop,
                done: done.clone(),
                next: 1,
            },
        );
        Ok(Worker {
            rx,
            stop: cancel,
            phase,
            done,
        })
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
        store: impl Into<Repository>,
        emit: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<()> {
        config.validate()?;
        let initial = size(cols, rows)?;
        let store = store.into();
        let Worker {
            rx,
            stop,
            phase,
            done,
        } = self.reserve(t)?;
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
                h.attempt == t.attempt && !*h.stop.borrow() && !h.done.load(Ordering::Acquire)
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
        let permit = h.tx.try_reserve().map_err(|_| "终端繁忙或已关闭")?;
        // The worker can emit Ready immediately after receiving the answer.
        // Change phase before publishing it, never after.
        if answering {
            h.phase.store(STARTING, Ordering::Release)
        }
        permit.send(action);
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
    // Automation shares the transport queue but never consumes a keyboard sequence.
    pub fn automation(&self, t: Target, bytes: Vec<u8>, valid: Arc<AtomicBool>) -> Result<()> {
        if bytes.len() > 32768 || !valid.load(Ordering::Acquire) {
            return Err("操作已撤销或输入过长".into());
        }
        self.send(t, Action::Automation(bytes, valid), None)
    }
    pub fn resize(&self, t: Target, cols: u16, rows: u16) -> Result<()> {
        self.send(t, Action::Size(size(cols, rows)?), None)
    }
    pub fn ack(&self, t: Target, n: u32) -> Result<()> {
        self.send(t, Action::Ack(n), None)
    }
    pub fn stop(&self, t: Target, remove: bool) -> Result<()> {
        self.stop_before(t, remove, Instant::now() + Duration::from_secs(5))
    }
    fn stop_before(&self, t: Target, remove: bool, deadline: Instant) -> Result<()> {
        let done = {
            let map = self.0.lock().unwrap();
            let h = map
                .get(&t.session)
                .filter(|h| h.attempt == t.attempt)
                .ok_or("会话已过期")?;
            h.stop.send_replace(true);
            h.done.clone()
        };
        while !done.load(Ordering::Acquire) {
            if Instant::now() >= deadline {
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
        // Signal every tab first and share a single cleanup budget across tabs.
        let deadline = Instant::now() + Duration::from_secs(5);
        let targets: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(&session, h)| {
                h.stop.send_replace(true);
                Target {
                    session,
                    attempt: h.attempt,
                }
            })
            .collect();
        for t in targets {
            let _ = self.stop_before(t, true, deadline);
        }
    }
}

// Limit the amount of unpainted output and wait for the final ACK on EOF.
// The timeout starts on the first outstanding frame, never during idle time.
struct OutputWindow {
    sent: u32,
    acked: u32,
    deadline: Deadline,
}
impl OutputWindow {
    const LIMIT: Duration = Duration::from_secs(10);
    fn new() -> Self {
        Self {
            sent: 0,
            acked: 0,
            deadline: Deadline::now(),
        }
    }
    fn pending(&self) -> bool {
        self.sent > self.acked
    }
    fn can_read(&self) -> bool {
        self.sent - self.acked < 16
    }
    fn send(&mut self, data: Vec<u8>, emit: &dyn Fn(Event) -> bool) -> Result<()> {
        if !self.pending() {
            self.deadline = Deadline::now() + Self::LIMIT;
        }
        self.sent += 1;
        if !emit(Event::Bytes(self.sent, data)) {
            return Err("终端视图已关闭".into());
        }
        Ok(())
    }
    fn ack(&mut self, n: u32) {
        if n > self.acked && n <= self.sent {
            self.acked = n;
            self.deadline = Deadline::now() + Self::LIMIT;
        }
    }
}

fn shell_program(is_cmd: bool) -> Result<std::path::PathBuf> {
    use std::{env, path::PathBuf};
    let windows = PathBuf::from(env::var_os("SystemRoot").ok_or("无法找到 Windows")?);
    if is_cmd {
        return Ok(windows.join(r"System32\cmd.exe"));
    }
    // Resolve before changing the working directory. Never launch pwsh.exe
    // just because a saved starting directory contains a file by that name.
    let standard = env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"PowerShell\7"));
    let path = env::var_os("PATH").unwrap_or_default();
    Ok(standard
        .into_iter()
        .chain(env::split_paths(&path))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("pwsh.exe"))
        .find(|exe| exe.is_file())
        .unwrap_or_else(|| windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")))
}

// Reader and writer must stay independent even while ClosePseudoConsole blocks.
fn run(
    initial: PtySize,
    cwd: Option<String>,
    is_cmd: bool,
    mut rx: queue::Receiver<Action>,
    mut stop: watch::Receiver<bool>,
    emit: &impl Fn(Event) -> bool,
) -> Result<()> {
    let mut cmd = CommandBuilder::new(shell_program(is_cmd)?);
    if is_cmd {
        cmd.arg("/d");
    } else {
        cmd.args([
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-Command",
            include_str!("powershell.ps1"),
        ]);
    }
    let dir = cwd
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok())
        .ok_or("找不到主目录")?;
    if !std::path::Path::new(&dir).is_dir() {
        return Err("起始目录不存在".into());
    }
    cmd.cwd(dir);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|_| "无法启动本地终端任务")?;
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
    let (out, mut output) = queue::channel(8);
    let read = thread::spawn(move || {
        let mut buf = [0; 32768];
        let mut draining = false;
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            if !draining && out.blocking_send(buf[..n].to_vec()).is_err() {
                draining = true
            }
        }
    });
    let (tx, input) = mpsc::sync_channel::<(Vec<u8>, Option<Arc<AtomicBool>>)>(32);
    let cancelled = stop.clone();
    let write = thread::spawn(move || {
        while let Ok((data, valid)) = input.recv() {
            if *cancelled.borrow() {
                break;
            }
            if valid.is_some_and(|v| !v.load(Ordering::Acquire)) {
                continue;
            }
            if writer.write_all(&data).is_err() {
                break;
            }
        }
    });
    let mut master = Some(pair.master);
    let mut closer = None;
    let result = rt.block_on(async {
        if *stop.borrow() {
            return Ok(());
        }
        if !emit(Event::Ready) {
            return Ok(());
        }
        let mut window = OutputWindow::new();
        let mut eof = false;
        // ConPTY can leave the reader open until the master closes. Only child
        // exit needs a timer. Bytes, commands and cancellation wake us directly.
        let mut check = tokio::time::interval(Duration::from_millis(100));
        check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        while !eof || window.pending() {
            tokio::select! {
                _ = stop.changed() => break,
                _ = check.tick(), if master.is_some() => {
                    if child.try_wait().map_err(|_| "无法查询进程")?.is_some() {
                        // Close can generate a final frame. Keep the reader alive.
                        let p = master.take().unwrap();
                        closer = Some(thread::spawn(move || drop(p)));
                    }
                }
                _ = sleep_until(window.deadline), if window.pending() => {
                    return Err("终端未响应，输出可能不完整".into());
                }
                data = output.recv(), if !eof && window.can_read() => match data {
                    Some(data) => window.send(data, emit)?,
                    None => eof = true,
                },
                action = rx.recv() => match action {
                    Some(Action::Ack(n)) => window.ack(n),
                    Some(Action::Input(bytes)) if !eof => {
                        tx.try_send((bytes,None)).map_err(|_| "输入繁忙，写入结果未知")?
                    }
                    Some(Action::Automation(bytes,valid)) if !eof => {
                        tx.try_send((bytes,Some(valid))).map_err(|_| "输入繁忙，写入结果未知")?
                    }
                    Some(Action::Size(s)) => {
                        if let Some(p) = &master {
                            p.resize(s).map_err(|_| "调整终端尺寸失败")?
                        }
                    }
                    None => break,
                    _ => {}
                }
            }
        }
        Ok(())
    });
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
    fn cumulative_ack_releases_only_outstanding_output() {
        let mut window = OutputWindow::new();
        for _ in 0..16 {
            window.send(vec![42], &|_| true).unwrap();
        }
        assert!(!window.can_read());
        let deadline = window.deadline;
        window.ack(17);
        assert!(!window.can_read());
        assert_eq!(window.deadline, deadline);
        window.ack(12);
        assert!(window.can_read() && window.pending());
        let deadline = window.deadline;
        window.ack(11);
        window.ack(12);
        assert_eq!(window.acked, 12);
        assert_eq!(window.deadline, deadline);
        window.ack(16);
        assert!(!window.pending());
    }

    #[test]
    fn trust_reply_is_accepted_once_and_does_not_revert_ready_state() {
        let sessions = Sessions::default();
        let t = Target {
            session: 2,
            attempt: 1,
        };
        let Worker { mut rx, phase, .. } = sessions.reserve(t).unwrap();
        phase.store(TRUST, Ordering::Release);
        sessions.answer(t, true).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Action::Answer(true))));
        assert!(sessions.answer(t, true).is_err());
        assert!(sessions.input(t, 1, vec![42]).is_err());
        phase.store(ONLINE, Ordering::Release);
        sessions.input(t, 1, vec![42]).unwrap();
    }
    #[test]
    fn mock_transport_orders_input_and_rejects_stale_messages() {
        let sessions = Sessions::default();
        let t = Target {
            session: 3,
            attempt: 1,
        };
        let Worker { mut rx, done, .. } = sessions.reserve(t).unwrap();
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
        sessions.0.lock().unwrap()[&t.session]
            .stop
            .send_replace(true);
        assert!(sessions.input(t, 3, vec![3]).is_err());
        done.store(true, Ordering::Release);
        let newer = Target { attempt: 2, ..t };
        let _worker = sessions.reserve(newer).unwrap();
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
            let Worker { done, .. } = sessions.reserve(target).unwrap();
            done.store(true, Ordering::Release);
            sessions.stop(target, true).unwrap();
        }
        assert!(sessions.0.lock().unwrap().is_empty());
    }
}
