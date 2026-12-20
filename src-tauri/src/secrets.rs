//! Secret storage with two Windows layers and zero plaintext:
//!
//! 1. **OS Credential Manager** (via the `keyring` crate) — primary.
//! 2. **DPAPI-encrypted file** (`secrets.json` in the app data dir) — fallback
//!    when the Credential Manager is unavailable. DPAPI (`CryptProtectData`)
//!    encrypts per-user with a Windows-managed key: the file is useless
//!    outside the user's account, and the app never holds a plaintext key
//!    on disk.

#[cfg(windows)]
use crate::AppHandle;

#[cfg(windows)]
fn entry(account: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("BytwCode", account).ok()
}

// ---------- DPAPI (Windows) ----------

#[cfg(windows)]
mod dpapi {
    use base64::Engine;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    /// Encrypts to a `dpapi:<base64>` blob, decryptable only by this Windows
    /// user on this machine.
    pub fn protect(plain: &str) -> Result<String, String> {
        unsafe {
            let bytes = plain.as_bytes();
            let input = CRYPT_INTEGER_BLOB {
                cbData: bytes.len() as u32,
                pbData: bytes.as_ptr() as *mut u8,
            };
            let mut out = CRYPT_INTEGER_BLOB::default();
            CryptProtectData(&input, PWSTR::null(), None, None, None, 0, &mut out)
                .map_err(|e| format!("dpapi protect: {e}"))?;
            let slice = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
            let encoded = base64::engine::general_purpose::STANDARD.encode(slice);
            let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
            Ok(format!("dpapi:{encoded}"))
        }
    }

    pub fn unprotect(stored: &str) -> Result<String, String> {
        let b64 = stored.strip_prefix("dpapi:").ok_or("not a dpapi blob")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| format!("dpapi decode: {e}"))?;
        unsafe {
            let input = CRYPT_INTEGER_BLOB {
                cbData: bytes.len() as u32,
                pbData: bytes.as_ptr() as *mut u8,
            };
            let mut out = CRYPT_INTEGER_BLOB::default();
            CryptUnprotectData(&input, PWSTR::null(), None, None, None, 0, &mut out)
                .map_err(|e| format!("dpapi unprotect: {e}"))?;
            let s = String::from_utf8_lossy(std::slice::from_raw_parts(
                out.pbData,
                out.cbData as usize,
            ))
            .to_string();
            let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
            Ok(s)
        }
    }
}

// ---------- Encrypted fallback file ----------

#[cfg(windows)]
fn secrets_file(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(crate::store::data_dir(app)?.join("secrets.json"))
}

#[cfg(windows)]
fn load_map(app: &AppHandle) -> std::collections::BTreeMap<String, String> {
    let Ok(path) = secrets_file(app) else { return Default::default() };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Default::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

#[cfg(windows)]
fn save_map(
    app: &AppHandle,
    map: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let path = secrets_file(app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("secrets dir: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("secrets write: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("secrets rename: {e}"))
}

#[cfg(windows)]
fn remove_stored(app: &AppHandle, account: &str) -> Result<(), String> {
    let mut map = load_map(app);
    if map.remove(account).is_some() {
        save_map(app, &map)?;
    }
    Ok(())
}

// ---------- Public API ----------

/// Stores a secret: Credential Manager first, DPAPI-encrypted file as the
/// fallback. Never writes plaintext to disk. An empty value deletes the
/// stored secret from both layers.
pub fn set(app: &AppHandle, account: &str, value: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        if value.is_empty() {
            if let Some(e) = entry(account) {
                let _ = e.delete_credential();
            }
            remove_stored(app, account)?;
            return Ok(());
        }
        if let Some(e) = entry(account) {
            if e.set_password(value).is_ok() {
                // Clean up any stale fallback entry for this account.
                let _ = remove_stored(app, account);
                return Ok(());
            }
        }
        // Credential Manager unavailable — DPAPI-encrypt into the file.
        let blob = dpapi::protect(value)?;
        let mut map = load_map(app);
        map.insert(account.to_string(), blob);
        save_map(app, &map)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, account, value);
        Err("OS credential store is unavailable on this platform".to_string())
    }
}

/// Reads a secret: Credential Manager first, then the DPAPI fallback file.
pub fn get(app: &AppHandle, account: &str) -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(e) = entry(account) {
            if let Ok(s) = e.get_password() {
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        let map = load_map(app);
        match map.get(account) {
            Some(blob) => match dpapi::unprotect(blob) {
                Ok(v) if !v.is_empty() => Some(v),
                _ => None,
            },
            None => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, account);
        None
    }
}
