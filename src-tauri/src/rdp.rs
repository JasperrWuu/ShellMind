//! The UI thread owns every HWND. Only buffers and bounded input queues cross
//! the thread boundary. Each automatic reconnect gets a fresh generation.
mod clipboard;
mod input;
mod session;
mod surface;
mod system_keys;

use shellmind_core::{
    Result,
    config::{Config, Repository, SavedLogin, SystemKeys},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering},
    },
};
use tauri::{WebviewWindow, ipc::Channel};
use tokio::sync::{Notify, oneshot, watch};
use zeroize::Zeroizing;
type Target = (u32, u32);
type Rect = [i32; 4];
type Clip = [i32; 5];
type Size = (u16, u16);
type View = Rc<surface::Surface>;
thread_local! {static VIEWS:RefCell<HashMap<Target,View>>=RefCell::new(HashMap::new());}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    target: Target,
    generation: u32,
    phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    category: Option<&'static str>,
    detail: String,
    fingerprint: Option<String>,
}
struct Challenge {
    fingerprint: String,
    answer: oneshot::Sender<bool>,
}
struct Shared {
    target: Target,
    generation: AtomicU32,
    channel: Channel<Event>,
    hwnd: AtomicIsize,
    frame: Mutex<surface::Frame>,
    queue: Mutex<Option<Arc<input::Queue>>>,
    challenge: Mutex<Option<Challenge>>,
    capture: AtomicU64,
    visible: AtomicBool,
    closed: AtomicBool,
    cancel: Notify,
    size: watch::Sender<Size>,
}
#[cfg(test)]
mod tests;
impl Shared {
    fn new(
        target: Target,
        channel: Channel<Event>,
        initial: Size,
    ) -> (Arc<Self>, watch::Receiver<Size>) {
        let (size, rx) = watch::channel(initial);
        let shared = Arc::new(Shared {
            target,
            generation: AtomicU32::new(1),
            channel,
            hwnd: AtomicIsize::new(0),
            frame: Mutex::default(),
            queue: Mutex::default(),
            challenge: Mutex::default(),
            capture: AtomicU64::new(0),
            visible: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            cancel: Notify::new(),
            size,
        });
        (shared, rx)
    }

    fn event(&self, phase: &'static str, detail: impl Into<String>) {
        self.send(phase, detail.into(), None, None)
    }
    fn send(
        &self,
        phase: &'static str,
        detail: String,
        fingerprint: Option<String>,
        category: Option<&'static str>,
    ) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        if self
            .channel
            .send(Event {
                target: self.target,
                generation: self.generation.load(Ordering::Acquire),
                phase,
                category,
                detail,
                fingerprint,
            })
            .is_err()
        {
            self.stop();
        }
    }
    fn stop(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.cancel.notify_one();
        }
    }
}
struct Login {
    host: String,
    port: u16,
    user: String,
    secret: Zeroizing<String>,
    follow: bool,
    clipboard: bool,
}
fn dimensions(w: i32, h: i32) -> Size {
    let w = w.clamp(640, 8192) & !1;
    (w as u16, h.clamp(480, (16_777_216 / w).min(8192)) as u16)
}
fn view(target: Target) -> Result<View> {
    VIEWS
        .with(|m| m.borrow().get(&target).cloned())
        .ok_or_else(|| "远程桌面已关闭".into())
}
pub fn cleanup() {
    let views = VIEWS.with(|m| m.take());
    for v in views.into_values() {
        v.close();
    }
}
async fn ui<T: Send + 'static>(
    window: WebviewWindow,
    op: impl FnOnce(WebviewWindow) -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = oneshot::channel();
    let win = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(op(win));
        })
        .map_err(|_| "窗口不可用")?;
    rx.await.map_err(|_| "远程桌面已关闭")?
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn rdp_open(
    window: WebviewWindow,
    target: Target,
    config: Config,
    secret: Option<String>,
    saved: Option<SavedLogin>,
    store: tauri::State<'_, Repository>,
    size: (i32, i32),
    rect: Rect,
    clip: Option<Clip>,
    blocked: bool,
    channel: Channel<Event>,
) -> Result<()> {
    config.validate()?;
    let secret =
        Zeroizing::new(crate::connections::login_secret(&store, &config, secret, saved).await?);
    let Config::RDP {
        host,
        user,
        port,
        resolution,
        fullscreen,
        clipboard,
        system_keys,
    } = config
    else {
        return Err("需要远程桌面配置".into());
    };
    if secret.contains('\0') {
        return Err("密码包含无效字符".into());
    }
    let follow = fullscreen || resolution == "auto";
    let initial = if follow {
        dimensions(size.0, size.1)
    } else {
        resolution
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .ok_or("无效分辨率")?
    };
    let login = Login {
        host,
        port,
        user,
        secret,
        follow,
        clipboard,
    };
    ui(window, move |win| {
        if VIEWS.with(|m| {
            let m = m.borrow();
            m.len() >= 32 || m.keys().any(|t| t.0 == target.0)
        }) {
            return Err("远程桌面仍在运行或已达上限".into());
        }
        let parent = win.hwnd().map_err(|_| "无法获取主窗口")?.0;
        let (shared, rx) = Shared::new(target, channel, initial);
        let v = surface::Surface::new(parent, shared.clone(), system_keys, follow)?;
        if let Err(e) = v
            .clip(rect, clip)
            .and_then(|_| v.place(rect, blocked, fullscreen))
        {
            v.close();
            return Err(e);
        }
        VIEWS.with(|m| m.borrow_mut().insert(target, v));
        // Keep the non-Send CredSSP sequence and decoder on one worker.
        tauri::async_runtime::spawn_blocking(move || {
            tauri::async_runtime::block_on(session::run(shared, login, rx))
        });
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn rdp_view(
    window: WebviewWindow,
    target: Target,
    rect: Rect,
    clip: Option<Clip>,
    blocked: bool,
    fullscreen: bool,
) -> Result<()> {
    ui(window, move |_| {
        let v = view(target)?;
        v.clip(rect, clip)?;
        v.place(rect, blocked, fullscreen)
    })
    .await
}
#[tauri::command]
pub async fn rdp_action(
    window: WebviewWindow,
    target: Target,
    generation: u32,
    action: String,
    fingerprint: Option<String>,
) -> Result<()> {
    ui(window, move |_| {
        let v = view(target)?;
        if v.shared.generation.load(Ordering::Acquire) != generation {
            return Err("远程连接已更换".into());
        }
        match action.as_str() {
            "trust" | "reject" => {
                let mut pending = v.shared.challenge.lock().unwrap();
                if pending
                    .as_ref()
                    .is_none_or(|p| Some(&p.fingerprint) != fingerprint.as_ref())
                {
                    return Err("证书验证已过期".into());
                }
                if let Some(p) = pending.take() {
                    let _ = p.answer.send(action == "trust");
                }
                Ok(())
            }
            "release" => {
                v.release(true);
                Ok(())
            }
            "win" => v.send_chord(&[0xe05b]),
            "sas" => v.send_chord(&[0x1d, 0x38, 0xe053]),
            _ => Err("未知远程桌面操作".into()),
        }
    })
    .await
}
#[tauri::command]
pub async fn rdp_close(window: WebviewWindow, target: Target) -> Result<()> {
    ui(window, move |_| {
        if let Some(v) = VIEWS.with(|m| m.borrow_mut().remove(&target)) {
            v.close();
        }
        Ok(())
    })
    .await
}
