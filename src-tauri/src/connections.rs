use shellmind_core::{Result, config::*};
use std::{io::Write, path::PathBuf, process::Command};
use tauri::State;

#[tauri::command]
pub fn catalog(store: State<Store>) -> Result<Catalog> {
    store.catalog()
}
#[tauri::command]
pub fn save_profile(store: State<Store>, profile: Profile) -> Result<Profile> {
    store.save(profile)
}
#[tauri::command]
pub fn delete_profile(store: State<Store>, id: i64, version: i64) -> Result<()> {
    store.delete(id, version)
}
#[tauri::command]
pub fn create_folder(store: State<Store>, parent: i64, name: String) -> Result<i64> {
    store.folder(parent, name)
}
#[tauri::command]
pub async fn ports() -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(shellmind_core::ports)
        .await
        .map_err(|_| "串口枚举失败")?
}
#[tauri::command]
pub async fn choose_key() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("选择本地 SSH 私钥")
        .pick_file()
        .await
        .map(|f| f.path().to_string_lossy().into_owned())
}
fn settings(config: &Config) -> Result<Vec<u8>> {
    config.validate()?;
    let Config::RDP {
        host,
        port,
        user,
        resolution,
        fullscreen,
    } = config
    else {
        return Err("需要远程桌面配置".into());
    };
    let addr = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let mut data = format!(
        "full address:s:{addr}:{port}\r\nusername:s:{user}\r\nprompt for credentials:i:1\r\nscreen mode id:i:{}\r\n",
        if *fullscreen { 2 } else { 1 }
    );
    if !fullscreen {
        if let Some((w, h)) = resolution.split_once('x') {
            data += &format!("desktopwidth:i:{w}\r\ndesktopheight:i:{h}\r\n")
        } else {
            data += "dynamic resolution:i:1\r\n"
        }
    }
    Ok("\u{feff}"
        .encode_utf16()
        .chain(data.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect())
}
#[tauri::command]
pub fn launch_rdp(config: Config) -> Result<()> {
    let data = settings(&config)?;
    let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法找到 Windows")?)
        .join("System32/mstsc.exe");
    let mut f = tempfile::Builder::new()
        .prefix("shellmind-")
        .suffix(".rdp")
        .tempfile()
        .map_err(|_| "无法创建远程桌面配置")?;
    f.write_all(&data).map_err(|_| "远程桌面参数写入失败")?;
    let path = f.into_temp_path();
    let mut child = Command::new(exe)
        .arg(&path)
        .spawn()
        .map_err(|_| "无法启动 Windows 远程桌面客户端")?;
    std::thread::spawn(move || {
        let _ = child.wait();
        drop(path)
    });
    Ok(())
}

#[test]
fn rdp_fields() {
    let sample = |user: &str| Config::RDP {
        host: "::1".into(),
        port: 3390,
        user: user.into(),
        resolution: "1280x720".into(),
        fullscreen: false,
    };
    let bytes = settings(&sample("用户")).unwrap();
    let s = String::from_utf16(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        s.contains("[::1]:3390")
            && s.contains("desktopwidth:i:1280")
            && s.contains("username:s:用户")
    );
    assert!(settings(&sample("u\r\nother")).is_err());
}
