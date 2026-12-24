use crate::models::{
    Block, ImageAttachment, Message, PermDecision, ProviderConfig, Role, Session, Settings,
};
use crate::{agent, store, AppState};
use serde_json::json;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

type S<'a> = State<'a, Arc<AppState>>;

fn resolve_provider_model(
    settings: &Settings,
    provider: Option<String>,
    model: Option<String>,
) -> Result<(ProviderConfig, String), String> {
    let provider_name = provider
        .filter(|p| !p.is_empty())
        .or_else(|| settings.default_provider.clone())
        .ok_or_else(|| "No provider configured. Open Settings to add one.".to_string())?;
    let cfg: ProviderConfig = settings
        .providers
        .iter()
        .find(|p| p.name == provider_name)
        .cloned()
        .ok_or_else(|| format!("Provider '{provider_name}' not found"))?;
    let model_name = model
        .filter(|m| !m.is_empty())
        .or_else(|| {
            if settings.default_model.is_empty() {
                None
            } else {
                Some(settings.default_model.clone())
            }
        })
        .ok_or_else(|| "No model selected. Pick one in the top bar.".to_string())?;
    Ok((cfg, model_name))
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<Settings, String> {
    let mut settings = store::load_settings(&app)?;
    // Write-only credentials: the literal key never reaches the UI. The
    // api_key_set flag tells it a key exists; saving an empty key keeps the
    // stored one, a non-empty key replaces it.
    for p in &mut settings.providers {
        p.api_key.clear();
    }
    // Same write-only treatment for the Brave Search key (P1 fix).
    settings.search_api_key_set = !settings.search_api_key.is_empty();
    settings.search_api_key.clear();
    Ok(settings)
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
pub async fn create_session(app: AppHandle, cwd: Option<String>) -> Result<Session, String> {
    // Folder is OPTIONAL (opencode-style): fall back to the most recent
    // session's cwd, then the home dir. The user can change it any time from
    // the top bar.
    let cwd = match cwd {
        Some(c) if !c.trim().is_empty() => c,
        _ => store::last_cwd(&app).unwrap_or_else(store::home_dir),
    };
    let session = Session {
        id: uuid::Uuid::new_v4().to_string(),
        title: "New chat".into(),
        cwd,
        created_at: crate::models::now_rfc3339(),
        updated_at: crate::models::now_rfc3339(),
        messages: Vec::new(),
        grants: Vec::new(),
        todos: Vec::new(),
        usage: Default::default(),
        hidden: false,
        projects: Vec::new(),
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

/// Slash commands available for a project (built-ins + `.bytwcode/commands/*.md`).
#[tauri::command]
pub async fn list_commands(cwd: String) -> Result<Vec<crate::project::SlashCommand>, String> {
    Ok(crate::project::list_commands(&cwd))
}

/// Read a file inside the session workspace for the Agent Workspace File Viewer.
/// Refuses path traversal outside `cwd` and caps content at 256 KiB.
#[tauri::command]
pub async fn read_workspace_file(cwd: String, rel_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = std::path::Path::new(&cwd)
            .canonicalize()
            .map_err(|e| format!("Invalid workspace path: {e}"))?;
        let candidate = root
            .join(&rel_path)
            .canonicalize()
            .map_err(|e| format!("Cannot resolve file: {e}"))?;
        if !candidate.starts_with(&root) {
            return Err("Access outside workspace is denied.".to_string());
        }
        let meta = std::fs::metadata(&candidate).map_err(|e| format!("Stat failed: {e}"))?;
        if !meta.is_file() {
            return Err("Target is not a file.".to_string());
        }
        use std::io::Read;
        let max_bytes: usize = 256 * 1024;
        let mut f = std::fs::File::open(&candidate).map_err(|e| format!("Open failed: {e}"))?;
        let mut bytes = Vec::new();
        f.by_ref()
            .take((max_bytes + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Read failed: {e}"))?;
        let truncated = bytes.len() > max_bytes;
        let slice = if truncated { &bytes[..max_bytes] } else { &bytes[..] };
        if slice.contains(&0) {
            return Err("Binary file cannot be previewed as text.".to_string());
        }
        let mut text = String::from_utf8_lossy(slice).to_string();
        if truncated {
            text.push_str("\n\n... [truncated at 256 KiB]");
        }
        Ok(text)
    })
    .await
    .map_err(|e| format!("read_workspace_file failed: {e}"))?
}

/// File suggestions for the composer's `@file` picker.
#[tauri::command]
pub async fn suggest_files(cwd: String, query: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = std::path::Path::new(&cwd);
        if !root.is_dir() {
            return Vec::new();
        }
        let q = query.to_lowercase();
        let mut out: Vec<String> = Vec::new();
        let walker = walkdir::WalkDir::new(root)
            .max_depth(8)
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_string_lossy();
                !(e.file_type().is_dir()
                    && matches!(
                        name.as_ref(),
                        ".git" | "node_modules" | "target" | "dist" | ".next" | "build"
                            | ".venv" | "__pycache__"
                    ))
            });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(root) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel.len() > 160 {
                continue;
            }
            if q.is_empty() || rel.to_lowercase().contains(&q) {
                out.push(rel);
                if out.len() >= 24 {
                    break;
                }
            }
        }
        out
    })
    .await
    .map_err(|e| format!("suggest_files failed: {e}"))
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: S<'_>,
    session_id: String,
    text: String,
    provider: Option<String>,
    model: Option<String>,
    agent: Option<String>,
    attachments: Option<Vec<ImageAttachment>>,
    files: Option<Vec<String>>,
    thinking: Option<u32>,
) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &session_id)?.ok_or_else(|| "session not found".to_string())?;

    // Expand slash commands (`/check`, project commands) before storing; a
    // non-command message is sent verbatim.
    let effective = crate::project::expand(&session.cwd, &text).unwrap_or(text);

    // Build the user message: text + any inline image attachments.
    let mut blocks: Vec<Block> = vec![Block::text(effective.clone())];
    if let Some(atts) = attachments {
        for a in atts {
            let data = if let Some(rest) = a.data.strip_prefix("data:") {
                rest.split_once(',').map(|(_, d)| d.to_string()).unwrap_or_default()
            } else {
                a.data.clone()
            };
            let data = data.trim().to_string();
            if data.is_empty() {
                continue;
            }
            let media_type = if a.media_type.trim().is_empty() {
                "image/png".to_string()
            } else {
                a.media_type.trim().to_string()
            };
            blocks.push(Block::Image { media_type, data });
        }
    }
    // Attached (non-image) files: reference them by path — the agent reads
    // them with the read tool, so nothing is duplicated into the context.
    if let Some(files) = files {
        for f in files {
            let f = f.trim();
            if f.is_empty() {
                continue;
            }
            blocks.push(Block::text(format!("[attached file: {f}]")));
        }
    }
    let msg = Message::new(Role::User, blocks);

    // Atomically claim the session. If a turn is already live, buffer the
    // message in `pending_messages` instead of saving onto a stale snapshot;
    // the running turn loop drains the queue before its next model call.
    let claimed = state
        .busy_sessions
        .lock()
        .unwrap()
        .insert(session_id.clone());
    if !claimed {
        state
            .pending_messages
            .lock()
            .unwrap()
            .entry(session_id.clone())
            .or_default()
            .push(msg.clone());
        session.messages.push(msg);
        return Ok(session);
    }

    session.messages.push(msg);
    if session.title == "New chat" {
        let first = effective
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !first.is_empty() {
            session.title = crate::tools::truncate_chars(&first, 40);
        }
    }
    session.updated_at = crate::models::now_rfc3339();
    if let Err(e) = store::save_session(&app, &session) {
        state.busy_sessions.lock().unwrap().remove(&session_id);
        return Err(e);
    }

    // Resolve provider + model; release the claim on error.
    let settings = match store::load_settings(&app) {
        Ok(s) => s,
        Err(e) => {
            state.busy_sessions.lock().unwrap().remove(&session_id);
            return Err(e);
        }
    };
    let (cfg, model_name) = match resolve_provider_model(&settings, provider, model) {
        Ok(pair) => pair,
        Err(e) => {
            state.busy_sessions.lock().unwrap().remove(&session_id);
            return Err(e);
        }
    };

    // Fresh cancel flag per turn
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .cancels
        .lock()
        .unwrap()
        .insert(session_id.clone(), cancel.clone());

    // Primary agent profile driving this turn (unknown -> "build").
    let agent_name = crate::agents::primary(&agent.unwrap_or_default()).name.to_string();

    let app2 = app.clone();
    let sid = session_id.clone();
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        agent::run_turn(app2, st, sid, cfg, model_name, agent_name, cancel, thinking).await;
    });

    Ok(session)
}

