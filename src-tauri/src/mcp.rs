//! Minimal MCP (Model Context Protocol) client over stdio.
//!
//! Each operation starts the configured server, performs the JSON-RPC
//! handshake (`initialize` → `notifications/initialized`), runs the request
//! and shuts the process down — no long-lived child processes to leak when
//! settings change. Tools are exposed to the model as
//! `mcp__<server>__<tool>` (sanitised to `[A-Za-z0-9_-]`).
//!
//! Transport: newline-delimited JSON-RPC 2.0 on the child's stdin/stdout
//! (MCP stdio transport, protocol `2024-11-05`). Server-initiated requests
//! and notifications are ignored while waiting for a response.

use crate::models::McpServerConfig;
use crate::tools::ToolDef;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const PROTOCOL_VERSION: &str = "2024-11-05";
const PREFIX: &str = "mcp__";
const MAX_TOOLS_PER_SERVER: usize = 64;

struct Conn {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

/// Persistent MCP connection pool: one live, initialized connection per
/// server, reused across tool calls (spawn+handshake per call costs ~1s+ on
/// heavy servers like Playwright/DB). Crashed servers are detected via
/// try_wait and transparently reconnected.
type Pool = std::collections::HashMap<String, Conn>;

fn pool() -> &'static tokio::sync::Mutex<Pool> {
    use std::sync::OnceLock;
    static POOL: OnceLock<tokio::sync::Mutex<Pool>> = OnceLock::new();
    POOL.get_or_init(|| tokio::sync::Mutex::new(Default::default()))
}

/// Returns a live connection for `server` from the pool, spawning +
/// handshaking a new one when absent or dead. On reconnect the stale entry
/// is replaced.
async fn pooled_connect(server: &McpServerConfig) -> Result<(), String> {
    let mut pool = pool().lock().await;
    if let Some(conn) = pool.get_mut(&server.name) {
        let dead = conn
            .child
            .try_wait()
            .map(|st| st.is_some())
            .unwrap_or(true);
        if !dead {
            return Ok(());
        }
        eprintln!("[mcp] server '{}' has exited — reconnecting", server.name);
        pool.remove(&server.name);
    }
    let conn = connect(server).await?;
    pool.insert(server.name.clone(), conn);
    Ok(())
}
struct RemoteTool {
    name: String,
    description: String,
    schema: Value,
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

fn build_command(server: &McpServerConfig) -> Command {
    let mut cmd = crate::shell::tokio_mcp_command(&server.command, &server.args);
    for (k, v) in &server.env {
        cmd.env(k, v);
    }
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    // CREATE_NO_WINDOW — don't flash a console for every MCP call.
    crate::shell::tokio_no_window(&mut cmd);
    cmd
}

impl Conn {
    async fn write_message(&mut self, msg: &Value) -> Result<(), String> {
        let line = format!(
            "{}\n",
            serde_json::to_string(msg).map_err(|e| format!("mcp encode: {e}"))?
        );
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("mcp write: {e}"))?;
        self.stdin.flush().await.map_err(|e| format!("mcp flush: {e}"))
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.write_message(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
            .await
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write_message(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .await?;
        let mut line = String::new();
        loop {
            line.clear();
            let n = self
                .stdout
                .read_line(&mut line)
                .await
                .map_err(|e| format!("mcp read: {e}"))?;
            if n == 0 {
                return Err("mcp server closed stdout".to_string());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            // Ignore server-initiated notifications/requests.
            if v.get("id").and_then(|i| i.as_u64()) != Some(id) {
                continue;
            }
            if let Some(err) = v.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("unknown MCP error");
                return Err(msg.to_string());
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

async fn request_timeout(
    conn: &mut Conn,
    method: &str,
    params: Value,
    secs: u64,
) -> Result<Value, String> {
    match tokio::time::timeout(Duration::from_secs(secs), conn.request(method, params)).await {
        Ok(r) => r,
        Err(_) => Err(format!("MCP request '{method}' timed out after {secs}s")),
    }
}

/// Starts the server and completes the MCP handshake.
async fn connect(server: &McpServerConfig) -> Result<Conn, String> {
    let mut cmd = build_command(server);
    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "MCP '{}': cannot start '{}': {e}",
            server.name, server.command
        )
    })?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "MCP: no stdin pipe".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "MCP: no stdout pipe".to_string())?;
    let mut conn = Conn {
        child,
        stdin,
        stdout: BufReader::new(stdout),
        next_id: 1,
    };
    let _init = request_timeout(
        &mut conn,
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "BytwCode", "version": env!("CARGO_PKG_VERSION") },
        }),
        20,
    )
    .await
    .map_err(|e| format!("MCP '{}': initialize failed: {e}", server.name))?;
    conn.notify("notifications/initialized", json!({})).await?;
    Ok(conn)
}

fn normalize_schema(mut schema: Value) -> Value {
    if !schema.is_object() {
        return json!({ "type": "object", "properties": {} });
    }
    if schema.get("type").is_none() {
        schema["type"] = json!("object");
    }
    if schema.get("type").and_then(|v| v.as_str()) == Some("object")
        && schema.get("properties").is_none()
    {
        schema["properties"] = json!({});
    }
    schema
}

