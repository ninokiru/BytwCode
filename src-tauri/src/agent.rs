use crate::agents;
use crate::models::{
    Block, Message, PermDecision, PendingPermission, ProviderConfig, Role, TodoItem,
};
use crate::providers::StreamEvent;
use crate::{providers, store, tools};
use futures_util::future::join_all;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use crate::AppState;

fn emit(app: &AppHandle, event: &str, payload: Value) {
    let _ = app.emit(event, payload);
}

/// Atomically checks whether any messages are queued (in RAM or on disk) and,
/// if none, releases `sid` from `busy_sessions` while holding both locks in the
/// same order as `send_message()` (`busy_sessions` -> `pending_messages`).
/// Returns `true` if queued messages exist (caller should `continue`).
fn try_release_if_idle(app: &AppHandle, state: &AppState, sid: &str, snapshot_len: usize) -> bool {
    let mut busy = state.busy_sessions.lock().unwrap();
    let mem_queued = state
        .pending_messages
        .lock()
        .unwrap()
        .get(sid)
        .map(|q| !q.is_empty())
        .unwrap_or(false);
    if mem_queued {
        return true;
    }
    let disk_queued = store::load_session(app, sid)
        .ok()
        .flatten()
        .map(|s| s.messages.len() > snapshot_len)
        .unwrap_or(false);
    if disk_queued {
        return true;
    }
    busy.remove(sid);
    false
}

/// Claims `paths` for this session — refuses any path already held by a
/// DIFFERENT live session (parallel-agent conflict detection). Same-session
/// re-claims are fine (one turn at a time per session).
fn lock_paths(state: &AppState, sid: &str, paths: &[std::path::PathBuf]) -> Result<(), String> {
    let mut locks = state.file_locks.lock().unwrap();
    for p in paths {
        let key = p.to_string_lossy().to_string();
        if let Some(holder) = locks.get(&key) {
            if holder != sid {
                return Err(format!(
                    "File conflict: '{key}' is currently being modified by another session. Wait for it to finish or coordinate the change."
                ));
            }
        }
    }
    for p in paths {
        locks.insert(p.to_string_lossy().to_string(), sid.to_string());
    }
    Ok(())
}

fn unlock_paths(state: &AppState, sid: &str, paths: &[std::path::PathBuf]) {
    let mut locks = state.file_locks.lock().unwrap();
    for p in paths {
        let key = p.to_string_lossy().to_string();
        if locks.get(&key).map(|h| h == sid).unwrap_or(false) {
            locks.remove(&key);
        }
    }
}

/// Oversized tool outputs become artifacts: full text lands under
/// `appData/artifacts/<session>/` and the model gets head + tail + the path,
/// so a 200k-line build log cannot eat the context window.
fn artifact_output(app: &AppHandle, sid: &str, tid: &str, out: String) -> String {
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

/// Marks a session as having a live agent turn for its whole lifetime
/// (every `run_turn` exit path runs the Drop), so checkpoint restore can
/// refuse while the agent is still mutating the project.
struct BusyGuard {
    sid: String,
    state: Arc<AppState>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.state.busy_sessions.lock().unwrap().remove(&self.sid);
        self.state.tool_repeats.lock().unwrap().remove(&self.sid);
    }
}

