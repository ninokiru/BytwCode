//! Tool execution: the ExecCtx carried into every call, project hooks and
//! the giant tool dispatcher, plus the interactive tools (ask_user,
//! todo_write) and artifact/summary emission.

use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use std::sync::Arc;
use tauri::AppHandle;

use crate::events::emit;
use crate::models::{ProviderConfig, TodoItem};
use crate::permission::{
    fresh_grants, permit_granted, project_trusted, request_permission,
};
use crate::subagent::run_task;
use crate::{store, tools, AppState};

/// Oversized tool outputs become artifacts: full text lands under
/// `appData/artifacts/<session>/` and the model gets head + tail + the path,
/// so a 200k-line build log cannot eat the context window.
pub(crate) fn artifact_output(app: &AppHandle, sid: &str, tid: &str, out: String) -> String {
    const ARTIFACT_LIMIT: usize = 40_000;
    if out.len() <= ARTIFACT_LIMIT {
        return out;
    }
    let dir = store::data_dir(app)
        .map(|d| d.join("artifacts").join(sid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>()))
        .unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{tid}.txt"));
    let saved = std::fs::write(&path, &out).is_ok();
    let head: String = out.chars().take(8_000).collect();
    let tail: String = {
        let chars: Vec<char> = out.chars().collect();
        let start = chars.len().saturating_sub(2_000);
        chars[start..].iter().collect()
    };
    let loc = if saved {
        path.to_string_lossy().to_string()
    } else {
        "(artifact write failed — output fully truncated)".to_string()
    };
    format!(
        "{head}\n\n… [{omitted} characters omitted — full output saved to: {loc}]\n\n{tail}",
        omitted = out.len() - head.len() - tail.len()
    )
}

/// Everything a tool call needs to run. Cloned into concurrent tool futures.
#[derive(Clone)]
pub(crate) struct ExecCtx {
    pub(crate) app: AppHandle,
    pub(crate) state: Arc<AppState>,
    pub(crate) sid: String,
    pub(crate) cwd: String,
    pub(crate) cfg: ProviderConfig,
    pub(crate) model: String,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) is_subagent: bool,
    pub(crate) allowed: Vec<String>,
    pub(crate) max_tokens: u32,
    pub(crate) context_limit: u32,
    pub(crate) thinking_budget: u32,
    /// Snapshot of Settings taken at turn start (MCP servers, search key, per-agent models).
    pub(crate) settings: crate::models::Settings,
    /// Workspace roots: primary cwd + registered extra projects.
    pub(crate) roots: Vec<String>,
}

