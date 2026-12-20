use super::{http_client, SseBuffer, StreamEvent};
use crate::models::{Block, Message, ProviderConfig, Role};
use crate::tools::{truncate_chars, ToolDef};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;
use tokio::sync::mpsc::Sender;

fn block_to_json(b: &Block, include_thinking: bool) -> Option<Value> {
    match b {
        Block::Text { text } => Some(json!({ "type": "text", "text": text })),
        // Extended-thinking blocks must be echoed back unchanged (signature
        // included) on tool-use continuations, and only while thinking is on.
        Block::Thinking { thinking, signature } => {
            if include_thinking && !signature.is_empty() {
                Some(json!({ "type": "thinking", "thinking": thinking, "signature": signature }))
            } else {
                None
            }
        }
        Block::ToolUse { id, name, input } => {
            Some(json!({ "type": "tool_use", "id": id, "name": name, "input": input }))
        }
        Block::ToolResult { tool_use_id, content, is_error } => Some(json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id,
            "content": content,
            "is_error": is_error,
        })),
        Block::Image { media_type, data } => Some(json!({
            "type": "image",
            "source": { "type": "base64", "media_type": media_type, "data": data },
        })),
    }
}

/// Anthropic caps max output tokens per model; asking for more is a 400.
fn model_max_out(model: &str) -> u32 {
    let m = model.to_ascii_lowercase();
    if m.contains("claude-opus-4-1") {
        32_000
    } else if m.contains("claude-sonnet-4") || m.contains("claude-opus-4") || m.contains("claude-haiku-4") {
        64_000
    } else if m.contains("claude-3-7") || m.contains("claude-3-5") || m.contains("claude-3.5") {
        8_192
    } else if m.contains("claude-3") || m.contains("claude-2") || m.contains("claude-instant") {
        4_096
    } else {
        // Unknown Claude/proxy id: stay conservative, the 400 retry lowers it.
        8_192
    }
}

/// Keeps the thinking budget valid for a given output cap
/// (`1024 <= budget < max_tokens`); 0 disables thinking.
fn fit_thinking(thinking: u32, max_out: u32) -> u32 {
    if thinking == 0 || max_out < 2_048 {
        return 0;
    }
    let cap = max_out - 1_024;
    let t = thinking.clamp(1_024, cap);
    if t >= max_out { 0 } else { t }
}

/// Pulls an allowed-output limit out of an Anthropic 400 message, e.g.
/// `max_tokens: 16384 > 8192, which is the maximum allowed number of output tokens...`
fn parse_max_tokens_hint(body: &str) -> Option<u32> {
    let lower = body.to_ascii_lowercase();
    let patterns = [
        r"max_tokens[^0-9]{0,16}\d+\s*>\s*(\d{3,6})",
        r"(?:maximum|at most|less than or equal to|<=)[^0-9]{0,24}(\d{3,6})",
    ];
    for pat in patterns {
        let Ok(re) = regex::Regex::new(pat) else { continue };
        if let Some(caps) = re.captures(&lower) {
            if let Some(m) = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok()) {
                return Some(m);
            }
        }
    }
    None
}

fn build_body(
    model: &str,
    max_out: u32,
    thinking: u32,
    system: &str,
    tool_defs: &[Value],
    messages: &[Message],
) -> Value {
    let include_thinking = thinking > 0;
    let mut msg_json: Vec<Value> = messages
        .iter()
        .filter_map(|m| {
            let content: Vec<Value> = m
                .blocks
                .iter()
                .filter_map(|b| block_to_json(b, include_thinking))
                .collect();
            if content.is_empty() {
                None
            } else {
                Some(json!({ "role": m.role.as_str(), "content": content }))
            }
        })
        .collect();
    // Prompt caching: cache_control on the last content block of the latest
    // message (not allowed on thinking blocks).
    if let Some(last_block) = msg_json
        .last_mut()
        .and_then(|m| m.get_mut("content"))
        .and_then(|c| c.as_array_mut())
        .and_then(|a| a.last_mut())
        .and_then(|b| b.as_object_mut())
    {
        let ty = last_block.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !matches!(ty, "thinking" | "redacted_thinking") {
            last_block.insert("cache_control".into(), json!({ "type": "ephemeral" }));
        }
    }

    let mut body = json!({
        "model": model,
        "max_tokens": max_out,
        "stream": true,
        "system": [{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }],
        "messages": msg_json,
    });
    if thinking > 0 {
        body["thinking"] = json!({ "type": "enabled", "budget_tokens": thinking });
    }
    if !tool_defs.is_empty() {
        body["tools"] = Value::Array(tool_defs.to_vec());
    }
    body
}

