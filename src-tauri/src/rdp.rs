//! Each control lives on the main STA, keyed by a single connection attempt.
use shellmind_core::{
    Result,
    config::{Config, Repository, SavedLogin},
};
use std::{cell::RefCell, collections::HashMap, ffi::c_void, ptr::null_mut};
use tauri::{
    WebviewWindow,
    ipc::{InvokeResponseBody, IpcResponse},
};

unsafe extern "C" {
    fn sm_create(parent: *mut c_void, out: *mut *mut c_void) -> i32;
    fn sm_connect(
        d: *mut c_void,
        server: *const u16,
        port: i32,
        domain: *const u16,
        user: *const u16,
        password: *const u16,
        w: i32,
        h: i32,
        follow_window: bool,
    ) -> i32;
    fn sm_state(d: *mut c_void, focus: bool, focused: *mut bool) -> i32;
    fn sm_rect(d: *mut c_void, x: i32, y: i32, w: i32, h: i32, clip: *const i32) -> i32;
    fn sm_preview(
        d: *mut c_void,
        visit: unsafe extern "C" fn(i32, i32, *const u8, *mut c_void),
        context: *mut c_void,
    );
    fn sm_release(d: *mut c_void);
    #[cfg(test)]
    fn sm_probe_shortcuts() -> bool;
    #[cfg(test)]
    fn sm_probe(parent: *mut c_void) -> i32;
    #[cfg(test)]
    fn sm_probe_corners(parent: *mut c_void) -> bool;
}
// Left, top, exclusive right/bottom and corner radius, in host pixels.
type MenuClip = [i32; 5];
#[derive(serde::Serialize)]
struct FocusResult {
    state: i32,
    focused: bool,
}
struct Desktop(*mut c_void);
impl Desktop {
    fn place(&self, [x, y, w, h]: [i32; 4], clip: Option<MenuClip>) -> Result<()> {
        let region = clip.as_ref().map_or(std::ptr::null(), |r| r.as_ptr());
        let code = unsafe { sm_rect(self.0, x, y, w, h, region) };
        if code < 0 {
            return Err(format!("无法显示远程桌面窗口 (0x{code:08X})"));
        }
        Ok(())
    }

