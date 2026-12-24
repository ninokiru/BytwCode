import { useEffect, useState } from "react";
import { PROVIDER_PRESETS, type QuickPreset } from "../provider-presets";
import type { EvalResultRow } from "../types";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError, readAuditLog, runEvalCompare } from "../store";
import { Icon, type IconName } from "./Icon";
import { Select } from "./Select";
import type { ProviderConfig, ProviderKind, Settings } from "../types";
import { UpdatePanel } from "./UpdateUI";
import { clearDiagnostics, formatDiagnosticsReport, subscribeDiagnostics, type DiagnosticEntry } from "../utils/diagnostics";

type SettingsTab = "general" | "appearance" | "shortcuts" | "snapshots" | "providers" | "generation" | "integrations" | "mcp" | "skills" | "scheduled" | "source" | "storage" | "connections" | "archive" | "security" | "audit" | "eval" | "router" | "diagnostics" | "updates";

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

const TAB_DESCRIPTIONS: Record<string, { vi: string; en: string }> = {
  general: { vi: "Ngôn ngữ, hành vi agent và tuỳ chọn vận hành hàng ngày.", en: "Language, agent behavior and daily operation options." },
  appearance: { vi: "Chủ đề sáng/tối, cỡ chữ và mật độ hiển thị.", en: "Light/dark theme, font size and display density." },
  shortcuts: { vi: "Tổ hợp phím cho mọi thao tác thường dùng.", en: "Key combinations for everyday actions." },
  providers: { vi: "Kết nối nhà cung cấp AI — khoá API, danh sách model.", en: "Connect AI providers — API keys and model lists." },
  generation: { vi: "Giới hạn token, ngân sách suy luận và chi phí mỗi lượt.", en: "Token limits, reasoning budget and per-turn cost." },
  mcp: { vi: "Gắn plugin/MCP server để mở rộng công cụ cho agent.", en: "Attach MCP servers to extend agent tooling." },
  skills: { vi: "Kỹ năng và slash command tuỳ chỉnh theo dự án.", en: "Project skills and custom slash commands." },
  scheduled: { vi: "Tác vụ chạy định kỳ hoặc theo webhook.", en: "Recurring or webhook-triggered tasks." },
  source: { vi: "Quy ước git cho phiên làm việc này.", en: "Git conventions for this workspace." },
  snapshots: { vi: "Ảnh chụp tự động trước mỗi lần sửa file — dùng để hoàn tác.", en: "Auto snapshots before edits — used for undo." },
  storage: { vi: "Dung lượng session, cache và artifact.", en: "Session, cache and artifact storage." },
  connections: { vi: "Nhiều thư mục dự án trong cùng một cửa sổ.", en: "Multiple project folders in one window." },
  security: { vi: "Phạm vi truy cập, allowlist/blocklist lệnh shell.", en: "Workspace scope, shell allow/blocklists." },
  archive: { vi: "Session đã ẩn khỏi danh sách chính.", en: "Sessions hidden from the main list." },
  audit: { vi: "Nhật ký mọi quyết định cấp quyền của bạn.", en: "Log of every permission decision you made." },
  eval: { vi: "So sánh model trên bộ kịch bản cố định.", en: "Compare models on the fixed scenario pack." },
  router: { vi: "Tự chọn model theo loại yêu cầu.", en: "Auto-pick models by request type." },
  diagnostics: { vi: "Log hệ thống để chẩn đoán sự cố.", en: "System logs for troubleshooting." },
  updates: { vi: "Kiểm tra và cài bản cập nhật mới.", en: "Check for and install updates." },
};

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
  const [diagLogs, setDiagLogs] = useState<DiagnosticEntry[]>([]);
  const [evalFolder, setEvalFolder] = useState("");
  const [evalRunning, setEvalRunning] = useState(false);
  const [evalResults, setEvalResults] = useState<EvalResultRow[]>([]);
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
          sandbox_mode: "workspace",
          auto_review: false,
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
    const names = [
      ...new Set(
        settings.providers.flatMap((p) => {
          const base = ENV[p.kind] ?? [];
          // NVIDIA Build rides the openai kind — detect its own env var.
          if (/nvidia/i.test(p.name) && !base.includes("NVIDIA_API_KEY")) {
            return [...base, "NVIDIA_API_KEY"];
          }
          return base;
        }),
      ),
    ];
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
      sandbox_mode: draft.sandbox_mode || "workspace",
      auto_review: draft.auto_review ?? false,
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

  const [presetFilter, setPresetFilter] = useState("");
  const [showAllPresets, setShowAllPresets] = useState(false);
  const POPULAR_FIRST = ["Anthropic", "OpenAI", "DeepSeek", "OpenRouter", "Google", "Groq", "Ollama", "LM Studio", "Qwen", "GLM", "Kimi", "Zhipu"];
  const sortedPresets = [...PROVIDER_PRESETS].sort((a, b) => {
    const ra = POPULAR_FIRST.findIndex((x) => a.label.includes(x));
    const rb = POPULAR_FIRST.findIndex((x) => b.label.includes(x));
    return (ra === -1 ? 99 : ra) - (rb === -1 ? 99 : rb) || a.label.localeCompare(b.label);
  });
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
          capabilities: {
            tools: p.capabilities?.tools ?? true,
            vision: p.capabilities?.vision ?? false,
            reasoning: p.capabilities?.reasoning ?? true,
          },
        },
      ],
    }));
    setModelsRaw((prev) => [...prev, formatModelsInput(p.models)]);
  };

  const subagents = agents.filter((a) => a.mode === "subagent");

  const errCount = diagLogs.filter((d) => d.level === "error").length;
  const tabs: { id: SettingsTab; label: string; icon: IconName; badge?: number }[] = [
    { id: "general", label: lang === "vi" ? "Chung" : "General", icon: "sliders" },
    { id: "appearance", label: lang === "vi" ? "Giao diện" : "Appearance", icon: "palette" },
    { id: "shortcuts", label: lang === "vi" ? "Phím tắt" : "Keybindings", icon: "keyboard" },
    { id: "snapshots", label: lang === "vi" ? "Snapshot" : "Snapshots", icon: "camera" },
    { id: "providers", label: lang === "vi" ? "Nhà cung cấp" : "Providers", icon: "bot" },
    { id: "generation", label: lang === "vi" ? "Generation" : "Generation", icon: "cpu" },
    { id: "integrations", label: lang === "vi" ? "Tích hợp" : "Integrations", icon: "grid" },
    { id: "mcp", label: "Plugins / MCP", icon: "plug" },
    { id: "skills", label: lang === "vi" ? "Kỹ năng" : "Skills", icon: "sparkles" },
    { id: "scheduled", label: lang === "vi" ? "Tác vụ định kỳ" : "Scheduled Tasks", icon: "calendar" },
    { id: "source", label: lang === "vi" ? "Mã nguồn" : "Source Control", icon: "branch" },
    { id: "storage", label: lang === "vi" ? "Lưu trữ" : "Storage", icon: "database" },
    { id: "connections", label: lang === "vi" ? "Kết nối" : "Connections", icon: "link" },
    { id: "archive", label: lang === "vi" ? "Lưu trữ cũ" : "Archive", icon: "archive" },
    { id: "security", label: t.tabSecurity, icon: "shield" },
    { id: "audit", label: lang === "vi" ? "Nhật ký quyền" : "Permission audit", icon: "scroll" },
    { id: "eval", label: lang === "vi" ? "So sánh model" : "Eval compare", icon: "chart" },
    { id: "router", label: lang === "vi" ? "Bộ định tuyến" : "Router", icon: "zap" },
    { id: "diagnostics", label: lang === "vi" ? "Diagnostics" : "Diagnostics", icon: "bug", badge: errCount },
    { id: "updates", label: t.tabUpdates, icon: "refresh" },
  ];
  const visibleTabs = navQuery.trim()
    ? tabs.filter((item) => item.label.toLowerCase().includes(navQuery.trim().toLowerCase()))
    : tabs;
  const ADVANCED = new Set([
    "generation", "snapshots", "storage", "connections", "security", "archive",
    "router", "eval", "audit", "diagnostics",
  ]);
  const generalTabs = visibleTabs.filter((item) => !ADVANCED.has(item.id));
  const advancedTabs = visibleTabs.filter((item) => ADVANCED.has(item.id));

  return (
    <div className="overlay" onClick={closeSettings}>
      <div className="modal settings-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <div className="modal-title">
            <Icon name="gear" size={17} /> {t.settings}
            <span className="settings-sub">{TAB_DESCRIPTIONS[tab]?.[lang] ?? ""}</span>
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
            {[generalTabs, advancedTabs].map((group, gi) => (
              <div className="settings-nav-group" key={gi}>
                {group.length > 0 && (
                  <div className="settings-nav-group-label">
                    {gi === 0
                      ? (lang === "vi" ? "Cài đặt chung" : "General")
                      : (lang === "vi" ? "Nâng cao" : "Advanced")}
                  </div>
                )}
                {group.map((item) => (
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
              </div>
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
                <label className="field">
                  <input
                    className="full"
                    placeholder={t.presetSearch}
                    value={presetFilter}
                    onChange={(e) => { setPresetFilter(e.target.value); setShowAllPresets(true); }}
                  />
                </label>
                <div className="preset-row">
                  {(showAllPresets || presetFilter
                    ? sortedPresets.filter((p) => p.label.toLowerCase().includes(presetFilter.trim().toLowerCase()))
                    : sortedPresets.slice(0, 8)
                  ).map((p) => (
                    <button
                      key={p.label}
                      type="button"
                      className="preset-chip"
                      onClick={() => addPreset(p)}
                    >
                      <Icon name="plus" size={11} /> {p.label}
                    </button>
                  ))}
                  {!showAllPresets && !presetFilter && (
                    <button type="button" className="preset-chip more" onClick={() => setShowAllPresets(true)}>
                      +{PROVIDER_PRESETS.length - 8} {t.showMore}
                    </button>
                  )}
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

            {tab === "audit" && <AuditPanel lang={lang} />}
            {tab === "eval" && <EvalPanel lang={lang} />}

            {tab === "router" && (
              <>
                <div className="section-label">{t.permSection}</div>
                <div className="preset-row">
                  {([
                    { id: "readonly", label: t.presetReadonly, hint: t.presetReadonlyHint },
                    { id: "workspace", label: t.presetWorkspace, hint: t.presetWorkspaceHint },
                    { id: "fullauto", label: t.presetFullAuto, hint: t.presetFullAutoHint },
                  ] as const).map((p) => (
                    <button
                      key={p.id}
                      type="button"
                      className="ghost preset-btn"
                      title={p.hint}
                      onClick={() =>
                        setDraft((d) => ({
                          ...d,
                          permission_mode: p.id === "fullauto" ? "auto" : "ask",
                          bash_allowlist:
                            p.id === "readonly"
                              ? ["ls", "cat", "head", "tail", "pwd", "echo", "grep", "rg", "find", "where", "which", "dir", "type"]
                              : [],
                          allow_outside_workspace: false,
                        }))
                      }
                    >
                      {p.label}
                    </button>
                  ))}
                </div>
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
                <label className="field">
                  <span>{t.sandboxLabel}</span>
                  <Select
                    className="full"
                    ariaLabel={t.sandboxLabel}
                    value={draft.sandbox_mode || "workspace"}
                    options={[
                      { value: "workspace", label: t.sandboxWorkspace },
                      { value: "strict", label: t.sandboxStrict },
                      { value: "off", label: t.sandboxOff },
                    ]}
                    onChange={(val) => setDraft((d) => ({ ...d, sandbox_mode: val }))}
                  />
                  <small className="hint">{t.sandboxHint}</small>
                </label>
                <label className="field">
                  <span>{t.autoReviewLabel}</span>
                  <Select
                    className="full"
                    ariaLabel={t.autoReviewLabel}
                    value={draft.auto_review ? "on" : "off"}
                    options={[
                      { value: "off", label: t.optionOff },
                      { value: "on", label: t.optionOn },
                    ]}
                    onChange={(val) => setDraft((d) => ({ ...d, auto_review: val === "on" }))}
                  />
                  <small className="hint">{t.autoReviewHint}</small>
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
                <div className="section-label">{t.evalSection}</div>
                <label className="field">
                  <span>{t.evalFolderLabel}</span>
                  <input
                    className="full"
                    placeholder={t.evalFolderPlaceholder}
                    value={evalFolder}
                    onChange={(e) => setEvalFolder(e.target.value)}
                  />
                  <small className="hint">{t.evalHint}</small>
                </label>
                <button
                  type="button"
                  className="ghost"
                  disabled={evalRunning || !evalFolder.trim()}
                  onClick={async () => {
                    setEvalRunning(true);
                    try {
                      const res = await invoke<EvalResultRow[]>("eval_run", { folder: evalFolder.trim() });
                      setEvalResults(res);
                    } catch (e) {
                      setEvalResults([]);
                      showError(String(e));
                    } finally {
                      setEvalRunning(false);
                    }
                  }}
                >
                  {evalRunning ? t.evalRunning : t.evalRun}
                </button>
                {evalResults.length > 0 && (
                  <div className="eval-results">
                    {evalResults.map((r) => (
                      <div key={r.name} className={r.passed ? "eval-row pass" : "eval-row fail"}>
                        <Icon name={r.passed ? "check" : "close"} size={13} />
                        <span className="eval-name">{r.name}</span>
                        <span className="eval-meta">
                          {r.duration_secs}s · {r.prompt_tokens + r.completion_tokens} tok
                        </span>
                        {r.error && <span className="eval-error">{r.error}</span>}
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}
            {false && (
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

// ---------- Permission audit viewer ----------
function AuditPanel({ lang }: { lang: "vi" | "en" }) {
  const [lines, setLines] = useState<string[]>([]);
  const [filter, setFilter] = useState("");
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    readAuditLog(500)
      .then(setLines)
      .catch(() => setLines([]))
      .finally(() => setLoading(false));
  }, []);

  const f = filter.trim().toLowerCase();
  const shown = f
    ? lines.filter((l) => l.toLowerCase().includes(f))
    : lines;

  return (
    <>
      <div className="section-label">
        {lang === "vi"
          ? "Nhật ký cấp quyền (audit.log, mới nhất ở cuối)"
          : "Permission audit log (audit.log, newest last)"}
      </div>
      <label className="field">
        <span>{lang === "vi" ? "Lọc (session / tool / quyết định)" : "Filter (session / tool / decision)"}</span>
        <input
          className="full"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder="write · always · denied"
        />
      </label>
      {loading && <div className="provider-hint">…</div>}
      {!loading && shown.length === 0 && (
        <div className="provider-hint">
          {lang === "vi"
            ? "Chưa có quyết định nào được ghi."
            : "No permission decisions recorded yet."}
        </div>
      )}
      <div className="audit-list" style={{ maxHeight: 320, overflowY: "auto", display: "grid", gap: 4 }}>
        {shown.map((l, i) => (
          <code
            key={i}
            style={{ fontSize: 11, whiteSpace: "pre-wrap", wordBreak: "break-all" }}
          >
            {l}
          </code>
        ))}
      </div>
    </>
  );
}

// ---------- Eval compare dashboard ----------
function EvalPanel({ lang }: { lang: "vi" | "en" }) {
  const [folder, setFolder] = useState("");
  const [models, setModels] = useState("");
  const [results, setResults] = useState<Record<string, EvalResultRow[]> | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async () => {
    if (!folder.trim() || !models.trim()) return;
    setBusy(true);
    setError(null);
    setResults(null);
    try {
      const list = models
        .split(",")
        .map((m) => m.trim())
        .filter(Boolean);
      setResults(await runEvalCompare(folder.trim(), list));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <div className="section-label">
        {lang === "vi"
          ? "So sánh model trên cùng bộ scenario (eval_compare)"
          : "Compare models on the same scenarios (eval_compare)"}
      </div>
      <label className="field">
        <span>{lang === "vi" ? "Thư mục scenario (*.json)" : "Scenario folder (*.json)"}</span>
        <input
          className="full"
          value={folder}
          onChange={(e) => setFolder(e.target.value)}
          placeholder="C:/path/to/eval-scenarios"
        />
      </label>
      <label className="field">
        <span>{lang === "vi" ? "Model (phân tách bằng dấu phẩy)" : "Models (comma separated)"}</span>
        <input
          className="full"
          value={models}
          onChange={(e) => setModels(e.target.value)}
          placeholder="claude-sonnet-4-5, gpt-4.1"
        />
      </label>
      <button className="btn primary" type="button" disabled={busy} onClick={run}>
        {busy
          ? lang === "vi"
            ? "Đang chạy…"
            : "Running…"
          : lang === "vi"
            ? "Chạy so sánh"
            : "Run comparison"}
      </button>
      {error && <div className="provider-hint">{error}</div>}
      {results &&
        Object.entries(results).map(([model, rows]) => {
          const passed = rows.filter((r) => r.passed).length;
          const tokens = rows.reduce(
            (acc, r) => acc + r.prompt_tokens + r.completion_tokens,
            0,
          );
          const secs = rows.reduce((acc, r) => acc + r.duration_secs, 0);
          return (
            <div key={model} style={{ marginTop: 14 }}>
              <div className="section-label">
                {model} — {passed}/{rows.length}{" "}
                {lang === "vi" ? "pass" : "passed"} · {tokens} tok ·{" "}
                {secs.toFixed(1)}s
              </div>
              <table style={{ width: "100%", fontSize: 12, borderCollapse: "collapse" }}>
                <thead>
                  <tr>
                    <th style={{ textAlign: "left" }}>scenario</th>
                    <th>{lang === "vi" ? "kết quả" : "result"}</th>
                    <th>s</th>
                    <th>tok</th>
                    <th style={{ textAlign: "left" }}>error</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r) => (
                    <tr key={r.name} style={{ borderTop: "1px solid var(--border)" }}>
                      <td style={{ padding: "3px 6px" }}>{r.name}</td>
                      <td style={{ textAlign: "center" }}>
                        <Icon name={r.passed ? "check" : "close"} size={13} />
                      </td>
                      <td style={{ textAlign: "center" }}>{r.duration_secs.toFixed(1)}</td>
                      <td style={{ textAlign: "center" }}>
                        {r.prompt_tokens + r.completion_tokens}
                      </td>
                      <td style={{ color: "var(--muted)", maxWidth: 260, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {r.error ?? ""}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        })}
    </>
  );
}
