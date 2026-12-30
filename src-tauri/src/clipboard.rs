use shellmind_core::Result;
use windows_sys::Win32::System::{
    DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
    Memory::{GlobalLock, GlobalSize, GlobalUnlock},
};

#[tauri::command]
pub async fn clipboard_text() -> Result<String> {
    tauri::async_runtime::spawn_blocking(read_text)
        .await
        .map_err(|_| "读取剪贴板失败")?
}

fn read_text() -> Result<String> {
    const CF_UNICODETEXT: u32 = 13;
    for _ in 0..5 {
        // Another application may still be publishing its clipboard formats.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } == 0 {
            std::thread::sleep(std::time::Duration::from_millis(8));
            continue;
        }
        // The clipboard owns the HGLOBAL. Copy only its bounded UTF-16 text
        // while locked and close it even when the clipboard has no text.
        unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT);
            let mut text = String::new();
            if !handle.is_null() {
                let len = GlobalSize(handle) / 2;
                let ptr = GlobalLock(handle).cast::<u16>();
                if !ptr.is_null() {
                    let units = std::slice::from_raw_parts(ptr, len);
                    text = decode(units);
                    GlobalUnlock(handle);
                }
            }
            CloseClipboard();
            return Ok(text);
        }
    }
    Err("剪贴板正忙".into())
}
fn decode(units: &[u16]) -> String {
    let end = units.iter().position(|&v| v == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[test]
fn clipboard_text_preserves_unicode_and_newlines_without_padding() {
    let units: Vec<_> = "交换机😀\r\n第二行\0padding".encode_utf16().collect();
    assert_eq!(decode(&units), "交换机😀\r\n第二行");
    assert_eq!(decode(&[65, 66]), "AB");
}
