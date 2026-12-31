//! Only the UI can register and start a service. Tool arguments can never
//! select an executable, environment, destination URL or credential.
use serde::Deserialize;
#[cfg(test)]
mod tests;
use serde_json::{Value, json};
use shellmind_core::Result;
use std::{
    collections::HashMap,
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::State;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::{Mutex as AsyncMutex, watch},
    time::timeout,
};
const CAP: usize = 2 * 1024 * 1024;
#[derive(Default)]
pub struct Workers(Mutex<HashMap<String, Entry>>);
struct Entry {
    cancel: watch::Sender<bool>,
    client: Arc<AsyncMutex<Transport>>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Config {
    kind: String,
    address: String,
    token: String,
    args: Vec<String>,
    cwd: String,
    env: HashMap<String, String>,
}
struct Pipe {
    child: Child,
    output: BufReader<ChildStdout>,
    _tree: OwnedHandle,
}
fn job(child: &Child) -> Result<OwnedHandle> {
    use windows_sys::Win32::{Foundation::HANDLE, System::JobObjects::*};
    // Only the returned OwnedHandle keeps the job alive. Closing it terminates
    // descendants even when the service left a child process behind.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err("无法创建进程组".into());
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.raw_handle().ok_or("无法读取进程")? as HANDLE)
                == 0
        {
            return Err("无法管理子进程，请检查运行权限".into());
        }
        Ok(handle)
    }
}
fn python_path(path: &str) -> Result<PathBuf> {
    let found = if path.trim().is_empty() {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| {
                p.is_absolute() && !p.to_string_lossy().to_lowercase().contains("windowsapps")
            })
            .map(|p| p.join("python.exe"))
            .find(|p| p.is_file())
    } else {
        Some(PathBuf::from(path))
    };
    found
        .filter(|p| {
            p.is_absolute()
                && p.is_file()
                && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        })
        .ok_or("未找到 Python，请指定已安装的 python.exe 完整路径".into())
}
#[tauri::command]
pub async fn python_info(path: String) -> Result<Value> {
    let path = python_path(&path)?;
    let output = timeout(
        Duration::from_secs(5),
        Command::new(&path)
            .args(["-I", "-S", "--version"])
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Python 响应超时")?
    .map_err(|_| "Python 不可用")?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !version.starts_with("Python 3.") {
        return Err("请指定可运行的 Python 3 解释器".into());
    }
    Ok(json!({"path":path,"version":version.trim()}))
}
impl Pipe {
    fn spawn(c: Config, python: bool) -> Result<Self> {
        let mut cmd = if python {
            let mut cmd = Command::new(python_path(&c.address)?);
            cmd.args(["-I", "-u", "-X", "utf8", "-c", include_str!("sdk.py")]);
            cmd
        } else {
            let p = Path::new(&c.address);
            if !p.is_absolute()
                || !p.is_file()
                || !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            {
                return Err("请指定本机服务 .exe 的完整路径".into());
            }
            let mut cmd = Command::new(p);
            cmd.args(c.args);
            if !c.cwd.is_empty() {
                cmd.current_dir(c.cwd);
            }
            cmd
        };
        cmd.env_clear();
        for name in [
            "SYSTEMROOT",
            "WINDIR",
            "TEMP",
            "TMP",
            "PATH",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            if let Some(v) = std::env::var_os(name) {
                cmd.env(name, v);
            }
        }
        if !python {
            cmd.envs(c.env);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "无法启动程序，请检查路径和参数")?;
        let tree = job(&child)?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self {
            child,
            output,
            _tree: tree,
        })
    }
    async fn send(&mut self, value: &Value) -> Result<()> {
        let mut data = value.to_string().into_bytes();
        data.push(b'\n');
        self.child
            .stdin
            .as_mut()
            .ok_or("进程已结束")?
            .write_all(&data)
            .await
            .map_err(|_| "进程没有接收请求".into())
    }
    async fn read(&mut self) -> Result<Value> {
        let mut buf = Vec::new();
        (&mut self.output)
            .take(CAP as u64 + 1)
            .read_until(b'\n', &mut buf)
            .await
            .map_err(|_| "无法读取程序输出")?;
        if buf.is_empty() {
            return Err("进程意外退出".into());
        }
        if buf.len() > CAP {
            return Err("单条输出超过 2 MiB".into());
        }
        serde_json::from_slice(&buf).map_err(|_| "进程返回无效 JSON".into())
    }
}
enum Transport {
    Local(Pipe),
    Python(Pipe),
    Http {
        client: reqwest::Client,
        url: reqwest::Url,
        token: String,
        session: Option<String>,
        version: String,
    },
}
impl Transport {
    fn new(c: Config) -> Result<Self> {
        match c.kind.as_str() {
            "stdio" => Ok(Self::Local(Pipe::spawn(c, false)?)),
            "python" => Ok(Self::Python(Pipe::spawn(c, true)?)),
            "http" => {
                let url = reqwest::Url::parse(&c.address).map_err(|_| "服务地址无效")?;
                if !matches!(url.scheme(), "http" | "https")
                    || url.host().is_none()
                    || url.password().is_some()
                    || !url.username().is_empty()
                    || url.fragment().is_some()
                {
                    return Err("请填写不含凭据的 HTTP 或 HTTPS 地址".into());
                }
                let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
                let client = reqwest::Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .no_proxy()
                    .build()
                    .map_err(|_| "服务初始化失败")?;
                Ok(Self::Http {
                    client,
                    url,
                    token: c.token,
                    session: None,
                    version: "2025-06-18".into(),
                })
            }
            _ => Err("服务类型无效".into()),
        }
    }
    async fn exchange(&mut self, data: Value) -> Result<Value> {
        if let Self::Python(pipe) = self {
            if !data.is_null() {
                pipe.send(&data).await?
            }
            return pipe.read().await;
        }
        if !matches!(
            data["method"].as_str(),
            Some(
                "initialize"
                    | "notifications/initialized"
                    | "tools/list"
                    | "tools/call"
                    | "resources/list"
                    | "resources/read"
                    | "prompts/list"
                    | "prompts/get"
            )
        ) {
            return Err("未启用此 MCP 方法".into());
        }
        let id = &data["id"];
        let reply = match self {
            Self::Local(pipe) => {
                pipe.send(&data).await?;
                if id.is_null() {
                    return Ok(Value::Null);
                }
                loop {
                    let v = pipe.read().await?;
                    if &v["id"] == id {
                        break v;
                    }
                }
            }
            Self::Http {
                client,
                url,
                token,
                session,
                version,
            } => {
                let mut req = client
                    .post(url.clone())
                    .header("Accept", "application/json, text/event-stream")
                    .json(&data);
                if !token.is_empty() {
                    req = req.bearer_auth(&token)
                }
                if let Some(s) = session.as_ref() {
                    req = req.header("Mcp-Session-Id", s);
                }
                if data["method"] != "initialize" {
                    req = req.header("MCP-Protocol-Version", &*version);
                }
                let mut response = req.send().await.map_err(|_| "MCP 网络请求失败")?;
                if !response.status().is_success() {
                    return Err(format!("MCP HTTP {}", response.status()));
                }
                if let Some(s) = response.headers().get("Mcp-Session-Id") {
                    *session = Some(s.to_str().map_err(|_| "服务标识无效")?.to_string());
                }
                if id.is_null() {
                    return Ok(Value::Null);
                }
                let mut body = Vec::new();
                let stream = response
                    .headers()
                    .get("content-type")
                    .and_then(|s| s.to_str().ok())
                    .is_some_and(|v| v.contains("event-stream"));
                loop {
                    let Some(chunk) = response.chunk().await.map_err(|_| "响应中断，结果未知")?
                    else {
                        break serde_json::from_slice(&body).map_err(|_| "MCP 响应无效")?;
                    };
                    if body.len() + chunk.len() > CAP {
                        return Err("响应超过 2 MiB".into());
                    }
                    body.extend_from_slice(&chunk);
                    if stream
                        && let Some(v) = String::from_utf8_lossy(&body)
                            .lines()
                            .filter_map(|l| {
                                serde_json::from_str::<Value>(l.strip_prefix("data:")?.trim()).ok()
                            })
                            .find(|v| &v["id"] == id)
                    {
                        break v;
                    }
                }
            }
            _ => unreachable!(),
        };
        if &reply["id"] != id || reply["jsonrpc"] != "2.0" || reply.get("error").is_some() {
            return Err("MCP 响应不匹配或服务拒绝请求".into());
        }
        if data["method"] == "initialize"
            && let Self::Http { version, .. } = self
            && let Some(v) = reply["result"]["protocolVersion"].as_str()
        {
            *version = v.to_owned();
        }
        reply.get("result").cloned().ok_or("MCP 未返回结果".into())
    }
}
#[tauri::command]
pub async fn bridge(
    workers: State<'_, Workers>,
    id: String,
    config: Option<Config>,
    data: Value,
) -> Result<Value> {
    let (client, mut stop) = {
        let mut entries = workers.0.lock().unwrap();
        if let Some(c) = config {
            if entries.len() >= 16 || entries.contains_key(&id) {
                return Err("服务已启动或达到并发上限".into());
            }
            let client = Arc::new(AsyncMutex::new(Transport::new(c)?));
            entries.insert(
                id.clone(),
                Entry {
                    client,
                    cancel: watch::channel(false).0,
                },
            );
        }
        let e = entries.get(&id).ok_or("进程或服务已停止")?;
        (e.client.clone(), e.cancel.subscribe())
    };
    let work = async {
        let mut c = client.lock().await;
        let seconds = if matches!(*c, Transport::Python(_)) {
            600
        } else {
            60
        };
        timeout(Duration::from_secs(seconds), c.exchange(data))
            .await
            .map_err(|_| "请求超时，执行结果未知")?
    };
    tokio::select! {biased; _=stop.wait_for(|v|*v)=>Err("已停止".into()),v=work=>v}
}
#[tauri::command]
pub fn close_bridge(workers: State<Workers>, id: String) {
    if let Some(entry) = workers.0.lock().unwrap().remove(&id) {
        entry.cancel.send_replace(true);
    }
}
#[tauri::command]
pub async fn pick_source(kind: String) -> Option<String> {
    let dialog = rfd::AsyncFileDialog::new();
    let selected = match kind.as_str() {
        "folder" => dialog.pick_folder().await,
        "skill" => dialog.add_filter("SKILL.md", &["md"]).pick_file().await,
        _ => dialog.add_filter("程序", &["exe"]).pick_file().await,
    };
    selected.map(|s| s.path().to_string_lossy().into_owned())
}
fn read_source(path: &Path) -> Result<String> {
    let meta = path.metadata().map_err(|_| "无法读取资料")?;
    if !meta.is_file() || meta.len() > CAP as u64 {
        return Err("仅支持 2 MiB 内的文本文件".into());
    }
    std::fs::read_to_string(path).map_err(|_| "无法读取 UTF-8 文本".into())
}
fn lookup(root: &Path, query: &str, relative: Option<&str>, line: usize) -> Result<Value> {
    let root = root.canonicalize().map_err(|_| "目录已移除")?;
    if let Some(file) = relative {
        if !relative_file(file) {
            return Err("无效文件".into());
        }
        let path = root.join(file).canonicalize().map_err(|_| "文件已移除")?;
        if !path.starts_with(&root) {
            return Err("超出目录范围".into());
        }
        let text = read_source(&path)?;
        let content = text
            .lines()
            .skip(line)
            .take(200)
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(
            json!({"line":line+1,"text":content.chars().take(24000).collect::<String>(),"more":text.lines().count()>line+200||content.chars().count()>24000}),
        );
    }
    let mut stack = vec![root.clone()];
    let mut hits = vec![];
    let mut checked = 0;
    let start = std::time::Instant::now();
    let needle = query.to_lowercase();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir)
            .map_err(|_| "无法访问知识库目录")?
            .flatten()
        {
            if hits.len() >= 60 || checked >= 20000 || start.elapsed().as_secs() >= 5 {
                return Ok(json!({"hits":hits,"partial":true}));
            }
            checked += 1;
            let Ok(path) = entry.path().canonicalize() else {
                continue;
            };
            if !path.starts_with(&root)
                || entry.file_type().is_ok_and(|f| f.is_symlink())
                || entry.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.strip_prefix(&root).unwrap().to_string_lossy();
            if name.to_lowercase().contains(&needle) {
                hits.push(json!({"file":name}));
            } else if let Ok(text) = read_source(&path)
                && let Some((i, s)) = text
                    .lines()
                    .enumerate()
                    .find(|(_, s)| s.to_lowercase().contains(&needle))
            {
                hits.push(
                    json!({"file":name,"line":i+1,"match":s.chars().take(256).collect::<String>()}),
                )
            }
        }
    }
    Ok(json!({"hits":hits,"partial":false}))
}
fn relative_file(file: &str) -> bool {
    !file.is_empty()
        && !file.contains([':', '\0'])
        && Path::new(file)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}
