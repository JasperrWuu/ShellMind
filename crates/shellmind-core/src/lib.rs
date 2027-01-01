//! Each session owns one transport at a time. The directory never waits for I/O.
pub mod config;
mod remote;
use config::{Config, Repository, Store};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc as queue, watch};
use tokio::time::{Instant as Deadline, sleep_until};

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
}
struct Handle {
    phase: Arc<AtomicU8>,
    attempt: u32,
    tx: queue::Sender<Action>,
    stop: watch::Sender<bool>,
    done: Arc<AtomicBool>,
    next: u32,
    ack: watch::Sender<u32>,
    sent: Arc<AtomicU32>,
    finished: Arc<Completion>,
}
struct Worker {
    rx: queue::Receiver<Action>,
    flow: Flow,
    done: Arc<AtomicBool>,
    sent: Arc<AtomicU32>,
    finished: Arc<Completion>,
}
struct Flow {
    stop: watch::Receiver<bool>,
    phase: Arc<AtomicU8>,
    ack: watch::Receiver<u32>,
}
impl Flow {
    fn drain(&self) {
        self.phase.store(DRAINING, Ordering::Release)
    }
    fn check_progress(&mut self, window: &mut OutputWindow) -> Result<()> {
        // An ACK can arrive while a transport write is pending. Consume it
        // before deciding that the view stopped making progress.
        window.ack(*self.ack.borrow_and_update());
        if window.pending() && Deadline::now() >= window.deadline {
            return Err("终端未响应，输出可能不完整".into());
        }
        Ok(())
    }
}
#[derive(Default)]
struct Completion {
    finished: Mutex<bool>,
    wake: Condvar,
}
impl Completion {
    fn signal(&self) {
        *self.finished.lock().unwrap() = true;
        self.wake.notify_all();
    }
    fn wait(&self, deadline: Instant) -> Result<()> {
        let (finished, _) = self
            .wake
            .wait_timeout_while(
                self.finished.lock().unwrap(),
                deadline.saturating_duration_since(Instant::now()),
                |finished| !*finished,
            )
            .unwrap();
        if !*finished {
            return Err("仍在清理会话，请稍后再试".into());
        }
        Ok(())
    }
}
const DRAINING: u8 = 3;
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
        let (ack, parsed) = watch::channel(0);
        let sent = Arc::new(AtomicU32::new(0));
        let finished = Arc::new(Completion::default());
        map.insert(
            t.session,
            Handle {
                phase: phase.clone(),
                attempt: t.attempt,
                tx,
                stop,
                done: done.clone(),
                next: 1,
                ack,
                sent: sent.clone(),
                finished: finished.clone(),
            },
        );
        Ok(Worker {
            rx,
            flow: Flow {
                stop: cancel,
                phase,
                ack: parsed,
            },
            done,
            sent,
            finished,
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
        self.connect_with_login(
            t,
            (cols, rows),
            config,
            (Some(secret), None),
            store.into(),
            emit,
        )
    }
    pub fn connect_with_login(
        &self,
        t: Target,
        (cols, rows): (u16, u16),
        config: Config,
        login: (Option<String>, Option<config::SavedLogin>),
        store: Repository,
        emit: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<()> {
        config.validate()?;
        let initial = size(cols, rows)?;
        let Worker {
            rx,
            flow,
            done,
            sent,
            finished,
        } = self.reserve(t)?;
        let phase = flow.phase.clone();
        let cancelled = flow.stop.clone();
        let emit = Arc::new(move |event: Event| {
            if *cancelled.borrow() && !matches!(event, Event::End(_)) {
                return false;
            }
            match &event {
                Event::Ready => phase.store(ONLINE, Ordering::Release),
                Event::Trust(..) => phase.store(TRUST, Ordering::Release),
                Event::Bytes(n, _) => sent.store(*n, Ordering::Release),
                _ => {}
            }
            emit(event)
        });
        let worker_emit = emit.clone();
        let worker_done = done.clone();
        let completion = finished.clone();
        let result = thread::Builder::new().spawn(move || {
            let work = || -> Result<()> {
                if *flow.stop.borrow() {
                    return Ok(());
                }
                let secret = match login {
                    (Some(s), _) => s,
                    (None, None) => String::new(),
                    (None, saved) => store.with_store(|s| s.login_secret(&config, None, saved))?,
                };
                if *flow.stop.borrow() {
                    return Ok(());
                }
                match config {
                    Config::Terminal { shell, cwd } => {
                        run(initial, Some(cwd), shell == "cmd", rx, flow, &*worker_emit)
                    }
                    other => {
                        remote::run(initial, other, secret, store, rx, flow, worker_emit.clone())
                    }
                }
            };
            let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err("会话任务异常结束".into()))
                .err();
            // The old target can no longer write. A close additionally waits
            // until the terminal event and its log flush have completed.
            worker_done.store(true, Ordering::Release);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                worker_emit(Event::End(err))
            }));
            completion.signal();
        });
        if result.is_err() {
            done.store(true, Ordering::Release);
            emit(Event::End(Some("无法启动会话任务".into())));
            finished.signal();
        }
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
    pub fn resize(&self, t: Target, cols: u16, rows: u16) -> Result<()> {
        self.send(t, Action::Size(size(cols, rows)?), None)
    }
    pub fn ack(&self, t: Target, n: u32) -> Result<()> {
        let map = self.0.lock().unwrap();
        let h = map
            .get(&t.session)
            .filter(|h| {
                h.attempt == t.attempt
                    && !*h.stop.borrow()
                    && !h.done.load(Ordering::Acquire)
                    && matches!(h.phase.load(Ordering::Acquire), ONLINE | DRAINING)
            })
            .ok_or("连接已结束")?;
        if n <= h.sent.load(Ordering::Acquire) {
            h.ack.send_if_modified(|last| {
                if n > *last {
                    *last = n;
                    true
                } else {
                    false
                }
            });
        }
        Ok(())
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
            h.finished.clone()
        };
        done.wait(deadline)?;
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
    mut flow: Flow,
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
    if *flow.stop.borrow() {
        return Ok(());
    }
    let pair = native_pty_system()
        .openpty(initial)
        .map_err(|_| "无法创建 Windows 伪控制台")?;
    let mut reader = pair.master.try_clone_reader().map_err(|_| "无法打开输出")?;
    let mut writer = pair.master.take_writer().map_err(|_| "无法打开输入")?;
    if *flow.stop.borrow() {
        return Ok(());
    }
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|_| "无法启动本地终端")?;
    drop(pair.slave);
    let (out, mut output) = queue::channel(8);
    let read = thread::spawn(move || -> Result<()> {
        let mut buf = [0; 32768];
        let mut draining = false;
        loop {
            use std::io::ErrorKind;
            let n = match reader.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::BrokenPipe => return Ok(()),
                Err(_) => return Err("终端读取失败，输出可能不完整".into()),
            };
            if !draining && out.blocking_send(buf[..n].to_vec()).is_err() {
                draining = true
            }
        }
    });
    let (tx, input) = mpsc::sync_channel::<Vec<u8>>(32);
    let cancelled = flow.stop.clone();
    let (failed, mut write_failure) = tokio::sync::oneshot::channel();
    let write = thread::spawn(move || {
        while let Ok(data) = input.recv() {
            if *cancelled.borrow() {
                break;
            }
            if writer.write_all(&data).is_err() {
                let _ = failed.send(());
                break;
            }
        }
    });
    let mut master = Some(pair.master);
    let mut closer = None;
    let result:Result<()> = rt.block_on(async {
        if *flow.stop.borrow() {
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
                _ = flow.stop.changed() => break,
                _ = &mut write_failure => {
                    if *flow.stop.borrow() { break }
                    return Err("终端写入中断，执行结果未知".into());
                },
                _ = check.tick(), if master.is_some() => {
                    if child.try_wait().map_err(|_| "无法查询进程")?.is_some() {
                        // Close can generate a final frame. Keep the reader alive.
                        flow.drain();
                        let p = master.take().unwrap();
                        closer = Some(thread::spawn(move || drop(p)));
                    }
                }
                _ = sleep_until(window.deadline), if window.pending() => flow.check_progress(&mut window)?,
                _ = flow.ack.changed(), if window.pending() => window.ack(*flow.ack.borrow_and_update()),
                data = output.recv(), if !eof && window.can_read() => match data {
                    Some(data) => window.send(data, emit)?,
                    None => {flow.drain();eof=true;},
                },
                action = rx.recv() => match action {
                    Some(Action::Input(bytes)) if !eof => {
                        tx.try_send(bytes).map_err(|_| "输入繁忙，写入结果未知")?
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
    // Always reap all three threads before returning the first error.
    let drained = read
        .join()
        .unwrap_or_else(|_| Err("终端读取任务异常结束".into()));
    let closed = closer.map(thread::JoinHandle::join).transpose();
    let written = write.join();
    result?;
    drained?;
    closed.map_err(|_| "终端清理任务异常结束")?;
    written.map_err(|_| "终端写入任务异常结束".into())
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
        let Worker { mut rx, flow, .. } = sessions.reserve(t).unwrap();
        let phase = flow.phase;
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
    fn ack_is_independent_of_input_pressure_and_drain_rejects_writes() {
        let sessions = Sessions::default();
        let t = Target {
            session: 1,
            attempt: 1,
        };
        let mut worker = sessions.reserve(t).unwrap();
        worker.flow.phase.store(ONLINE, Ordering::Release);
        worker.sent.store(3, Ordering::Release);
        for n in 1..=64 {
            sessions.input(t, n, vec![1]).unwrap();
        }
        for seq in [1, 3, 4, 2] {
            sessions.ack(t, seq).unwrap();
        }
        let mut window = OutputWindow::new();
        window.sent = 3;
        worker.flow.check_progress(&mut window).unwrap();
        assert!(!window.pending());
        worker.flow.drain();
        worker.rx.try_recv().unwrap();
        assert!(sessions.input(t, 65, vec![1]).is_err());
        assert!(sessions.resize(t, 80, 24).is_err());
        sessions.ack(t, 3).unwrap();
    }
    #[test]
    fn stop_waits_for_end_callback_without_holding_the_directory_lock() {
        let sessions = Arc::new(Sessions::default());
        let t = Target {
            session: 1,
            attempt: 1,
        };
        let (end, received) = mpsc::channel();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let proceed = barrier.clone();
        sessions
            .connect(
                t,
                (80, 24),
                Config::Terminal {
                    shell: "cmd".into(),
                    cwd: "?:invalid".into(),
                },
                String::new(),
                Store(Default::default()),
                move |event| {
                    if matches!(event, Event::End(_)) {
                        end.send(()).unwrap();
                        proceed.wait();
                    }
                    true
                },
            )
            .unwrap();
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(sessions.stop_before(t, true, Instant::now()).is_err());
        assert!(sessions.input(t, 1, vec![1]).is_err());
        barrier.wait();
        sessions.stop(t, true).unwrap();
        assert!(sessions.0.lock().unwrap().is_empty());
    }
    #[test]
    fn repeated_mock_cleanup() {
        let sessions = Sessions::default();
        for session in 1..=100 {
            let target = Target {
                session,
                attempt: 1,
            };
            let Worker { done, finished, .. } = sessions.reserve(target).unwrap();
            finished.signal();
            done.store(true, Ordering::Release);
            sessions.stop(target, true).unwrap();
        }
        assert!(sessions.0.lock().unwrap().is_empty());
    }
}
