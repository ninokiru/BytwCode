import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT } from "../store";
import { Icon, type IconName } from "./Icon";
import { Select } from "./Select";
import type { ProviderConfig, ProviderKind, Settings } from "../types";
import { nextThinkLevel } from "../store";
import { UpdatePanel } from "./UpdateUI";
import { clearDiagnostics, formatDiagnosticsReport, subscribeDiagnostics, type DiagnosticEntry } from "../utils/diagnostics";

type SettingsTab = "general" | "appearance" | "shortcuts" | "snapshots" | "providers" | "generation" | "integrations" | "mcp" | "skills" | "scheduled" | "source" | "storage" | "connections" | "archive" | "security" | "router" | "diagnostics" | "updates";

const PRESETS: Record<ProviderKind, { placeholder: string; hint: string }> = {
  anthropic: {
    placeholder: "https://api.anthropic.com",
    hint: "Claude API — key from console.anthropic.com",
  },
  openai: {
    placeholder: "https://api.openai.com/v1",
    hint: "OpenAI API — platform.openai.com",
  },
  deepseek: {
    placeholder: "https://api.deepseek.com",
    hint: "DeepSeek — deepseek-chat / deepseek-reasoner",
  },
  qwen: {
    placeholder: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    hint: "Qwen via Alibaba DashScope (OpenAI-compatible mode)",
  },
  glm: {
    placeholder: "https://open.bigmodel.cn/api/paas/v4",
    hint: "GLM via Zhipu — glm-4-flash is free",
  },
  gemini: {
    placeholder: "https://generativelanguage.googleapis.com/v1beta/openai",
    hint: "Gemini via its OpenAI-compatible endpoint",
  },
  kimi: {
    placeholder: "https://api.moonshot.ai/v1",
    hint: "Kimi via Moonshot AI",
  },
  openrouter: {
    placeholder: "https://openrouter.ai/api/v1",
    hint: "OpenRouter — one key, 300+ models (type any model id)",
  },
  groq: {
    placeholder: "https://api.groq.com/openai/v1",
    hint: "Groq — free tier, very fast (Llama, Qwen, GPT-OSS)",
  },
  together: {
    placeholder: "https://api.together.xyz/v1",
    hint: "Together AI — open models hosted (Llama, Qwen, DeepSeek…)",
  },
  ollama: {
    placeholder: "http://localhost:11434/v1",
    hint: "Ollama local — no API key needed; type a pulled model name",
  },
  lmstudio: {
    placeholder: "http://localhost:1234/v1",
    hint: "LM Studio local — no API key needed",
  },
};

const KIND_OPTIONS: { value: ProviderKind; label: string }[] = [
  { value: "anthropic", label: "Anthropic (Claude)" },
  { value: "openai", label: "OpenAI (GPT)" },
  { value: "deepseek", label: "DeepSeek" },
  { value: "qwen", label: "Qwen (Alibaba)" },
  { value: "glm", label: "GLM (Zhipu)" },
  { value: "gemini", label: "Gemini (Google)" },
  { value: "kimi", label: "Kimi (Moonshot)" },
  { value: "openrouter", label: "OpenRouter" },
  { value: "groq", label: "Groq" },
  { value: "together", label: "Together AI" },
  { value: "ollama", label: "Ollama (local)" },
  { value: "lmstudio", label: "LM Studio (local)" },
];

interface QuickPreset {
  label: string;
  name: string;
  kind: ProviderKind;
  base_url: string;
  api_key: string;
  models: string[];
}

