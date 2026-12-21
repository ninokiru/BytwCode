use super::{opt_bool, req_str};
use serde_json::Value;
use std::path::{Path, PathBuf};

const IGNORED_DIRS: [&str; 6] = [".git", "node_modules", "target", "dist", "build", ".next"];

fn resolve(cwd: &str, p: &str) -> Result<PathBuf, String> {
    if p.trim().is_empty() {
        return Err("empty path".into());
    }
    let path = Path::new(p);
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(Path::new(cwd).join(p))
    }
}

/// Resolves symlinks / `..` for an existing or not-yet-existing path by
/// canonicalising the nearest existing ancestor and re-attaching the tail.
fn canonical_target(p: &Path) -> Result<PathBuf, String> {
    if let Ok(c) = std::fs::canonicalize(p) {
        return Ok(c);
    }
    let mut cur = p.to_path_buf();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        let Some(name) = cur.file_name().map(|n| n.to_os_string()) else {
            return Err(format!("cannot resolve path {}", p.display()));
        };
        tail.push(name);
        if !cur.pop() {
            return Err(format!("cannot resolve path {}", p.display()));
        }
        if cur.exists() {
            break;
        }
    }
    let mut base = std::fs::canonicalize(&cur)
        .map_err(|e| format!("cannot resolve {}: {e}", cur.display()))?;
    for part in tail.into_iter().rev() {
        base.push(part);
    }
    Ok(base)
}

/// Workspace roots: the primary cwd plus any extra project roots registered
/// on the session (multi-project workspace).
pub type Roots = Vec<std::path::PathBuf>;

fn roots(cwd: &str, extra: &Roots) -> Roots {
    let mut v = vec![std::path::PathBuf::from(cwd)];
    for e in extra {
        if !e.as_os_str().is_empty() && !v.contains(e) {
            v.push(e.clone());
        }
    }
    v
}

fn ensure_inside_roots(roots: &Roots, p: &Path, restrict: bool) -> Result<(), String> {
    if !restrict {
        return Ok(());
    }
    let target = canonical_target(p)?;
    let mut inside = false;
    let mut shown = String::new();
    for root in roots {
        let root_canon = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if target.starts_with(&root_canon) || target == root_canon {
            inside = true;
            break;
        }
        shown = root_canon.display().to_string();
    }
    if !inside {
        return Err(format!(
            "Path '{}' is outside the session workspaces ({}). Add the folder as a project or enable 'Allow outside workspace' in Settings.",
            p.display(),
            if shown.is_empty() { roots.first().map(|r| r.display().to_string()).unwrap_or_default() } else { shown }
        ));
    }
    Ok(())
}

fn ensure_inside(cwd: &str, p: &Path, restrict: bool) -> Result<(), String> {
    ensure_inside_roots(&vec![std::path::PathBuf::from(cwd)], p, restrict)
}

/// TOCTOU hardening: re-resolve the path (following any symlink that may have
/// been swapped in between the first check and the file operation) and verify
/// it again. Cheap; called right before results leave the tool.
fn recheck_inside(cwd: &str, extra: &Roots, p: &Path, restrict: bool) -> Result<(), String> {
    ensure_inside_roots(&roots(cwd, extra), p, restrict)?;
    if restrict {
        // Force symlink resolution of the final component too.
        let _ = canonical_target(p)?;
    }
    Ok(())
}

fn has_parent_component(p: &Path) -> bool {
    p.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

fn is_ignored(rel: &Path) -> bool {
    rel.components()
        .any(|c| IGNORED_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref()))
}

