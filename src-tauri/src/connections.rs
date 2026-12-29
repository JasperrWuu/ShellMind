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
    store: &Store,
    op: impl FnOnce(&Store) -> Result<T> + Send + 'static,
) -> Result<T> {
    let store = store.clone();
    tauri::async_runtime::spawn_blocking(move || op(&store))
        .await
        .map_err(|_| "会话存储任务失败")?
}

pub async fn login_secret(
    store: &Store,
    config: &Config,
    secret: Option<String>,
    saved: Option<SavedLogin>,
) -> Result<String> {
    if saved.is_none() || secret.is_some() {
        return store.login_secret(config, secret, saved);
    }
    let config = config.clone();
    with_store(store, move |s| s.login_secret(&config, secret, saved)).await
}

#[tauri::command]
pub async fn catalog(store: State<'_, Store>) -> Result<Catalog> {
    with_store(&store, Store::catalog).await
}
#[tauri::command]
pub async fn save_profile(
    store: State<'_, Store>,
    profile: Profile,
    secret: Option<String>,
) -> Result<SavedProfile> {
    with_store(&store, move |s| s.save_with_secret(profile, secret)).await
}
#[tauri::command]
pub async fn delete_profile(store: State<'_, Store>, id: i64, version: i64) -> Result<()> {
    with_store(&store, move |s| s.delete(id, version)).await
}
#[tauri::command]
pub async fn create_folder(store: State<'_, Store>, parent: i64, name: String) -> Result<i64> {
    with_store(&store, move |s| s.folder(parent, name)).await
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
