//! OS credential-store backed secrets.
//!
//! On Windows this uses the Credential Manager through the `keyring` crate.
//! `set` returns false when the store is unavailable so `store` can fall back
//! to the settings file instead of losing a key.

#[cfg(windows)]
fn entry(account: &str) -> Option<keyring::Entry> {
    keyring::Entry::new("BytwCode", account).ok()
}

pub fn set(account: &str, value: &str) -> bool {
    #[cfg(windows)]
    {
        let Some(e) = entry(account) else { return false };
        if value.is_empty() {
            let _ = e.delete_credential();
            return true;
        }
        return e.set_password(value).is_ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (account, value);
        false
    }
}

pub fn get(account: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let e = entry(account)?;
        match e.get_password() {
            Ok(s) if !s.is_empty() => Some(s),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = account;
        None
    }
}