async fn fetch_tools(server: &McpServerConfig) -> Result<Vec<RemoteTool>, String> {
    pooled_connect(server).await?;
    let mut pool = pool().lock().await;
    let conn = pool.get_mut(&server.name).ok_or("connection vanished")?;
    let result = request_timeout(conn, "tools/list", json!({}), 30).await?;
    let mut out: Vec<RemoteTool> = Vec::new();
    if let Some(arr) = result.get("tools").and_then(|t| t.as_array()) {
        for t in arr {
            let name = t
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            let description = t
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let schema = t
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
            out.push(RemoteTool {
                name,
                description,
                schema: normalize_schema(schema),
            });
        }
    }
    Ok(out)
}

/// Tool definitions for every configured MCP server. Servers that fail to
/// start or handshake are skipped silently (they show up as errors only when
/// explicitly called — a broken optional server must not brick the agent).
pub async fn tool_defs(servers: &[McpServerConfig]) -> Vec<ToolDef> {
    let mut out: Vec<ToolDef> = Vec::new();
    for server in servers {
        if !server.trusted || server.name.trim().is_empty() || server.command.trim().is_empty() {
            continue;
        }
        let Ok(tools) = fetch_tools(server).await else {
            continue;
        };
        for (i, t) in tools.into_iter().enumerate() {
            if i >= MAX_TOOLS_PER_SERVER {
                break;
            }
            out.push(ToolDef {
                name: format!("{PREFIX}{}__{}", sanitize(&server.name), sanitize(&t.name)),
                description: format!("[MCP:{}] {}", server.name, t.description),
                parameters: t.schema,
            });
        }
    }
    out
}

/// Calls an MCP tool exposed as `mcp__<server>__<tool>`.
pub async fn call_tool(
    servers: &[McpServerConfig],
    exposed: &str,
    args: &Value,
) -> Result<String, String> {
    let rest = exposed
        .strip_prefix(PREFIX)
        .ok_or_else(|| format!("not an MCP tool: {exposed}"))?;
    let (server_key, tool_key) = rest
        .split_once("__")
        .ok_or_else(|| format!("malformed MCP tool name: {exposed}"))?;
    let server = servers
        .iter()
        .find(|s| sanitize(&s.name) == server_key)
        .ok_or_else(|| format!("MCP server '{server_key}' is not configured"))?;
    if !server.trusted {
        return Err(format!(
            "MCP server '{}' is not trusted. Enable its Trust checkbox in Settings before using its tools.",
            server.name
        ));
    }

    let attempt_call = |reconnect: bool| async move {
        if reconnect {
            // Force a fresh connection (previous one errored or died).
            pool().lock().await.remove(&server.name);
        }
        pooled_connect(server).await?;
        let mut pool = pool().lock().await;
        let conn = pool.get_mut(&server.name).ok_or("connection vanished")?;
        let list = request_timeout(conn, "tools/list", json!({}), 30).await?;
        let mut real_name: Option<String> = None;
        if let Some(arr) = list.get("tools").and_then(|t| t.as_array()) {
            for t in arr {
                let n = t.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if sanitize(n) == tool_key {
                    real_name = Some(n.to_string());
                    break;
                }
            }
        }
        let real_name = real_name.ok_or_else(|| {
            format!(
                "MCP server '{}' does not expose a tool matching '{}'",
                server.name, tool_key
            )
        })?;
        let res = request_timeout(
            conn,
            "tools/call",
            json!({ "name": real_name, "arguments": args }),
            180,
        )
        .await?;
        Ok::<Value, String>(res)
    };
    // First attempt on the pooled connection; retry once with a fresh
    // connection when the pooled one turned out to be dead/stale.
    let result = match attempt_call(false).await {
        Ok(v) => v,
        Err(e) => attempt_call(true)
            .await
            .map_err(|retry_err| format!("{e}; reconnect attempt also failed: {retry_err}"))?,
    };
    Ok(render_call_result(&result))
}

fn render_call_result(res: &Value) -> String {
    let is_error = res
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut parts: Vec<String> = Vec::new();
    if let Some(arr) = res.get("content").and_then(|c| c.as_array()) {
        for c in arr {
            let ty = c.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match ty {
                "text" => {
                    if let Some(t) = c.get("text").and_then(|v| v.as_str()) {
                        parts.push(t.to_string());
                    }
                }
                "image" => parts.push("[image content omitted]".to_string()),
                "resource" => {
                    if let Some(t) = c
                        .get("resource")
                        .and_then(|r| r.get("text"))
                        .and_then(|v| v.as_str())
                    {
                        parts.push(t.to_string());
                    } else {
                        parts.push("[resource content]".to_string());
                    }
                }
                _ => parts.push(serde_json::to_string(c).unwrap_or_default()),
            }
        }
    }
    if parts.is_empty() {
        if let Some(sc) = res.get("structuredContent") {
            parts.push(serde_json::to_string_pretty(sc).unwrap_or_default());
        }
    }
    let mut out = parts.join("\n");
    if out.trim().is_empty() {
        out = "(empty MCP result)".to_string();
    }
    if is_error {
        out = format!("[MCP tool error] {out}");
    }
    crate::tools::cap_output(&out)
}
