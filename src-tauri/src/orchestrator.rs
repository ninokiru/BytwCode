//! Agent orchestrator: background subagents with dependency tracking.
//!
//! The `task` tool can run subagents in the background (`background: true`),
//! returning a task id immediately; `depends_on: ["id1", "id2"]` makes a task
//! wait for its dependencies before starting. `task_result` / `task_list`
//! read states, `task_cancel` cancels. Failed tasks auto-retry once. A
//! semaphore keeps background workers bounded on modest machines.
//!
//! Failure semantics (P0): a dependent task only starts when EVERY dependency
//! reached `done`. Missing deps, failures, cancellations and timeouts all
//! surface as entries in `wait_for`'s returned list — never as an empty one.

use serde_json::{json, Value};
use tokio::sync::Semaphore;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct TaskState {
    /// queued | waiting_deps | running | done | failed | cancelled
    pub status: String,
    pub description: String,
    pub subagent_type: String,
    pub depends_on: Vec<String>,
    pub result: Option<String>,
    pub attempts: u32,
    pub started: String,
    /// Per-task cancellation: flipped by `task_cancel`, observed by the
    /// worker loop, the provider stream and tool gates so a running task
    /// actually STOPS instead of only being marked cancelled.
    pub cancel: Arc<AtomicBool>,
}

pub type Registry = std::collections::HashMap<String, std::collections::HashMap<String, TaskState>>;

const MAX_TASKS_PER_SESSION: usize = 50;
pub const MAX_RUNNING_PER_SESSION: usize = 2;
const MAX_ATTEMPTS: u32 = 2; // one automatic retry after a failure

fn with<F>(reg: &Mutex<Registry>, session: &str, id: &str, f: F)
where
    F: FnOnce(&mut TaskState),
{
    let mut r = reg.lock().unwrap();
    if let Some(state) = r.get_mut(session).and_then(|m| m.get_mut(id)) {
        f(state);
    }
}

/// A task is terminal once it can no longer change state on its own.
pub fn is_terminal(status: &str) -> bool {
    matches!(status, "done" | "failed" | "cancelled")
}

pub fn get(reg: &Mutex<Registry>, session: &str, id: &str) -> Option<TaskState> {
    reg.lock()
        .unwrap()
        .get(session)
        .and_then(|m| m.get(id))
        .cloned()
}

pub fn list(reg: &Mutex<Registry>, session: &str) -> Vec<(String, TaskState)> {
    let r = reg.lock().unwrap();
    let mut out: Vec<(String, TaskState)> = r
        .get(session)
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    out.sort_by(|a, b| a.1.started.cmp(&b.1.started));
    out
}

pub fn register(
    reg: &Mutex<Registry>,
    session: &str,
    id: &str,
    description: &str,
    subagent_type: &str,
    depends_on: &[String],
) -> Result<(), String> {
    let mut r = reg.lock().unwrap();
    let map = r.entry(session.to_string()).or_default();
    // P0: dependencies must already be registered. A dependent task that
    // references a non-existent id would otherwise silently skip its gate.
    for d in depends_on {
        if d == id {
            return Err(format!("task '{id}' cannot depend on itself"));
        }
        if !map.contains_key(d) {
            return Err(format!(
                "dependency '{d}' does not exist — register (call the task tool for) it first, then submit this task with depends_on"
            ));
        }
    }
    // Bounded: drop the oldest terminal tasks when over budget.
    if map.len() >= MAX_TASKS_PER_SESSION {
        let mut terminal: Vec<(String, String)> = map
            .iter()
            .filter(|(_, s)| is_terminal(&s.status))
            .map(|(k, s)| (k.clone(), s.started.clone()))
            .collect();
        terminal.sort_by(|a, b| a.1.cmp(&b.1));
        for (k, _) in terminal.into_iter().take(map.len() - MAX_TASKS_PER_SESSION + 1) {
            map.remove(&k);
        }
    }
    // Cycles are structurally impossible here (a not-yet-registered id cannot
    // be referenced by existing deps) — the self-dependency check above covers
    // the one degenerate case.
    map.insert(
        id.to_string(),
        TaskState {
            status: if depends_on.is_empty() { "queued".into() } else { "waiting_deps".into() },
            description: description.to_string(),
            subagent_type: subagent_type.to_string(),
            depends_on: depends_on.to_vec(),
            result: None,
            attempts: 0,
            started: crate::models::now_rfc3339(),
            cancel: Arc::new(AtomicBool::new(false)),
        },
    );
    Ok(())
}

pub fn mark_attempt(reg: &Mutex<Registry>, session: &str, id: &str, attempt: u32) {
    with(reg, session, id, |s| {
        s.attempts = attempt;
    });
}

