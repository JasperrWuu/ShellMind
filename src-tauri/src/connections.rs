use shellmind_core::{Result, config::*};

use tauri::State;

#[tauri::command]
pub async fn local_fonts() -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(font_families)
        .await
        .map_err(|_| "无法读取本机字体".into())
}

fn font_families() -> Vec<String> {
    use std::{collections::BTreeSet, ffi::c_void};
    unsafe extern "C" {
        fn sm_fonts(visit: extern "C" fn(*const u16, i32, *mut c_void), ctx: *mut c_void);
    }
    extern "C" fn collect(name: *const u16, len: i32, ctx: *mut c_void) {
        // EnumFontFamiliesExW calls synchronously with a bounded LOGFONT face name.
        let fonts = unsafe { &mut *ctx.cast::<BTreeSet<String>>() };
        let text = unsafe { std::slice::from_raw_parts(name, len as usize) };
        fonts.insert(String::from_utf16_lossy(text));
    }
    let mut fonts = BTreeSet::<String>::new();
    unsafe { sm_fonts(collect, std::ptr::from_mut(&mut fonts).cast()) };
    fonts.into_iter().collect()
}

#[test]
fn enumerates_installed_font_families() {
    let names = font_families();
    assert!(!names.is_empty());
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(names.iter().all(|name| !name.starts_with('@')));
}

// SQLite may wait for a lock. Keep disk and DPAPI work off both the window
// thread and the async executor that schedules live desktop updates.
async fn with_store<T: Send + 'static>(
    store: &Repository,
    op: impl FnOnce(&Store) -> Result<T> + Send + 'static,
) -> Result<T> {
    let store = store.clone();
    tauri::async_runtime::spawn_blocking(move || store.with_store(op))
        .await
        .map_err(|_| "会话存储任务失败")?
}

pub async fn login_secret(
    store: &Repository,
    config: &Config,
    secret: Option<String>,
    saved: Option<SavedLogin>,
) -> Result<String> {
    if saved.is_none() || secret.is_some() {
        return Ok(secret.unwrap_or_default());
    }
    let config = config.clone();
    with_store(store, move |s| s.login_secret(&config, secret, saved)).await
}

#[tauri::command]
pub async fn catalog(store: State<'_, Repository>) -> Result<Catalog> {
    with_store(&store, Store::catalog).await
}
#[tauri::command]
pub async fn save_profile(
    store: State<'_, Repository>,
    profile: Profile,
    secret: Option<String>,
) -> Result<SavedProfile> {
    with_store(&store, move |s| s.save_with_secret(profile, secret)).await
}
#[tauri::command]
pub async fn delete_profile(store: State<'_, Repository>, id: i64, version: i64) -> Result<()> {
    with_store(&store, move |s| s.delete(id, version)).await
}
#[tauri::command]
pub async fn create_folder(store: State<'_, Repository>, parent: i64, name: String) -> Result<i64> {
    with_store(&store, move |s| s.folder(parent, name)).await
}
#[tauri::command]
pub async fn rename_folder(
    store: State<'_, Repository>,
    id: i64,
    parent: i64,
    original: String,
    name: String,
) -> Result<()> {
    with_store(&store, move |s| {
        s.rename_folder(id, parent, &original, name)
    })
    .await
}
#[tauri::command]
pub async fn delete_folder(
    store: State<'_, Repository>,
    id: i64,
    parent: i64,
    original: String,
) -> Result<()> {
    with_store(&store, move |s| s.delete_folder(id, parent, &original)).await
}
#[tauri::command]
pub async fn load_appearance(store: State<'_, Repository>) -> Result<Option<String>> {
    with_store(&store, Store::appearance).await
}
#[tauri::command]
pub async fn save_appearance(
    store: State<'_, Repository>,
    expected: Option<String>,
    json: String,
) -> Result<()> {
    with_store(&store, move |s| {
        s.save_appearance(expected.as_deref(), json)
    })
    .await
}
#[tauri::command]
pub async fn repository_path(store: State<'_, Repository>) -> Result<String> {
    with_store(&store, |s| {
        s.0.parent()
            .map(|p| p.to_string_lossy().into_owned())
            .ok_or("找不到仓库位置".into())
    })
    .await
}
#[tauri::command]
pub async fn open_repository(store: State<'_, Repository>) -> Result<()> {
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    // Resolve the current repository in Rust. The webview cannot supply an
    // arbitrary path or arguments. Release the repository lock before opening.
    let folder = with_store(&store, |s| {
        s.0.parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_owned())
            .ok_or("找不到仓库文件夹".into())
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let path: Vec<_> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                windows_sys::w!("open"),
                path.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if result as isize <= 32 {
            Err("无法打开仓库文件夹".into())
        } else {
            Ok(())
        }
    })
    .await
    .map_err(|_| "无法打开仓库文件夹")?
}
#[tauri::command]
pub async fn relocate_repository(
    window: tauri::WebviewWindow,
    store: State<'_, Repository>,
) -> Result<Option<String>> {
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("选择仓库存放位置")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    let store = store.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        store.relocate(folder.path())?;
        Ok(Some(folder.path().to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| "无法更改仓库位置")?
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
