use shellmind_core::{Result, config::*};

use tauri::State;

#[tauri::command]
pub fn catalog(store: State<Store>) -> Result<Catalog> {
    store.catalog()
}
#[tauri::command]
pub fn save_profile(
    store: State<Store>,
    profile: Profile,
    secret: Option<String>,
) -> Result<SavedProfile> {
    store.save_with_secret(profile, secret)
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
