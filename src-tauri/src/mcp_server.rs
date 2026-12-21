//! Headless MCP stdio server: `bytwcode.exe mcp-serve` exposes BytwCode's
//! filesystem + shell tools to ANY MCP client (Claude Code, dsh, opencode…)
//! over newline-delimited JSON-RPC. No Tauri runtime, no GUI, no permission
//! prompts — the CALLING agent owns approvals, exactly like `claude mcp serve`.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Read-only tools exposed over MCP by default — safe for any local caller.
const READ_ONLY: [&str; 4] = ["read", "glob", "grep", "list"];
/// Mutating tools: only exposed with the `--mcp-allow-write` flag.
const WRITE_TOOLS: [&str; 2] = ["write", "edit"];
/// Shell execution: only exposed with the `--mcp-allow-shell` flag — the MCP
/// protocol has no permission gate, so the CALLER owns approvals; require the
/// explicit flag so launching `mcp-serve` alone never grants shell access.
const SHELL_TOOLS: [&str; 1] = ["bash"];

pub struct McpConfig {
    pub allow_write: bool,
    pub allow_shell: bool,
    /// "off" (default) or "workspace" — passed to tools::execute for bash so
    /// an external MCP caller can be confined to the working directory with
    /// `bytwcode mcp-serve --mcp-sandbox workspace`.
    pub sandbox: String,
}

fn exposed(cfg: &McpConfig) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = READ_ONLY.to_vec();
    if cfg.allow_write {
        v.extend(WRITE_TOOLS);
    }
    if cfg.allow_shell {
        v.extend(SHELL_TOOLS);
    }
    v
}

pub fn run_stdio(cfg: McpConfig) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(serve(cfg));
}

async fn serve(cfg: McpConfig) {
    let stdin = tokio::io::stdin();
    let mut reader = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Ok(Some(line)) = reader.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");

        // Notifications carry no id and expect no reply.
        if id.is_null() && method.starts_with("notifications/") {
            continue;
        }

        let result: Value = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "bytwcode", "version": env!("CARGO_PKG_VERSION") }
            }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tool_schemas(&cfg) }),
            "tools/call" => match tools_call(req.get("params"), &cfg).await {
                Ok(v) => v,
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            },
            other => json!({ "__method_not_found__": format!("method not found: {other}") }),
        };

        // JSON-RPC 2.0: unknown method → top-level "error", never inside "result".
        let reply = match result.get("__method_not_found__") {
            Some(msg) => json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": msg }
            }),
            None => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        };
        if let Ok(mut out) = serde_json::to_string(&reply) {
            out.push('\n');
            let _ = stdout.write_all(out.as_bytes()).await;
            let _ = stdout.flush().await;
        }
    }
}

fn tool_schemas(cfg: &McpConfig) -> Value {
    let allowed = exposed(cfg);
    let tools: Vec<Value> = crate::tools::definitions()
        .into_iter()
        .filter(|t| allowed.contains(&t.name.as_str()))
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": t.parameters,
            })
        })
        .collect();
    json!({ "tools": tools })
}

async fn tools_call(params: Option<&Value>, cfg: &McpConfig) -> Result<Value, String> {
    let params = params.ok_or("missing params")?;
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or("missing params.name")?;
    if !exposed(cfg).contains(&name) {
        return Err(format!(
            "tool '{name}' is not exposed by this server (pass --mcp-allow-write / --mcp-allow-shell to enable more)"
        ));
    }
    let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| ".".to_string());

    let raw = args_pretty(&arguments);
    let result = crate::tools::execute(name, &arguments, &cwd, false, &cfg.sandbox, &[]).await;
    let (text, is_error) = match result {
        Ok(out) => (out, false),
        Err(e) => (e, true),
    };
    Ok(json!({
        "content": [
            { "type": "text", "text": format!("Ran {name} with {raw}.\n\n{text}") }
        ],
        "isError": is_error,
    }))
}

fn args_pretty(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            let inner: Vec<String> = sorted
                .iter()
                .map(|(k, val)| format!("{k}: {}", short(val)))
                .collect();
            inner.join(", ")
        }
        other => short(other),
    }
}

fn short(v: &Value) -> String {
    match v {
        Value::String(s) => {
            let t: String = s.chars().take(120).collect();
            if s.chars().count() > 120 {
                format!("{t}…")
            } else {
                t
            }
        }
        other => {
            let s = other.to_string();
            let t: String = s.chars().take(120).collect();
            if s.chars().count() > 120 {
                format!("{t}…")
            } else {
                t
            }
        }
    }
}
