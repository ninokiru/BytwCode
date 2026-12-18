import { useState } from "react";
import { useStore, useT } from "../store";
import type { ProviderConfig, ProviderKind, Settings } from "../types";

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

export function SettingsModal() {
  const t = useT();
  const settings = useStore((s) => s.settings);
  const saveSettings = useStore((s) => s.saveSettings);
  const closeSettings = useStore((s) => s.closeSettings);

  const [draft, setDraft] = useState<Settings>(
    settings
      ? JSON.parse(JSON.stringify(settings))
      : { providers: [], default_provider: null, default_model: "" },
  );
  const [error, setError] = useState<string | null>(null);

  if (!settings) return null;

  const updateProvider = (i: number, patch: Partial<ProviderConfig>) => {
    setDraft((d) => ({
      ...d,
      providers: d.providers.map((p, j) => (j === i ? { ...p, ...patch } : p)),
    }));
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
    };
    if (clean.default_provider && !names.includes(clean.default_provider)) {
      clean.default_provider = null;
      clean.default_model = "";
    }
    setError(null);
    await saveSettings(clean);
  };

  const modelPairs = cleanModels(draft);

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
