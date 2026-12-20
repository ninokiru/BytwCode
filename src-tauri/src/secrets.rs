//! Secret storage — three layers, zero plaintext on disk:
//!
//! 1. **OS Credential Manager** (keyring crate) — primary, OS-managed.
//! 2. **AEAD vault** (`secrets.vault.json`) — fallback when the Credential
//!    Manager is unavailable. Every secret is sealed with **XChaCha20-Poly1305**
//!    (random 192-bit nonce per write, account name as AAD — swapping entries
//!    between accounts is detected and rejected) under a random 256-bit master
//!    key that itself is wrapped by DPAPI (`CryptProtectData`, per-user).
//!    AEAD means any tampering with the file fails authentication on read.
//! 3. Legacy `secrets.json` per-account DPAPI blobs are migrated into the
//!    vault transparently on first read, then deleted.
//!
//! Notes on the crypto menu (why these choices):
//! - **XChaCha20-Poly1305** over AES-GCM: 192-bit random nonces make nonce
//!   reuse practically impossible with random generation, and the format is
//!   portable across platforms without AES-NI.
//! - **Ed25519** is already in use where signatures matter: the Tauri updater
//!   signs release artifacts (minisign-compatible).
//! - **Argon2id** becomes relevant when a user-set master passphrase is added
//!   on top of the vault (planned); the vault key today is random, not
//!   password-derived, so no KDF is needed yet.

#[cfg(windows)]
use crate::AppHandle;

#[cfg(windows)]
fn entry(account: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("BytwCode", account).ok()
}

// ---------- DPAPI (Windows) — wraps the vault master key ----------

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

// ---------- AEAD vault (XChaCha20-Poly1305) ----------

#[cfg(windows)]
mod vault {
    use super::dpapi;
    use crate::AppHandle;
    use base64::Engine;
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
    use std::collections::BTreeMap;

    const MASTER_ACCOUNT: &str = "vault-master-key";

    fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
        Ok(crate::store::data_dir(app)?.join("secrets.vault.json"))
    }

    type Map = BTreeMap<String, String>;

    struct Vault {
        /// 32-byte random master key.
        master: [u8; 32],
        /// account -> base64(nonce || ciphertext)
        accounts: Map,
    }

    fn load(app: &AppHandle) -> Result<Vault, String> {
        let raw = std::fs::read_to_string(path(app)?).unwrap_or_default();
        #[derive(serde::Deserialize)]
        struct File {
            master: String,
            #[serde(default)]
            accounts: Map,
        }
        if let Ok(file) = serde_json::from_str::<File>(&raw) {
            let wrapped = dpapi::unprotect(&file.master)?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(wrapped)
                .map_err(|e| format!("vault key decode: {e}"))?;
            let master: [u8; 32] = bytes
                .try_into()
                .map_err(|_| "vault key must be 32 bytes".to_string())?;
            return Ok(Vault { master, accounts: file.accounts });
        }
        Err("no vault yet".to_string())
    }

    fn save(app: &AppHandle, vault: &Vault) -> Result<(), String> {
        let wrapped = dpapi::protect(&base64::engine::general_purpose::STANDARD.encode(vault.master))?;
        let file = serde_json::json!({ "master": wrapped, "accounts": vault.accounts });
        let raw = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
        let p = path(app)?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("vault dir: {e}"))?;
        }
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, raw).map_err(|e| format!("vault write: {e}"))?;
        std::fs::rename(&tmp, &p).map_err(|e| format!("vault rename: {e}"))
    }

    /// Loads or creates the random master key. Keyring first (as plain base64
    /// of the raw key), then an existing vault file, then generate a fresh key
    /// and persist it (keyring preferred, DPAPI-wrapped file as fallback).
    fn master_key(app: &AppHandle) -> Result<[u8; 32], String> {
        // 1. Keyring holds the raw master key.
        if let Some(e) = entry(MASTER_ACCOUNT) {
            if let Ok(b64) = e.get_password() {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&b64) {
                    if let Ok(master) = <[u8; 32]>::try_from(bytes) {
                        return Ok(master);
                    }
                }
            }
        }
        // 2. Existing vault file (DPAPI-wrapped).
        if let Ok(v) = load(app) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(v.master);
            if let Some(e) = entry(MASTER_ACCOUNT) {
                let _ = e.set_password(&b64);
            }
            return Ok(v.master);
        }
        // 3. Fresh random key.
        let mut master = [0u8; 32];
        getrandom::getrandom(&mut master).map_err(|e| format!("random: {e}"))?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(master);
        let persisted = if let Some(e) = entry(MASTER_ACCOUNT) {
            e.set_password(&b64).is_ok()
        } else {
            false
        };
        // Write a vault file too (empty accounts) so the wrapped key exists
        // even if the keyring entry disappears later.
        let vault = Vault { master, accounts: Map::new() };
        save(app, &vault)?;
        if !persisted {
            // Keyring refused — the DPAPI-wrapped copy in the file is the only
            // copy; that is the fallback path working as designed.
        }
        let _ = persisted;
        Ok(master)
    }

    fn seal(master: &[u8; 32], account: &str, plain: &str) -> Result<String, String> {
        let cipher = XChaCha20Poly1305::new(Key::from_slice(master));
        let mut nonce_bytes = [0u8; 24];
        getrandom::getrandom(&mut nonce_bytes).map_err(|e| format!("random: {e}"))?;
        let nonce = XNonce::from_slice(&nonce_bytes);
        let ct = cipher
            .encrypt(
                nonce,
                Payload { msg: plain.as_bytes(), aad: account.as_bytes() },
            )
            .map_err(|e| format!("seal: {e}"))?;
        let mut out = nonce_bytes.to_vec();
        out.extend_from_slice(&ct);
        Ok(base64::engine::general_purpose::STANDARD.encode(out))
    }

    fn open(master: &[u8; 32], account: &str, blob: &str) -> Result<String, String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(blob)
            .map_err(|e| format!("vault decode: {e}"))?;
        if bytes.len() < 25 {
            return Err("vault blob too short".to_string());
        }
        let (nonce_bytes, ct) = bytes.split_at(24);
        let cipher = XChaCha20Poly1305::new(Key::from_slice(master));
        let plain = cipher
            .decrypt(
                XNonce::from_slice(nonce_bytes),
                Payload { msg: ct, aad: account.as_bytes() },
            )
            .map_err(|_| "vault authentication failed (wrong key or tampered data)".to_string())?;
        String::from_utf8(plain).map_err(|_| "vault plaintext not utf8".to_string())
    }

    pub fn set(app: &AppHandle, account: &str, plain: &str) -> Result<(), String> {
        let mut v = load(app).unwrap_or(Vault {
            master: master_key(app)?,
            accounts: Map::new(),
        });
        v.accounts.insert(account.to_string(), seal(&v.master, account, plain)?);
        save(app, &v)
    }

    pub fn get(app: &AppHandle, account: &str) -> Option<String> {
        let mut v = load(app).ok()?;
        let blob = v.accounts.remove(account)?;
        open(&v.master, account, &blob).ok()
    }

    pub fn remove(app: &AppHandle, account: &str) {
        if let Ok(mut v) = load(app) {
            if v.accounts.remove(account).is_some() {
                let _ = save(app, &v);
            }
        }
    }
}

