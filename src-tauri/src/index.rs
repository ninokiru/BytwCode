//! Project symbol index — the Context Engine's base layer.
//!
//! Parses Rust / TypeScript / TSX / JavaScript / Python files with
//! tree-sitter and extracts declarations (functions, types, classes,
//! methods, interfaces, traits, structs, enums) with their file, line and
//! signature. The index is incremental (per-file mtime) and lives under
//! `<appData>/index/<project-hash>.json` — never inside the project.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MAX_FILES: usize = 6000;
const MAX_FILE_BYTES: u64 = 512 * 1024;

pub fn skip_dirs_contains(name: &str) -> bool {
    SKIP_DIRS.contains(&name)
}

const SKIP_DIRS: &[&str] = &[
    ".git", "node_modules", "target", "dist", "build", "vendor", "__pycache__", ".venv",
    "venv", ".bytwcode", ".next", ".svelte-kit", "coverage", ".idea", ".vscode",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    /// fn | method | struct | enum | trait | type | impl | class | interface | function
    pub kind: String,
    /// Path relative to the project root (forward slashes).
    pub file: String,
    /// 1-based line of the declaration.
    pub line: usize,
    /// First line(s) of the declaration, trimmed (no body).
    pub signature: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileIndex {
    mtime: u64,
    symbols: Vec<Symbol>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ProjectIndex {
    files: HashMap<String, FileIndex>,
}

fn project_hash(cwd: &str) -> String {
    // FNV-1a 64 — stable across runs, not security-sensitive.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in cwd.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn index_path(app: &AppHandle, cwd: &str) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("index").join(format!("{}.json", project_hash(cwd))))
}

fn load(app: &AppHandle, cwd: &str) -> ProjectIndex {
    let Some(p) = index_path(app, cwd) else {
        return ProjectIndex::default();
    };
    let raw = std::fs::read_to_string(p).unwrap_or_default();
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save(app: &AppHandle, cwd: &str, idx: &ProjectIndex) {
    let Some(p) = index_path(app, cwd) else { return };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string(idx) {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, &raw).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

fn mtime_secs(p: &Path) -> u64 {
    p.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        // Millis, not secs: a file edited twice within the same second must
        // still trigger a re-parse (P2 fix — avoids a stale repo map).
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn rel_path(p: &Path, cwd: &str) -> String {
    p.strip_prefix(cwd)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Walks the project (skipping build/dependency dirs), re-parses files whose
/// mtime changed, drops entries for deleted files and persists the result.
/// Returns the number of indexed symbols.
pub fn reindex(app: &AppHandle, cwd: &str) -> Result<usize, String> {
    let mut idx = load(app, cwd);
    let mut seen: Vec<String> = Vec::new();
    let root = PathBuf::from(cwd);
    let mut count = 0usize;

    let walker = walkdir::WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return true;
            }
            let name = e.file_name().to_string_lossy().to_string();
            !SKIP_DIRS.contains(&name.as_str())
        });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() || seen.len() >= MAX_FILES {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let lang = match ext.as_str() {
            "rs" => Some(Lang::Rust),
            "ts" => Some(Lang::Ts),
            "tsx" => Some(Lang::Tsx),
            "js" | "jsx" | "mjs" | "cjs" => Some(Lang::Js),
            "py" => Some(Lang::Py),
            _ => None,
        };
        let Some(lang) = lang else { continue };
        let md = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.len() > MAX_FILE_BYTES {
            continue;
        }
        let rel = rel_path(path, cwd);
        seen.push(rel.clone());
        let mtime = mtime_secs(path);
        if let Some(f) = idx.files.get(&rel) {
            if f.mtime == mtime {
                count += f.symbols.len();
                continue;
            }
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            idx.files.remove(&rel);
            continue;
        };
        let symbols = parse_symbols(&text, lang);
        count += symbols.len();
        idx.files.insert(rel, FileIndex { mtime, symbols });
    }
    // Drop files that no longer exist.
    idx.files.retain(|k, _| seen.iter().any(|s| s == k));
    save(app, cwd, &idx);
    Ok(count)
}

fn all_symbols(app: &AppHandle, cwd: &str) -> Result<Vec<Symbol>, String> {
    let idx = load(app, cwd);
    let mut out: Vec<Symbol> = idx.files.into_values().flat_map(|f| f.symbols).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.file.cmp(&b.file)));
    Ok(out)
}

/// Symbols whose name contains `query` (case-insensitive), best prefix
/// matches first.
pub fn find_symbol(app: &AppHandle, cwd: &str, query: &str) -> Result<Vec<Symbol>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let lower = q.to_ascii_lowercase();
    let mut exact = Vec::new();
    let mut prefix = Vec::new();
    let mut contains = Vec::new();
    for s in all_symbols(app, cwd)? {
        let n = s.name.to_ascii_lowercase();
        if n == lower {
            exact.push(s);
        } else if n.starts_with(&lower) {
            prefix.push(s);
        } else if n.contains(&lower) {
            contains.push(s);
        }
    }
    exact.extend(prefix);
    exact.extend(contains);
    exact.truncate(40);
    Ok(exact)
}