fn system_prompt(cwd: &str, agent: &agents::AgentDef) -> String {
    let can_edit = agent.tools.iter().any(|t| t == "edit");
    let can_delegate = agent.tools.iter().any(|t| t == "task");
    let can_todo = agent.tools.iter().any(|t| t == "todo_write");
    let can_fetch = agent.tools.iter().any(|t| t == "fetch");

    let mut rules = String::new();
    rules.push_str(
        "- Use the read/glob/grep/list tools to inspect the codebase before answering questions about it.\n",
    );
    rules.push_str(
        "- Tool results are capped and older history is trimmed to fit the context window: keep reads targeted (grep first, list to orient in a directory, read with offset/limit for large files) instead of dumping whole trees or whole files.\n",
    );
    if can_edit {
        rules.push_str(
            "- Prefer edit over write for existing files; read a file before editing it. Use multi_edit to apply several replacements (possibly across files) in one call — it writes nothing if any edit fails.\n",
        );
        rules.push_str("- Keep changes minimal and focused; do not rewrite unrelated code.\n");
        rules.push_str(
            "- Project memory: durable knowledge (build commands, conventions, recurring pitfalls, architecture decisions) belongs in `.bytwcode/memory.md`. When you learn something a future session must know, append a short bullet there with the edit tool instead of restating it in chat.\n",
        );
    }
    if can_fetch {
        rules.push_str(
            "- Use fetch to read an http(s) URL (docs, changelogs, API references) when you need current external information; it returns plain text.\n",
        );
    }
    if can_todo {
        rules.push_str(
            "- For any multi-step task, keep a short task list with todo_write: one item in_progress at a time, mark items completed as soon as they are done. Skip it for single trivial steps.\n",
        );
    }
    rules.push_str("- Keep responses concise and concrete. Show short code snippets when useful.\n");
    if can_edit {
        rules.push_str("- After making changes, briefly summarize what you did.\n");
    }
    if can_delegate {
        rules.push_str(
            "- Use the task tool to delegate broad, independent research to subagents so the main conversation stays small: hunting for where something lives across many files, scanning the codebase for a pattern, or a multi-step investigation. `subagent_type: \"explore\"` is a fast read-only searcher; `\"general\"` is a multi-step worker (it can edit or run commands only for tools the user already granted this session).\n\
             - Each subagent starts with fresh context and cannot see this conversation: put the goal, all paths/context and the exact questions in its `prompt`. Send several `task` calls in one message when the work is independent — they run in parallel. Don't delegate a single quick lookup, and don't redo work you already delegated.\n",
        );
    }

    format!(
        "You are BytwCode, an AI coding agent running inside a desktop app on the user's machine.\n\
Working directory: {cwd}\n\
OS: Windows.\n\n\
Current agent: {agent_name}\n\
{role}\n\n\
Rules:\n{rules}",
        agent_name = agent.name,
        role = agent.role_prompt,
    )
}

/// Appends project-level rules (`AGENTS.md`, `.bytwcode/rules.md`, config
/// `rules`) and states the auto-check command when configured.
fn with_project_rules(mut base: String, cwd: &str, repo_map: Option<&str>) -> String {
    let rules = crate::project::rules_for(cwd);
    if !rules.is_empty() {
        base.push_str("\n\nProject rules (from the repository — follow them):\n");
        base.push_str(&rules);
    }
    if let Some(map) = repo_map {
        base.push_str("\n\n");
        base.push_str(map);
    }
    base.push_str(&crate::project::skills_prompt(cwd));
    if let Some(cmd) = crate::project::check_command(cwd) {
        base.push_str(&format!(
            "\n\nAfter each file edit the app automatically runs this project check command and appends its output to your last tool result:\n```\n{cmd}\n```\nFix any failures it reports before finishing."
        ));
    }
    base
}

/// True when a tool call is read-only inspection that "Auto" permission mode
/// can approve without asking. Conservative on purpose: anything that writes,
/// executes project code or touches the network beyond GET-like fetches asks.
fn is_low_risk(tname: &str, tinput: &Value) -> bool {
    match tname {
        "read" | "glob" | "grep" | "list" | "find_symbol" | "code_refs" | "web_search"
        | "fetch" | "todo_write" | "git_status" | "git_diff" | "git_log" | "git_is_repo" => true,
        "bash" => {
            let cmd = tinput.get("command").and_then(|v| v.as_str()).unwrap_or("");
            bash_read_only(cmd)
        }
        _ => false,
    }
}

/// Read-only shell commands safe to auto-approve: version checks, listing,
/// plain text dumping and a strict subset of read-only git subcommands.
fn bash_read_only(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Compound commands must be entirely read-only.
    for part in trimmed.split(|c: char| matches!(c, ';' | '|' | '&' | '\n')) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if !single_bash_read_only(part) {
            return false;
        }
    }
    true
}

fn single_bash_read_only(cmd: &str) -> bool {
    let mut tokens = cmd.split_whitespace();
    let Some(exe) = tokens.next() else { return false };
    let exe = exe.trim_matches('"').trim_matches('\'');
    let exe = exe.rsplit(['/', '\\']).next().unwrap_or(exe);
    let rest: Vec<&str> = tokens.collect();
    match exe {
        "ls" | "dir" | "pwd" | "cat" | "type" | "head" | "tail" | "wc" | "echo" | "tree"
        | "which" | "where" | "whoami" | "date" | "hostname" | "rg" | "grep" | "findstr"
        | "node" | "python" | "rustc" | "cargo" | "npm" | "pnpm" | "yarn" | "git" => {
            if matches!(exe, "node" | "python") {
                // Only version/help invocations — running scripts is NOT low risk.
                return rest.iter().all(|t| {
                    matches!(*t, "-v" | "--version" | "-h" | "--help")
                }) && !rest.is_empty();
            }
            if matches!(exe, "rustc" | "cargo" | "npm" | "pnpm" | "yarn") {
                return rest.iter().all(|t| {
                    matches!(*t, "-v" | "--version" | "--help" | "ls" | "list")
                }) && !rest.is_empty();
            }
            if exe == "git" {
                const OK: [&str; 12] = [
                    "status", "diff", "log", "show", "branch", "blame", "rev-parse", "describe",
                    "shortlog", "tag", "stash", "ls-files",
                ];
                let sub = rest.first().copied().unwrap_or("");
                return OK.contains(&sub) && sub != "stash" || (sub == "stash" && rest.get(1) == Some(&"list"));
            }
            true
        }
        _ => false,
    }
}

