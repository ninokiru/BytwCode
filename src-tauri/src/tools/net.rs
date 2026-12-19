//! Network tools: `fetch` (GET a URL as readable text) and `web_search`
//! (Brave Search API).
//!
//! `fetch` caps the body at 1 MiB while streaming, so a multi-gigabyte URL
//! never lands in memory. HTML pages are reduced to plain text (script/style/
//! svg blocks, comments and tags dropped; common entities decoded); anything
//! else is returned verbatim.

use super::{req_str, truncate_chars};
use futures_util::StreamExt;
use serde_json::Value;
use std::time::Duration;

const MAX_BODY_BYTES: usize = 1024 * 1024;

fn http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent("BytwCode/0.1 (+https://github.com/ninokiru/BytwCode)")
        .build()
        .map_err(|e| format!("http client: {e}"))
}

pub async fn fetch_url(input: &Value) -> Result<String, String> {
    let url = req_str(input, "url")?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("url must start with http:// or https://".into());
    }
    let timeout_secs = input
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, 60);
    let client = http_client(timeout_secs)?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("fetch failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{url} returned HTTP {status}"));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    // Stream the body with a hard cap instead of buffering it whole.
    let mut buf: Vec<u8> = Vec::with_capacity(16 * 1024);
    let mut clipped = false;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("read body: {e}"))?;
        if buf.len() + chunk.len() > MAX_BODY_BYTES {
            let take = MAX_BODY_BYTES - buf.len();
            buf.extend_from_slice(&chunk[..take]);
            clipped = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }

    let raw = String::from_utf8_lossy(&buf).to_string();
    let head = raw.trim_start().to_ascii_lowercase();
    let is_html = content_type.to_ascii_lowercase().contains("html")
        || head.starts_with("<!doctype html")
        || head.starts_with("<html");
    let body = if is_html { html_to_text(&raw) } else { raw };
    let mut out = format!("URL: {url}\nContent-Type: {content_type}\n\n{body}");
    if clipped {
        out.push_str("\n… [body truncated at 1 MiB]");
    }
    Ok(out)
}

/// Search the web via the Brave Search API (`X-Subscription-Token`).
pub async fn web_search(input: &Value, api_key: &str) -> Result<String, String> {
    let q = req_str(input, "query")?;
    let count = input
        .get("count")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .clamp(1, 10);
    let count_s = count.to_string();
    let client = http_client(20)?;
    let resp = client
        .get("https://api.search.brave.com/res/v1/web/search")
        .header("Accept", "application/json")
        .header("X-Subscription-Token", api_key)
        .query(&[("q", q.as_str()), ("count", count_s.as_str())])
        .send()
        .await
        .map_err(|e| format!("search failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "search API error {status}: {}",
            truncate_chars(&body, 300)
        ));
    }
    let v: Value = resp.json().await.map_err(|e| format!("search parse: {e}"))?;
    let mut out = format!("Search results for: {q}\n");
    let results = v
        .get("web")
        .and_then(|w| w.get("results"))
        .and_then(|r| r.as_array());
    match results {
        Some(arr) if !arr.is_empty() => {
            for (i, r) in arr.iter().enumerate() {
                let title = r.get("title").and_then(|x| x.as_str()).unwrap_or("");
                let url = r.get("url").and_then(|x| x.as_str()).unwrap_or("");
                let desc = r
                    .get("description")
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                out.push_str(&format!("{}. {title}\n   {url}\n   {desc}\n", i + 1));
            }
        }
        _ => out.push_str("(no results)"),
    }
    Ok(out)
}

/// Drops comments, raw-text blocks (script/style/noscript/svg) and tags,
/// keeps words, and collapses blank-line runs.
fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0usize;
    while i < n {
        if bytes[i] == b'<' {
            if lower[i..].starts_with("<!--") {
                if let Some(end) = lower[i..].find("-->") {
                    i += end + 3;
                } else {
                    break;
                }
                continue;
            }
            let mut skipped = false;
            for tag in ["script", "style", "noscript", "svg"] {
                let open = format!("<{tag}");
                if lower[i..].starts_with(&open) {
                    let close = format!("</{tag}");
                    if let Some(end) = lower[i..].find(&close) {
                        match lower[i + end..].find('>') {
                            Some(gt) => i = i + end + gt + 1,
                            None => i = n,
                        }
                    } else {
                        i = n;
                    }
                    skipped = true;
                    break;
                }
            }
            if skipped {
                continue;
            }
            if let Some(gt) = lower[i..].find('>') {
                let tag = &lower[i + 1..i + gt];
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '>')
                    .next()
                    .unwrap_or("");
                if matches!(
                    name,
                    "p" | "div"
                        | "br"
                        | "li"
                        | "tr"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "section"
                        | "article"
                        | "pre"
                        | "ul"
                        | "ol"
                        | "table"
                        | "blockquote"
                ) {
                    out.push('\n');
                } else if matches!(name, "td" | "th") {
                    out.push('\t');
                } else {
                    out.push(' ');
                }
                i += gt + 1;
            } else {
                break;
            }
        } else {
            let next = lower[i..].find('<').map(|p| i + p).unwrap_or(n);
            out.push_str(&html[i..next]);
            i = next;
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    let mut lines: Vec<&str> = Vec::new();
    let mut prev_blank = false;
    for line in decoded.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !prev_blank && !lines.is_empty() {
                lines.push("");
            }
            prev_blank = true;
        } else {
            lines.push(line);
            prev_blank = false;
        }
    }
    lines.join("\n")
}
