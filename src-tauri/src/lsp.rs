//! Minimal LSP client: spawns configured language servers on demand and
//! exposes definition / references / diagnostics to the agent.
//!
//! Servers are configured per project in `.bytwcode/config.json`:
//!
//! ```json
//! { "lsp_servers": {
//!     "rust":       { "command": "rust-analyzer", "args": [] },
//!     "typescript": { "command": "typescript-language-server", "args": ["--stdio"] }
//! } }
//! ```
//!
//! Keys are language ids ("rust", "typescript", "python", …). A server is
//! spawned lazily on first use, kept alive for the app session, and killed
//! when the app exits. One server instance per language; requests are
//! serialized behind a mutex.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const INIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const BS: char = '\\';

// ---------- framing ----------

fn read_message(reader: &mut BufReader<impl Read>) -> Result<serde_json::Value, String> {
    let mut length = None;
    loop {
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("lsp read: {e}"))?;
        if line.is_empty() {
            return Err("lsp stream closed".to_string());
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            length = v.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = length else {
        return Err("lsp: missing Content-Length".to_string());
    };
    let mut body = vec![0u8; len];
    reader
        .read_exact(&mut body)
        .map_err(|e| format!("lsp body: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("lsp parse: {e}"))
}

fn write_message<W: Write>(writer: &mut W, value: &serde_json::Value) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())
        .map_err(|e| format!("lsp write: {e}"))?;
    writer
        .write_all(&body)
        .map_err(|e| format!("lsp write: {e}"))?;
    writer.flush().map_err(|e| format!("lsp write: {e}"))
}

// ---------- path ↔ uri ----------

pub fn path_to_uri(path: &std::path::Path) -> String {
    let p = path.to_string_lossy().replace(BS, "/");
    let p = p.strip_prefix('/').unwrap_or(&p);
    format!("file:///{p}")
}

pub fn uri_to_path(uri: &str) -> String {
    let p = uri.strip_prefix("file://").unwrap_or(uri);
    // Windows URIs are file:///C:/... — the leading "/" belongs to the URI
    // scheme, not the path ("C:..." is invalid).
    let p = if p.len() >= 3 && p.starts_with('/') && p.as_bytes()[2] == b':' {
        &p[1..]
    } else {
        p
    };
    p.replace('/', "\\")
}

// ---------- diagnostics model ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Diag {
    pub severity: u8,
    pub line: usize,
    pub character: usize,
    pub message: String,
}

// ---------- server process ----------

struct Server {
    stdin: Mutex<Box<dyn Write + Send>>,
    next_id: Mutex<i64>,
    rx: Mutex<Option<std::sync::mpsc::Receiver<serde_json::Value>>>,
    diagnostics: Arc<Mutex<HashMap<String, Vec<Diag>>>>,
    child: Mutex<Child>,
}

impl Server {
    fn spawn(
        command: &str,
        args: &[String],
        root: &std::path::Path,
    ) -> Result<Arc<Server>, String> {
        let mut child = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("lsp spawn '{command}': {e}"))?;
        let mut stdin = child.stdin.take().ok_or("lsp: no stdin")?;
        let stdout = child.stdout.take().ok_or("lsp: no stdout")?;

        let diagnostics: Arc<Mutex<HashMap<String, Vec<Diag>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = std::sync::mpsc::channel::<serde_json::Value>();

        // reader pump: responses (by id) → channel; diagnostics → shared map
        let diags = diagnostics.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let Ok(msg) = read_message(&mut reader) else { break };
                let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
                if msg.get("id").is_some() && method.is_empty() {
                    if tx.send(msg).is_err() {
                        break;
                    }
                } else if method == "textDocument/publishDiagnostics" {
                    if let Some(params) = msg.get("params") {
                        let uri = params
                            .get("uri")
                            .and_then(|u| u.as_str())
                            .unwrap_or("")
                            .to_string();
                        let list: Vec<Diag> = params
                            .get("diagnostics")
                            .and_then(|d| d.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .map(|dg| Diag {
                                        severity: dg
                                            .get("severity")
                                            .and_then(|s| s.as_u64())
                                            .unwrap_or(1) as u8,
                                        line: dg
                                            .pointer("/range/start/line")
                                            .and_then(|l| l.as_u64())
                                            .unwrap_or(0) as usize,
                                        character: dg
                                            .pointer("/range/start/character")
                                            .and_then(|l| l.as_u64())
                                            .unwrap_or(0) as usize,
                                        message: dg
                                            .get("message")
                                            .and_then(|m| m.as_str())
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        diags.lock().unwrap().insert(uri, list);
                    }
                }
                // Requests from the server (workspace/configuration, …) are
                // unanswered — well-behaved servers tolerate missing replies
                // for optional capabilities.
            }
        });

