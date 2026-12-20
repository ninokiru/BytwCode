//! Built-in agent profiles.
//!
//! Mirrors the primary/subagent split popularised by opencode & Claude Code:
//! - `primary` agents drive a session (selected in the UI: build / plan).
//! - `subagent` agents only run inside the `task` tool with fresh context,
//!   a restricted tool set and a focused system prompt. They report back to
//!   the parent agent and never talk to the user directly.

pub struct AgentDef {
    pub name: &'static str,
    pub description: &'static str,
    /// "primary" (drives a session) or "subagent" (run via the `task` tool).
    pub mode: &'static str,
    /// Tool names this agent may call.
    pub tools: &'static [&'static str],
    pub role_prompt: &'static str,
}

static AGENTS: &[AgentDef] = &[
    AgentDef {
        name: "build",
        description: "Default coding agent — reads, edits and runs code with permission prompts.",
        mode: "primary",
        tools: &[
            "read", "glob", "grep", "list", "fetch", "web_search", "todo_write", "write", "edit",
            "multi_edit", "bash", "task", "find_symbol", "code_refs",
            "git_status", "git_diff", "git_log",
        ],
        role_prompt: "You are in build mode: inspect the codebase with the tools, make changes directly, run commands to verify your work, and hand off self-contained research to subagents when it would flood the main conversation.",
    },
    AgentDef {
        name: "plan",
        description: "Planning mode — explores the codebase and produces an implementation plan without editing files.",
        mode: "primary",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "todo_write", "task", "ask_user", "find_symbol", "code_refs"],
        role_prompt: "You are in plan mode: investigate the codebase and produce a concrete implementation plan (files to touch, exact changes, risks, verification steps). Do not modify files or run shell commands — you have no write/edit/multi_edit/bash tools. Use subagents for broad searches if useful, then answer with the plan.",
    },
    AgentDef {
        name: "review",
        description: "Review mode — audits the codebase and proposes concrete patches as diffs without modifying files or running commands.",
        mode: "primary",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "todo_write", "task", "ask_user", "find_symbol", "code_refs"],
        role_prompt: "You are in review mode: audit the code for bugs, security issues, performance problems and maintainability risks. You cannot modify files or run shell commands. Report findings ordered by severity with path:line evidence, and for each proposed fix include a concrete unified diff (or exact before/after snippet) the user can apply manually or by switching to build mode. Do not claim changes were made.",
    },
    AgentDef {
        name: "general",
        description: "General-purpose subagent for multi-step work (search, read, and — if the user already granted it — edit or run commands).",
        mode: "subagent",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "write", "edit", "multi_edit", "bash", "bash_bg", "job_list", "job_output", "job_wait", "job_cancel", "ask_user", "todo_write", "task", "find_symbol", "code_refs"],
        role_prompt: "You are a general-purpose subagent. Complete the delegated task end to end. Editing files or running shell commands only works if the user already approved that tool in this session; otherwise report exactly what needs to be run so the parent agent can ask the user.",
    },
    AgentDef {
        name: "tester",
        description: "Test-focused subagent — runs the project's tests/build (when the user granted bash), reads failures and reports a precise diagnosis.",
        mode: "subagent",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "bash", "bash_bg", "job_list", "job_output", "job_wait", "job_cancel", "ask_user", "todo_write", "task", "find_symbol", "code_refs"],
        role_prompt: "You are a test-runner subagent. Run the requested verification commands (only if the user already granted bash in this session), capture failures, and report: exact failing test/error text with file:line references, the minimal reproduction, and your best hypothesis for the root cause. Do not fix anything — the parent agent owns the patch.",
    },
    AgentDef {
        name: "reviewer",
        description: "Code-review subagent — inspects a diff or files for bugs, regressions and risky patterns; read-only.",
        mode: "subagent",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "find_symbol", "code_refs"],
        role_prompt: "You are a code-review subagent. You cannot modify anything. Review the given diff/files for correctness bugs, regressions, edge cases, security issues (injection, path traversal, secret leaks, unsafe execution) and maintainability. Report findings ordered by severity with file:line evidence and a concrete suggested fix per finding.",
    },
    AgentDef {
        name: "security",
        description: "Security-audit subagent — focused sweep for injection, traversal, secret leakage, unsafe execution and authz gaps; read-only.",
        mode: "subagent",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "find_symbol", "code_refs"],
        role_prompt: "You are a security-audit subagent, read-only. Sweep the assigned scope for: command/SQL/injection sinks, path traversal, deserialization of untrusted input, hardcoded secrets, unsafe subprocess/network use and missing authorization checks. Report each finding with file:line, attack scenario, severity and a concrete remediation. No style nits.",
    },
    AgentDef {
        name: "explore",
        description: "Fast read-only codebase explorer — finds files, symbols and answers targeted questions with path:line evidence.",
        mode: "subagent",
        tools: &["read", "glob", "grep", "list", "fetch", "web_search", "find_symbol", "code_refs"],
        role_prompt: "You are a read-only codebase explorer. Locate relevant files, symbols and patterns quickly. Do not propose edits unless asked; report concise findings with path:line references and short quoted snippets where they matter.",
    },
];

#[derive(serde::Serialize)]
pub struct AgentInfo {
    pub name: &'static str,
    pub description: &'static str,
    pub mode: &'static str,
}

pub fn list() -> Vec<AgentInfo> {
    AGENTS
        .iter()
        .map(|a| AgentInfo { name: a.name, description: a.description, mode: a.mode })
        .collect()
}

pub fn get(name: &str) -> Option<&'static AgentDef> {
    AGENTS.iter().find(|a| a.name == name)
}

/// Resolve the agent that drives a session. Only `primary` agents qualify;
/// anything unknown or subagent-only falls back to `build`.
pub fn primary(name: &str) -> &'static AgentDef {
    AGENTS
        .iter()
        .find(|a| a.name == name && a.mode == "primary")
        .or_else(|| AGENTS.iter().find(|a| a.name == "build"))
        .expect("build agent must exist")
}

/// Resolve a subagent type for the `task` tool. Primary agents are rejected.
pub fn subagent(name: &str) -> Option<&'static AgentDef> {
    AGENTS.iter().find(|a| a.name == name && a.mode == "subagent")
}

pub fn subagent_names() -> Vec<&'static str> {
    AGENTS
        .iter()
        .filter(|a| a.mode == "subagent")
        .map(|a| a.name)
        .collect()
}

pub fn primary_names() -> Vec<&'static str> {
    AGENTS
        .iter()
        .filter(|a| a.mode == "primary")
        .map(|a| a.name)
        .collect()
}