/// Tool dispatch with project hooks: pre-tool may deny (non-zero exit),
/// post-tool output is appended as a note. Hooks only run for the main agent
/// of a trusted project — project config is untrusted data.
pub(crate) async fn exec_tool(ctx: &ExecCtx, tid: &str, tname: &str, tinput: &Value) -> Result<String, String> {
    let trusted = project_trusted(&ctx.settings, &ctx.cwd);
    if !ctx.is_subagent && trusted {
        if let Some(out) = crate::project::run_tool_hook(&ctx.cwd, "pre", tname, "start") {
            if let Some(reason) = out.strip_prefix("HOOK_DENY:") {
                return Err(format!(
                    "Blocked by pre-tool hook: {}",
                    tools::truncate_chars(reason.trim(), 500)
                ));
            }
        }
    }
    let result = exec_tool_inner(ctx, tid, tname, tinput).await;
    if !ctx.is_subagent && trusted {
        let status = match &result {
            Ok(_) => "ok",
            Err(_) => "error",
        };
        if let Some(note) = crate::project::run_tool_hook(&ctx.cwd, "post", tname, status) {
            return result.map(|s| format!("{s}

[hook] {note}"));
        }
    }
    result
}

async fn exec_tool_inner(
    ctx: &ExecCtx,
    tid: &str,
    tname: &str,
    tinput: &Value,
) -> Result<String, String> {
    let is_mcp = tname.starts_with("mcp__");
    let has_trusted_mcp = ctx
        .settings
        .mcp_servers
        .iter()
        .any(|s| s.trusted && !s.name.trim().is_empty() && !s.command.trim().is_empty());
    let allowed =
        ctx.allowed.iter().any(|a| *a == tname) || (is_mcp && has_trusted_mcp);
    if !allowed {
        return Err(format!(
            "'{tname}' is not available in this agent mode. Available tools: {}.",
            ctx.allowed.join(", ")
        ));
    }
    if tname == "todo_write" {
        return write_todos(ctx, tinput).await;
    }
    if tname == "ask_user" {
        return ask_user(ctx, tinput).await;
    }
    if tname == "task" {
        let background = tinput.get("background").and_then(|v| v.as_bool()).unwrap_or(false);
        let deps: Vec<String> = tinput
            .get("depends_on")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let use_worktree = tinput
            .get("worktree")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !background && deps.is_empty() && !use_worktree {
            return run_task(ctx, tid, tinput).await;
        }

        // Orchestrated path: register, then run the whole orchestration on a
        // dedicated OS thread with its own current-thread runtime. run_task's
        // future is not Send (guards across awaits inside exec_tool), which
        // makes plain async spawns impossible — a blocking thread sidesteps
        // the Send bound entirely while the main turn stays responsive.
        if let Err(e) = crate::orchestrator::register(
            &ctx.state.orchestrator,
            &ctx.sid,
            tid,
            tinput.get("description").and_then(|v| v.as_str()).unwrap_or("task"),
            tinput.get("subagent_type").and_then(|v| v.as_str()).unwrap_or("general"),
            &deps,
        ) {
            return Err(e);
        }
        let mut task_ctx2 = ctx.clone();
        // Per-task cancellation: task_cancel flips this token and the running
        // subagent stops at the next model/tool boundary.
        if let Some(token) = crate::orchestrator::cancel_token(&ctx.state.orchestrator, &ctx.sid, tid) {
            task_ctx2.cancel = token;
        }
        let task_id2 = tid.to_string();
        let task_input2 = tinput.clone();
        let deps2 = deps.clone();
        let state2 = ctx.state.clone();
        let sid2 = ctx.sid.clone();
        let main_cwd = ctx.cwd.clone();
        let wt_name = format!("task-{}", &task_id2[..8.min(task_id2.len())]);
        let use_wt = use_worktree;
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    crate::orchestrator::set_status(
                        &state2.orchestrator,
                        &sid2,
                        &task_id2,
                        "failed",
                        Some(format!("task worker runtime: {e}")),
                    );
                    return;
                }
            };
            // Worktree isolation: branch bytw/<name> from HEAD, run the
            // subagent there, then merge back into the session cwd.
            let mut worktree: Option<String> = None;
            let mut ctx2 = task_ctx2;
            if use_wt {
                match crate::git::worktree_add(&ctx2.cwd, &wt_name) {
                    Ok(_) => {
                        let wt = crate::git::worktree_path(&ctx2.cwd, &wt_name)
                            .to_string_lossy()
                            .to_string();
                        ctx2.cwd = wt.clone();
                        worktree = Some(wt);
                    }
                    Err(e) => {
                        crate::orchestrator::set_status(
                            &state2.orchestrator,
                            &sid2,
                            &task_id2,
                            "failed",
                            Some(format!("worktree create failed: {e}")),
                        );
                        return;
                    }
                }
            }
            // clones for the post-run status update (the async block moves
            // the originals in)
            let state3 = state2.clone();
            let sid3 = sid2.clone();
            let task_id3 = task_id2.clone();
            let report = rt.block_on(Box::pin(async move {
                if crate::orchestrator::is_cancelled(&state2.orchestrator, &sid2, &task_id2) {
                    return Err("cancelled before start".to_string());
                }
                crate::orchestrator::set_status(
                    &state2.orchestrator,
                    &sid2,
                    &task_id2,
                    "waiting_deps",
                    None,
                );
                let failed = crate::orchestrator::wait_for(
                    &state2.orchestrator,
                    &sid2,
                    &deps2,
                    1800,
                )
                .await;
                if !failed.is_empty() {
                    let msg = format!("dependencies failed: {}", failed.join(", "));
                    crate::orchestrator::set_status(
                        &state2.orchestrator,
                        &sid2,
                        &task_id2,
                        "failed",
                        Some(msg.clone()),
                    );
                    return Err(msg);
                }
                // Concurrency limit: max 2 running background subagents per
                // session — a real semaphore, acquired with cancellation (a
                // cancelled task never steals a slot on a timer).
                let task_cancel_flag = ctx2.cancel.clone();
                let permit = {
                    let sem = crate::orchestrator::session_semaphore(&sid2);
                    let mut acquired: Option<tokio::sync::OwnedSemaphorePermit> = None;
                    loop {
                        tokio::select! {
                            p = sem.clone().acquire_owned() => {
                                acquired = Some(p.map_err(|e| format!("worker semaphore: {e}"))?);
                                break;
                            }
                            _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => {
                                if task_cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                                    break;
                                }
                            }
                        }
                    }
                    match acquired {
                        Some(p) => p,
                        None => {
                            let msg = "cancelled while waiting for a worker slot".to_string();
                            crate::orchestrator::set_status(
                                &state2.orchestrator,
                                &sid2,
                                &task_id2,
                                "cancelled",
                                Some(msg.clone()),
                            );
                            return Err(msg);
                        }
                    }
                };
                let _guard = permit; // released when the run ends (ok or fail)
                // Retry policy: one automatic retry after a failure.
                let mut outcome = Err(String::new());
                for attempt in 1..=2 {
                    if crate::orchestrator::is_cancelled(&state2.orchestrator, &sid2, &task_id2)
                        || task_cancel_flag.load(std::sync::atomic::Ordering::SeqCst)
                    {
                        return Err("cancelled".to_string());
                    }
                    crate::orchestrator::set_status(
                        &state2.orchestrator,
                        &sid2,
                        &task_id2,
                        "running",
                        None,
                    );
                    crate::orchestrator::mark_attempt(&state2.orchestrator, &sid2, &task_id2, attempt);
                    outcome = run_task(&ctx2, &task_id2, &task_input2).await;
                    if outcome.is_ok() {
                        break;
                    }
                    if attempt == 1 {
                        crate::orchestrator::set_status(
                            &state2.orchestrator,
                            &sid2,
                            &task_id2,
                            "queued",
                            Some("failed once — retrying".to_string()),
                        );
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                }
                let mut report = outcome;
                if let Ok(rep) = &mut report {
                    if worktree.is_some() {
                        match crate::git::worktree_merge(&main_cwd, &wt_name) {
                            Ok(_) => {
                                let _ = crate::git::worktree_remove(&main_cwd, &wt_name);
                                rep.push_str(&format!(
                                    "\n\n[worktree '{wt_name}' merged back and removed]"
                                ));
                            }
                            Err(conflict) => {
                                rep.push_str(&format!(
                                    "\n\n[worktree '{wt_name}' kept — merge conflicted: {conflict}]"
                                ));
                            }
                        }
                    }
                }
                report
            }));
            match report {
                Ok(rep) => {
                    crate::orchestrator::set_status(
                        &state3.orchestrator,
                        &sid3,
                        &task_id3,
                        "done",
                        Some(rep),
                    );
                }
                Err(e) => {
                    crate::orchestrator::set_status(
                        &state3.orchestrator,
                        &sid3,
                        &task_id3,
                        "failed",
                        Some(e),
                    );
                }
            }
        });
        return Ok(format!(
            "Task '{tid}' submitted{} (subagent runs in the background). Read its report with task_result(id: {tid}), list with task_list.{}",
            if deps.is_empty() { "" } else { " — waiting for dependencies" },
            if background { "" } else { " NOTE: depends_on implies background execution." }
        ));
    }
    if tname == "task_result" {
        let id = tinput.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let Some(state) = crate::orchestrator::get(&ctx.state.orchestrator, &ctx.sid, id) else {
            return Err(format!("no orchestrated task '{id}' in this session"));
        };
        return Ok(crate::orchestrator::result_json(&state).to_string());
    }
    if tname == "task_list" {
        return Ok(crate::orchestrator::list_json(&ctx.state.orchestrator, &ctx.sid).to_string());
    }
    if tname == "task_cancel" {
        let id = tinput.get("id").and_then(|v| v.as_str()).unwrap_or("");
        return crate::orchestrator::cancel(&ctx.state.orchestrator, &ctx.sid, id);
    }
    if tname == "git_status" {
        let cwd = ctx.cwd.clone();
        return tauri::async_runtime::spawn_blocking(move || crate::git::status(&cwd))
            .await
            .map_err(|e| format!("git_status task failed: {e}"))?
            .map(|s| tools::cap_output(&s));
    }
    if tname == "git_diff" {
        let cwd = ctx.cwd.clone();
        let staged = tools::opt_bool(tinput, "staged");
        return tauri::async_runtime::spawn_blocking(move || crate::git::diff(&cwd, staged))
            .await
            .map_err(|e| format!("git_diff task failed: {e}"))?
            .map(|s| tools::cap_output(&s));
    }
    if tname == "git_log" {
        let cwd = ctx.cwd.clone();
        let limit = tinput
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(15)
            .clamp(1, 50) as u32;
        return tauri::async_runtime::spawn_blocking(move || crate::git::log(&cwd, limit))
            .await
            .map_err(|e| format!("git_log task failed: {e}"))?
            .map(|s| tools::cap_output(&s));
    }
    if is_mcp {
        return crate::mcp::call_tool(&ctx.settings.mcp_servers, tname, tinput).await;
    }
    if tname == "impact_analysis" {
        let symbol = tinput.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if symbol.trim().is_empty() {
            return Err("'name' is required.".to_string());
        }
        let app2 = ctx.app.clone();
        let cwd2 = ctx.cwd.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            match crate::index::impact_analysis(&app2, &cwd2, &symbol) {
                Ok(list) if list.is_empty() => {
                    Ok(format!("No files reference '{symbol}' — safe to change."))
                }
                Ok(list) => {
                    let mut out = format!(
                        "Impact of changing '{symbol}' (files affected, most important first):
"
                    );
                    for (file, score) in list.iter().take(30) {
                        out.push_str(&format!("  {file} [importance {score}]
"));
                    }
                    out.push_str(
                        "
Read the referencing call sites before changing the signature or behavior.",
                    );
                    Ok(out)
                }
                Err(e) => Err(e),
            }
        })
        .await
        .unwrap_or_else(|e| Err(format!("impact worker: {e}")));
    }
    if tname == "lsp_diagnostics" || tname == "lsp_definition" || tname == "lsp_references" {
        let lsp_cfg = crate::project::lsp_servers_for(&ctx.cwd);
        if lsp_cfg.is_empty() {
            return Err(
                "No language servers configured. Add lsp_servers to .bytwcode/config.json (e.g. \"rust\": {\"command\": \"rust-analyzer\"}) and make sure the server binary is installed."
                    .to_string(),
            );
        }
        let path = tinput.get("path").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let line = tinput.get("line").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
        let character = tinput.get("character").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
        let op = tname.to_string();
        let lsp_state = ctx.state.clone();
        let lsp_cwd = ctx.cwd.clone();
        return tauri::async_runtime::spawn_blocking(move || match op.as_str() {
            "lsp_diagnostics" => crate::lsp::diagnostics(
                &lsp_state.lsp,
                &lsp_cwd,
                &lsp_cfg,
                if path.is_empty() { None } else { Some(path) },
            ),
            "lsp_definition" => crate::lsp::definition(
                &lsp_state.lsp,
                &lsp_cwd,
                &lsp_cfg,
                path,
                line,
                character,
            ),
            _ => crate::lsp::references(&lsp_state.lsp, &lsp_cwd, &lsp_cfg, path, line, character),
        })
        .await
        .unwrap_or_else(|e| Err(format!("lsp worker: {e}")));
    }
    if tname == "semantic_search" {
        let query = tinput.get("query").and_then(|v| v.as_str()).unwrap_or("");
        let k = tinput.get("k").and_then(|v| v.as_u64()).unwrap_or(8).clamp(1, 20) as usize;
        if query.trim().is_empty() {
            return Err("'query' is required.".to_string());
        }
        // Embeddings via the default provider when configured (must be
        // OpenAI-compatible — Anthropic has no /embeddings endpoint).
        let embed_cfg = {
            let provider_name = ctx.settings.default_provider.clone().unwrap_or_default();
            let provider = ctx
                .settings
                .providers
                .iter()
                .find(|p| p.name == provider_name);
            match provider {
                Some(p) if !ctx.settings.embedding_model.is_empty() && !p.kind.is_anthropic() => {
                    let base = if p.base_url.trim().is_empty() {
                        crate::models::ProviderKind::default_base_url(&p.kind).to_string()
                    } else {
                        p.base_url.trim().trim_end_matches('/').to_string()
                    };
                    Some((base, p.api_key.clone(), ctx.settings.embedding_model.clone(), p.name.clone()))
                }
                _ => None,
            }
        };
        let results = crate::search::search(&ctx.app, &ctx.cwd, query, k, embed_cfg).await;
        match results {
            Ok(list) if list.is_empty() => {
                return Ok("No matching chunks found.".to_string());
            }
            Ok(list) => {
                let mut out = String::from("Semantic search results (file:line — snippet, best first):
");
                for (file, line, snippet, score) in &list {
                    let snip: String = snippet
                        .chars()
                        .take(200)
                        .collect::<String>()
                        .replace('\n', " ");
                    out.push_str(&format!(
                        "- {file}:{line} [{score:.3}] {snip}
"
                    ));
                }
                return Ok(out);
            }
            Err(e) => return Err(e),
        }
    }
    if tname == "web_search" {
        let key = ctx.settings.search_api_key.trim();
        if key.is_empty() {
            return Err("web_search needs a Brave Search API key in Settings.".to_string());
        }
        return tools::net::web_search(tinput, key)
            .await
            .map(|s| tools::cap_output(&s));
    }
    if tname == "find_symbol" || tname == "code_refs" {
        let arg_key = if tname == "find_symbol" { "query" } else { "name" };
        let arg = tinput
            .get(arg_key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if arg.trim().is_empty() {
            return Err(format!("'{arg_key}' is required."));
        }
        let app = ctx.app.clone();
        let cwd = ctx.cwd.clone();
        let is_find = tname == "find_symbol";
        let res = tauri::async_runtime::spawn_blocking(move || {
            if is_find {
                crate::index::find_symbol(&app, &cwd, &arg).map(|syms| {
                    syms.into_iter()
                        .map(|s| {
                            format!(
                                "{} ({}) {}:{} — {}",
                                s.name, s.kind, s.file, s.line, s.signature
                            )
                        })
                        .collect::<Vec<_>>()
                })
            } else {
                crate::index::code_refs(&app, &cwd, &arg)
            }
        })
        .await
        .map_err(|e| format!("index task failed: {e}"))?;
        let list = res?;
        if list.is_empty() {
            return Ok("(no matches)".to_string());
        }
        let mut out = list.join("\n");
        if !is_find {
            out.push_str(
                "\n\nCombine with find_symbol for the definition; edit callers only after reading each site.",
            );
        }
        return Ok(out);
    }
    if tname == "bash" {
        let cmd = tinput
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if let Some(hit) = tools::bash::blocked_reason(cmd, &ctx.settings.command_blocklist) {
            return Err(format!(
                "Command blocked by Settings command_blocklist (matched '{hit}')."
            ));
        }
        if !tools::bash::allowlisted(cmd, &ctx.settings.bash_allowlist) {
            return Err(format!(
                "Restricted bash mode: only commands starting with an allowlisted executable are permitted (Settings → bash allowlist). Command '{}…' is not allowlisted.",
                tools::truncate_chars(cmd, 60)
            ));
        }
        if ctx.is_subagent && tools::bash::is_destructive(cmd) {
            return Err(
                "Destructive shell commands cannot run from a subagent; ask the main agent so the user can approve them explicitly."
                    .to_string(),
            );
        }
    }
    // ----- Sandbox layer (bash + bash_bg) -----
    let sandbox = tools::bash::sandbox_mode_or_default(&ctx.settings.sandbox_mode);
    if sandbox != "off" && (tname == "bash" || tname == "bash_bg") {
        let cmd_str = tinput.get("command").and_then(|v| v.as_str()).unwrap_or("");
        // Network access: strict refuses outright; workspace requires the
        // scoped "bash:network" grant (ask-once / always-allow like any
        // other permission).
        if tools::bash::uses_network(cmd_str) {
            if sandbox == "strict" {
                return Err(format!(
                    "Sandbox (strict) refuses network access. Command '{}…' cannot run here.",
                    tools::truncate_chars(cmd_str, 60)
                ));
            }
            let net_grants = fresh_grants(&ctx.app, &ctx.sid);
            if !net_grants.iter().any(|g| g == "bash:network") {
                let approved = request_permission(&ctx.app, &ctx.state, &ctx.sid, tname, tinput, &ctx.cwd, Some("bash:network".into())).await;
                if !approved {
                    return Err("Network command was not approved.".to_string());
                }
            }
        }
        // File writes via redirection must stay inside the workspace.
        if tools::bash::redirect_escapes_workspace(cmd_str, &ctx.cwd)
            && !ctx.settings.allow_outside_workspace
        {
            return Err(format!(
                "Sandbox refuses a write outside the workspace (redirect target in '{}…'). Keep outputs inside the project folder or enable 'Allow outside workspace' in Settings.",
                tools::truncate_chars(cmd_str, 60)
            ));
        }
    }
    if tname == "bash_bg" {
        // P1 hardening: subagents never spawn background shells — the intercept
        // below would otherwise bypass the session permission gate entirely.
        if ctx.is_subagent {
            return Err(
                "Background shell jobs cannot run from a subagent; ask the main agent so the user can approve them explicitly."
                    .to_string(),
            );
        }
        let cmd = tinput
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if cmd.trim().is_empty() {
            return Err("'command' is required.".to_string());
        }
        if let Some(hit) = tools::bash::blocked_reason(&cmd, &ctx.settings.command_blocklist) {
            return Err(format!("Command blocked by Settings command_blocklist (matched '{hit}')."));
        }
        if !tools::bash::allowlisted(&cmd, &ctx.settings.bash_allowlist) {
            return Err("Restricted bash mode: background jobs must also be allowlisted (Settings → bash allowlist).".to_string());
        }
        return crate::jobs::spawn(&ctx.state.jobs, &ctx.sid, &cmd, &ctx.cwd);
    }
    if tname == "job_list" {
        return Ok(serde_json::to_string(&crate::jobs::list(&ctx.state.jobs, &ctx.sid))
            .unwrap_or_else(|_| "{}".to_string()));
    }
    if tname == "job_output" {
        let id = tinput.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let clear = tools::opt_bool(tinput, "clear");
        return crate::jobs::output(&ctx.state.jobs, &ctx.sid, &id, clear)
            .await
            .map(|v| tools::cap_output(&v.to_string()));
    }
    if tname == "job_wait" {
        let id = tinput.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let timeout = tinput.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(60).min(600);
        return crate::jobs::wait(&ctx.state.jobs, &ctx.sid, &id, timeout)
            .await
            .map(|v| tools::cap_output(&v.to_string()));
    }
    if tname == "job_cancel" {
        let id = tinput.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        return crate::jobs::cancel(&ctx.state.jobs, &ctx.sid, &id).await;
    }
    if ctx.is_subagent && tools::is_gated(tname) {
        // Subagents never raise permission prompts (that would race with the
        // main agent's UI dialog) — gated tools work only if already granted
        // for this tool or for the exact command/path.
        let granted = permit_granted(&fresh_grants(&ctx.app, &ctx.sid), tname, tinput, &ctx.cwd);
        if !granted {
            return Err(format!(
                "Tool '{tname}' is not available to subagents in this session: the user has not granted it. Report what needs to be done in your final answer so the main agent can ask the user to approve '{tname}'."
            ));
        }
    }
    // Repeat guard: the model re-issuing the identical call is usually a
    // stuck loop — remind it to change approach (advisory, not blocking).
    let repeats = {
        let mut turns = ctx.state.tool_repeats.lock().unwrap();
        let calls = turns.entry(ctx.sid.clone()).or_default();
        let n = calls
            .entry(format!("{tname}::{}", canonical_input(tinput)))
            .or_insert(0);
        *n += 1;
        *n
    };
    let out = tools::execute(
        tname,
        tinput,
        &ctx.cwd,
        !ctx.settings.allow_outside_workspace,
        tools::bash::sandbox_mode_or_default(&ctx.settings.sandbox_mode),
        &ctx.roots,
    )
    .await;
    if repeats >= 3 {
        let note = format!(
            "[repeat guard] This exact tool call has already run {repeats} times in this turn. If you are stuck, change approach or finish with an answer.\n\n"
        );
        return match out {
            Ok(s) => Ok(format!("{note}{s}")),
            Err(e) => Err(format!("{note}{e}")),
        };
    }
    out
}

/// Stable string for a tool input so identical calls compare equal even when
/// JSON keys arrive in a different order.
fn canonical_input(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}={}", k, canonical_input(&map[k])))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(a) => {
            let inner: Vec<String> = a.iter().map(canonical_input).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}


