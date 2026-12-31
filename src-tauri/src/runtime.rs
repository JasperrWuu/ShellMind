//! The renderer selects views and mediates user decisions. Rust binds every
//! request to an immutable provider, mode and list of connection attempts.
use crate::{agent, connections::with_store, observe::Hub};
use serde::Deserialize;
use serde_json::{Value, json};
use shellmind_core::{
    Result, Target,
    config::{Repository, read_agent_state, seal_agent_state},
};
use std::{collections::HashMap, io::Write, sync::Mutex, time::Instant};
use tauri::{Manager, State};
use tokio::sync::watch;
#[derive(Default)]
pub struct Runs(Mutex<HashMap<String, Run>>);
const MAX_TARGETS: usize = 128;
#[derive(Deserialize)]
pub struct Scope {
    run: String,
    address: String,
    confirmed: Option<String>,
    model: String,
    mode: u8,
    targets: Vec<Target>,
}
struct Run {
    scope: Scope,
    cancel: watch::Sender<bool>,
    created: Instant,
    steps: u32,
}
impl Runs {
    pub fn authorized<T>(
        &self,
        id: &str,
        target: Target,
        action: impl FnOnce(u8) -> Result<T>,
    ) -> Result<T> {
        let map = self.0.lock().unwrap();
        let r = map
            .get(id)
            .filter(|r| r.scope.targets.contains(&target) && r.created.elapsed().as_secs() < 3600)
            .ok_or("已停止、超时或目标超出范围")?;
        action(r.scope.mode)
    }
}
#[tauri::command]
pub fn start_run(runs: State<Runs>, scope: Scope) -> Result<()> {
    if scope.mode > 2
        || scope.run.is_empty()
        || scope.run.len() > 128
        || scope.targets.len() > MAX_TARGETS
    {
        return Err("无效任务范围".into());
    }
    if !scope.address.is_empty() {
        agent::consent(
            &agent::endpoint(&scope.address)?,
            scope.confirmed.as_deref(),
        )?
    }
    let mut map = runs.0.lock().unwrap();
    if map.len() >= 32 || map.contains_key(&scope.run) {
        return Err("任务已存在或并发数已满".into());
    }
    map.insert(
        scope.run.clone(),
        Run {
            scope,
            cancel: watch::channel(false).0,
            created: Instant::now(),
            steps: 0,
        },
    );
    Ok(())
}
#[tauri::command]
pub fn extend_run(runs: State<Runs>, run: String, target: Target) -> Result<()> {
    let mut map = runs.0.lock().unwrap();
    let r = map.get_mut(&run).ok_or("任务已停止")?;
    if r.scope.targets.len() >= MAX_TARGETS {
        return Err("会话数量达到上限".into());
    }
    r.scope.targets.push(target);
    Ok(())
}
#[tauri::command]
pub fn stop_run(runs: State<Runs>, hub: State<Hub>, run: String) {
    if let Some(r) = runs.0.lock().unwrap().remove(&run) {
        r.cancel.send_replace(true);
    }
    hub.release(&run);
}
pub(crate) fn message(data: &Value) -> Result<Value> {
    let c = &data["choices"][0];
    let m = &c["message"];
    if !matches!(
        c["finish_reason"].as_str(),
        None | Some("stop" | "tool_calls")
    ) || m["role"].as_str().is_some_and(|s| s != "assistant")
    {
        return Err("模型返回不完整，未执行操作".into());
    }
    let calls = m["tool_calls"].as_array();
    if let Some(list) = calls.filter(|a| !a.is_empty()) {
        let mut ids = std::collections::HashSet::new();
        if list.len() > 8 {
            return Err("单轮最多 8 个工具请求".into());
        }
        for call in list {
            let args = call["function"]["arguments"].as_str().unwrap_or_default();
            if call["type"] != "function"
                || !call["id"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty() && ids.insert(id))
                || !call["function"]["name"].is_string()
                || !serde_json::from_str::<Value>(args).is_ok_and(|v| v.is_object())
            {
                return Err("工具调用参数不完整，已暂停".into());
            }
        }
    } else if c["finish_reason"] == "tool_calls"
        || !m["content"].as_str().is_some_and(|s| !s.trim().is_empty())
    {
        return Err("模型未提供有效回复".into());
    }
    let mut result = json!({"role":"assistant","content":m["content"]});
    if calls.is_some_and(|a| !a.is_empty()) {
        result["tool_calls"] = m["tool_calls"].clone()
    }
    Ok(result)
}
#[tauri::command]
pub async fn model_step(
    store: State<'_, Repository>,
    runs: State<'_, Runs>,
    run: String,
    messages: Vec<Value>,
    tools: Vec<Value>,
) -> Result<Value> {
    let (address, model, mut stopped) = {
        let mut map = runs.0.lock().unwrap();
        let r = map.get_mut(&run).ok_or("任务已停止")?;
        if r.steps >= 100 || r.created.elapsed().as_secs() > 3600 {
            return Err("已达到任务预算，请核对进度".into());
        }
        r.steps += 1;
        (
            r.scope.address.clone(),
            r.scope.model.clone(),
            r.cancel.subscribe(),
        )
    };
    let url = agent::endpoint(&address)?;
    let selection = model.clone();
    let key = with_store(&store, move |s| s.agent_key(&address, &selection)).await?;
    let mut body = json!({"model":model,"stream":false,"messages":messages});
    if !tools.is_empty() {
        body["tools"] = json!(tools)
    }
    if body.to_string().len() > 8 * 1024 * 1024 {
        return Err("任务上下文超过 8 MiB，请减少附件或分段处理".into());
    }
    tokio::select! { biased;
    _=stopped.wait_for(|x|*x)=>Err("已取消".into()),
    result=agent::request(url,key.as_deref().map(String::as_str),body)=>message(&result?),
    }
}
#[tauri::command]
pub async fn task_storage(app: tauri::AppHandle, value: Option<String>) -> Result<Option<String>> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "本地存储不可用")?;
    tauri::async_runtime::spawn_blocking(move || {
        let file = dir.join("agent-state.bin");
        if let Some(text) = value {
            if text.len() > 16 * 1024 * 1024 {
                return Err("本地任务记录超过 16 MiB，请清理历史".into());
            }
            let data = seal_agent_state(&text)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法创建检查点")?;
            tmp.write_all(&data)
                .and_then(|_| tmp.as_file().sync_all())
                .map_err(|_| "无法保存检查点")?;
            tmp.persist(file).map_err(|_| "无法替换检查点")?;
            Ok(None)
        } else if file.exists() {
            read_agent_state(&std::fs::read(file).map_err(|_| "无法读取检查点")?).map(Some)
        } else {
            Ok(None)
        }
    })
    .await
    .map_err(|_| "检查点服务错误")?
}
#[tauri::command]
pub async fn export_file(
    name: String,
    text: String,
    bytes: Option<Vec<u8>>,
) -> Result<Option<String>> {
    let safe: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || "._- ".contains(*c))
        .take(90)
        .collect();
    let filename = if [
        ".txt", ".md", ".json", ".csv", ".py", ".yaml", ".docx", ".xlsx",
    ]
    .iter()
    .any(|ext| safe.ends_with(ext))
    {
        safe
    } else {
        format!("{safe}.txt")
    };
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_file_name(filename)
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = path.parent().ok_or("目录无效")?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法创建文件")?;
        tmp.write_all(bytes.as_deref().unwrap_or(text.as_bytes()))
            .map_err(|_| "文件写入失败")?;
        tmp.persist_noclobber(&path)
            .map_err(|_| "请另选新文件名，不会覆盖已有文件")?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "无法保存文件")?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_whole_response_before_execution() {
        let mut data = json!({"choices":[{"finish_reason":"tool_calls","message":{"tool_calls":[{"id":"q","type":"function","function":{"name":"screen","arguments":"{}"}}]}}]});
        assert!(message(&data).is_ok());
        data["choices"][0]["finish_reason"] = json!("length");
        assert!(message(&data).is_err());
        data["choices"][0]["finish_reason"] = json!("tool_calls");
        data["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"] = json!("{");
        assert!(message(&data).is_err());
    }
}