        let server = Arc::new(Server {
            stdin: Mutex::new(Box::new(stdin)),
            next_id: Mutex::new(0),
            rx: Mutex::new(Some(rx)),
            diagnostics,
            child: Mutex::new(child),
        });

        // initialize handshake
        server.send_raw(&serde_json::json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": path_to_uri(root),
                "capabilities": {},
            }
        }))?;
        let deadline = std::time::Instant::now() + INIT_TIMEOUT;
        loop {
            if std::time::Instant::now() > deadline {
                return Err(format!("lsp '{command}' initialize timed out"));
            }
            match server.rx.lock().unwrap().as_ref().unwrap().recv_timeout(std::time::Duration::from_millis(500)) {
                Ok(resp) if resp.get("id") == Some(&serde_json::json!(0)) => break,
                Ok(_) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(format!("lsp '{command}' died during initialize")),
            }
        }
        server.send_raw(&serde_json::json!({
            "jsonrpc": "2.0", "method": "initialized", "params": {}
        }))?;
        Ok(server)
    }

    fn send_raw(&self, value: &serde_json::Value) -> Result<(), String> {
        write_message(&mut *self.stdin.lock().unwrap(), value)
    }

    fn next_id(&self) -> i64 {
        let mut n = self.next_id.lock().unwrap();
        *n += 1;
        *n
    }

    fn request(
        &self,
        id: i64,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.send_raw(&serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }))?;
        let deadline = std::time::Instant::now() + REQUEST_TIMEOUT;
        loop {
            if std::time::Instant::now() > deadline {
                return Err(format!("lsp request '{method}' timed out"));
            }
            let guard = self.rx.lock().unwrap();
            let Some(rx) = guard.as_ref() else {
                return Err("lsp stream closed".to_string());
            };
            match rx.recv_timeout(std::time::Duration::from_millis(400)) {
                Ok(resp) => {
                    if resp.get("id") == Some(&serde_json::json!(id)) {
                        if let Some(err) = resp.get("error") {
                            return Err(format!(
                                "lsp error: {}",
                                err.get("message").and_then(|m| m.as_str()).unwrap_or("?")
                            ));
                        }
                        return Ok(resp.get("result").cloned().unwrap_or(serde_json::Value::Null));
                    }
                    // response for an older id — ignore
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("lsp stream closed".to_string()),
            }
        }
    }
}

// ---------- config + manager ----------

#[derive(Debug, Clone, serde::Deserialize)]
pub struct LspServerCfg {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

pub struct LspManager {
    servers: Mutex<HashMap<String, Arc<Server>>>,
}

impl Default for LspManager {
    fn default() -> Self {
        Self { servers: Mutex::new(HashMap::new()) }
    }
}

fn ext_language(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "rs" => "rust",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "hpp" => "cpp",
        _ => return None,
    })
}

fn language_id(ext: &str) -> &'static str {
    match ext {
        "tsx" => "typescriptreact",
        "jsx" => "javascriptreact",
        other => ext_language(other).unwrap_or("plaintext"),
    }
}

impl LspManager {
    fn server_for(
        &self,
        cwd: &str,
        path: &std::path::Path,
        servers_cfg: &HashMap<String, LspServerCfg>,
    ) -> Result<(Arc<Server>, String, String), String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(lang) = ext_language(&ext) else {
            return Err(format!("no language server mapping for .{ext} files"));
        };
        {
            let mut servers = self.servers.lock().unwrap();
            if let Some(s) = servers.get(lang) {
                // Restart a crashed/exited server instead of failing forever.
                let dead = s
                    .child
                    .lock()
                    .unwrap()
                    .try_wait()
                    .map(|st| st.is_some())
                    .unwrap_or(false);
                if !dead {
                    return Ok((s.clone(), lang.to_string(), language_id(&ext).to_string()));
                }
                eprintln!("[lsp] server '{lang}' has exited — restarting");
                servers.remove(lang);
            }
        }
        let Some(cfg) = servers_cfg.get(lang) else {
            return Err(format!(
                "no language server configured for '{lang}' — add one to .bytwcode/config.json under lsp_servers"
            ));
        };
        let server = Server::spawn(&cfg.command, &cfg.args, std::path::Path::new(cwd))?;
        self.servers
            .lock()
            .unwrap()
            .insert(lang.to_string(), server.clone());
        Ok((server, lang.to_string(), language_id(&ext).to_string()))
    }
}

fn did_open(server: &Server, path: &std::path::Path, lang: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    server.send_raw(&serde_json::json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": {
            "uri": path_to_uri(path), "languageId": lang, "version": 1, "text": text
        }}
    }))
}

// ---------- public operations ----------

