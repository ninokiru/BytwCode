pub mod bash;
pub mod fs;
pub mod net;

use serde_json::{json, Value};

#[derive(Clone)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

pub fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "read".into(),
            description: "Read a text file as numbered lines. Paths are relative to the working directory unless absolute. For large files use offset/limit to page through the content instead of dumping the whole file.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to read" },
                    "offset": { "type": "integer", "description": "1-based line number to start from (default 1)" },
                    "limit": { "type": "integer", "description": "Maximum lines to return (default 2000, max 5000)" }
                },
                "required": ["path"]
            }),
        },
        ToolDef {
            name: "git_status".into(),
            description: "Show git status (short format) for the working directory. Read-only; no shell prompt needed.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "git_diff".into(),
            description: "Show git diff for the working directory (unstaged by default, or staged when staged=true). Read-only.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "staged": { "type": "boolean", "description": "Show staged changes (default false)" }
                }
            }),
        },
        ToolDef {
            name: "git_log".into(),
            description: "Show recent git commit history (oneline) for the working directory. Read-only.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "description": "Number of commits to show (default 15, max 50)" }
                }
            }),
        },
        ToolDef {
            name: "write".into(),
            description: "Create or overwrite a file with the given content. Parent directories are created automatically.".into(),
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
            name: "edit".into(),
            description: "Replace text inside an existing file. old_string must appear exactly once unless replace_all is true. Read the file first to get exact text.".into(),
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
            name: "multi_edit".into(),
            description: "Apply several edits in one call: edits is an array of {path, old_string, new_string, replace_all?}. Each old_string must appear exactly once in its file unless replace_all is true. All edits are staged first — if any fails, no file is written.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "edits": {
                        "type": "array",
                        "description": "Edits to apply, in order",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "File path to edit" },
                                "old_string": { "type": "string", "description": "Exact text to replace (unique unless replace_all)" },
                                "new_string": { "type": "string", "description": "Replacement text" },
                                "replace_all": { "type": "boolean", "description": "Replace every occurrence (default false)" }
                            },
                            "required": ["path", "old_string", "new_string"]
                        }
                    }
                },
                "required": ["edits"]
            }),
        },
        ToolDef {
            name: "bash".into(),
            description: "Run a shell command in the working directory and return stdout/stderr. On Windows runs via cmd /C.".into(),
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
            name: "glob".into(),
            description: "Find files by wildcard pattern, e.g. \"src/**/*.rs\" or \"*.md\".".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Glob pattern relative to the working directory" }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "grep".into(),
            description: "Search file contents with a regular expression across the working directory (or a sub-path). Returns file:line: text matches.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Regular expression to search for" },
                    "include": { "type": "string", "description": "Optional filename glob to filter files, e.g. \"*.ts\"" },
                    "path": { "type": "string", "description": "Optional file or directory (relative to cwd or absolute) to limit the search to" }
                },
                "required": ["pattern"]
            }),
        },
        ToolDef {
            name: "list".into(),
            description: "List the entries of a directory (sub-directories with a trailing '/', then files). Does not recurse; use glob for recursive patterns.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directory to list (default: working directory)" }
                }
            }),
        },
        ToolDef {
            name: "fetch".into(),
            description: "Fetch an http(s) URL and return its content as readable text. HTML pages are converted to plain text (scripts/styles removed); JSON and plain text are returned as-is. Use for docs, changelogs, API references or raw files.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "http:// or https:// URL to fetch" },
                    "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 20, max 60)" }
                },
                "required": ["url"]
            }),
        },
        ToolDef {
            name: "todo_write".into(),
            description: "Replace this session's task list with the given items. Use it to plan and track multi-step work: keep exactly one item in_progress at a time and mark items completed as soon as they are done.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "description": "The full task list, in order",
                        "items": {
                            "type": "object",
                            "properties": {
                                "content": { "type": "string", "description": "What needs to be done" },
                                "status": { "type": "string", "enum": ["pending", "in_progress", "completed"], "description": "Current status" },
                                "priority": { "type": "string", "enum": ["high", "medium", "low"], "description": "Optional priority (default medium)" }
                            },
                            "required": ["content", "status"]
                        }
                    }
                },
                "required": ["todos"]
            }),
        },
        ToolDef {
            name: "bash_bg".into(),
            description: "Start a long-running shell command in the background and return a job id immediately (builds, dev servers, installs). Check progress with job_output, block until done with job_wait, or stop it with job_cancel.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "The command to run in the background" }
                },
                "required": ["command"]
            }),
        },
        ToolDef {
            name: "job_list".into(),
            description: "List this session's background jobs with their ids, commands and states.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "job_output".into(),
            description: "Read the output collected so far from a background job. Set clear=true to drain it after reading.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Job id" },
                    "clear": { "type": "boolean", "description": "Clear the buffer after reading (default false)" }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "job_wait".into(),
            description: "Wait for a background job to finish (or timeout) and return its output and exit code.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Job id" },
                    "timeout_secs": { "type": "integer", "description": "Max seconds to wait (default 60, max 600)" }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "job_cancel".into(),
            description: "Kill a running background job.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Job id" }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "ask_user".into(),
            description: "Pause and ask the human a question when you need information or a decision you cannot resolve yourself. The run waits for their answer, which comes back as the tool result. Use sparingly: only for questions that genuinely block progress — everything else, decide yourself and state your assumption.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "question": { "type": "string", "description": "The question to ask, phrased so a short answer is enough" },
                    "choices": { "type": "array", "items": { "type": "string" }, "description": "Optional short answer options to show as quick-reply buttons" }
                },
                "required": ["question"]
            }),
        },
        ToolDef {
            name: "task".into(),
            description: "Delegate a self-contained piece of work to a subagent that runs with its own fresh context and a restricted tool set, then returns a final report. Use it for broad exploration, research, or multi-file investigation whose intermediate output would flood this conversation. The subagent cannot see this conversation, so put every needed detail, file path and question into `prompt`. Launch several `task` calls in the same message when the work is independent — they run in parallel. `explore` is read-only (read/glob/grep) and fast; `general` can also edit files and run commands, but only for tools the user already granted this session.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "description": { "type": "string", "description": "Short 3-8 word label shown in the UI" },
                    "prompt": { "type": "string", "description": "Complete, self-contained task for the subagent: goal, context, paths, constraints, what to report back" },
                    "background": { "type": "boolean", "description": "Run detached and return a task id immediately; read the report later with task_result" },
                    "worktree": { "type": "boolean", "description": "Run in an isolated git worktree (branch bytw/task-<id>) and merge back on success — safe for parallel agents editing the same repo" },
                    "depends_on": { "type": "array", "items": { "type": "string" }, "description": "Task ids this task waits for before starting (implies background)" },
                    "subagent_type": { "type": "string", "description": "Which subagent to run: built-ins 'explore' (read-only search) / 'general' (multi-step worker) / 'tester' / 'reviewer' / 'security', or a project-defined agent from .bytwcode/agents/" }
                },
                "required": ["description", "prompt", "subagent_type"]
            }),
        },
        ToolDef {
            name: "impact_analysis".into(),
            description: "Cross-file impact analysis: which files are affected if the named symbol changes? Walks the dependency graph transitively (2 hops) from the symbol's defining file, ranked by importance. Use BEFORE editing shared code.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Exact symbol name (function/struct/trait…)" }
                },
                "required": ["name"]
            }),
        },
        ToolDef {
            name: "lsp_diagnostics".into(),
            description: "Get live compiler/linter diagnostics (errors, warnings) for a file from its language server — much faster than re-running the build. Requires a language server configured in .bytwcode/config.json (lsp_servers).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File to check. Omit for all files with published diagnostics." }
                }
            }),
        },
        ToolDef {
            name: "lsp_definition".into(),
            description: "Go to the exact definition of the symbol at a position (LSP) — precise across traits/impls/overloads where name search is ambiguous. Requires an LSP server configured.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File containing the symbol usage" },
                    "line": { "type": "integer", "description": "1-based line of the symbol" },
                    "character": { "type": "integer", "description": "1-based column of the symbol" }
                },
                "required": ["path", "line", "character"]
            }),
        },
        ToolDef {
            name: "lsp_references".into(),
            description: "Find every real usage of the symbol at a position via LSP (rename-safe: comments and same-name locals excluded). Requires an LSP server configured.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File containing the symbol declaration" },
                    "line": { "type": "integer", "description": "1-based line of the symbol" },
                    "character": { "type": "integer", "description": "1-based column of the symbol" }
                },
                "required": ["path", "line", "character"]
            }),
        },
        ToolDef {
            name: "semantic_search".into(),
            description: "Search the codebase by MEANING, not exact keywords. Ranks file chunks by relevance (embeddings when an embeddings model is configured on the default provider, BM25 keyword scoring otherwise). Use for 'where is X handled', 'find the code that does Y' questions. Returns file:line + snippet.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What to look for, phrased naturally (e.g. 'where sessions are persisted to disk')" },
                    "k": { "type": "integer", "description": "Max results (default 8, max 20)" }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "task_result".into(),
            description: "Read the status and final report of an orchestrated background task (submitted via task with background: true or depends_on).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Task id returned when the task was submitted" }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "task_cancel".into(),
            description: "Cancel an orchestrated background task: queued/waiting tasks never start; running ones have their result discarded.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Task id" }
                },
                "required": ["id"]
            }),
        },
        ToolDef {
            name: "task_list".into(),
            description: "List all orchestrated tasks in this session with their statuses and short results.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
        ToolDef {
            name: "find_symbol".into(),
            description: "Search the project's code index (tree-sitter) for function/class/struct/interface/trait declarations by name. Returns qualified names with file, line and signature — far cheaper than grepping. Use it before editing to locate definitions, e.g. `find_symbol(\"run_turn\")` finds `Agent::run_turn` style impl methods too.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Symbol name (exact, prefix or substring, case-insensitive)" }
                },
                "required": ["query"]
            }),
        },
        ToolDef {
            name: "code_refs".into(),
            description: "List textual references to a symbol across the project (callers/usages, definitions excluded) as file:line entries. Combine with find_symbol for impact analysis before changing an API.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Symbol name to find usages of" }
                },
                "required": ["name"]
            }),
        },
    ]
}

