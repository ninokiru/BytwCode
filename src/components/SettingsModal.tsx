import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT } from "../store";
import { Icon } from "./Icon";
import type { ProviderConfig, ProviderKind, Settings } from "../types";
import { UpdatePanel } from "./UpdateUI";

const PRESETS: Record<ProviderKind, { placeholder: string; hint: string }> = {
  anthropic: {
    placeholder: "https://api.anthropic.com",
    hint: "Claude API — key from console.anthropic.com",
  },
  openai: {
    placeholder: "https://api.openai.com/v1",
    hint: "Any OpenAI-compatible API: OpenAI, OpenRouter, Groq, DeepSeek, Ollama, your own API…",
  },
};

interface QuickPreset {
  label: string;
  name: string;
  kind: ProviderKind;
  base_url: string;
  api_key: string;
  models: string[];
}

const QUICK_PRESETS: QuickPreset[] = [
  { label: "Claude", name: "Anthropic", kind: "anthropic", base_url: "https://api.anthropic.com", api_key: "", models: ["claude-sonnet-4-5", "claude-opus-4-1", "claude-haiku-4-5"] },
  { label: "OpenAI", name: "OpenAI", kind: "openai", base_url: "https://api.openai.com/v1", api_key: "", models: ["gpt-5.1", "gpt-5", "gpt-4.1", "o4-mini"] },
  { label: "DeepSeek", name: "DeepSeek", kind: "openai", base_url: "https://api.deepseek.com", api_key: "", models: ["deepseek-chat", "deepseek-reasoner"] },
  { label: "Qwen", name: "Qwen (DashScope)", kind: "openai", base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", api_key: "", models: ["qwen3-coder-plus", "qwen-max", "qwen-plus", "qwen3-vl-plus"] },
  { label: "GLM", name: "GLM (Zhipu)", kind: "openai", base_url: "https://open.bigmodel.cn/api/paas/v4", api_key: "", models: ["glm-4.6", "glm-4.5", "glm-4.5-air", "glm-4-flash"] },
  { label: "Gemini", name: "Gemini", kind: "openai", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", api_key: "", models: ["gemini-2.5-pro", "gemini-2.5-flash"] },
  { label: "Kimi", name: "Kimi (Moonshot)", kind: "openai", base_url: "https://api.moonshot.ai/v1", api_key: "", models: ["kimi-k2-0905-preview", "moonshot-v1-128k"] },
  { label: "OpenRouter", name: "OpenRouter", kind: "openai", base_url: "https://openrouter.ai/api/v1", api_key: "", models: [] },
  { label: "Groq", name: "Groq", kind: "openai", base_url: "https://api.groq.com/openai/v1", api_key: "", models: ["llama-3.3-70b-versatile", "qwen-2.5-coder-32b"] },
  { label: "Together", name: "Together", kind: "openai", base_url: "https://api.together.xyz/v1", api_key: "", models: [] },
  { label: "Ollama", name: "Ollama (local)", kind: "openai", base_url: "http://localhost:11434/v1", api_key: "", models: ["qwen3-coder:30b", "llama3.2"] },
  { label: "LM Studio", name: "LM Studio (local)", kind: "openai", base_url: "http://localhost:1234/v1", api_key: "", models: [] },
];

interface McpDraft {
  name: string;
  command: string;
  args: string;
  env: string;
  trusted: boolean;
}

function parseCsv(s: string): string[] {
  return s
    .split(",")
    .map((x) => x.trim())
    .filter(Boolean);
}

function parseEnv(s: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const part of s.split(",")) {
    const p = part.trim();
    if (!p) continue;
    const eq = p.indexOf("=");
    if (eq <= 0) continue;
    const key = p.slice(0, eq).trim();
    const value = p.slice(eq + 1).trim();
    if (key) env[key] = value;
  }
  return env;
}

export function SettingsModal() {
  const t = useT();
  const settings = useStore((s) => s.settings);
  const agents = useStore((s) => s.agents);
  const saveSettings = useStore((s) => s.saveSettings);
  const closeSettings = useStore((s) => s.closeSettings);

  const [draft, setDraft] = useState<Settings>(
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
          router_fast: "",
          router_reasoning: "",
          router_code: "",
        },
  );
  const [mcp, setMcp] = useState<McpDraft[]>(() =>
    (settings?.mcp_servers ?? []).map((m) => ({
      name: m.name ?? "",
      command: m.command ?? "",
      args: (m.args ?? []).join(", "),
      env: Object.entries(m.env ?? {})
        .map(([k, v]) => `${k}=${v}`)
        .join(", "),
      trusted: !!m.trusted,
    })),
  );
  const [error, setError] = useState<string | null>(null);
  const [testState, setTestState] = useState<Record<string, string>>({});
  const [testingName, setTestingName] = useState<string | null>(null);

  const runTest = async (name: string) => {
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

  if (!settings) return null;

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

  const modelsText = (models: string[]) => models.join(", ");

  const save = async () => {
    const names = draft.providers.map((p) => p.name.trim());
    if (names.some((n) => !n)) {
      setError(t.errName);
      return;
    }
    if (new Set(names).size !== names.length) {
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
      setError(t.errMcp);
      return;
    }
    const clean: Settings = {
      ...draft,
      providers: draft.providers.map((p, i) => ({
        ...p,
        name: names[i],
        models: modelsText(p.models)
          .split(",")
          .map((m) => m.trim())
          .filter(Boolean),
      })),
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

  const modelPairs = cleanModels(draft);

  const addPreset = (p: QuickPreset) => {
    setDraft((d) => {
      let name = p.name;
      let n = 2;
      while (d.providers.some((x) => x.name === name)) {
        name = `${p.name} ${n++}`;
      }
      return {
        ...d,
        providers: [
          ...d.providers,
          { name, kind: p.kind, base_url: p.base_url, api_key: p.api_key, models: p.models },
        ],
      };
    });
  };
  const subagents = agents.filter((a) => a.mode === "subagent");

  return (
    <div className="overlay">
      <div className="modal settings-modal">
        <div className="modal-title"><Icon name="gear" size={17} /> {t.settings}</div>

        <div className="settings-scroll">
          <div className="section-label">{t.providersSection}</div>
          <div className="preset-row">
            {QUICK_PRESETS.map((p) => (
              <button key={p.label} type="button" className="preset-chip" onClick={() => addPreset(p)}>
                + {p.label}
              </button>
            ))}
          </div>
          {draft.providers.length === 0 && <div className="empty-hint">{t.noProvidersHint}</div>}
          {draft.providers.map((p, i) => (
            <div key={i} className="provider-card">
              <div className="provider-row">
                <input
                  className="grow"
                  placeholder={t.namePh}
                  value={p.name}
                  onChange={(e) => updateProvider(i, { name: e.target.value })}
                />
                <select
                  value={p.kind}
                  onChange={(e) => updateProvider(i, { kind: e.target.value as ProviderKind })}
                >
                  <option value="anthropic">anthropic</option>
                  <option value="openai">openai</option>
                </select>
                <button
                  className="icon-btn danger"
                  title={t.deleteSession}
                  onClick={() =>
                    setDraft((d) => ({
                      ...d,
                      providers: d.providers.filter((_, j) => j !== i),
                    }))
                  }
                >
                  ✕
                </button>
                <button
                  className="ghost"
                  disabled={testingName !== null}
                  title={t.testEndpoint}
                  onClick={() => void runTest(names[i])}
                >
                  {testingName === names[i] ? t.testing : t.testEndpoint}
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
                  value={modelsText(p.models)}
                  onChange={(e) =>
                    updateProvider(i, {
                      models: e.target.value.split(",").map((m) => m.trim()),
                    })
                  }
                />
              </div>
              {p.kind === "openai" && (
                <div className="provider-row">
                  <label className="field grow">
                    <span>{t.maxTokensFieldLabel}</span>
                    <select
                      value={p.max_tokens_field ?? ""}
                      onChange={(e) => updateProvider(i, { max_tokens_field: e.target.value })}
                    >
                      <option value="">auto</option>
                      <option value="max_tokens">max_tokens</option>
                      <option value="max_completion_tokens">max_completion_tokens</option>
                    </select>
                  </label>
                </div>
              )}
              {p.kind === "openai" && (
                <div className="provider-hint">{t.maxTokensFieldHint}</div>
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
                <div className="provider-hint">
                  {testState[names[i]].startsWith("OK") ? "✓ " : "✗ "}
                  {testState[names[i]]}
                </div>
              )}
              <div className="provider-hint">{PRESETS[p.kind].hint}</div>
            </div>
          ))}
          <button
            className="ghost add-provider"
            onClick={() =>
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
              }))
            }
          >
            {t.addProvider}
          </button>

          <div className="section-label">{t.defaultModel}</div>
          <select
            className="full"
            value={
              draft.default_provider && draft.default_model
                ? `${draft.default_provider}||${draft.default_model}`
                : ""
            }
            onChange={(e) => {
              const [provider, model] = e.target.value.split("||");
              setDraft((d) => ({
                ...d,
                default_provider: provider || null,
                default_model: model || "",
              }));
            }}
          >
            <option value="">—</option>
            {modelPairs.map(({ provider, model }) => (
              <option key={`${provider}||${model}`} value={`${provider}||${model}`}>
                {provider} · {model}
              </option>
            ))}
          </select>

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
                    context_limit: Math.max(4000, Math.floor(Number(e.target.value) || 128000)),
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
          <div className="provider-hint">{t.thinkingHint}</div>

          <div className="section-label">{t.searchKeyLabel}</div>
          <input
            className="full"
            type="password"
            placeholder="Brave Search API key"
            value={draft.search_api_key ?? ""}
            onChange={(e) => setDraft((d) => ({ ...d, search_api_key: e.target.value }))}
          />
          <div className="provider-hint">{t.searchKeyHint}</div>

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
                  className="icon-btn danger"
                  title={t.deleteSession}
                  onClick={() => setMcp((prev) => prev.filter((_, j) => j !== i))}
                >
                  ✕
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
                  placeholder={t.mcpEnvPh}
                  value={m.env}
                  onChange={(e) => updateMcp(i, { env: e.target.value })}
                />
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
            className="ghost add-provider"
            onClick={() =>
              setMcp((prev) => [
                ...prev,
                { name: "", command: "", args: "", env: "", trusted: false },
              ])
            }
          >
            {t.addMcp}
          </button>
          <div className="provider-hint">{t.mcpHint}</div>

          <div className="section-label">{t.agentModelsSection}</div>
          {subagents.map((a) => (
            <div key={a.name} className="provider-row">
              <label className="field">
                <span>{a.name}</span>
                <select
                  className="full"
                  value={draft.agent_models?.[a.name] ?? ""}
                  onChange={(e) => setAgentModel(a.name, e.target.value)}
                >
                  <option value="">{t.agentDefaultModel}</option>
                  {modelPairs.map(({ provider, model }) => (
                    <option key={`${provider}||${model}`} value={`${provider}||${model}`}>
                      {provider} · {model}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          ))}
          <div className="provider-hint">{t.agentModelsHint}</div>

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
                className="icon-btn danger"
                title={t.revokeAll}
                onClick={() =>
                  setDraft((d) => ({
                    ...d,
                    trusted_projects: (d.trusted_projects ?? []).filter((x) => x !== p),
                  }))
                }
              >
                ✕
              </button>
            </div>
          ))}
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

          <div className="section-label">{t.routerSection}</div>
          <label className="field">
            <span>{t.routerModeLabel}</span>
            <select
              className="full"
              value={draft.router_mode ?? "manual"}
              onChange={(e) => setDraft((d) => ({ ...d, router_mode: e.target.value }))}
            >
              <option value="manual">{t.routerManual}</option>
              <option value="auto">{t.routerAuto}</option>
              <option value="smart">{t.routerSmart}</option>
            </select>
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
                  onChange={(e) => setDraft((d) => ({ ...d, router_reasoning: e.target.value }))}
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

          <div className="section-label">{t.updateTitle}</div>
          <UpdatePanel />
        </div>

        {error && <div className="form-error">{error}</div>}

        <div className="modal-actions">
          <button className="ghost" onClick={closeSettings}>
            {t.cancel}
          </button>
          <button className="primary" onClick={() => void save()}>
            {t.save}
          </button>
        </div>
      </div>
    </div>
  );
}

function cleanModels(draft: Settings) {
  const pairs: { provider: string; model: string }[] = [];
  for (const p of draft.providers) {
    const models = Array.isArray(p.models) ? p.models : [];
    for (const m of models) {
      const mm = typeof m === "string" ? m.trim() : "";
      if (mm) pairs.push({ provider: p.name, model: mm });
    }
  }
  return pairs;
}
