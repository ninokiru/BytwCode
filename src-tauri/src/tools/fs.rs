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

fn is_ignored(rel: &Path) -> bool {
    rel.components()
        .any(|c| IGNORED_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref()))
}

pub async fn read_file(input: &Value, cwd: &str) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let p = resolve(cwd, &path)?;
    let content = tokio::fs::read(&p)
        .await
        .map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    if content.contains(&0u8) {
        return Err(format!("{} appears to be binary", p.display()));
    }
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

pub async fn write_file(input: &Value, cwd: &str) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let content = req_str(input, "content")?;
    let p = resolve(cwd, &path)?;
    if let Some(parent) = p.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("create dirs: {e}"))?;
    }
    tokio::fs::write(&p, &content)
        .await
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    Ok(format!("Wrote {} bytes to {}", content.len(), p.display()))
}

pub async fn edit_file(input: &Value, cwd: &str) -> Result<String, String> {
    let path = req_str(input, "path")?;
    let old = req_str(input, "old_string")?;
    let new = req_str(input, "new_string")?;
    let replace_all = opt_bool(input, "replace_all");
    let p = resolve(cwd, &path)?;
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
    Ok(format!(
        "Edit applied to {} ({} replacement(s)).",
        p.display(),
        if replace_all { count } else { 1 }
    ))
}

/// Applies several `{path, old_string, new_string, replace_all?}` edits in one
/// call. Every edit is staged in memory first, so a single bad edit aborts
/// the whole batch without touching any file.
pub async fn multi_edit(input: &Value, cwd: &str) -> Result<String, String> {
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
    for (path, content) in &staged {
        if let Some(parent) = Path::new(path).parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| format!("create dirs for {path}: {e}"))?;
        }
        tokio::fs::write(path, content)
            .await
            .map_err(|e| format!("cannot write {path}: {e}"))?;
    }
    Ok(format!(
        "Applied {} edit(s) across {} file(s):\n{}",
        edits.len(),
        staged.len(),
        summary.join("\n")
    ))
}

/// Lists a directory (dirs first, then files) without descending into it.
pub async fn list_dir(input: &Value, cwd: &str) -> Result<String, String> {
    let rel = input
        .get("path")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(".");
    let p = resolve(cwd, rel)?;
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

pub async fn glob_files(input: &Value, cwd: &str) -> Result<String, String> {
    let pattern = req_str(input, "pattern")?;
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

pub async fn grep_files(input: &Value, cwd: &str) -> Result<String, String> {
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
