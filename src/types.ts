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
}

export interface TodoItem {
  content: string;
  status: "pending" | "in_progress" | "completed" | string;
  priority?: string;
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
}

export interface SessionMeta {
  id: string;
  title: string;
  cwd: string;
  created_at: string;
  updated_at: string;
  message_count: number;
}

export type ProviderKind = "anthropic" | "openai";

export interface ProviderConfig {
  name: string;
  kind: ProviderKind;
  base_url: string;
  api_key: string;
  models: string[];
}

export interface McpServerConfig {
  name: string;
  command: string;
  args: string[];
  env: Record<string, string>;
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
}

export type AgentStatus = "idle" | "running" | "waiting_permission" | "error" | "cancelled";

export interface PermissionRequest {
  id: string;
  session: string;
  tool: string;
  input: unknown;
  summary: string;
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

export interface UpdateState {
  phase: UpdatePhase;
  version?: string;
  currentVersion?: string;
  notes?: string;
  date?: string;
  progress?: number;
  downloaded?: number;
  total?: number;
  error?: string;
}