/// `/compact` — summarize older turns with the active model and replace them
/// with a summary message (keeps the most recent 4 messages intact).
#[tauri::command]
pub async fn compact_session(
    app: AppHandle,
    session_id: String,
    provider: Option<String>,
    model: Option<String>,
) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &session_id)?.ok_or_else(|| "session not found".to_string())?;
    let settings = store::load_settings(&app)?;
    let (cfg, model_name) = resolve_provider_model(&settings, provider, model)?;
    let caps = crate::capabilities::resolve(&app, &model_name);
    let context_limit = if caps.context_window > 0 {
        settings.context_limit.min(caps.context_window)
    } else {
        settings.context_limit
    };
    crate::compact::compact_history(&mut session, &cfg, &model_name, 4, context_limit).await?;
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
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
            let _ = p.tx.send(PermDecision { approve: false, always: false });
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
    scoped: Option<bool>,
    global: Option<bool>,
) -> Result<(), String> {
    let pending = state.pending.lock().unwrap().remove(&id);
    if let Some(p) = pending {
        store::audit(
            &app,
            &p.session_id,
            &p.tool,
            if approve { if always { "always" } else { "once" } } else { "denied" },
            p.scoped.as_deref().unwrap_or("-"),
        );
        if approve && always && global.unwrap_or(false) {
            // "Always allow (global)": every session, until revoked in Settings.
            if let Ok(mut settings) = store::load_settings(&app) {
                if !settings.global_grants.contains(&p.tool) {
                    settings.global_grants.push(p.tool.clone());
                    let _ = store::save_settings(&app, &settings);
                }
            }
        } else if approve && always {
            if let Some(key) = p.scoped.as_ref().filter(|_| scoped.unwrap_or(false)) {
                if let Some(cwd) = key.strip_prefix("project::") {
                    // Project-level trust for `check_command` lives in Settings.
                    if let Ok(mut settings) = store::load_settings(&app) {
                        let canon = std::fs::canonicalize(cwd)
                            .map(|c| c.to_string_lossy().to_string())
                            .unwrap_or_else(|_| cwd.to_string());
                        let known = settings.trusted_projects.iter().any(|t| {
                            std::fs::canonicalize(t)
                                .map(|c| c.to_string_lossy().to_string())
                                .unwrap_or_else(|_| t.clone())
                                == canon
                        });
                        if !known {
                            settings.trusted_projects.push(canon);
                            let _ = store::save_settings(&app, &settings);
                        }
                    }
                } else if let Ok(Some(mut session)) = store::load_session(&app, &p.session_id) {
                    if !session.grants.contains(key) {
                        session.grants.push(key.clone());
                        let _ = store::save_session(&app, &session);
                    }
                }
            } else if let Ok(Some(mut session)) = store::load_session(&app, &p.session_id) {
                if !session.grants.contains(&p.tool) {
                    session.grants.push(p.tool.clone());
                    let _ = store::save_session(&app, &session);
                }
            }
        }
        let _ = p.tx.send(PermDecision { approve, always });
    }
    Ok(())
}

