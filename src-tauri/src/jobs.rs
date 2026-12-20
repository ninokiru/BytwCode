//! Background-job registry: long-running shell commands that outlive a single
//! tool call. The model spawns a job with `bash_bg`, then polls with
//! `job_output`, waits with `job_wait`, or stops it with `job_cancel` —
//! mirroring dsh's `jobs` family. Jobs belong to the session that started
//! them; completion is observed in-session instead of blocking the turn.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::AsyncReadExt;
use tokio::process::Child;
use tokio::sync::Mutex as AsyncMutex;

const MAX_BUFFER: usize = 400 * 1024;
const MAX_JOBS: usize = 20;

pub struct Job {
    pub id: String,
    pub session: String,
    pub command: String,
    pub started: String,
    /// Decoded stdout+stderr, capped (oldest dropped on overflow).
    pub output: Arc<AsyncMutex<String>>,
    /// 0 = running, 1 = exited, 2 = killed
    pub state: Arc<AtomicU8>,
    pub exit_code: Arc<AtomicI32>,
    pub child: Arc<AsyncMutex<Option<Child>>>,
}

pub type Registry = Arc<Mutex<HashMap<String, Arc<Job>>>>;

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn push_capped(buf: &mut String, chunk: &str) {
    buf.push_str(chunk);
    if buf.len() > MAX_BUFFER {
        let cut = buf.len() - MAX_BUFFER;
        // trim to a char boundary
        let mut boundary = cut;
        while !buf.is_char_boundary(boundary) && boundary < buf.len() {
            boundary += 1;
        }
        buf.drain(..boundary);
        buf.insert_str(0, "…[older output dropped]…");
    }
}

/// Spawns a detached shell command and registers it. Returns the job id.
pub fn spawn(
    registry: &Registry,
    session: &str,
    command: &str,
    cwd: &str,
) -> Result<String, String> {
    {
        let reg = registry.lock().unwrap();
        let live = reg
            .values()
            .filter(|j| j.session == session && j.state.load(Ordering::Relaxed) == 0)
            .count();
        if live >= 5 {
            return Err("Too many running background jobs (max 5). Wait for one or cancel it.".to_string());
        }
        if reg.len() >= MAX_JOBS {
            return Err("Too many tracked jobs — cancel finished ones first.".to_string());
        }
    }

    let full_id = uuid::Uuid::new_v4().to_string();
    let id = full_id[..8].to_string();
    let (child, output, state, exit_code) = spawn_child(command, cwd)?;
    let mut child = child;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    if stdout.is_none() || stderr.is_none() {
        return Err("failed to attach pipes".to_string());
    }
    let child = Arc::new(AsyncMutex::new(Some(child)));
    let out_buf = output.clone();

    let job = Arc::new(Job {
        id: id.clone(),
        session: session.to_string(),
        command: command.to_string(),
        started: now(),
        output,
        state: state.clone(),
        exit_code: exit_code.clone(),
        child,
    });

    let buf = out_buf.clone();
    tokio::spawn(async move {
        let mut bufmem = [0u8; 8192];
        let Some(mut pipe) = stdout.take() else { return; };
        loop {
            match pipe.read(&mut bufmem).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut b = buf.lock().await;
                    push_capped(&mut b, &String::from_utf8_lossy(&bufmem[..n]));
                }
            }
        }
    });
    if let Some(pipe) = stderr.take() {
        let buf = out_buf.clone();
        tokio::spawn(async move {
            let mut bufmem = [0u8; 8192];
            let mut pipe = pipe;
            loop {
                match pipe.read(&mut bufmem).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut b = buf.lock().await;
                        push_capped(&mut b, &String::from_utf8_lossy(&bufmem[..n]));
                    }
                }
            }
        });
    }

    // Reaper: mark done when the child exits.
    let child_for_wait = job.child.clone();
    let st = state.clone();
    let ec = exit_code.clone();
    tokio::spawn(async move {
        let mut guard = child_for_wait.lock().await;
        if let Some(ch) = guard.as_mut() {
            match ch.wait().await {
                Ok(status) => {
                    ec.store(status.code().unwrap_or(-1), Ordering::Relaxed);
                    st.store(1, Ordering::Relaxed);
                }
                Err(_) => {
                    ec.store(-1, Ordering::Relaxed);
                    st.store(2, Ordering::Relaxed);
                }
            }
        }
    });

    registry.lock().unwrap().insert(id.clone(), job);
    Ok(id)
}

fn spawn_child(
    command: &str,
    cwd: &str,
) -> Result<(Child, Arc<AsyncMutex<String>>, Arc<AtomicU8>, Arc<AtomicI32>), String> {
    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(command);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(command);
        c
    };
    cmd.current_dir(cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
    Ok((
        child,
        Arc::new(AsyncMutex::new(String::new())),
        Arc::new(AtomicU8::new(0)),
        Arc::new(AtomicI32::new(-1)),
    ))
}

fn get<'a>(registry: &'a Registry, id: &str, session: &str) -> Result<Option<Arc<Job>>, String> {
    let reg = registry.lock().unwrap();
    Ok(reg.get(id).filter(|j| j.session == session).cloned())
}

pub async fn output(registry: &Registry, session: &str, id: &str, clear: bool) -> Result<Value, String> {
    let Some(job) = get(registry, id, session)? else {
        return Err(format!("no job '{id}' in this session"));
    };
    let mut buf = job.output.lock().await;
    let text = buf.clone();
    if clear {
        buf.clear();
    }
    let st = job.state.load(Ordering::Relaxed);
    Ok(json!({
        "id": job.id,
        "command": job.command,
        "state": match st { 0 => "running", 1 => "exited", _ => "killed" },
        "exit_code": job.exit_code.load(Ordering::Relaxed),
        "output": text,
    }))
}

pub async fn wait(registry: &Registry, session: &str, id: &str, timeout_secs: u64) -> Result<Value, String> {
    let Some(job) = get(registry, id, session)? else {
        return Err(format!("no job '{id}' in this session"));
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs.min(600));
    loop {
        if job.state.load(Ordering::Relaxed) != 0 {
            break;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    output(registry, session, id, false).await
}

pub async fn cancel(registry: &Registry, session: &str, id: &str) -> Result<String, String> {
    let Some(job) = get(registry, id, session)? else {
        return Err(format!("no job '{id}' in this session"));
    };
    if let Some(ch) = job.child.lock().await.as_mut() {
        let _ = ch.kill().await;
    }
    job.state.store(2, Ordering::Relaxed);
    Ok(format!("Job {id} cancelled."))
}

pub fn list(registry: &Registry, session: &str) -> Vec<Value> {
    let reg = registry.lock().unwrap();
    let mut jobs: Vec<&Arc<Job>> = reg.values().filter(|j| j.session == session).collect();
    jobs.sort_by(|a, b| b.started.cmp(&a.started));
    jobs.iter()
        .map(|j| {
            let st = j.state.load(Ordering::Relaxed);
            json!({
                "id": j.id,
                "command": j.command,
                "state": match st { 0 => "running", 1 => "exited", _ => "killed" },
                "started": j.started,
            })
        })
        .collect()
}