fn perm_summary(tool: &str, input: &Value) -> String {
    let get = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match tool {
        "write" => format!("Create/overwrite file: {}", get("path")),
        "edit" => format!("Edit file: {}", get("path")),
        "multi_edit" => {
            let n = input
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            format!("Apply {n} edit(s) in one batch")
        }
        "bash" => tools::truncate_chars(get("command"), 160),
        "auto-check" => format!(
            "Run this project's check command after edits:\n{}",
            tools::truncate_chars(get("command"), 160)
        ),
        other => format!("Run tool: {other}"),
    }
}

/// One-line summary of a tool call, used for the live subagent progress feed.
fn progress_summary(tool: &str, input: &Value) -> String {
    let get = |k: &str| input.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match tool {
        "read" | "write" | "edit" => get("path").to_string(),
        "glob" => get("pattern").to_string(),
        "grep" => {
            let include = get("include");
            if include.is_empty() {
                get("pattern").to_string()
            } else {
                format!("{} ({})", get("pattern"), include)
            }
        }
        "list" => {
            let p = get("path");
            if p.is_empty() { ".".to_string() } else { p.to_string() }
        }
        "fetch" => tools::truncate_chars(get("url"), 100),
        "web_search" => tools::truncate_chars(get("query"), 100),
        "semantic_search" => tools::truncate_chars(get("query"), 100),
        "multi_edit" => format!(
            "{} edit(s)",
            input.get("edits").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0)
        ),
        "todo_write" => format!(
            "{} item(s)",
            input.get("todos").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0)
        ),
        "bash" => tools::truncate_chars(get("command"), 80),
        "task" => get("description").to_string(),
        other => other.to_string(),
    }
}

/// Fetches the latest grants (respond_permission may have updated them on disk).
fn fresh_grants(app: &AppHandle, session_id: &str) -> Vec<String> {
    let mut grants = store::load_session(app, session_id)
        .ok()
        .flatten()
        .map(|s| s.grants)
        .unwrap_or_default();
    // Global "Always allow" grants (Settings) apply to every session.
    if let Ok(settings) = store::load_settings(app) {
        for g in settings.global_grants {
            if !grants.contains(&g) {
                grants.push(g);
            }
        }
    }
    grants
}

/// Lexically normalised absolute path (no filesystem access) used as the
/// scoped grant key for file tools.
fn abs_path(cwd: &str, p: &str) -> String {
    let path = std::path::Path::new(p);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::Path::new(cwd).join(path)
    };
    let mut out = std::path::PathBuf::new();
    for c in joined.components() {
        use std::path::Component::*;
        match c {
            CurDir => {}
            ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().to_string()
}

/// Grant key scoped to the exact command (bash) or path (write/edit/multi_edit).
fn scoped_key(tool: &str, input: &Value, cwd: &str) -> Option<String> {
    let get = |k: &str| {
        input
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    match tool {
        "bash" => {
            let cmd = get("command");
            if cmd.is_empty() {
                None
            } else {
                Some(format!("bash::{}", tools::bash::normalize_command(&cmd)))
            }
        }
        "write" | "edit" => {
            let p = get("path");
            if p.is_empty() {
                None
            } else {
                Some(format!("{tool}::{}", abs_path(cwd, &p)))
            }
        }
        "multi_edit" => {
            let mut paths: Vec<String> = input
                .get("edits")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.get("path").and_then(|v| v.as_str()))
                        .map(|p| abs_path(cwd, p.trim()))
                        .collect()
                })
                .unwrap_or_default();
            paths.sort();
            paths.dedup();
            if paths.is_empty() {
                None
            } else {
                Some(format!("multi_edit::{}", paths.join("|")))
            }
        }
        _ => None,
    }
}

/// A tool call is pre-approved when the session granted the whole tool or
/// the exact scoped key for this command/path.
fn permit_granted(grants: &[String], tname: &str, input: &Value, cwd: &str) -> bool {
    if grants.iter().any(|g| g == tname) {
        return true;
    }
    match scoped_key(tname, input, cwd) {
        Some(key) => grants.iter().any(|g| g == &key),
        None => false,
    }
}

