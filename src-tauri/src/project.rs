//! Project-level configuration read from the working directory:
//!
//! - **Rules** — `AGENTS.md`, `.bytwcode/rules.md` and the `rules` field of
//!   `.bytwcode/config.json` are appended to the system prompt.
//! - **Check command** — `check_command` in `.bytwcode/config.json` tells the
//!   agent how to verify edits (and powers the `/check` slash command).
//! - **Slash commands** — `.bytwcode/commands/<name>.md` templates, exposed as
//!   `/<name> [arguments]` (`$ARGUMENTS` is replaced by the text after the
//!   command name).

use serde::Serialize;
use std::io::Read;
use std::process::Stdio;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    /// "builtin" or "project"
    pub source: String,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
struct ProjectConfig {
    #[serde(default)]
    rules: String,
    #[serde(default)]
    check_command: String,
    /// Verification profile: "quick" | "standard" | "full" | "custom".
    /// "custom" uses `verification_commands` below; other profiles slice the
    /// auto-detected command list.
    #[serde(default)]
    verification_profile: String,
    /// Explicit verification commands (used when profile = "custom", or as the
    /// whole pipeline when set and profile is empty).
    #[serde(default)]
    verification_commands: Vec<String>,
    /// Pre-tool hook: runs before EVERY tool call; a non-zero exit BLOCKS the
    /// tool (stdout becomes the refusal reason). Env: BYTW_TOOL, BYTW_SESSION.
    #[serde(default)]
    pre_tool_command: String,
    /// Post-tool hook: runs after EVERY tool call; stdout is appended to the
    /// tool result as a note. Env: BYTW_TOOL, BYTW_TOOL_STATUS, BYTW_SESSION.
    #[serde(default)]
    post_tool_command: String,
    /// Language servers for the LSP tools, keyed by language id
    /// ("rust", "typescript", "python", …). See src-tauri/src/lsp.rs.
    #[serde(default)]
    lsp_servers: std::collections::HashMap<String, crate::lsp::LspServerCfg>,
}

/// LSP server configs for a project (empty map = LSP tools unavailable).
pub fn lsp_servers_for(cwd: &str) -> std::collections::HashMap<String, crate::lsp::LspServerCfg> {
    config(cwd).lsp_servers
}

/// A tool hook executed in the project root (best-effort, 10s timeout).
/// Returns Some(hook output) when it produced one.
pub fn run_tool_hook(cwd: &str, kind: &str, tool: &str, status: &str) -> Option<String> {
    let cfg = config(cwd);
    let cmd = match kind {
        "pre" => cfg.pre_tool_command.trim(),
        "post" => cfg.post_tool_command.trim(),
        _ => "",
    };
    if cmd.is_empty() {
        return None;
    }
    #[cfg(windows)]
    let mut command = {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(cmd);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        c
    };
    command.current_dir(cwd);
    command.env("BYTW_TOOL", tool);
    command.env("BYTW_TOOL_STATUS", status);
    command.env("BYTW_SESSION", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    // Real 10s timeout: a hung hook must never stall the agent loop.
    let Ok(mut child) = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return None;
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Some("HOOK_TIMEOUT: hook did not finish within 10s".to_string());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => return None,
        }
    };
    let Some(status) = status else { return None };
    let mut text = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut text);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut text);
    }
    let _ = status;
    if kind == "pre" && !status.success() {
        // Pre-tool deny: signal via sentinel the caller turns into an error.
        return Some(format!("HOOK_DENY: {}", text.trim()));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(crate::tools::truncate_chars(trimmed, 2_000))
    }
}

fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn config(cwd: &str) -> ProjectConfig {
    let p = Path::new(cwd).join(".bytwcode").join("config.json");
    read_text(&p)
        .and_then(|s| serde_json::from_str::<ProjectConfig>(&s).ok())
        .unwrap_or_default()
}

