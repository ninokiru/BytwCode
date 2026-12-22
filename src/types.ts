export type Role = "user" | "assistant";

export type Block =
  | { type: "text"; text: string }
  | { type: "thinking"; thinking: string; signature?: string }
  | { type: "tool_use"; id: string; name: string; input: unknown }
  | { type: "tool_result"; tool_use_id: string; content: string; is_error: boolean }
  | { type: "image"; media_type: string; data: string };

export interface ImageAttachment {
  media_type: string;
  data: string;
}

export interface Message {
  id: string;
  role: Role;
  blocks: Block[];
  created_at?: string;
}

export interface TodoItem {
  content: string;
  status: "pending" | "in_progress" | "completed" | string;
  priority?: string;
}

export interface ModelUsage {
  prompt_tokens: number;
  completion_tokens: number;
  cost_usd: number;
  requests: number;
}

export interface UsageEvent {
  ts: string;
  model: string;
  prompt_tokens: number;
  completion_tokens: number;
  cost_usd: number;
}

export interface SessionUsage {
  prompt_tokens: number;
  completion_tokens: number;
  cost_usd: number;
  requests?: number;
  by_model?: Record<string, ModelUsage>;
  by_day?: Record<string, ModelUsage>;
  recent?: UsageEvent[];
}

export interface Session {
  id: string;
  title: string;
  cwd: string;
  created_at: string;
  updated_at: string;
  messages: Message[];
  grants: string[];
  todos?: TodoItem[];
  /** Estimated token/cost totals for this session. */
  usage?: SessionUsage;
  /** Archived sessions stay on disk but are dimmed/grouped in the sidebar. */
  hidden?: boolean;
  /** Multi-project workspace: extra roots the tools may touch. */
  projects?: string[];
}

export interface CheckpointMeta {
  id: string;
  tool: string;
  summary: string;
  paths: { path: string; existed: boolean; blob: string }[];
  created_at: string;
}

export interface SessionMeta {
  id: string;
  title: string;
  cwd: string;
  created_at: string;
  updated_at: string;
  message_count: number;
  hidden: boolean;
}

export type ProviderKind =
  | "anthropic"
  | "openai"
  | "deepseek"
  | "qwen"
  | "glm"
  | "gemini"
  | "kimi"
  | "openrouter"
  | "groq"
  | "together"
  | "ollama"
  | "lmstudio";

/** Mirror of capabilities.rs ModelCaps (snake_case serde). */
export interface ModelCaps {
  tools: boolean;
  parallel_tools: boolean;
  vision: boolean;
  reasoning: boolean;
  context_window: number;
  max_output: number;
}

/** Declared model capabilities (default: all true) for custom/local endpoints. */
export interface ProviderCapabilities {
  tools: boolean;
  vision: boolean;
  reasoning: boolean;
}

export interface QuestionRequest {
  id: string;
  session: string;
  question: string;
  choices: string[];
}

export interface DeliverableFile {
  path: string;
  status: string;
}

export interface ProviderConfig {
  api_key_set?: boolean;
  name: string;
  kind: ProviderKind;
  base_url: string;
  api_key: string;
  models: string[];
  /** OpenAI-compatible only: "auto" | "max_tokens" | "max_completion_tokens". */
  max_tokens_field?: string;
  capabilities?: ProviderCapabilities;
}

export interface McpServerConfig {
  name: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  /** Must be true before its tools are exposed or executed. */
  trusted: boolean;
}

export interface SlashCommand {
  name: string;
  description: string;
  /** "builtin" | "project" */
  source: string;
}

export interface Settings {
  providers: ProviderConfig[];
  default_provider: string | null;
  default_model: string;
  /** Max output tokens per reply. 0 = auto (Anthropic: 16384; OpenAI-compatible: omit). */
  max_tokens: number;
  /** Total context window (tokens) used to trim older history before each request. */
  context_limit: number;
  /** Extended-thinking budget for Anthropic models (tokens). 0 = off. */
  thinking_budget: number;
  /** MCP servers exposed as extra tools (`mcp__<server>__<tool>`). */
  mcp_servers: McpServerConfig[];
  /** Per-agent model override: agent name -> "provider||model". */
  agent_models: Record<string, string>;
  /** Brave Search API key for the `web_search` tool (empty = tool unavailable). */
  search_api_key: string;
  /** Write-only: a Brave Search key is stored (keyring); value never returns. */
  search_api_key_set?: boolean;
  /** Substrings (case-insensitive) that block a bash command outright. */
  command_blocklist: string[];
  /** Restricted bash mode: only allowlisted executables may run (empty = full shell). */
  bash_allowlist: string[];
  /** Allow file tools outside the session working directory (default false). */
  allow_outside_workspace: boolean;
  /** Canonical project paths whose check_command may run without asking. */
  trusted_projects: string[];
  /** Fallback models tried in order when the primary call fails: "provider||model". */
  fallback_models: string[];
  /** Max auto-check (build/test) rounds per turn after edits (default 3). */
  check_max_rounds: number;
  /** Max model steps per turn (default 50). */
  max_steps: number;
  /** Max identical tool-call repeats per turn before the loop guard (default 3). */
  max_tool_repeats: number;
  /** Per-turn token budget (estimated, 0 = unlimited). */
  max_turn_tokens: number;
  /** Per-turn cost budget in USD (estimated, 0 = unlimited). */
  max_turn_cost_usd: number;
  /** Model router: "manual" | "auto" | "smart". */
  router_mode: string;
  /** Permission mode: "ask" | "auto" (auto-approve low-risk read-only calls). */
  permission_mode: string;
  /** Verification Engine: reviewer subagent inspects the diff after edits. */
  auto_review: boolean;
  /** Bash sandbox: "off" | "workspace" (default) | "strict". */
  sandbox_mode: string;
  /** Auto-router models per class, "provider||model". */
  router_fast: string;
  router_reasoning: string;
  router_code: string;
}

export type AgentStatus = "idle" | "running" | "waiting_permission" | "error" | "cancelled";

/** Per-step context usage snapshot (agent://context-diagnostics). */
export interface ContextDiagnostics {
  session: string;
  system_tokens: number;
  tool_tokens: number;
  history_tokens: number;
  limit: number;
  output_reserve: number;
  /** % of the window the whole request is estimated to use. */
  pct: number;
  /** Messages dropped by history trimming for this step. */
  dropped: number;
}

export interface PermissionRequest {
  id: string;
  session: string;
  tool: string;
  input: unknown;
  summary: string;
  /** Scoped grant key (`bash::cmd`, `edit::path`, `project::path`) if available. */
  scoped?: string | null;
  /** Diff preview for write/edit/multi_edit before applying. */
  diff?: string | null;
}

export interface AgentInfo {
  name: string;
  description: string;
  mode: "primary" | "subagent";
}

export type UpdatePhase =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "downloading"
  | "ready"
  | "error"
  | "unsupported";

/** Mirror of updater.rs UpdateCheck (camelCase via serde). */
export interface UpdateCheck {
  available: boolean;
  currentVersion: string;
  currentTag: string;
  version: string;
  tag: string;
  notes: string;
  pubDate: string;
}

export interface UpdateState {
  phase: UpdatePhase;
  version?: string;
  tag?: string;
  currentVersion?: string;
  notes?: string;
  date?: string;
  progress?: number;
  downloaded?: number;
  total?: number;
  error?: string;
}

export interface EvalResultRow {
  name: string;
  passed: boolean;
  duration_secs: number;
  prompt_tokens: number;
  completion_tokens: number;
  error: string | null;
}
