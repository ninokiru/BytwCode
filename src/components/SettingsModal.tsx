import { useState } from "react";
import { useStore } from "../store";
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
      setError("Every provider needs a name.");
      return;
    }
    if (new Set(names).size !== names.length) {
      setError("Provider names must be unique.");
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
        <div className="modal-title">⚙ Settings</div>

        <div className="settings-scroll">
          <div className="section-label">Providers</div>
          {draft.providers.length === 0 && (
            <div className="empty-hint">
              No providers yet — add one to start. Tip: custom API của bạn = kind{" "}
              <code>openai</code> + base URL của bạn.
            </div>
          )}
          {draft.providers.map((p, i) => (
            <div key={i} className="provider-card">
              <div className="provider-row">
                <input
                  className="grow"
                  placeholder="Name (e.g. OpenRouter)"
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
                  title="Remove provider"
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
                  placeholder="API key"
                  value={p.api_key}
                  onChange={(e) => updateProvider(i, { api_key: e.target.value })}
                />
              </div>
              <div className="provider-row">
                <input
                  className="grow"
                  placeholder="Models, comma separated (e.g. claude-sonnet-4-5, gpt-4o)"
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
            + Add provider
          </button>

          <div className="section-label">Default model</div>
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
            <option value="">— none —</option>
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
            Cancel
          </button>
          <button className="primary" onClick={() => void save()}>
            Save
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