/// Combined project rules (capped so a huge file cannot crowd out context).
pub fn rules_for(cwd: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let cfg = config(cwd);
    if !cfg.rules.trim().is_empty() {
        parts.push(cfg.rules.trim().to_string());
    }
    for (label, rel) in [
        ("AGENTS.md", "AGENTS.md"),
        (".bytwcode/rules.md", ".bytwcode/rules.md"),
        (".bytwcode/memory.md", ".bytwcode/memory.md"),
    ] {
        if let Some(text) = read_text(&Path::new(cwd).join(rel)) {
            let text = text.trim();
            if !text.is_empty() {
                parts.push(format!("<!-- {label} -->\n{text}"));
            }
        }
    }
    if !parts.is_empty() {
        parts.push(String::new());
    }
    // Memory provenance schema — appended whenever the memory file exists or
    // the agent can edit files, so entries stay classified and sourced.
    if parts.iter().any(|p| p.contains(".bytwcode/memory.md")) {
        parts.push(MEMORY_SCHEMA.trim().to_string());
    }
    // NOTE: skills are advertised ONCE, in with_project_rules() via
    // skills_prompt() — duplicating the index here would burn tokens.
    let joined = parts.join("\n\n");
    let max = 16_000usize;
    if joined.chars().count() <= max {
        joined
    } else {
        let cut: String = joined.chars().take(max).collect();
        format!("{cut}\n… [rules truncated]")
    }
}

/// Provenance schema for `.bytwcode/memory.md` — injected into the system
/// prompt so entries are classifiable, dated and attributable instead of a
/// free-form dump. The file is loaded verbatim as rules (see `with_rules`);
/// this block tells the agent HOW to append.
const MEMORY_SCHEMA: &str = "\n\n## Project memory (.bytwcode/memory.md)\n\nDurable project knowledge lives there. Append with the edit tool, one bullet per fact, ALWAYS in this schema:\n\n`- [fact|decision|build|known-issue|preference] YYYY-MM-DD — <content> (source: <what proved it>)`\n\n- `fact` — structure/dependency truth (\"tests live in src-tauri/tests\")\n- `decision` — an architecture choice and its why (\"SQLite for sessions — no server dep\")\n- `build` — build/verify commands and their quirks\n- `known-issue` — a bug/pitfall already hit, with the workaround\n- `preference` — explicit user preference (UI, style, workflow)\n\nRules: source is mandatory (command output, commit, user statement); never store secrets, tokens or personal data; correct a wrong entry by replacing it — do not stack contradictions; if unsure, ask the user instead of writing.";

/// The project's verification command, if configured.
pub fn check_command(cwd: &str) -> Option<String> {
    let cfg = config(cwd);
    let cmd = cfg.check_command.trim().to_string();
    if cmd.is_empty() { None } else { Some(cmd) }
}

/// Auto-detects verification commands from project markers (only uses scripts
/// that exist; the agent still needs permission/trust to actually run them).
fn detect_verification(cwd: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let p = Path::new(cwd);
    if p.join("Cargo.toml").exists() {
        out.push("cargo fmt --check".into());
        out.push("cargo clippy --quiet".into());
        out.push("cargo test --quiet".into());
    }
    if let Some(raw) = read_text(&p.join("package.json")) {
        let has = |k: &str| raw.contains(&format!("\"{k}\""));
        if has("lint") {
            out.push("npm run lint".into());
        }
        if has("typecheck") || has("type-check") {
            out.push("npm run typecheck".into());
        }
        if has("test") {
            out.push("npm test".into());
        }
    }
    if p.join("pyproject.toml").exists() || p.join("setup.py").exists() {
        out.push("ruff check .".into());
        out.push("pytest -q".into());
    }
    if p.join("go.mod").exists() {
        out.push("go vet ./...".into());
        out.push("go test ./...".into());
    }
    out
}

/// The verification pipeline for a project, in order:
/// 1. `verification_commands` (custom list), or
/// 2. auto-detected commands sliced by `verification_profile`
///    (quick = lint only, standard = +typecheck/test, full = everything), or
/// 3. the legacy single `check_command`.
pub fn verification_steps(cwd: &str) -> Vec<String> {
    let cfg = config(cwd);
    if !cfg.verification_commands.is_empty() {
        return cfg
            .verification_commands
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    let detected = detect_verification(cwd);
    match cfg.verification_profile.as_str() {
        "quick" => detected.into_iter().take(1).collect(),
        "standard" => detected.into_iter().take(3).collect(),
        "full" => detected,
        "" => match check_command(cwd) {
            Some(cmd) => vec![cmd],
            None => Vec::new(),
        },
        _ => detected,
    }
}

fn parse_command_file(raw: &str) -> (String, String) {
    let mut desc = String::new();
    let mut body = raw;
    if let Some(rest) = raw.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let fm = &rest[..end];
            for line in fm.lines() {
                let l = line.trim();
                if let Some(d) = l.strip_prefix("description:") {
                    desc = d.trim().trim_matches('"').trim_matches('\'').to_string();
                }
            }
            let after = &rest[end + 4..];
            body = after.strip_prefix('\n').unwrap_or(after);
        }
    }
    if desc.is_empty() {
        desc = body
            .lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .to_string();
    }
    (desc, body.to_string())
}

