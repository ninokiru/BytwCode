//! Semantic search over the codebase.
//!
//! Two tiers:
//! 1. **Embeddings** — when an OpenAI-compatible provider with an embeddings
//!    endpoint is configured (`embedding_model` on Settings + a key), files
//!    are chunked, embedded, cached by mtime in `index/embeddings.json`, and
//!    ranked by cosine similarity.
//! 2. **BM25** — pure-Rust keyword ranking fallback (no network, no model):
//!    tokenized BM25 over the same chunks. Always available.
//!
//! Bounded like the symbol index: 1500 files, 128 KiB/file, 40-line chunks.

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

use crate::providers::http_client;

const MAX_FILES: usize = 1500;
const MAX_FILE_BYTES: usize = 128 * 1024;
const CHUNK_LINES: usize = 40;
const MAX_CHUNKS: usize = 4000;
const EMBED_DIM_CAP: usize = 3072;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Chunk {
    /// 1-based starting line.
    line: usize,
    text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileVectors {
    mtime: u64,
    /// (start line, vector) per chunk — chunk text is NOT stored (file is the
    /// source of truth); BM25 reads files on demand.
    vecs: Vec<(usize, Vec<f32>)>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct VectorStore {
    embedding_model: String,
    files: HashMap<String, FileVectors>,
}

fn store_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data: {e}"))?
        .join("index")
        .join("embeddings.json"))
}

fn load_store(app: &AppHandle) -> VectorStore {
    let Ok(path) = store_path(app) else { return VectorStore::default() };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return VectorStore::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_store(app: &AppHandle, store: &VectorStore) -> Result<(), String> {
    let path = store_path(app)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("embeddings dir: {e}"))?;
    }
    let raw = serde_json::to_string(store).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("embeddings write: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("embeddings rename: {e}"))
}

/// Walks the workspace collecting indexable text files (same skip rules as
/// the symbol index).
fn collect_files(cwd: &str) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(cwd)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return true;
            }
            let name = e.file_name().to_string_lossy().to_string();
            !crate::index::skip_dirs_contains(&name)
        });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() || out.len() >= MAX_FILES {
            continue;
        }
        let md = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if md.len() > MAX_FILE_BYTES as u64 {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        const OK: &[&str] = &[
            "rs", "ts", "tsx", "js", "jsx", "py", "md", "json", "toml", "yaml", "yml", "html",
            "css", "sql", "go", "java", "c", "cpp", "h", "rb", "php", "txt",
        ];
        if !OK.contains(&ext.as_str()) {
            continue;
        }
        out.push((entry.path().to_path_buf(), md.modified().ok().and_then(|t| {
            t.duration_since(std::time::UNIX_EPOCH).ok()
        }).map(|d| d.as_millis() as u64).unwrap_or(0)));
    }
    out
}

fn chunk_file(text: &str) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut start_line = 1usize;
    let mut buf = String::new();
    for (i, line) in text.lines().enumerate() {
        buf.push_str(line);
        buf.push('\n');
        if (i + 1) % CHUNK_LINES == 0 {
            if !buf.trim().is_empty() {
                chunks.push(Chunk { line: start_line, text: buf.clone() });
            }
            buf.clear();
            start_line = i + 2;
        }
    }
    if !buf.trim().is_empty() {
        chunks.push(Chunk { line: start_line, text: buf });
    }
    chunks
}

/// BM25 over chunk texts (fallback + rerank pass for embeddings).
fn bm25_rank(
    query: &str,
    docs: &[(String, usize, String)], // (file, line, text)
) -> Vec<(String, usize, f64)> {
    const K1: f64 = 1.5;
    const B: f64 = 0.75;
    let tokenize = |s: &str| -> Vec<String> {
        s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|t| t.len() >= 2)
            .map(|t| t.to_ascii_lowercase())
            .collect()
    };
    let q = tokenize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let docs_tokens: Vec<(String, usize, Vec<String>)> =
        docs.iter().map(|(f, l, t)| (f.clone(), *l, tokenize(t))).collect();
    let n_docs = docs_tokens.len() as f64;
    let avgdl = docs_tokens.iter().map(|(_, _, t)| t.len()).sum::<usize>() as f64 / n_docs.max(1.0);
    // document frequency per query term
    let mut df: HashMap<String, usize> = HashMap::new();
    for term in &q {
        let count = docs_tokens.iter().filter(|(_, _, t)| t.contains(term)).count();
        df.insert(term.clone(), count);
    }
    let mut scored: Vec<(String, usize, f64)> = docs_tokens
        .into_iter()
        .map(|(f, l, tokens)| {
            let tf: HashMap<&str, usize> =
                tokens.iter().fold(HashMap::new(), |mut m, t| {
                    *m.entry(t.as_str()).or_insert(0) += 1;
                    m
                });
            let dl = tokens.len() as f64;
            let mut score = 0.0;
            for term in &q {
                let Some(dft) = df.get(term).copied() else { continue };
                if dft == 0 {
                    continue;
                }
                let Some(term_freq) = tf.get(term.as_str()).copied() else { continue };
                let idf = ((n_docs - dft as f64 + 0.5) / (dft as f64 + 0.5) + 1.0).ln();
                score += idf * (term_freq as f64 * (K1 + 1.0))
                    / (term_freq as f64 + K1 * (1.0 - B + B * dl / avgdl));
            }
            (f, l, score)
        })
        .filter(|(_, _, s)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    scored
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b.iter()) {
        dot += (*x as f64) * (*y as f64);
        na += (*x as f64).powi(2);
        nb += (*y as f64).powi(2);
    }
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na.sqrt() * nb.sqrt()) }
}

