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

/// Restricted-mode check: rejects shell chaining, subshells, redirections,
/// and line breaks before matching the leading executable against `allowlist`.
/// Note: this is a command filter, not a full OS-level sandbox.
pub fn allowlisted(cmd: &str, allowlist: &[String]) -> bool {
    if allowlist.is_empty() {
        return true;
    }
    const FORBIDDEN: &[&str] = &[
        "&&", "||", ";", "|", "`", "$(", "${", ">", "<", "&", "\n", "\r", "%",
    ];
    if FORBIDDEN.iter().any(|tok| cmd.contains(tok)) {
        return false;
    }
    let exe = cmd
        .split_whitespace()
        .next()
        .map(|t| t.trim_matches(|c| c == '"' || c == '\'').to_ascii_lowercase())
        .unwrap_or_default();
    if exe.is_empty() {
        return false;
    }
    // Reject shell interpreters in restricted mode unless explicitly removed from chaining.
    if matches!(exe.as_str(), "cmd" | "cmd.exe" | "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe" | "sh" | "bash") {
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

pub async fn run_command(input: &Value, cwd: &str, sandbox_mode: &str) -> Result<String, String> {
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

    // Sandbox: whitelisted environment (never leak user env secrets) and a
    // Job Object that reaps the whole process tree on app exit.
    if sandbox_mode != "off" {
        let env = sandbox_env(sandbox_mode);
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        {
            let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
            if let Err(e) = attach_job_object(&mut child) {
                eprintln!("[sandbox] job object attach failed: {e}");
            }
            let start = Instant::now();
            let result = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await;
            return finish_output(result, timeout_secs, &command, start);
        }
    }

    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output()).await;
    finish_output(result, timeout_secs, &command, start)
}

fn finish_output(
    result: Result<std::io::Result<std::process::Output>, tokio::time::error::Elapsed>,
    timeout_secs: u64,
    command: &str,
    start: Instant,
) -> Result<String, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_blocks_chaining_and_shells() {
        let list = vec!["git".to_string(), "npm".to_string(), "cmd".to_string()];
        assert!(allowlisted("git status", &list));
        assert!(allowlisted("npm test", &list));
        assert!(!allowlisted("git status && rm -rf /", &list));
        assert!(!allowlisted("npm test; whoami", &list));
        assert!(!allowlisted("git log | cat", &list));
        assert!(!allowlisted("git status > out.txt", &list));
        assert!(!allowlisted("cmd /c dir", &list));
        assert!(!allowlisted("powershell -c ls", &list));
        assert!(!allowlisted("python script.py", &list));
    }

    #[test]
    fn allowlist_empty_allows_all() {
        assert!(allowlisted("echo hello && ls", &[]));
    }
}

}
// ---------- Sandbox layer (Codex-style: sandbox mode ≠ approval policy) ----------
//
// `sandbox_mode` on Settings:
// - "off":       current behavior (permission gate + blocklist/allowlist only)
// - "workspace": network commands require an explicit `bash:network` grant,
//                file-write redirections outside the workspace are refused,
//                the child gets a whitelisted environment and runs inside a
//                Windows Job Object (kill-on-close kills the whole tree)
// - "strict":    everything above, plus ALL network access is refused

pub const SANDBOX_MODES: &[&str] = &["off", "workspace", "strict"];

pub fn sandbox_mode_or_default(mode: &str) -> &'static str {
    match mode {
        "off" => "off",
        "strict" => "strict",
        _ => "workspace",
    }
}

const NET_EXES: &[&str] = &[
    "curl", "wget", "ssh", "scp", "sftp", "ftp", "telnet", "nc", "ncat", "netcat",
    "invoke-webrequest", "invoke-restmethod", "iwr", "irm", "start-bitstransfer",
    "certutil", "bitsadmin", "git", "npm", "pnpm", "yarn", "pip", "pip3", "uv",
    "cargo", "dotnet", "gem", "composer", "conda",
];

const NET_SUBCOMMAND_BLOCK: &[&str] = &[
    // only these subcommands prove network intent for the multi-purpose exes
    "push", "pull", "fetch", "clone", "install", "add", "update", "upgrade",
    "publish", "download", "upload", "sync", "login", "request", "post",
];

