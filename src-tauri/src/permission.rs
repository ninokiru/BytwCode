//! Permission model: low-risk classification, grant keys, scoped
//! "always allow" matching, summaries for the approval card and the
//! request_permission round-trip to the UI.

use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;

use serde_json::{json, Value};

use crate::events::emit;
use crate::models::{PermDecision, PendingPermission};
use crate::{store, tools, AppState};

/// True when a tool call is read-only inspection that "Auto" permission mode
/// can approve without asking. Conservative on purpose: anything that writes,
/// executes project code or touches the network beyond GET-like fetches asks.
pub(crate) fn is_low_risk(tname: &str, tinput: &Value) -> bool {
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

pub(crate) fn perm_summary(tool: &str, input: &Value) -> String {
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
pub(crate) fn progress_summary(tool: &str, input: &Value) -> String {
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
pub(crate) fn fresh_grants(app: &AppHandle, session_id: &str) -> Vec<String> {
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
pub(crate) fn abs_path(cwd: &str, p: &str) -> String {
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
pub(crate) fn scoped_key(tool: &str, input: &Value, cwd: &str) -> Option<String> {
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
pub(crate) fn permit_granted(grants: &[String], tname: &str, input: &Value, cwd: &str) -> bool {
    if grants.iter().any(|g| g == tname) {
        return true;
    }
    match scoped_key(tname, input, cwd) {
        Some(key) => grants.iter().any(|g| g == &key),
        None => false,
    }
}

pub(crate) fn canonical_cwd(cwd: &str) -> String {
    std::fs::canonicalize(cwd)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| abs_path(cwd, "."))
}

pub(crate) fn project_trusted(settings: &crate::models::Settings, cwd: &str) -> bool {
    let root = canonical_cwd(cwd);
    settings
        .trusted_projects
        .iter()
        .any(|p| canonical_cwd(p) == root)
}


#[allow(clippy::too_many_arguments)]
pub(crate) async fn request_permission(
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