/// Word-boundary textual references to `name` across indexed files
/// (definitions excluded). Cheap but real: this is the "who uses it" view.
pub fn code_refs(app: &AppHandle, cwd: &str, name: &str) -> Result<Vec<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let re = regex::Regex::new(&format!(
        r"\b{}\b",
        regex::escape(&name.replace('`', ""))
    ))
    .map_err(|e| e.to_string())?;
    let idx = load(app, cwd);
    let root = PathBuf::from(cwd);
    let mut out: Vec<String> = Vec::new();
    let mut def_re: Option<regex::Regex> = regex::Regex::new(&format!(
        r"(fn|struct|enum|trait|interface|class|def)\s+{}\b",
        regex::escape(name)
    ))
    .ok();
    for (rel, _f) in &idx.files {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            if !re.is_match(line) {
                continue;
            }
            if def_re
                .as_ref()
                .map(|d| d.is_match(line))
                .unwrap_or(false)
            {
                continue;
            }
            out.push(format!("{rel}:{}: {}", i + 1, line.trim_start()));
            if out.len() >= 60 {
                out.push("… [more references truncated]".into());
                return Ok(out);
            }
        }
    }
    let _ = &mut def_re;
    Ok(out)
}

// ---- Parsing ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Rust,
    Ts,
    Tsx,
    Js,
    Py,
}

fn language(l: Lang) -> Option<tree_sitter::Language> {
    match l {
        Lang::Rust => Some(tree_sitter_rust::LANGUAGE.into()),
        Lang::Ts => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        Lang::Tsx => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
        Lang::Js => Some(tree_sitter_javascript::LANGUAGE.into()),
        Lang::Py => Some(tree_sitter_python::LANGUAGE.into()),
    }
}

fn signature_of(node: tree_sitter::Node, src: &[u8]) -> String {
    // Slice the node's OWN span — slicing from 0 would make every signature
    // "text before the first brace in the file prefix" (caught by the test).
    let start = node.start_byte();
    let end = node.end_byte().min(src.len());
    let raw = String::from_utf8_lossy(&src[start..end.max(start)]);
    let sig = raw.split('{').next().unwrap_or("").trim();
    let mut s: String = sig.lines().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
    if s.len() > 160 {
        s = format!("{}…", s.chars().take(158).collect::<String>());
    }
    s
}

