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
    /// RFC3339 creation time — lets the UI map checkpoints to conversation
    /// turns ("restore to this message"). Absent in sessions saved before
    /// this field existed.
    #[serde(default)]
    pub created_at: Option<String>,
}

impl Message {
    pub fn new(role: Role, blocks: Vec<Block>) -> Self {
        Message {
            id: uuid::Uuid::new_v4().to_string(),
            role,
            blocks,
            created_at: Some(crate::models::now_rfc3339()),
        }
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

/// Cumulative token + rough cost accounting for a session (estimated from
/// message text, not provider billing data).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionUsage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
    /// Number of LLM requests made in this session.
    #[serde(default)]
    pub requests: u64,
    /// Breakdown per model name.
    #[serde(default)]
    pub by_model: HashMap<String, ModelUsage>,
    /// Breakdown per UTC day (YYYY-MM-DD).
    #[serde(default)]
    pub by_day: HashMap<String, ModelUsage>,
    /// Most recent individual requests, newest first (capped).
    #[serde(default)]
    pub recent: Vec<UsageEvent>,
}

/// Aggregate usage for one model (or one day).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelUsage {
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
    #[serde(default)]
    pub requests: u64,
}

/// One individual LLM request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEvent {
    pub ts: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
}

/// Rough USD per 1M tokens (input, output) by model-name prefix. Displayed as
/// an estimate in the UI; pricing changes and custom endpoints vary.
pub fn estimate_cost_usd(model: &str, prompt_tokens: u64, completion_tokens: u64) -> f64 {
    let lower = model.to_ascii_lowercase();
    let (in_rate, out_rate) = if lower.starts_with("claude-opus") || lower.starts_with("claude-3-opus") {
        (15.0, 75.0)
    } else if lower.starts_with("claude-sonnet") || lower.starts_with("claude-3-5-sonnet") || lower.starts_with("claude-3-7-sonnet") {
        (3.0, 15.0)
    } else if lower.starts_with("claude-haiku") || lower.starts_with("claude-3-haiku") || lower.starts_with("claude-3-5-haiku") {
        (0.8, 4.0)
    } else if lower.starts_with("gpt-5") || lower.starts_with("gpt-4.1") {
        (1.25, 10.0)
    } else if lower.starts_with("gpt-4o") || lower.starts_with("gpt-4-turbo") {
        (2.5, 10.0)
    } else if lower.starts_with("gpt-4") {
        (10.0, 30.0)
    } else if lower.starts_with("o1") || lower.starts_with("o3") || lower.starts_with("o4") {
        (15.0, 60.0)
    } else if lower.starts_with("deepseek") {
        (0.27, 1.1)
    } else if lower.starts_with("gemini") {
        (1.25, 10.0)
    } else if lower.starts_with("grok") {
        (3.0, 15.0)
    } else if lower.starts_with("qwen") || lower.starts_with("glm") || lower.starts_with("kimi") || lower.starts_with("minimax") {
        (0.5, 2.0)
    } else {
        (1.0, 3.0)
    };
    (prompt_tokens as f64 * in_rate + completion_tokens as f64 * out_rate) / 1_000_000.0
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
    /// Token/cost totals for this session (estimated).
    #[serde(default)]
    pub usage: SessionUsage,
    /// Archived sessions stay on disk but are dimmed/grouped in the sidebar.
    #[serde(default)]
    pub hidden: bool,
    /// Multi-project workspace: extra workspace roots the tools may touch
    /// (the primary cwd is separate and stays first in tool resolution).
    #[serde(default)]
    pub projects: Vec<String>,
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
/// `trusted` must be true before its tools are exposed or executed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub trusted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub created_at: String,
    pub updated_at: String,
    pub message_count: usize,
    pub hidden: bool,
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
            hidden: s.hidden,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Anthropic,
    Openai,
    Deepseek,
    Qwen,
    Glm,
    Gemini,
    Kimi,
    Openrouter,
    Groq,
    Together,
    Ollama,
    Lmstudio,
}

impl ProviderKind {
    /// Default API base when the user leaves base_url empty.
    pub fn default_base_url(&self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::Openai => "https://api.openai.com/v1",
            ProviderKind::Deepseek => "https://api.deepseek.com",
            ProviderKind::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            ProviderKind::Glm => "https://open.bigmodel.cn/api/paas/v4",
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            ProviderKind::Kimi => "https://api.moonshot.ai/v1",
            ProviderKind::Openrouter => "https://openrouter.ai/api/v1",
            ProviderKind::Groq => "https://api.groq.com/openai/v1",
            ProviderKind::Together => "https://api.together.xyz/v1",
            ProviderKind::Ollama => "http://localhost:11434/v1",
            ProviderKind::Lmstudio => "http://localhost:1234/v1",
        }
    }

    pub fn is_anthropic(&self) -> bool {
        matches!(self, ProviderKind::Anthropic)
    }
}

/// Declared model capabilities instead of guessing from the model name.
/// Used to gate tool definitions, image blocks and extended thinking.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    /// Send tool definitions to this endpoint.
    #[serde(default = "default_true")]
    pub tools: bool,
    /// Send image blocks / attachments to this endpoint.
    #[serde(default = "default_true")]
    pub vision: bool,
    /// Allow Anthropic extended thinking for this endpoint.
    #[serde(default = "default_true")]
    pub reasoning: bool,
}

