// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "mcp-serve") {
        // Headless MCP stdio server: expose BytwCode tools to other agents.
        // Read-only by default; write/shell tools are explicit opt-ins.
        let cfg = bytwcode_lib::mcp_server::McpConfig {
            allow_write: args.iter().any(|a| a == "--mcp-allow-write"),
            allow_shell: args.iter().any(|a| a == "--mcp-allow-shell"),
            sandbox: args
                .iter()
                .position(|a| a == "--mcp-sandbox")
                .and_then(|i| args.get(i + 1).cloned())
                .unwrap_or_else(|| "off".to_string()),
        };
        bytwcode_lib::mcp_server::run_stdio(cfg);
        return;
    }
    bytwcode_lib::run()
}