/// Removes one grant (by exact key) or all session grants when `grant` is None.
#[tauri::command]
pub async fn revoke_grant(
    app: AppHandle,
    session_id: String,
    grant: Option<String>,
) -> Result<Session, String> {
    let mut session =
        store::load_session(&app, &session_id)?.ok_or_else(|| "session not found".to_string())?;
    match grant {
        Some(g) => session.grants.retain(|x| x != &g),
        None => session.grants.clear(),
    }
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
    Ok(session)
}

#[tauri::command]
pub async fn list_agents(app: AppHandle) -> Result<Vec<crate::agents::AgentInfo>, String> {
    let mut out = crate::agents::list();
    // Surface per-project custom subagents (from the most recent cwd).
    if let Some(cwd) = crate::store::last_cwd(&app) {
        for a in crate::agents::custom_subagents(&cwd) {
            out.push(crate::agents::AgentInfo {
                name: format!("{} (project)", a.name),
                description: a.description,
                mode: a.mode,
            });
        }
    }
    Ok(out)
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

/// Native multi-file picker for composer attachments (any file type). The
/// agent receives the paths and reads them with the read tool.
#[tauri::command]
pub async fn pick_files() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Attach files")
            .pick_files()
            .map(|paths| paths.iter().map(|p| p.to_string_lossy().to_string()).collect())
            .unwrap_or_default()
    })
    .await
    .map_err(|e| format!("dialog failed: {e}"))
}

// ---- Checkpoints (undo / rollback) ----------------------------------------

#[tauri::command]
pub async fn list_checkpoints(
    app: AppHandle,
    session_id: String,
) -> Result<Vec<crate::checkpoint::CheckpointMeta>, String> {
    Ok(crate::checkpoint::list(&app, &session_id))
}

/// Restores files to their state before checkpoint `id`; returns the remaining
/// checkpoint list (newest first).
#[tauri::command]
pub async fn restore_checkpoint(
    app: AppHandle,
    state: S<'_>,
    session_id: String,
    id: String,
) -> Result<Vec<crate::checkpoint::CheckpointMeta>, String> {
    // Refuse while an agent turn is mutating this project.
    if state.busy_sessions.lock().unwrap().contains(&session_id) {
        return Err(
            "The agent is still running in this session — stop the turn before restoring a checkpoint."
                .to_string(),
        );
    }
    crate::checkpoint::restore(&app, &session_id, &id)?;
    Ok(crate::checkpoint::list(&app, &session_id))
}

// ---- Git integration ------------------------------------------------------

fn session_cwd(app: &AppHandle, session_id: &str) -> Result<String, String> {
    store::load_session(app, session_id)?
        .map(|s| s.cwd)
        .ok_or_else(|| "session not found".to_string())
}

#[tauri::command]
pub async fn git_status(app: AppHandle, session_id: String) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    crate::git::status(&cwd)
}

#[tauri::command]
pub async fn git_diff(
    app: AppHandle,
    session_id: String,
    staged: Option<bool>,
) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    crate::git::diff(&cwd, staged.unwrap_or(false))
}

#[tauri::command]
pub async fn git_log(app: AppHandle, session_id: String, limit: Option<u32>) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    crate::git::log(&cwd, limit.unwrap_or(15))
}

#[tauri::command]
pub async fn git_commit(
    app: AppHandle,
    session_id: String,
    message: String,
    stage_all: Option<bool>,
) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    // Default OFF: `git add -A` would sweep user edits, build artifacts and
    // potential secrets into the commit. Staging is an explicit choice.
    crate::git::commit(&cwd, &message, stage_all.unwrap_or(false))
}

#[tauri::command]
pub async fn git_branch(app: AppHandle, session_id: String) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    crate::git::branch(&cwd)
}

#[tauri::command]
pub async fn git_create_branch(
    app: AppHandle,
    session_id: String,
    name: String,
) -> Result<String, String> {
    let cwd = session_cwd(&app, &session_id)?;
    crate::git::create_branch(&cwd, &name)
}

