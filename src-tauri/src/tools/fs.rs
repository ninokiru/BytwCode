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
    let mut out = String::new();
    let max_lines = 2000;
    let max_bytes = 256 * 1024;
    for (i, line) in content.lines().enumerate() {
        if i >= max_lines {
            out.push_str(&format!("… [truncated at line {max_lines}]\n"));
            break;
        }
        out.push_str(&format!("{:>5}| {line}\n", i + 1));
        if out.len() > max_bytes {
            out.push_str("… [output truncated]\n");
            break;
        }
    }
    if out.is_empty() {
        out = "(empty file)\n".into();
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
    for entry in walkdir::WalkDir::new(cwd)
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
