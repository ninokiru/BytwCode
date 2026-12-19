use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text { text: String },
    /// Anthropic extended-thinking block, stored in history so it can be sent
    /// back unchanged (with its signature) on tool-use continuations.
    Thinking { thinking: String, signature: String },
    ToolUse { id: String, name: String, input: Value },
    ToolResult { tool_use_id: String, content: String, is_error: bool },
    /// Inline image attachment (base64, no data: prefix).
    Image { media_type: String, data: String },
}

impl Block {
    pub fn text(s: impl Into<String>) -> Self {
        Block::Text { text: s.into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub blocks: Vec<Block>,
}

impl Message {
    pub fn new(role: Role, blocks: Vec<Block>) -> Self {
        Message { id: uuid::Uuid::new_v4().to_string(), role, blocks }
    }

    pub fn text_of(&self) -> String {
        self.blocks
            .iter()
            .filter_map(|b| match b {
                Block::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_tool_results_only(&self) -> bool {
        !self.blocks.is_empty() && self.blocks.iter().all(|b| matches!(b, Block::ToolResult { .. }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub created_at: String,
    pub updated_at: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub grants: Vec<String>,
    /// Task list maintained by the `todo_write` tool (persisted with the session).
    #[serde(default)]
    pub todos: Vec<TodoItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    /// pending | in_progress | completed
    #[serde(default = "default_todo_status")]
    pub status: String,
    /// high | medium | low
    #[serde(default = "default_priority")]
    pub priority: String,
}

fn default_todo_status() -> String {
    "pending".into()
}

fn default_priority() -> String {
    "medium".into()
}

/// An image attached to a user message (base64, no `data:` prefix).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageAttachment {
    #[serde(default = "default_media_type")]
    pub media_type: String,
    pub data: String,
}

fn default_media_type() -> String {
    "image/png".into()
}

/// External MCP server launched over stdio (JSON-RPC, newline-delimited).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: usize,
}

impl From<&Session> for SessionMeta {
    fn from(s: &Session) -> Self {
        SessionMeta {
            id: s.id.clone(),
            title: s.title.clone(),
            cwd: s.cwd.clone(),
            created_at: s.created_at.clone(),
            updated_at: s.updated_at.clone(),
            message_count: s.messages.len(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Anthropic,
    Openai,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub default_provider: Option<String>,
    #[serde(default)]
    pub default_model: String,
    /// Max output tokens per reply. 0 = auto (Anthropic: 16384; OpenAI-compatible: omit).
    #[serde(default)]
    pub max_tokens: u32,
    /// Total context window (tokens) used to trim older history before each request.
    #[serde(default = "default_context_limit")]
    pub context_limit: u32,
    /// Extended-thinking budget for Anthropic models (tokens). 0 = off.
    #[serde(default)]
    pub thinking_budget: u32,
    /// MCP servers to expose as extra tools (`mcp__<server>__<tool>`).
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    /// Per-agent model override: agent name -> "provider||model".
    #[serde(default)]
    pub agent_models: HashMap<String, String>,
    /// Brave Search API key for the `web_search` tool (empty = tool unavailable).
    #[serde(default)]
    pub search_api_key: String,
}

fn default_context_limit() -> u32 {
    128_000
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            providers: Vec::new(),
            default_provider: None,
            default_model: String::new(),
            max_tokens: 0,
            context_limit: default_context_limit(),
            thinking_budget: 0,
            mcp_servers: Vec::new(),
            agent_models: HashMap::new(),
            search_api_key: String::new(),
        }
    }
}

/// Decision coming back from the UI for a permission request.
#[derive(Debug, Clone, Copy)]
pub struct PermDecision {
    pub approve: bool,
    pub always: bool,
}

/// A pending permission request waiting for the UI to answer.
pub struct PendingPermission {
    pub tx: tokio::sync::oneshot::Sender<PermDecision>,
    pub session_id: String,
    pub tool: String,
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}
