//! Integrated terminal: real PTY sessions streamed to the webview.
//!
//! One PTY per terminal id; output is base64-encoded and pushed over the
//! `terminal://output` event (PTY reads can split multi-byte UTF-8, so bytes
//! travel safely and xterm.js decodes them). Writes go through
//! `terminal_write`; `terminal_resize` keeps ConPTY in sync with the DOM.

use base64::Engine;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub struct TerminalHandle {
    pub cwd: String,
    pub writer: Box<dyn Write + Send>,
    pub master: Box<dyn MasterPty + Send>,
    pub child: Mutex<Option<Box<dyn portable_pty::Child + Send + Sync>>>,
}

pub type TerminalMap = Arc<Mutex<HashMap<String, TerminalHandle>>>;

fn shell_command(cwd: &str) -> CommandBuilder {
    #[cfg(windows)]
    {
        let shell = std::env::var("COMSPEC")
            .unwrap_or_else(|_| "C:\\Windows\\System32\\cmd.exe".to_string());
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(cwd);
        cmd
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string());
        let mut cmd = CommandBuilder::new(shell);
        cmd.cwd(cwd);
        cmd.arg("-l");
        cmd
    }
}

/// Opens a PTY in `cwd`, starts the output pump thread, registers the handle.
pub fn create(
    terminals: &TerminalMap,
    app: &AppHandle,
    cwd: &str,
    cols: u16,
    rows: u16,
) -> Result<String, String> {
    let id = uuid::Uuid::new_v4().to_string()[..8].to_string();
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: rows.max(2),
            cols: cols.max(10),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("pty open: {e}"))?;

    let mut child = pair
        .slave
        .spawn_command(shell_command(cwd))
        .map_err(|e| format!("shell spawn: {e}"))?;
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("pty reader: {e}"))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|e| format!("pty writer: {e}"))?;

    // Output pump: PTY bytes → base64 → terminal://output event.
    let app2 = app.clone();
    let id2 = id.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let data = base64::engine::general_purpose::STANDARD.encode(&buf[..n]);
                    let _ = app2.emit("terminal://output", json!({ "id": id2, "data": data }));
                }
            }
        }
        // Shell exited — tell the panel so it can close the tab.
        let _ = app2.emit("terminal://output", json!({ "id": id2, "data": "" , "closed": true }));
    });
    drop(pair.slave);

    terminals.lock().unwrap().insert(
        id.clone(),
        TerminalHandle {
            cwd: cwd.to_string(),
            writer,
            master: pair.master,
            child: Mutex::new(Some(child)),
        },
    );
    Ok(id)
}

pub fn write(terminals: &TerminalMap, id: &str, data: &str) -> Result<(), String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("terminal decode: {e}"))?;
    let mut map = terminals.lock().unwrap();
    let t = map.get_mut(id).ok_or_else(|| "terminal not found".to_string())?;
    t.writer
        .write_all(&bytes)
        .and_then(|_| t.writer.flush())
        .map_err(|e| format!("terminal write: {e}"))
}

pub fn resize(terminals: &TerminalMap, id: &str, cols: u16, rows: u16) -> Result<(), String> {
    let map = terminals.lock().unwrap();
    let t = map.get(id).ok_or_else(|| "terminal not found".to_string())?;
    t.master
        .resize(PtySize {
            rows: rows.max(2),
            cols: cols.max(10),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("terminal resize: {e}"))
}

pub fn close(terminals: &TerminalMap, id: &str) -> Result<(), String> {
    let t = terminals.lock().unwrap().remove(id);
    if let Some(t) = t {
        if let Some(mut child) = t.child.lock().unwrap().take() {
            let _ = child.kill();
        }
    }
    Ok(())
}

/// Shuts every terminal down (called when the app exits).
pub fn close_all(terminals: &TerminalMap) {
    let ids: Vec<String> = terminals.lock().unwrap().keys().cloned().collect();
    for id in ids {
        let _ = close(terminals, &id);
    }
}