#[tauri::command]
pub async fn git_is_repo(app: AppHandle, session_id: String) -> Result<bool, String> {
    let cwd = session_cwd(&app, &session_id)?;
    Ok(crate::git::is_repo(&cwd))
}

// ---- Reliability: endpoint test + task resume ------------------------------

/// Minimal one-token chat request against a provider to verify endpoint,
/// model id, auth and streaming-adjacent wiring. Returns latency on success.
#[tauri::command]
pub async fn test_provider(app: AppHandle, name: String) -> Result<String, String> {
    let settings = store::load_settings(&app)?;
    let cfg = settings
        .providers
        .iter()
        .find(|p| p.name == name)
        .cloned()
        .ok_or_else(|| format!("provider '{name}' not found"))?;
    let model = cfg
        .models
        .first()
        .cloned()
        .filter(|m| !m.trim().is_empty())
        .ok_or_else(|| "add at least one model to this provider first".to_string())?;
    let base = if cfg.base_url.trim().is_empty() {
        cfg.kind.default_base_url().to_string()
    } else {
        cfg.base_url.trim().trim_end_matches('/').to_string()
    };
    let url = if cfg.kind.is_anthropic() {
        format!("{base}/v1/messages")
    } else if base.ends_with("/chat/completions") {
        base
    } else {
        format!("{base}/chat/completions")
    };
    // Providers differ on which token-limit field they accept — mirror the
    // streaming path's heuristic (reasoning families want
    // `max_completion_tokens`, `max_tokens_field` overrides for proxies).
    let token_key = if cfg.kind.is_anthropic() {
        "max_tokens"
    } else {
        match cfg.max_tokens_field.trim() {
            "max_tokens" => "max_tokens",
            "max_completion_tokens" => "max_completion_tokens",
            _ => {
                let lower = model.to_ascii_lowercase();
                if lower.starts_with("o1")
                    || lower.starts_with("o3")
                    || lower.starts_with("o4")
                    || lower.starts_with("gpt-5")
                {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                }
            }
        }
    };
    let body = json!({
        "model": model,
        token_key: 1,
        "messages": [{ "role": "user", "content": "ping" }],
    });

    let client = crate::providers::http_client_with_timeout(30)?;
    let start = std::time::Instant::now();
    let api_key = cfg.api_key.trim();
    let mut req = client
        .post(&url)
        .header("content-type", "application/json")
        .json(&body);
    if cfg.kind.is_anthropic() {
        req = req
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01");
    } else if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;
    let ms = start.elapsed().as_millis();
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        // Surface status + the server's own message (trimmed) so provider
        // misconfigurations are diagnosable from the toast alone.
        let reason = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .map(String::from)
                    .or_else(|| {
                        v.get("detail").and_then(|d| d.as_str()).map(String::from)
                    })
            })
            .unwrap_or_else(|| crate::tools::truncate_chars(text.trim(), 300));
        return Err(format!(
            "HTTP {status} in {ms}ms: {}",
            crate::tools::truncate_chars(&reason, 300)
        ));
    }
    Ok(format!("OK · {ms}ms · {model}"))
}

