// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "mcp-serve") {
        // Headless MCP stdio server: expose BytwCode tools to other agents.
        bytwcode_lib::mcp_server::run_stdio();
        return;
    }
    bytwcode_lib::run()
}
