use crate::models::{Block, Message, ProviderConfig, Role, Session, Settings};
use crate::{agent, store, AppState};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

type S<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<Settings, String> {
    store::load_settings(&app)
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    store::save_settings(&app, &settings)
}

#[tauri::command]
pub async fn list_sessions(app: AppHandle) -> Result<Vec<crate::models::SessionMeta>, String> {
    store::list_sessions(&app)
}

#[tauri::command]
pub async fn get_session(app: AppHandle, id: String) -> Result<Option<Session>, String> {
    store::load_session(&app, &id)
}

#[tauri::command]
pub async fn create_session(app: AppHandle, cwd: String) -> Result<Session, String> {
    let session = Session {
        id: uuid::Uuid::new_v4().to_string(),
        title: "New chat".into(),
        cwd,
        created_at: crate::models::now_rfc3339(),
        updated_at: crate::models::now_rfc3339(),
        messages: Vec::new(),
        grants: Vec::new(),
    };
    store::save_session(&app, &session)?;
    Ok(session)
}

#[tauri::command]
pub async fn delete_session(app: AppHandle, id: String) -> Result<(), String> {
    store::delete_session(&app, &id)
}

#[tauri::command]
pub async fn rename_session(app: AppHandle, id: String, title: String) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &id)?.ok_or_else(|| "session not found".to_string())?;
    session.title = title;
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
    Ok(session)
}

#[tauri::command]
pub async fn set_session_cwd(app: AppHandle, id: String, cwd: String) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &id)?.ok_or_else(|| "session not found".to_string())?;
    session.cwd = cwd;
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
    Ok(session)
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: S<'_>,
    session_id: String,
    text: String,
    provider: Option<String>,
    model: Option<String>,
) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &session_id)?.ok_or_else(|| "session not found".to_string())?;

    // Append the user message
    let msg = Message::new(Role::User, vec![Block::text(text)]);
    session.messages.push(msg);
    if session.title == "New chat" {
        let first = session
            .messages
            .iter()
            .find(|m| m.role == Role::User)
            .map(|m| m.text_of())
            .unwrap_or_default();
        if !first.is_empty() {
            session.title = crate::tools::truncate_chars(first.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), 40);
        }
    }
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;

    // Resolve provider + model
    let settings = store::load_settings(&app)?;
    let provider_name = provider
        .filter(|p| !p.is_empty())
        .or(settings.default_provider)
        .ok_or_else(|| "No provider configured. Open Settings to add one.".to_string())?;
    let cfg: ProviderConfig = settings
        .providers
        .iter()
        .find(|p| p.name == provider_name)
        .cloned()
        .ok_or_else(|| format!("Provider '{provider_name}' not found"))?;
    let model_name = model
        .filter(|m| !m.is_empty())
        .or({
            if settings.default_model.is_empty() {
                None
            } else {
                Some(settings.default_model)
            }
        })
        .ok_or_else(|| "No model selected. Pick one in the top bar.".to_string())?;

    // Fresh cancel flag per turn
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .cancels
        .lock()
        .unwrap()
        .insert(session_id.clone(), cancel.clone());

    let app2 = app.clone();
    let sid = session_id.clone();
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        agent::run_turn(app2, st, sid, cfg, model_name, cancel).await;
    });

    Ok(session)
}

#[tauri::command]
pub async fn cancel_turn(state: S<'_>, app: AppHandle, session_id: String) -> Result<(), String> {
    // Set the flag
    if let Some(flag) = state.cancels.lock().unwrap().get(&session_id) {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // Deny any pending permission requests for this session so the agent unblocks
    let pending_ids: Vec<String> = {
        let map = state.pending.lock().unwrap();
        map.iter()
            .filter(|(_, p)| p.session_id == session_id)
            .map(|(k, _)| k.clone())
            .collect()
    };
    for id in pending_ids {
        if let Some(p) = state.pending.lock().unwrap().remove(&id) {
            let _ = p.tx.send(crate::models::PermDecision { approve: false, always: false });
        }
    }
    // Reset the status so the UI is not stuck on "running"
    let _ = app.emit(
        "agent://status",
        serde_json::json!({ "session": session_id, "state": "cancelled" }),
    );
    Ok(())
}

#[tauri::command]
pub async fn respond_permission(
    app: AppHandle,
    state: S<'_>,
    id: String,
    approve: bool,
    always: bool,
) -> Result<(), String> {
    let pending = state.pending.lock().unwrap().remove(&id);
    if let Some(p) = pending {
        if always {
            if let Ok(Some(mut session)) = store::load_session(&app, &p.session_id) {
                if !session.grants.contains(&p.tool) {
                    session.grants.push(p.tool.clone());
                    let _ = store::save_session(&app, &session);
                }
            }
        }
        let _ = p.tx.send(crate::models::PermDecision { approve, always });
    }
    Ok(())
}

#[tauri::command]
pub async fn pick_folder() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Choose a project folder")
            .pick_folder()
            .map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| format!("dialog failed: {e}"))
}