const QUICK_PRESETS: QuickPreset[] = [
  { label: "Claude", name: "Anthropic", kind: "anthropic", base_url: "https://api.anthropic.com", api_key: "", models: ["claude-sonnet-4-5", "claude-opus-4-1", "claude-sonnet-4-0", "claude-opus-4-0", "claude-haiku-4-5", "claude-3-7-sonnet-latest"] },
  { label: "OpenAI", name: "OpenAI", kind: "openai", base_url: "https://api.openai.com/v1", api_key: "", models: ["gpt-5.1", "gpt-5", "gpt-5-mini", "gpt-5-nano", "gpt-4.1", "gpt-4.1-mini", "o4-mini", "o3"] },
  { label: "DeepSeek", name: "DeepSeek", kind: "openai", base_url: "https://api.deepseek.com", api_key: "", models: ["deepseek-chat", "deepseek-reasoner"] },
  { label: "Qwen", name: "Qwen (DashScope)", kind: "openai", base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", api_key: "", models: ["qwen3-coder-plus", "qwen3-coder-flash", "qwen3-max", "qwen-max", "qwen-plus", "qwen3-vl-plus", "qwq-plus"] },
  { label: "GLM", name: "GLM (Zhipu)", kind: "openai", base_url: "https://open.bigmodel.cn/api/paas/v4", api_key: "", models: ["glm-4.6", "glm-4.5", "glm-4.5-air", "glm-4.5-flash", "glm-4.5v", "glm-4-flash"] },
  { label: "Kimi", name: "Kimi (Moonshot)", kind: "openai", base_url: "https://api.moonshot.ai/v1", api_key: "", models: ["kimi-k2-0905-preview", "kimi-k2-thinking", "kimi-k2-turbo-preview", "moonshot-v1-128k"] },
  { label: "MiniMax", name: "MiniMax", kind: "openai", base_url: "https://api.minimax.io/v1", api_key: "", models: ["MiniMax-M2", "MiniMax-M1", "MiniMax-Text-01"] },
  { label: "NVIDIA Build", name: "NVIDIA Build", kind: "openai", base_url: "https://integrate.api.nvidia.com/v1", api_key: "", models: ["nvidia/llama-3.3-nemotron-super-49b-v1.5", "nvidia/llama-3.1-nemotron-ultra-253b-v1", "nvidia/nemotron-nano-9b-v2", "deepseek-ai/deepseek-r1", "moonshotai/kimi-k2-instruct", "z-ai/glm4.7", "qwen/qwen3-coder-480b-a35b-instruct"] },
  { label: "Gemini", name: "Gemini", kind: "openai", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", api_key: "", models: ["gemini-2.5-pro", "gemini-2.5-flash", "gemini-2.5-flash-lite"] },
  { label: "xAI", name: "xAI (Grok)", kind: "openai", base_url: "https://api.x.ai/v1", api_key: "", models: ["grok-4", "grok-4-fast-reasoning", "grok-3", "grok-3-mini", "grok-code-fast-1"] },
  { label: "Mistral", name: "Mistral", kind: "openai", base_url: "https://api.mistral.ai/v1", api_key: "", models: ["codestral-latest", "devstral-medium-latest", "devstral-small-latest", "mistral-large-latest", "magistral-medium-latest"] },
  { label: "Cohere", name: "Cohere", kind: "openai", base_url: "https://api.cohere.ai/compatibility/v1", api_key: "", models: ["command-a-03-2025", "command-r-plus-08-2024", "command-r7b-12-2024"] },
  { label: "OpenRouter", name: "OpenRouter", kind: "openai", base_url: "https://openrouter.ai/api/v1", api_key: "", models: ["anthropic/claude-sonnet-4.5", "openai/gpt-5", "google/gemini-2.5-pro", "deepseek/deepseek-r1", "deepseek/deepseek-chat-v3.1", "moonshotai/kimi-k2", "z-ai/glm-4.6", "minimax/minimax-m2", "nvidia/llama-3.3-nemotron-super-49b-v1.5", "qwen/qwen3-coder"] },
  { label: "Groq", name: "Groq", kind: "openai", base_url: "https://api.groq.com/openai/v1", api_key: "", models: ["llama-3.3-70b-versatile", "qwen/qwen3-32b", "openai/gpt-oss-120b", "moonshotai/kimi-k2-instruct"] },
  { label: "Fireworks", name: "Fireworks AI", kind: "openai", base_url: "https://api.fireworks.ai/inference/v1", api_key: "", models: ["accounts/fireworks/models/kimi-k2-instruct", "accounts/fireworks/models/deepseek-v3", "accounts/fireworks/models/qwen3-coder-480b-a35b-instruct"] },
  { label: "Together", name: "Together", kind: "openai", base_url: "https://api.together.xyz/v1", api_key: "", models: ["deepseek-ai/DeepSeek-V3.1", "Qwen/Qwen3-Coder-480B-A35B-Instruct-FP8", "moonshotai/Kimi-K2-Instruct", "zai-org/GLM-4.5-Air-FP8"] },
  { label: "Cerebras", name: "Cerebras", kind: "openai", base_url: "https://api.cerebras.ai/v1", api_key: "", models: ["qwen-3-coder-480b", "qwen-3-235b-a22b", "llama-3.3-70b", "gpt-oss-120b"] },
  { label: "SambaNova", name: "SambaNova", kind: "openai", base_url: "https://api.sambanova.ai/v1", api_key: "", models: ["DeepSeek-V3-0324", "DeepSeek-R1", "Meta-Llama-3.3-70B-Instruct", "Qwen3-32B"] },
  { label: "DeepInfra", name: "DeepInfra", kind: "openai", base_url: "https://api.deepinfra.com/v1/openai", api_key: "", models: ["deepseek-ai/DeepSeek-V3", "moonshotai/Kimi-K2-Instruct", "Qwen/Qwen3-Coder-480B-A35B-Instruct", "zai-org/GLM-4.5"] },
  { label: "HuggingFace", name: "HuggingFace Router", kind: "openai", base_url: "https://router.huggingface.co/v1", api_key: "", models: ["moonshotai/Kimi-K2-Instruct", "zai-org/GLM-4.6", "deepseek-ai/DeepSeek-R1", "Qwen/Qwen3-Coder-480B-A35B-Instruct"] },
  { label: "Novita", name: "Novita AI", kind: "openai", base_url: "https://api.novita.ai/v3/openai", api_key: "", models: ["deepseek/deepseek-v3", "moonshotai/kimi-k2-instruct", "minimaxai/minimax-m2", "zai-org/glm-4.6"] },
  { label: "Z.ai", name: "Z.ai (GLM Global)", kind: "openai", base_url: "https://api.z.ai/api/paas/v4", api_key: "", models: ["glm-4.6", "glm-4.5", "glm-4.5-air", "glm-4.5-flash"] },
  { label: "SiliconFlow", name: "SiliconFlow", kind: "openai", base_url: "https://api.siliconflow.cn/v1", api_key: "", models: ["deepseek-ai/DeepSeek-V3", "deepseek-ai/DeepSeek-R1", "Qwen/Qwen3-Coder-30B-A3B-Instruct", "zai-org/GLM-4.5"] },
  { label: "Perplexity", name: "Perplexity", kind: "openai", base_url: "https://api.perplexity.ai", api_key: "", models: ["sonar-pro", "sonar-reasoning-pro", "sonar"] },
  { label: "Chutes", name: "Chutes AI", kind: "openai", base_url: "https://llm.chutes.ai/v1", api_key: "", models: ["deepseek-ai/DeepSeek-V3", "deepseek-ai/DeepSeek-R1", "moonshotai/Kimi-K2-Instruct"] },
  { label: "Nebius", name: "Nebius AI Studio", kind: "openai", base_url: "https://api.studio.nebius.com/v1", api_key: "", models: ["deepseek-ai/DeepSeek-V3", "Qwen/Qwen3-Coder-480B-A35B-Instruct", "nvidia/Llama-3.3-Nemotron-Super-49B-v1.5"] },
  { label: "Ollama", name: "Ollama (local)", kind: "openai", base_url: "http://localhost:11434/v1", api_key: "", models: ["qwen3-coder:30b", "qwen3:14b", "qwen3:8b", "llama3.2", "deepseek-r1:8b", "devstral:24b", "gemma3:12b"] },
  { label: "LM Studio", name: "LM Studio (local)", kind: "openai", base_url: "http://localhost:1234/v1", api_key: "", models: [] },
  { label: "vLLM", name: "vLLM (local)", kind: "openai", base_url: "http://localhost:8000/v1", api_key: "", models: [] },
  { label: "SGLang", name: "SGLang (local)", kind: "openai", base_url: "http://localhost:30000/v1", api_key: "", models: [] },
  { label: "llama.cpp", name: "llama.cpp (local)", kind: "openai", base_url: "http://localhost:8080/v1", api_key: "", models: [] },
  { label: "LocalAI", name: "LocalAI (local)", kind: "openai", base_url: "http://localhost:8080/v1", api_key: "", models: [] },
  { label: "Jan", name: "Jan (local)", kind: "openai", base_url: "http://localhost:1337/v1", api_key: "", models: [] },
  { label: "KoboldCpp", name: "KoboldCpp (local)", kind: "openai", base_url: "http://localhost:5001/v1", api_key: "", models: [] },
];

interface McpDraft {
  name: string;
  command: string;
  args: string;
  env: string;
  trusted: boolean;
  showEnv?: boolean;
}

/** Quote-aware CSV parser so values wrapped in "..." can safely contain commas. */
function parseCsv(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  let inQuotes = false;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === '"' && (i === 0 || s[i - 1] !== "\\")) {
      inQuotes = !inQuotes;
      continue;
    }
    if (ch === "," && !inQuotes) {
      const trimmed = cur.trim();
      if (trimmed) out.push(trimmed);
      cur = "";
      continue;
    }
    cur += ch;
  }
  const last = cur.trim();
  if (last) out.push(last);
  return out;
}

function parseEnv(s: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const part of parseCsv(s)) {
    const eq = part.indexOf("=");
    if (eq <= 0) continue;
    const key = part.slice(0, eq).trim();
    const value = part.slice(eq + 1).trim();
    if (key) env[key] = value;
  }
  return env;
}

function formatModelsInput(models: string[]): string {
  return (Array.isArray(models) ? models : []).join(", ");
}