/// `web_search` is only exposed to the model when a Brave Search API key is
/// configured in Settings (handled in the agent loop, not in `definitions`).
pub fn web_search_def() -> ToolDef {
    ToolDef {
        name: "web_search".into(),
        description: "Search the web (Brave Search API) and return the top results with title, URL and snippet. Use it for current information, then fetch a result URL for the full page.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Search query" },
                "count": { "type": "integer", "description": "Number of results (default 5, max 10)" }
            },
            "required": ["query"]
        }),
    }
}

/// Tool definitions available to a specific agent profile.
pub fn definitions_for(def: &crate::agents::AgentDef) -> Vec<ToolDef> {
    definitions()
        .into_iter()
        .filter(|t| def.tools.iter().any(|a| *a == t.name))
        .collect()
}

/// All tool names across every agent profile (kept for diagnostics/tests).
#[allow(dead_code)]
pub fn all_tool_names() -> Vec<String> {
    definitions().into_iter().map(|t| t.name).collect()
}

pub async fn execute(
    name: &str,
    input: &Value,
    cwd: &str,
    restrict: bool,
    sandbox_mode: &str,
    extra_roots: &[String],
) -> Result<String, String> {
    let extra: Vec<std::path::PathBuf> =
        extra_roots.iter().map(std::path::PathBuf::from).collect();
    let out = match name {
        "read" => fs::read_file(input, cwd, &extra, restrict).await,
        "write" => fs::write_file(input, cwd, &extra, restrict).await,
        "edit" => fs::edit_file(input, cwd, &extra, restrict).await,
        "multi_edit" => fs::multi_edit(
            input,
            cwd,
            &extra,
            restrict,
        )
        .await,
        "bash" => bash::run_command(input, cwd, sandbox_mode).await,
        "bash_bg" | "job_list" | "job_output" | "job_wait" | "job_cancel" => {
            Err("job tools are handled by the agent loop".to_string())
        }
        // Handled by the agent loop (pauses for a human answer) before this
        // dispatcher is ever reached.
        "ask_user" => Err("ask_user is handled by the agent loop".to_string()),
        "glob" => fs::glob_files(input, cwd, &extra, restrict).await,
        "grep" => fs::grep_files(input, cwd, &extra, restrict).await,
        "list" => fs::list_dir(input, cwd, &extra, restrict).await,
        "fetch" => net::fetch_url(input).await,
        other => return Err(format!("Unknown tool: {other}")),
    };
    out.map(|s| cap_output(&s))
}

