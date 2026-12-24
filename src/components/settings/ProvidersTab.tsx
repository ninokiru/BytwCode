import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Icon } from "@/components/Icon";
import { PROVIDER_PRESETS, type QuickPreset } from "@/provider-presets";
import type { ProviderConfig, Settings } from "@/types";
import { useStore, useT } from "@/store";
import { cn } from "@/lib/utils";

/** Providers tab: configured providers as collapsible cards + a "+ Add
 * Provider" command popover that filters all 100+ presets (popular first). */
export function ProvidersTab({
  draft,
  modelsRaw,
  setModelsRaw,
  updateProvider,
  removeProvider,
  setDraft,
  testState,
  testingName,
  runTest,
  fetchingIdx,
  runFetchModels,
}: {
  draft: Settings;
  modelsRaw: string[];
  setModelsRaw: React.Dispatch<React.SetStateAction<string[]>>;
  updateProvider: (i: number, patch: Partial<ProviderConfig>) => void;
  removeProvider: (i: number) => void;
  setDraft: React.Dispatch<React.SetStateAction<Settings>>;
  testState: Record<string, string>;
  testingName: string | null;
  runTest: (p: ProviderConfig) => Promise<void>;
  fetchingIdx: number | null;
  runFetchModels: (p: ProviderConfig, idx: number) => Promise<void>;
}) {
  const t = useT();
  const lang = useStore((s) => s.lang);
  const [addOpen, setAddOpen] = useState(false);
  const [presetQuery, setPresetQuery] = useState("");
  const [openIdx, setOpenIdx] = useState<number | null>(null);

  const POPULAR_FIRST = ["Anthropic", "OpenAI", "DeepSeek", "OpenRouter", "Google", "Groq", "Ollama", "LM Studio", "NVIDIA", "Qwen", "GLM", "Kimi", "Zhipu"];
  const sorted = [...PROVIDER_PRESETS].sort((a, b) => {
    const ra = POPULAR_FIRST.findIndex((x) => a.label.includes(x));
    const rb = POPULAR_FIRST.findIndex((x) => b.label.includes(x));
    return (ra === -1 ? 99 : ra) - (rb === -1 ? 99 : rb) || a.label.localeCompare(b.label);
  });
  const filtered = sorted.filter((p) => p.label.toLowerCase().includes(presetQuery.trim().toLowerCase()));

  const addPreset = (p: QuickPreset) => {
    let name = p.name;
    let n = 2;
    while (draft.providers.some((x) => x.name === name)) name = `${p.name} ${n++}`;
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
          // Capabilities come from the preset — never hardcoded defaults.
          capabilities: {
            tools: p.capabilities?.tools ?? true,
            vision: p.capabilities?.vision ?? false,
            reasoning: p.capabilities?.reasoning ?? true,
          },
        },
      ],
    }));
    setModelsRaw((prev) => [...prev, (p.models ?? []).join(", ")]);
    setAddOpen(false);
    setPresetQuery("");
    setOpenIdx(draft.providers.length);
  };

  return (
    <div className="space-y-3">
      {/* Add provider: command popover, popular presets first, search filters all */}
      <div className="flex items-center justify-between gap-2">
        <span className="text-[13px] font-semibold text-foreground">
          {t.providersSection}
        </span>
        <Popover open={addOpen} onOpenChange={setAddOpen}>
          <PopoverTrigger asChild>
            <Button size="sm">
              <Icon name="plus" size={13} /> {t.addProviderBtn}
            </Button>
          </PopoverTrigger>
          <PopoverContent align="end" className="w-[300px] p-0">
            <Command>
              <CommandInput placeholder={t.presetSearch} value={presetQuery} onValueChange={setPresetQuery} />
              <CommandList>
                <CommandEmpty>{t.noResults}</CommandEmpty>
                {!presetQuery && (
                  <CommandGroup heading={t.popularProviders}>
                    {filtered.slice(0, 8).map((p) => (
                      <CommandItem key={p.label} onSelect={() => addPreset(p)}>
                        <Icon name="plus" size={12} className="text-muted-foreground" />
                        <span className="flex-1 truncate">{p.label}</span>
                      </CommandItem>
                    ))}
                  </CommandGroup>
                )}
                {presetQuery && (
                  <CommandGroup heading={t.allProviders}>
                    {filtered.map((p) => (
                      <CommandItem key={p.label} onSelect={() => addPreset(p)}>
                        <Icon name="plus" size={12} className="text-muted-foreground" />
                        <span className="flex-1 truncate">{p.label}</span>
                      </CommandItem>
                    ))}
                  </CommandGroup>
                )}
              </CommandList>
            </Command>
          </PopoverContent>
        </Popover>
      </div>

      {/* Configured providers */}
      {draft.providers.length === 0 && (
        <div className="rounded-lg border border-dashed border-border py-8 text-center text-[12.5px] text-muted-foreground">
          {t.noProvidersHint}
        </div>
      )}
      {draft.providers.map((p, i) => {
        const open = openIdx === i;
        const test = testState[p.name.trim()] ?? "";
        return (
          <div key={i} className="rounded-lg border border-border">
            <button
              type="button"
              className="flex w-full items-center gap-2 px-3 py-2 text-left"
              onClick={() => setOpenIdx(open ? null : i)}
            >
              <Icon name={open ? "chevUp" : "chevDown"} size={12} className="shrink-0 text-muted-foreground" />
              <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-foreground">{p.name}</span>
              <span className="shrink-0 rounded px-1.5 py-0.5 text-[10.5px] text-muted-foreground bg-muted">
                {p.kind}
              </span>
              {test && (
                <span
                  className={cn(
                    "shrink-0 text-[11px]",
                    test.startsWith("OK") ? "text-success" : "text-destructive",
                  )}
                >
                  {test.slice(0, 40)}
                </span>
              )}
              <button
                type="button"
                className="shrink-0 text-muted-foreground hover:text-destructive"
                title={t.close}
                onClick={(e) => {
                  e.stopPropagation();
                  removeProvider(i);
                }}
              >
                <Icon name="trash" size={13} />
              </button>
            </button>
            {open && (
              <div className="space-y-2.5 border-t border-border p-3">
                <Field label={t.namePh}>
                  <Input value={p.name} onChange={(e) => updateProvider(i, { name: e.target.value })} />
                </Field>
                <Field label="Base URL">
                  <Input value={p.base_url} onChange={(e) => updateProvider(i, { base_url: e.target.value })} placeholder={p.base_url || "https://…"} />
                </Field>
                <Field label="API key">
                  <Input
                    type="password"
                    value={p.api_key}
                    onChange={(e) => updateProvider(i, { api_key: e.target.value })}
                    placeholder={p.api_key_set ? "••••••••" : "sk-…"}
                  />
                </Field>
                <Field label={lang === "vi" ? "Models (phân tách bởi dấu phẩy)" : "Models (comma separated)"}>
                  <Input
                    value={modelsRaw[i] ?? ""}
                    onChange={(e) => setModelsRaw((prev) => {
                      const next = [...prev];
                      next[i] = e.target.value;
                      return next;
                    })}
                  />
                </Field>
                <div className="flex flex-wrap items-center gap-2">
                  <Button variant="outline" size="sm" onClick={() => void runFetchModels(p, i)} disabled={fetchingIdx === i}>
                    <Icon name="refresh" size={13} className={fetchingIdx === i ? "animate-spin" : undefined} />
                    {t.fetchModelsBtn}
                  </Button>
                  <Button variant="outline" size="sm" onClick={() => void runTest(p)} disabled={testingName === p.name.trim()}>
                    <Icon name="zap" size={13} />
                    {t.testModelBtn}
                  </Button>
                  {test && (
                    <span className={cn("text-[11.5px]", test.startsWith("OK") ? "text-success" : "text-destructive")}>
                      {test}
                    </span>
                  )}
                </div>
                <details className="rounded-md border border-border p-2">
                  <summary className="cursor-pointer text-[12.5px] text-muted-foreground">
                    {t.advancedCaps}
                  </summary>
                  <div className="mt-2 space-y-2">
                    {(["tools", "vision", "reasoning"] as const).map((cap) => (
                      <div key={cap} className="flex items-center justify-between">
                        <span className="text-[12.5px] text-foreground">{cap}</span>
                        <Switch
                          checked={p.capabilities?.[cap] ?? (cap === "tools")}
                          onCheckedChange={(v) => updateProvider(i, { capabilities: { tools: p.capabilities?.tools ?? true, vision: p.capabilities?.vision ?? false, reasoning: p.capabilities?.reasoning ?? true, [cap]: v } })}
                        />
                      </div>
                    ))}
                    <Field label="max_tokens field">
                      <Input
                        value={p.max_tokens_field ?? ""}
                        placeholder="auto"
                        onChange={(e) => updateProvider(i, { max_tokens_field: e.target.value })}
                      />
                    </Field>
                  </div>
                </details>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}

function Field({ label, children }: { label: React.ReactNode; children: React.ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-[12px] text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}