fn canonical_cwd(cwd: &str) -> String {
    std::fs::canonicalize(cwd)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| abs_path(cwd, "."))
}

fn project_trusted(settings: &crate::models::Settings, cwd: &str) -> bool {
    let root = canonical_cwd(cwd);
    settings
        .trusted_projects
        .iter()
        .any(|p| canonical_cwd(p) == root)
}

// ── Context-window management ────────────────────────────────────────────────
// No tokenizer ships with the app, so sizes are estimated at ~4 chars/token.
// The goal is preventing "context length exceeded" errors on long agent loops
// with large-context models: drop the oldest turns until the history fits the
// configured window, and if a single huge tool result still doesn't fit,
// compact tool outputs before giving up.

use crate::context::estimate_tokens;

pub(crate) fn message_tokens(m: &Message) -> usize {
    let mut n = 4usize;
    for b in &m.blocks {
        n += match b {
            Block::Text { text } => estimate_tokens(text),
            Block::Thinking { thinking, signature } => {
                estimate_tokens(thinking) + estimate_tokens(signature)
            }
            Block::ToolUse { name, input, .. } => {
                estimate_tokens(name) + estimate_tokens(&input.to_string())
            }
            Block::ToolResult { content, .. } => estimate_tokens(content),
            // Vision input is charged per image, not per base64 byte.
            Block::Image { .. } => 1_600,
        };
    }
    n
}

/// A message that can legally start a request: a plain user turn (not an
/// assistant turn and not an orphaned tool_result user turn).
pub(crate) fn is_valid_start(m: &Message) -> bool {
    m.role == Role::User
        && !m.blocks.is_empty()
        && !m.blocks.iter().any(|b| matches!(b, Block::ToolResult { .. }))
}

/// Clamps single oversized non-tool-result blocks (a giant user paste, a
/// huge assistant reply, a massive tool-call input) that tool-result
/// compaction alone can never shrink.
fn clamp_oversized(messages: &[Message], max_block_chars: usize) -> Vec<Message> {
    messages
        .iter()
        .map(|m| {
            let needs = m.blocks.iter().any(|b| match b {
                Block::Text { text } => text.chars().count() > max_block_chars,
                Block::ToolUse { input, .. } => {
                    input.to_string().chars().count() > max_block_chars
                }
                _ => false,
            });
            if !needs {
                return m.clone();
            }
            let blocks: Vec<Block> = m
                .blocks
                .iter()
                .map(|b| match b {
                    Block::Text { text } if text.chars().count() > max_block_chars => {
                        Block::Text { text: shorten_middle(text, max_block_chars) }
                    }
                    Block::ToolUse { id, name, input } if input.to_string().chars().count() > max_block_chars => {
                        Block::ToolUse {
                            id: id.clone(),
                            name: name.clone(),
                            input: serde_json::Value::String(shorten_middle(
                                &input.to_string(),
                                max_block_chars,
                            )),
                        }
                    }
                    other => other.clone(),
                })
                .collect();
            Message { id: m.id.clone(), role: m.role, blocks }
        })
        .collect()
}

