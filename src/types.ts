export type Role = "user" | "assistant";

export type Block =
  | { type: "text"; text: string }
  | { type: "tool_use"; id: string; name: string; input: unknown }
  | { type: "tool_result"; tool_use_id: string; content: string; is_error: boolean };

export interface Message {
  id: string;
  role: Role;
  blocks: Block[];
}

export interface Session {
  id: string;
  title: string;
  cwd: string;
  created_at: string;
  updated_at: string;
  messages: Message[];
  grants: string[];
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

export interface Settings {
  providers: ProviderConfig[];
  default_provider: string | null;
  default_model: string;
}

export type AgentStatus = "idle" | "running" | "waiting_permission" | "error" | "cancelled";

export interface PermissionRequest {
  id: string;
  session: string;
  tool: string;
  input: unknown;
  summary: string;
}
