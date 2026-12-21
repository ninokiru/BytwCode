use crate::models::{Session, SessionMeta, Settings};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

fn provider_account(name: &str) -> String {
    format!("provider:{name}:api_key")
}

const SEARCH_ACCOUNT: &str = "search:brave_api_key";

pub fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data dir: {e}"))
}

pub fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("sessions"))
}

/// Loads settings and hydrates secrets from the OS keyring. Plaintext keys
/// left over from older versions are migrated into the keyring and removed
/// from the JSON file.
pub fn load_settings(app: &AppHandle) -> Result<Settings, String> {
    let path = data_dir(app)?.join("settings.json");
    if !path.exists() {
        return Ok(Settings::default());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read settings: {e}"))?;
    let mut settings: Settings =
        serde_json::from_str(&raw).map_err(|e| format!("parse settings: {e}"))?;

    let mut migrated = false;
    for p in &mut settings.providers {
        let account = provider_account(&p.name);
        p.api_key_set = !p.api_key.is_empty();
        if p.api_key.is_empty() {
            if let Some(key) = crate::secrets::get(app, &account) {
                p.api_key = key;
                p.api_key_set = true;
            }
        } else if crate::secrets::set(app, &account, &p.api_key).is_ok() {
            p.api_key.clear();
            migrated = true;
        }
    }
    if settings.search_api_key.is_empty() {
        if let Some(key) = crate::secrets::get(app, SEARCH_ACCOUNT) {
            settings.search_api_key = key;
        }
    } else if crate::secrets::set(app, SEARCH_ACCOUNT, &settings.search_api_key).is_ok() {
        settings.search_api_key.clear();
        migrated = true;
    }
    if migrated {
        let _ = save_settings(app, &settings);
    }
    Ok(settings)
}

/// Persists settings with secrets stripped when the OS keyring accepts them
/// (refuses the save entirely when it does not — plaintext fallback removed).
pub fn save_settings(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let dir = data_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create data dir: {e}"))?;
    let mut disk = settings.clone();
    // P2 hardening: never fall back to plaintext. When the OS keyring refuses
    // a key, refuse the save instead of writing the secret into settings.json.
    let mut unsecured: Vec<String> = Vec::new();
    for p in &mut disk.providers {
        if !p.api_key.is_empty() {
            let account = provider_account(&p.name);
            if crate::secrets::set(app, &account, &p.api_key).is_ok() {
                p.api_key.clear();
            } else {
                unsecured.push(p.name.clone());
            }
        }
    }
    if !disk.search_api_key.is_empty() {
        if crate::secrets::set(app, SEARCH_ACCOUNT, &disk.search_api_key).is_ok() {
            disk.search_api_key.clear();
        } else {
            unsecured.push("Brave Search".to_string());
        }
    }
    if !unsecured.is_empty() {
        return Err(format!(
            "OS Credential Manager is unavailable — API keys for {} were NOT saved (nothing was written in plaintext). Re-open Settings and try again.",
            unsecured.join(", ")
        ));
    }
    let raw = serde_json::to_string_pretty(&disk).map_err(|e| e.to_string())?;
    atomic_write(&dir.join("settings.json"), &raw)
}

/// Session ids are UUIDs we generate; anything else must never reach the
/// filesystem as a path component (path traversal hardening).
fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn load_session(app: &AppHandle, id: &str) -> Result<Option<Session>, String> {
    if !valid_session_id(id) {
        return Err(format!("invalid session id '{id}'"));
    }
    let path = sessions_dir(app)?.join(format!("{id}.json"));
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read session: {e}"))?;
    let session: Session =
        serde_json::from_str(&raw).map_err(|e| format!("parse session: {e}"))?;
    Ok(Some(session))
}

pub fn save_session(app: &AppHandle, session: &Session) -> Result<(), String> {
    if !valid_session_id(&session.id) {
        return Err(format!("invalid session id '{}'", session.id));
    }
    let dir = sessions_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create sessions dir: {e}"))?;
    let raw = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    atomic_write(&dir.join(format!("{}.json", session.id)), &raw)
}

pub fn list_sessions(app: &AppHandle) -> Result<Vec<SessionMeta>, String> {
    let dir = sessions_dir(app)?;
    let mut out: Vec<SessionMeta> = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("list sessions: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(session) = serde_json::from_str::<Session>(&raw) {
                out.push(SessionMeta::from(&session));
            }
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(out)
}

pub fn delete_session(app: &AppHandle, id: &str) -> Result<(), String> {
    if !valid_session_id(id) {
        return Err(format!("invalid session id '{id}'"));
    }
    let path = sessions_dir(app)?.join(format!("{id}.json"));
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("delete session: {e}"))?;
    }
    Ok(())
}

fn atomic_write(path: &std::path::Path, content: &str) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

/// Most recent session's working directory — used as the default for new
/// sessions when the user skips the folder picker.
pub fn last_cwd(app: &AppHandle) -> Option<String> {
    list_sessions(app).ok()?.into_iter().next().map(|m| m.cwd)
}

pub fn home_dir() -> String {
    #[cfg(windows)]
    {
        return std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string());
    }
    #[cfg(not(windows))]
    {
        return std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    }
}

/// Append-only permission audit log (appdata/audit.log). One line per
/// decision: timestamp · session · tool · decision · scope. Best-effort —
/// never blocks the agent on logging failures.
pub fn audit(app: &AppHandle, session: &str, tool: &str, decision: &str, scope: &str) {
    let Ok(dir) = data_dir(app) else { return };
    let line = format!(
        "{} | {} | {} | {} | {}
",
        crate::models::now_rfc3339(),
        session,
        tool,
        decision,
        scope
    );
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("audit.log");
    // Append-only write + rotate only when over the line budget (no full
    // read+rewrite on every permission decision).
    use std::io::Write;
    let should_rotate = std::fs::read_to_string(&path)
        .map(|c| c.lines().count() > 5000)
        .unwrap_or(false);
    if should_rotate {
        let _ = std::fs::rename(&path, dir.join("audit.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}