fn project_command_files(cwd: &str) -> Vec<(String, String, String)> {
    command_files(cwd, "commands")
}

/// Skill files: `.bytwcode/skills/<name>.md` — reusable playbooks the model
/// can read and follow when a task matches, and the user can invoke via
/// `/name`.
pub fn skill_files(cwd: &str) -> Vec<(String, String, String)> {
    let mut out = command_files(cwd, "skills");
    // Also accept the <name>/SKILL.md directory convention.
    let dir = Path::new(cwd).join(".bytwcode").join("skills");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let Some(raw) = read_text(&path.join("SKILL.md")) else { continue };
            let (desc, body) = parse_command_file(&raw);
            if !out.iter().any(|(n, _, _)| n == name) {
                out.push((name.to_string(), desc, body));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn command_files(cwd: &str, sub: &str) -> Vec<(String, String, String)> {
    let dir = Path::new(cwd).join(".bytwcode").join(sub);
    let mut out: Vec<(String, String, String)> = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let Some(raw) = read_text(&path) else { continue };
        let (desc, body) = parse_command_file(&raw);
        out.push((name.to_string(), desc, body));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Built-in slash commands (always available).
pub fn builtin_commands() -> Vec<SlashCommand> {
    vec![
        SlashCommand {
            name: "compact".into(),
            description: "Summarise older turns to free context".into(),
            source: "builtin".into(),
        },
        SlashCommand {
            name: "check".into(),
            description: "Run the project check command".into(),
            source: "builtin".into(),
        },
    ]
}

/// Slash commands visible in the UI for a project.
pub fn list_commands(cwd: &str) -> Vec<SlashCommand> {
    let mut out = builtin_commands();
    for (name, desc, _) in project_command_files(cwd) {
        out.push(SlashCommand {
            name,
            description: desc,
            source: "project".into(),
        });
    }
    for (name, desc, _) in skill_files(cwd) {
        out.push(SlashCommand {
            name,
            description: desc,
            source: "skill".into(),
        });
    }
    out
}

/// Expands `/name args` into the command's prompt text. Returns `None` when
/// the text is not a known slash command (the message is then sent verbatim).
/// `/compact` is handled by the frontend and intentionally not expanded here.
pub fn expand(cwd: &str, text: &str) -> Option<String> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut iter = rest.splitn(2, |c: char| c.is_whitespace());
    let name = iter.next().unwrap_or("").trim();
    let args = iter.next().unwrap_or("").trim();
    if name.is_empty() {
        return None;
    }
    match name {
        "compact" => None,
        "check" => Some(match check_command(cwd) {
            Some(cmd) => format!(
                "Run the project check command with bash and fix any failures it reports:\n\n```\n{cmd}\n```"
            ),
            None => "No check_command is configured. Add one to .bytwcode/config.json as `check_command` (a shell command that verifies the project).".to_string(),
        }),
        _ => {
            let files = project_command_files(cwd);
            let found = files.into_iter().find(|(n, _, _)| n == name);
            if let Some((_, _, body)) = found {
                return Some(body.replace("$ARGUMENTS", args));
            }
            let skills = skill_files(cwd);
            let skill = skills.into_iter().find(|(n, _, _)| n == name)?;
            Some(format!(
                "{}

(Invoke the project skill /{}: follow its instructions carefully{}.)",
                skill.2.replace("$ARGUMENTS", args),
                name,
                if args.is_empty() { String::new() } else { format!(", with these user arguments: {args}") }
            ))
        }
    }
}

/// System-prompt section describing available project skills. The model is
/// told the file path so it can read the full skill when a task matches.
pub fn skills_prompt(cwd: &str) -> String {
    let skills = skill_files(cwd);
    if skills.is_empty() {
        return String::new();
    }
    let mut out = String::from("

Project skills (playbooks in .bytwcode/skills/):
");
    for (name, desc, _) in &skills {
        out.push_str(&format!("- /{name}: {desc}
"));
    }
    out.push_str(
        "When the user invokes a skill (or a task clearly matches one), read .bytwcode/skills/<name>.md with the read tool and follow it. The user can also expand /<name> themselves, in which case its content arrives as a message.",
    );
    out
}