pub async fn read_file(input: &Value, cwd: &str, extra: &Roots, restrict: bool) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let p = resolve(cwd, &path)?;
    ensure_inside_roots(&roots(cwd, extra), &p, restrict)?;
    let content = tokio::fs::read(&p)
        .await
        .map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    if content.contains(&0u8) {
        return Err(format!("{} appears to be binary", p.display()));
    }
    recheck_inside(cwd, extra, &p, restrict)?;
    let content = String::from_utf8_lossy(&content);
    let total = content.lines().count();
    if total == 0 {
        return Ok("(empty file)\n".into());
    }
    // 1-based first line + max lines, so huge files can be paged instead of
    // blowing up the model's context window.
    let offset = input
        .get("offset")
        .and_then(|v| v.as_u64())
        .map(|n| n.max(1) as usize)
        .unwrap_or(1);
    let max_lines = input
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(1, 5000))
        .unwrap_or(2000);
    if offset > total {
        return Ok(format!("(offset {offset} is past the end of {}: {total} lines)\n", p.display()));
    }
    let max_bytes = 256 * 1024;
    let mut out = String::new();
    if offset > 1 {
        out.push_str(&format!("… showing {} from line {offset} of {total}\n", p.display()));
    }
    for (i, line) in content.lines().enumerate() {
        let line_no = i + 1;
        if line_no < offset {
            continue;
        }
        if line_no >= offset + max_lines {
            out.push_str(&format!(
                "… [truncated at line {} of {total}; pass offset={} to continue]\n",
                line_no - 1,
                line_no
            ));
            break;
        }
        out.push_str(&format!("{:>5}| {line}\n", line_no));
        if out.len() > max_bytes {
            out.push_str(&format!(
                "… [output truncated at line {line_no}; pass offset={} to continue]\n",
                line_no + 1
            ));
            break;
        }
    }
    Ok(out)
}

pub async fn write_file(input: &Value, cwd: &str, extra: &Roots, restrict: bool) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let content = req_str(input, "content")?;
    let p = resolve(cwd, &path)?;
    ensure_inside_roots(&roots(cwd, extra), &p, restrict)?;
    if let Some(parent) = p.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("create dirs: {e}"))?;
    }
    tokio::fs::write(&p, &content)
        .await
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    if let Err(e) = recheck_inside(cwd, extra, &p, restrict) {
        // Path may have been swapped to a symlink outside the workspace
        // between the check and the write — undo and fail loudly.
        let _ = tokio::fs::remove_file(&p).await;
        return Err(format!("write rejected (path moved outside the workspace): {e}"));
    }
    Ok(format!("Wrote {} bytes to {}", content.len(), p.display()))
}

pub async fn edit_file(input: &Value, cwd: &str, extra: &Roots, restrict: bool) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let old = req_str(input, "old_string")?;
    let new = req_str(input, "new_string")?;
    let replace_all = opt_bool(input, "replace_all");
    let p = resolve(cwd, &path)?;
    ensure_inside_roots(&roots(cwd, extra), &p, restrict)?;
    let content = tokio::fs::read_to_string(&p)
        .await
        .map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let count = content.matches(&old).count();
    if count == 0 {
        return Err("old_string not found in file. Read the file again and use its exact text.".into());
    }
    if count > 1 && !replace_all {
        return Err(format!(
            "old_string appears {count} times. Add more surrounding context to make it unique, or set replace_all=true."
        ));
    }
    let updated = if replace_all {
        content.replace(&old, &new)
    } else {
        content.replacen(&old, &new, 1)
    };
    tokio::fs::write(&p, &updated)
        .await
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    if let Err(e) = recheck_inside(cwd, extra, &p, restrict) {
        let _ = tokio::fs::write(&p, &content).await; // restore original
        return Err(format!("edit rejected (path moved outside the workspace): {e}"));
    }
    Ok(format!(
        "Edit applied to {} ({} replacement(s)).",
        p.display(),
        if replace_all { count } else { 1 }
    ))
}