fn render_diags(path: &str, list: &[Diag]) -> String {
    if list.is_empty() {
        return format!("{path}: no diagnostics\n");
    }
    let mut out = format!("{path}:\n");
    for dg in list {
        let sev = match dg.severity {
            1 => "ERROR",
            2 => "WARN",
            3 => "INFO",
            _ => "HINT",
        };
        out.push_str(&format!(
            "  L{}:{} [{sev}] {}\n",
            dg.line + 1,
            dg.character + 1,
            dg.message.replace('\n', " ")
        ));
    }
    out
}

/// `lsp_diagnostics { path? }` — diagnostics for one file (after a fresh
/// didOpen) or for every file a server has published so far.
pub fn diagnostics(
    mgr: &Mutex<LspManager>,
    cwd: &str,
    servers_cfg: &HashMap<String, LspServerCfg>,
    path: Option<String>,
) -> Result<String, String> {
    let mgr = mgr.lock().unwrap();
    match path {
        Some(p) => {
            let full = std::fs::canonicalize(&p)
                .unwrap_or_else(|_| std::path::PathBuf::from(&p));
            let (server, lang, lang_id) = mgr.server_for(cwd, &full, servers_cfg)?;
            did_open(&server, &full, &lang_id)?;
            std::thread::sleep(std::time::Duration::from_millis(700));
            let uri = path_to_uri(&full);
            let map = server.diagnostics.lock().unwrap();
            let list = map.get(&uri).cloned().unwrap_or_default();
            Ok(render_diags(&p, &list))
        }
        None => {
            let map: HashMap<String, Vec<Diag>> = mgr
                .servers
                .lock()
                .unwrap()
                .values()
                .flat_map(|s| s.diagnostics.lock().unwrap().clone())
                .collect();
            let mut out = String::new();
            for (uri, list) in &map {
                out.push_str(&render_diags(&uri_to_path(uri), list));
            }
            if out.is_empty() {
                out = "No diagnostics reported.".to_string();
            }
            Ok(out)
        }
    }
}
fn position_args(path: &std::path::Path, line: usize, character: usize) -> serde_json::Value {
    serde_json::json!({
        "textDocument": { "uri": path_to_uri(path) },
        "position": { "line": line.saturating_sub(1), "character": character.saturating_sub(1) }
    })
}

fn render_locations(result: &serde_json::Value, label: &str) -> String {
    let locations: Vec<serde_json::Value> = if result.is_array() {
        result.as_array().unwrap().clone()
    } else if result.is_null() {
        Vec::new()
    } else {
        vec![result.clone()]
    };
    if locations.is_empty() {
        return format!("No {label} found.");
    }
    let mut out = format!("{label}s:\n");
    for loc in locations.iter().take(50) {
        let uri = loc.pointer("/uri").and_then(|u| u.as_str()).unwrap_or("?");
        let line = loc
            .pointer("/range/start/line")
            .and_then(|l| l.as_u64())
            .unwrap_or(0)
            + 1;
        out.push_str(&format!("  {}:{}\n", uri_to_path(uri), line));
    }
    out
}

fn goto_request(
    mgr: &Mutex<LspManager>,
    cwd: &str,
    servers_cfg: &HashMap<String, LspServerCfg>,
    path: String,
    line: usize,
    character: usize,
    method: &str,
    label: &str,
) -> Result<String, String> {
    let full = std::fs::canonicalize(&path)
        .unwrap_or_else(|_| std::path::PathBuf::from(&path));
    let (server, lang, lang_id) = mgr.lock().unwrap().server_for(cwd, &full, servers_cfg)?;
    did_open(&server, &full, &lang_id)?;
    let id = server.next_id();
    let result = server.request(id, method, position_args(&full, line, character))?;
    Ok(render_locations(&result, label))
}

/// `lsp_definition { path, line, character }` — 1-based.
pub fn definition(
    mgr: &Mutex<LspManager>,
    cwd: &str,
    servers_cfg: &HashMap<String, LspServerCfg>,
    path: String,
    line: usize,
    character: usize,
) -> Result<String, String> {
    goto_request(mgr, cwd, servers_cfg, path, line, character, "textDocument/definition", "definition")
}

/// `lsp_references { path, line, character }`.
pub fn references(
    mgr: &Mutex<LspManager>,
    cwd: &str,
    servers_cfg: &HashMap<String, LspServerCfg>,
    path: String,
    line: usize,
    character: usize,
) -> Result<String, String> {
    goto_request(mgr, cwd, servers_cfg, path, line, character, "textDocument/references", "reference")
}

/// Kills every server (app exit).
pub fn close_all(mgr: &Mutex<LspManager>) {
    let mgr = mgr.lock().unwrap();
    let mut servers = mgr.servers.lock().unwrap();
    for (_, s) in servers.drain() {
        if let Ok(mut child) = s.child.lock() {
            let _ = child.kill();
        }
    }
}