/// Walks the syntax tree (explicit DFS stack) and collects declarations.
/// Rust `impl` blocks qualify contained fns: `Type::method`.
fn parse_symbols(text: &str, lang: Lang) -> Vec<Symbol> {
    let Some(tsl) = language(lang) else {
        return Vec::new();
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&tsl).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let src = text.as_bytes();
    let mut out: Vec<Symbol> = Vec::new();
    // Work stack of (node, rust impl owner qualification).
    let mut stack: Vec<(tree_sitter::Node, Option<String>)> = vec![(tree.root_node(), None)];

    while let Some((node, owner)) = stack.pop() {
        let kind = node.kind();

        if lang == Lang::Rust && kind == "impl_item" {
            let t = node
                .child_by_field_name("type")
                .map(|n| n.utf8_text(src).unwrap_or("").to_string())
                .unwrap_or_default();
            // Children inherit the impl owner; the impl itself is not a symbol.
            let mut child = node.child(0);
            while let Some(c) = child {
                stack.push((c, Some(t.clone())));
                child = c.next_sibling();
            }
            continue;
        }

        let (name_node, k): (Option<tree_sitter::Node>, &str) = match lang {
            Lang::Rust => match kind {
                "function_item" => (node.child_by_field_name("name"), "fn"),
                "struct_item" => (node.child_by_field_name("name"), "struct"),
                "enum_item" => (node.child_by_field_name("name"), "enum"),
                "trait_item" => (node.child_by_field_name("name"), "trait"),
                "type_item" => (node.child_by_field_name("name"), "type"),
                _ => (None, ""),
            },
            Lang::Ts | Lang::Tsx => match kind {
                "function_declaration" => (node.child_by_field_name("name"), "function"),
                "class_declaration" => (node.child_by_field_name("name"), "class"),
                "method_definition" => (node.child_by_field_name("name"), "method"),
                "interface_declaration" => (node.child_by_field_name("name"), "interface"),
                "type_alias_declaration" => (node.child_by_field_name("name"), "type"),
                _ => (None, ""),
            },
            Lang::Js => match kind {
                "function_declaration" => (node.child_by_field_name("name"), "function"),
                "class_declaration" => (node.child_by_field_name("name"), "class"),
                "method_definition" => (node.child_by_field_name("name"), "method"),
                _ => (None, ""),
            },
            Lang::Py => match kind {
                "function_definition" => (node.child_by_field_name("name"), "function"),
                "class_definition" => (node.child_by_field_name("name"), "class"),
                _ => (None, ""),
            },
        };

        if let (Some(n), k) = (name_node, k) {
            if let Ok(name) = n.utf8_text(src) {
                let qualified = match (&owner, k) {
                    (Some(o), "fn") if !o.is_empty() => {
                        // `impl Trait for Type` → qualify by the type.
                        let ty = o.split_whitespace().last().unwrap_or(o.as_str());
                        format!("{ty}::{name}")
                    }
                    _ => name.to_string(),
                };
                out.push(Symbol {
                    name: qualified,
                    kind: k.to_string(),
                    file: String::new(),
                    line: node.start_position().row + 1,
                    signature: signature_of(node, src),
                });
            }
        }

        // Skip descending into function bodies (except impl containers) —
        // closures/nested fns add noise. Python/JS methods still descend via
        // their class blocks, which is what we want.
        if lang == Lang::Rust && k == "fn" && owner.is_some() {
            continue;
        }
        let mut child = node.child(0);
        while let Some(c) = child {
            stack.push((c, owner.clone()));
            child = c.next_sibling();
        }
    }
    out
}


/// Compact, aider-style map of the codebase, ranked by a dependency graph:
/// re-index incrementally, build a file→file reference graph, run PageRank,
/// render the top files with their symbols. Capped to ~`max_chars`.
pub fn repo_map(app: &AppHandle, cwd: &str, max_chars: usize) -> Option<String> {
    // Always refresh: reindex() is incremental (mtime check per file, deleted
    // files dropped), so the map never goes stale. A failure is logged and we
    // fall back to the cached index.
    if let Err(e) = reindex(app, cwd) {
        eprintln!("[repo_map] incremental reindex failed, using cached index: {e}");
    }
    let idx = load(app, cwd);
    if idx.files.is_empty() {
        return None;
    }

    let scores = file_scores(&idx, cwd);

    // Rank: PageRank score first (hubs the codebase depends on come first),
    // then symbol count, then shallower paths.
    let mut files: Vec<(&String, &Vec<Symbol>)> =
        idx.files.iter().map(|(f, fi)| (f, &fi.symbols)).collect();
    files.sort_by(|a, b| {
        let sa = scores.get(a.0.as_str()).copied().unwrap_or(0.0);
        let sb = scores.get(b.0.as_str()).copied().unwrap_or(0.0);
        sb.partial_cmp(&sa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.1.len().cmp(&a.1.len()))
            .then(a.0.split('/').count().cmp(&b.0.split('/').count()))
            .then(a.0.cmp(b.0))
    });

    let mut out = String::from(
        "Codebase map (ranked by dependency importance; read a file for full source):
",
    );
    for (file, symbols) in files.iter().take(80) {
        let mut line = format!("{file}: ");
        for s in symbols.iter().take(8) {
            let sig = if s.signature.len() > 90 {
                format!("{}…", s.signature.chars().take(90).collect::<String>())
            } else {
                s.signature.clone()
            };
            let piece = format!("{sig}; ");
            if line.chars().count() + piece.chars().count() > 400 {
                line.push_str("…; ");
                break;
            }
            line.push_str(&piece);
        }
        out.push_str(line.trim_end());
        out.push('\n');
        if out.chars().count() >= max_chars {
            break;
        }
    }
    if out.ends_with('\n') {
        out.pop();
    }
    if out.chars().count() > max_chars {
        let cut: String = out.chars().take(max_chars).collect();
        out = format!("{cut}
…(map truncated)");
    }
    Some(out)
}

/// File importance from a reference graph (aider-style): every identifier
/// mentioned in a file that is DEFINED elsewhere adds an edge
/// referencer→definer; PageRank ranks the hub files. Bounded: first 64 KiB
/// per file, files over 128 KiB skipped, scan capped — stays well under 1s.
fn file_scores(idx: &ProjectIndex, cwd: &str) -> std::collections::HashMap<String, f64> {
    use std::collections::{HashMap, HashSet};

    // symbol name (>=4 chars) → defining files
    let mut defs: HashMap<String, Vec<String>> = HashMap::new();
    for (file, fi) in &idx.files {
        for s in &fi.symbols {
            if s.name.len() >= 4 {
                defs.entry(s.name.clone()).or_default().push(file.clone());
            }
        }
    }
    if defs.is_empty() {
        return HashMap::new();
    }

    let root = std::path::Path::new(cwd);
    let mut edges: HashMap<String, HashMap<String, f64>> = HashMap::new();
    let mut scanned = 0usize;
    let mut files: Vec<(&String, &FileIndex)> = idx.files.iter().collect();
    files.sort_by_key(|(f, _)| f.len());
    for (file, _) in files {
        if scanned >= 1500 {
            break;
        }
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.len() > 128 * 1024 {
            continue;
        }
        scanned += 1;
        let mut seen: HashSet<&str> = HashSet::new();
        for tok in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if tok.len() < 4 || !seen.insert(tok) {
                continue;
            }
            if let Some(definers) = defs.get(tok) {
                for definer in definers {
                    if definer != file {
                        *edges
                            .entry(file.clone())
                            .or_default()
                            .entry(definer.clone())
                            .or_insert(0.0) += 1.0;
                    }
                }
            }
        }
    }

    pagerank(idx, &edges)
}