/// Applies several `{path, old_string, new_string, replace_all?}` edits in one
/// call. Every edit is staged in memory first, so a single bad edit aborts
/// the whole batch without touching any file.
pub async fn multi_edit(input: &Value, cwd: &str, extra: &Roots, restrict: bool) -> Result<String, String> {
    let edits = input
        .get("edits")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "missing parameter: edits (array of {path, old_string, new_string, replace_all?})".to_string())?;
    if edits.is_empty() {
        return Err("edits is empty".into());
    }
    let mut staged: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut summary: Vec<String> = Vec::new();
    for (idx, e) in edits.iter().enumerate() {
        let path = req_str(e, "path").map_err(|m| format!("edits[{idx}]: {m}"))?;
        let old = req_str(e, "old_string").map_err(|m| format!("edits[{idx}]: {m}"))?;
        let new = req_str(e, "new_string").map_err(|m| format!("edits[{idx}]: {m}"))?;
        let replace_all = opt_bool(e, "replace_all");
        let p = resolve(cwd, &path)?;
        ensure_inside_roots(&roots(cwd, extra), &p, restrict)?;
        let key = p.to_string_lossy().to_string();
        let content = if let Some(c) = staged.get(&key) {
            c.clone()
        } else {
            tokio::fs::read_to_string(&p)
                .await
                .map_err(|err| format!("edits[{idx}]: cannot read {}: {err}", p.display()))?
        };
        let count = content.matches(&old).count();
        if count == 0 {
            return Err(format!(
                "edits[{idx}]: old_string not found in {}. Read the file again and use its exact text; nothing was written.",
                p.display()
            ));
        }
        if count > 1 && !replace_all {
            return Err(format!(
                "edits[{idx}]: old_string appears {count} times in {}. Add more surrounding context or set replace_all=true; nothing was written.",
                p.display()
            ));
        }
        let updated = if replace_all {
            content.replace(&old, &new)
        } else {
            content.replacen(&old, &new, 1)
        };
        staged.insert(key, updated);
        summary.push(format!(
            "edits[{idx}] {} ({} replacement(s))",
            p.display(),
            if replace_all { count } else { 1 }
        ));
    }
    // Commit phase — best-effort transactional: previous contents of every
    // file are kept in memory; if any write fails midway, files already
    // written are rolled back so the batch never lands half-applied.
    let mut applied: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    for (path, content) in &staged {
        if let Some(parent) = Path::new(path).parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("create dirs for {path}: {e}"))?;
        }
        let prev = tokio::fs::read(path).await.ok();
        if let Err(e) = tokio::fs::write(path, content).await {
            for (done_path, prev_bytes) in applied.iter().rev() {
                match prev_bytes {
                    Some(b) => {
                        let _ = tokio::fs::write(done_path, b).await;
                    }
                    None => {
                        let _ = tokio::fs::remove_file(done_path).await;
                    }
                }
            }
            return Err(format!(
                "cannot write {path}: {e} — batch rolled back, no file was changed"
            ));
        }
        if let Err(e) = recheck_inside(cwd, extra, Path::new(path), restrict) {
            for (done_path, prev_bytes) in applied.iter().rev() {
                match prev_bytes {
                    Some(b) => {
                        let _ = tokio::fs::write(done_path, b).await;
                    }
                    None => {
                        let _ = tokio::fs::remove_file(done_path).await;
                    }
                }
            }
            return Err(format!(
                "write rejected ({path} moved outside the workspace): {e} — batch rolled back"
            ));
        }
        applied.push((path.clone(), prev));
    }
    Ok(format!(
        "Applied {} edit(s) across {} file(s):\n{}",
        edits.len(),
        staged.len(),
        summary.join("\n")
    ))
}

