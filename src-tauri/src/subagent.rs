//! Subagent execution: the `task` tool spawns a fresh-context worker with a
//! restricted tool set, streams progress to the parent conversation and
//! returns the final report.

use futures_util::future::join_all;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

use crate::agents;
use crate::events::emit;
use crate::exec::{exec_tool, ExecCtx};
use crate::locks::{lock_paths, unlock_paths};
use crate::models::{Block, Message, Role};
use crate::permission::progress_summary;
use crate::tools;
use crate::agent::{stream_step, with_project_rules};

/// Runs a subagent (`task` tool) in its own fresh message context and returns
/// its final report to the parent agent.
pub(crate) async fn run_task(parent: &ExecCtx, task_id: &str, input: &Value) -> Result<String, String> {
    if parent.is_subagent {
        return Err("Subagents cannot launch other subagents.".to_string());
    }
    let description = tools::req_str(input, "description")?;
    let prompt = tools::req_str(input, "prompt")?;
    let sub_name = input
        .get("subagent_type")
        .and_then(|v| v.as_str())
        .unwrap_or("general");
    let Some(sub) = agents::subagent_with(sub_name, &parent.cwd) else {
        return Err(format!(
            "Unknown subagent_type '{sub_name}'. Available: {}",
            agents::subagent_names(&parent.cwd).join(", ")
        ));
    };

    let system = format!(
        "You are BytwCode, an AI coding agent running inside a desktop app on the user's machine.\n\
Working directory: {cwd}\n\
OS: Windows.\n\n\
{sub_role}\n\n\
You are running as the '{sub_name}' subagent, launched by the main agent for: {description}\n\
- You cannot see the parent conversation and cannot ask the user questions.\n\
- Work only on the delegated task; do not start unrelated work.\n\
- You have these tools: {sub_tools}.\n\
- Finish with a concise final report: what you found or changed, exact paths (with line numbers where relevant), and anything the main agent still needs to do.",
        cwd = parent.cwd,
        sub_role = sub.role_prompt,
        sub_tools = sub.tools.join(", "),
    );
    let system = with_project_rules(system, &parent.cwd, None);

    // Per-agent model override (Settings → agent_models): "provider||model".
    // Falls back to the parent's provider/model when unset or unresolved.
    let mut sub_cfg = parent.cfg.clone();
    let mut sub_model = parent.model.clone();
    if let Some(ov) = parent.settings.agent_models.get(&sub.name) {
        if let Some((prov, mdl)) = ov.split_once("||") {
            let prov = prov.trim();
            let mdl = mdl.trim();
            if !mdl.is_empty() {
                if !prov.is_empty() {
                    if let Some(p) = parent.settings.providers.iter().find(|p| p.name == prov) {
                        sub_cfg = p.clone();
                    }
                }
                sub_model = mdl.to_string();
            }
        }
    }

    let mut defs = tools::definitions_for(&sub);
    if !parent.settings.search_api_key.trim().is_empty() && sub.tools.iter().any(|t| t == "web_search") {
        defs.push(tools::web_search_def());
    }
    let task_ctx = ExecCtx {
        app: parent.app.clone(),
        state: parent.state.clone(),
        sid: parent.sid.clone(),
        cwd: parent.cwd.clone(),
        cfg: sub_cfg.clone(),
        model: sub_model.clone(),
        cancel: parent.cancel.clone(),
        is_subagent: true,
        allowed: sub.tools.clone(),
        max_tokens: parent.max_tokens,
        context_limit: parent.context_limit,
        thinking_budget: parent.thinking_budget,
        settings: parent.settings.clone(),
        roots: parent.roots.clone(),
    };

    let progress_base = json!({ "session": parent.sid, "id": task_id });
    let mut messages: Vec<Message> = vec![Message::new(Role::User, vec![Block::text(prompt)])];
    const MAX_STEPS: usize = 24;

    for _step in 0..MAX_STEPS {
        if parent.cancel.load(Ordering::Relaxed) {
            return Err("Subagent cancelled.".to_string());
        }

        let outcome = stream_step(
            &parent.app,
            "agent://task-progress",
            progress_base.clone(),
            sub_cfg.clone(),
            sub_model.clone(),
            system.clone(),
            messages.clone(),
            defs.clone(),
            parent.max_tokens,
            parent.context_limit,
            parent.thinking_budget,
            &parent.cancel,
        )
        .await;

        if outcome.cancelled {
            return Err("Subagent cancelled.".to_string());
        }
        if let Some(e) = outcome.error {
            return Err(format!("Subagent error: {e}"));
        }

        let text = outcome.text.trim().to_string();
        let has_tools = !outcome.tool_calls.is_empty();
        let mut blocks: Vec<Block> = Vec::new();
        // Anthropic extended thinking must be echoed back with its signature
        // on tool-use continuations; without a signature it is not stored.
        if !outcome.signature.is_empty() && !outcome.thinking.is_empty() {
            blocks.push(Block::Thinking {
                thinking: outcome.thinking.clone(),
                signature: outcome.signature.clone(),
            });
        }
        if !text.is_empty() {
            blocks.push(Block::text(text.clone()));
        }
        for (id, name, tin) in &outcome.tool_calls {
            blocks.push(Block::ToolUse { id: id.clone(), name: name.clone(), input: tin.clone() });
        }
        if blocks.is_empty() {
            return Ok("Subagent returned no output.".to_string());
        }
        messages.push(Message::new(Role::Assistant, blocks));

        if !has_tools {
            return Ok(if text.is_empty() {
                "Subagent finished without a report.".to_string()
            } else {
                text
            });
        }

        // Execute the subagent's own tool calls (no permission prompts here —
        // gated tools only work when the session already granted them).
        let mut results: Vec<Block> = Vec::new();
        let mut i = 0usize;
        while i < outcome.tool_calls.len() {
            if parent.cancel.load(Ordering::Relaxed) {
                return Err("Subagent cancelled.".to_string());
            }
            let (tid, tname, tinput) = outcome.tool_calls[i].clone();

            let mut note = progress_base.clone();
            if let Some(obj) = note.as_object_mut() {
                obj.insert(
                    "delta".to_string(),
                    Value::String(format!(
                        "\n· {tname} {}\n",
                        progress_summary(&tname, &tinput)
                    )),
                );
            }
            emit(&parent.app, "agent://task-progress", note);

            if tools::is_gated(&tname) {
                // Same mutation-safety contract as the main turn: checkpoint
                // gate + cross-session file lock + journal before executing.
                let mut mutation_paths: Vec<std::path::PathBuf> = Vec::new();
                let mut gate_error: Option<String> = None;
                if matches!(tname.as_str(), "write" | "edit" | "multi_edit") {
                    mutation_paths = crate::tools::fs::touched_paths(&tname, &tinput, &parent.cwd);
                    let pairs: Vec<(String, std::path::PathBuf)> = mutation_paths
                        .iter()
                        .map(|p| (p.to_string_lossy().to_string(), p.clone()))
                        .collect();
                    if let Err(e) = crate::checkpoint::snapshot(
                        &parent.app,
                        &parent.sid,
                        &tname,
                        &progress_summary(&tname, &tinput),
                        &pairs,
                    ) {
                        gate_error = Some(format!("Checkpoint failed, mutation refused: {e}"));
                    }
                }
                if gate_error.is_none() && !mutation_paths.is_empty() {
                    if let Err(e) = lock_paths(&parent.state, &parent.sid, &mutation_paths) {
                        gate_error = Some(e);
                    }
                }
                let output = if let Some(content) = gate_error {
                    Err(content)
                } else if let Err(je) =
                    crate::journal::mark_started(&parent.app, &parent.sid, &tid, &tname)
                {
                    Err(format!("Refusing to run tool (journal write failed): {je}"))
                } else {
                    // Box::pin breaks the exec_tool ↔ run_task async recursion
                    // (run_task dispatches gated tools back through exec_tool).
                    let out = Box::pin(exec_tool(&task_ctx, &tid, &tname, &tinput)).await;
                    let jres = match &out {
                        Ok(s) => crate::journal::mark_completed(
                            &parent.app, &parent.sid, &tid, &tname, s, false,
                        ),
                        Err(e) => crate::journal::mark_completed(
                            &parent.app, &parent.sid, &tid, &tname, e, true,
                        ),
                    };
                    if let Err(je) = jres {
                        eprintln!("[journal] mark_completed failed for {tid}: {je}");
                        out.map(|s| format!("{s}\n\n[warning: journal completion write failed ({je}) — verify state before repeating this action]"))
                    } else {
                        out
                    }
                };
                unlock_paths(&parent.state, &parent.sid, &mutation_paths);
                let is_error = output.is_err();
                let content = match output {
                    Ok(s) => s,
                    Err(e) => e,
                };
                results.push(Block::ToolResult { tool_use_id: tid, content, is_error });
                i += 1;
                continue;
            }

            let start = i;
            while i < outcome.tool_calls.len() && !tools::is_gated(&outcome.tool_calls[i].1) {
                i += 1;
            }
            let futs = (start..i).map(|k| {
                let ctx = task_ctx.clone();
                let (tid, tname, tinput) = outcome.tool_calls[k].clone();
                async move {
                    let output = exec_tool(&ctx, &tid, &tname, &tinput).await;
                    let is_error = output.is_err();
                    let content = match output {
                        Ok(s) => s,
                        Err(e) => e,
                    };
                    (tid, content, is_error)
                }
            });
            let batch: Vec<(String, String, bool)> = join_all(futs).await;
            for (tid, content, is_error) in batch {
                results.push(Block::ToolResult { tool_use_id: tid, content, is_error });
            }
        }
        messages.push(Message::new(Role::User, results));
    }

    Err(format!(
        "Subagent '{sub_name}' did not finish within {MAX_STEPS} steps. Delegate a narrower task or continue the remaining work yourself."
    ))
}

