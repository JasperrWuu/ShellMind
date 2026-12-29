#![windows_subsystem = "windows"]
mod connections;
mod rdp;
use connections::*;
use serde::{Deserialize, Serialize};
use shellmind_core::config::{Config, Repository, SavedLogin, Store};
use shellmind_core::{Event, Result, Sessions, Target};
use tauri::{
    Manager, State,
    ipc::{Channel, InvokeResponseBody, IpcResponse},
};

unsafe extern "C" {
    fn sm_window_corners(window: *mut std::ffi::c_void, fullscreen: bool) -> bool;
}

#[tauri::command]
fn double_click_time() -> u32 {
    unsafe extern "system" {
        fn GetDoubleClickTime() -> u32;
    }
    // Respect the user's Windows double-click speed before executing a command.
    unsafe { GetDoubleClickTime() }
}

fn update_corners(window: &tauri::Window) {
    if let (Ok(hwnd), Ok(fullscreen)) = (window.hwnd(), window.is_fullscreen()) {
        // Resize events and setup run on the owning UI thread.
        unsafe { sm_window_corners(hwnd.0, fullscreen) };
    }
}
#[derive(Deserialize)]
struct Address {
    session: u32,
    attempt: u32,
}
impl From<Address> for Target {
    fn from(a: Address) -> Self {
        Target {
            session: a.session,
            attempt: a.attempt,
        }
    }
}
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Control {
    Trust {
        algorithm: String,
        fingerprint: String,
    },
    Ready,
    End {
        error: Option<String>,
    },
}

// A single channel preserves order across binary output and JSON control events.
// The first four bytes of a data frame are its little-endian ACK sequence number.
fn frame(event: Event) -> tauri::Result<InvokeResponseBody> {
    match event {
        Event::Bytes(seq, bytes) => {
            let mut data = Vec::with_capacity(4 + bytes.len());
            data.extend_from_slice(&seq.to_le_bytes());
            data.extend_from_slice(&bytes);
            Ok(InvokeResponseBody::Raw(data))
        }
        Event::Trust(algorithm, fingerprint) => Control::Trust {
            algorithm,
            fingerprint,
        }
        .body(),
        Event::Ready => Control::Ready.body(),
        Event::End(error) => Control::End { error }.body(),
    }
}

#[test]
fn terminal_channel_preserves_sequence_and_arbitrary_bytes() {
    let bytes: Vec<_> = (0..=255).cycle().take(32768).collect();
    let InvokeResponseBody::Raw(raw) = frame(Event::Bytes(0x12345678, bytes.clone())).unwrap()
    else {
        panic!("terminal output must bypass JSON serialization");
    };
    assert_eq!(&raw[..4], &[0x78, 0x56, 0x34, 0x12]);
    assert_eq!(raw[4..], bytes);
    assert!(
        matches!(frame(Event::Ready), Ok(InvokeResponseBody::Json(s)) if s == r#"{"type":"ready"}"#)
    );
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn open(
    state: State<'_, Sessions>,
    target: Address,
    size: (u16, u16),
    config: Config,
    secret: Option<String>,
    saved: Option<SavedLogin>,
    store: State<'_, Repository>,
    channel: Channel,
) -> Result<()> {
    let secret = login_secret(&store, &config, secret, saved).await?;
    state.connect(
        target.into(),
        size,
        config,
        secret,
        store.inner().clone(),
        move |e| frame(e).and_then(|body| channel.send(body)).is_ok(),
    )
}
#[tauri::command]
fn input(state: State<Sessions>, target: Address, seq: u32, bytes: Vec<u8>) -> Result<()> {
    state.input(target.into(), seq, bytes)
}
#[tauri::command]
fn resize(state: State<Sessions>, target: Address, cols: u16, rows: u16) -> Result<()> {
    state.resize(target.into(), cols, rows)
}
#[tauri::command]
fn ack(state: State<Sessions>, target: Address, seq: u32) -> Result<()> {
    state.ack(target.into(), seq)
}
#[tauri::command]
async fn stop(app: tauri::AppHandle, target: Address, remove: bool) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Sessions>().stop(target.into(), remove)
    })
    .await
    .map_err(|_| "无法清理会话")?
}
#[tauri::command]
fn answer(state: State<Sessions>, target: Address, accept: bool) -> Result<()> {
    state.answer(target.into(), accept)
}
fn main() {
    tauri::Builder::default()
        .manage(Sessions::default())
        .on_window_event(|window, event| {
            if matches!(
                event,
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
            ) {
                update_corners(window);
            }
        })
        .setup(|app| {
            if let Some(main) = app.get_webview_window("main") {
                update_corners(&main.as_ref().window());
            }
            let base = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&base)?;
            let store = Repository::Managed(base);
            store
                .with_store(Store::init)
                .map_err(std::io::Error::other)?;
            app.manage(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open,
            input,
            resize,
            ack,
            stop,
            answer,
            catalog,
            save_profile,
            delete_profile,
            create_folder,
            rename_folder,
            delete_folder,
            load_appearance,
            save_appearance,
            repository_path,
            relocate_repository,
            ports,
            local_fonts,
            double_click_time,
            choose_key,
            rdp::rdp_open,
            rdp::rdp_view,
            rdp::rdp_close
        ])
        .build(tauri::generate_context!())
        .expect("ShellMind startup failed")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                rdp::cleanup();
                app.state::<Sessions>().shutdown()
            }
        });
}