export function SettingsModal() {
  const t = useT();
  const settings = useStore((s) => s.settings);
  const agents = useStore((s) => s.agents);
  const saveSettings = useStore((s) => s.saveSettings);
  const closeSettings = useStore((s) => s.closeSettings);
  const theme = useStore((s) => s.theme);
  const toggleTheme = useStore((s) => s.toggleTheme);
  const lang = useStore((s) => s.lang);
  const toggleLang = useStore((s) => s.toggleLang);
  const fontScale = useStore((s) => s.fontScale);
  const setFontScale = useStore((s) => s.setFontScale);
  const sendOnEnter = useStore((s) => s.sendOnEnter);
  const setSendOnEnter = useStore((s) => s.setSendOnEnter);
  const reducedMotion = useStore((s) => s.reducedMotion);
  const setReducedMotion = useStore((s) => s.setReducedMotion);
  const thinkLevel = useStore((s) => s.thinkLevel);
  const setThinkLevel = useStore((s) => s.setThinkLevel);
  const [diagLogs, setDiagLogs] = useState<DiagnosticEntry[]>([]);
  const [copiedReport, setCopiedReport] = useState(false);
  const [navQuery, setNavQuery] = useState("");
  const [localToggles, setLocalToggles] = useState<Record<string, boolean>>(() => {
    try { return JSON.parse(localStorage.getItem("bytw.extToggles") || "{}"); } catch { return {}; }
  });
  const flipToggle = (key: string) => setLocalToggles((prev) => { const next = { ...prev, [key]: !prev[key] }; try { localStorage.setItem("bytw.extToggles", JSON.stringify(next)); } catch {} return next; });

  useEffect(() => {
    return subscribeDiagnostics(setDiagLogs);
  }, []);

  const [tab, setTab] = useState<SettingsTab>("providers");
  const [draft, setDraft] = useState<Settings>(() =>
    settings
      ? JSON.parse(JSON.stringify(settings))
      : {
          providers: [],
          default_provider: null,
          default_model: "",
          max_tokens: 0,
          context_limit: 128000,
          thinking_budget: 0,
          mcp_servers: [],
          agent_models: {},
          search_api_key: "",
          command_blocklist: [],
          bash_allowlist: [],
          allow_outside_workspace: false,
          trusted_projects: [],
          fallback_models: [],
          check_max_rounds: 3,
          max_steps: 50,
          max_tool_repeats: 3,
          max_turn_tokens: 0,
          max_turn_cost_usd: 0,
          router_mode: "manual",
          permission_mode: "ask",
          router_fast: "",
          router_reasoning: "",
          router_code: "",
        },
  );
  // Keep raw text per provider row while typing so commas and spaces work naturally.
  const [modelsRaw, setModelsRaw] = useState<string[]>(() =>
    (settings?.providers ?? []).map((p) => formatModelsInput(p.models)),
  );
  const [mcp, setMcp] = useState<McpDraft[]>(() =>
    (settings?.mcp_servers ?? []).map((m) => ({
      name: m.name ?? "",
      command: m.command ?? "",
      args: (m.args ?? []).map((a) => (a.includes(",") ? `"${a}"` : a)).join(", "),
      env: Object.entries(m.env ?? {})
        .map(([k, v]) => {
          const kv = `${k}=${v}`;
          return kv.includes(",") ? `"${kv}"` : kv;
        })
        .join(", "),
      trusted: !!m.trusted,
      showEnv: false,
    })),
  );
  const [error, setError] = useState<string | null>(null);
  const [modelPick, setModelPick] = useState<{ idx: number; options: string[]; picked: Set<string>; query: string } | null>(null);
  const [envDetected, setEnvDetected] = useState<Record<string, boolean>>({});
  const [testState, setTestState] = useState<Record<string, string>>({});
  const [testingName, setTestingName] = useState<string | null>(null);
  const [fetchingIdx, setFetchingIdx] = useState<number | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeSettings();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [closeSettings]);

  useEffect(() => {
    if (!settings) return;
    const ENV: Record<string, string[]> = {
      anthropic: ["ANTHROPIC_API_KEY"],
      openai: ["OPENAI_API_KEY"],
      deepseek: ["DEEPSEEK_API_KEY"],
      qwen: ["DASHSCOPE_API_KEY", "QWEN_API_KEY"],
      glm: ["ZHIPUAI_API_KEY"],
      gemini: ["GEMINI_API_KEY", "GOOGLE_API_KEY"],
      kimi: ["MOONSHOT_API_KEY"],
      openrouter: ["OPENROUTER_API_KEY"],
      groq: ["GROQ_API_KEY"],
      together: ["TOGETHER_API_KEY"],
      ollama: [],
      lmstudio: [],
    };
    const names = [...new Set(settings.providers.flatMap((p) => ENV[p.kind] ?? []))];
    if (names.length === 0) return;
    invoke<boolean[]>("check_env_credentials", { names })
      .then((res) => {
        const map: Record<string, boolean> = {};
        names.forEach((n, i) => (map[n] = !!res[i]));
        setEnvDetected(map);
      })
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings?.providers.length]);

  if (!settings) return null;

  const isProviderUnsaved = (p: ProviderConfig, idx: number): boolean => {
    const saved = settings.providers.find((sp) => sp.name === p.name.trim());
    if (!saved) return true;
    return (
      saved.kind !== p.kind ||
      saved.base_url !== p.base_url ||
      saved.api_key !== p.api_key ||
      JSON.stringify(saved.models) !==
        JSON.stringify(
          (modelsRaw[idx] ?? "")
            .split(",")
            .map((m) => m.trim())
            .filter(Boolean),
        )
    );
  };

  const runTest = async (p: ProviderConfig, idx: number) => {
    const name = p.name.trim();
    if (!name) {
      setError(t.errName);
      return;
    }
    if (isProviderUnsaved(p, idx)) {
      setTestState((s) => ({ ...s, [name]: t.testSaveFirst }));
      return;
    }
    setTestingName(name);
    try {
      const res = await invoke<string>("test_provider", { name });
      setTestState((s) => ({ ...s, [name]: res }));
    } catch (e) {
      setTestState((s) => ({ ...s, [name]: String(e) }));
    } finally {
      setTestingName(null);
    }
  };

  const runFetchModels = async (p: ProviderConfig, idx: number) => {
    const name = p.name.trim() || `provider-${idx}`;
    setFetchingIdx(idx);
    try {
      const ids = await invoke<string[]>("fetch_models", {
        baseUrl: p.base_url,
        apiKey: p.api_key,
        kind: p.kind,
      });
      if (ids.length === 0) {
        setTestState((s) => ({ ...s, [name]: "No models returned by endpoint." }));
      } else {
        const current = new Set(p.models);
        setModelPick({ idx, options: ids, picked: current, query: "" });
        setTestState((s) => ({ ...s, [name]: `Fetched ${ids.length} models — pick the ones to add.` }));
      }
    } catch (e) {
      setTestState((s) => ({ ...s, [name]: String(e) }));
    } finally {
      setFetchingIdx(null);
    }
  };

  const names = draft.providers.map((p) => p.name.trim());

  const updateProvider = (i: number, patch: Partial<ProviderConfig>) => {
    setDraft((d) => ({
      ...d,
      providers: d.providers.map((p, j) => (j === i ? { ...p, ...patch } : p)),
    }));
  };

  const updateMcp = (i: number, patch: Partial<McpDraft>) => {
    setMcp((prev) => prev.map((m, j) => (j === i ? { ...m, ...patch } : m)));
  };

  const setAgentModel = (agentName: string, value: string) => {
    setDraft((d) => {
      const next: Record<string, string> = { ...(d.agent_models ?? {}) };
      if (value) next[agentName] = value;
      else delete next[agentName];
      return { ...d, agent_models: next };
    });
  };

  const parsedProviders = draft.providers.map((p, i) => ({
    ...p,
    name: names[i],
    models: (modelsRaw[i] ?? formatModelsInput(p.models))
      .split(",")
      .map((m) => m.trim())
      .filter(Boolean),
  }));

  const save = async () => {
    if (names.some((n) => !n)) {
      setTab("providers");
      setError(t.errName);
      return;
    }
    if (new Set(names).size !== names.length) {
      setTab("providers");
      setError(t.errUnique);
      return;
    }
    const mcpRows = mcp
      .map((m) => ({
        name: m.name.trim(),
        command: m.command.trim(),
        args: m.args,
        env: m.env,
        trusted: m.trusted,
      }))
      .filter((m) => m.name || m.command);
    if (mcpRows.some((m) => !m.name || !m.command)) {
      setTab("mcp");
      setError(t.errMcp);
      return;
    }
    const clean: Settings = {
      ...draft,
      providers: parsedProviders,
      thinking_budget: Math.max(0, Math.floor(Number(draft.thinking_budget) || 0)),
      context_limit: Math.max(4000, Math.floor(Number(draft.context_limit) || 128000)),
      max_tokens: Math.max(0, Math.floor(Number(draft.max_tokens) || 0)),
      search_api_key: (draft.search_api_key ?? "").trim(),
      mcp_servers: mcpRows.map((m) => ({
        name: m.name,
        command: m.command,
        args: parseCsv(m.args),
        env: parseEnv(m.env),
        trusted: m.trusted,
      })),
      command_blocklist: (draft.command_blocklist ?? [])
        .map((x) => x.trim())
        .filter(Boolean),
      bash_allowlist: (draft.bash_allowlist ?? [])
        .map((x) => x.trim())
        .filter(Boolean),
      allow_outside_workspace: !!draft.allow_outside_workspace,
      trusted_projects: draft.trusted_projects ?? [],
      fallback_models: (draft.fallback_models ?? [])
        .map((x) => x.trim())
        .filter(Boolean),
      check_max_rounds: Math.max(1, Math.floor(Number(draft.check_max_rounds) || 3)),
      max_steps: Math.max(10, Math.floor(Number(draft.max_steps) || 50)),
      max_tool_repeats: Math.max(1, Math.floor(Number(draft.max_tool_repeats) || 3)),
      max_turn_tokens: Math.max(0, Math.floor(Number(draft.max_turn_tokens) || 0)),
      max_turn_cost_usd: Math.max(0, Number(draft.max_turn_cost_usd) || 0),
      router_mode: draft.router_mode || "manual",
      permission_mode: draft.permission_mode || "ask",
      router_fast: (draft.router_fast ?? "").trim(),
      router_reasoning: (draft.router_reasoning ?? "").trim(),
      router_code: (draft.router_code ?? "").trim(),
      agent_models: Object.fromEntries(
        Object.entries(draft.agent_models ?? {}).filter(([, v]) => !!v),
      ),
    };
    if (clean.default_provider && !names.includes(clean.default_provider)) {
      clean.default_provider = null;
      clean.default_model = "";
    }
    setError(null);
    await saveSettings(clean);
  };

  const modelPairs = cleanModels(parsedProviders);

  const addPreset = (p: QuickPreset) => {
    let name = p.name;
    let n = 2;
    while (draft.providers.some((x) => x.name === name)) {
      name = `${p.name} ${n++}`;
    }
    setDraft((d) => ({
      ...d,
      providers: [
        ...d.providers,
        {
          name,
          kind: p.kind,
          base_url: p.base_url,
          api_key: p.api_key,
          models: p.models,
          capabilities: { tools: true, vision: true, reasoning: true },
        },
      ],
    }));
    setModelsRaw((prev) => [...prev, formatModelsInput(p.models)]);
  };

  const subagents = agents.filter((a) => a.mode === "subagent");

  const errCount = diagLogs.filter((d) => d.level === "error").length;
  const tabs: { id: SettingsTab; label: string; icon: IconName; badge?: number }[] = [
    { id: "general", label: lang === "vi" ? "General" : "General", icon: "sliders" },
    { id: "appearance", label: "Appearance", icon: "palette" },
    { id: "shortcuts", label: "Keybindings", icon: "keyboard" },
    { id: "snapshots", label: "SnapShots", icon: "camera" },
    { id: "providers", label: "Providers", icon: "bot" },
    { id: "generation", label: lang === "vi" ? "Generation" : "Generation", icon: "cpu" },
    { id: "integrations", label: "Integrations", icon: "grid" },
    { id: "mcp", label: "Plugins / MCP", icon: "plug" },
    { id: "skills", label: "Skills", icon: "sparkles" },
    { id: "scheduled", label: "Scheduled Tasks", icon: "calendar" },
    { id: "source", label: "Source Control", icon: "branch" },
    { id: "storage", label: "Storage", icon: "database" },
    { id: "connections", label: "Connections", icon: "link" },
    { id: "archive", label: "Archive", icon: "archive" },
    { id: "security", label: t.tabSecurity, icon: "shield" },
    { id: "router", label: "Router", icon: "zap" },
    { id: "diagnostics", label: lang === "vi" ? "Diagnostics" : "Diagnostics", icon: "bug", badge: errCount },
    { id: "updates", label: t.tabUpdates, icon: "refresh" },
  ];
  const visibleTabs = navQuery.trim()
    ? tabs.filter((item) => item.label.toLowerCase().includes(navQuery.trim().toLowerCase()))
    : tabs;

  return (
    <div className="overlay" onClick={closeSettings}>
      <div className="modal settings-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <div className="modal-title">
            <Icon name="gear" size={17} /> {t.settings}
          </div>
          <button type="button" className="icon-btn" onClick={closeSettings} aria-label={t.close}>
            <Icon name="close" size={16} />
          </button>
        </div>

        <div className="settings-layout">
          <nav className="settings-nav" aria-label={t.settings}>
            <div className="settings-search">
              <Icon name="search" size={14} />
              <input
                value={navQuery}
                onChange={(e) => setNavQuery(e.target.value)}
                placeholder={lang === "vi" ? "Search" : "Search"}
              />
              <span className="search-kbd">/</span>
            </div>
            {visibleTabs.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`settings-nav-btn${tab === item.id ? " active" : ""}`}
                onClick={() => setTab(item.id)}
              >
                <Icon name={item.icon} size={15} />
                <span>{item.label}</span>
                {item.badge != null && item.badge > 0 && <span className="nav-badge">{item.badge}</span>}
              </button>
            ))}
          </nav>

          <div className="settings-scroll">
            {tab === "general" && (
              <>
                <div className="section-label">{lang === "vi" ? "Giao diện & Trải nghiệm" : "Appearance & Experience"}</div>
                <div className="provider-card">
                  <div className="setting-row-between">
                    <span>{lang === "vi" ? "Chế độ màu" : "Color theme"}</span>
                    <button type="button" className="ghost" onClick={toggleTheme}>
                      <Icon name={theme === "dark" ? "sun" : "moon"} size={14} />
                      <span>{theme === "dark" ? "Dark" : "Light"}</span>
                    </button>
                  </div>
                  <div className="setting-row-between">
                    <span>{t.language}</span>
                    <button type="button" className="ghost" onClick={toggleLang}>
                      <span>{lang === "vi" ? "Tiếng Việt (VI)" : "English (EN)"}</span>
                    </button>
                  </div>
                  <div className="setting-row-between">
                    <span>{lang === "vi" ? "Cỡ chữ" : "Font size"}</span>
                    <div className="agent-seg">
                      {(["compact", "normal", "comfort"] as const).map((sc) => (
                        <button
                          key={sc}
                          type="button"
                          className={`agent-seg-btn${fontScale === sc ? " active" : ""}`}
                          onClick={() => setFontScale(sc)}
                        >
                          {sc === "compact" ? "S" : sc === "normal" ? "M" : "L"}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="setting-row-between">
                    <span>{t.thinkTitle} (Ctrl+Shift+T)</span>
                    <div className="think-wrap">
                      <button
                        type="button"
                        className={`think-max-btn${thinkLevel !== "auto" && thinkLevel !== "off" ? " active" : ""}`}
                        onClick={() =>
                          setThinkLevel(
                            thinkLevel === "max"
                              ? "off"
                              : thinkLevel === "off"
                                ? "medium"
                                : thinkLevel === "medium"
                                  ? "high"
                                  : thinkLevel === "high"
                                    ? "max"
                                    : thinkLevel === "auto"
                                      ? "off"
                                      : "auto",
                          )}
                      >
                        <Icon name="sparkles" size={14} />
                        <span>{thinkLevel === "auto" ? t.thinkAuto : t[`think${thinkLevel[0].toUpperCase()}${thinkLevel.slice(1)}` as "thinkOff" | "thinkLow" | "thinkMedium" | "thinkHigh" | "thinkMax" | "thinkUltra"]}</span>
                      </button>
                    </div>
                  </div>
                </div>
                <div className="provider-card">
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={sendOnEnter}
                      onChange={(e) => setSendOnEnter(e.target.checked)}
                    />
                    <span>{lang === "vi" ? "Nhấn Enter để gửi tin nhắn (tắt: Ctrl+Enter)" : "Press Enter to send (off: Ctrl+Enter)"}</span>
                  </label>
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={reducedMotion}
                      onChange={(e) => setReducedMotion(e.target.checked)}
                    />
                    <span>{lang === "vi" ? "Giảm hiệu ứng chuyển động" : "Reduce motion animations"}</span>
                  </label>
                </div>
              </>
            )}

            {tab === "providers" && (
              <>
                <div className="section-label">{t.providersSection}</div>
                <div className="preset-row">
                  {QUICK_PRESETS.map((p) => (
                    <button
                      key={p.label}
                      type="button"
                      className="preset-chip"
                      onClick={() => addPreset(p)}
                    >
                      <Icon name="plus" size={11} /> {p.label}
                    </button>
                  ))}
                </div>
                {draft.providers.length === 0 && (
                  <div className="empty-hint">{t.noProvidersHint}</div>
                )}
                {draft.providers.map((p, i) => (
                  <div key={i} className="provider-card">
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={t.namePh}
                        value={p.name}
                        onChange={(e) => updateProvider(i, { name: e.target.value })}
                      />
                      <Select
                        compact
                        ariaLabel="Provider kind"
                        value={p.kind}
                        options={KIND_OPTIONS}
                        onChange={(val) => {
                          const kind = val as ProviderKind;
                          updateProvider(i, {
                            kind,
                            base_url: p.base_url.trim() ? p.base_url : PRESETS[kind].placeholder,
                          });
                        }}
                      />
                      <button
                        type="button"
                        className="ghost"
                        disabled={fetchingIdx !== null}
                        title="Fetch models from /models"
                        onClick={() => void runFetchModels(p, i)}
                      >
                        {fetchingIdx === i ? "Fetching..." : "Fetch"}
                      </button>
                      <button
                        type="button"
                        className="ghost"
                        disabled={testingName !== null}
                        title={t.testEndpoint}
                        onClick={() => void runTest(p, i)}
                      >
                        {testingName === names[i] ? t.testing : t.testEndpoint}
                      </button>
                      <button
                        type="button"
                        className="icon-btn danger"
                        title={t.deleteSession}
                        onClick={() => {
                          setDraft((d) => ({
                            ...d,
                            providers: d.providers.filter((_, j) => j !== i),
                          }));
                          setModelsRaw((prev) => prev.filter((_, j) => j !== i));
                        }}
                      >
                        <Icon name="trash" size={14} />
                      </button>
                    </div>
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={PRESETS[p.kind].placeholder}
                        value={p.base_url}
                        onChange={(e) => updateProvider(i, { base_url: e.target.value })}
                      />
                      <input
                        type="password"
                        placeholder={t.apiKeyPh}
                        value={p.api_key}
                        onChange={(e) => updateProvider(i, { api_key: e.target.value })}
                      />
                    </div>
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={t.modelsPh}
                        value={modelsRaw[i] ?? formatModelsInput(p.models)}
                        onChange={(e) => {
                          const val = e.target.value;
                          setModelsRaw((prev) => {
                            const next = [...prev];
                            next[i] = val;
                            return next;
                          });
                        }}
                      />
                    </div>
                    {p.kind !== "anthropic" && (
                      <>
                        <div className="provider-row">
                          <label className="field grow">
                            <span>{t.maxTokensFieldLabel}</span>
                            <Select
                              ariaLabel={t.maxTokensFieldLabel}
                              value={p.max_tokens_field ?? ""}
                              options={[
                                { value: "", label: "auto" },
                                { value: "max_tokens", label: "max_tokens" },
                                { value: "max_completion_tokens", label: "max_completion_tokens" },
                              ]}
                              onChange={(val) => updateProvider(i, { max_tokens_field: val })}
                            />
                          </label>
                        </div>
                        <div className="provider-hint">{t.maxTokensFieldHint}</div>
                      </>
                    )}
                    <div className="provider-row cap-row">
                      <span className="cap-label">{t.capabilitiesLabel}</span>
                      {(
                        [
                          ["tools", t.capToolsLabel],
                          ["vision", t.capVisionLabel],
                          ["reasoning", t.capReasoningLabel],
                        ] as const
                      ).map(([key, label]) => (
                        <label className="check-row" key={key}>
                          <input
                            type="checkbox"
                            checked={p.capabilities?.[key] ?? true}
                            onChange={(e) =>
                              updateProvider(i, {
                                capabilities: {
                                  tools: p.capabilities?.tools ?? true,
                                  vision: p.capabilities?.vision ?? true,
                                  reasoning: p.capabilities?.reasoning ?? true,
                                  [key]: e.target.checked,
                                },
                              })
                            }
                          />
                          <span>{label}</span>
                        </label>
                      ))}
                    </div>
                    <div className="provider-hint">{t.capabilitiesHint}</div>
                    {testState[names[i]] && (
                      <div
                        className={`test-result${
                          testState[names[i]].startsWith("OK") ? " ok" : " warn"
                        }`}
                      >
                        {testState[names[i]]}
                      </div>
                    )}
                    <div className="provider-hint">{PRESETS[p.kind].hint}</div>
              {(() => {
                const ENV: Record<string, string[]> = {
                  anthropic: ["ANTHROPIC_API_KEY"],
                  openai: ["OPENAI_API_KEY"],
                  deepseek: ["DEEPSEEK_API_KEY"],
                  qwen: ["DASHSCOPE_API_KEY", "QWEN_API_KEY"],
                  glm: ["ZHIPUAI_API_KEY"],
                  gemini: ["GEMINI_API_KEY", "GOOGLE_API_KEY"],
                  kimi: ["MOONSHOT_API_KEY"],
                  openrouter: ["OPENROUTER_API_KEY"],
                  groq: ["GROQ_API_KEY"],
                  together: ["TOGETHER_API_KEY"],
                  ollama: [],
                  lmstudio: [],
                };
                const names = ENV[p.kind] ?? [];
                const hit = names.find((n) => envDetected[n]);
                if (hit) {
                  return <div className="provider-hint env-ok">✓ {hit} detected in environment</div>;
                }
                if (names.length > 0 && !p.api_key && !p.api_key_set) {
                  return <div className="provider-hint env-miss">No env var — enter an API key above</div>;
                }
                return null;
              })()}
                  </div>
                ))}
                <button
                  type="button"
                  className="ghost add-provider"
                  onClick={() => {
                    setDraft((d) => ({
                      ...d,
                      providers: [
                        ...d.providers,
                        {
                          name: `provider-${d.providers.length + 1}`,
                          kind: "openai",
                          base_url: "",
                          api_key: "",
                          models: [],
                          max_tokens_field: "",
                          capabilities: { tools: true, vision: true, reasoning: true },
                        },
                      ],
                    }));
                    setModelsRaw((prev) => [...prev, ""]);
                  }}
                >
                  <Icon name="plus" size={14} /> {t.addProvider}
                </button>

                <div className="section-label">{t.defaultModel}</div>
                <Select
                  className="full"
                  ariaLabel={t.defaultModel}
                  value={
                    draft.default_provider && draft.default_model
                      ? `${draft.default_provider}||${draft.default_model}`
                      : ""
                  }
                  options={[
                    { value: "", label: "—" },
                    ...modelPairs.map(({ provider, model }) => ({
                      value: `${provider}||${model}`,
                      label: `${provider} · ${model}`,
                    })),
                  ]}
                  onChange={(val) => {
                    const [provider, model] = val.split("||");
                    setDraft((d) => ({
                      ...d,
                      default_provider: provider || null,
                      default_model: model || "",
                    }));
                  }}
                />
              </>
            )}

            {tab === "generation" && (
              <>
                <div className="section-label">{t.generationSection}</div>
                <div className="provider-row">
                  <label className="field">
                    <span>{t.maxTokensLabel}</span>
                    <input
                      type="number"
                      min={0}
                      step={1024}
                      value={draft.max_tokens ?? 0}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          max_tokens: Math.max(0, Math.floor(Number(e.target.value) || 0)),
                        }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span>{t.contextLimitLabel}</span>
                    <input
                      type="number"
                      min={4000}
                      step={1000}
                      value={draft.context_limit ?? 128000}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          context_limit: Math.max(
                            4000,
                            Math.floor(Number(e.target.value) || 128000),
                          ),
                        }))
                      }
                    />
                  </label>
                </div>
                <div className="provider-hint">{t.maxTokensHint}</div>
                <div className="provider-hint">{t.contextLimitHint}</div>

                <div className="provider-row">
                  <label className="field">
                    <span>{t.thinkingLabel}</span>
                    <Select
                      ariaLabel={t.thinkingLabel}
                      value={
                        [0, 4096, 8192, 16384, 32768].includes(draft.thinking_budget ?? 0)
                          ? String(draft.thinking_budget ?? 0)
                          : "custom"
                      }
                      options={[
                        { value: "0", label: t.thinkOff },
                        { value: "4096", label: `${t.thinkLow} (4k)` },
                        { value: "8192", label: `${t.thinkMedium} (8k)` },
                        { value: "16384", label: `${t.thinkHigh} (16k)` },
                        { value: "32768", label: `${t.thinkMax} (32k)` },
                        { value: "63999", label: `${t.thinkUltra} (64k)` },
                        { value: "custom", label: t.custom },
                      ]}
                      onChange={(val) =>
                        setDraft((d) => ({
                          ...d,
                          thinking_budget:
                            val === "custom" ? (d.thinking_budget || 8192) : Number(val),
                        }))
                      }
                    />
                  </label>
                </div>
                {![0, 4096, 8192, 16384, 32768, 63999].includes(draft.thinking_budget ?? 0) && (
                  <div className="provider-row">
                    <label className="field grow">
                      <span>{t.custom}</span>
                      <input
                        type="number"
                        min={0}
                        step={1024}
                        value={draft.thinking_budget ?? 0}
                        onChange={(e) =>
                          setDraft((d) => ({
                            ...d,
                            thinking_budget: Math.max(0, Math.floor(Number(e.target.value) || 0)),
                          }))
                        }
                      />
                    </label>
                  </div>
                )}
                <div className="provider-hint">{t.thinkingHint}</div>

                <div className="section-label">{t.searchKeyLabel}</div>
                <input
                  className="full"
                  type="password"
                  placeholder={
                    draft.search_api_key_set ? t.searchKeySaved : "Brave Search API key"
                  }
                  value={draft.search_api_key ?? ""}
                  onChange={(e) => setDraft((d) => ({ ...d, search_api_key: e.target.value }))}
                />
                <div className="provider-hint">{t.searchKeyHint}</div>

                {subagents.length > 0 && (
                  <>
                    <div className="section-label">{t.agentModelsSection}</div>
                    {subagents.map((a) => (
                      <div key={a.name} className="provider-row">
                        <label className="field">
                          <span>{a.name}</span>
                          <Select
                            className="full"
                            ariaLabel={a.name}
                            value={draft.agent_models?.[a.name] ?? ""}
                            options={[
                              { value: "", label: t.agentDefaultModel },
                              ...modelPairs.map(({ provider, model }) => ({
                                value: `${provider}||${model}`,
                                label: `${provider} · ${model}`,
                              })),
                            ]}
                            onChange={(val) => setAgentModel(a.name, val)}
                          />
                        </label>
                      </div>
                    ))}
                    <div className="provider-hint">{t.agentModelsHint}</div>
                  </>
                )}
              </>
            )}

            {tab === "mcp" && (
              <>
                <div className="section-label">{t.mcpSection}</div>
                {mcp.map((m, i) => (
                  <div key={i} className="provider-card">
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={t.mcpNamePh}
                        value={m.name}
                        onChange={(e) => updateMcp(i, { name: e.target.value })}
                      />
                      <button
                        type="button"
                        className="icon-btn danger"
                        title={t.deleteSession}
                        onClick={() => setMcp((prev) => prev.filter((_, j) => j !== i))}
                      >
                        <Icon name="trash" size={14} />
                      </button>
                    </div>
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={t.mcpCmdPh}
                        value={m.command}
                        onChange={(e) => updateMcp(i, { command: e.target.value })}
                      />
                    </div>
                    <div className="provider-row">
                      <input
                        className="grow"
                        placeholder={t.mcpArgsPh}
                        value={m.args}
                        onChange={(e) => updateMcp(i, { args: e.target.value })}
                      />
                    </div>
                    <div className="provider-row">
                      <input
                        className="grow"
                        type={m.showEnv ? "text" : "password"}
                        placeholder={t.mcpEnvPh}
                        value={m.env}
                        onChange={(e) => updateMcp(i, { env: e.target.value })}
                      />
                      <button
                        type="button"
                        className="icon-btn"
                        title={m.showEnv ? t.hideSecret : t.showSecret}
                        onClick={() => updateMcp(i, { showEnv: !m.showEnv })}
                      >
                        <Icon name={m.showEnv ? "eyeOff" : "eye"} size={15} />
                      </button>
                    </div>
                    <label className="check-row">
                      <input
                        type="checkbox"
                        checked={m.trusted}
                        onChange={(e) => updateMcp(i, { trusted: e.target.checked })}
                      />
                      <span>{t.mcpTrustLabel}</span>
                    </label>
                    <div className="provider-hint">{t.mcpTrustWarn}</div>
                  </div>
                ))}
                <button
                  type="button"
                  className="ghost add-provider"
                  onClick={() =>
                    setMcp((prev) => [
                      ...prev,
                      { name: "", command: "", args: "", env: "", trusted: false, showEnv: false },
                    ])
                  }
                >
                  <Icon name="plus" size={14} /> {t.addMcp}
                </button>
                <div className="provider-hint">{t.mcpHint}</div>
              </>
            )}

            {tab === "security" && (
              <>
                <div className="section-label">{t.securitySection}</div>
                <label className="check-row">
                  <input
                    type="checkbox"
                    checked={!!draft.allow_outside_workspace}
                    onChange={(e) =>
                      setDraft((d) => ({ ...d, allow_outside_workspace: e.target.checked }))
                    }
                  />
                  <span>{t.allowOutsideLabel}</span>
                </label>
                <div className="provider-hint">{t.allowOutsideHint}</div>
                <label className="field">
                  <span>{t.blocklistLabel}</span>
                  <input
                    className="full"
                    value={(draft.command_blocklist ?? []).join(", ")}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        command_blocklist: e.target.value
                          .split(",")
                          .map((x) => x.trim())
                          .filter(Boolean),
                      }))
                    }
                  />
                </label>
                <div className="provider-hint">{t.blocklistHint}</div>
                <label className="field">
                  <span>{t.allowlistLabel}</span>
                  <input
                    className="full"
                    placeholder="npm, git, cargo, node"
                    value={(draft.bash_allowlist ?? []).join(", ")}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        bash_allowlist: e.target.value
                          .split(",")
                          .map((x) => x.trim())
                          .filter(Boolean),
                      }))
                    }
                  />
                </label>
                <div className="provider-hint">{t.allowlistHint}</div>
                <label className="field">
                  <span>{t.trustedProjectsLabel}</span>
                </label>
                {(draft.trusted_projects ?? []).length === 0 && (
                  <div className="provider-hint">{t.trustedProjectsHint}</div>
                )}
                {(draft.trusted_projects ?? []).map((p) => (
                  <div className="grant-row" key={p}>
                    <span title={p}>{p}</span>
                    <button
                      type="button"
                      className="icon-btn danger"
                      title={t.revokeAll}
                      onClick={() =>
                        setDraft((d) => ({
                          ...d,
                          trusted_projects: (d.trusted_projects ?? []).filter((x) => x !== p),
                        }))
                      }
                    >
                      <Icon name="close" size={13} />
                    </button>
                  </div>
                ))}
                <label className="field">
                  <span>{t.checkRoundsLabel}</span>
                  <input
                    className="full"
                    type="number"
                    min={1}
                    step={1}
                    value={draft.check_max_rounds ?? 3}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        check_max_rounds: Math.max(1, Math.floor(Number(e.target.value) || 3)),
                      }))
                    }
                  />
                </label>
                <div className="provider-hint">{t.checkRoundsHint}</div>
                <div className="provider-row">
                  <label className="field">
                    <span>{t.maxStepsLabel}</span>
                    <input
                      type="number"
                      min={10}
                      step={5}
                      value={draft.max_steps ?? 50}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          max_steps: Math.max(10, Math.floor(Number(e.target.value) || 50)),
                        }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span>{t.maxRepeatsLabel}</span>
                    <input
                      type="number"
                      min={1}
                      step={1}
                      value={draft.max_tool_repeats ?? 3}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          max_tool_repeats: Math.max(1, Math.floor(Number(e.target.value) || 3)),
                        }))
                      }
                    />
                  </label>
                </div>
                <div className="provider-hint">{t.maxStepsHint}</div>
                <div className="provider-hint">{t.maxRepeatsHint}</div>
                <div className="provider-row">
                  <label className="field">
                    <span>{t.turnTokensLabel}</span>
                    <input
                      type="number"
                      min={0}
                      step={10000}
                      value={draft.max_turn_tokens ?? 0}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          max_turn_tokens: Math.max(0, Math.floor(Number(e.target.value) || 0)),
                        }))
                      }
                    />
                  </label>
                  <label className="field">
                    <span>{t.turnCostLabel}</span>
                    <input
                      type="number"
                      min={0}
                      step={0.5}
                      value={draft.max_turn_cost_usd ?? 0}
                      onChange={(e) =>
                        setDraft((d) => ({
                          ...d,
                          max_turn_cost_usd: Math.max(0, Number(e.target.value) || 0),
                        }))
                      }
                    />
                  </label>
                </div>
              </>
            )}

            {tab === "router" && (
              <>
                <div className="section-label">{t.permSection}</div>
                <label className="field">
                  <span>{t.permModeLabel}</span>
                  <Select
                    className="full"
                    ariaLabel={t.permModeLabel}
                    value={draft.permission_mode || "ask"}
                    options={[
                      { value: "ask", label: t.permModeAsk },
                      { value: "auto", label: t.permModeAuto },
                    ]}
                    onChange={(val) => setDraft((d) => ({ ...d, permission_mode: val }))}
                  />
                  <small className="hint">{t.permModeHint}</small>
                </label>
                <div className="section-label">{t.routerSection}</div>
                <label className="field">
                  <span>{t.routerModeLabel}</span>
                  <Select
                    className="full"
                    ariaLabel={t.routerModeLabel}
                    value={draft.router_mode ?? "manual"}
                    options={[
                      { value: "manual", label: t.routerManual },
                      { value: "auto", label: t.routerAuto },
                      { value: "smart", label: t.routerSmart },
                    ]}
                    onChange={(val) => setDraft((d) => ({ ...d, router_mode: val }))}
                  />
                </label>
                {draft.router_mode === "auto" && (
                  <>
                    <label className="field">
                      <span>{t.routerFastLabel}</span>
                      <input
                        className="full"
                        placeholder="OpenRouter||claude-haiku-4-5"
                        value={draft.router_fast ?? ""}
                        onChange={(e) => setDraft((d) => ({ ...d, router_fast: e.target.value }))}
                      />
                    </label>
                    <label className="field">
                      <span>{t.routerReasoningLabel}</span>
                      <input
                        className="full"
                        placeholder="Anthropic||claude-opus-4-5"
                        value={draft.router_reasoning ?? ""}
                        onChange={(e) =>
                          setDraft((d) => ({ ...d, router_reasoning: e.target.value }))
                        }
                      />
                    </label>
                    <label className="field">
                      <span>{t.routerCodeLabel}</span>
                      <input
                        className="full"
                        placeholder="Anthropic||claude-sonnet-4-5"
                        value={draft.router_code ?? ""}
                        onChange={(e) => setDraft((d) => ({ ...d, router_code: e.target.value }))}
                      />
                    </label>
                  </>
                )}
                <div className="provider-hint">{t.routerHint}</div>

                <label className="field">
                  <span>{t.fallbackLabel}</span>
                  <input
                    className="full"
                    placeholder="OpenRouter||claude-haiku-4-5, Groq||llama-3.3-70b"
                    value={(draft.fallback_models ?? []).join(", ")}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        fallback_models: e.target.value
                          .split(",")
                          .map((x) => x.trim())
                          .filter(Boolean),
                      }))
                    }
                  />
                </label>
                <div className="provider-hint">{t.fallbackHint}</div>
              </>
            )}

            {tab === "shortcuts" && (
              <>
                <div className="section-label">{lang === "vi" ? "Phím tắt bàn phím" : "Keyboard Shortcuts"}</div>
                <div className="shortcut-grid">
                  {[
                    ["Ctrl+K", lang === "vi" ? "Mở Command Palette" : "Open Command Palette"],
                    ["Ctrl+B", lang === "vi" ? "Ẩn / hiện thanh bên" : "Toggle sidebar"],
                    ["Ctrl+Shift+T", lang === "vi" ? "Bật / tắt hiệu ứng Think Max" : "Toggle Think Max mode"],
                    ["Ctrl+N", lang === "vi" ? "Tạo phiên chat mới" : "Create new chat session"],
                    ["Ctrl+,", lang === "vi" ? "Mở Cài đặt" : "Open Settings"],
                    ["Escape", lang === "vi" ? "Đóng hộp thoại / popover" : "Close modal / popover"],
                    ["/compact", lang === "vi" ? "Nén ngữ cảnh hội thoại" : "Compact conversation context"],
                    ["@file", lang === "vi" ? "Gợi ý tệp trong dự án" : "Mention project file"],
                  ].map(([k, desc]) => (
                    <div className="shortcut-row" key={k}>
                      <span className="shortcut-desc">{desc}</span>
                      <kbd className="kbd">{k}</kbd>
                    </div>
                  ))}
                </div>
              </>
            )}

            {tab === "diagnostics" && (
              <>
                <div className="section-label">{lang === "vi" ? "Nhật ký Lỗi & Bug (Diagnostics)" : "Error & Bug Diagnostics"}</div>
                <div className="diag-actions">
                  <button
                    type="button"
                    className="ghost"
                    onClick={() => {
                      navigator.clipboard?.writeText(formatDiagnosticsReport()).then(() => {
                        setCopiedReport(true);
                        setTimeout(() => setCopiedReport(false), 1500);
                      }).catch(() => {});
                    }}
                  >
                    <Icon name={copiedReport ? "check" : "copy"} size={13} />
                    <span>{copiedReport ? t.copied : (lang === "vi" ? "Sao chép báo cáo lỗi" : "Copy bug report")}</span>
                  </button>
                  <button type="button" className="ghost" onClick={clearDiagnostics}>
                    <Icon name="trash" size={13} />
                    <span>{lang === "vi" ? "Xóa log" : "Clear log"}</span>
                  </button>
                </div>
                {diagLogs.length === 0 ? (
                  <div className="diag-empty">
                    <Icon name="check" size={16} />
                    <span>{lang === "vi" ? "Không có lỗi nào được ghi nhận." : "No errors recorded yet."}</span>
                  </div>
                ) : (
                  <div className="diag-list">
                    {diagLogs.map((entry) => (
                      <div key={entry.id} className={`diag-item level-${entry.level}`}>
                        <div className="diag-item-head">
                          <span className="diag-level">{entry.level}</span>
                          <span className="diag-source">{entry.source}</span>
                          <span className="diag-time">{new Date(entry.ts).toLocaleTimeString()}</span>
                        </div>
                        <div className="diag-msg">{entry.message}</div>
                        {entry.detail && <pre className="diag-detail">{entry.detail}</pre>}
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}

            {tab === "appearance" && (
              <>
                <div className="section-label">Appearance</div>
                <div className="provider-card">
                  <div className="setting-row-between">
                    <span>{lang === "vi" ? "Chế độ màu" : "Color theme"}</span>
                    <button type="button" className="ghost" onClick={toggleTheme}>
                      <Icon name={theme === "dark" ? "sun" : "moon"} size={14} />
                      <span>{theme === "dark" ? "Dark" : "Light"}</span>
                    </button>
                  </div>
                  <div className="setting-row-between">
                    <span>{lang === "vi" ? "Cỡ chữ" : "Font size"}</span>
                    <div className="agent-seg">
                      {(["compact", "normal", "comfort"] as const).map((sc) => (
                        <button key={sc} type="button" className={`agent-seg-btn${fontScale === sc ? " active" : ""}`} onClick={() => setFontScale(sc)}>
                          {sc === "compact" ? "S" : sc === "normal" ? "M" : "L"}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="setting-row-between">
                    <span>{t.thinkTitle}</span>
                    <button
                      type="button"
                      className={`think-max-btn${thinkLevel !== "auto" && thinkLevel !== "off" ? " active" : ""}`}
                      onClick={() =>
                        setThinkLevel(
                          nextThinkLevel(thinkLevel),
                        )}
                    >
                      <Icon name="sparkles" size={14} />
                      <span>{thinkLevel === "auto" ? t.thinkAuto : t[`think${thinkLevel[0].toUpperCase()}${thinkLevel.slice(1)}` as "thinkOff" | "thinkLow" | "thinkMedium" | "thinkHigh" | "thinkMax"]}</span>
                    </button>
                  </div>
                </div>
              </>
            )}

            {tab === "snapshots" && (
              <>
                <div className="section-label">SnapShots</div>
                <div className="provider-hint">{lang === "vi" ? "Chụp snapshot tự động trước mỗi lần agent ghi hoặc sửa file để khôi phục nhanh từ nút Checkpoints trên thanh trên." : "Snapshots are created automatically before every write/edit so you can roll back from Checkpoints in the top bar."}</div>
                <div className="feature-card">
                  <div className="feature-card-info">
                    <span className="feature-icon-box"><Icon name="camera" size={16} /></span>
                    <div><div className="feature-title">Auto-snapshot before edits <span className="status-badge local">local</span></div><div className="feature-sub">Max 50 checkpoints per session</div></div>
                  </div>
                  <button type="button" className={`toggle-switch${localToggles.snap !== false ? " on" : ""}`} onClick={() => flipToggle("snap")} aria-label="Toggle auto-snapshot" />
                </div>
              </>
            )}

            {tab === "integrations" && (
              <>
                <div className="section-label">Integrations</div>
                {[
                  ["github", "GitHub", "PR reviews, issues & branch sync", "branch"],
                  ["vscode", "VS Code / Cursor", "Open changed files directly in editor", "code"],
                  ["brave", "Brave Search", "Live web_search tool for agent", "globe"],
                  ["slack", "Slack / Webhook", "Notify when long turns finish", "link"],
                ].map(([id, title, sub, icon]) => (
                  <div className="feature-card" key={id}>
                    <div className="feature-card-info">
                      <span className="feature-icon-box"><Icon name={icon as IconName} size={16} /></span>
                      <div><div className="feature-title">{title} <span className={`status-badge${localToggles[`int_${id}`] ? " connected" : ""}`}>{localToggles[`int_${id}`] ? "Enabled" : "Off"}</span></div><div className="feature-sub">{sub}</div></div>
                    </div>
                    <button type="button" className={`toggle-switch${localToggles[`int_${id}`] ? " on" : ""}`} onClick={() => flipToggle(`int_${id}`)} aria-label={`Toggle ${title}`} />
                  </div>
                ))}
              </>
            )}

            {tab === "skills" && (
              <>
                <div className="section-label">Skills</div>
                {[
                  ["review", "Code Reviewer", "Audit diffs for bugs, security & edge cases"],
                  ["tests", "Test Writer", "Generate unit tests matching repo conventions"],
                  ["refactor", "Safe Refactor", "Split large components with zero behavior drift"],
                ].map(([id, title, sub]) => (
                  <div className="feature-card" key={id}>
                    <div className="feature-card-info">
                      <span className="feature-icon-box"><Icon name="sparkles" size={16} /></span>
                      <div><div className="feature-title">{title} <span className="status-badge local">local</span></div><div className="feature-sub">{sub}</div></div>
                    </div>
                    <button type="button" className={`toggle-switch${localToggles[`sk_${id}`] !== false ? " on" : ""}`} onClick={() => flipToggle(`sk_${id}`)} aria-label={`Toggle ${title}`} />
                  </div>
                ))}
              </>
            )}

            {tab === "scheduled" && (
              <>
                <div className="section-label">Scheduled Tasks</div>
                <div className="feature-card">
                  <div className="feature-card-info">
                    <span className="feature-icon-box"><Icon name="calendar" size={16} /></span>
                    <div><div className="feature-title">Daily dependency &amp; audit check <span className="status-badge local">UI preview</span></div><div className="feature-sub">Planned automation slot — requires backend scheduler hook</div></div>
                  </div>
                  <button type="button" className={`toggle-switch${localToggles.sched1 ? " on" : ""}`} onClick={() => flipToggle("sched1")} aria-label="Toggle schedule" />
                </div>
              </>
            )}

            {tab === "source" && (
              <>
                <div className="section-label">Source Control</div>
                <div className="feature-card">
                  <div className="feature-card-info">
                    <span className="feature-icon-box"><Icon name="branch" size={16} /></span>
                    <div><div className="feature-title">Default safe staging</div><div className="feature-sub">Keep git add -A disabled by default to avoid committing secrets</div></div>
                  </div>
                  <button type="button" className={`toggle-switch${localToggles.safeStage !== false ? " on" : ""}`} onClick={() => flipToggle("safeStage")} aria-label="Toggle safe staging" />
                </div>
              </>
            )}

            {tab === "storage" && (
              <>
                <div className="section-label">Storage</div>
                <div className="provider-card">
                  <div className="storage-bar">
                    <div className="storage-seg-sessions" style={{ width: "42%" }} />
                    <div className="storage-seg-snapshots" style={{ width: "33%" }} />
                    <div className="storage-seg-cache" style={{ width: "12%" }} />
                  </div>
                  <div className="storage-legend">
                    <span><i className="legend-dot storage-seg-sessions" /> Sessions</span>
                    <span><i className="legend-dot storage-seg-snapshots" /> SnapShots</span>
                    <span><i className="legend-dot storage-seg-cache" /> Cache</span>
                  </div>
                  <div className="diag-actions">
                    <button type="button" className="ghost" onClick={clearDiagnostics}>
                      <Icon name="trash" size={13} /> Clear diagnostic logs
                    </button>
                  </div>
                </div>
              </>
            )}

            {tab === "connections" && (
              <>
                <div className="section-label">Connections</div>
                <div className="feature-card">
                  <div className="feature-card-info">
                    <span className="feature-icon-box"><Icon name="link" size={16} /></span>
                    <div><div className="feature-title">Local Ollama / LM Studio</div><div className="feature-sub">http://localhost:11434/v1 · Configure endpoints under Providers</div></div>
                  </div>
                  <button type="button" className="ghost" onClick={() => setTab("providers")}>Open</button>
                </div>
              </>
            )}

            {tab === "archive" && (
              <>
                <div className="section-label">Archive</div>
                <div className="empty-hint">{lang === "vi" ? "Chưa có session nào được lưu trữ." : "No archived sessions yet."}</div>
              </>
            )}

            {tab === "updates" && (
              <>
                <div className="section-label">{t.updateTitle}</div>
                <UpdatePanel />
              </>
            )}
          </div>
        </div>

        {modelPick && (
          <div className="model-pick">
            <div className="model-pick-head">
              <span>{t.pickModels}</span>
              <input
                className="grow"
                placeholder="Search…"
                value={modelPick.query}
                onChange={(e) => setModelPick((m) => (m ? { ...m, query: e.target.value } : m))}
              />
            </div>
            <div className="model-pick-list">
              {modelPick.options
                .filter((o) => o.toLowerCase().includes(modelPick.query.toLowerCase()))
                .slice(0, 200)
                .map((o) => (
                  <label key={o} className="model-pick-row">
                    <input
                      type="checkbox"
                      checked={modelPick.picked.has(o)}
                      onChange={(e) =>
                        setModelPick((m) => {
                          if (!m) return m;
                          const picked = new Set(m.picked);
                          if (e.target.checked) picked.add(o);
                          else picked.delete(o);
                          return { ...m, picked };
                        })
                      }
                    />
                    <span>{o}</span>
                  </label>
                ))}
            </div>
            <div className="modal-actions">
              <button
                className="primary"
                onClick={() => {
                  setModelPick((m) => {
                    if (!m) return m;
                    const merged = [...new Set([...m.picked])];
                    setModelsRaw((prev) => prev.map((raw, j) => (j === m.idx ? merged.join(", ") : raw)));
                    setDraft((d) => ({
                      ...d,
                      providers: d.providers.map((p, j) => (j === m.idx ? { ...p, models: merged } : p)),
                    }));
                    return null;
                  });
                }}
              >
                {t.save}
              </button>
              <button className="ghost" onClick={() => setModelPick(null)}>
                {t.cancel}
              </button>
            </div>
          </div>
        )}
        {error && <div className="form-error">{error}</div>}

        <div className="modal-actions">
          <button type="button" className="ghost" onClick={closeSettings}>
            {t.cancel}
          </button>
          <button type="button" className="primary" onClick={() => void save()}>
            {t.save}
          </button>
        </div>
      </div>
    </div>
  );
}

function cleanModels(providers: ProviderConfig[]) {
  const pairs: { provider: string; model: string }[] = [];
  for (const p of providers) {
    const models = Array.isArray(p.models) ? p.models : [];
    for (const m of models) {
      const mm = typeof m === "string" ? m.trim() : "";
      if (mm) pairs.push({ provider: p.name, model: mm });
    }
  }
  return pairs;
}
