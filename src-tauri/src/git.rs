//! Thin git wrappers used by the Git panel in the UI.
//!
//! Runs the local `git` executable inside the session's working directory.

use std::process::Command;

fn run(cwd: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW — don't flash a console for each git call.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("git not available: {e}"))?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        if !s.is_empty() {
            s.push('\n');
        }
        s.push_str(err.trim_end());
        s.push('\n');
    }
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            crate::tools::truncate_chars(s.trim(), 2000)
        ));
    }
    Ok(s.trim_end().to_string())
}

pub fn is_repo(cwd: &str) -> bool {
    run(cwd, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false)
}

pub fn status(cwd: &str) -> Result<String, String> {
    let s = run(cwd, &["status", "--short", "--branch"])?;
    Ok(if s.trim().is_empty() { "(clean)".to_string() } else { s })
}

pub fn diff(cwd: &str, staged: bool) -> Result<String, String> {
    let args: &[&str] = if staged { &["diff", "--cached"] } else { &["diff"] };
    let s = run(cwd, args)?;
    Ok(if s.trim().is_empty() {
        "(no changes)".to_string()
    } else {
        crate::tools::truncate_chars(&s, 40_000)
    })
}

pub fn log(cwd: &str, limit: u32) -> Result<String, String> {
    let n = limit.clamp(1, 50).to_string();
    let s = run(cwd, &["log", "--oneline", "-n", &n])?;
    Ok(if s.trim().is_empty() {
        "(no commits yet)".to_string()
    } else {
        s
    })
}

pub fn branch(cwd: &str) -> Result<String, String> {
    run(cwd, &["branch", "--show-current"])
}

pub fn create_branch(cwd: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("branch name is empty".to_string());
    }
    run(cwd, &["switch", "-c", name])
}

pub fn commit(cwd: &str, message: &str, stage_all: bool) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("commit message is empty".to_string());
    }
    if stage_all {
        run(cwd, &["add", "-A"])?;
    }
    run(cwd, &["commit", "-m", message])
}

// ---------- Worktrees (parallel agents) ----------

/// Root directory for agent worktrees: `<cwd>/.bytwcode/worktrees/<name>`.
pub fn worktree_root(cwd: &str) -> std::path::PathBuf {
    std::path::Path::new(cwd).join(".bytwcode").join("worktrees")
}

pub fn worktree_path(cwd: &str, name: &str) -> std::path::PathBuf {
    worktree_root(cwd).join(name)
}

/// Creates a worktree + branch `bytw/<name>` from the current HEAD.
pub fn worktree_add(cwd: &str, name: &str) -> Result<String, String> {
    let dir = worktree_path(cwd, name);
    if dir.exists() {
        return Err(format!(
            "worktree '{name}' already exists at {}",
            dir.display()
        ));
    }
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create worktrees dir: {e}"))?;
    }
    let dir_s = dir.to_string_lossy().to_string();
    // Keep the nested worktrees out of the main repo's status noise.
    let gitignore = std::path::Path::new(cwd).join(".bytwcode").join(".gitignore");
    let entry = "worktrees/".to_string();
    if let Ok(existing) = std::fs::read_to_string(&gitignore) {
        if !existing.lines().any(|l| l.trim() == entry.trim()) {
            let _ = std::fs::write(&gitignore, format!("{existing}
{entry}"));
        }
    } else {
        let _ = std::fs::write(&gitignore, format!("{entry}
"));
    }
    run(cwd, &["worktree", "add", &dir_s, "-b", &format!("bytw/{name}")])
}

/// Merges `bytw/<name>` back into the current branch. Returns merge output
/// (or the conflict text so the agent can resolve it).
pub fn worktree_merge(cwd: &str, name: &str) -> Result<String, String> {
    run(cwd, &["merge", &format!("bytw/{name}"), "--no-edit", "-m", &format!("Merge worktree '{name}'")])
}

/// Removes the worktree + its branch (after a successful merge).
pub fn worktree_remove(cwd: &str, name: &str) -> Result<String, String> {
    let dir = worktree_path(cwd, name);
    let mut out = String::new();
    if dir.exists() {
        let dir_s = dir.to_string_lossy().to_string();
        out.push_str(
            &run(cwd, &["worktree", "remove", "--force", &dir_s]).unwrap_or_default(),
        );
    }
    out.push_str(
        &run(cwd, &["branch", "-D", &format!("bytw/{name}")]).unwrap_or_default(),
    );
    Ok(out)
}

/// True when the merge of `bytw/<name>` left unresolved conflicts.
pub fn merge_has_conflicts(cwd: &str) -> bool {
    !run(cwd, &["diff", "--name-only", "--diff-filter=U"])
        .unwrap_or_default()
        .trim()
        .is_empty()
}
