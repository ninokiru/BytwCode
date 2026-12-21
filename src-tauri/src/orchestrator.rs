//! Agent orchestrator: background subagents with dependency tracking.
//!
//! The `task` tool can run subagents in the background (`background: true`),
//! returning a task id immediately; `depends_on: ["id1", "id2"]` makes a task
//! wait for its dependencies before starting. `task_result` / `task_list`
//! read states. This turns parallel subagent fan-out into a small DAG the
//! model can manage itself.

use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct TaskState {
    /// queued | waiting_deps | running | done | failed
    pub status: String,
    pub description: String,
    pub subagent_type: String,
    pub depends_on: Vec<String>,
    pub result: Option<String>,
    pub started: String,
}

pub type Registry = std::collections::HashMap<String, std::collections::HashMap<String, TaskState>>;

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
    reg.lock().unwrap().get(session).and_then(|m| m.get(id)).cloned()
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

const MAX_TASKS_PER_SESSION: usize = 50;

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
    map.insert(id.to_string(), TaskState {
            status: if depends_on.is_empty() { "queued".into() } else { "waiting_deps".into() },
            description: description.to_string(),
            subagent_type: subagent_type.to_string(),
            depends_on: depends_on.to_vec(),
            result: None,
            started: crate::models::now_rfc3339(),
        });
}

pub fn set_status(reg: &Mutex<Registry>, session: &str, id: &str, status: &str, result: Option<String>) {
    with(reg, session, id, |s| {
        s.status = status.to_string();
        if let Some(r) = result {
            s.result = Some(r);
        }
    });
}

/// Waits until every dependency is terminal (done/failed). Returns the list
/// of failed deps (empty = all good).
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
                "failed" => failed.push(d.clone()),
                _ => pending = true,
            }
        }
        if !pending || tokio::time::Instant::now() >= deadline {
            return failed;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}

/// JSON for `task_result`.
pub fn result_json(state: &TaskState) -> Value {
    json!({
        "status": state.status,
        "description": state.description,
        "subagent_type": state.subagent_type,
        "depends_on": state.depends_on,
        "result": state.result,
    })
}

/// JSON for `task_list`.
pub fn list_json(reg: &Mutex<Registry>, session: &str) -> Value {
    let items: Vec<Value> = list(reg, session)
        .into_iter()
        .map(|(id, s)| {
            json!({
                "id": id,
                "status": s.status,
                "description": s.description,
                "subagent_type": s.subagent_type,
                "depends_on": s.depends_on,
                "result": s.result.as_deref().map(|r| r.chars().take(400).collect::<String>() + if r.chars().count() > 400 { "…" } else { "" }).unwrap_or_default(),
            })
        })
        .collect();
    json!({ "tasks": items })
}

/// Concurrency limit: waits until fewer than `max_running` tasks are in the
/// "running" state for this session (8 GB RAM machines — many subagents are
/// NOT more throughput, just more memory).
pub async fn wait_for_slot(
    reg: &Mutex<Registry>,
    session: &str,
    self_id: &str,
    max_running: usize,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    loop {
        let running = reg
            .lock()
            .unwrap()
            .get(session)
            .map(|m| {
                m.iter()
                    .filter(|(id, s)| *id != self_id && s.status == "running")
                    .count()
            })
            .unwrap_or(0);
        if running < max_running {
            return;
        }
        if std::time::Instant::now() > deadline {
            return; // never hang the worker forever
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
}