/// Helper shared with the clamp step (same head+tail style as tool results).
fn shorten_middle(text: &str, cap: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cap {
        return text.to_string();
    }
    let head_n = cap * 2 / 3;
    let tail_n = cap / 4;
    let head: String = chars[..head_n].iter().collect();
    let tail: String = chars[chars.len() - tail_n..].iter().collect();
    let omitted = chars.len().saturating_sub(head_n + tail_n);
    format!("{head}
… [{omitted} chars omitted to fit the context window]
{tail}")
}

/// Returns a copy of `messages` that fits `budget` estimated tokens, dropping
/// the oldest turns first. Always starts on a valid user turn so both the
/// Anthropic and OpenAI message formats stay valid. The bool reports whether
/// the result actually fits — the caller must NOT send the request when it
/// is false (final request budget guard).
pub(crate) fn fit_history(messages: &[Message], budget: usize) -> (Vec<Message>, bool) {
    if messages.is_empty() {
        return (Vec::new(), true);
    }
    // Pass 0: clamp single oversized blocks (giant pastes, huge tool inputs).
    // The cap adapts to the budget (~4 chars/token, so budget*4 chars ≈ one
    // full budget for ONE block) but never exceeds 40k chars.
    let clamp_cap = (budget.saturating_mul(4)).clamp(8_000, 40_000);
    let messages = clamp_oversized(messages, clamp_cap);
    let starts: Vec<usize> = (0..messages.len())
        .filter(|&i| is_valid_start(&messages[i]))
        .collect();
    // Shrink pass runs over the WHOLE history (from the first valid start),
    // not just the newest turn — otherwise tool results in older turns are
    // dropped wholesale instead of shrunk (priority: shrink before drop).
    let Some(&base_start) = starts.first() else {
        return (messages.to_vec(), true);
    };

    // Priority order when over budget (cheapest information loss first):
    // 1. Shrink bulky tool-result payloads (build logs, dumps) — the turns
    //    stay, only the noise goes.
    // 2. Drop the oldest turns.
    // 3. Clamp remaining oversized blocks harder (final guard reports
    //    failure if even that cannot fit).
    // Reserve room for the protected goal (first message) so prepending it
    // can never push the request over budget (P1 fix).
    let goal_tokens = match messages.first() {
        Some(first)
            if is_valid_start(first) && message_tokens(first) <= (budget / 50).max(200) =>
        {
            message_tokens(first)
        }
        _ => 0,
    };
    let with_goal = budget.saturating_sub(goal_tokens);

    let kept_full = &messages[base_start..];
    let full_total: usize = kept_full.iter().map(message_tokens).sum();
    if full_total <= with_goal {
        return (kept_full.to_vec(), true);
    }
    let shrunk = compact_tool_results(kept_full, with_goal);
    let shrunk_total: usize = shrunk.iter().map(message_tokens).sum();
    if shrunk_total <= with_goal {
        let out = prepend_goal(&shrunk, &messages, budget);
        let fits = out.iter().map(message_tokens).sum::<usize>() <= budget;
        return (out, fits);
    }

    // Pass 2: drop oldest turns until the tail fits.
    let costs: Vec<usize> = messages.iter().map(message_tokens).collect();
    let mut chosen = base_start;
    for &s in starts.iter().rev() {
        chosen = s;
        let tail: usize = costs[s..].iter().sum();
        if tail <= with_goal {
            break;
        }
    }
    let kept = &messages[chosen..];
    let total: usize = costs[chosen..].iter().sum();
    if total <= with_goal {
        let out = prepend_goal(kept, &messages, budget);
        let fits = out.iter().map(message_tokens).sum::<usize>() <= budget;
        return (out, fits);
    }
    let final_shrunk = compact_tool_results(kept, with_goal);
    let fits = final_shrunk.iter().map(message_tokens).sum::<usize>() <= budget;
    (final_shrunk, fits)
}

/// Priority-based selection: the ORIGINAL task context must survive trimming.
/// Message 0 is either the user's initial goal or the compaction summary —
/// when trimming dropped it and it is small, prepend it so the model always
/// knows what it is working on. It is a valid request start (plain user
/// turn), so message-format validity is preserved.
fn prepend_goal(kept: &[Message], all: &[Message], budget: usize) -> Vec<Message> {
    let Some(first) = all.first() else {
        return kept.to_vec();
    };
    if kept.first().map(|m| m.id.as_str()) == Some(first.id.as_str()) {
        return kept.to_vec();
    }
    if !is_valid_start(first) {
        return kept.to_vec();
    }
    // Only protect small goal messages (≤2% of budget); big ones would defeat
    // the purpose of trimming.
    if message_tokens(first) > (budget / 50).max(200) {
        return kept.to_vec();
    }
    let mut out = Vec::with_capacity(kept.len() + 1);
    out.push(first.clone());
    out.extend_from_slice(kept);
    out
}


/// Caps oversized tool_result contents (oldest messages first, all at once)
/// until the estimated size fits. Keeps head + tail of each payload.
fn compact_tool_results(messages: &[Message], budget: usize) -> Vec<Message> {
    let mut cap = 8_000usize;
    loop {
        let mut out: Vec<Message> = Vec::with_capacity(messages.len());
        for m in messages {
            let blocks: Vec<Block> = m
                .blocks
                .iter()
                .map(|b| match b {
                    Block::ToolResult { tool_use_id, content, is_error }
                        if content.chars().count() > cap =>
                    {
                        let chars: Vec<char> = content.chars().collect();
                        let head_n = cap * 2 / 3;
                        let tail_n = cap / 4;
                        let head: String = chars[..head_n].iter().collect();
                        let tail: String = chars[chars.len() - tail_n..].iter().collect();
                        let omitted = chars.len().saturating_sub(head_n + tail_n);
                        Block::ToolResult {
                            tool_use_id: tool_use_id.clone(),
                            content: format!(
                                "{head}\n… [{omitted} chars omitted to fit the context window]\n{tail}"
                            ),
                            is_error: *is_error,
                        }
                    }
                    other => other.clone(),
                })
                .collect();
            out.push(Message { id: m.id.clone(), role: m.role, blocks });
        }
        let total: usize = out.iter().map(message_tokens).sum();
        if total <= budget || cap <= 400 {
            return out;
        }
        cap /= 2;
    }
}

struct StreamOutcome {
    text: String,
    /// Real usage reported by the provider for this step, when available.
    usage: Option<crate::providers::Usage>,
    /// Accumulated reasoning/thinking text for this step.
    thinking: String,
    /// Anthropic thinking signature (non-empty only when extended thinking was on).
    signature: String,
    tool_calls: Vec<(String, String, Value)>,
    error: Option<String>,
    cancelled: bool,
}

/// Streams one model step and assembles its text + tool calls.
///
/// Shared by the main agent (tokens -> `agent://token`) and subagents
/// (streamed text -> `agent://task-progress` with the task tool id) so both
/// paths get the same interruption/error handling.
#[allow(clippy::too_many_arguments)]
async fn stream_step(
    app: &AppHandle,
    event: &str,
    base: Value,
    cfg: ProviderConfig,
    model: String,
    system: String,
    messages: Vec<Message>,
    defs: Vec<tools::ToolDef>,
    max_tokens: u32,
    context_limit: u32,
    thinking_budget: u32,
    cancel: &Arc<AtomicBool>,
) -> StreamOutcome {
    // Unified budget: system + tool schemas + output/thinking reserve come
    // off the model's effective window first; history gets the remainder.
    let budget = crate::context::budget(context_limit, max_tokens, thinking_budget, &system, &defs);
    let hist_budget = budget.history.unwrap_or(1_000);
    let (fit, fits) = fit_history(&messages, hist_budget);
    let dropped = messages.len().saturating_sub(fit.len());
    let system = if dropped > 0 && !messages.is_empty() {
        format!(
            "{system}\n\n[Note: {dropped} earlier message(s) were trimmed to fit the context window. Do not assume their contents; re-read files if you need them.]"
        )
    } else {
        system
    };

    // Context diagnostics (P1): one honest snapshot per step so the UI can
    // show WHY history gets trimmed or compacted. Payload keeps `session`.
    let history_tokens: usize = fit.iter().map(message_tokens).sum();
    // Exact-tokenizer tier: Anthropic's count_tokens endpoint gives the real
    // input size for the trimmed request; every other provider (and any
    // failure) falls back to the class-aware estimator.
    // The request echoes thinking blocks back only when extended thinking is
    // actually enabled for this call — mirror that in the exact count.
    let thinking_on = thinking_budget > 0 && cfg.capabilities.reasoning;
    let (request_total, exact) = if cfg.kind.is_anthropic() {
        match crate::providers::anthropic::count_request(
            &cfg,
            &model,
            &system,
            &fit,
            &defs,
            thinking_on,
        )
        .await
        {
            Some(n) => (n, true),
            None => (budget.request_estimate(history_tokens), false),
        }
    } else {
        (budget.request_estimate(history_tokens), false)
    };

    let mut diag = base.clone();
    if let Some(obj) = diag.as_object_mut() {
        obj.insert("system_tokens".into(), json!(budget.system_tokens));
        obj.insert("tool_tokens".into(), json!(budget.tool_tokens));
        obj.insert("history_tokens".into(), json!(history_tokens));
        obj.insert("limit".into(), json!(budget.limit));
        obj.insert("output_reserve".into(), json!(budget.output_reserve));
        obj.insert(
            "pct".into(),
            json!(((request_total as f64 / budget.limit as f64)
                * 100.0)
                .round()
                .clamp(0.0, 100.0) as u64),
        );
        obj.insert("dropped".into(), json!(dropped));
        obj.insert("exact".into(), json!(exact));
    }
    emit(app, "agent://context-diagnostics", diag);

    // Final request budget guard (P0): never send a request we know exceeds
    // the window — fail loudly with an actionable message instead of letting
    // the provider reject it after the user waited.
    if !fits || request_total + budget.output_reserve > budget.limit {
        return StreamOutcome {
            text: String::new(),
            usage: None,
            thinking: String::new(),
            signature: String::new(),
            tool_calls: Vec::new(),
            error: Some(format!(
                "Context window exceeded even after trimming (need ~{} tokens{}, limit {}, output reserve {}). Start a new chat, run /compact, or lower the output limit in Settings.",
                request_total,
                if exact { " exact" } else { " estimated" },
                budget.limit,
                budget.output_reserve
            )),
            cancelled: false,
        };
    }

    let (tx, mut rx) = tokio::sync::mpsc::channel::<StreamEvent>(128);
    tauri::async_runtime::spawn(async move {
        providers::stream_chat(
            cfg,
            model,
            system,
            fit,
            defs,
            max_tokens,
            thinking_budget,
            tx,
        )
        .await;
    });

    let mut text = String::new();
    let mut thinking = String::new();
    let mut signature = String::new();
    let mut order: Vec<usize> = Vec::new();
    let mut acc: HashMap<usize, (String, String, String)> = HashMap::new();
    let mut stream_err: Option<String> = None;
    let mut was_cancelled = false;
    let mut usage: Option<crate::providers::Usage> = None;

    loop {
        let wake = tokio::select! {
            maybe = rx.recv() => Some(maybe),
            _ = tokio::time::sleep(Duration::from_millis(250)) => None,
        };
        if cancel.load(Ordering::Relaxed) {
            was_cancelled = true;
            break;
        }
        let Some(maybe) = wake else { continue };
        let Some(ev) = maybe else { break };

        match ev {
            StreamEvent::TextDelta(delta) => {
                text.push_str(&delta);
                let mut payload = base.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(delta));
                }
                emit(app, event, payload);
            }
            StreamEvent::ReasoningDelta(delta) => {
                thinking.push_str(&delta);
                // Always routed to `agent://reasoning` (the subagent base also
                // carries `id`, which the UI uses to keep it out of the main
                // stream).
                let mut payload = base.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("delta".to_string(), Value::String(delta));
                }
                emit(app, "agent://reasoning", payload);
            }
            StreamEvent::ThinkingSignatureDelta(sig) => {
                signature.push_str(&sig);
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
            StreamEvent::Usage(u) => {
                usage = Some(u);
            }
            StreamEvent::Done => break,
            StreamEvent::Error(msg) => {
                stream_err = Some(msg);
                break;
            }
        }
    }

    let mut tool_calls: Vec<(String, String, Value)> = Vec::new();
    for idx in &order {
        let Some((id, name, args)) = acc.get(idx) else { continue };
        if name.is_empty() {
            continue;
        }
        let input: Value = if args.trim().is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(args).unwrap_or(Value::Null)
        };
        tool_calls.push((id.clone(), name.clone(), input));
    }

    StreamOutcome {
        text,
        usage,
        thinking,
        signature,
        tool_calls,
        error: stream_err,
        cancelled: was_cancelled,
    }
}