/// Calls the OpenAI-compatible embeddings endpoint.
async fn embed_batch(
    base_url: &str,
    api_key: &str,
    model: &str,
    texts: &[String],
) -> Result<Vec<Vec<f32>>, String> {
    let base = base_url.trim().trim_end_matches('/');
    let client = http_client()?;
    let resp = client
        .post(format!("{base}/embeddings"))
        .header("Authorization", format!("Bearer {api_key}"))
        .json(&serde_json::json!({ "model": model, "input": texts }))
        .send()
        .await
        .map_err(|e| format!("embeddings request: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "embeddings endpoint returned {}",
            resp.status()
        ));
    }
    #[derive(serde::Deserialize)]
    struct Item {
        embedding: Vec<f32>,
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let items: Vec<Item> = serde_json::from_value(
        v.get("data").cloned().unwrap_or(serde_json::Value::Null),
    )
    .map_err(|e| format!("embeddings parse: {e}"))?;
    Ok(items.into_iter().map(|i| i.embedding).collect())
}

/// Top-K semantic search: embeddings when configured, BM25 otherwise.
/// Returns (file, line, snippet, score) sorted best-first.
pub async fn search(
    app: &AppHandle,
    cwd: &str,
    query: &str,
    k: usize,
    embed_cfg: Option<(String, String, String, String)>, // (base_url, api_key, model, provider_name)
) -> Result<Vec<(String, usize, String, f64)>, String> {
    if query.trim().is_empty() {
        return Err("empty query".to_string());
    }
    let files = collect_files(cwd);

    // ---- Tier 1: embeddings ----
    if let Some((base_url, api_key, model, _provider)) = &embed_cfg {
        if !api_key.is_empty() && !model.is_empty() {
            let mut store = load_store(app);
            let model_changed = store.embedding_model != *model;
            if model_changed {
                // Mixing vectors from two embedding models breaks cosine —
                // start over when the model changes.
                store.files.clear();
                store.embedding_model = model.clone();
            }
            // Prune entries for files that no longer exist.
            let live: std::collections::HashSet<String> = files
                .iter()
                .map(|(p, _)| {
                    p.strip_prefix(cwd)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            store.files.retain(|f, _| live.contains(f));
            let mut docs: Vec<(String, usize, String, Vec<f32>)> = Vec::new();
            let mut to_embed: Vec<(String, u64, usize, String)> = Vec::new(); // file, mtime, chunk_idx, text

            for (path, mtime) in &files {
                let rel = path
                    .strip_prefix(cwd)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let cached = store.files.get(&rel).filter(|fv| {
                    fv.mtime == *mtime && !model_changed && !fv.vecs.is_empty()
                });
                if let Some(fv) = cached {
                    // reuse; chunk line mapping is stored, text re-read for snippet
                    if let Ok(text) = std::fs::read_to_string(path) {
                        let chunks = chunk_file(&text);
                        for (ci, (line, vec)) in fv.vecs.iter().enumerate() {
                            if let Some(chunk) = chunks.get(ci) {
                                docs.push((rel.clone(), chunk.line, chunk.text.clone(), vec.clone()));
                                let _ = line;
                            }
                        }
                    }
                } else if let Ok(text) = std::fs::read_to_string(path) {
                    for chunk in chunk_file(&text) {
                        to_embed.push((rel.clone(), *mtime, chunk.line, chunk.text.clone()));
                    }
                }
            }

            // embed in bounded batches
            let batch = 64;
            let mut embedded = 0usize;
            for group in to_embed.chunks(batch) {
                if embedded >= MAX_CHUNKS {
                    break;
                }
                let texts: Vec<String> =
                    group.iter().map(|(_, _, _, t)| t.chars().take(2000).collect()).collect();
                match embed_batch(base_url, api_key, model, &texts).await {
                    Ok(vecs) => {
                        for ((file, mtime, line, text), vec) in group.iter().zip(vecs) {
                            if vec.len() > EMBED_DIM_CAP {
                                continue;
                            }
                            let entry = store.files.entry(file.clone()).or_insert(FileVectors {
                                mtime: *mtime,
                                vecs: Vec::new(),
                            });
                            entry.mtime = *mtime;
                            entry.vecs.push((*line, vec));
                            docs.push((file.clone(), *line, text.clone(), entry.vecs.last().unwrap().1.clone()));
                            embedded += 1;
                        }
                    }
                    Err(e) => {
                        eprintln!("[semantic] embeddings failed, falling back to BM25: {e}");
                        break;
                    }
                }
            }

            if !docs.is_empty() {
                let _ = save_store(app, &store);
                let qvec = embed_batch(base_url, api_key, model, &[query.to_string()]).await?;
                let qv = qvec.into_iter().next().ok_or("empty query embedding")?;
                let mut scored: Vec<(String, usize, String, f64)> = docs
                    .into_iter()
                    .map(|(f, l, t, v)| (f, l, t, cosine(&qv, &v)))
                    .collect();
                scored.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));
                return Ok(scored.into_iter().take(k).collect());
            }
            // fall through to BM25 when nothing could be embedded
        }
    }

    // ---- Tier 2: BM25 ----
    let mut docs: Vec<(String, usize, String)> = Vec::new();
    for (path, _) in &files {
        let rel = path
            .strip_prefix(cwd)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        for chunk in chunk_file(&text) {
            docs.push((rel.clone(), chunk.line, chunk.text));
        }
    }
    let ranked = bm25_rank(query, &docs);
    Ok(ranked
        .into_iter()
        .take(k)
        .map(|(f, l, s)| {
            let snippet = docs
                .iter()
                .find(|(df, dl, _)| *df == f && *dl == l)
                .map(|(_, _, t)| t.chars().take(240).collect::<String>())
                .unwrap_or_default();
            (f, l, snippet, s)
        })
        .collect())
}
