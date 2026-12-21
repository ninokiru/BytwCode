//! Central event emission — every Rust→UI event goes through this helper
//! so payload shapes stay consistent (all carry `session`).

use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub(crate) fn emit(app: &AppHandle, event: &str, payload: Value) {
    let _ = app.emit(event, payload);
}
