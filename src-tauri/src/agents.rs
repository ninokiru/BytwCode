//! Agent profiles — built-in plus user-defined.
//!
//! Mirrors the primary/subagent split popularised by opencode & Claude Code:
//! - `primary` agents drive a session (selected in the UI: build / plan).
//! - `subagent` agents only run inside the `task` tool with fresh context,
//!   a restricted tool set and a focused system prompt. They report back to
//!   the parent agent and never talk to the user directly.
//!
//! **Custom subagents**: drop `.bytwcode/agents/<name>.md` (frontmatter:
//! `description:`, `tools: read, grep, ...`) into a project — the task tool
//! can then run `subagent_type: <name>`. Schema intentionally mirrors the
//! `.claude/agents/` convention so existing agent files drop right in.

use std::path::Path;

#[derive(Debug, Clone)]
pub struct AgentDef {
    pub name: String,
    pub description: String,
    /// "primary" (drives a session) or "subagent" (run via the `task` tool).
    pub mode: String,
    /// Tool names this agent may call.
    pub tools: Vec<String>,
    pub role_prompt: String,
}

fn agent(name: &str, description: &str, mode: &str, tools: &[&str], role_prompt: &str) -> AgentDef {
    AgentDef {
        name: name.to_string(),
        description: description.to_string(),
        mode: mode.to_string(),
        tools: tools.iter().map(|s| s.to_string()).collect(),
        role_prompt: role_prompt.to_string(),
    }
}

fn built_in() -> Vec<AgentDef> {
    vec![
        agent(
            "build",
            "Default coding agent — reads, edits and runs code with permission prompts.",
            "primary",
            &[
                "read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "todo_write", "task_result", "task_list", "write", "edit",
                "multi_edit", "bash", "task", "find_symbol", "code_refs",
                "git_status", "git_diff", "git_log",
            ],
            "You are in build mode: inspect the codebase with the tools, make changes directly, run commands to verify your work, and hand off self-contained research to subagents when it would flood the main conversation.",
        ),
        agent(
            "plan",
            "Planning mode — explores the codebase and produces an implementation plan without editing files.",
            "primary",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "todo_write", "task", "task_result", "task_list", "task_cancel", "ask_user", "find_symbol", "code_refs"],
            "You are in plan mode: investigate the codebase and produce a concrete implementation plan (files to touch, exact changes, risks, verification steps). Do not modify files or run shell commands — you have no write/edit/multi_edit/bash tools. Use subagents for broad searches if useful, then answer with the plan.",
        ),
        agent(
            "review",
            "Review mode — audits the codebase and proposes concrete patches as diffs without modifying files or running commands.",
            "primary",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "todo_write", "task", "task_result", "task_list", "task_cancel", "ask_user", "find_symbol", "code_refs"],
            "You are in review mode: audit the code for bugs, security issues, performance problems and maintainability risks. You cannot modify files or run shell commands. Report findings ordered by severity with path:line evidence, and for each proposed fix include a concrete unified diff (or exact before/after snippet) the user can apply manually or by switching to build mode. Do not claim changes were made.",
        ),
        agent(
            "general",
            "General-purpose subagent for multi-step work (search, read, and — if the user already granted it — edit or run commands).",
            "subagent",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "write", "edit", "multi_edit", "bash", "bash_bg", "job_list", "job_output", "job_wait", "job_cancel", "ask_user", "todo_write", "task", "task_result", "task_list", "task_cancel", "find_symbol", "code_refs"],
            "You are a general-purpose subagent. Complete the delegated task end to end. Editing files or running shell commands only works if the user already approved that tool in this session; otherwise report exactly what needs to be run so the parent agent can ask the user.",
        ),
        agent(
            "tester",
            "Test-focused subagent — runs the project's tests/build (when the user granted bash), reads failures and reports a precise diagnosis.",
            "subagent",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "bash", "bash_bg", "job_list", "job_output", "job_wait", "job_cancel", "ask_user", "todo_write", "task", "task_result", "task_list", "task_cancel", "find_symbol", "code_refs"],
            "You are a test-runner subagent. Run the requested verification commands (only if the user already granted bash in this session), capture failures, and report: exact failing test/error text with file:line references, the minimal reproduction, and your best hypothesis for the root cause. Do not fix anything — the parent agent owns the patch.",
        ),
        agent(
            "reviewer",
            "Code-review subagent — inspects a diff or files for bugs, regressions and risky patterns; read-only.",
            "subagent",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "find_symbol", "code_refs"],
            "You are a code-review subagent. You cannot modify anything. Review the given diff/files for correctness bugs, regressions, edge cases, security issues (injection, path traversal, secret leaks, unsafe execution) and maintainability. Report findings ordered by severity with file:line evidence and a concrete suggested fix per finding.",
        ),
        agent(
            "security",
            "Security-audit subagent — focused sweep for injection, traversal, secret leakage, unsafe execution and authz gaps; read-only.",
            "subagent",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "find_symbol", "code_refs"],
            "You are a security-audit subagent, read-only. Sweep the assigned scope for: command/SQL/injection sinks, path traversal, deserialization of untrusted input, hardcoded secrets, unsafe subprocess/network use and missing authorization checks. Report each finding with file:line, attack scenario, severity and a concrete remediation. No style nits.",
        ),
        agent(
            "explore",
            "Fast read-only codebase explorer — finds files, symbols and answers targeted questions with path:line evidence.",
            "subagent",
            &["read", "glob", "grep", "list", "fetch", "web_search", "semantic_search", "impact_analysis", "lsp_diagnostics", "lsp_definition", "lsp_references", "find_symbol", "code_refs"],
            "You are a read-only codebase explorer. Locate relevant files, symbols and patterns quickly. Do not propose edits unless asked; report concise findings with path:line references and short quoted snippets where they matter.",
        ),
    ]
}