/// `ask_user` pauses the run until the human answers in the UI; the answer
/// comes back as the tool result so the model can act on it directly.
async fn ask_user(ctx: &ExecCtx, input: &Value) -> Result<String, String> {
    let question = input
        .get("question")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if question.is_empty() {
        return Err("missing parameter: question".to_string());
    }
    let choices: Vec<String> = input
        .get("choices")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let qid = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    ctx.state
        .pending_questions
        .lock()
        .unwrap()
        .insert(qid.clone(), tx);
    emit(
        &ctx.app,
        "agent://question",
        json!({ "id": qid, "session": ctx.sid, "question": question, "choices": choices }),
    );
    let answer = tokio::select! {
        a = rx => a.unwrap_or_default(),
        _ = tokio::time::sleep(Duration::from_secs(3600)) => String::new(),
    };
    if answer.trim().is_empty() {
        Err("The user did not answer the question.".to_string())
    } else {
        Ok(format!("The user answered: {}", answer.trim()))
    }
}

/// Emits the per-turn workspace summary (changed files from git) so the UI
/// can show what this turn delivered. Silent when cwd is not a git repo.
pub(crate) async fn emit_deliverables(app: &AppHandle, sid: &str, cwd: &str) {
    if !crate::git::is_repo(cwd) {
        return;
    }
    let cwd2 = cwd.to_string();
    let out = tauri::async_runtime::spawn_blocking(move || crate::git::status(&cwd2)).await;
    let Ok(Ok(text)) = out else {
        return;
    };
    let files: Vec<Value> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim_end();
            if l.starts_with("##") || l.trim().is_empty() {
                return None;
            }
            let cut = l.char_indices().nth(3).map(|(i, _)| i).unwrap_or(0);
            let (st, path) = l.split_at(cut);
            Some(json!({ "path": path.trim(), "status": st.trim().to_string() }))
        })
        .collect();
    if !files.is_empty() {
        emit(app, "agent://deliverables", json!({ "session": sid, "files": files }));
    }
}

