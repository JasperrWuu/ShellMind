//! One bounded queue keeps file operations off the UI and transport threads.
//! Only decoded terminal output is recorded, never keyboard or credential events.
use shellmind_core::{
    Result,
    config::{Config, Repository},
};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    sync::mpsc::{self, RecvTimeoutError, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
#[cfg(test)]
mod tests;

type Key = (u32, u32);
type Report = Box<dyn Fn(bool) + Send>;
enum Message {
    Begin(Key, String, bool, Report),
    Data(Key, Vec<u8>),
    Manual(Key, bool, mpsc::Sender<Result<Option<String>>>),
    End(Key),
    Shutdown(mpsc::Sender<()>),
}
#[derive(Clone)]
pub struct Logs(SyncSender<Message>);
impl Logs {
    pub fn new(repo: Repository) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(256);
        std::thread::Builder::new()
            .name("session-logs".into())
            .spawn(move || worker(repo, rx))?;
        Ok(Self(tx))
    }
    pub fn begin(&self, key: Key, name: String, auto: bool, report: Report) {
        let _ = self.0.send(Message::Begin(key, name, auto, report));
    }
    pub fn data(&self, key: Key, bytes: Vec<u8>) {
        // Apply backpressure only if disk falls a full queue behind. Do not silently discard text.
        let _ = self.0.send(Message::Data(key, bytes));
    }
    pub fn end(&self, key: Key) {
        let _ = self.0.send(Message::End(key));
    }
    fn manual(&self, key: Key, enabled: bool) -> Result<Option<String>> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Message::Manual(key, enabled, tx))
            .map_err(|_| "日志服务不可用")?;
        rx.recv().map_err(|_| "日志服务不可用")?
    }
    pub fn shutdown(&self) {
        let (tx, rx) = mpsc::channel();
        if self.0.send(Message::Shutdown(tx)).is_ok() {
            let _ = rx.recv();
        }
    }
}

#[tauri::command]
pub async fn set_recording(
    logs: tauri::State<'_, Logs>,
    target: super::Address,
    enabled: bool,
) -> Result<Option<String>> {
    let logs = logs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        logs.manual((target.session, target.attempt), enabled)
    })
    .await
    .map_err(|_| "日志服务不可用")?
}

pub fn device(config: &Config, name: &str) -> (String, bool) {
    let (fallback, auto) = match config {
        Config::SSH { host, .. } | Config::Telnet { host, .. } => (host, true),
        Config::Serial { device, .. } => (device, true),
        Config::Terminal { shell, .. } => (shell, false),
        Config::RDP { host, .. } => (host, false),
    };
    (
        if name.trim().is_empty() {
            fallback.clone()
        } else {
            name.to_owned()
        },
        auto,
    )
}
fn stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .take(90)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    let base = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    });
    if trimmed.is_empty() {
        "session".into()
    } else if reserved && trimmed.contains('.') {
        format!("_{trimmed}")
    } else {
        trimmed.into()
    }
}
fn log_name(name: &str, time: &windows_sys::Win32::Foundation::SYSTEMTIME) -> String {
    format!(
        "{}_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        stem(name),
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond
    )
}
fn create(repo: &Repository, name: &str, auto: bool) -> Result<(BufWriter<File>, String)> {
    let mut time = Default::default();
    unsafe { GetLocalTime(&mut time) };
    let base = log_name(name, &time);
    repo.with_store(|store| {
        let mut dir = store.0.parent().ok_or("找不到仓库位置")?.to_owned();
        if auto {
            dir.push("logs");
            fs::create_dir_all(&dir).map_err(|_| "无法创建 logs 文件夹")?;
        }
        for n in 1..=10000 {
            let path = dir.join(if n == 1 {
                format!("{base}.txt")
            } else {
                format!("{base}_{n}.txt")
            });
            match File::create_new(&path) {
                Ok(file) => {
                    return Ok((
                        BufWriter::with_capacity(65536, file),
                        path.to_string_lossy().into_owned(),
                    ));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("无法创建会话日志，请检查仓库目录".into()),
            }
        }
        Err("同名日志过多".into())
    })
}

#[derive(Default)]
struct Plain {
    text: String,
    cr: bool,
}
impl vte::Perform for Plain {
    fn print(&mut self, c: char) {
        self.cr = false;
        self.text.push(c)
    }
    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => {
                self.text.push_str("\r\n");
                self.cr = true;
            }
            b'\n' | 11 | 12 => {
                if !self.cr {
                    self.text.push_str("\r\n")
                };
                self.cr = false;
            }
            b'\t' => self.print('\t'),
            _ => {}
        }
    }
}

