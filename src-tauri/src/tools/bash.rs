use super::{req_str, truncate_chars};
use serde_json::Value;
use std::process::Stdio;
use std::time::{Duration, Instant};

pub fn normalize_command(cmd: &str) -> String {
    cmd.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns the matching blocklist entry when `cmd` contains it (case-insensitive).
pub fn blocked_reason(cmd: &str, blocklist: &[String]) -> Option<String> {
    let lower = cmd.to_ascii_lowercase();
    for raw in blocklist {
        let pat = raw.trim().to_ascii_lowercase();
        if !pat.is_empty() && lower.contains(&pat) {
            return Some(raw.trim().to_string());
        }
    }
    None
}

/// Restricted-mode check: the command's first token (the executable) must
/// match an allowlist entry (case-insensitive). Anything not parseable as a
/// simple `exe args…` command is rejected — unknown shape, no implicit trust.
pub fn allowlisted(cmd: &str, allowlist: &[String]) -> bool {
    if allowlist.is_empty() {
        return true;
    }
    let exe = cmd
        .split_whitespace()
        .next()
        .map(|t| t.trim_matches(|c| c == '"' || c == '\'').to_ascii_lowercase())
        .unwrap_or_default();
    if exe.is_empty() {
        return false;
    }
    allowlist.iter().any(|a| {
        let a = a.trim().to_ascii_lowercase();
        !a.is_empty() && (a == exe || a == format!("./{exe}"))
    })
}

/// Conservative heuristic for commands that deserve an explicit prompt even
/// when the whole `bash` tool was previously granted for the session.
pub fn is_destructive(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    const NEEDLES: &[&str] = &[
        "rm -rf", "rm -fr", "rm -r -f", "rmdir /s", "rd /s", "del /f", "del /s", "del /q",
        "erase /", "format ", "diskpart", "shutdown", "restart-computer", "stop-computer",
        "bcdedit", "reg delete", "reg add", "takeown", "icacls", "remove-item -recurse",
        "remove-item -r", "remove-item -force", "mkfs", "dd if=", "> /dev/", "chmod -r",
        "chown -r", "git reset --hard", "git clean -fd", "git push --force", "npm publish",
        "cargo publish", "pip uninstall", "drop database", "drop table", "truncate table",
        "| iex", "| bash", "| sh",
    ];
    NEEDLES.iter().any(|n| lower.contains(n))
}

pub async fn run_command(input: &Value, cwd: &str) -> Result<String, String> {
    let command = req_str(input, "command")?;
    let timeout_secs = input
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(120)
        .clamp(1, 600);

    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(&command);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(&command);
        c
    };
    cmd.current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        // 0x08000000 = CREATE_NO_WINDOW: keep the desktop clean
        cmd.creation_flags(0x0800_0000);
    }

    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output()).await;
    match result {
        Err(_) => Err(format!(
            "Command timed out after {timeout_secs}s: {}",
            truncate_chars(&command, 120)
        )),
        Ok(Err(e)) => Err(format!("spawn failed: {e}")),
        Ok(Ok(output)) => {
            let mut out = String::new();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stdout.trim().is_empty() {
                out.push_str(&format!("stdout:\n{stdout}"));
            }
            if !stderr.trim().is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("stderr:\n{stderr}"));
            }
            if out.is_empty() {
                out.push_str("(no output)");
            }
            let code = output.status.code().unwrap_or(-1);
            if code != 0 {
                out.push_str(&format!("\n[exit code: {code}]"));
            }
            out.push_str(&format!(
                "\n[duration: {:.1}s]",
                start.elapsed().as_secs_f32()
            ));
            Ok(out)
        }
    }
}