/// `todo_write` is session state, not a filesystem action: persist the list on
/// the session, notify the UI and echo a checklist back to the model.
async fn write_todos(ctx: &ExecCtx, input: &Value) -> Result<String, String> {
    let arr = input
        .get("todos")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "missing parameter: todos (array of {content, status, priority?})".to_string())?;
    let mut todos: Vec<TodoItem> = Vec::new();
    for (i, item) in arr.iter().enumerate() {
        let content = item
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if content.is_empty() {
            return Err(format!("todos[{i}].content is empty"));
        }
        let status = match item.get("status").and_then(|v| v.as_str()).unwrap_or("pending") {
            "in_progress" | "in-progress" | "active" => "in_progress",
            "completed" | "complete" | "done" => "completed",
            _ => "pending",
        }
        .to_string();
        let priority = match item.get("priority").and_then(|v| v.as_str()).unwrap_or("medium") {
            "high" => "high",
            "low" => "low",
            _ => "medium",
        }
        .to_string();
        todos.push(TodoItem { content, status, priority });
    }
    let in_progress = todos.iter().filter(|t| t.status == "in_progress").count();
    if in_progress > 1 {
        return Err(format!(
            "Only one todo item may be in_progress at a time (got {in_progress}). Mark the finished one completed first."
        ));
    }
    let mut session = store::load_session(&ctx.app, &ctx.sid)?
        .ok_or_else(|| "session not found".to_string())?;
    session.todos = todos.clone();
    session.updated_at = crate::models::now_rfc3339();
    store::save_session(&ctx.app, &session)?;
    emit(&ctx.app, "agent://todos", json!({ "session": ctx.sid, "todos": todos }));

    let completed = todos.iter().filter(|t| t.status == "completed").count();
    let mut out = format!("Todo list saved ({completed}/{} completed):\n", todos.len());
    for (i, t) in todos.iter().enumerate() {
        let mark = match t.status.as_str() {
            "completed" => "x",
            "in_progress" => "~",
            _ => " ",
        };
        out.push_str(&format!(
            "{}. [{}] {} ({}, {})\n",
            i + 1,
            mark,
            t.content,
            t.status,
            t.priority
        ));
    }
    if todos.is_empty() {
        out.push_str("(list cleared)\n");
    }
    Ok(out)
}