/// Fetches available model IDs from an OpenAI-compatible `/models` endpoint
/// (OpenRouter, Ollama, LM Studio, vLLM, NVIDIA Build, Together, etc.).
#[tauri::command]
pub async fn fetch_models(
    base_url: String,
    api_key: String,
    kind: String,
) -> Result<Vec<String>, String> {
    if kind.eq_ignore_ascii_case("anthropic") {
        return Ok(vec![
            "claude-sonnet-4-5".to_string(),
            "claude-opus-4-1".to_string(),
            "claude-haiku-4-5".to_string(),
        ]);
    }
    // Normalize: some users paste a full chat endpoint — strip the
    // /chat/completions suffix (and any trailing slash) before joining /models.
    let base = base_url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches("/chat/completions")
        .trim_end_matches('/')
        .to_string();
    if base.is_empty() {
        return Err("Base URL is empty.".to_string());
    }
    let url = format!("{base}/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("http client error: {e}"))?;
    let mut req = client.get(&url);
    if !api_key.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", api_key.trim()));
    }
    let resp = req.send().await.map_err(|e| format!("request failed: {e}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "HTTP {status}: {}",
            crate::tools::truncate_chars(body.trim(), 240)
        ));
    }
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("invalid JSON: {e}"))?;
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(|id| id.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Tool_use ids from the last assistant message that never received a
/// tool_result (i.e. the app closed / the turn was killed mid-flight).
fn pending_tool_ids(session: &Session) -> Vec<String> {
    let mut answered: HashSet<&str> = HashSet::new();
    for m in &session.messages {
        for b in &m.blocks {
            if let Block::ToolResult { tool_use_id, .. } = b {
                answered.insert(tool_use_id.as_str());
            }
        }
    }
    let mut pending: Vec<String> = Vec::new();
    if let Some(last) = session.messages.last() {
        if last.role == Role::Assistant {
            for b in &last.blocks {
                if let Block::ToolUse { id, .. } = b {
                    if !answered.contains(id.as_str()) {
                        pending.push(id.clone());
                    }
                }
            }
        }
    }
    pending
}

/// Resumes a session whose last assistant turn died mid-tool-call: closes the
/// dangling tool_use blocks with an interruption note and continues the turn.
#[tauri::command]
pub async fn resume_turn(
    app: AppHandle,
    state: S<'_>,
    session_id: String,
    provider: Option<String>,
    model: Option<String>,
    agent: Option<String>,
) -> Result<Session, String> {
    // Atomically claim the session so resume cannot race with a live turn.
    let claimed = state
        .busy_sessions
        .lock()
        .unwrap()
        .insert(session_id.clone());
    if !claimed {
        return Err("Session is already running a turn.".to_string());
    }
    let release = || {
        state.busy_sessions.lock().unwrap().remove(&session_id);
    };

    let mut session = match store::load_session(&app, &session_id) {
        Ok(Some(s)) => s,
        Ok(None) => {
            release();
            return Err("session not found".to_string());
        }
        Err(e) => {
            release();
            return Err(e);
        }
    };
    let pending = pending_tool_ids(&session);
    if pending.is_empty() {
        release();
        return Err("Nothing to resume — the last turn finished cleanly.".to_string());
    }
    // Execution journal:
    // - Completed: recover the persisted result verbatim (never re-run side effects).
    // - Started: outcome is unknown — warn the model to verify before repeating.
    // - Missing: interrupted before execution started — safe to re-run.
    let blocks = pending
        .into_iter()
        .map(|tool_use_id| {
            let (content, is_error) = match crate::journal::status(&app, &session_id, &tool_use_id) {
                Some(rec) if rec.status == crate::journal::JournalStatus::Completed => {
                    let note = if rec.result.is_empty() {
                        "[recovered completed tool result from journal — tool already ran; do not re-run]".to_string()
                    } else {
                        rec.result
                    };
                    (note, rec.is_error)
                }
                Some(rec) if rec.status == crate::journal::JournalStatus::Started => {
                    let msg = match crate::tools::side_effect_class(&rec.tool) {
                        "external" => "[turn was interrupted while this EXTERNAL tool was running — its outcome is UNKNOWN and it may have already executed (side effects are NOT undoable). Do NOT blindly re-run it: verify the effect first (read files, git status, output) and only repeat it if verification shows it did not happen.]".to_string(),
                        "reversible" => "[turn was interrupted while this file-mutating tool was running — its outcome is UNKNOWN. Verify with read/glob what actually landed; if wrong, a checkpoint restore can undo it (UI ⏪), then re-apply correctly.]".to_string(),
                        _ => "[turn was interrupted while this tool was running]. Re-run it if still needed.".to_string(),
                    };
                    (msg, true)
                }
                _ => (
                    "[turn was interrupted before this tool ran]. If it is still needed, re-run it; otherwise continue.".to_string(),
                    true,
                ),
            };
            Block::ToolResult { tool_use_id, content, is_error }
        })
        .collect();
    session.messages.push(Message::new(Role::User, blocks));
    session.updated_at = crate::models::now_rfc3339();
    if let Err(e) = store::save_session(&app, &session) {
        release();
        return Err(e);
    }

    let settings = match store::load_settings(&app) {
        Ok(s) => s,
        Err(e) => {
            release();
            return Err(e);
        }
    };
    let (cfg, model_name) = match resolve_provider_model(&settings, provider, model) {
        Ok(pair) => pair,
        Err(e) => {
            release();
            return Err(e);
        }
    };
    let cancel = Arc::new(AtomicBool::new(false));
    state
        .cancels
        .lock()
        .unwrap()
        .insert(session_id.clone(), cancel.clone());
    let agent_name = crate::agents::primary(&agent.unwrap_or_default()).name.to_string();
    let app2 = app.clone();
    let sid = session_id.clone();
    let st = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        agent::run_turn(app2, st, sid, cfg, model_name, agent_name, cancel, None).await;
    });
    Ok(session)
}

/// The human answered an `ask_user` question in the UI; resolve the waiting
/// tool call with the answer text.
#[tauri::command]
pub async fn respond_question(state: S<'_>, id: String, answer: String) -> Result<(), String> {
    let tx = state.pending_questions.lock().unwrap().remove(&id);
    if let Some(tx) = tx {
        let _ = tx.send(answer);
    }
    Ok(())
}

/// Which of the given environment variable names hold a non-empty value —
/// used by Settings to hint at detected provider credentials.
#[tauri::command]
pub async fn check_env_credentials(names: Vec<String>) -> Result<Vec<bool>, String> {
    Ok(names
        .iter()
        .map(|n| std::env::var(n).map(|v| !v.trim().is_empty()).unwrap_or(false))
        .collect())
}

/// Archive (or unarchive) a session. Hidden sessions stay on disk and remain
/// reachable by id; the sidebar dims/groups them instead of deleting.
#[tauri::command]
pub async fn hide_session(app: AppHandle, id: String, hidden: bool) -> Result<(), String> {
    let mut session = store::load_session(&app, &id)?.ok_or("session not found")?;
    session.hidden = hidden;
    store::save_session(&app, &session)
}