    fn preview(&self) -> Vec<u8> {
        // The native bitmap only lives for this synchronous callback.
        unsafe extern "C" fn copy(w: i32, h: i32, rgba: *const u8, context: *mut c_void) {
            let frame = unsafe { &mut *context.cast::<Vec<u8>>() };
            let len = w as usize * h as usize * 4;
            frame.reserve_exact(12 + len);
            frame.extend_from_slice(&[0; 4]); // connection state, filled after capture
            frame.extend_from_slice(&w.to_le_bytes());
            frame.extend_from_slice(&h.to_le_bytes());
            frame.extend_from_slice(unsafe { std::slice::from_raw_parts(rgba, len) });
        }
        let mut frame = Vec::new();
        unsafe { sm_preview(self.0, copy, std::ptr::from_mut(&mut frame).cast()) };
        frame
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe { sm_release(self.0) }
    }
}
type Target = (u32, u32);
thread_local! {static DESKTOPS:RefCell<HashMap<Target,Desktop>>=RefCell::new(HashMap::new());}
pub fn cleanup() {
    DESKTOPS.with(|map| map.borrow_mut().clear())
}
fn check(code: i32) -> Result<()> {
    if code < 0 {
        Err(format!(
            "无法打开内嵌远程桌面，请检查 Windows RDP 控件 (0x{code:08X})"
        ))
    } else {
        Ok(())
    }
}
async fn ui<T: Send + 'static>(
    w: WebviewWindow,
    op: impl FnOnce(WebviewWindow) -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = tauri::async_runtime::channel(1);
    let handle = w.clone();
    w.run_on_main_thread(move || {
        let _ = tx.try_send(op(handle));
    })
    .map_err(|_| "窗口不可用")?;
    let mut rx = rx;
    rx.recv().await.ok_or("远程桌面已关闭")?
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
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
    rect: [i32; 4],
    clip: Option<MenuClip>,
) -> Result<()> {
    config.validate()?;
    let secret = crate::connections::login_secret(&store, &config, secret, saved).await?;
    let Config::RDP {
        host,
        user,
        port,
        resolution,
        ..
    } = config
    else {
        return Err("需要远程桌面配置".into());
    };
    if secret.contains('\0') {
        return Err("密码包含无效字符".into());
    }
    ui(window, move |win| {
        if DESKTOPS
            .with(|map| map.borrow().keys().any(|t| t.0 == target.0) || map.borrow().len() >= 32)
        {
            return Err("远程桌面仍在运行".into());
        }
        let parent = win.hwnd().map_err(|_| "无法获取主窗口")?;
        let (width, height) = resolution
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .unwrap_or(size);
        let (domain, login) = user.split_once('\\').unwrap_or(("", &user));
        let mut raw = null_mut();
        // sm_create returns a unique owner on success. No pointers cross the IPC boundary.
        unsafe { check(sm_create(parent.0, &mut raw))? };
        let d = Desktop(raw);
        d.place(rect, clip)?;
        let mut password = wide(&secret);
        let code = unsafe {
            sm_connect(
                d.0,
                wide(&host).as_ptr(),
                port.into(),
                wide(domain).as_ptr(),
                wide(login).as_ptr(),
                password.as_ptr(),
                // Match the native display-update channel's even width, including at fractional DPI.
                width.clamp(640, 8192) & !1,
                height.clamp(480, 8192),
                resolution == "auto",
            )
        };
        password.fill(0);
        check(code)?;
        DESKTOPS.with(|map| map.borrow_mut().insert(target, d));
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn rdp_view(
    window: WebviewWindow,
    target: Target,
    rect: [i32; 4],
    clip: Option<MenuClip>,
    modal: Option<bool>,
    focus: Option<bool>,
) -> Result<InvokeResponseBody> {
    ui(window, move |_| {
        DESKTOPS.with(|map| {
            let map = map.borrow();
            let d = map.get(&target).ok_or("远程桌面已关闭")?;
            // Capture is a read, not a hide. The webview acknowledges the
            // painted canvas with a separate zero-size placement.
            let mut frame = if modal == Some(true) && rect == [0; 4] {
                d.preview()
            } else {
                d.place(rect, clip)?;
                Vec::new()
            };
            let restore = focus == Some(true) && rect[2] > 0 && rect[3] > 0 && clip.is_none();
            let mut focused = false;
            let state = unsafe { sm_state(d.0, restore, &mut focused) };
            if !frame.is_empty() {
                frame[..4].copy_from_slice(&state.to_le_bytes());
                Ok(InvokeResponseBody::Raw(frame))
            } else if restore {
                FocusResult { state, focused }
                    .body()
                    .map_err(|error| error.to_string())
            } else {
                Ok(InvokeResponseBody::Json(state.to_string()))
            }
        })
    })
    .await
}
#[tauri::command]
pub async fn rdp_close(window: WebviewWindow, target: Target) -> Result<()> {
    ui(window, move |_| {
        DESKTOPS.with(|map| map.borrow_mut().remove(&target));
        Ok(())
    })
    .await
}
#[test]
fn windows_key_chords_and_focus_queues() {
    assert!(unsafe { sm_probe_shortcuts() });
}

#[test]
#[ignore = "needs Windows interactive desktop with mstscax"]
fn create_and_release_control() {
    let app = tauri::Builder::default()
        .any_thread()
        .build(tauri::generate_context!())
        .unwrap();
    let mut config = app.config().app.windows[0].clone();
    config.label = "rdp-test".into();
    config.url = tauri::WebviewUrl::External("about:blank".parse().unwrap());
    config.visible = false;
    let window = tauri::WebviewWindowBuilder::from_config(&app, &config)
        .unwrap()
        .build()
        .unwrap();
    crate::update_corners(&window.as_ref().window());
    assert!(unsafe { sm_probe_corners(window.hwnd().unwrap().0) });
    assert_eq!(window.outer_size().unwrap(), window.inner_size().unwrap());
    check(unsafe { sm_probe(window.hwnd().unwrap().0) }).unwrap()
}
