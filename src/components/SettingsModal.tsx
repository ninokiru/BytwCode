import { useState } from "react";
import { useStore, useT } from "../store";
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

interface McpDraft {
  name: string;
  command: string;
  args: string;
  env: string;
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
    })),
  );
  const [error, setError] = useState<string | null>(null);

  if (!settings) return null;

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
      })),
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
  const subagents = agents.filter((a) => a.mode === "subagent");

  return (
    <div className="overlay">
      <div className="modal settings-modal">
        <div className="modal-title">⚙ {t.settings}</div>

        <div className="settings-scroll">
          <div className="section-label">{t.providersSection}</div>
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
            </div>
          ))}
          <button
            className="ghost add-provider"
            onClick={() => setMcp((prev) => [...prev, { name: "", command: "", args: "", env: "" }])}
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
