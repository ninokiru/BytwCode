use super::{http_client, SseBuffer, StreamEvent};
use crate::models::{Block, Message, ProviderConfig};
use crate::tools::{truncate_chars, ToolDef};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashSet;
use tokio::sync::mpsc::Sender;

fn block_to_json(b: &Block) -> Value {
    match b {
        Block::Text { text } => json!({ "type": "text", "text": text }),
        Block::ToolUse { id, name, input } => {
            json!({ "type": "tool_use", "id": id, "name": name, "input": input })
        }
        Block::ToolResult { tool_use_id, content, is_error } => {
            json!({ "type": "tool_result", "tool_use_id": tool_use_id, "content": content, "is_error": is_error })
        }
    }
}

pub async fn stream(
    cfg: &ProviderConfig,
    model: &str,
    system: &str,
    messages: &[Message],
    tools: &[ToolDef],
    tx: &Sender<StreamEvent>,
) -> Result<(), String> {
    let base = if cfg.base_url.trim().is_empty() {
        "https://api.anthropic.com"
    } else {
        cfg.base_url.trim().trim_end_matches('/')
    };
    let url = format!("{base}/v1/messages");

    let body = json!({
        "model": model,
        "max_tokens": 8192,
        "stream": true,
        "system": system,
        "tools": tools.iter().map(|t| json!({
            "name": t.name,
            "description": t.description,
            "input_schema": t.parameters,
        })).collect::<Vec<_>>(),
        "messages": messages.iter().map(|m| json!({
            "role": m.role.as_str(),
            "content": m.blocks.iter().map(block_to_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });

    let client = http_client()?;
    let resp = client
        .post(url)
        .header("x-api-key", &cfg.api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic API error {status}: {}", truncate_chars(&text, 500)));
    }

    let mut stream = resp.bytes_stream();
    let mut sse = SseBuffer::new();
    let mut tool_indexes: HashSet<usize> = HashSet::new();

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
    tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
    Ok(())
}
