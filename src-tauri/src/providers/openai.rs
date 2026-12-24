use super::{http_client, SseBuffer, StreamEvent};
use crate::models::{Block, Message, ProviderConfig};
use crate::tools::{truncate_chars, ToolDef};
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use std::time::Duration;
use tokio::sync::mpsc::Sender;

/// Only replay `reasoning_content` to providers/models known to expect or
/// require it on tool-call assistant turns (Kimi/Moonshot, DeepSeek, GLM).
fn supports_reasoning_replay(cfg: &ProviderConfig, model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    let u = cfg.base_url.to_ascii_lowercase();
    m.contains("kimi")
        || m.contains("deepseek")
        || m.contains("glm")
        || m.contains("nemotron")
        || m.contains("nv-r1")
        || u.contains("moonshot")
        || u.contains("deepseek")
        || u.contains("bigmodel")
        || u.contains("integrate.api.nvidia.com")
        || u.contains("nvidia")
}

fn message_to_json(m: &Message, replay_reasoning: bool) -> Vec<Value> {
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
            let mut reasoning = String::new();
            let mut tool_calls: Vec<Value> = Vec::new();
            for b in &m.blocks {
                match b {
                    Block::Text { text } => {
                        if !content.is_empty() {
                            content.push('\n');
                        }
                        content.push_str(text);
                    }
                    Block::Thinking { thinking, .. } => {
                        if !reasoning.is_empty() {
                            reasoning.push('\n');
                        }
                        reasoning.push_str(thinking);
                    }
                    Block::ToolUse { id, name, input } => {
                        tool_calls.push(json!({
                            "id": id,
                            "type": "function",
                            "function": { "name": name, "arguments": input.to_string() },
                        }));
                    }
                    Block::ToolResult { .. } | Block::Image { .. } => {}
                }
            }
            let mut obj = Map::new();
            obj.insert("role".into(), json!("assistant"));
            if !content.is_empty() {
                obj.insert("content".into(), json!(content));
            } else if !tool_calls.is_empty() {
                // Strict OpenAI-compatible gateways (GLM, Nemotron, Ollama) require explicit null.
                obj.insert("content".into(), Value::Null);
            }
            if !tool_calls.is_empty() {
                obj.insert("tool_calls".into(), json!(tool_calls));
                // Kimi K2 / DeepSeek / GLM thinking APIs require reasoning_content on tool-call turns.
                if replay_reasoning && !reasoning.is_empty() {
                    obj.insert("reasoning_content".into(), json!(reasoning));
                }
            }
            out.push(Value::Object(obj));
        }
    }
    out
}