// ---------- Legacy per-account DPAPI file (secrets.json) ----------

#[cfg(windows)]
fn legacy_file(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(crate::store::data_dir(app)?.join("secrets.json"))
}

#[cfg(windows)]
fn legacy_load(app: &AppHandle) -> std::collections::BTreeMap<String, String> {
    let Ok(path) = legacy_file(app) else { return Default::default() };
    let Ok(raw) = std::fs::read_to_string(path) else { return Default::default() };
    serde_json::from_str(&raw).unwrap_or_default()
}

#[cfg(windows)]
fn legacy_remove(app: &AppHandle) {
    if let Ok(p) = legacy_file(app) {
        let _ = std::fs::remove_file(p);
    }
}

// ---------- Public API ----------

/// Stores a secret: Credential Manager first; AEAD vault as the fallback.
/// Never writes plaintext to disk. An empty value deletes the stored secret
/// from all layers.
pub fn set(app: &AppHandle, account: &str, value: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        if value.is_empty() {
            if let Some(e) = entry(account) {
                let _ = e.delete_credential();
            }
            vault::remove(app, account);
            legacy_remove(app);
            return Ok(());
        }
        if let Some(e) = entry(account) {
            if e.set_password(value).is_ok() {
                // Clean up any stale fallback entries for this account.
                vault::remove(app, account);
                legacy_remove(app);
                return Ok(());
            }
        }
        // Credential Manager unavailable — seal into the AEAD vault.
        vault::set(app, account, value)?;
        legacy_remove(app);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (app, account, value);
        Err("OS credential store is unavailable on this platform".to_string())
    }
}

/// Reads a secret: Credential Manager first, then the AEAD vault, then the
/// legacy DPAPI file (migrating it into the vault and deleting the legacy
/// copy on success).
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
        if let Some(v) = vault::get(app, account) {
            return Some(v);
        }
        // Legacy migration: old secrets.json dpapi blobs → vault.
        let legacy = legacy_load(app);
        if let Some(blob) = legacy.get(account) {
            if let Ok(plain) = dpapi::unprotect(blob) {
                if vault::set(app, account, &plain).is_ok() {
                    let remaining = legacy.len() - 1;
                    if remaining == 0 {
                        legacy_remove(app);
                    }
                    return Some(plain);
                }
                return Some(plain); // vault write failed — keep serving from legacy
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = (app, account);
        None
    }
}