/// Lists a directory (dirs first, then files) without descending into it.
pub async fn list_dir(input: &Value, cwd: &str, extra: &Roots, restrict: bool) -> Result<String, String> {
    let rel = input
        .get("path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let p = resolve(cwd, rel)?;
    ensure_inside_roots(&roots(cwd, extra), &p, restrict)?;
    let mut rd = tokio::fs::read_dir(&p)
        .await
        .map_err(|e| format!("cannot list {}: {e}", p.display()))?;
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let mut truncated = false;
    while let Some(ent) = rd
        .next_entry()
        .await
        .map_err(|e| format!("list error in {}: {e}", p.display()))?
    {
        let name = ent.file_name().to_string_lossy().to_string();
        if rel == "." && IGNORED_DIRS.contains(&name.as_str()) {
            continue;
        }
        let ft = ent
            .file_type()
            .await
            .map_err(|e| format!("stat {name}: {e}"))?;
        if ft.is_dir() {
            dirs.push(format!("{name}/"));
        } else {
            files.push(name);
        }
        if dirs.len() + files.len() >= 400 {
            truncated = true;
            break;
        }
    }
    dirs.sort();
    files.sort();
    let mut out = format!("{}\n", p.display());
    for d in &dirs {
        out.push_str(d);
        out.push('\n');
    }
    for f in &files {
        out.push_str(f);
        out.push('\n');
    }
    if dirs.is_empty() && files.is_empty() {
        out.push_str("(empty directory)\n");
    }
    if truncated {
        out.push_str("… [more entries truncated]\n");
    }
    Ok(out)
}

pub async fn glob_files(input: &Value, cwd: &str, _extra: &Roots, restrict: bool) -> Result<String, String> {
    let pattern = req_str(input, "pattern")?;
    if restrict {
        let pat_path = Path::new(&pattern);
        if pat_path.is_absolute() || has_parent_component(pat_path) {
            return Err(
                "Glob pattern must stay inside the session workspace (no absolute path or '..')."
                    .into(),
            );
        }
    }
    let base = cwd.replace('\\', "/");
    let base = base.trim_end_matches('/');
    let full = if pattern.starts_with('/') {
        pattern
    } else if base.is_empty() {
        pattern
    } else {
        format!("{base}/{pattern}")
    };
    let entries = glob::glob(&full).map_err(|e| format!("bad pattern: {e}"))?;
    let mut out: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let rel = entry
            .strip_prefix(cwd)
            .unwrap_or(&entry)
            .to_string_lossy()
            .to_string();
        if is_ignored(Path::new(&rel)) {
            continue;
        }
        out.push(rel);
        if out.len() >= 200 {
            out.push("… [more results truncated]".into());
            break;
        }
    }
    if out.is_empty() {
        return Ok("(no matches)".into());
    }
    Ok(out.join("\n"))
}

pub async fn grep_files(input: &Value, cwd: &str, _extra: &Roots, restrict: bool) -> Result<String, String> {
    let pattern = req_str(input, "pattern")?;
    let include = input.get("include").and_then(|v| v.as_str()).map(String::from);
    let re = regex::Regex::new(&pattern).map_err(|e| format!("bad regex: {e}"))?;
    let include_matcher = include.and_then(|inc| {
        // simple glob-ish: convert "*.ts" to regex
        let escaped = inc.replace('.', "\\.").replace('*', "[^/\\\\]*");
        regex::Regex::new(&format!("(^|/){escaped}$")).ok()
    });
    let mut out: Vec<String> = Vec::new();
    let max_matches = 200;
    let root = match input
        .get("path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(rel) => resolve(cwd, rel)?,
        None => PathBuf::from(cwd),
    };
    ensure_inside(cwd, &root, restrict)?;
    for entry in walkdir::WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(cwd)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string();
        if is_ignored(Path::new(&rel)) {
            continue;
        }
        if let Some(m) = &include_matcher {
            let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            if !m.is_match(&rel) && !m.is_match(&name) {
                continue;
            }
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.len() > 1024 * 1024 {
            continue;
        }
        let Ok(content) = std::fs::read(path) else { continue };
        if content.contains(&0u8) {
            continue;
        }
        let text = String::from_utf8_lossy(&content);
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                out.push(format!("{rel}:{}: {}", i + 1, line.trim_start()));
                if out.len() >= max_matches {
                    out.push("… [more matches truncated]".into());
                    return Ok(out.join("\n"));
                }
            }
        }
    }
    if out.is_empty() {
        return Ok("(no matches)".into());
    }
    Ok(out.join("\n"))
}

