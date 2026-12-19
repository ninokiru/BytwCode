//! Durable execution journal for tool calls.
//!
//! Before a tool executes, a `started` record is persisted; after the result
//! is captured, it is updated to `completed` (with the capped output). This
//! lets `resume_turn` distinguish "never ran" (safe to re-run) from "ran but
//! the result never made it into the session" (unknown outcome — the model is
//! told to verify before repeating, instead of blindly re-executing
//! non-idempotent commands like commit/publish/delete).

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalStatus {
    Started,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalRecord {
    pub status: JournalStatus,
    pub tool: String,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub is_error: bool,
}

fn dir(app: &AppHandle, session_id: &str) -> Option<std::path::PathBuf> {
    let safe: String = session_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    app.path().app_data_dir().ok().map(|p| p.join("journal").join(safe))
}

fn path_for(app: &AppHandle, session_id: &str, tool_use_id: &str) -> Option<std::path::PathBuf> {
    let safe: String = tool_use_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    dir(app, session_id).map(|d| d.join(format!("{safe}.json")))
}

fn write_record(path: &std::path::Path, rec: &JournalRecord) {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("[journal] failed to create dir {}: {e}", parent.display());
            return;
        }
    }
    let raw = match serde_json::to_string(rec) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[journal] failed to serialize record: {e}");
            return;
        }
    };
    let tmp = path.with_extension("tmp");
    let mut f = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[journal] failed to create temp file {}: {e}", tmp.display());
            return;
        }
    };
    if let Err(e) = f.write_all(raw.as_bytes()).and_then(|_| f.sync_all()) {
        eprintln!("[journal] failed to flush temp file {}: {e}", tmp.display());
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    drop(f);
    if let Err(e) = std::fs::rename(&tmp, path) {
        eprintln!("[journal] failed to rename {} -> {}: {e}", tmp.display(), path.display());
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Marks a tool call as started (persisted BEFORE execution).
pub fn mark_started(app: &AppHandle, session_id: &str, tool_use_id: &str, tool: &str) {
    if let Some(p) = path_for(app, session_id, tool_use_id) {
        write_record(
            &p,
            &JournalRecord {
                status: JournalStatus::Started,
                tool: tool.to_string(),
                result: String::new(),
                is_error: false,
            },
        );
    }
}

/// Updates the record with the captured result (persisted before the model
/// step that consumes it is allowed to continue).
pub fn mark_completed(
    app: &AppHandle,
    session_id: &str,
    tool_use_id: &str,
    tool: &str,
    result: &str,
    is_error: bool,
) {
    if let Some(p) = path_for(app, session_id, tool_use_id) {
        write_record(
            &p,
            &JournalRecord {
                status: JournalStatus::Completed,
                tool: tool.to_string(),
                result: crate::tools::truncate_chars(result, 8_000),
                is_error,
            },
        );
    }
}

/// Reads the journal status for a tool call, if any.
pub fn status(app: &AppHandle, session_id: &str, tool_use_id: &str) -> Option<JournalRecord> {
    let p = path_for(app, session_id, tool_use_id)?;
    let raw = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&raw).ok()
}
