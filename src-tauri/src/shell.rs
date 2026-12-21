//! Shared cross-platform shell spawning.
//!
//! One place decides how a command line is turned into a child process:
//! `cmd /C` + CREATE_NO_WINDOW on Windows, `sh -c` elsewhere. Every module
//! that shells out (bash tool, jobs, hooks, MCP stdio servers) goes through
//! these helpers instead of hand-rolling its own variant.

use std::process::Command;

/// Configures a std `Command` with CREATE_NO_WINDOW on Windows (no console
/// flash for background children). Non-Windows: no-op.
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Builds a std `Command` that runs `command_line` through the platform
/// shell (`cmd /C` on Windows, `sh -c` elsewhere).
pub fn shell_command(command_line: &str) -> Command {
    #[cfg(windows)]
    {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command_line);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command_line);
        c
    }
}

/// Same as [`shell_command`] but for `tokio::process::Command` (async jobs).
pub fn tokio_shell_command(command_line: &str) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(command_line);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(command_line);
        c
    }
}

/// Builds a std `Command` for an MCP stdio server: run the executable
/// directly when it is an `.exe` image, otherwise route through the platform
/// shell (`.cmd`/`.bat` shims like npx/uvx are not executable images on
/// Windows).
pub fn mcp_command(command: &str, args: &[String]) -> Command {
    #[cfg(windows)]
    {
        if command.to_ascii_lowercase().ends_with(".exe") {
            let mut c = Command::new(command);
            c.args(args);
            c
        } else {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(command).args(args);
            c
        }
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new(command);
        c.args(args);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_command_sets_args() {
        let c = shell_command("echo hi");
        let dbg = format!("{c:?}");
        assert!(dbg.contains("echo hi"));
    }

    #[test]
    fn mcp_command_direct_exe() {
        let c = mcp_command("server.exe", &["--x".into()]);
        let dbg = format!("{c:?}");
        assert!(dbg.contains("server.exe"));
    }
}

/// tokio variant of [`no_window`].
pub fn tokio_no_window(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// tokio variant of [`mcp_command`].
pub fn tokio_mcp_command(command: &str, args: &[String]) -> tokio::process::Command {
    #[cfg(windows)]
    {
        if command.to_ascii_lowercase().ends_with(".exe") {
            let mut c = tokio::process::Command::new(command);
            c.args(args);
            c
        } else {
            let mut c = tokio::process::Command::new("cmd");
            c.arg("/C").arg(command).args(args);
            c
        }
    }
    #[cfg(not(windows))]
    {
        let mut c = tokio::process::Command::new(command);
        c.args(args);
        c
    }
}