/// Absolute paths a mutating tool call (`write`/`edit`/`multi_edit`) will
/// touch — used for pre-change checkpoints.
pub fn touched_paths(tool: &str, input: &Value, cwd: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    match tool {
        "write" | "edit" => {
            if let Some(p) = input
                .get("path")
                .and_then(|v| v.as_str())
                .and_then(|p| resolve(cwd, p).ok())
            {
                out.push(p);
            }
        }
        "multi_edit" => {
            if let Some(arr) = input.get("edits").and_then(|v| v.as_array()) {
                for e in arr {
                    if let Some(p) = e
                        .get("path")
                        .and_then(|v| v.as_str())
                        .and_then(|p| resolve(cwd, p).ok())
                    {
                        if !out.contains(&p) {
                            out.push(p);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    out
}

const DIFF_MAX_LINES: usize = 400;

fn push_diff_lines(out: &mut String, sign: char, text: &str, budget: &mut usize) {
    for line in text.lines() {
        if *budget == 0 {
            out.push_str("… diff truncated\n");
            return;
        }
        *budget -= 1;
        out.push(sign);
        out.push_str(line);
        out.push('\n');
    }
}

/// Simple line diff: common prefix/suffix trimmed, changed middle emitted as
/// `-`/`+` blocks with two lines of context. Capped for the permission modal.
fn diff_lines(label: &str, before: &str, after: &str) -> String {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let mut pre = 0usize;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0usize;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let mut out = String::new();
    out.push_str(&format!("--- {label}\n+++ {label}\n"));
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        pre + 1,
        a.len() - pre - suf,
        pre + 1,
        b.len() - pre - suf
    ));
    let ctx = 2usize;
    let ctx_start = pre.saturating_sub(ctx);
    for l in &a[ctx_start..pre] {
        out.push(' ');
        out.push_str(l);
        out.push('\n');
    }
    let mut budget = DIFF_MAX_LINES;
    push_diff_lines(&mut out, '-', &a[pre..a.len() - suf].join("\n"), &mut budget);
    push_diff_lines(&mut out, '+', &b[pre..b.len() - suf].join("\n"), &mut budget);
    let after_ctx_end = (a.len() - suf + ctx).min(a.len());
    for l in &a[a.len() - suf..after_ctx_end] {
        out.push(' ');
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Human-readable preview of what a write/edit/multi_edit would change —
/// shown in the permission dialog before the user approves.
pub fn preview_diff(tool: &str, input: &Value, cwd: &str) -> Option<String> {
    match tool {
        "write" => {
            let path = input.get("path").and_then(|v| v.as_str())?;
            let content = input.get("content").and_then(|v| v.as_str())?;
            let p = resolve(cwd, path).ok()?;
            let before = std::fs::read_to_string(&p).unwrap_or_default();
            let diff = if before.is_empty() {
                format!(
                    "--- {path} (new file)\n+++ {path}\n{}",
                    content
                        .lines()
                        .take(DIFF_MAX_LINES)
                        .map(|l| format!("+{l}\n"))
                        .collect::<String>()
                )
            } else {
                diff_lines(path, &before, content)
            };
            Some(crate::tools::truncate_chars(&diff, 12_000))
        }
        "edit" => {
            let path = input.get("path").and_then(|v| v.as_str())?;
            let old = input.get("old_string").and_then(|v| v.as_str())?;
            let new = input.get("new_string").and_then(|v| v.as_str())?;
            let replace_all = input.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
            let p = resolve(cwd, path).ok()?;
            let before = std::fs::read_to_string(&p).unwrap_or_default();
            if before.contains(old) {
                let after = if replace_all {
                    before.replace(old, new)
                } else {
                    before.replacen(old, new, 1)
                };
                Some(crate::tools::truncate_chars(&diff_lines(path, &before, &after), 12_000))
            } else {
                let mut s = format!("--- {path}\n@@ old_string not found in file @@\n");
                s.push_str(&format!(
                    "-{}\n+{}\n",
                    crate::tools::truncate_chars(old, 500),
                    crate::tools::truncate_chars(new, 500)
                ));
                Some(s)
            }
        }
        "multi_edit" => {
            let arr = input.get("edits").and_then(|v| v.as_array())?;
            let mut out = String::new();
            let mut budget = DIFF_MAX_LINES;
            for (i, e) in arr.iter().enumerate() {
                let path = e.get("path").and_then(|v| v.as_str()).unwrap_or("?");
                let old = e.get("old_string").and_then(|v| v.as_str()).unwrap_or("");
                let new = e.get("new_string").and_then(|v| v.as_str()).unwrap_or("");
                out.push_str(&format!("--- {path} (edit {})\n@@ - @@\n", i + 1));
                push_diff_lines(&mut out, '-', old, &mut budget);
                push_diff_lines(&mut out, '+', new, &mut budget);
                if budget == 0 {
                    break;
                }
            }
            Some(crate::tools::truncate_chars(&out, 12_000))
        }
        _ => None,
    }
}
