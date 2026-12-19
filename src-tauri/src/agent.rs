use crate::models::{Block, Message, PermDecision, PendingPermission, ProviderConfig, Role};
use crate::providers::StreamEvent;
use crate::{providers, store, tools};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::AppState;

fn emit(app: &AppHandle, event: &str, payload: serde_json::Value) {
    let _ = app.emit(event, payload);
}

fn system_prompt(cwd: &str) -> String {
    format!(
        "You are BytwCode, an AI coding agent running inside a desktop app on the user's machine.\n\
        Working directory: {cwd}\n\
        OS: Windows.\n\n\
        Rules:\n\
        - Use the read/glob/grep tools to inspect the codebase before answering questions about it.\n\
        - Prefer edit over write for existing files; read a file before editing it.\n\
        - Keep responses concise and concrete. Show short code snippets when useful.\n\
        - After making changes, briefly summarize what you did."
    )
}

fn perm_summary(tool: &str, input: &serde_json::Value) -> String {
    let get = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match tool {
        "write" => format!("Create/overwrite file: {}", get("path")),
        "edit" => format!("Edit file: {}", get("path")),
        "bash" => tools::truncate_chars(get("command"), 120),
        other => format!("Run tool: {other}"),
    }
}

/// Fetches the latest grants (respond_permission may have updated them on disk).
fn fresh_grants(app: &AppHandle, session_id: &str) -> Vec<String> {
    store::load_session(app, session_id)
        .ok()
        .flatten()
        .map(|s| s.grants)
        .unwrap_or_default()
}