#[derive(Default)]
struct Files {
    auto: Option<BufWriter<File>>,
    manual: Option<BufWriter<File>>,
}
impl Files {
    fn write(&mut self, bytes: Option<&[u8]>, report: &Report) {
        for (manual, slot) in [(false, &mut self.auto), (true, &mut self.manual)] {
            let Some(file) = slot else { continue };
            let result = match bytes {
                Some(data) => file.write_all(data),
                None => file.flush(),
            };
            if result.is_err() {
                *slot = None;
                report(manual)
            }
        }
    }
}
struct Capture {
    name: String,
    files: Files,
    parser: vte::Parser,
    plain: Plain,
    report: Report,
}
impl Capture {
    fn data(&mut self, bytes: &[u8]) {
        if self.files.auto.is_none() && self.files.manual.is_none() {
            return;
        }
        self.plain.text.clear();
        self.parser.advance(&mut self.plain, bytes);
        self.files
            .write(Some(self.plain.text.as_bytes()), &self.report);
    }
    fn manual(&mut self, repo: &Repository, enabled: bool) -> Result<Option<String>> {
        if !enabled {
            if let Some(mut file) = self.files.manual.take() {
                file.flush().map_err(|_| "日志写入失败")?;
            }
            return Ok(None);
        }
        if self.files.manual.is_some() {
            return Err("已开启日志记录".into());
        }
        let (file, path) = create(repo, &self.name, false)?;
        if self.files.auto.is_none() {
            self.parser = vte::Parser::new();
            self.plain = Plain::default();
        }
        self.files.manual = Some(file);
        Ok(Some(path))
    }
}

fn worker(repo: Repository, rx: mpsc::Receiver<Message>) {
    let mut captures = HashMap::<Key, Capture>::new();
    let mut deadline: Option<Instant> = None;
    loop {
        let message = if let Some(end) = deadline {
            let wait = end.saturating_duration_since(Instant::now());
            let result = if wait.is_zero() {
                Err(RecvTimeoutError::Timeout)
            } else {
                rx.recv_timeout(wait)
            };
            match result {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => {
                    for cap in captures.values_mut() {
                        cap.files.write(None, &cap.report);
                    }
                    deadline = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if let Ok(m) = rx.recv() {
            m
        } else {
            return;
        };
        match message {
            Message::Begin(key, name, auto, report) => {
                let mut files = Files::default();
                if auto {
                    match create(&repo, &name, true) {
                        Ok((file, _)) => files.auto = Some(file),
                        Err(_) => report(false),
                    }
                }
                captures.insert(
                    key,
                    Capture {
                        name,
                        files,
                        parser: vte::Parser::new(),
                        plain: Plain::default(),
                        report,
                    },
                );
            }
            Message::Data(key, bytes) => {
                if let Some(cap) = captures.get_mut(&key) {
                    cap.data(&bytes);
                    deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(250));
                }
            }
            Message::Manual(key, on, reply) => {
                let result = captures
                    .get_mut(&key)
                    .ok_or_else(|| "连接已结束".to_string())
                    .and_then(|cap| cap.manual(&repo, on));
                let _ = reply.send(result);
            }
            Message::End(key) => {
                if let Some(mut cap) = captures.remove(&key) {
                    cap.files.write(None, &cap.report)
                }
            }
            Message::Shutdown(reply) => {
                for cap in captures.values_mut() {
                    cap.files.write(None, &cap.report);
                }
                captures.clear();
                let _ = reply.send(());
                return;
            }
        }
    }
}