fn default_true() -> bool {
    true
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        ProviderCapabilities { tools: true, vision: true, reasoning: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    /// Never persisted in plaintext by `store` when the OS keyring is available.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// True when a key exists (keyring or plaintext) — the literal key is
    /// never returned to the UI (write-only credential, dsh-style).
    #[serde(default)]
    pub api_key_set: bool,
    #[serde(default)]
    pub models: Vec<String>,
    /// OpenAI-compatible only: "auto" (default heuristic by model name),
    /// "max_tokens" or "max_completion_tokens" to override the request field.
    #[serde(default)]
    pub max_tokens_field: String,
    /// Capability switches for custom/local endpoints (default: all on).
    #[serde(default)]
    pub capabilities: ProviderCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    /// Tools approved for EVERY session ("Always allow (global)").
    #[serde(default)]
    pub global_grants: Vec<String>,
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
    /// Stored in the OS keyring rather than plaintext JSON when available.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub search_api_key: String,
    /// Write-only flag for the UI: a Brave key is stored (keyring) but its
    /// value is never returned to the frontend.
    #[serde(default)]
    pub search_api_key_set: bool,
    /// Substrings (case-insensitive) that block a `bash` command outright.
    #[serde(default)]
    pub command_blocklist: Vec<String>,
    /// Restricted bash mode: when non-empty, a command only runs if its first
    /// token (executable) matches one of these entries. Empty = full shell.
    #[serde(default)]
    pub bash_allowlist: Vec<String>,
    /// Allow file tools to read/write outside the session working directory.
    /// Default false: paths are confined to the workspace.
    #[serde(default)]
    pub allow_outside_workspace: bool,
    /// Canonical project paths whose `check_command` may run without asking.
    #[serde(default)]
    pub trusted_projects: Vec<String>,
    /// Model router fallback list: "provider||model" entries tried in order
    /// when the primary model call fails before producing any output.
    #[serde(default)]
    pub fallback_models: Vec<String>,
    /// Max auto-check (build/test) rounds per turn after edits (default 3).
    #[serde(default = "default_check_max_rounds")]
    pub check_max_rounds: u32,
    /// Max model steps (loop iterations) per turn before the agent must stop.
    #[serde(default = "default_max_steps")]
    pub max_steps: u32,
    /// How many times the exact same tool call may repeat in one turn before
    /// the loop guard refuses it (default 3).
    #[serde(default = "default_max_tool_repeats")]
    pub max_tool_repeats: u32,
    /// Per-turn token budget (prompt+completion, estimated). 0 = unlimited.
    #[serde(default)]
    pub max_turn_tokens: u64,
    /// Per-turn cost budget in USD (estimated). 0 = unlimited.
    #[serde(default)]
    pub max_turn_cost_usd: f64,
    /// Model router mode: "manual" (default) | "auto" | "smart".
    #[serde(default)]
    pub router_mode: String,
    /// Permission mode: "ask" (default, ask every gated tool) | "auto"
    /// (auto-approve low-risk read-only calls, ask for the rest).
    #[serde(default)]
    pub permission_mode: String,
    /// Semantic search: embeddings model on the default provider
    /// (OpenAI-compatible /embeddings). Empty = BM25 keyword search only.
    #[serde(default)]
    pub embedding_model: String,
    /// Verification Engine: after edits pass checks, run a reviewer subagent
    /// on the diff and feed blocking findings back to the agent.
    #[serde(default)]
    pub auto_review: bool,
    /// Bash sandbox: "workspace" (default — network needs a grant, no writes
    /// outside the workspace, whitelisted env, job-object process tree) |
    /// "strict" (also refuses all network) | "off".
    #[serde(default)]
    pub sandbox_mode: String,
    /// Auto-mode models per task class, "provider||model".
    #[serde(default)]
    pub router_fast: String,
    #[serde(default)]
    pub router_reasoning: String,
    #[serde(default)]
    pub router_code: String,
}

fn default_check_max_rounds() -> u32 {
    3
}

fn default_max_steps() -> u32 {
    50
}

fn default_max_tool_repeats() -> u32 {
    3
}

fn default_context_limit() -> u32 {
    128_000
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            global_grants: Vec::new(),
            permission_mode: String::new(),
            auto_review: false,
            embedding_model: String::new(),
            sandbox_mode: String::new(),
            providers: Vec::new(),
            default_provider: None,
            default_model: String::new(),
            max_tokens: 0,
            context_limit: default_context_limit(),
            thinking_budget: 0,
            mcp_servers: Vec::new(),
            agent_models: HashMap::new(),
            search_api_key: String::new(),
            search_api_key_set: false,
            command_blocklist: Vec::new(),
            bash_allowlist: Vec::new(),
            allow_outside_workspace: false,
            trusted_projects: Vec::new(),
            fallback_models: Vec::new(),
            check_max_rounds: default_check_max_rounds(),
            max_steps: default_max_steps(),
            max_tool_repeats: default_max_tool_repeats(),
            max_turn_tokens: 0,
            max_turn_cost_usd: 0.0,
            router_mode: "manual".to_string(),
            router_fast: String::new(),
            router_reasoning: String::new(),
            router_code: String::new(),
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
    /// Scoped grant key (e.g. `bash::npm test`, `edit::src/app.ts`) the user
    /// may persist instead of granting the whole tool for the session.
    pub scoped: Option<String>,
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}
