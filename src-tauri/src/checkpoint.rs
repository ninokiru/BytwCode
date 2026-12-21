//! File checkpoints for undo/rollback.
//!
//! Before a mutating tool (`write` / `edit` / `multi_edit`) changes files, the
//! previous contents of every touched path are snapshotted under
//! `<appData>/checkpoints/<session>/`. Restoring a checkpoint writes those
//! bytes back (or removes files that did not exist before) and drops that
//! checkpoint plus every newer one, so the list always stays chronological.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager};

const MAX_CHECKPOINTS: usize = 50;
/// Per-snapshot byte budget — a failed/refused snapshot must block the
/// mutation that would have needed it (see agent.rs), never silently skip.
const MAX_SNAPSHOT_BYTES: u64 = 20 * 1024 * 1024;

/// Sessions currently being restored — snapshots are refused while a restore
/// is in flight so the agent cannot mutate files underneath a rollback.
fn restoring() -> &'static Mutex<HashSet<String>> {
    static R: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_restoring(session_id: &str) -> bool {
    restoring().lock().unwrap().contains(session_id)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathSnapshot {
    /// Absolute path of the touched file.
    pub path: String,
    pub existed: bool,
    /// File name under the checkpoint's `files/` directory.
    pub blob: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointMeta {
    pub id: String,
    pub tool: String,
    pub summary: String,
    pub paths: Vec<PathSnapshot>,
    pub created_at: String,
}

fn root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data dir: {e}"))?
        .join("checkpoints");
    Ok(dir)
}

fn session_dir(app: &AppHandle, session_id: &str) -> Result<PathBuf, String> {
    let safe: String = session_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    Ok(root(app)?.join(safe))
}

fn read_index(dir: &Path) -> Vec<CheckpointMeta> {
    let raw = match std::fs::read_to_string(dir.join("index.json")) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn write_index(dir: &Path, list: &[CheckpointMeta]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create checkpoint dir: {e}"))?;
    let raw = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("index.json"), raw)
        .map_err(|e| format!("write checkpoint index: {e}"))
}

fn delete_blobs(dir: &Path, cp: &CheckpointMeta) {
    for p in &cp.paths {
        let _ = std::fs::remove_file(dir.join("files").join(&p.blob));
    }
}

/// Snapshots the current contents of `paths` before a mutating tool runs.
/// Fail-closed: failures return `Err` but callers may continue the edit.
pub fn snapshot(
    app: &AppHandle,
    session_id: &str,
    tool: &str,
    summary: &str,
    paths: &[(String, PathBuf)],
) -> Result<Option<CheckpointMeta>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    if is_restoring(session_id) {
        return Err(
            "a checkpoint restore is in progress for this session; wait for it to finish"
                .to_string(),
        );
    }
    let dir = session_dir(app, session_id)?;
    let files_dir = dir.join("files");
    std::fs::create_dir_all(&files_dir).map_err(|e| format!("create checkpoint dir: {e}"))?;

    let id = uuid::Uuid::new_v4().to_string();
    let mut snaps: Vec<PathSnapshot> = Vec::new();
    let mut total: u64 = 0;
    for (i, (label, path)) in paths.iter().enumerate() {
        let blob = format!("{id}__{i}.bin");
        let existed = path.exists();
        if existed {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("checkpoint read {}: {e}", path.display()))?;
            total += bytes.len() as u64;
            if total > MAX_SNAPSHOT_BYTES {
                return Err(format!(
                    "checkpoint budget exceeded ({total} > {MAX_SNAPSHOT_BYTES} bytes for this edit) — mutation refused"
                ));
            }
            std::fs::write(files_dir.join(&blob), &bytes)
                .map_err(|e| format!("checkpoint write blob: {e}"))?;
        }
        snaps.push(PathSnapshot {
            path: path.to_string_lossy().to_string(),
            existed,
            blob,
            });
        let _ = label;
    }
    let meta = CheckpointMeta {
        id,
        tool: tool.to_string(),
        summary: summary.to_string(),
        paths: snaps,
        created_at: crate::models::now_rfc3339(),
    };
    let mut list = read_index(&dir);
    list.push(meta.clone());
    while list.len() > MAX_CHECKPOINTS {
        let old = list.remove(0);
        delete_blobs(&dir, &old);
    }
    write_index(&dir, &list)?;
    Ok(Some(meta))
}

/// Checkpoints for a session, newest first.
pub fn list(app: &AppHandle, session_id: &str) -> Vec<CheckpointMeta> {
    let Ok(dir) = session_dir(app, session_id) else {
        return Vec::new();
    };
    let mut list = read_index(&dir);
    list.reverse();
    list
}

/// Restores files to the state before checkpoint `id` and drops that
/// checkpoint plus every newer one. Each file is swapped atomically
/// (tmp + rename); if any write fails midway, already-restored files are
/// rolled back to their pre-restore contents. While a restore is in flight,
/// new snapshots (and therefore mutations) are refused for this session.
pub fn restore(app: &AppHandle, session_id: &str, id: &str) -> Result<usize, String> {
    {
        let mut set = restoring().lock().unwrap();
        if set.contains(session_id) {
            return Err("a restore is already in progress for this session".to_string());
        }
        set.insert(session_id.to_string());
    }
    // Always release the lock, whatever the outcome.
    let result = restore_locked(app, session_id, id);
    restoring().lock().unwrap().remove(session_id);
    result
}

fn restore_locked(app: &AppHandle, session_id: &str, id: &str) -> Result<usize, String> {
    let dir = session_dir(app, session_id)?;
    let mut list = read_index(&dir);
    let idx = list
        .iter()
        .position(|c| c.id == id)
        .ok_or_else(|| format!("checkpoint '{id}' not found"))?;
    let target = list[idx].clone();
    let files_dir = dir.join("files");

    // Undo log: (path, previous bytes if the file existed before the swap).
    let mut undo: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let mut restored = 0usize;
    let outcome = (|| -> Result<(), String> {
        for p in &target.paths {
            let path = PathBuf::from(&p.path);
            let prev = std::fs::read(&path).ok();
            undo.push((path.clone(), prev));
            if p.existed {
                let bytes = std::fs::read(files_dir.join(&p.blob))
                    .map_err(|e| format!("checkpoint blob missing for {}: {e}", p.path))?;
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let tmp = path.with_extension("bytw-restore-tmp");
                std::fs::write(&tmp, &bytes)
                    .map_err(|e| format!("restore {}: {e}", p.path))?;
                std::fs::rename(&tmp, &path)
                    .map_err(|e| format!("restore {}: {e}", p.path))?;
            } else if path.exists() {
                std::fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", p.path))?;
            }
            restored += 1;
        }
        Ok(())
    })();

    if let Err(e) = outcome {
        // Roll back every file already swapped, newest first.
        for (path, prev) in undo.iter().rev() {
            match prev {
                Some(bytes) => {
                    let _ = std::fs::write(path, bytes);
                }
                None => {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        return Err(format!("restore failed midway, files rolled back: {e}"));
    }

    // Drop the restored checkpoint and everything newer.
    for cp in &list[idx..] {
        delete_blobs(&dir, cp);
    }
    list.truncate(idx);
    write_index(&dir, &list)?;
    Ok(restored)
}