/// Power-iteration PageRank over the referencer→definer graph.
fn pagerank(
    idx: &ProjectIndex,
    edges: &std::collections::HashMap<String, std::collections::HashMap<String, f64>>,
) -> std::collections::HashMap<String, f64> {
    const DAMPING: f64 = 0.85;
    const ITERS: usize = 20;
    let n = idx.files.len().max(1) as f64;
    let mut rank: HashMap<String, f64> =
        idx.files.keys().map(|f| (f.clone(), 1.0 / n)).collect();
    for _ in 0..ITERS {
        let mut next: HashMap<String, f64> =
            idx.files.keys().map(|f| (f.clone(), (1.0 - DAMPING) / n)).collect();
        for (from, targets) in edges {
            let total: f64 = targets.values().sum();
            if total <= 0.0 {
                continue;
            }
            let rf = rank.get(from).copied().unwrap_or(0.0);
            let share = DAMPING * rf / total;
            for (to, w) in targets {
                if let Some(nr) = next.get_mut(to) {
                    *nr += share * w;
                }
            }
        }
        rank = next;
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_symbols_include_impl_methods() {
        let src = r#"
struct Agent { x: u32 }
enum Mode { A, B }
trait Runner { fn go(&self); }
impl Agent {
    pub fn run_turn(&mut self, n: u32) -> u32 {
        let deep = n + 1;
        deep
    }
}
fn standalone() {}
"#;
        let syms = parse_symbols(src, Lang::Rust);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Agent"), "{names:?}");
        assert!(names.contains(&"Mode"), "{names:?}");
        assert!(names.contains(&"Runner"), "{names:?}");
        assert!(names.contains(&"Agent::run_turn"), "{names:?}");
        assert!(names.contains(&"standalone"), "{names:?}");
        let run = syms.iter().find(|s| s.name == "Agent::run_turn").unwrap();
        assert_eq!(run.kind, "fn");
        assert!(run.signature.contains("run_turn"));
    }

    #[test]
    fn ts_symbols_include_interfaces() {
        let src = r#"
export interface Session { id: string }
class Agent { start(): void {} }
function main() {}
"#;
        let syms = parse_symbols(src, Lang::Ts);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Session"), "{names:?}");
        assert!(names.contains(&"Agent"), "{names:?}");
        assert!(names.contains(&"start"), "{names:?}");
        assert!(names.contains(&"main"), "{names:?}");
    }

    #[test]
    fn pagerank_ranks_hubs_first() {
        // two files: lib.rs defines utils(), app.rs references it
        let mut idx = ProjectIndex::default();
        idx.files.insert(
            "lib.rs".into(),
            FileIndex {
                mtime: 1,
                symbols: vec![Symbol {
                    name: "shared_helper".into(),
                    kind: "fn".into(),
                    file: "lib.rs".into(),
                    line: 1,
                    signature: "fn shared_helper()".into(),
                }],
            },
        );
        idx.files.insert(
            "app.rs".into(),
            FileIndex {
                mtime: 1,
                symbols: vec![Symbol {
                    name: "main_fn".into(),
                    kind: "fn".into(),
                    file: "app.rs".into(),
                    line: 1,
                    signature: "fn main_fn()".into(),
                }],
            },
        );
        let mut edges: std::collections::HashMap<String, std::collections::HashMap<String, f64>> =
            std::collections::HashMap::new();
        edges
            .entry("app.rs".into())
            .or_default()
            .insert("lib.rs".into(), 1.0);
        let scores = pagerank(&idx, &edges);
        assert!(
            scores["lib.rs"] > scores["app.rs"],
            "hub file must outrank its referencer: {:?}",
            scores
        );
    }
}


/// Cross-file impact analysis: which files are affected if `symbol` changes?
/// Builds the reference graph, finds files referencing the symbol, then walks
/// the graph transitively (2 hops) to include their dependents. Excludes the
/// defining file itself from the "affected" list.
pub fn impact_analysis(
    app: &AppHandle,
    cwd: &str,
    symbol: &str,
) -> Result<Vec<(String, usize)>, String> {
    if let Err(e) = reindex(app, cwd) {
        eprintln!("[impact] reindex failed: {e}");
    }
    let idx = load(app, cwd);
    if idx.files.is_empty() {
        return Err("project has no indexed symbols".to_string());
    }
    let scores = file_scores(&idx, cwd);

    // defining files of the symbol
    let def_files: Vec<String> = idx
        .files
        .iter()
        .filter(|(_, fi)| fi.symbols.iter().any(|s| s.name == symbol))
        .map(|(f, _)| f.clone())
        .collect();
    if def_files.is_empty() {
        return Err(format!("symbol '{symbol}' not found in the index"));
    }

    // full reference graph (same bounded scan as file_scores)
    use std::collections::{HashMap, HashSet};
    let mut defs: HashMap<String, Vec<String>> = HashMap::new();
    for (file, fi) in &idx.files {
        for s in &fi.symbols {
            if s.name.len() >= 4 {
                defs.entry(s.name.clone()).or_default().push(file.clone());
            }
        }
    }
    let root = std::path::Path::new(cwd);
    let mut edges: HashMap<String, Vec<String>> = HashMap::new(); // referencer → definers
    let mut scanned = 0usize;
    let mut files: Vec<(&String, &FileIndex)> = idx.files.iter().collect();
    files.sort_by_key(|(f, _)| f.len());
    for (file, _) in files {
        if scanned >= 1500 {
            break;
        }
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if text.len() > 128 * 1024 {
            continue;
        }
        scanned += 1;
        let mut seen: HashSet<&str> = HashSet::new();
        for tok in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if tok.len() < 4 || !seen.insert(tok) {
                continue;
            }
            if let Some(definers) = defs.get(tok) {
                for definer in definers {
                    if definer != file
                        && !edges
                            .get(file.as_str())
                            .map(|v| v.contains(definer))
                            .unwrap_or(false)
                    {
                        edges.entry(file.clone()).or_default().push(definer.clone());
                    }
                }
            }
        }
    }

    // BFS from the defining files: dependents, then their dependents (2 hops)
    let mut affected: HashMap<String, usize> = HashMap::new(); // file → min hop
    let mut frontier: Vec<String> = def_files.clone();
    for (hop, _) in (0..2usize).enumerate() {
        let mut next_frontier: Vec<String> = Vec::new();
        for f in &frontier {
            for (referencer, definers) in &edges {
                if definers.contains(f)
                    && !affected.contains_key(referencer)
                    && !def_files.contains(referencer)
                {
                    affected.insert(referencer.clone(), hop + 1);
                    next_frontier.push(referencer.clone());
                }
            }
        }
        frontier = next_frontier;
        if frontier.is_empty() {
            break;
        }
    }
    let _ = &frontier;

    let mut out: Vec<(String, usize)> = affected
        .into_iter()
        .map(|(f, hop)| {
            let score = scores.get(&f).copied().unwrap_or(0.0);
            (f, (10.0 - hop as f64 * 3.0 + score.min(10.0)).max(0.0) as usize)
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(out)
}
