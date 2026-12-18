pub mod bash;
pub mod fs;

use serde_json::{json, Value};

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "read",
            description: "Read a text file. Returns numbered lines. Paths are relative to the working directory unless absolute.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to read" }
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "write",
            description: "Create or overwrite a file with the given content. Parent directories are created automatically.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to write" },
                    "content": { "type": "string", "description": "Full file content" }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDef {
            name: "edit",
            description: "Replace text inside an existing file. old_string must appear exactly once unless replace_all is true. Read the file first to get exact text.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to edit" },
                    "old_string": { "type": "string", "description": "Exact text to replace" },
                    "new_string": { "type": "string", "description": "Replacement text" },
                    "replace_all": { "type": "boolean", "description": "Replace every occurrence (default false)" }
                },
                "required": ["path", "old_string", "new_string"]
            }),
        },
        ToolDef {
            name: "bash",
            description: "Run a shell command in the working directory and return stdout/stderr. On Windows runs via cmd /C.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "The command to run" },
                    "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 120, max 600)" }
                },
                "required": ["command"]
            }),
        },
        ToolDef {
            name: "glob",
            description: "Find files by wildcard pattern, e.g. \"src/**/*.rs\" or \"*.md\".",
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob pattern relative to the working directory" }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "grep",
            description: "Search file contents with a regular expression across the working directory. Returns file:line: text matches.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regular expression to search for" },
                    "include": { "type": "string", "description": "Optional glob to filter files, e.g. \"*.ts\"" }
                },
                "required": ["pattern"]
            }),
        },
    ]
}

pub async fn execute(name: &str, input: &Value, cwd: &str) -> Result<String, String> {
    let out = match name {
        "read" => fs::read_file(input, cwd).await,
        "write" => fs::write_file(input, cwd).await,
        "edit" => fs::edit_file(input, cwd).await,
        "bash" => bash::run_command(input, cwd).await,
        "glob" => fs::glob_files(input, cwd).await,
        "grep" => fs::grep_files(input, cwd).await,
        other => return Err(format!("Unknown tool: {other}")),
    };
    out.map(|s| cap_output(&s))
}

/// Tools that modify the system and therefore require user approval.
pub fn is_gated(name: &str) -> bool {
    matches!(name, "write" | "edit" | "bash")
}

pub fn req_str(input: &Value, key: &str) -> Result<String, String> {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("missing parameter: {key}"))
}

pub fn opt_bool(input: &Value, key: &str) -> bool {
    input.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn cap_output(s: &str) -> String {
    const MAX: usize = 30_000;
    if s.len() <= MAX {
        return s.to_string();
    }
    let mut end = MAX;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n… [output truncated]", &s[..end])
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}
