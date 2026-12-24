pub mod anthropic;
pub mod openai;

use crate::models::{Message, ProviderConfig};
use crate::tools::ToolDef;
use tokio::sync::mpsc::Sender;

/// Normalized streaming events, provider-agnostic.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    TextDelta(String),
    /// Model "thinking"/reasoning text (Anthropic thinking_delta, DeepSeek /
    /// OpenRouter reasoning_content). Shown in the UI, never stored as answer.
    ReasoningDelta(String),
    /// Anthropic `signature_delta` for the current thinking block; needed to
    /// pass the thinking block back on tool-use continuations.
    ThinkingSignatureDelta(String),
    ToolUseStart { index: usize, id: String, name: String },
    ToolUseDelta { index: usize, json_fragment: String },
    ToolUseEnd { index: usize },
    /// Real token counts as billed by the provider API (sent before Done
    /// when the provider reports usage; None otherwise → estimated).
    Usage(Usage),
    Done,
    Error(String),
}

#[derive(Debug, Clone, Copy)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_chat(
    cfg: ProviderConfig,
    model: String,
    system: String,
    messages: Vec<Message>,
    tools: Vec<ToolDef>,
    max_tokens: u32,
    thinking_budget: u32,
    tx: Sender<StreamEvent>,
) {
    // Capability registry: gate images and tool definitions instead of
    // guessing what a custom/local endpoint accepts.
    let messages = if cfg.capabilities.vision {
        messages
    } else {
        strip_images(&messages)
    };
    let tools = if cfg.capabilities.tools { tools } else { Vec::new() };
    let result = match cfg.kind {
        crate::models::ProviderKind::Anthropic => {
            anthropic::stream(
                &cfg,
                &model,
                &system,
                &messages,
                &tools,
                max_tokens,
                thinking_budget,
                &tx,
            )
            .await
        }
        // Every non-Anthropic kind is OpenAI-compatible (OpenAI, DeepSeek,
        // Qwen, GLM, Gemini, Kimi, OpenRouter, Groq, Together, Ollama,
        // LM Studio, custom).
        _ => {
            openai::stream(
                &cfg,
                &model,
                &system,
                &messages,
                &tools,
                max_tokens,
                thinking_budget,
                &tx,
            )
            .await
        }
    };
    if let Err(e) = result {
        let _ = tx.send(StreamEvent::Error(e)).await;
    }
}

/// Removes `Block::Image` attachments for endpoints without vision support.
fn strip_images(messages: &[Message]) -> Vec<Message> {
    messages
        .iter()
        .map(|m| Message {
            id: m.id.clone(),
            role: m.role,
            blocks: m
                .blocks
                .iter()
                .filter(|b| !matches!(b, crate::models::Block::Image { .. }))
                .cloned()
                .collect(),
            created_at: m.created_at.clone(),
        })
        .collect()
}

/// Accumulates raw bytes and yields complete SSE `data:` payload strings.
pub struct SseBuffer {
    buf: String,
}

impl SseBuffer {
    pub fn new() -> Self {
        SseBuffer { buf: String::new() }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        // Normalize CRLF → LF first: SSE servers legally use "\r\n\r\n" as the
        // event delimiter, which does NOT contain a "\n\n" substring — without
        // normalization the buffer never emits and the stream looks dead.
        let chunk_str = String::from_utf8_lossy(chunk).replace("\r\n", "\n");
        self.buf.push_str(&chunk_str);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.find("\n\n") {
            let event: String = self.buf.drain(..pos + 2).collect();
            for line in event.lines() {
                let line = line.trim();
                if let Some(data) = line.strip_prefix("data:") {
                    out.push(data.trim_start().to_string());
                }
            }
        }
        out
    }
}

pub fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| format!("http client: {e}"))
}

/// Non-streaming requests must always carry an overall timeout so a silent
/// server can never hang the caller (connect_timeout alone only bounds the
/// TCP handshake). Streaming callers manage their own per-chunk timeouts.
pub fn http_client_with_timeout(secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(secs))
        .build()
        .map_err(|e| format!("http client: {e}"))
}
