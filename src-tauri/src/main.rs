#![windows_subsystem = "windows"]
mod agent;
mod clipboard;
mod connections;
mod extensions;
mod local_ip;
mod logs;
mod observe;
mod rdp;
mod runtime;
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
    LogError {
        manual: bool,
    },
    End {
        error: Option<String>,
    },
}

// A single channel preserves order across binary output and JSON control events.
// The first four bytes of a data frame are its little-endian ACK sequence number.
fn frame(event: &Event) -> tauri::Result<InvokeResponseBody> {
    match event {
        Event::Bytes(seq, bytes) => {
            let mut data = Vec::with_capacity(4 + bytes.len());
            data.extend_from_slice(&seq.to_le_bytes());
            data.extend_from_slice(bytes);
            Ok(InvokeResponseBody::Raw(data))
        }
        Event::Trust(algorithm, fingerprint) => Control::Trust {
            algorithm: algorithm.clone(),
            fingerprint: fingerprint.clone(),
        }
        .body(),
        Event::Ready => Control::Ready.body(),
        Event::End(error) => Control::End {
            error: error.clone(),
        }
        .body(),
    }
}

#[test]
fn terminal_channel_preserves_sequence_and_arbitrary_bytes() {
    let bytes: Vec<_> = (0..=255).cycle().take(32768).collect();
    let InvokeResponseBody::Raw(raw) = frame(&Event::Bytes(0x12345678, bytes.clone())).unwrap()
    else {
        panic!("terminal output must bypass JSON serialization");
    };
    assert_eq!(&raw[..4], &[0x78, 0x56, 0x34, 0x12]);
    assert_eq!(raw[4..], bytes);
    assert!(
        matches!(frame(&Event::Ready), Ok(InvokeResponseBody::Json(s)) if s == r#"{"type":"ready"}"#)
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
    logs: State<'_, logs::Logs>,
    name: Option<String>,
    hub: State<'_, observe::Hub>,
) -> Result<()> {
    let secret = login_secret(&store, &config, secret, saved).await?;
    let logs = logs.inner().clone();
    let key = (target.session, target.attempt);
    let (name, auto) = logs::device(&config, name.as_deref().unwrap_or(""));
    let dest: Target = target.into();
    let tap = hub.tap(dest, matches!(config, Config::Terminal { .. }));
    let send = session_channel(channel, logs, key, (name, auto));
    state.connect(
        dest,
        size,
        config,
        secret,
        store.inner().clone(),
        move |event| {
            tap(&event);
            send(event)
        },
    )
}

fn session_channel(
    channel: Channel,
    logs: logs::Logs,
    key: (u32, u32),
    (name, auto): (String, bool),
) -> impl Fn(Event) -> bool + Send + Sync + 'static {
    move |e| {
        // The IPC frame owns its prefixed buffer. Reuse the original output
        // allocation for the asynchronous transcript without another copy.
        let body = frame(&e);
        match e {
            Event::Ready => {
                let errors = channel.clone();
                logs.begin(
                    key,
                    name.clone(),
                    auto,
                    Box::new(move |manual| {
                        let _ = Control::LogError { manual }
                            .body()
                            .and_then(|body| errors.send(body));
                    }),
                );
            }
            Event::Bytes(_, bytes) => logs.data(key, bytes),
            Event::End(_) => logs.end(key),
            Event::Trust(..) => {}
        }
        body.and_then(|body| channel.send(body)).is_ok()
    }
}
#[tauri::command]
fn input(
    state: State<Sessions>,
    hub: State<observe::Hub>,
    target: Target,
    seq: u32,
    bytes: Vec<u8>,
) -> Result<()> {
    hub.manual(target, || state.input(target, seq, bytes))
}
#[tauri::command]
fn resize(state: State<Sessions>, target: Address, cols: u16, rows: u16) -> Result<()> {
    state.resize(target.into(), cols, rows)
}
#[tauri::command]
fn ack(
    state: State<Sessions>,
    hub: State<observe::Hub>,
    target: Target,
    seq: u32,
    prompt: Option<String>,
) -> Result<()> {
    state.ack(target, seq)?;
    hub.ack(target, seq, prompt.unwrap_or_default());
    Ok(())
}
#[tauri::command]
async fn stop(app: tauri::AppHandle, target: Address, remove: bool) -> Result<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let dest: Target = target.into();
        app.state::<Sessions>().stop(dest, remove)?;
        if remove {
            app.state::<observe::Hub>().forget(dest.session);
        }
        Ok(())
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
        .manage(observe::Hub::default())
        .manage(runtime::Runs::default())
        .manage(extensions::Workers::default())
        .manage(agent::Agent(tokio::sync::watch::channel(0).0))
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
            app.manage(logs::Logs::new(store.clone())?);
            app.manage(store);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            observe::get_session_history,
            observe::history_attempts,
            observe::execute_command,
            observe::get_command,
            observe::read_command_output,
            observe::command_risk,
            runtime::start_run,
            runtime::stop_run,
            runtime::model_step,
            runtime::task_storage,
            runtime::export_file,
            runtime::extend_run,
            extensions::bridge,
            extensions::close_bridge,
            extensions::library,
            extensions::library_document,
            extensions::pick_source,
            extensions::python_info,
            agent::load_agent,
            agent::save_agent,
            agent::ask_agent,
            agent::stop_agent,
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
            open_repository,
            relocate_repository,
            ports,
            local_fonts,
            clipboard::clipboard_text,
            local_ip::usg0_ipv4,
            logs::set_recording,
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
                app.state::<Sessions>().shutdown();
                app.state::<logs::Logs>().shutdown()
            }
        });
}