/// True when the command intends network access (curl/wget/ssh directly, or
/// a package manager's install/push/pull-style subcommand).
pub fn uses_network(cmd: &str) -> bool {
    let mut parts = cmd.split_whitespace().map(|p| {
        p.trim_matches(|c| c == '"' || c == '\'')
            .to_ascii_lowercase()
    });
    let Some(exe) = parts.next() else { return false };
    let exe = exe.rsplit(['/', '\\']).next().unwrap_or(&exe);
    let exe = exe.strip_suffix(".exe").unwrap_or(exe);
    if !NET_EXES.contains(&exe) {
        return false;
    }
    match exe {
        "git" => parts
            .find(|p| !p.starts_with('-'))
            .is_some_and(|sub| NET_SUBCOMMAND_BLOCK.contains(&sub.as_str())),
        "npm" | "pnpm" | "yarn" | "pip" | "pip3" | "uv" | "cargo" | "dotnet" | "gem"
        | "composer" | "conda" => parts
            .find(|p| !p.starts_with('-'))
            .is_some_and(|sub| NET_SUBCOMMAND_BLOCK.contains(&sub.as_str())),
        _ => true,
    }
}

/// Extracts redirect write targets (`>`, `>>`, `tee`) from the command.
pub fn redirect_targets(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let tokens: Vec<&str> = cmd.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if t == ">" || t == ">>" {
            if let Some(target) = tokens.get(i + 1) {
                out.push(target.trim_matches('"').to_string());
            }
            i += 2;
            continue;
        }
        // `cmd >file` / `2>file` glued forms
        if let Some(pos) = t.find('>') {
            let target = &t[pos + (if t.as_bytes().get(pos + 1) == Some(&b'>') { 2 } else { 1 })..];
            if !target.is_empty() {
                out.push(target.trim_matches('"').to_string());
            }
        }
        if t == "tee" {
            for arg in tokens.iter().skip(i + 1) {
                if !arg.starts_with('-') {
                    out.push(arg.trim_matches('"').to_string());
                }
            }
        }
        i += 1;
    }
    out
}

/// True when a redirection target points outside `cwd` (absolute path, or `..`
/// escape). Relative targets are treated as workspace-relative (safe).
pub fn redirect_escapes_workspace(cmd: &str, cwd: &str) -> bool {
    redirect_targets(cmd).iter().any(|t| {
        let p = std::path::Path::new(t);
        if p.is_absolute() {
            let cwd_abs = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into());
            let canon = |q: &std::path::Path| {
                if q.exists() {
                    std::fs::canonicalize(q).unwrap_or_else(|_| q.to_path_buf())
                } else {
                    // nearest existing ancestor + tail
                    let mut cur = q.to_path_buf();
                    let mut tail: Vec<std::ffi::OsString> = Vec::new();
                    while cur.pop() {
                        if cur.exists() {
                            let base = std::fs::canonicalize(&cur).unwrap_or(cur.clone());
                            let mut b = base;
                            for part in tail.into_iter().rev() {
                                b.push(part);
                            }
                            return b;
                        }
                        tail.push(cur.file_name().unwrap_or_default().to_os_string());
                    }
                    q.to_path_buf()
                }
            };
            let t_abs = canon(p);
            !(t_abs.starts_with(&cwd_abs) || t_abs == cwd_abs)
        } else {
            t.split(['/', '\\']).any(|c| c == "..")
        }
    })
}

/// Whitelisted environment for sandboxed children: PATH + system essentials.
/// Prevents leaking user env (API keys in env vars, proxies, tokens).
pub fn sandbox_env(mode: &str) -> Vec<(String, String)> {
    let allow = [
        "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "HOMEDRIVE",
        "HOMEPATH", "LOCALAPPDATA", "PROGRAMFILES", "PROGRAMDATA", "APPDATA", "TEMP", "TMP",
        "USERPROFILE", "USERNAME", "COMPUTERNAME", "OS", "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS", "LANG", "TERM", "CARGO_HOME", "RUSTUP_HOME", "JAVA_HOME",
    ];
    let mut out = Vec::new();
    for (k, v) in std::env::vars() {
        if allow.iter().any(|a| a.eq_ignore_ascii_case(&k)) {
            out.push((k, v));
        }
    }
    out.push(("BYTW_SANDBOX".into(), mode.into()));
    out
}

/// Attaches the child process to a fresh Windows Job Object with
/// KILL_ON_JOB_CLOSE: cancelling the app/timeout kills the entire process
/// tree, and nested children cannot escape the job.
#[cfg(windows)]
pub fn attach_job_object(child: &mut tokio::process::Child) -> Result<(), String> {
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let handle = child.raw_handle().ok_or("no child handle")?;
        let job = CreateJobObjectW(None, None).map_err(|e| format!("job create: {e}"))?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .map_err(|e| format!("job set info: {e}"))?;
        AssignProcessToJobObject(job, windows::Win32::Foundation::HANDLE(handle))
            .map_err(|e| format!("job assign: {e}"))?;
        // Intentionally leak the job handle: it holds the job open so the
        // running child survives; when the app exits the handle closes and
        // KILL_ON_JOB_CLOSE reaps the whole (possibly orphaned) tree.
        std::mem::forget(job);
        Ok(())
    }
}