#[tauri::command]
pub async fn library_document(root: String, file: String) -> Result<tauri::ipc::Response> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = Path::new(&root).canonicalize().map_err(|_| "目录不可用")?;
        if !relative_file(&file) {
            return Err("无效的文档路径".into());
        }
        let p = dir.join(&file).canonicalize().map_err(|_| "文件不可用")?;
        if file.contains(':')
            || !p.starts_with(&dir)
            || !p.is_file()
            || !p.extension().is_some_and(|ext| {
                ["pdf", "xlsx", "docx"]
                    .iter()
                    .any(|s| ext.eq_ignore_ascii_case(s))
            })
        {
            return Err("无效的文档路径".into());
        }
        if p.metadata().map_err(|_| "无法读取文件")?.len() > 16 * 1024 * 1024 {
            return Err("文档超过 16 MiB".into());
        }
        std::fs::read(p)
            .map(tauri::ipc::Response::new)
            .map_err(|_| "读取失败".into())
    })
    .await
    .map_err(|_| "文档读取中断")?
}
#[tauri::command]
pub async fn library(
    root: String,
    query: String,
    file: Option<String>,
    line: usize,
) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&root);
        if p.is_file()
            && p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"))
        {
            return read_source(p).map(Value::String);
        }
        lookup(p, &query, file.as_deref(), line)
    })
    .await
    .map_err(|_| "检索中断")?
}