#[allow(clippy::too_many_arguments)]
async fn request_permission(
    app: &AppHandle,
    state: &Arc<AppState>,
    sid: &str,
    tname: &str,
    tinput: &Value,
    cwd: &str,
    scoped_override: Option<String>,
) -> bool {
    emit(app, "agent://status", json!({ "session": sid, "state": "waiting_permission" }));
    let pid = uuid::Uuid::new_v4().to_string();
    let (ptx, prx) = tokio::sync::oneshot::channel::<PermDecision>();
    let scoped = scoped_override.or_else(|| scoped_key(tname, tinput, cwd));
    state.pending.lock().unwrap().insert(
        pid.clone(),
        PendingPermission {
            tx: ptx,
            session_id: sid.to_string(),
            tool: tname.to_string(),
            scoped: scoped.clone(),
        },
    );
    let diff = if matches!(tname, "write" | "edit" | "multi_edit") {
        crate::tools::fs::preview_diff(tname, tinput, cwd)
    } else {
        None
    };
    emit(
        app,
        "agent://permission-request",
        json!({
            "id": pid, "session": sid, "tool": tname,
            "input": tinput, "summary": perm_summary(tname, tinput),
            "scoped": scoped,
            "diff": diff,
        }),
    );

    let decision = tokio::select! {
        d = prx => d.unwrap_or(PermDecision { approve: false, always: false }),
        _ = tokio::time::sleep(Duration::from_secs(900)) => PermDecision { approve: false, always: false },
    };
    // Clean up after a timeout (a normal reply already removed the entry).
    state.pending.lock().unwrap().remove(&pid);
    emit(app, "agent://status", json!({ "session": sid, "state": "running" }));
    decision.approve
}