#[allow(clippy::too_many_arguments)]
pub async fn stream(
    cfg: &ProviderConfig,
    model: &str,
    system: &str,
    messages: &[Message],
    tools: &[ToolDef],
    max_tokens: u32,
    thinking_budget: u32,
    tx: &Sender<StreamEvent>,
) -> Result<(), String> {
    let base = if cfg.base_url.trim().is_empty() {
        "https://api.anthropic.com"
    } else {
        cfg.base_url.trim().trim_end_matches('/')
    };
    let url = format!("{base}/v1/messages");

    // Explicit setting wins; 0 = auto (16384 output tokens, clamped to what
    // the model actually allows — older Claude models cap at 8192/4096).
    let limit = model_max_out(model);
    let mut max_out = if max_tokens == 0 {
        16_384.min(limit)
    } else {
        max_tokens.clamp(1_024, limit.max(1_024))
    };
    // Extended thinking only when the provider declares reasoning support.
    let mut thinking = if cfg.capabilities.reasoning {
        fit_thinking(thinking_budget, max_out)
    } else {
        0
    };

    let mut tool_defs: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters,
            })
        })
        .collect();
    if let Some(last) = tool_defs.last_mut().and_then(|v| v.as_object_mut()) {
        last.insert("cache_control".into(), json!({ "type": "ephemeral" }));
    }

    let client = http_client()?;
    let mut attempts = 0u32;
    let mut retries = 0u32;
    let resp = loop {
        let body = build_body(model, max_out, thinking, system, &tool_defs, messages);
        let sent = client
            .post(&url)
            .header("x-api-key", &cfg.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await;
        let resp = match sent {
            Ok(r) => r,
            Err(e) => {
                if retries < 2 {
                    retries += 1;
                    tokio::time::sleep(Duration::from_millis(400 * 2u64.pow(retries - 1))).await;
                    continue;
                }
                return Err(format!("request failed: {e}"));
            }
        };
        if resp.status().is_success() {
            break resp;
        }
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        // Transient rate-limit / overloaded / server errors: retry with backoff.
        if (status.as_u16() == 429 || status.is_server_error()) && retries < 2 {
            retries += 1;
            tokio::time::sleep(Duration::from_millis(400 * 2u64.pow(retries - 1))).await;
            continue;
        }
        if attempts < 2 {
            let lower = text.to_ascii_lowercase();
            // Some models reject max_tokens above their per-model limit:
            // lower to the hinted value (or halve) and retry once or twice.
            if lower.contains("max_tokens") || lower.contains("output tokens") {
                let hint = parse_max_tokens_hint(&text);
                let next = match hint {
                    Some(n) if n >= 256 && n < max_out => n,
                    _ => (max_out / 2).max(1_024),
                };
                if next < max_out {
                    max_out = next.max(256);
                    thinking = fit_thinking(thinking, max_out);
                    attempts += 1;
                    continue;
                }
            }
            // Model doesn't support extended thinking: disable and retry.
            if thinking > 0 && lower.contains("thinking") {
                thinking = 0;
                attempts += 1;
                continue;
            }
        }
        return Err(format!("Anthropic API error {status}: {}", truncate_chars(&text, 500)));
    };

    let mut stream = resp.bytes_stream();
    let mut sse = SseBuffer::new();
    let mut tool_indexes: HashSet<usize> = HashSet::new();
    let mut usage: Option<crate::providers::Usage> = None;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream error: {e}"))?;
        for data in sse.push(&chunk) {
            if data == "[DONE]" {
                continue;
            }
            let v: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let ev_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match ev_type {
                "message_start" => {
                    // Real prompt tokens as billed by the API (first chunk).
                    let p = v["message"]["usage"]["input_tokens"].as_u64();
                    if let Some(p) = p {
                        usage = Some(crate::providers::Usage {
                            prompt_tokens: p,
                            completion_tokens: usage
                                .map(|u| u.completion_tokens)
                                .unwrap_or(0),
                        });
                    }
                }
                "message_delta" => {
                    let c = v["usage"]["output_tokens"].as_u64();
                    if let Some(c) = c {
                        usage = Some(crate::providers::Usage {
                            prompt_tokens: usage
                                .map(|u| u.prompt_tokens)
                                .unwrap_or(0),
                            completion_tokens: c,
                        });
                    }
                }
                "content_block_start" => {
                    let idx = v["index"].as_u64().unwrap_or(0) as usize;
                    let cb = &v["content_block"];
                    if cb["type"].as_str() == Some("tool_use") {
                        tool_indexes.insert(idx);
                        tx.send(StreamEvent::ToolUseStart {
                            index: idx,
                            id: cb["id"].as_str().unwrap_or_default().to_string(),
                            name: cb["name"].as_str().unwrap_or_default().to_string(),
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                }
                "content_block_delta" => {
                    let idx = v["index"].as_u64().unwrap_or(0) as usize;
                    let delta = &v["delta"];
                    match delta["type"].as_str() {
                        Some("text_delta") => {
                            let text = delta["text"].as_str().unwrap_or_default().to_string();
                            if !text.is_empty() {
                                tx.send(StreamEvent::TextDelta(text))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        Some("input_json_delta") => {
                            let frag = delta["partial_json"].as_str().unwrap_or_default().to_string();
                            if !frag.is_empty() {
                                tx.send(StreamEvent::ToolUseDelta { index: idx, json_fragment: frag })
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        Some("thinking_delta") => {
                            let t = delta["thinking"].as_str().unwrap_or_default().to_string();
                            if !t.is_empty() {
                                tx.send(StreamEvent::ReasoningDelta(t))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        Some("signature_delta") => {
                            let sig = delta["signature"].as_str().unwrap_or_default().to_string();
                            if !sig.is_empty() {
                                tx.send(StreamEvent::ThinkingSignatureDelta(sig))
                                    .await
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        _ => {}
                    }
                }
                "content_block_stop" => {
                    let idx = v["index"].as_u64().unwrap_or(0) as usize;
                    if tool_indexes.remove(&idx) {
                        tx.send(StreamEvent::ToolUseEnd { index: idx })
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                }
                "message_stop" => {
                    if let Some(u) = usage {
                        tx.send(StreamEvent::Usage(u)).await.map_err(|e| e.to_string())?;
                    }
                    tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
                    return Ok(());
                }
                "error" => {
                    let msg = v["error"]["message"].as_str().unwrap_or("unknown error");
                    return Err(msg.to_string());
                }
                _ => {}
            }
        }
    }
    if let Some(u) = usage {
        tx.send(StreamEvent::Usage(u)).await.map_err(|e| e.to_string())?;
    }
    tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Exact request token count via the `/v1/messages/count_tokens` endpoint —
/// the "Exact" tier of the token-counting stack. Returns `None` on any
/// failure (no key, network error, endpoint unavailable): the caller silently
/// falls back to the class-aware estimator, so this can never break a turn.
pub async fn count_request(
    cfg: &ProviderConfig,
    model: &str,
    system: &str,
    messages: &[Message],
    tools: &[ToolDef],
    include_thinking: bool,
) -> Option<usize> {
    if cfg.api_key.trim().is_empty() {
        return None;
    }
    let base = if cfg.base_url.trim().is_empty() {
        "https://api.anthropic.com"
    } else {
        cfg.base_url.trim().trim_end_matches('/')
    };
    let tool_defs: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters,
            })
        })
        .collect();
    let msgs: Vec<Value> = messages
        .iter()
        .filter_map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            // Match the real request: with extended thinking on, the API
            // requires thinking blocks to be echoed back (signature included)
            // — omitting them under-counts the exact token total.
            let blocks: Vec<Value> = m
                .blocks
                .iter()
                .filter_map(|b| block_to_json(b, include_thinking))
                .collect();
            if blocks.is_empty() {
                return None;
            }
            Some(json!({ "role": role, "content": blocks }))
        })
        .collect();
    let body = json!({
        "model": model,
        "system": system,
        "messages": msgs,
        "tools": tool_defs,
    });
    let client = http_client().ok()?;
    let resp = client
        .post(format!("{base}/v1/messages/count_tokens"))
        .header("x-api-key", &cfg.api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    v.get("input_tokens")
        .and_then(|t| t.as_u64())
        .map(|t| t as usize)
}
