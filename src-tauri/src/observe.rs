mod tape;
#[cfg(test)]
mod tests;
use crate::runtime::Runs;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shellmind_core::{Event, Result, Sessions, Target};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tape::{Query, Tape};
use tauri::State;
#[derive(Default, Clone)]
pub struct Hub(Arc<Mutex<Book>>);
#[derive(Default)]
struct Book {
    tabs: HashMap<Target, Tab>,
    commands: HashMap<u64, Command>,
    serial: u64,
}
struct Tab {
    local: bool,
    tape: Arc<Tape>,
    live: bool,
    high: u32,
    ack: u32,
    prompt: String,
    owner: Option<String>,
    active: Option<u64>,
    changed: Instant,
    unsafe_after: Option<u32>,
}
struct Command {
    request: Request,
    start: u32,
    end: u32,
    before: String,
    after: String,
    started: Instant,
    elapsed: u64,
    status: &'static str,
    valid: Arc<AtomicBool>,
    pages: u32,
    last_page: u32,
}
#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    run: String,
    target: Target,
    request_id: String,
    command: String,
    expected_seq: Option<u32>,
    #[serde(default)]
    timeout_ms: u64,
    #[serde(default)]
    paging: bool,
}
impl Book {
    fn finish(&mut self, id: u64, status: &'static str) {
        let c = self.commands.get_mut(&id).unwrap();
        if c.status != "running" {
            return;
        }
        c.status = status;
        c.elapsed = c.started.elapsed().as_millis() as u64;
        c.valid.store(false, Ordering::Release);
        if let Some(tab) = self.tabs.get_mut(&c.request.target) {
            tab.active = None;
            c.end = tab.high;
            c.after = tab.prompt.clone();
            if status != "completed" && status != "rejected" {
                tab.unsafe_after = Some(tab.high)
            }
        }
    }
}
impl Hub {
    pub fn tap(&self, target: Target, local: bool) -> impl Fn(&Event) + Send + Sync + 'static {
        let this = self.clone();
        move |event| {
            let mut b = this.0.lock().unwrap();
            match event {
                Event::Ready => {
                    b.tabs.insert(
                        target,
                        Tab {
                            local,
                            tape: Arc::new(Tape::new()),
                            live: true,
                            high: 0,
                            ack: 0,
                            prompt: String::new(),
                            owner: None,
                            active: None,
                            changed: Instant::now(),
                            unsafe_after: None,
                        },
                    );
                }
                Event::Bytes(seq, data) => {
                    if let Some(tab) = b.tabs.get_mut(&target) {
                        tab.high = *seq;
                        tab.changed = Instant::now();
                        tab.tape.push(*seq, data, tab.active);
                    }
                }
                Event::End(_) => {
                    if let Some(tab) = b.tabs.get_mut(&target) {
                        tab.live = false;
                        tab.owner = None;
                        if let Some(id) = tab.active {
                            b.finish(id, "disconnected")
                        }
                    }
                }
                _ => {}
            }
        }
    }
    pub fn manual(&self, t: Target, f: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut b = self.0.lock().unwrap();
        if let Some(tab) = b.tabs.get_mut(&t) {
            if tab.owner.is_some() {
                return Err("Agent 占用此会话，请先暂停或接管".into());
            }
            f()?;
            tab.changed = Instant::now();
            tab.unsafe_after = Some(tab.high);
            return Ok(());
        }
        f()
    }
    pub fn ack(&self, t: Target, seq: u32, prompt: String) {
        if let Some(tab) = self.0.lock().unwrap().tabs.get_mut(&t)
            && seq > tab.ack
            && seq <= tab.high
        {
            tab.ack = seq;
            tab.prompt = prompt.trim().to_owned();
            if tab.unsafe_after.is_some_and(|s| seq > s) && prompt_ok(&tab.prompt) {
                tab.unsafe_after = None;
            }
        }
    }
    pub fn forget(&self, id: u32) {
        let mut b = self.0.lock().unwrap();
        b.tabs.retain(|t, _| t.session != id);
        b.commands.retain(|_, c| c.request.target.session != id);
    }
    pub fn release(&self, run: &str) {
        let mut b = self.0.lock().unwrap();
        let mut cancel = vec![];
        for tab in b
            .tabs
            .values_mut()
            .filter(|t| t.owner.as_deref() == Some(run))
        {
            tab.owner = None;
            if let Some(id) = tab.active {
                cancel.push(id)
            }
        }
        for id in cancel {
            b.finish(id, "cancelled")
        }
    }
    fn tape(&self, t: Target) -> Result<Arc<Tape>> {
        self.0
            .lock()
            .unwrap()
            .tabs
            .get(&t)
            .map(|tab| tab.tape.clone())
            .ok_or("历史已释放或会话不可用".into())
    }
}
#[tauri::command]
pub fn history_attempts(hub: State<Hub>, session: u32) -> Vec<Value> {
    hub.0
        .lock()
        .unwrap()
        .tabs
        .iter()
        .filter(|(t, _)| t.session == session)
        .map(|(t, v)| json!({"target":t,"live":v.live,"high":v.high,"busy":v.owner.is_some()}))
        .collect()
}
#[tauri::command]
pub async fn get_session_history(hub: State<'_, Hub>, query: Query) -> Result<Value> {
    let target = query.target.ok_or("缺少目标")?;
    let (tape, high, live) = {
        let b = hub.0.lock().unwrap();
        let t = b.tabs.get(&target).ok_or("历史已释放或会话不可用")?;
        (t.tape.clone(), t.high, t.live)
    };
    tauri::async_runtime::spawn_blocking(move || {
        for _ in 0..50 {
            if tape.high() >= high {
                break;
            }
            std::thread::sleep(Duration::from_millis(5))
        }
        let mut page = tape.page(&query)?;
        page["connectionEnded"] = json!(!live);
        page["pendingFrames"] = json!(high.saturating_sub(tape.high()));
        Ok(page)
    })
    .await
    .map_err(|_| "无法读取历史")?
}
fn prompt_ok(s: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:[<\[][\w./:*~-]+[>\]]|[\w.@:~/()\\\[\]-]+[>#$%]|(?:PS )?[a-zA-Z]:\\[^\r\n>]*>)$",
        )
        .unwrap()
    });
    s.len() <= 256 && RE.is_match(s)
}
pub fn risk(local: bool, cmd: &str) -> &'static str {
    let c = cmd.trim().to_ascii_lowercase();
    if local {
        return "review";
    }
    static READ: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(show|display) (version|clock|cpu-usage|memory-usage|interfaces?( (brief|status|description|[a-z][a-z0-9./-]*))?|ip (interface brief|route)|vlan( brief| [0-9]+)?|lldp neighbors?( brief)?|current-configuration( interface [a-z][a-z0-9./-]*)?|running-config( interface [a-z][a-z0-9./-]*)?)$").unwrap()
    });
    static SIMPLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(system-view|configure terminal|quit|return|end|exit|interface (gigabitethernet|ethernet|ge)[0-9/]+|port trunk allow-pass vlan [1-9][0-9]{0,3}|switchport trunk allowed vlan add [1-9][0-9]{0,3})$").unwrap()
    });
    if READ.is_match(&c) {
        "read"
    } else if SIMPLE.is_match(&c) {
        "change"
    } else {
        "review"
    }
}
#[tauri::command]
pub fn command_risk(hub: State<Hub>, target: Target, command: String) -> Result<&'static str> {
    let b = hub.0.lock().unwrap();
    Ok(risk(b.tabs.get(&target).ok_or("无效目标")?.local, &command))
}
impl Hub {
    fn execute(
        &self,
        r: Request,
        mode: u8,
        approved: bool,
        write: impl FnOnce(Vec<u8>, Arc<AtomicBool>) -> Result<()>,
    ) -> Result<u64> {
        let mut b = self.0.lock().unwrap();
        if let Some((&id, c)) = b
            .commands
            .iter()
            .find(|(_, c)| c.request.run == r.run && c.request.request_id == r.request_id)
        {
            return if c.request == r {
                Ok(id)
            } else {
                Err("请求编号已被使用".into())
            };
        }
        let cmd = &r.command;
        if cmd.trim().is_empty()
            || cmd.len() > 4096
            || cmd
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
            || r.request_id.is_empty()
        {
            return Err("每次只能发送一条完整命令".into());
        }
        b.serial += 1;
        let id = b.serial;
        let t = b
            .tabs
            .get_mut(&r.target)
            .filter(|t| t.live)
            .ok_or("连接已结束")?;
        let level = risk(t.local, cmd);
        if level != "read" && (mode == 0 || (!approved && (mode != 2 || level != "change"))) {
            return Err("当前操作未获授权".into());
        }
        if t.owner.as_ref().is_some_and(|o| o != &r.run) || t.active.is_some() {
            return Err("会话占用".into());
        }
        if r.expected_seq.is_some_and(|s| s != t.high) {
            return Err("终端已更新，请重新核对命令".into());
        }
        if t.high != t.ack || t.changed.elapsed() < Duration::from_millis(220) {
            return Err("等待终端解析".into());
        }
        if t.unsafe_after.is_some() || !prompt_ok(&t.prompt) {
            return Err("提示符不明确或前次输入尚未结束，请人工核对".into());
        }
        let valid = Arc::new(AtomicBool::new(true));
        let bytes = format!("{cmd}\r").into_bytes();
        t.active = Some(id);
        t.owner = Some(r.run.clone());
        let c = Command {
            before: t.prompt.clone(),
            after: String::new(),
            start: t.high,
            end: t.high,
            request: r,
            started: Instant::now(),
            elapsed: 0,
            status: "running",
            valid: valid.clone(),
            pages: 0,
            last_page: 0,
        };
        b.commands.insert(id, c);
        if let Err(e) = write(bytes, valid) {
            b.finish(id, "rejected");
            return Err(e);
        }
        Ok(id)
    }
    fn poll(
        &self,
        id: u64,
        write: impl FnOnce(Target, Arc<AtomicBool>) -> Result<()>,
    ) -> Result<Value> {
        let mut b = self.0.lock().unwrap();
        let c = b.commands.get(&id).ok_or("命令记录已释放")?;
        let t = b.tabs.get(&c.request.target).ok_or("目标已关闭")?;
        if c.status == "running" {
            let age = c.started.elapsed().as_millis() as u64;
            let timeout = if c.request.timeout_ms == 0 {
                30000
            } else {
                c.request.timeout_ms.clamp(500, 300000)
            };
            let stable = t.high > c.start
                && t.ack == t.high
                && t.changed.elapsed() >= Duration::from_millis(250);
            let line = t.prompt.to_ascii_lowercase();
            if !t.live {
                b.finish(id, "disconnected")
            } else if age >= timeout
                || (t.high == c.start && age > 15000)
                || t.changed.elapsed().as_secs() > 60
            {
                b.finish(id, "timed_out")
            } else if stable {
                if line.contains("--more--") || line.contains("---- more ----") {
                    if c.request.paging && c.pages < 32 && c.last_page != t.high {
                        write(c.request.target, c.valid.clone())?;
                        let high = t.high;
                        let c = b.commands.get_mut(&id).unwrap();
                        c.pages += 1;
                        c.last_page = high;
                    } else if !c.request.paging || c.pages >= 32 {
                        b.finish(id, "waiting_input")
                    }
                } else if [
                    "password:",
                    "login:",
                    "username:",
                    "[y/n]",
                    "(y/n)",
                    "[confirm]",
                    "密码：",
                ]
                .iter()
                .any(|k| line.contains(k))
                {
                    b.finish(id, "waiting_input")
                } else if t.prompt == c.before
                    || (!t.local
                        && prompt_ok(&t.prompt)
                        && risk(false, &c.request.command) == "change")
                {
                    b.finish(id, "completed")
                }
            }
        }
        let c = &b.commands[&id];
        let end = if c.status == "running" {
            b.tabs[&c.request.target].high
        } else {
            c.end
        };
        Ok(
            json!({"target":c.request.target,"commandId":id,"requestId":c.request.request_id,"command":c.request.command,"status":c.status,"durationMs":if c.status=="running"{c.started.elapsed().as_millis() as u64}else{c.elapsed},"promptBefore":c.before,"promptAfter":c.after,"outputRange":{"firstSeq":c.start+1,"lastSeq":end},"exitCode":null}),
        )
    }
}
#[tauri::command]
pub fn execute_command(
    runs: State<Runs>,
    hub: State<Hub>,
    sessions: State<Sessions>,
    request: Request,
    approved: bool,
) -> Result<u64> {
    let t = request.target;
    let key = request.run.clone();
    runs.authorized(&key, t, |mode| {
        hub.execute(request, mode, approved, |bytes, valid| {
            sessions.automation(t, bytes, valid)
        })
    })
}
#[tauri::command]
pub async fn read_command_output(
    hub: State<'_, Hub>,
    id: u64,
    cursor: Option<u32>,
) -> Result<Value> {
    let (t, start, end) = {
        let b = hub.0.lock().unwrap();
        let c = b.commands.get(&id).ok_or("命令不存在")?;
        (
            c.request.target,
            c.start,
            if c.status == "running" {
                None
            } else {
                Some(c.end)
            },
        )
    };
    let tape = hub.tape(t)?;
    tauri::async_runtime::spawn_blocking(move || {
        tape.page(&Query {
            target: Some(t),
            command_id: Some(id),
            forward: true,
            cursor: Some(cursor.unwrap_or(start).max(start)),
            until: end,
            ..Default::default()
        })
    })
    .await
    .map_err(|_| "无法读取回显")?
}
#[tauri::command]
pub async fn get_command(
    hub: State<'_, Hub>,
    sessions: State<'_, Sessions>,
    id: u64,
) -> Result<Value> {
    let mut v = hub.poll(id, |t, valid| sessions.automation(t, vec![b' '], valid))?;
    if v["status"] == "running" {
        return Ok(v);
    }
    let t: Target = serde_json::from_value(v["target"].clone()).map_err(|_| "目标无效")?;
    let tape = hub.tape(t)?;
    tauri::async_runtime::spawn_blocking(move || {
        let end = v["outputRange"]["lastSeq"].as_u64().unwrap() as u32;
        let start = v["outputRange"]["firstSeq"].as_u64().unwrap() as u32;
        for _ in 0..50 {
            if tape.high() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
        let page = tape.page(&Query {
            target: Some(t),
            command_id: Some(id),
            forward: true,
            cursor: Some(start - 1),
            until: Some(end),
            limit: 256,
            ..Default::default()
        })?;
        let text = page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["text"].as_str())
            .collect::<String>();
        summarize(&mut v, &page, &text, tape.high() < end);
        Ok(v)
    })
    .await
    .map_err(|_| "回显分析失败")?
}
fn summarize(v: &mut Value, page: &Value, text: &str, behind: bool) {
    let lower = text.to_ascii_lowercase();
    let failed = [
        "error:",
        "% invalid",
        "unrecognized command",
        "unknown command",
        "not found",
        "failed",
        "denied",
        "invalid input",
        "错误",
        "失败",
        "incomplete command",
        "ambiguous command",
    ]
    .iter()
    .any(|s| lower.contains(s));
    let missing = behind || page["hasMore"] == true || !page["gaps"].as_array().unwrap().is_empty();
    let ambiguous =
        missing || lower.contains("syslog") || lower.contains("%%") || text.trim().is_empty();
    v["attribution"] = json!(if ambiguous { "ambiguous" } else { "inferred" });
    v["outcome"] = json!(if failed {
        "failed"
    } else if ambiguous || v["status"] != "completed" {
        "unknown"
    } else {
        "succeeded"
    });
    v["completionReason"] = if v["status"] == "completed" {
        json!("prompt_detected")
    } else {
        v["status"].clone()
    };
    v["truncated"] = json!(missing);
    v["gaps"] = page["gaps"].clone();
    v["output"] = json!(text);
}
