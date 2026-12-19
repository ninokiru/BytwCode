use super::{http_client, SseBuffer, StreamEvent};
use crate::models::{Block, Message, ProviderConfig};
use crate::tools::{truncate_chars, ToolDef};
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::Sender;

fn message_to_json(m: &Message) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    match m.role {
        crate::models::Role::User => {
            let mut text = String::new();
            let mut tool_msgs: Vec<Value> = Vec::new();
            let mut images: Vec<Value> = Vec::new();
            for b in &m.blocks {
                match b {
                    Block::Text { text: t } => {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(t);
                    }
                    Block::ToolResult { tool_use_id, content, is_error } => {
                        let content = if *is_error {
                            format!("[error] {content}")
                        } else {
                            content.clone()
                        };
                        tool_msgs.push(json!({
                            "role": "tool",
                            "tool_call_id": tool_use_id,
                            "content": content,
                        }));
                    }
                    Block::Image { media_type, data } => {
                        images.push(json!({
                            "type": "image_url",
                            "image_url": { "url": format!("data:{media_type};base64,{data}") },
                        }));
                    }
                    Block::ToolUse { .. } | Block::Thinking { .. } => {}
                }
            }
            out.extend(tool_msgs);
            if !images.is_empty() {
                let mut parts: Vec<Value> = Vec::new();
                if !text.is_empty() {
                    parts.push(json!({ "type": "text", "text": text }));
                }
                parts.extend(images);
                out.push(json!({ "role": "user", "content": parts }));
            } else if !text.is_empty() {
                out.push(json!({ "role": "user", "content": text }));
            }
        }
        crate::models::Role::Assistant => {
            let mut content = String::new();
            let mut tool_calls: Vec<Value> = Vec::new();
            for b in &m.blocks {
                match b {
                    Block::Text { text } => {
                        if !content.is_empty() {
                            content.push('\n');
                        }
                        content.push_str(text);
                    }
                    Block::ToolUse { id, name, input } => {
                        tool_calls.push(json!({
                            "id": id,
                            "type": "function",
                            "function": { "name": name, "arguments": input.to_string() },
                        }));
                    }
                    // Reasoning text is provider-private; never replayed to OpenAI-compatible APIs.
                    Block::ToolResult { .. } | Block::Thinking { .. } | Block::Image { .. } => {}
                }
            }
            let mut obj = Map::new();
            obj.insert("role".into(), json!("assistant"));
            if !content.is_empty() {
                obj.insert("content".into(), json!(content));
            }
            if !tool_calls.is_empty() {
                obj.insert("tool_calls".into(), json!(tool_calls));
            }
            out.push(Value::Object(obj));
        }
    }
    out
}

pub async fn stream(
    cfg: &ProviderConfig,
    model: &str,
    system: &str,
    messages: &[Message],
    tools: &[ToolDef],
    max_tokens: u32,
    _thinking_budget: u32,
    tx: &Sender<StreamEvent>,
) -> Result<(), String> {
    let base = cfg.base_url.trim().trim_end_matches('/').to_string();
    let url = if base.ends_with("/chat/completions") {
        base
    } else {
        format!("{base}/chat/completions")
    };

    let mut msgs: Vec<Value> = vec![json!({ "role": "system", "content": system })];
    for m in messages {
        msgs.extend(message_to_json(m));
    }

    let mut body = json!({
        "model": model,
        "stream": true,
        "messages": msgs,
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools
            .iter()
            .map(|t| json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                },
            }))
            .collect::<Vec<_>>());
    }
    if max_tokens > 0 {
        // OpenAI's reasoning families (o1/o3/o4/gpt-5…) reject `max_tokens`
        // and expect `max_completion_tokens`; every other compatible server
        // (OpenRouter, Groq, DeepSeek, Ollama, your own API…) takes
        // `max_tokens`. Left unset when max_tokens = 0 so servers pick their
        // own default.
        let lower = model.to_ascii_lowercase();
        let reasoning_family = lower.starts_with("o1")
            || lower.starts_with("o3")
            || lower.starts_with("o4")
            || lower.starts_with("gpt-5");
        let key = if reasoning_family { "max_completion_tokens" } else { "max_tokens" };
        if let Some(obj) = body.as_object_mut() {
            obj.insert(key.to_string(), json!(max_tokens));
        }
    }

    let client = http_client()?;
    let mut req = client
        .post(&url)
        .header("content-type", "application/json")
        .json(&body);
    if !cfg.api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {}", cfg.api_key));
    }
    let resp = req.send().await.map_err(|e| format!("request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("API error {status}: {}", truncate_chars(&text, 500)));
    }

    let mut stream = resp.bytes_stream();
    let mut sse = SseBuffer::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream error: {e}"))?;
        for data in sse.push(&chunk) {
            if data == "[DONE]" {
                tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
                return Ok(());
            }
            let v: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let Some(choice) = v["choices"].as_array().and_then(|c| c.first()) else {
                continue;
            };
            let delta = &choice["delta"];
            // DeepSeek / Qwen / Kimi / OpenRouter reasoning models stream their
            // chain-of-thought separately from the answer.
            let reasoning = delta
                .get("reasoning_content")
                .and_then(|v| v.as_str())
                .or_else(|| delta.get("reasoning").and_then(|v| v.as_str()));
            if let Some(r) = reasoning {
                if !r.is_empty() {
                    tx.send(StreamEvent::ReasoningDelta(r.to_string()))
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            if let Some(text) = delta["content"].as_str() {
                if !text.is_empty() {
                    tx.send(StreamEvent::TextDelta(text.to_string()))
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            if let Some(tcs) = delta["tool_calls"].as_array() {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    if let Some(id) = tc["id"].as_str() {
                        if !id.is_empty() {
                            tx.send(StreamEvent::ToolUseStart {
                                index: idx,
                                id: id.to_string(),
                                name: tc["function"]["name"].as_str().unwrap_or_default().to_string(),
                            })
                            .await
                            .map_err(|e| e.to_string())?;
                        }
                    }
                    if let Some(args) = tc["function"]["arguments"].as_str() {
                        if !args.is_empty() {
                            tx.send(StreamEvent::ToolUseDelta { index: idx, json_fragment: args.to_string() })
                                .await
                                .map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
            if choice["finish_reason"].as_str().is_some() {
                tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
    }
    tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
    Ok(())
}