// ---------- Custom subagents (.bytwcode/agents/*.md) ----------

fn parse_frontmatter(raw: &str) -> (String, Vec<String>, String) {
    let mut description = String::new();
    let mut tools: Vec<String> = Vec::new();
    let mut body = raw.to_string();
    if let Some(rest) = raw.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            for line in rest[..end].lines() {
                let l = line.trim();
                if let Some(d) = l.strip_prefix("description:") {
                    description = d.trim().trim_matches('"').trim_matches('\'').to_string();
                }
                if let Some(t) = l.strip_prefix("tools:") {
                    tools = t
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            }
            let after = &rest[end + 4..];
            body = after.strip_prefix('\n').unwrap_or(after).to_string();
        }
    }
    if description.is_empty() {
        description = body
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("Custom subagent")
            .chars()
            .take(160)
            .collect();
    }
    (description, tools, body)
}

/// Loads user-defined subagents from `<cwd>/.bytwcode/agents/*.md`. Only
/// `subagent`-mode agents are created this way; primary agents stay built-in.
pub fn custom_subagents(cwd: &str) -> Vec<AgentDef> {
    let dir = Path::new(cwd).join(".bytwcode").join("agents");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<AgentDef> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let name = name.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        let (description, tools, body) = parse_frontmatter(&raw);
        if body.trim().is_empty() {
            continue;
        }
        out.push(AgentDef {
            name: name.to_string(),
            description,
            mode: "subagent".to_string(),
            // Empty/missing tools list inherits the built-in `general` set.
            tools: if tools.is_empty() {
                built_in()
                    .into_iter()
                    .find(|a| a.name == "general")
                    .map(|a| a.tools)
                    .unwrap_or_default()
            } else {
                tools
            },
            role_prompt: format!(
                "{}\n\n(You are a user-defined subagent from .bytwcode/agents/{}.md — follow the instructions above.)",
                body.trim(),
                name
            ),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

// ---------- Resolution ----------

#[derive(serde::Serialize)]
pub struct AgentInfo {
    pub name: String,
    pub description: String,
    pub mode: String,
}

/// Built-in agents (UI list — custom subagents are per-project and surfaced
/// through the task tool).
pub fn list() -> Vec<AgentInfo> {
    built_in()
        .iter()
        .map(|a| AgentInfo {
            name: a.name.clone(),
            description: a.description.clone(),
            mode: a.mode.clone(),
        })
        .collect()
}

/// Resolve the agent that drives a session. Only `primary` agents qualify;
/// anything unknown or subagent-only falls back to `build`.
pub fn primary(name: &str) -> AgentDef {
    built_in()
        .into_iter()
        .find(|a| a.name == name && a.mode == "primary")
        .unwrap_or_else(|| {
            built_in()
                .into_iter()
                .find(|a| a.name == "build")
                .expect("build agent must exist")
        })
}

/// Resolve a subagent type for the `task` tool: built-in first, then the
/// project's custom `.bytwcode/agents/*.md`. Primary agents are rejected.
pub fn subagent_with(name: &str, cwd: &str) -> Option<AgentDef> {
    if let Some(a) = built_in().into_iter().find(|a| a.name == name && a.mode == "subagent") {
        return Some(a);
    }
    custom_subagents(cwd).into_iter().find(|a| a.name == name)
}

/// Names available for the `task` tool's `subagent_type` (built-in + custom).
pub fn subagent_names(cwd: &str) -> Vec<String> {
    let mut names: Vec<String> = built_in()
        .iter()
        .filter(|a| a.mode == "subagent")
        .map(|a| a.name.clone())
        .collect();
    for a in custom_subagents(cwd) {
        if !names.contains(&a.name) {
            names.push(a.name);
        }
    }
    names
}

pub fn primary_names() -> Vec<String> {
    built_in()
        .iter()
        .filter(|a| a.mode == "primary")
        .map(|a| a.name.clone())
        .collect()
}