pub fn set_status(
    reg: &Mutex<Registry>,
    session: &str,
    id: &str,
    status: &str,
    result: Option<String>,
) {
    with(reg, session, id, |s| {
        s.status = status.to_string();
        if let Some(r) = result {
            s.result = Some(r);
        }
    });
}

pub fn is_cancelled(reg: &Mutex<Registry>, session: &str, id: &str) -> bool {
    reg.lock()
        .unwrap()
        .get(session)
        .and_then(|m| m.get(id))
        .map(|s| s.status == "cancelled")
        .unwrap_or(false)
}

/// The task's cancellation token — the worker wires this into the subagent
/// ExecCtx so `task_cancel` stops in-flight model streams and tool runs.
pub fn cancel_token(reg: &Mutex<Registry>, session: &str, id: &str) -> Option<Arc<AtomicBool>> {
    reg.lock()
        .unwrap()
        .get(session)
        .and_then(|m| m.get(id))
        .map(|s| s.cancel.clone())
}

/// True when the task's cancel token was flipped (works even if the registry
/// entry was pruned mid-run).
pub fn is_cancelled_token(token: &AtomicBool) -> bool {
    token.load(Ordering::SeqCst)
}

/// Cancels a task: queued/waiting tasks never start; running ones observe
/// their cancellation token and stop at the next model/tool boundary.
pub fn cancel(reg: &Mutex<Registry>, session: &str, id: &str) -> Result<String, String> {
    let Some(state) = get(reg, session, id) else {
        return Err(format!("no orchestrated task '{id}' in this session"));
    };
    match state.status.as_str() {
        "done" | "failed" | "cancelled" => Err(format!("task '{id}' already finished ({})", state.status)),
        _ => {
            state.cancel.store(true, Ordering::SeqCst);
            set_status(reg, session, id, "cancelled", Some("cancelled by request".into()));
            Ok(format!("Task '{id}' cancelled."))
        }
    }
}

/// Waits until every dependency is terminal. Returns the list of problems
/// (empty = all dependencies actually PASSED). Missing deps, failures,
/// cancellations and timeouts are all reported — the caller must not run the
/// dependent task unless this list is empty.
pub async fn wait_for(
    reg: &Mutex<Registry>,
    session: &str,
    deps: &[String],
    timeout_secs: u64,
) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    loop {
        let mut failed = Vec::new();
        let mut pending = false;
        for d in deps {
            let Some(state) = get(reg, session, d) else {
                // P0: a dependency that was never registered (or was pruned)
                // is a hard failure, not a skip.
                failed.push(format!("{d}: missing"));
                continue;
            };
            match state.status.as_str() {
                "done" => {}
                "failed" | "cancelled" => failed.push(format!("{d}: {}", state.status)),
                _ => pending = true,
            }
        }
        if !failed.is_empty() {
            return failed;
        }
        if !pending {
            return Vec::new();
        }
        // P0: on timeout the still-pending deps are REPORTED so the dependent
        // task aborts instead of racing ahead.
        if tokio::time::Instant::now() >= deadline {
            let mut out = failed;
            for d in deps {
                match get(reg, session, d) {
                    Some(s) if is_terminal(&s.status) => {}
                    Some(s) => out.push(format!("{d}: timeout after {timeout_secs}s (still {})", s.status)),
                    None => out.push(format!("{d}: timeout after {timeout_secs}s (missing)")),
                }
            }
            return out;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

/// One bounded semaphore per session — no polling, permits released the
/// moment a worker finishes (or is dropped/cancelled).
pub fn session_semaphore(session: &str) -> Arc<Semaphore> {
    static SLOTS: OnceLock<Mutex<HashMap<String, Arc<Semaphore>>>> = OnceLock::new();
    let map = SLOTS.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock()
        .unwrap()
        .entry(session.to_string())
        .or_insert_with(|| Arc::new(Semaphore::new(MAX_RUNNING_PER_SESSION)))
        .clone()
}

/// JSON for `task_result`.
pub fn result_json(state: &TaskState) -> Value {
    json!({
        "status": state.status,
        "description": state.description,
        "subagent_type": state.subagent_type,
        "depends_on": state.depends_on,
        "attempts": state.attempts,
        "result": state.result,
    })
}

/// JSON for `task_list`.
pub fn list_json(reg: &Mutex<Registry>, session: &str) -> Value {
    let items: Vec<Value> = list(reg, session)
        .into_iter()
        .map(|(id, s)| {
            let result_short = s.result.as_deref().map(|r| {
                let head: String = r.chars().take(400).collect();
                if r.chars().count() > 400 {
                    format!("{head}…")
                } else {
                    head
                }
            });
            json!({
                "id": id,
                "status": s.status,
                "description": s.description,
                "subagent_type": s.subagent_type,
                "depends_on": s.depends_on,
                "attempts": s.attempts,
                "result": result_short.unwrap_or_default(),
            })
        })
        .collect();
    json!({ "tasks": items })
}
