//! Session-scoped file locks, the busy-session guard and the idle-release
//! check shared by the agent loop and session lifecycle code.

use std::sync::Arc;
use tauri::AppHandle;

use crate::{store, AppState};

/// Atomically checks whether any messages are queued (in RAM or on disk) and,
/// if none, releases `sid` from `busy_sessions` while holding both locks in the
/// same order as `send_message()` (`busy_sessions` -> `pending_messages`).
/// Returns `true` if queued messages exist (caller should `continue`).
pub(crate) fn try_release_if_idle(app: &AppHandle, state: &AppState, sid: &str, snapshot_len: usize) -> bool {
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
pub(crate) fn lock_paths(state: &AppState, sid: &str, paths: &[std::path::PathBuf]) -> Result<(), String> {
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

pub(crate) fn unlock_paths(state: &AppState, sid: &str, paths: &[std::path::PathBuf]) {
    let mut locks = state.file_locks.lock().unwrap();
    for p in paths {
        let key = p.to_string_lossy().to_string();
        if locks.get(&key).map(|h| h == sid).unwrap_or(false) {
            locks.remove(&key);
        }
    }
}


/// Marks a session as having a live agent turn for its whole lifetime
/// (every `run_turn` exit path runs the Drop), so checkpoint restore can
/// refuse while the agent is still mutating the project.
pub(crate) struct BusyGuard {
    pub(crate) sid: String,
    pub(crate) state: Arc<AppState>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.state.busy_sessions.lock().unwrap().remove(&self.sid);
        self.state.tool_repeats.lock().unwrap().remove(&self.sid);
    }
}