pub async fn run_turn(
    app: AppHandle,
    state: Arc<AppState>,
    session_id: String,
    cfg: ProviderConfig,
    model: String,
    cancel: Arc<AtomicBool>,
) {
    let sid = session_id.clone();
    emit(&app, "agent://status", json!({ "session": sid, "state": "running" }));

    loop {
        if cancel.load(Ordering::Relaxed) {
            emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            return;
        }

        // 1. Load session & build request
        let Some(mut session) = store::load_session(&app, &sid).ok().flatten() else {
            emit(&app, "agent://error", json!({ "session": sid, "message": "session not found" }));
            emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
            return;
        };
        let cwd = session.cwd.clone();
        let system = system_prompt(&cwd);
        let defs = tools::definitions();

        // 2. Stream from provider
        let (tx, mut rx) = tokio::sync::mpsc::channel::<StreamEvent>(128);
        let cfg2 = cfg.clone();
        let model2 = model.clone();
        let sys2 = system.clone();
        let msgs = session.messages.clone();
        let defs2 = defs;
        tauri::async_runtime::spawn(async move {
            providers::stream_chat(cfg2, model2, sys2, msgs, defs2, tx).await;
        });

        // 3. Consume stream, assemble blocks
        let mut text = String::new();
        let mut order: Vec<usize> = Vec::new();
        let mut acc: HashMap<usize, (String, String, String)> = HashMap::new();
        let mut stream_err: Option<String> = None;
        let mut was_cancelled = false;

        while let Some(ev) = rx.recv().await {
            if cancel.load(Ordering::Relaxed) {
                was_cancelled = true;
                break;
            }
            match ev {
                StreamEvent::TextDelta(delta) => {
                    text.push_str(&delta);
                    emit(&app, "agent://token", json!({ "session": sid, "delta": delta }));
                }
                StreamEvent::ToolUseStart { index, id, name } => {
                    if !acc.contains_key(&index) {
                        order.push(index);
                    }
                    let entry = acc.entry(index).or_default();
                    entry.0 = id;
                    entry.1 = name;
                }
                StreamEvent::ToolUseDelta { index, json_fragment } => {
                    if !acc.contains_key(&index) {
                        order.push(index);
                    }
                    acc.entry(index).or_default().2.push_str(&json_fragment);
                }
                StreamEvent::ToolUseEnd { .. } => {}
                StreamEvent::Done => break,
                StreamEvent::Error(msg) => {
                    stream_err = Some(msg);
                    break;
                }
            }
        }

        // 4. Handle interruption / errors (persist partial text so nothing is lost)
        if was_cancelled || stream_err.is_some() {
            if !text.trim().is_empty() {
                let partial = Message::new(Role::Assistant, vec![Block::text(text.trim().to_string())]);
                session.messages.push(partial.clone());
                session.updated_at = crate::models::now_rfc3339();
                let _ = store::save_session(&app, &session);
                emit(&app, "agent://message-complete", json!({ "session": sid, "message": partial }));
            }
            if let Some(msg) = stream_err {
                emit(&app, "agent://error", json!({ "session": sid, "message": msg }));
                emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
            } else {
                emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            }
            return;
        }

        // 5. Assemble assistant message
        let mut blocks: Vec<Block> = Vec::new();
        if !text.trim().is_empty() {
            blocks.push(Block::text(text.trim().to_string()));
        }
        for idx in &order {
            let (id, name, args) = &acc[idx];
            if name.is_empty() {
                continue;
            }
            let input: serde_json::Value = if args.trim().is_empty() {
                serde_json::Value::Object(serde_json::Map::new())
            } else {
                serde_json::from_str(args).unwrap_or(serde_json::Value::Null)
            };
            blocks.push(Block::ToolUse { id: id.clone(), name: name.clone(), input });
        }
        if blocks.is_empty() {
            emit(&app, "agent://status", json!({ "session": sid, "state": "idle" }));
            return;
        }

        let assistant = Message::new(Role::Assistant, blocks);
        session.messages.push(assistant.clone());
        session.updated_at = crate::models::now_rfc3339();
        if let Err(e) = store::save_session(&app, &session) {
            emit(&app, "agent://error", json!({ "session": sid, "message": format!("save failed: {e}") }));
            emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
            return;
        }
        emit(&app, "agent://message-complete", json!({ "session": sid, "message": assistant }));

        // 6. Execute tool calls
        let tool_uses: Vec<(String, String, serde_json::Value)> = assistant
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::ToolUse { id, name, input } => Some((id.clone(), name.clone(), input.clone())),
                _ => None,
            })
            .collect();

        if tool_uses.is_empty() {
            emit(&app, "agent://status", json!({ "session": sid, "state": "idle" }));
            return;
        }

        let mut results: Vec<Block> = Vec::new();
        let mut answered: Vec<String> = Vec::new();
        let tool_uses_all = tool_uses.clone();

        for (tid, tname, tinput) in tool_uses {
            if cancel.load(Ordering::Relaxed) {
                was_cancelled = true;
                break;
            }
            emit(&app, "agent://tool-start", json!({ "session": sid, "id": tid, "name": tname, "input": tinput }));

            // Permission gate
            let mut approved = true;
            if tools::is_gated(&tname) && !fresh_grants(&app, &sid).contains(&tname) {
                emit(&app, "agent://status", json!({ "session": sid, "state": "waiting_permission" }));
                let pid = uuid::Uuid::new_v4().to_string();
                let (ptx, prx) = tokio::sync::oneshot::channel::<PermDecision>();
                state.pending.lock().unwrap().insert(
                    pid.clone(),
                    PendingPermission { tx: ptx, session_id: sid.clone(), tool: tname.clone() },
                );
                emit(&app, "agent://permission-request", json!({
                    "id": pid, "session": sid, "tool": tname,
                    "input": tinput, "summary": perm_summary(&tname, &tinput),
                }));

                let decision = tokio::select! {
                    d = prx => d.unwrap_or(PermDecision { approve: false, always: false }),
                    _ = tokio::time::sleep(Duration::from_secs(900)) => PermDecision { approve: false, always: false },
                };
                emit(&app, "agent://status", json!({ "session": sid, "state": "running" }));
                if !decision.approve {
                    approved = false;
                }
            }

            let output = if !approved {
                Err("User denied this action.".to_string())
            } else {
                tools::execute(&tname, &tinput, &cwd).await
            };
            let is_error = output.is_err();
            let content = match output {
                Ok(s) => s,
                Err(e) => e,
            };
            answered.push(tid.clone());
            emit(&app, "agent://tool-end", json!({ "session": sid, "id": tid, "output": content, "is_error": is_error }));
            results.push(Block::ToolResult { tool_use_id: tid, content, is_error });
        }

        // Cancelled mid-tools: close remaining calls so the history stays API-valid
        if was_cancelled {
            for (tid, _, _) in &tool_uses_all {
                if !answered.contains(tid) {
                    results.push(Block::ToolResult {
                        tool_use_id: tid.clone(),
                        content: "[turn cancelled by user]".into(),
                        is_error: true,
                    });
                }
            }
        }

        // 7. Feed tool results back as a user message
        if !results.is_empty() {
            let results_msg = Message::new(Role::User, results);
            session.messages.push(results_msg.clone());
            session.updated_at = crate::models::now_rfc3339();
            let _ = store::save_session(&app, &session);
            emit(&app, "agent://message-complete", json!({ "session": sid, "message": results_msg }));
        }

        if was_cancelled {
            emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            return;
        }
        // loop continues: provider sees tool results and decides next step
    }
}
