//! Agent orchestrator: background subagents with dependency tracking.
//!
//! The `task` tool can run subagents in the background (`background: true`),
//! returning a task id immediately; `depends_on: ["id1", "id2"]` makes a task
//! wait for its dependencies before starting. `task_result` / `task_list`
//! read states, `task_cancel` cancels. Failed tasks auto-retry once. A
//! concurrency limit keeps background workers bounded on modest machines.

use serde_json::{json, Value};
use std::sync::Mutex;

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
}

pub type Registry = std::collections::HashMap<String, std::collections::HashMap<String, TaskState>>;

const MAX_TASKS_PER_SESSION: usize = 50;
pub const MAX_RUNNING_PER_SESSION: usize = 2;
const MAX_ATTEMPTS: u32 = 2; // one automatic retry after a failure

fn key(session: &str, id: &str) -> String {
    format!("{session}::{id}")
}

fn with<F>(reg: &Mutex<Registry>, session: &str, id: &str, f: F)
where
    F: FnOnce(&mut TaskState),
{
    let mut r = reg.lock().unwrap();
    if let Some(state) = r.get_mut(session).and_then(|m| m.get_mut(id)) {
        f(state);
    }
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
) {
    let mut r = reg.lock().unwrap();
    let map = r.entry(session.to_string()).or_default();
    // Bounded: drop the oldest terminal tasks when over budget.
    if map.len() >= MAX_TASKS_PER_SESSION {
        let mut terminal: Vec<(String, String)> = map
            .iter()
            .filter(|(_, s)| s.status == "done" || s.status == "failed")
            .map(|(k, s)| (k.clone(), s.started.clone()))
            .collect();
        terminal.sort_by(|a, b| a.1.cmp(&b.1));
        for (k, _) in terminal.into_iter().take(map.len() - MAX_TASKS_PER_SESSION + 1) {
            map.remove(&k);
        }
    }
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
        },
    );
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

/// Cancels a task: queued/waiting tasks never start; running ones have their
/// result discarded when they finish.
pub fn cancel(reg: &Mutex<Registry>, session: &str, id: &str) -> Result<String, String> {
    let Some(state) = get(reg, session, id) else {
        return Err(format!("no orchestrated task '{id}' in this session"));
    };
    match state.status.as_str() {
        "done" | "failed" | "cancelled" => Err(format!("task '{id}' already finished ({})", state.status)),
        _ => {
            set_status(reg, session, id, "cancelled", Some("cancelled by request".into()));
            Ok(format!("Task '{id}' cancelled."))
        }
    }
}

/// Waits until every dependency is terminal (done/failed/cancelled). Returns
/// the list of failed/cancelled deps (empty = all good).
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
            let Some(state) = get(reg, session, d) else { continue };
            match state.status.as_str() {
                "done" => {}
                "failed" | "cancelled" => failed.push(d.clone()),
                _ => pending = true,
            }
        }
        if !pending || tokio::time::Instant::now() >= deadline {
            return failed;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

/// Concurrency limit: waits until fewer than `max_running` tasks are in the
/// "running" state for this session (modest machines — many subagents are
/// NOT more throughput, just more memory).
pub async fn wait_for_slot(
    reg: &Mutex<Registry>,
    session: &str,
    self_id: &str,
    max_running: usize,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    loop {
        let running = running_count(reg, session, self_id);
        if running < max_running {
            return;
        }
        if std::time::Instant::now() > deadline {
            return; // never hang the worker forever
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

fn running_count(reg: &Mutex<Registry>, session: &str, self_id: &str) -> usize {
    reg.lock()
        .unwrap()
        .get(session)
        .map(|m| {
            m.iter()
                .filter(|(id, s)| id.as_str() != self_id && s.status == "running")
                .count()
        })
        .unwrap_or(0)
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
