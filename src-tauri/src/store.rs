use crate::models::{Session, SessionMeta, Settings};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data dir: {e}"))
}

pub fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("sessions"))
}

pub fn load_settings(app: &AppHandle) -> Result<Settings, String> {
    let path = data_dir(app)?.join("settings.json");
    if !path.exists() {
        return Ok(Settings::default());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read settings: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse settings: {e}"))
}

pub fn save_settings(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let dir = data_dir(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create data dir: {e}"))?;
    let raw = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    atomic_write(&dir.join("settings.json"), &raw)
}

pub fn load_session(app: &AppHandle, id: &str) -> Result<Option<Session>, String> {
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
