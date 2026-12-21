//! The main agent loop (`run_turn`): stream a model step, execute its tool
//! calls under the permission gate, feed results back, and repeat until the
//! model answers without tool calls or the turn hits its budget.

use futures_util::future::join_all;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::AppHandle;

use crate::agents;
use crate::events::emit;
use crate::exec::{artifact_output, emit_deliverables, exec_tool, ExecCtx};
use crate::locks::{lock_paths, try_release_if_idle, unlock_paths, BusyGuard};
use crate::models::{Block, Message, ProviderConfig, Role};
use crate::permission::{
    canonical_cwd, fresh_grants, is_low_risk, perm_summary, permit_granted, project_trusted,
    request_permission,
};
use crate::subagent::run_task;
use crate::agent::{message_tokens, stream_step, system_prompt, with_project_rules};
use crate::context::estimate_tokens;
use crate::{store, tools, AppState};

pub async fn run_turn(
    app: AppHandle,
    state: Arc<AppState>,
    session_id: String,
    mut cfg: ProviderConfig,
    mut model: String,
    agent: String,
    cancel: Arc<AtomicBool>,
    thinking_override: Option<u32>,
) {
    let mut did_compact = false;
    let sid = session_id.clone();
    emit(&app, "agent://status", json!({ "session": sid, "state": "running" }));

    // Generation + context limits from Settings (0 max_tokens = provider auto).
    let settings = store::load_settings(&app).unwrap_or_default();
    // Model router (auto mode): classify the request once at turn start and
    // swap in the class's configured model — never mid-turn, so cost stays
    // bounded. Missing/invalid entries fall back to the selected model.
    if let Ok(Some(session_early)) = store::load_session(&app, &sid) {
        if let Some(req) = session_early.messages.iter().rev().find_map(|m| {
            if m.role != Role::User {
                return None;
            }
            m.blocks.iter().find_map(|b| match b {
                Block::Text { text } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
        }) {
            if let Some((pname, mname, class)) = crate::router::pick(&settings, &req) {
                if let Some(pcfg) = settings.providers.iter().find(|p| p.name == pname) {
                    cfg = pcfg.clone();
                    model = mname.clone();
                    emit(
                        &app,
                        "agent://status",
                        json!({ "session": sid, "state": "running",
                                 "router": class.as_str(), "model": mname }),
                    );
                }
            }
        }
    }
    // Capability registry: per-model defaults AND-ed with the provider's
    // manual checkboxes (checkbox stays the hard gate for weird endpoints).
    let mut cfg = cfg;
    let model_caps = crate::capabilities::resolve(&app, &model);
    cfg.capabilities.tools = cfg.capabilities.tools && model_caps.tools;
    cfg.capabilities.vision = cfg.capabilities.vision && model_caps.vision;
    cfg.capabilities.reasoning = cfg.capabilities.reasoning && model_caps.reasoning;
    let max_tokens = settings.max_tokens;
    let context_limit = if model_caps.context_window > 0 {
        settings.context_limit.min(model_caps.context_window)
    } else {
        settings.context_limit
    };
    // Per-message thinking level (composer dropdown) overrides the global
    // settings value for this turn; None = use the settings default.
    let thinking_budget = thinking_override.unwrap_or(settings.thinking_budget);
    let turn_token_budget = settings.max_turn_tokens;
    let turn_cost_budget = settings.max_turn_cost_usd;
    let mut turn_tokens: u64 = 0;
    let mut turn_cost: f64 = 0.0;
    // Consecutive auto-check rounds that failed in this turn (bounded).
    let mut check_rounds = 0u32;
    // Auto-review pass: bounded rounds (findings → fix → re-review).
    let mut review_rounds = 0u32;
    let review_max_rounds = 2u32;
    // Files touched by THIS turn (for turn-scoped review).
    let mut edited_paths: Vec<std::path::PathBuf> = Vec::new();
    // Reliability layer: model-step cap + identical-tool-call loop guard.
    let max_steps = settings.max_steps.max(10);
    let max_repeats = settings.max_tool_repeats.max(1);
    let mut steps = 0u32;
    let mut tool_counts: HashMap<String, u32> = HashMap::new();
    let _busy = BusyGuard { sid: sid.clone(), state: state.clone() };

    let agent_def = agents::primary(&agent);
    let mut defs = tools::definitions_for(&agent_def);
    // `web_search` is only exposed when a Brave Search API key is configured.
    if !settings.search_api_key.trim().is_empty() && agent_def.tools.iter().any(|t| t == "web_search") {
        defs.push(tools::web_search_def());
    }
    // MCP tools from every configured server (`mcp__<server>__<tool>`).
    defs.extend(crate::mcp::tool_defs(&settings.mcp_servers).await);

    loop {
        if cancel.load(Ordering::Relaxed) {
            emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            return;
        }
        steps += 1;
        if steps > max_steps {
            let msg = format!(
                "Turn stopped after {max_steps} model steps (Settings → max steps). Continue with a follow-up message if more work is needed."
            );
            emit(&app, "agent://error", json!({ "session": sid, "message": msg }));
            emit(&app, "agent://status", json!({ "session": sid, "state": "idle" }));
            return;
        }

        // 1. Load session & build request
        let Some(mut session) = store::load_session(&app, &sid).ok().flatten() else {
            emit(&app, "agent://error", json!({ "session": sid, "message": "session not found" }));
            emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
            return;
        };
        // Drain any messages queued while the previous step was running.
        let queued: Vec<Message> = state
            .pending_messages
            .lock()
            .unwrap()
            .remove(&sid)
            .unwrap_or_default();
        if !queued.is_empty() {
            session.messages.extend(queued.clone());
            session.updated_at = crate::models::now_rfc3339();
            if let Err(e) = store::save_session(&app, &session) {
                // Re-queue at the front so messages are never lost on write failure.
                let mut map = state.pending_messages.lock().unwrap();
                let entry = map.entry(sid.clone()).or_default();
                let mut restored = queued;
                restored.append(entry);
                *entry = restored;
                drop(map);
                emit(
                    &app,
                    "agent://error",
                    json!({ "session": sid, "message": format!("failed to persist queued messages: {e}") }),
                );
                emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
                return;
            }
        }
        let cwd = session.cwd.clone();
        let roots: Vec<String> = [cwd.clone()]
            .into_iter()
            .chain(session.projects.iter().cloned())
            .collect();
        let repo_map = crate::index::repo_map(&app, &cwd, 2048);
        let mut system = with_project_rules(system_prompt(&cwd, &agent_def), &cwd, repo_map.as_deref());
        if settings.router_mode == "smart" {
            system.push_str(crate::router::SMART_ADDENDUM);
        }

        // Auto-compaction: when the estimated prompt is close to the MODEL's
        // real window (min of settings and model caps), summarize older
        // history once per turn. The threshold uses the unified history
        // budget — tool schemas and output reserve count against it.
        if !did_compact && session.messages.len() > 4 && context_limit > 0 {
            let budget = crate::context::budget(
                context_limit,
                max_tokens,
                thinking_budget,
                &system,
                &defs,
            );
            // Like-for-like: HISTORY tokens vs the HISTORY budget's 80%.
            // (Comparing the whole request against the history threshold
            // compacted far too early when system+tools were large.)
            let est = session.messages.iter().map(|m| message_tokens(m)).sum::<usize>() as u64;
            let threshold = budget.compact_threshold();
            // minimum-progress guard (OpenHands-style): if compacting would
            // free less than ~10% of the window, skip — a useless compaction
            // still costs a full summarizer request.
            let kept_est: usize = session
                .messages
                .iter()
                .rev()
                .take(6)
                .map(|m| message_tokens(m))
                .sum();
            let freed = est.saturating_sub(kept_est as u64);
            if est > threshold && freed as f64 >= context_limit as f64 * 0.1 {
                // keep the last 2 full turns, not 4 raw messages.
                match crate::compact::compact_history(&mut session, &cfg, &model, 2, context_limit).await
                {
                    Ok(outcome) => {
                        did_compact = true;
                        session.updated_at = crate::models::now_rfc3339();
                        // P0: a failed save must not be reported as success —
                        // the next turn would reload the un-compacted history.
                        match store::save_session(&app, &session) {
                            Ok(()) => {
                                emit(&app, "agent://message-complete", json!({ "session": sid, "message": outcome.summary_user.clone() }));
                                emit(&app, "agent://message-complete", json!({ "session": sid, "message": outcome.ack.clone() }));
                            }
                            Err(e) => {
                                emit(&app, "agent://error", json!({ "session": sid, "message": format!("compacted in memory but failed to persist: {e}") }));
                            }
                        }
                    }
                    Err(e) => {
                        emit(&app, "agent://error", json!({ "session": sid, "message": format!("auto-compact failed: {e}") }));
                    }
                }
            }
        }

        // 2. Stream from provider
        let mut outcome = stream_step(
            &app,
            "agent://token",
            json!({ "session": sid }),
            cfg.clone(),
            model.clone(),
            system.clone(),
            session.messages.clone(),
            defs.clone(),
            max_tokens,
            context_limit,
            thinking_budget,
            &cancel,
        )
        .await;

        // 2b. Model router fallback: if the primary call failed before
        // producing any output, try each configured fallback "provider||model"
        // in order and keep the one that succeeds for the rest of the turn.
        if outcome.error.is_some()
            && !outcome.cancelled
            && outcome.text.trim().is_empty()
            && outcome.thinking.trim().is_empty()
            && outcome.tool_calls.is_empty()
            && !cancel.load(Ordering::Relaxed)
        {
            for entry in &settings.fallback_models {
                let Some((pname, mname)) = entry.split_once("||") else {
                    continue;
                };
                let pname = pname.trim();
                let mname = mname.trim();
                if mname.is_empty() {
                    continue;
                }
                let Some(pcfg) = settings.providers.iter().find(|p| p.name == pname) else {
                    continue;
                };
                if pcfg.name == cfg.name && mname == model {
                    continue;
                }
                let retry = stream_step(
                    &app,
                    "agent://token",
                    json!({ "session": sid }),
                    pcfg.clone(),
                    mname.to_string(),
                    system.clone(),
                    session.messages.clone(),
                    defs.clone(),
                    max_tokens,
                    context_limit,
                    thinking_budget,
                    &cancel,
                )
                .await;
                if retry.error.is_none() && !retry.cancelled {
                    cfg = pcfg.clone();
                    model = mname.to_string();
                    emit(
                        &app,
                        "agent://status",
                        json!({ "session": sid, "state": "running", "fallback": format!("{pname}/{mname}") }),
                    );
                    outcome = retry;
                    break;
                }
                if retry.cancelled {
                    outcome = retry;
                    break;
                }
            }
        }

        // 3. Handle interruption / errors (persist partial text so nothing is lost)
        if outcome.cancelled || outcome.error.is_some() {
            let partial_text = outcome.text.trim().to_string();
            if !partial_text.is_empty() {
                let partial = Message::new(Role::Assistant, vec![Block::text(partial_text)]);
                session.messages.push(partial.clone());
                session.updated_at = crate::models::now_rfc3339();
                let _ = store::save_session(&app, &session);
                emit(&app, "agent://message-complete", json!({ "session": sid, "message": partial }));
            }
            if let Some(msg) = outcome.error {
                emit(&app, "agent://error", json!({ "session": sid, "message": msg }));
                emit(&app, "agent://status", json!({ "session": sid, "state": "error" }));
            } else {
                emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            }
            return;
        }

        // 3b. Token/cost accounting — prefer the provider's real usage when
        // it reported one; fall back to a text-length estimate otherwise.
        let (prompt_tokens, completion_tokens) = if let Some(u) = outcome.usage {
            (u.prompt_tokens, u.completion_tokens)
        } else {
            let p = estimate_tokens(&system) as u64
                + session.messages.iter().map(|m| message_tokens(m) as u64).sum::<u64>();
            let mut completion_src = String::new();
            completion_src.push_str(&outcome.text);
            completion_src.push_str(&outcome.thinking);
            for (_, name, input) in &outcome.tool_calls {
                completion_src.push_str(name);
                completion_src.push_str(&input.to_string());
            }
            (p, estimate_tokens(&completion_src) as u64)
        };
        let step_cost = crate::models::estimate_cost_usd(&model, prompt_tokens, completion_tokens);
        session.usage.prompt_tokens += prompt_tokens;
        session.usage.completion_tokens += completion_tokens;
        session.usage.cost_usd += step_cost;
        session.usage.requests += 1;
        {
            let mu = session.usage.by_model.entry(model.clone()).or_default();
            mu.prompt_tokens += prompt_tokens;
            mu.completion_tokens += completion_tokens;
            mu.cost_usd += step_cost;
            mu.requests += 1;
        }
        {
            let day = chrono::Utc::now().format("%Y-%m-%d").to_string();
            let du = session.usage.by_day.entry(day).or_default();
            du.prompt_tokens += prompt_tokens;
            du.completion_tokens += completion_tokens;
            du.cost_usd += step_cost;
            du.requests += 1;
        }
        session.usage.recent.insert(
            0,
            crate::models::UsageEvent {
                ts: crate::models::now_rfc3339(),
                model: model.clone(),
                prompt_tokens,
                completion_tokens,
                cost_usd: step_cost,
            },
        );
        session.usage.recent.truncate(50);
        emit(
            &app,
            "agent://usage",
            json!({
                "session": sid,
                "usage": session.usage,
                "model": model,
                "step_prompt_tokens": prompt_tokens,
                "step_completion_tokens": completion_tokens,
                "step_cost_usd": step_cost,
                "context_limit": context_limit,
            }),
        );

        // 4. Assemble assistant message
        let mut blocks: Vec<Block> = Vec::new();
        // Keep Anthropic thinking blocks (with signature) so extended thinking
        // survives tool-use continuations; other providers never get one.
        if !outcome.signature.is_empty() && !outcome.thinking.is_empty() {
            blocks.push(Block::Thinking {
                thinking: outcome.thinking.clone(),
                signature: outcome.signature.clone(),
            });
        }
        let text = outcome.text.trim().to_string();
        if !text.is_empty() {
            blocks.push(Block::text(text));
        }
        for (id, name, input) in &outcome.tool_calls {
            blocks.push(Block::ToolUse {
                id: id.clone(),
                name: name.clone(),
                input: input.clone(),
            });
        }
        if blocks.is_empty() {
            if try_release_if_idle(&app, &state, &sid, session.messages.len()) {
                continue;
            }
            emit_deliverables(&app, &sid, &cwd).await;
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

        // 5. Execute tool calls
        if outcome.tool_calls.is_empty() {
            if try_release_if_idle(&app, &state, &sid, session.messages.len()) {
                continue;
            }
            emit_deliverables(&app, &sid, &cwd).await;
            emit(&app, "agent://status", json!({ "session": sid, "state": "idle" }));
            return;
        }

        let exec_ctx = ExecCtx {
            app: app.clone(),
            state: state.clone(),
            sid: sid.clone(),
            cwd: cwd.clone(),
            cfg: cfg.clone(),
            model: model.clone(),
            cancel: cancel.clone(),
            is_subagent: false,
            allowed: agent_def.tools.clone(),
            max_tokens,
            context_limit,
            thinking_budget,
            settings: settings.clone(),
            roots: roots.clone(),
        };

        let mut results: Vec<Block> = Vec::new();
        let mut answered: Vec<String> = Vec::new();
        let mut was_cancelled = false;
        let mut edited = false;
        let mut i = 0usize;

        while i < outcome.tool_calls.len() {
            if cancel.load(Ordering::Relaxed) {
                was_cancelled = true;
                break;
            }
            let (tid, tname, tinput) = outcome.tool_calls[i].clone();

            // Loop guard: the exact same tool call (name + JSON input) may only
            // repeat max_repeats times per turn — beyond that it is refused so
            // the model must change approach instead of spinning.
            let repeat_key = format!(
                "{}::{}",
                tname,
                serde_json::to_string(&tinput).unwrap_or_default()
            );
            let repeat_count = {
                let c = tool_counts.entry(repeat_key).or_insert(0);
                *c += 1;
                *c
            };
            if repeat_count > max_repeats {
                let content = format!(
                    "[loop guard] This exact tool call already ran {max_repeats} time(s) this turn. Do not repeat it — change the input, use different tools, or report the blocker to the user."
                );
                emit(
                    &app,
                    "agent://tool-start",
                    json!({ "session": sid, "id": tid, "name": tname, "input": tinput }),
                );
                emit(
                    &app,
                    "agent://tool-end",
                    json!({ "session": sid, "id": tid, "output": content, "is_error": true }),
                );
                results.push(Block::ToolResult { tool_use_id: tid, content, is_error: true });
                i += 1;
                continue;
            }

            if tools::is_gated(&tname) {
                // Gated tools run one at a time behind an explicit approval.
                emit(
                    &app,
                    "agent://tool-start",
                    json!({ "session": sid, "id": tid, "name": tname, "input": tinput }),
                );
                if tname == "bash" {
                    let cmd = tinput.get("command").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(hit) =
                        tools::bash::blocked_reason(cmd, &settings.command_blocklist)
                    {
                        let content = format!(
                            "Command blocked by Settings command_blocklist (matched '{hit}')."
                        );
                        answered.push(tid.clone());
                        emit(
                            &app,
                            "agent://tool-end",
                            json!({ "session": sid, "id": tid, "output": content, "is_error": true }),
                        );
                        results.push(Block::ToolResult {
                            tool_use_id: tid,
                            content,
                            is_error: true,
                        });
                        i += 1;
                        continue;
                    }
                }
                let grants = fresh_grants(&app, &sid);
                let destructive = tname == "bash"
                    && tools::bash::is_destructive(
                        tinput.get("command").and_then(|v| v.as_str()).unwrap_or(""),
                    );
                let auto_ok = !destructive
                    && settings.permission_mode == "auto"
                    && is_low_risk(&tname, &tinput);
                let approved = if (!destructive && permit_granted(&grants, &tname, &tinput, &cwd))
                    || auto_ok
                {
                    true
                } else {
                    request_permission(&app, &state, &sid, &tname, &tinput, &cwd, None).await
                };
                let output = if approved {
                    // P0 safety: a file mutation only runs when its pre-change
                    // checkpoint succeeded — a failed snapshot means no undo.
                    let mut mutation_paths: Vec<std::path::PathBuf> = Vec::new();
                    let mut checkpoint_error: Option<String> = None;
                    if matches!(tname.as_str(), "write" | "edit" | "multi_edit") {
                        mutation_paths = crate::tools::fs::touched_paths(&tname, &tinput, &cwd);
                        let pairs: Vec<(String, std::path::PathBuf)> = mutation_paths
                            .iter()
                            .map(|p| (p.to_string_lossy().to_string(), p.clone()))
                            .collect();
                        if let Err(e) = crate::checkpoint::snapshot(
                            &app,
                            &sid,
                            &tname,
                            &perm_summary(&tname, &tinput),
                            &pairs,
                        ) {
                            checkpoint_error =
                                Some(format!("Checkpoint failed, mutation refused: {e}"));
                        }
                    }
                    // Cross-session file ownership: refuse paths another live
                    // session is mutating right now.
                    if checkpoint_error.is_none() && !mutation_paths.is_empty() {
                        if let Err(e) = lock_paths(&state, &sid, &mutation_paths) {
                            checkpoint_error = Some(e);
                        }
                    }
                    for p in &mutation_paths {
                        if !edited_paths.contains(p) {
                            edited_paths.push(p.clone());
                        }
                    }
                    if let Some(content) = checkpoint_error {
                        Err(content)
                    } else if let Err(je) =
                        crate::journal::mark_started(&app, &sid, &tid, &tname)
                    {
                        unlock_paths(&state, &sid, &mutation_paths);
                        Err(format!("Refusing to run tool (journal write failed): {je}"))
                    } else {
                        // Durable journal: started BEFORE execution, completed
                        // with the result BEFORE the model step continues.
                        let out = exec_tool(&exec_ctx, &tid, &tname, &tinput).await;
                        let jres = match &out {
                            Ok(s) => {
                                crate::journal::mark_completed(&app, &sid, &tid, &tname, s, false)
                            }
                            Err(e) => {
                                crate::journal::mark_completed(&app, &sid, &tid, &tname, e, true)
                            }
                        };
                        if let Err(je) = jres {
                            eprintln!("[journal] mark_completed failed for {tid}: {je}");
                        }
                        unlock_paths(&state, &sid, &mutation_paths);
                        out
                    }
                } else {
                    Err("User denied this action.".to_string())
                };
                let is_error = output.is_err();
                let content = match output {
                    Ok(s) => artifact_output(&app, &sid, &tid, s),
                    Err(e) => e,
                };
                if !is_error && matches!(tname.as_str(), "write" | "edit" | "multi_edit") {
                    edited = true;
                }
                answered.push(tid.clone());
                emit(
                    &app,
                    "agent://tool-end",
                    json!({ "session": sid, "id": tid, "output": content, "is_error": is_error }),
                );
                results.push(Block::ToolResult { tool_use_id: tid, content, is_error });
                i += 1;
                continue;
            }

            // Contiguous non-gated calls (read/glob/grep/task) run concurrently;
            // join_all keeps the results in the same order as the tool calls.
            let start = i;
            while i < outcome.tool_calls.len() && !tools::is_gated(&outcome.tool_calls[i].1) {
                i += 1;
            }
            // Loop guard also applies to concurrent (non-gated) calls.
            let mut batch_calls: Vec<(String, String, Value)> = Vec::new();
            for k in start..i {
                let (tid, tname, tinput) = outcome.tool_calls[k].clone();
                let repeat_key = format!(
                    "{}::{}",
                    tname,
                    serde_json::to_string(&tinput).unwrap_or_default()
                );
                let repeat_count = {
                    let c = tool_counts.entry(repeat_key).or_insert(0);
                    *c += 1;
                    *c
                };
                if repeat_count > max_repeats {
                    let content = format!(
                        "[loop guard] This exact tool call already ran {max_repeats} time(s) this turn. Do not repeat it — change the input, use different tools, or report the blocker to the user."
                    );
                    emit(
                        &app,
                        "agent://tool-start",
                        json!({ "session": sid, "id": tid, "name": tname, "input": tinput }),
                    );
                    emit(
                        &app,
                        "agent://tool-end",
                        json!({ "session": sid, "id": tid, "output": content, "is_error": true }),
                    );
                    answered.push(tid.clone());
                    results.push(Block::ToolResult { tool_use_id: tid, content, is_error: true });
                    continue;
                }
                batch_calls.push((tid, tname, tinput));
            }
            let futs = batch_calls.into_iter().map(|(tid, tname, tinput)| {
                let ctx = exec_ctx.clone();
                async move {
                    emit(
                        &ctx.app,
                        "agent://tool-start",
                        json!({ "session": ctx.sid, "id": tid, "name": tname, "input": tinput }),
                    );
                    let output = if let Err(je) =
                        crate::journal::mark_started(&ctx.app, &ctx.sid, &tid, &tname)
                    {
                        Err(format!("Refusing to run tool (journal write failed): {je}"))
                    } else {
                        let out = exec_tool(&ctx, &tid, &tname, &tinput).await;
                        let jres = match &out {
                            Ok(s) => {
                                crate::journal::mark_completed(&ctx.app, &ctx.sid, &tid, &tname, s, false)
                            }
                            Err(e) => {
                                crate::journal::mark_completed(&ctx.app, &ctx.sid, &tid, &tname, e, true)
                            }
                        };
                        if let Err(je) = jres {
                            eprintln!("[journal] mark_completed failed for {tid}: {je}");
                            out.map(|s| format!("{s}\n\n[warning: journal completion write failed ({je}) — verify state before repeating this action]"))
                        } else {
                            out
                        }
                    };
                    let is_error = output.is_err();
                    let content = match output {
                        Ok(s) => artifact_output(&ctx.app, &ctx.sid, &tid, s),
                        Err(e) => e,
                    };
                    emit(
                        &ctx.app,
                        "agent://tool-end",
                        json!({ "session": ctx.sid, "id": tid, "output": content, "is_error": is_error }),
                    );
                    (tid, content, is_error)
                }
            });
            let batch: Vec<(String, String, bool)> = join_all(futs).await;
            for (tid, content, is_error) in batch {
                answered.push(tid.clone());
                results.push(Block::ToolResult { tool_use_id: tid, content, is_error });
            }
        }

        // Cancelled mid-tools: close remaining calls so the history stays API-valid
        if was_cancelled {
            for (tid, _, _) in &outcome.tool_calls {
                if !answered.contains(tid) {
                    results.push(Block::ToolResult {
                        tool_use_id: tid.clone(),
                        content: "[turn cancelled by user]".into(),
                        is_error: true,
                    });
                }
            }
        }

        // Auto-check: after a successful file edit, run the project's
        // verification pipeline (profile from .bytwcode/config.json or the
        // legacy check_command) and append its output to the last tool result
        // so the model sees failures before it finishes. Stops at the first
        // failing step — the model repairs before re-verification.
        if edited && !was_cancelled {
            for cmd in crate::project::verification_steps(&cwd) {
                let blocked = tools::bash::blocked_reason(&cmd, &settings.command_blocklist);
                let allowed = if blocked.is_some() {
                    false
                } else {
                    let live = store::load_settings(&app).unwrap_or_else(|_| settings.clone());
                    if project_trusted(&live, &cwd) {
                        true
                    } else {
                        let input = json!({ "command": cmd, "cwd": cwd });
                        let scoped = Some(format!("project::{}", canonical_cwd(&cwd)));
                        request_permission(
                            &app,
                            &state,
                            &sid,
                            "auto-check",
                            &input,
                            &cwd,
                            scoped,
                        )
                        .await
                    }
                };
                let max_rounds = settings.check_max_rounds.max(1);
                let note = if !allowed {
                    match blocked {
                        Some(hit) => format!(
                            "\n\n[auto-check] Project check command was blocked by Settings command_blocklist (matched '{hit}')."
                        ),
                        None => "\n\n[auto-check] Project check command was skipped: the user did not trust this project's check command (Settings → trusted projects).".to_string(),
                    }
                } else if check_rounds >= max_rounds {
                    format!(
                        "\n\n[auto-check] Auto-debug limit reached ({max_rounds} failed check round(s) this turn). Stopping automatic check runs — summarize remaining failures for the user."
                    )
                } else {
                    check_rounds += 1;
                    let check = tools::execute(
                        "bash",
                        &json!({ "command": cmd, "timeout_secs": 180 }),
                        &cwd,
                        true,
                        tools::bash::sandbox_mode_or_default(&settings.sandbox_mode),
                        &roots,
                    )
                    .await;
                    let body = match check {
                        Ok(s) => s,
                        Err(e) => format!("error: {e}"),
                    };
                    let failed = body.contains("[exit code:") || body.starts_with("error:");
                    if !failed {
                        // Passing check resets the auto-debug round counter.
                        check_rounds = 0;
                    }
                    emit(
                        &app,
                        "agent://status",
                        json!({
                            "session": sid, "state": "running", "check": cmd,
                            "round": check_rounds, "max_rounds": max_rounds,
                        }),
                    );
                    format!(
                        "\n\n[auto-check] Project check command ran after your edits (round {check_rounds}/{max_rounds}, {status}): `{cmd}`\n{}\n{guidance}",
                        tools::truncate_chars(&body, 8_000),
                        status = if failed { "failed" } else { "passed" },
                        guidance = if failed {
                            "Fix the errors above, then re-run the check to confirm before finishing."
                        } else {
                            "The check passed — finish up and summarize."
                        }
                    )
                };
                let step_failed = allowed && note.contains("failed");
                if let Some(Block::ToolResult { content, .. }) = results.last_mut() {
                    content.push_str(&note);
                }
                if step_failed {
                    // Repair loop continues on the next model step; run the
                    // remaining pipeline only after this step passes.
                    break;
                }
            }
        }

        // Verification Engine: auto-review pass (bounded, once per turn).
        // After edits passed the checks, a reviewer subagent inspects the
        // diff; blocking findings are fed back so the agent fixes them.
        if settings.auto_review && edited && !was_cancelled && review_rounds < review_max_rounds {
            review_rounds += 1;
            if crate::project::verification_steps(&cwd).is_empty() {
                if let Some(Block::ToolResult { content, .. }) = results.last_mut() {
                    content.push_str(
                        "

[verify] No verification pipeline is configured — set check_command or verification_commands in .bytwcode/config.json so edits are actually tested.",
                    );
                }
            }
            // Scope the review to files THIS turn actually touched — the raw
            // `git diff` would also include the user's own uncommitted work.
            let touched: Vec<String> = edited_paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            if touched.is_empty() {
                // nothing tracked as edited — skip the review pass
            } else {
            let diff = crate::git::diff_files(&cwd, &touched).unwrap_or_default();
            if !diff.trim().is_empty() {
                let prompt = format!(
                    "Review the changes made in this turn. Report ONLY blocking issues (correctness bugs, regressions, security problems) with file:line references. If there are none, reply with exactly NO_BLOCKING_ISSUES.

<diff>
{}
</diff>",
                    tools::truncate_chars(&diff, 8_000)
                );
                emit(&app, "agent://status", json!({ "session": sid, "state": "running", "review": true }));
                let review_ctx = ExecCtx {
                    app: app.clone(),
                    state: state.clone(),
                    sid: sid.clone(),
                    cwd: cwd.clone(),
                    cfg: cfg.clone(),
                    model: model.clone(),
                    cancel: cancel.clone(),
                    is_subagent: false,
                    allowed: agent_def.tools.clone(),
                    max_tokens,
                    context_limit,
                    thinking_budget,
                    settings: settings.clone(),
                    roots: roots.clone(),
                };
                let review = run_task(
                    &review_ctx,
                    "auto-review",
                    &json!({
                        "description": "Auto review of this turn's changes",
                        "prompt": prompt,
                        "subagent_type": "reviewer",
                    }),
                )
                .await;
                match review {
                    Ok(text) if !text.contains("NO_BLOCKING_ISSUES") => {
                        // Feed the findings back: the loop continues and the
                        // model repairs before summarizing.
                        if let Some(Block::ToolResult { content, .. }) = results.last_mut() {
                            content.push_str(&format!(
                                "

[auto-review round {}/{}] Reviewer found blocking issues:
{}",
                                review_rounds,
                                review_max_rounds,
                                tools::truncate_chars(&text, 2_000)
                            ));
                        } else {
                            // Persist the findings as a user message so the
                            // next model step sees them (same pattern as the
                            // tool-result feed).
                            session.messages.push(Message::new(
                                Role::User,
                                vec![Block::text(format!(
                                    "[auto-review round {}/{}] Reviewer found blocking issues in your changes:
{}",
                                    review_rounds,
                                    review_max_rounds,
                                    tools::truncate_chars(&text, 2_000)
                                ))],
                            ));
                            let _ = store::save_session(&app, &session);
                            emit(&app, "agent://message-complete", json!({ "session": sid, "message": session.messages.last().cloned().unwrap() }));
                        }
                    }
                    _ => {}
                }
            } else if review_rounds >= review_max_rounds {
                if let Some(Block::ToolResult { content, .. }) = results.last_mut() {
                    content.push_str(&format!(
                        "

[auto-review] Stopped after {review_max_rounds} review rounds — remaining findings are noted above."
                    ));
                }
            }
            }
        }

        // 6. Feed tool results back as a user message. Reload from disk first
        //    because tools like `todo_write` persisted session changes while
        //    this loop held an older in-memory copy.
        if !results.is_empty() {
            let mut fresh = store::load_session(&app, &sid).ok().flatten().unwrap_or(session);
            let results_msg = Message::new(Role::User, results);
            fresh.messages.push(results_msg.clone());
            fresh.updated_at = crate::models::now_rfc3339();
            let _ = store::save_session(&app, &fresh);
            emit(&app, "agent://message-complete", json!({ "session": sid, "message": results_msg }));
        }

        if was_cancelled {
            emit(&app, "agent://status", json!({ "session": sid, "state": "cancelled" }));
            return;
        }

        // Per-turn token / cost budget (estimated). Exceeded → stop cleanly
        // with a report instead of burning quota silently.
        turn_tokens += prompt_tokens + completion_tokens;
        turn_cost += step_cost;
        let over_tokens = turn_token_budget > 0 && turn_tokens >= turn_token_budget;
        let over_cost = turn_cost_budget > 0.0 && turn_cost >= turn_cost_budget;
        if over_tokens || over_cost {
            let msg = format!(
                "Turn stopped at its budget: ~{turn_tokens} tokens (~${turn_cost:.4}){} Continue with a follow-up message if more work is needed.",
                if over_tokens {
                    format!(" of ~{turn_token_budget} tokens")
                } else {
                    format!(" of ~${turn_cost_budget:.2}")
                }
            );
            emit(&app, "agent://error", json!({ "session": sid, "message": msg }));
            emit(&app, "agent://status", json!({ "session": sid, "state": "idle" }));
            return;
        }
        // loop continues: provider sees tool results and decides next step
    }
}

