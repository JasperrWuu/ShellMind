use super::{Config, Result};

// Bind each DPAPI blob to its profile and login destination. Moving the session
// or changing the display resolution must not change this binding.
pub(super) fn binding(id: i64, config: &Config) -> Result<Vec<u8>> {
    let login = match config {
        Config::SSH {
            host,
            port,
            user,
            key,
        } => ("SSH", host, port, user, key.as_deref()),
        Config::RDP {
            host, port, user, ..
        } => ("RDP", host, port, user, None),
        Config::Telnet { host, port, user } => ("Telnet", host, port, user, None),
        _ => return Ok(vec![]),
    };
    serde_json::to_vec(&("ShellMind/credentials/v1", id, login)).map_err(|_| "配置无效".into())
}

#[cfg(windows)]
fn dpapi(input: &[u8], binding: &[u8], protect: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().map_err(|_| "数据过长")?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }
    let input = blob(input)?;
    let context = blob(binding)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // Both inputs are read-only and live through the call. DPAPI allocates
    // its own output, which must be cleared and freed with LocalFree.
    unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let success = if protect {
            CryptProtectData(&input, null(), &context, null(), null(), flags, &mut output)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &context,
                null(),
                null(),
                flags,
                &mut output,
            )
        };
        if success == 0 || output.pbData.is_null() {
            return Err(if protect {
                "Windows 无法加密保存密码"
            } else {
                "无法读取此会话的密码，请重新输入并保存"
            }
            .into());
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let data = bytes.to_vec();
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}

#[cfg(not(windows))]
fn dpapi(_: &[u8], _: &[u8], _: bool) -> Result<Vec<u8>> {
    Err("此平台不支持 Windows 密码保护".into())
}

pub(super) fn protect(secret: &str, context: &[u8]) -> Result<Vec<u8>> {
    if context.is_empty() || secret.contains('\0') {
        return Err("此会话不能保存该密码".into());
    }
    dpapi(secret.as_bytes(), context, true)
}

pub(super) fn unprotect(data: &[u8], context: &[u8]) -> Result<String> {
    String::from_utf8(dpapi(data, context, false)?).map_err(|_| "密码无效，请重新输入并保存".into())
}