/// Tools that modify the system and therefore require user approval.
/// (`todo_write` only touches session state and is handled in the agent loop.)
/// Side-effect class for a tool call — drives the resume/unknown-outcome
/// warning and what the user is told about repeating it.
/// - `none`: pure reads.
/// - `reversible`: mutates files, but checkpoints can undo it.
/// - `external`: hits the world (shell, network) — effects may not be undoable.
pub fn side_effect_class(tool: &str) -> &'static str {
    if tool.starts_with("mcp__") {
        return "external";
    }
    match tool {
        "read" | "glob" | "grep" | "list" | "fetch" | "web_search" | "todo_write"
        | "find_symbol" | "code_refs" | "git_status" | "git_diff" | "git_log" => "none",
        "write" | "edit" | "multi_edit" => "reversible",
        "bash" | "task" => "external",
        _ => "external",
    }
}

pub fn is_gated(name: &str) -> bool {
    matches!(name, "write" | "edit" | "multi_edit" | "bash" | "bash_bg")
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

#[cfg(test)]
mod integration_tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Unique temp workspace per test (no tempfile crate — std only).
    fn temp_ws(tag: &str) -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "bytw_test_{}_{}_{}",
            tag,
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn run(name: &str, input: Value, cwd: &std::path::Path) -> Result<String, String> {
        execute(name, &input, cwd.to_str().unwrap(), true, "off", &[]).await
    }

    #[tokio::test]
    async fn write_read_edit_roundtrip() {
        let ws = temp_ws("roundtrip");
        // write
        run("write", serde_json::json!({"path": "a.txt", "content": "hello"}), &ws)
            .await
            .unwrap();
        assert_eq!(fs::read_to_string(ws.join("a.txt")).unwrap(), "hello");
        // read
        let out = run("read", serde_json::json!({"path": "a.txt"}), &ws).await.unwrap();
        assert!(out.contains("hello"));
        // edit
        run(
            "edit",
            serde_json::json!({"path": "a.txt", "old_string": "hello", "new_string": "hi there"}),
            &ws,
        )
        .await
        .unwrap();
        assert_eq!(fs::read_to_string(ws.join("a.txt")).unwrap(), "hi there");
        let _ = fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn path_traversal_is_rejected() {
        let ws = temp_ws("traversal");
        let err = run(
            "write",
            serde_json::json!({"path": "../outside.txt", "content": "x"}),
            &ws,
        )
        .await
        .unwrap_err();
        assert!(
            err.to_lowercase().contains("outside") || err.to_lowercase().contains("workspace"),
            "traversal must be rejected: {err}"
        );
        // Absolute path outside the workspace too.
        let outside = std::env::temp_dir().join("bytw_definitely_outside.txt");
        let err = run(
            "write",
            serde_json::json!({"path": outside.to_string_lossy(), "content": "x"}),
            &ws,
        )
        .await
        .unwrap_err();
        assert!(
            err.to_lowercase().contains("outside") || err.to_lowercase().contains("workspace"),
            "traversal must be rejected: {err}"
        );
        assert!(!outside.exists(), "nothing may be written outside");
        let _ = fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn grep_and_glob_find_content() {
        let ws = temp_ws("grep_glob");
        fs::write(ws.join("src.rs"), "fn find_me() {}\nlet other = 1;\n").unwrap();
        fs::create_dir_all(ws.join("sub")).unwrap();
        fs::write(ws.join("sub").join("b.rs"), "struct Thing;\n").unwrap();
        let grep = run(
            "grep",
            serde_json::json!({"pattern": "find_me", "path": "."}),
            &ws,
        )
        .await
        .unwrap();
        assert!(grep.contains("src.rs"), "{grep}");
        let glob = run("glob", serde_json::json!({"pattern": "**/*.rs"}), &ws).await.unwrap();
        assert!(glob.contains("src.rs") && glob.contains("b.rs"), "{glob}");
        let _ = fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn bash_runs_and_edit_failure_is_atomic() {
        let ws = temp_ws("bash");
        run("bash", serde_json::json!({"command": "echo ok"}), &ws).await.unwrap();
        fs::write(ws.join("e.txt"), "alpha beta").unwrap();
        let err = run(
            "edit",
            serde_json::json!({"path": "e.txt", "old_string": "missing", "new_string": "x"}),
            &ws,
        )
        .await
        .unwrap_err();
        assert!(err.contains("old_string not found"), "{err}");
        assert_eq!(fs::read_to_string(ws.join("e.txt")).unwrap(), "alpha beta");
        let _ = fs::remove_dir_all(&ws);
    }
}
