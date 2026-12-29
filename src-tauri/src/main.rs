#![windows_subsystem = "windows"]
mod connections;
mod rdp;
use connections::*;
use serde::{Deserialize, Serialize};
use shellmind_core::config::{Config, SavedLogin, Store};
use shellmind_core::{Event, Result, Sessions, Target};
use tauri::{Manager, State, ipc::Channel};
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
enum Frame {
    Trust {
        algorithm: String,
        fingerprint: String,
    },
    Ready,
    Data {
        seq: u32,
        bytes: Vec<u8>,
    },
    End {
        error: Option<String>,
    },
}
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn open(
    state: State<Sessions>,
    target: Address,
    size: (u16, u16),
    config: Config,
    secret: Option<String>,
    saved: Option<SavedLogin>,
    store: State<Store>,
    channel: Channel<Frame>,
) -> Result<()> {
    let secret = store.login_secret(&config, secret, saved)?;
    state.connect(
        target.into(),
        size,
        config,
        secret,
        store.inner().clone(),
        move |e| {
            channel
                .send(match e {
                    Event::Trust(algorithm, fingerprint) => Frame::Trust {
                        algorithm,
                        fingerprint,
                    },
                    Event::Ready => Frame::Ready,
                    Event::Bytes(seq, bytes) => Frame::Data { seq, bytes },
                    Event::End(error) => Frame::End { error },
                })
                .is_ok()
        },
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
        .setup(|app| {
            let base = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&base)?;
            let store = Store(base.join("shellmind.db"));
            store.init().map_err(std::io::Error::other)?;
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
            ports,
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