/// Everything a tool call needs to run. Cloned into concurrent tool futures.
#[derive(Clone)]
struct ExecCtx {
    app: AppHandle,
    state: Arc<AppState>,
    sid: String,
    cwd: String,
    cfg: ProviderConfig,
    model: String,
    cancel: Arc<AtomicBool>,
    is_subagent: bool,
    allowed: Vec<String>,
    max_tokens: u32,
    context_limit: u32,
    thinking_budget: u32,
    /// Snapshot of Settings taken at turn start (MCP servers, search key, per-agent models).
    settings: crate::models::Settings,
    /// Workspace roots: primary cwd + registered extra projects.
    roots: Vec<String>,
}

/// Tool dispatch with project hooks: pre-tool may deny (non-zero exit),
/// post-tool output is appended as a note. Hooks only run for the main agent
/// of a trusted project — project config is untrusted data.
async fn exec_tool(ctx: &ExecCtx, tid: &str, tname: &str, tinput: &Value) -> Result<String, String> {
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
        crate::orchestrator::register(
            &ctx.state.orchestrator,
            &ctx.sid,
            tid,
            tinput.get("description").and_then(|v| v.as_str()).unwrap_or("task"),
            tinput.get("subagent_type").and_then(|v| v.as_str()).unwrap_or("general"),
            &deps,
        );
        let task_ctx2 = ctx.clone();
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
                // Concurrency limit (8 GB RAM): max 2 running background
                // subagents per session.
                crate::orchestrator::wait_for_slot(&state2.orchestrator, &sid2, &task_id2, 2).await;
                // Retry policy: one automatic retry after a failure.
                let mut outcome = Err(String::new());
                for attempt in 1..=2 {
                    if crate::orchestrator::is_cancelled(&state2.orchestrator, &sid2, &task_id2) {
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
async fn emit_deliverables(app: &AppHandle, sid: &str, cwd: &str) {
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

/// Runs a subagent (`task` tool) in its own fresh message context and returns
/// its final report to the parent agent.
async fn run_task(parent: &ExecCtx, task_id: &str, input: &Value) -> Result<String, String> {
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

#[cfg(test)]
mod context_tests {
    use super::*;
    use crate::models::Block;

    fn user_text(id: &str, text: &str) -> Message {
        let mut m = Message::new(Role::User, vec![Block::text(text)]);
        m.id = id.into();
        m
    }

    fn tool_result(id: &str, tool_use_id: &str, content: &str) -> Message {
        let mut m = Message::new(
            Role::User,
            vec![Block::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: content.into(),
                is_error: false,
            }],
        );
        m.id = id.into();
        m
    }

    #[test]
    fn giant_paste_is_clamped() {
        let paste = "x".repeat(200_000);
        let messages = vec![user_text("u1", "task"), user_text("u2", &paste)];
        let (fit, fits) = fit_history(&messages, 8_000);
        assert!(fits, "clamping should make a giant paste fit");
        for m in &fit {
            for b in &m.blocks {
                if let Block::Text { text } = b {
                    assert!(
                        text.chars().count() <= 45_000,
                        "text block still {} chars",
                        text.chars().count()
                    );
                }
            }
        }
    }

    #[test]
    fn tool_results_shrink_before_turns_are_dropped() {
        let big = "y".repeat(120_000);
        let messages = vec![
            user_text("u1", "goal"),
            tool_result("r1", "t1", &big),
            user_text("u2", "follow-up question"),
        ];
        let (fit, fits) = fit_history(&messages, 6_000);
        assert!(fits);
        // Priority: the turn stays, the payload shrinks.
        assert!(fit.iter().any(|m| m.id == "u2"), "newest turn must survive");
        assert!(
            fit.iter().any(|m| m.id == "u1" || m.id == "r1"),
            "shrinking (not dropping) should preserve the older turn"
        );
        let has_marker = fit.iter().any(|m| {
            m.blocks.iter().any(|b| match b {
                Block::ToolResult { content, .. } => content.contains("chars omitted"),
                _ => false,
            })
        });
        assert!(has_marker, "tool result must carry the truncation marker");
    }

    #[test]
    fn original_goal_survives_trim() {
        let messages = vec![
            user_text("u1", "Build the payment module with retries"),
            tool_result("r1", "t1", "z".repeat(50_000).as_str()),
            user_text("u2", "continue"),
            tool_result("r2", "t2", "z".repeat(50_000).as_str()),
            user_text("u3", "keep going"),
        ];
        let (fit, fits) = fit_history(&messages, 4_000);
        assert!(fits);
        assert_eq!(
            fit.first().map(|m| m.id.as_str()),
            Some("u1"),
            "the original task message must be preserved by priority selection"
        );
    }

    #[test]
    fn trimming_always_starts_on_a_valid_turn() {
        let messages = vec![
            user_text("u1", "goal"),
            tool_result("r1", "t1", "a"),
            user_text("u2", "q2"),
            tool_result("r2", "t2", "b"),
            user_text("u3", "q3"),
        ];
        let (fit, _) = fit_history(&messages, 60);
        assert!(!fit.is_empty());
        assert!(is_valid_start(&fit[0]), "request must start on a user turn");
    }
}