/// Export a session to Markdown (title, metadata, messages with tool calls
/// summarised). Returns the document text for the UI to download.
#[tauri::command]
pub async fn export_session(app: AppHandle, id: String) -> Result<String, String> {
    let session = store::load_session(&app, &id)?.ok_or("session not found")?;
    let mut out = format!(
        "# {}

- Created: {}
- Updated: {}
- Working directory: `{}`
- Messages: {}

---
",
        session.title,
        session.created_at,
        session.updated_at,
        session.cwd,
        session.messages.len(),
    );
    for msg in &session.messages {
        let role = match msg.role {
            Role::User => "User",
            Role::Assistant => "Assistant",
        };
        out.push_str(&format!("
## {role}

"));
        for block in &msg.blocks {
            match block {
                Block::Text { text } => {
                    out.push_str(text);
                    out.push_str("
");
                }
                Block::Thinking { .. } => {}
                Block::ToolUse { name, .. } => {
                    out.push_str(&format!("
> 🔧 Tool call: `{name}`
"));
                }
                Block::ToolResult { is_error, content, .. } => {
                    let first = content.lines().next().unwrap_or("").to_string();
                    let tag = if *is_error { "⚠️" } else { "↳" };
                    let trimmed = if first.chars().count() > 160 {
                        format!("{}…", first.chars().take(160).collect::<String>())
                    } else {
                        first
                    };
                    out.push_str(&format!("> {tag} `{trimmed}`
"));
                }
                Block::Image { .. } => {
                    out.push_str("
> 🖼 (image)
");
                }
            }
        }
    }
    Ok(out)
}

// ---------- Integrated terminal ----------

#[tauri::command]
pub async fn terminal_create(
    app: AppHandle,
    state: S<'_>,
    cwd: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Result<String, String> {
    let dir = match cwd {
        Some(c) if !c.trim().is_empty() => c,
        _ => crate::store::last_cwd(&app).unwrap_or_else(crate::store::home_dir),
    };
    crate::terminal::create(
        &state.terminals,
        &app,
        &dir,
        cols.unwrap_or(80),
        rows.unwrap_or(24),
    )
}

#[tauri::command]
pub async fn terminal_write(
    state: S<'_>,
    id: String,
    data: String,
) -> Result<(), String> {
    crate::terminal::write(&state.terminals, &id, &data)
}

#[tauri::command]
pub async fn terminal_resize(
    state: S<'_>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    crate::terminal::resize(&state.terminals, &id, cols, rows)
}

#[tauri::command]
pub async fn terminal_close(state: S<'_>, id: String) -> Result<(), String> {
    crate::terminal::close(&state.terminals, &id)
}

// ---------- Multi-project workspace ----------

/// Registers an extra workspace root on the session (multi-project).
#[tauri::command]
pub async fn add_project(app: AppHandle, id: String, path: String) -> Result<Session, String> {
    let mut session = store::load_session(&app, &id)?.ok_or("session not found")?;
    let canonical = path.trim_end_matches(|c| c == '\\' || c == '/').to_string();
    if canonical == session.cwd {
        return Ok(session);
    }
    if !session.projects.contains(&canonical) {
        session.projects.push(canonical);
        session.updated_at = crate::models::now_rfc3339();
        store::save_session(&app, &session)?;
    }
    Ok(session)
}

/// Removes an extra workspace root (never the primary cwd).
#[tauri::command]
pub async fn remove_project(app: AppHandle, id: String, path: String) -> Result<Session, String> {
    let mut session = store::load_session(&app, &id)?.ok_or("session not found")?;
    session.projects.retain(|p| *p != path);
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
    Ok(session)
}

/// Promotes an extra project to primary cwd (old primary becomes a project).
#[tauri::command]
pub async fn switch_project(app: AppHandle, id: String, path: String) -> Result<Session, String> {
    let mut session = store::load_session(&app, &id)?.ok_or("session not found")?;
    if session.cwd == path {
        return Ok(session);
    }
    let old = std::mem::replace(&mut session.cwd, path.clone());
    session.projects.retain(|p| *p != path);
    if !session.projects.contains(&old) {
        session.projects.push(old);
    }
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&app, &session)?;
    Ok(session)
}

// ---------- Evaluation harness ----------

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct EvalExpect {
    #[serde(default)]
    pub files_exist: Vec<String>,
    #[serde(default)]
    pub contains: Vec<EvalContains>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct EvalContains {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct EvalScenario {
    pub name: String,
    pub prompt: String,
    pub cwd: String,
    #[serde(default = "default_eval_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub expect: EvalExpect,
    #[serde(default)]
    pub model: Option<String>,
}

fn default_eval_timeout() -> u64 {
    300
}

/// Resolves relative scenario cwd values against the scenarios folder — the
/// fixed eval pack ships with relative paths so it works on any machine.
fn resolve_scenario_cwds(folder: &str, scenarios: &mut [EvalScenario]) {
    for sc in scenarios.iter_mut() {
        if !sc.cwd.is_empty() && !std::path::Path::new(&sc.cwd).is_absolute() {
            sc.cwd = std::path::Path::new(folder)
                .join(&sc.cwd)
                .to_string_lossy()
                .to_string();
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct EvalResult {
    pub name: String,
    pub passed: bool,
    pub duration_secs: f64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub error: Option<String>,
}

/// Runs every `*.json` scenario in `folder` through a real session:
/// create session → send prompt → wait for the turn to finish → verify
/// expectations (files exist / file contains text) → delete the session.
#[tauri::command]
pub async fn eval_run(
    app: AppHandle,
    state: S<'_>,
    folder: String,
) -> Result<Vec<EvalResult>, String> {
    let mut scenarios: Vec<EvalScenario> = Vec::new();
    let entries = std::fs::read_dir(&folder).map_err(|e| format!("read eval folder: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        match serde_json::from_str::<EvalScenario>(&raw) {
            Ok(sc) => scenarios.push(sc),
            Err(e) => {
                scenarios.push(EvalScenario {
                    name: path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("invalid")
                        .to_string(),
                    prompt: String::new(),
                    cwd: folder.clone(),
                    timeout_secs: 1,
                    expect: EvalExpect { files_exist: vec![], contains: vec![] },
                    model: None,
                });
                // mark as failed via a synthetic scenario that will error below
                let _ = e;
                // replace with a name-only marker — simplest: remember parse error
                // (handled by pushing an empty prompt; run loop reports "empty prompt")
            }
        }
    }
    resolve_scenario_cwds(&folder, &mut scenarios);
    scenarios.sort_by(|a, b| a.name.cmp(&b.name));

    run_scenarios(app, state, scenarios).await
}

#[tauri::command]
pub async fn eval_compare(
    app: AppHandle,
    state: S<'_>,
    folder: String,
    models: Vec<String>,
) -> Result<std::collections::BTreeMap<String, Vec<EvalResult>>, String> {
    let mut scenarios: Vec<EvalScenario> = Vec::new();
    let entries = std::fs::read_dir(&folder).map_err(|e| format!("read eval folder: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(sc) = serde_json::from_str::<EvalScenario>(
            &std::fs::read_to_string(&path).unwrap_or_default(),
        ) {
            scenarios.push(sc);
        }
    }
    resolve_scenario_cwds(&folder, &mut scenarios);
    scenarios.sort_by(|a, b| a.name.cmp(&b.name));

    let mut out: std::collections::BTreeMap<String, Vec<EvalResult>> = Default::default();
    for model in models {
        if model.trim().is_empty() {
            continue;
        }
        let mut tagged: Vec<EvalScenario> = scenarios.clone();
        for sc in &mut tagged {
            sc.model = Some(model.trim().to_string());
            sc.name = format!("{}::{}", model.trim(), sc.name);
        }
        // reuse eval_run by writing a temp scenarios dir per model is wasteful;
        // inline the same loop through the public command:
        match run_scenarios(app.clone(), state.clone(), tagged).await {
            Ok(res) => {
                out.insert(model.trim().to_string(), res);
            }
            Err(e) => {
                out.insert(
                    model.trim().to_string(),
                    vec![EvalResult {
                        name: "ALL".into(),
                        passed: false,
                        duration_secs: 0.0,
                        prompt_tokens: 0,
                        completion_tokens: 0,
                        error: Some(e),
                    }],
                );
            }
        }
    }
    Ok(out)
}

/// Runs scenarios (already loaded) through real isolated sessions.
pub async fn run_scenarios(
    app: AppHandle,
    state: S<'_>,
    scenarios: Vec<EvalScenario>,
) -> Result<Vec<EvalResult>, String> {
    let mut results: Vec<EvalResult> = Vec::new();
    for sc in &scenarios {
        let started = std::time::Instant::now();
        let mut err: Option<String> = None;
        let (mut p_tok, mut c_tok) = (0u64, 0u64);

        if sc.prompt.trim().is_empty() {
            err = Some("invalid scenario file (bad json or empty prompt)".to_string());
        }

        // Workspace isolation: the agent must NEVER edit the user's real
        // project during an eval. Each scenario runs in its own git worktree
        // (branch bytw/eval-<name>), which is removed after verification.
        let mut eval_cwd = sc.cwd.clone();
        let mut eval_wt: Option<String> = None;
        if err.is_none() {
            if !crate::git::is_repo(&sc.cwd) {
                err = Some(
                    "eval scenarios require a git repository for workspace isolation (agent edits must not touch the real project)"
                        .to_string(),
                );
            } else {
                let wt_name = format!("eval-{}", sc.name.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch.to_ascii_lowercase() } else { '-' }).collect::<String>());
                match crate::git::worktree_add(&sc.cwd, &wt_name) {
                    Ok(_) => {
                        eval_wt = Some(wt_name.clone());
                        eval_cwd = crate::git::worktree_path(&sc.cwd, &wt_name)
                            .to_string_lossy()
                            .to_string();
                    }
                    Err(e) => err = Some(format!("worktree create: {e}")),
                }
            }
        }

        let sid = if err.is_none() {
            match create_session(app.clone(), Some(eval_cwd.clone())).await {
                Ok(s) => {
                    let sid = s.id.clone();
                    // hide eval sessions from the sidebar
                    let mut s2 = s.clone();
                    s2.hidden = true;
                    let _ = crate::store::save_session(&app, &s2);
                    sid
                }
                Err(e) => {
                    err = Some(format!("create session: {e}"));
                    String::new()
                }
            }
        } else {
            String::new()
        };

        if err.is_none() {
            if let Err(e) = send_message(
                app.clone(),
                state.clone(),
                sid.clone(),
                sc.prompt.clone(),
                None,
                sc.model.clone(),
                None,
                None,
                None,
                None,
            )
            .await
            {
                err = Some(format!("send: {e}"));
            }
        }

        // wait for the turn to finish
        if err.is_none() {
            let timeout = sc.timeout_secs.max(10);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout);
            loop {
                if !state.busy_sessions.lock().unwrap().contains(&sid) {
                    break;
                }
                if std::time::Instant::now() > deadline {
                    err = Some(format!(
                        "timeout after {timeout}s (turn still running)"
                    ));
                    let _ = cancel_turn(state.clone(), app.clone(), sid.clone()).await;
                    // give the turn a moment to unwind
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }

        // collect usage + verify expectations + verify the turn completed
        let loaded = crate::store::load_session(&app, &sid);
        if let Ok(Some(session)) = loaded {
            p_tok = session.usage.prompt_tokens;
            c_tok = session.usage.completion_tokens;
            // P0: the turn must have produced a final assistant response —
            // busy=false alone only means the loop stopped (it may have died
            // on an error).
            let finished_ok = session
                .messages
                .iter()
                .rev()
                .find(|m| m.role == crate::models::Role::Assistant)
                .map(|m| {
                    m.blocks.iter().any(|b| {
                        matches!(b, crate::models::Block::Text { text } if !text.trim().is_empty())
                    })
                })
                .unwrap_or(false);
            if !finished_ok && err.is_none() {
                err = Some(
                    "turn ended without a final assistant response (possible error or cancellation)"
                        .to_string(),
                );
            }
        } else if err.is_none() {
            err = Some("could not reload the eval session".to_string());
        }

        // P1: assertion paths must stay inside the scenario cwd (no traversal)
        if err.is_none() {
            let cwd_canon = std::fs::canonicalize(&eval_cwd)
                .unwrap_or_else(|_| std::path::PathBuf::from(&eval_cwd));
            let inside = |rel: &str| -> bool {
                let joined = std::path::Path::new(&eval_cwd).join(rel);
                let canon = std::fs::canonicalize(&joined)
                    .unwrap_or_else(|_| joined.clone());
                canon.starts_with(&cwd_canon)
            };
            for f in &sc.expect.files_exist {
                if !inside(f) {
                    err = Some(format!("expected file path escapes cwd: {f}"));
                    break;
                }
                if !std::path::Path::new(&eval_cwd).join(f).exists() {
                    err = Some(format!("expected file missing: {f}"));
                    break;
                }
            }
            if err.is_none() {
                for c in &sc.expect.contains {
                    if !inside(&c.path) {
                        err = Some(format!("contains path escapes cwd: {}", c.path));
                        break;
                    }
                    let path = std::path::Path::new(&eval_cwd).join(&c.path);
                    match std::fs::read_to_string(&path) {
                        Ok(text) if text.contains(&c.text) => {}
                        Ok(_) => {
                            err = Some(format!(
                                "{} does not contain {:?}",
                                c.path,
                                c.text.chars().take(60).collect::<String>()
                            ));
                            break;
                        }
                        Err(e) => {
                            err = Some(format!("read {}: {e}", c.path));
                            break;
                        }
                    }
                }
            }
        }

        // P1: session deletion must be confirmed, or the result is flagged
        if let Err(e) = delete_session(app.clone(), sid).await {
            if err.is_none() {
                err = Some(format!("cleanup: delete session failed: {e}"));
            }
        }
        // Remove the eval worktree (regardless of pass/fail — the diff was
        // already captured in the report). Cleanup errors are REPORTED.
        if let Some(wt_name) = &eval_wt {
            if let Err(e) = crate::git::worktree_remove(&sc.cwd, wt_name) {
                if err.is_none() {
                    err = Some(format!("cleanup: worktree remove failed: {e}"));
                }
            }
        }
        results.push(EvalResult {
            name: sc.name.clone(),
            passed: err.is_none(),
            duration_secs: (started.elapsed().as_secs_f32() * 10.0).round() as f64 / 10.0,
            prompt_tokens: p_tok,
            completion_tokens: c_tok,
            error: err,
        });
    }
    Ok(results)
}

/// Reads the append-only permission audit log (last `limit` lines, newest
/// last). Powers the Security tab's audit viewer in Settings.
#[tauri::command]
pub async fn read_audit_log(app: AppHandle, limit: Option<u32>) -> Result<Vec<String>, String> {
    let dir = store::data_dir(&app)?;
    let text = std::fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();
    let lim = limit.unwrap_or(500).max(1) as usize;
    if lines.len() > lim {
        lines = lines.split_off(lines.len() - lim);
    }
    Ok(lines)
}

/// Resolves a model's capability set (registry prefix match + manual
/// overrides) so the UI can show/hide reasoning controls per model.
#[tauri::command]
pub async fn model_caps(app: AppHandle, model: String) -> Result<crate::capabilities::ModelCaps, String> {
    Ok(crate::capabilities::resolve(&app, &model))
}

/// Orchestrated background tasks for one session (Agents tab in the
/// workspace panel). Returns the same JSON shape as the task_list tool.
#[tauri::command]
pub async fn task_list_for_session(
    state: S<'_>,
    session_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    Ok(crate::orchestrator::list(&state.orchestrator, &session_id)
        .into_iter()
        .map(|(id, task)| {
            let mut v = crate::orchestrator::result_json(&task);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("id".to_string(), serde_json::json!(id));
            }
            v
        })
        .collect())
}