/// Picks the output-limit field for an OpenAI-compatible request.
/// Explicit `max_tokens_field` wins; otherwise a name heuristic for known
/// OpenAI reasoning families (proxies can override via Settings).
fn max_tokens_field(cfg: &ProviderConfig, model: &str) -> &'static str {
    match cfg.max_tokens_field.trim() {
        "max_tokens" => return "max_tokens",
        "max_completion_tokens" => return "max_completion_tokens",
        _ => {}
    }
    let lower = model.to_ascii_lowercase();
    if lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4")
        || lower.starts_with("gpt-5")
    {
        "max_completion_tokens"
    } else {
        "max_tokens"
    }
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

    // Some strict OpenAI-compatible servers (NVIDIA Build, older proxies)
    // reject empty system messages — only send one when there is content.
    let mut msgs: Vec<Value> = Vec::new();
    if !system.trim().is_empty() {
        msgs.push(json!({ "role": "system", "content": system }));
    }
    let replay_reasoning = supports_reasoning_replay(cfg, model);
    for m in messages {
        msgs.extend(message_to_json(m, replay_reasoning));
    }

    let mut body = json!({
        "model": model,
        "stream": true,
        "messages": msgs,
    });
    // Ask for real token usage on endpoints known to support stream_options
    // (strict self-hosted servers like older Ollama/LM Studio builds omit it).
    if matches!(
        cfg.kind,
        crate::models::ProviderKind::Openai
            | crate::models::ProviderKind::Openrouter
            | crate::models::ProviderKind::Groq
            | crate::models::ProviderKind::Together
            | crate::models::ProviderKind::Deepseek
            | crate::models::ProviderKind::Qwen
            | crate::models::ProviderKind::Glm
            | crate::models::ProviderKind::Kimi
            | crate::models::ProviderKind::Gemini
    ) {
        body["stream_options"] = json!({ "include_usage": true });
    }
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
        // and expect `max_completion_tokens`; most compatible servers
        // (OpenRouter, Groq, DeepSeek, Ollama, custom proxies) take
        // `max_tokens`. `ProviderConfig.max_tokens_field` overrides the
        // name-based heuristic for proxies/new model families.
        let key = max_tokens_field(cfg, model);
        if let Some(obj) = body.as_object_mut() {
            obj.insert(key.to_string(), json!(max_tokens));
        }
    }

    let client = http_client()?;
    let mut attempt = 0u32;
    let resp = loop {
        let api_key = cfg.api_key.trim();
        let mut req = client
            .post(&url)
            .header("content-type", "application/json")
            .json(&body);
        if !api_key.is_empty() {
            req = req.header("Authorization", format!("Bearer {api_key}"));
        }
        match req.send().await {
            Ok(r) if r.status().is_success() => break r,
            Ok(r) => {
                let status = r.status();
                let text = r.text().await.unwrap_or_default();
                // NVIDIA Build and strict proxies reject `stream_options` with
                // a 400 naming the field — strip it once and retry untouched
                // (this is not a transient error, so it does not consume the
                // retry budget).
                if status.as_u16() == 400
                    && text.contains("stream_options")
                    && body.get("stream_options").is_some()
                {
                    if let Some(obj) = body.as_object_mut() {
                        obj.remove("stream_options");
                    }
                    continue;
                }
                // Transient rate-limit / server errors: retry twice with backoff.
                // Permanent client errors (400/401/403/404…) fail immediately.
                if (status.as_u16() == 429 || status.is_server_error()) && attempt < 2 {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(400 * 2u64.pow(attempt - 1))).await;
                    continue;
                }
                return Err(format!(
                    "API error {status}: {}",
                    truncate_chars(&text, 500)
                ));
            }
            Err(e) => {
                // Only transient transport problems retry — a bad URL or
                // builder error is permanent.
                let transient =
                    e.is_timeout() || e.is_connect() || e.is_request() || e.is_body();
                if transient && attempt < 2 {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(400 * 2u64.pow(attempt - 1))).await;
                    continue;
                }
                return Err(format!("request failed: {e}"));
            }
        }
    };

    let mut usage: Option<crate::providers::Usage> = None;
    let mut stream = resp.bytes_stream();
    let mut sse = SseBuffer::new();
    let mut saw_finish = false;

    loop {
        let next_chunk = if saw_finish {
            // Grace window for trailing usage/metadata chunks after finish_reason;
            // prevents hanging if a gateway keeps the connection open without [DONE].
            match tokio::time::timeout(Duration::from_secs(3), stream.next()).await {
                Ok(Some(c)) => Some(c),
                Ok(None) | Err(_) => break,
            }
        } else {
            // 60s inter-chunk watchdog: a server that goes silent mid-stream
            // must never hang the whole turn — surface a timeout instead.
            match tokio::time::timeout(Duration::from_secs(60), stream.next()).await {
                Ok(next) => next,
                Err(_) => {
                    return Err(
                        "stream stalled: no data from the provider for 60s".to_string(),
                    );
                }
            }
        };
        let Some(chunk) = next_chunk else { break };
        let chunk = chunk.map_err(|e| format!("stream error: {e}"))?;
        for data in sse.push(&chunk) {
            if data == "[DONE]" {
                if let Some(u) = usage {
                    tx.send(StreamEvent::Usage(u)).await.map_err(|e| e.to_string())?;
                }
                tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
                return Ok(());
            }
            let v: Value = match serde_json::from_str(&data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
                let p = u["prompt_tokens"].as_u64();
                let c = u["completion_tokens"]
                    .as_u64()
                    .or_else(|| u["output_tokens"].as_u64());
                if let (Some(p), Some(c)) = (p, c) {
                    usage = Some(crate::providers::Usage { prompt_tokens: p, completion_tokens: c });
                }
            }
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
            if let Some(text) = delta["content"].as_str()
                && !text.is_empty()
            {
                tx.send(StreamEvent::TextDelta(text.to_string()))
                    .await
                    .map_err(|e| e.to_string())?;
            }
            if let Some(tcs) = delta["tool_calls"].as_array() {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    if let Some(id) = tc["id"].as_str()
                        && !id.is_empty()
                    {
                        tx.send(StreamEvent::ToolUseStart {
                            index: idx,
                            id: id.to_string(),
                            name: tc["function"]["name"].as_str().unwrap_or_default().to_string(),
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                    if let Some(args) = tc["function"]["arguments"].as_str()
                        && !args.is_empty()
                    {
                        tx.send(StreamEvent::ToolUseDelta {
                            index: idx,
                            json_fragment: args.to_string(),
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                    }
                }
            }
            if choice["finish_reason"].as_str().is_some() {
                saw_finish = true;
            }
        }
    }
    if let Some(u) = usage {
        tx.send(StreamEvent::Usage(u)).await.map_err(|e| e.to_string())?;
    }
    tx.send(StreamEvent::Done).await.map_err(|e| e.to_string())?;
    Ok(())
}
