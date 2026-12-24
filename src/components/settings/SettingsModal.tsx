import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon, type IconName } from "@/components/Icon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { useStore, useT } from "@/store";
import type { EvalResultRow, ProviderConfig, Settings } from "@/types";
import { ProvidersTab } from "./ProvidersTab";
import { cn } from "@/lib/utils";
import { showError } from "@/store";

type SettingsTab =
  | "general" | "appearance" | "shortcuts" | "snapshots" | "providers" | "generation"
  | "mcp" | "skills" | "scheduled" | "source" | "storage" | "connections" | "archive"
  | "security" | "audit" | "eval" | "router" | "diagnostics" | "updates";

const TAB_DESCRIPTIONS: Record<string, { vi: string; en: string }> = {
  general: { vi: "Ngôn ngữ, hành vi agent và tuỳ chọn vận hành hàng ngày.", en: "Language, agent behavior and daily operation options." },
  appearance: { vi: "Chủ đề sáng/tối, cỡ chữ.", en: "Light/dark theme and font size." },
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

const TABS: { id: SettingsTab; icon: IconName }[] = [
  { id: "general", icon: "sliders" },
  { id: "appearance", icon: "palette" },
  { id: "shortcuts", icon: "keyboard" },
  { id: "providers", icon: "bot" },
  { id: "mcp", icon: "plug" },
  { id: "skills", icon: "sparkles" },
  { id: "scheduled", icon: "calendar" },
  { id: "source", icon: "branch" },
  { id: "updates", icon: "refresh" },
  { id: "generation", icon: "cpu" },
  { id: "snapshots", icon: "camera" },
  { id: "storage", icon: "database" },
  { id: "connections", icon: "link" },
  { id: "security", icon: "shield" },
  { id: "archive", icon: "archive" },
  { id: "router", icon: "zap" },
  { id: "eval", icon: "chart" },
  { id: "audit", icon: "scroll" },
  { id: "diagnostics", icon: "bug" },
];

/** Quote-aware CSV parser so values wrapped in "..." can safely contain commas. */
function parseCsv(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  let inQuote = false;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === '"') {
      if (inQuote && s[i + 1] === '"') { cur += '"'; i++; continue; }
      inQuote = !inQuote;
      continue;
    }
    if ((ch === "," || ch === "\n") && !inQuote) { out.push(cur); cur = ""; continue; }
    cur += ch;
  }
  if (cur.trim()) out.push(cur);
  return out.map((x) => x.trim()).filter(Boolean);
}


function formatModelsInput(models: string[]): string {
  return (models ?? []).join(", ");
}

export function SettingsModal() {
  const t = useT();
  const lang = useStore((s) => s.lang);
  const settings = useStore((s) => s.settings);
  const closeSettings = useStore((s) => s.closeSettings);
  const saveSettings = useStore((s) => s.saveSettings);
  const theme = useStore((s) => s.theme);
  const toggleTheme = useStore((s) => s.toggleTheme);
  const toggleLang = useStore((s) => s.toggleLang);
  const fontScale = useStore((s) => s.fontScale);
  const setFontScale = useStore((s) => s.setFontScale);
  const sendOnEnter = useStore((s) => s.sendOnEnter);
  const setSendOnEnter = useStore((s) => s.setSendOnEnter);
  const reducedMotion = useStore((s) => s.reducedMotion);
  const setReducedMotion = useStore((s) => s.setReducedMotion);

  const [tab, setTab] = useState<SettingsTab>("providers");
  const [navQuery, setNavQuery] = useState("");
  const [draft, setDraft] = useState<Settings>(() =>
    settings
      ? JSON.parse(JSON.stringify(settings))
      : {
          providers: [], default_provider: null, default_model: "", max_tokens: 0,
          context_limit: 128000, thinking_budget: 0, mcp_servers: [], agent_models: {},
          search_api_key: "", command_blocklist: [], bash_allowlist: [],
          allow_outside_workspace: false, trusted_projects: [], fallback_models: [],
          check_max_rounds: 3, max_steps: 50, max_tool_repeats: 3, max_turn_tokens: 0,
          max_turn_cost_usd: 0, router_mode: "manual", permission_mode: "ask",
          sandbox_mode: "workspace", auto_review: false, router_fast: "",
          router_reasoning: "", router_code: "",
        },
  );
  const [modelsRaw, setModelsRaw] = useState<string[]>(() =>
    (settings?.providers ?? []).map((p) => formatModelsInput(p.models)),
  );
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [testState, setTestState] = useState<Record<string, string>>({});
  const [testingName, setTestingName] = useState<string | null>(null);
  const [fetchingIdx, setFetchingIdx] = useState<number | null>(null);
  const [localToggles, setLocalToggles] = useState<Record<string, boolean>>({});
  const flipToggle = (key: string) => setLocalToggles((m) => ({ ...m, [key]: m[key] === false ? true : false }));

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeSettings();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [closeSettings]);

  const names = draft.providers.map((p) => p.name.trim());
  const updateProvider = (i: number, patch: Partial<ProviderConfig>) => {
    setDraft((d) => ({
      ...d,
      providers: d.providers.map((p, x) => (x === i ? { ...p, ...patch } : p)),
    }));
  };
  const removeProvider = (i: number) => {
    setDraft((d) => ({ ...d, providers: d.providers.filter((_, x) => x !== i) }));
    setModelsRaw((prev) => prev.filter((_, x) => x !== i));
  };

  const runTest = async (p: ProviderConfig) => {
    const name = p.name.trim();
    if (!name) return;
    setTestingName(name);
    try {
      const res = await invoke<string>("test_provider", { name });
      setTestState((m) => ({ ...m, [name]: res }));
    } catch (e) {
      setTestState((m) => ({ ...m, [name]: String(e) }));
    } finally {
      setTestingName(null);
    }
  };

  const runFetchModels = async (p: ProviderConfig, idx: number) => {
    setFetchingIdx(idx);
    try {
      const ids = await invoke<string[]>("fetch_models", {
        baseUrl: p.base_url,
        apiKey: p.api_key,
        kind: p.kind,
      });
      const current = new Set(p.models);
      const merged = [...p.models, ...ids.filter((id) => !current.has(id))];
      updateProvider(idx, { models: merged });
      setModelsRaw((prev) => {
        const next = [...prev];
        next[idx] = formatModelsInput(merged);
        return next;
      });
    } catch (e) {
      showError(String(e));
    } finally {
      setFetchingIdx(null);
    }
  };

  const save = async () => {
    const parsedProviders = draft.providers.map((p, i) => ({
      ...p,
      name: p.name.trim(),
      models: parseCsv(modelsRaw[i] ?? formatModelsInput(p.models)),
    }));
    if (parsedProviders.some((p) => !p.name)) {
      setError(lang === "vi" ? "Mỗi nhà cung cấp cần tên." : "Every provider needs a name.");
      return;
    }
    const clean: Settings = {
      ...draft,
      providers: parsedProviders,
      thinking_budget: Math.max(0, Math.floor(Number(draft.thinking_budget) || 0)),
      context_limit: Math.max(4000, Math.floor(Number(draft.context_limit) || 128000)),
      max_tokens: Math.max(0, Math.floor(Number(draft.max_tokens) || 0)),
      search_api_key: (draft.search_api_key ?? "").trim(),
      command_blocklist: (draft.command_blocklist ?? []).map((x) => x.trim()).filter(Boolean),
      bash_allowlist: (draft.bash_allowlist ?? []).map((x) => x.trim()).filter(Boolean),
      allow_outside_workspace: !!draft.allow_outside_workspace,
      trusted_projects: draft.trusted_projects ?? [],
      fallback_models: (draft.fallback_models ?? []).map((x) => x.trim()).filter(Boolean),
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
      agent_models: Object.fromEntries(Object.entries(draft.agent_models ?? {}).filter(([, v]) => !!v)),
    };
    if (clean.default_provider && !names.includes(clean.default_provider)) {
      clean.default_provider = null;
      clean.default_model = "";
    }
    setError(null);
    await saveSettings(clean);
    setSaved(true);
    setTimeout(() => setSaved(false), 1800);
  };

  const q = navQuery.trim().toLowerCase();
  const GENERAL = ["general", "appearance", "shortcuts", "providers", "mcp", "skills", "scheduled", "source", "updates"];
  const tabsFor = (group: "core" | "advanced") =>
    TABS.filter((tb) => {
      const inGroup = group === "core" ? GENERAL.includes(tb.id) : !GENERAL.includes(tb.id);
      if (!inGroup) return false;
      if (!q) return true;
      const label = TAB_DESCRIPTIONS[tb.id] ? TAB_DESCRIPTIONS[tb.id][lang] : tb.id;
      return label.toLowerCase().includes(q) || tb.id.includes(q);
    });

  return (
    <Dialog open onOpenChange={(v) => !v && closeSettings()}>
      <DialogContent className="flex h-[86vh] max-h-[86vh] w-[980px] max-w-[95vw] flex-col gap-0 p-0">
        <div className="flex items-center justify-between border-b border-border px-4 py-3">
          <div className="flex min-w-0 items-center gap-2">
            <Icon name="gear" size={16} />
            <span className="text-sm font-semibold">{t.settings}</span>
            <span className="hidden min-w-0 truncate text-[12px] text-muted-foreground md:block">
              · {TAB_DESCRIPTIONS[tab][lang]}
            </span>
          </div>
          <div className="flex items-center gap-2">
            {saved && <span className="text-[12px] text-success">{lang === "vi" ? "Đã lưu" : "Saved"}</span>}
            <Button size="sm" onClick={() => void save()}>
              {lang === "vi" ? "Lưu" : "Save"}
            </Button>
            <button
              type="button"
              aria-label={t.close}
              onClick={closeSettings}
              className="text-muted-foreground hover:text-foreground"
            >
              <Icon name="close" size={15} />
            </button>
          </div>
        </div>

        <div className="flex min-h-0 flex-1">
          {/* Nav: Core / Advanced */}
          <nav className="w-[190px] shrink-0 overflow-y-auto border-r border-border p-2">
            <Input
              value={navQuery}
              onChange={(e) => setNavQuery(e.target.value)}
              placeholder={lang === "vi" ? "Tìm…" : "Search…"}
              className="mb-2"
            />
            {(["core", "advanced"] as const).map((group) => {
              const tabs = tabsFor(group);
              if (tabs.length === 0) return null;
              return (
                <div key={group} className="mb-3">
                  <div className="px-2 pb-1 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                    {group === "core"
                      ? lang === "vi" ? "Cài đặt chung" : "General"
                      : lang === "vi" ? "Nâng cao" : "Advanced"}
                  </div>
                  {tabs.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className={cn(
                        "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-[13px] transition-colors",
                        tab === item.id
                          ? "bg-accent font-medium text-accent-foreground"
                          : "text-muted-foreground hover:bg-muted hover:text-foreground",
                      )}
                      onClick={() => setTab(item.id)}
                    >
                      <Icon name={item.icon} size={15} />
                      <span className="truncate">{TAB_DESCRIPTIONS[item.id][lang].split("—")[0].split(".")[0]}</span>
                    </button>
                  ))}
                </div>
              );
            })}
          </nav>

          {/* Content */}
          <div className="min-h-0 flex-1 overflow-y-auto p-4">
            <div className="mx-auto max-w-[640px]">
              {error && (
                <div className="mb-3 rounded-md border border-destructive/40 px-3 py-2 text-[12.5px] text-destructive">
                  {error}
                </div>
              )}
              {tab === "providers" && (
                <ProvidersTab
                  draft={draft}
                  modelsRaw={modelsRaw}
                  setModelsRaw={setModelsRaw}
                  updateProvider={updateProvider}
                  removeProvider={removeProvider}
                  setDraft={setDraft}
                  testState={testState}
                  testingName={testingName}
                  runTest={runTest}
                  fetchingIdx={fetchingIdx}
                  runFetchModels={runFetchModels}
                />
              )}
              {tab === "general" && (
                <SettingsSection title={lang === "vi" ? "Giao diện & Trải nghiệm" : "Appearance & Experience"}>
                  <Row label={lang === "vi" ? "Chủ đề màu" : "Color theme"}>
                    <Button variant="outline" size="sm" onClick={toggleTheme}>
                      <Icon name={theme === "dark" ? "sun" : "moon"} size={14} />
                      {theme === "dark" ? "Dark" : "Light"}
                    </Button>
                  </Row>
                  <Row label={t.language}>
                    <Button variant="outline" size="sm" onClick={toggleLang}>
                      {lang === "vi" ? "Tiếng Việt (VI)" : "English (EN)"}
                    </Button>
                  </Row>
                  <Row label={lang === "vi" ? "Cỡ chữ" : "Font size"}>
                    <div className="flex gap-0.5 rounded-lg bg-muted p-0.5">
                      {(["compact", "normal", "comfort"] as const).map((sc) => (
                        <button
                          key={sc}
                          type="button"
                          className={cn(
                            "rounded-md px-2.5 py-0.5 text-[12px] font-medium",
                            fontScale === sc ? "bg-background text-foreground shadow-sm" : "text-muted-foreground",
                          )}
                          onClick={() => setFontScale(sc)}
                        >
                          {sc === "compact" ? "S" : sc === "normal" ? "M" : "L"}
                        </button>
                      ))}
                    </div>
                  </Row>
                  <SwitchRow
                    label={lang === "vi" ? "Nhấn Enter để gửi (tắt: Ctrl+Enter)" : "Press Enter to send (off: Ctrl+Enter)"}
                    checked={sendOnEnter}
                    onChange={setSendOnEnter}
                  />
                  <SwitchRow
                    label={lang === "vi" ? "Giảm hiệu ứng chuyển động" : "Reduce motion animations"}
                    checked={reducedMotion}
                    onChange={setReducedMotion}
                  />
                </SettingsSection>
              )}
              {tab === "appearance" && (
                <SettingsSection title={lang === "vi" ? "Giao diện" : "Appearance"}>
                  <Row label={lang === "vi" ? "Chủ đề màu" : "Color theme"}>
                    <Button variant="outline" size="sm" onClick={toggleTheme}>
                      <Icon name={theme === "dark" ? "sun" : "moon"} size={14} />
                      {theme === "dark" ? "Dark" : "Light"}
                    </Button>
                  </Row>
                  <Row label={lang === "vi" ? "Cỡ chữ" : "Font size"}>
                    <div className="flex gap-0.5 rounded-lg bg-muted p-0.5">
                      {(["compact", "normal", "comfort"] as const).map((sc) => (
                        <button
                          key={sc}
                          type="button"
                          className={cn(
                            "rounded-md px-2.5 py-0.5 text-[12px] font-medium",
                            fontScale === sc ? "bg-background text-foreground shadow-sm" : "text-muted-foreground",
                          )}
                          onClick={() => setFontScale(sc)}
                        >
                          {sc === "compact" ? "S" : sc === "normal" ? "M" : "L"}
                        </button>
                      ))}
                    </div>
                  </Row>
                </SettingsSection>
              )}
              {tab === "generation" && (
                <SettingsSection title={lang === "vi" ? "Sinh & giới hạn" : "Generation & limits"}>
                  <NumberField label={t.maxTokensLabel ?? "Max tokens (0 = auto)"} value={draft.max_tokens ?? 0} onChange={(v) => setDraft((d) => ({ ...d, max_tokens: v }))} />
                  <NumberField label={lang === "vi" ? "Giới hạn context" : "Context limit"} value={draft.context_limit ?? 128000} onChange={(v) => setDraft((d) => ({ ...d, context_limit: v }))} />
                  <NumberField label={lang === "vi" ? "Ngân sách suy luận (0 = tắt)" : "Thinking budget (0 = off)"} value={draft.thinking_budget ?? 0} onChange={(v) => setDraft((d) => ({ ...d, thinking_budget: v }))} />
                  <NumberField label={lang === "vi" ? "Giới hạn token mỗi lượt (0 = tắt)" : "Per-turn token cap (0 = off)"} value={draft.max_turn_tokens ?? 0} onChange={(v) => setDraft((d) => ({ ...d, max_turn_tokens: v }))} />
                  <NumberField label={lang === "vi" ? "Chi phí tối đa mỗi lượt ($, 0 = tắt)" : "Max turn cost ($, 0 = off)"} value={draft.max_turn_cost_usd ?? 0} onChange={(v) => setDraft((d) => ({ ...d, max_turn_cost_usd: v }))} />
                  <NumberField label={lang === "vi" ? "Số vòng kiểm tra tối đa" : "Max check rounds"} value={draft.check_max_rounds ?? 3} onChange={(v) => setDraft((d) => ({ ...d, check_max_rounds: v }))} />
                  <NumberField label={lang === "vi" ? "Số bước tối đa" : "Max steps"} value={draft.max_steps ?? 50} onChange={(v) => setDraft((d) => ({ ...d, max_steps: v }))} />
                  <NumberField label={lang === "vi" ? "Giới hạn lặp tool" : "Max tool repeats"} value={draft.max_tool_repeats ?? 3} onChange={(v) => setDraft((d) => ({ ...d, max_tool_repeats: v }))} />
                  <SwitchRow
                    label={lang === "vi" ? "Tự động review bởi subagent" : "Auto review by subagent"}
                    checked={!!draft.auto_review}
                    onChange={(v) => setDraft((d) => ({ ...d, auto_review: v }))}
                  />
                  <TextField label={lang === "vi" ? "Brave Search API key" : "Brave Search API key"} value={draft.search_api_key ?? ""} onChange={(v) => setDraft((d) => ({ ...d, search_api_key: v }))} />
                </SettingsSection>
              )}
              {tab === "mcp" && (
                <SettingsSection title="MCP">
                  <div className="mb-2 text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Thêm MCP server bằng dòng lệnh, ví dụ: npx -y @modelcontextprotocol/server-memory — env: KEY=value, cách nhau bởi dấu phẩy."
                      : "Add MCP servers as a command line, e.g. npx -y @modelcontextprotocol/server-memory — env: KEY=value, comma separated."}
                  </div>
                  {(draft.mcp_servers ?? []).length === 0 && (
                    <div className="py-3 text-center text-[12.5px] text-muted-foreground">
                      {lang === "vi" ? "Chưa có MCP server nào." : "No MCP servers yet."}
                    </div>
                  )}
                  {(draft.mcp_servers ?? []).map((m, i) => (
                    <div key={i} className="rounded-lg border border-border p-2.5">
                      <div className="flex items-center gap-2">
                        <Input value={m.name} onChange={(e) => setDraft((d) => ({ ...d, mcp_servers: d.mcp_servers.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) }))} placeholder="name" />
                        <Button variant="ghost" size="icon" onClick={() => setDraft((d) => ({ ...d, mcp_servers: d.mcp_servers.filter((_, j) => j !== i) }))}>
                          <Icon name="trash" size={13} />
                        </Button>
                      </div>
                      <Input value={m.command} onChange={(e) => setDraft((d) => ({ ...d, mcp_servers: d.mcp_servers.map((x, j) => (j === i ? { ...x, command: e.target.value } : x)) }))} placeholder="command" className="mt-1.5" />
                      <Input value={m.args} onChange={(e) => setDraft((d) => ({ ...d, mcp_servers: d.mcp_servers.map((x, j) => (j === i ? { ...x, args: e.target.value.split(",").map((a) => a.trim()).filter(Boolean) } : x)) }))} placeholder="args" className="mt-1.5" />
                      <div className="mt-1.5 flex items-center justify-between">
                        <span className="text-[12px] text-muted-foreground">trusted</span>
                        <Switch checked={m.trusted} onCheckedChange={(v) => setDraft((d) => ({ ...d, mcp_servers: d.mcp_servers.map((x, j) => (j === i ? { ...x, trusted: v } : x)) }))} />
                      </div>
                    </div>
                  ))}
                  <Button
                    variant="outline"
                    className="mt-2"
                    onClick={() => setDraft((d) => ({ ...d, mcp_servers: [...(d.mcp_servers ?? []), { name: "", command: "", args: [], env: {}, trusted: false } as import("@/types").McpServerConfig] }))}
                  >
                    <Icon name="plus" size={13} /> {lang === "vi" ? "Thêm server" : "Add server"}
                  </Button>
                </SettingsSection>
              )}
              {tab === "security" && (
                <SettingsSection title={lang === "vi" ? "Bảo mật" : "Security"}>
                  <SwitchRow
                    label={t.allowOutsideLabel}
                    checked={!!draft.allow_outside_workspace}
                    onChange={(v) => setDraft((d) => ({ ...d, allow_outside_workspace: v }))}
                  />
                  <div className="text-[12px] text-muted-foreground">{t.allowOutsideHint}</div>
                  <TextField label={t.blocklistLabel} value={(draft.command_blocklist ?? []).join(", ")} onChange={(v) => setDraft((d) => ({ ...d, command_blocklist: v.split(",").map((x) => x.trim()).filter(Boolean) }))} />
                  <TextField label={t.allowlistLabel} value={(draft.bash_allowlist ?? []).join(", ")} onChange={(v) => setDraft((d) => ({ ...d, bash_allowlist: v.split(",").map((x) => x.trim()).filter(Boolean) }))} />
                  <div className="text-[12px] text-muted-foreground">{t.allowlistHint}</div>
                </SettingsSection>
              )}
              {tab === "router" && (
                <SettingsSection title={lang === "vi" ? "Bộ định tuyến model" : "Model router"}>
                  <TextField label={lang === "vi" ? "Model nhanh (task nhỏ)" : "Fast model (small tasks)"} value={draft.router_fast ?? ""} onChange={(v) => setDraft((d) => ({ ...d, router_fast: v }))} />
                  <TextField label={lang === "vi" ? "Model suy luận" : "Reasoning model"} value={draft.router_reasoning ?? ""} onChange={(v) => setDraft((d) => ({ ...d, router_reasoning: v }))} />
                  <TextField label={lang === "vi" ? "Model code" : "Code model"} value={draft.router_code ?? ""} onChange={(v) => setDraft((d) => ({ ...d, router_code: v }))} />
                  <div className="text-[12px] text-muted-foreground">
                    {lang === "vi"
                      ? "Định dạng provider||model. Bỏ trống để dùng model đang chọn."
                      : "Format provider||model. Leave empty to use the selected model."}
                  </div>
                </SettingsSection>
              )}
              {tab === "shortcuts" && (
                <SettingsSection title={lang === "vi" ? "Phím tắt" : "Keybindings"}>
                  {[
                    ["Ctrl+K", t.commandPalette],
                    ["Ctrl+B", t.toggleSidebar],
                    ["Ctrl+N", t.newChat],
                    ["Ctrl+,", t.settings],
                    ["Ctrl+Shift+T", t.thinkTitle],
                    ["Ctrl+`", "Terminal"],
                    ["Ctrl+Shift+D", t.gitDiff],
                  ].map(([k, label]) => (
                    <Row key={k} label={label}>
                      <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px]">{k}</kbd>
                    </Row>
                  ))}
                </SettingsSection>
              )}
              {tab === "snapshots" && (
                <SettingsSection title={lang === "vi" ? "Snapshot" : "Snapshots"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Snapshot tự động trước mỗi lần agent ghi/sửa file để hoàn tác nhanh (tối đa 50/session)."
                      : "Snapshots are created automatically before every write/edit so you can roll back (max 50 per session)."}
                  </div>
                  <SwitchRow
                    label={lang === "vi" ? "Tự động chụp snapshot" : "Auto-snapshot before edits"}
                    checked={localToggles.snap !== false}
                    onChange={() => flipToggle("snap")}
                  />
                </SettingsSection>
              )}
              {tab === "updates" && (
                <SettingsSection title={lang === "vi" ? "Cập nhật" : "Updates"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "App tự kiểm tra bản mới khi khởi động và mỗi 6 tiếng. Cài đặt sẽ khởi động lại app."
                      : "The app checks for updates at startup and every 6 hours. Installing restarts the app."}
                  </div>
                </SettingsSection>
              )}
              {tab === "source" && (
                <SettingsSection title={lang === "vi" ? "Mã nguồn" : "Source control"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Agent dùng git status/diff/commit từ thanh tiêu đề và nút Changes. Thay đổi file hiển thị trong panel Thay đổi."
                      : "The agent uses git status/diff/commit from the title bar and the Changes button. File edits show in the Changes panel."}
                  </div>
                </SettingsSection>
              )}
              {tab === "skills" && (
                <SettingsSection title={lang === "vi" ? "Kỹ năng" : "Skills"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Kỹ năng khai báo trong .bytwcode/skills/ của dự án — agent tự nạp khi khởi động phiên."
                      : "Skills are declared in the project's .bytwcode/skills/ folder — loaded automatically per session."}
                  </div>
                </SettingsSection>
              )}
              {tab === "scheduled" && (
                <SettingsSection title={lang === "vi" ? "Tác vụ định kỳ" : "Scheduled tasks"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Tác vụ định kỳ được tạo qua tool trong hội thoại (theo giờ hoặc webhook)."
                      : "Scheduled tasks are created via the in-chat tool (by schedule or webhook)."}
                  </div>
                </SettingsSection>
              )}
              {tab === "storage" && (
                <SettingsSection title={lang === "vi" ? "Lưu trữ" : "Storage"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Session, checkpoint và artifact nằm trong thư mục app data. Gỡ app không xoá dữ liệu này."
                      : "Sessions, checkpoints and artifacts live in the app data folder. Uninstalling keeps this data."}
                  </div>
                </SettingsSection>
              )}
              {tab === "connections" && (
                <SettingsSection title={lang === "vi" ? "Kết nối" : "Connections"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Thêm dự án phụ qua menu dự án trên thanh tiêu đề — agent chỉ đọc/ghi trong các thư mục đã cho phép."
                      : "Add extra project folders via the title-bar project menu — the agent reads/writes only inside allowed folders."}
                  </div>
                </SettingsSection>
              )}
              {tab === "archive" && (
                <SettingsSection title={lang === "vi" ? "Lưu trữ cũ" : "Archive"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Session ẩn qua menu chuột phải nằm ở đây — mở lại bằng nút khôi phục."
                      : "Sessions hidden via the context menu live here — unhide with the restore button."}
                  </div>
                </SettingsSection>
              )}
              {tab === "audit" && <AuditPanel lang={lang} />}
              {tab === "eval" && <EvalPanel lang={lang} />}
              {tab === "diagnostics" && (
                <SettingsSection title={lang === "vi" ? "Diagnostics" : "Diagnostics"}>
                  <div className="text-[12.5px] text-muted-foreground">
                    {lang === "vi"
                      ? "Log hệ thống hiển thị trong Palette (Ctrl+K) và file app data."
                      : "System logs live in the Palette (Ctrl+K) and the app data folder."}
                  </div>
                </SettingsSection>
              )}
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/* ── Small layout helpers ── */
function SettingsSection({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="space-y-3">
      <h3 className="text-[13px] font-semibold text-foreground">{title}</h3>
      {children}
    </section>
  );
}

function Row({ label, children }: { label: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3 rounded-lg border border-border px-3 py-2">
      <span className="text-[13px] text-foreground">{label}</span>
      {children}
    </div>
  );
}

function SwitchRow({
  label,
  checked,
  onChange,
}: {
  label: React.ReactNode;
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-3 rounded-lg border border-border px-3 py-2">
      <span className="text-[13px] text-foreground">{label}</span>
      <Switch checked={checked} onCheckedChange={onChange} />
    </div>
  );
}

function TextField({ label, value, onChange }: { label: React.ReactNode; value: string; onChange: (v: string) => void }) {
  return (
    <label className="block">
      <span className="mb-1 block text-[12.5px] text-muted-foreground">{label}</span>
      <Input value={value} onChange={(e) => onChange(e.target.value)} />
    </label>
  );
}

function NumberField({
  label,
  value,
  onChange,
}: {
  label: React.ReactNode;
  value: number;
  onChange: (v: number) => void;
}) {
  return (
    <label className="block">
      <span className="mb-1 block text-[12.5px] text-muted-foreground">{label}</span>
      <Input
        type="number"
        value={value}
        onChange={(e) => onChange(Math.max(0, Math.floor(Number(e.target.value) || 0)))}
      />
    </label>
  );
}

/* ── Permission audit panel ── */
function AuditPanel({ lang }: { lang: "vi" | "en" }) {
  const [lines, setLines] = useState<string[]>([]);
  const [filter, setFilter] = useState("");
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    invoke<string[]>("read_audit_log", { limit: 500 })
      .then(setLines)
      .catch(() => setLines([]))
      .finally(() => setLoading(false));
  }, []);
  const f = filter.trim().toLowerCase();
  const shown = f ? lines.filter((l) => l.toLowerCase().includes(f)) : lines;
  return (
    <SettingsSection title={lang === "vi" ? "Nhật ký cấp quyền" : "Permission audit log"}>
      <Input
        placeholder={lang === "vi" ? "Lọc (session / tool / quyết định)…" : "Filter (session / tool / decision)…"}
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
      />
      {loading && <div className="text-[12px] text-muted-foreground">…</div>}
      {!loading && shown.length === 0 && (
        <div className="text-[12.5px] text-muted-foreground">
          {lang === "vi" ? "Chưa có quyết định nào." : "No permission decisions recorded yet."}
        </div>
      )}
      <div className="max-h-72 overflow-y-auto rounded-lg border border-border p-2">
        {shown.map((l, i) => (
          <code key={i} className="block break-all py-0.5 font-mono text-[11.5px] text-foreground">
            {l}
          </code>
        ))}
      </div>
    </SettingsSection>
  );
}

/* ── Eval compare panel ── */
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
      const list = models.split(",").map((m) => m.trim()).filter(Boolean);
      setResults(await invoke<Record<string, EvalResultRow[]>>("eval_compare", { folder: folder.trim(), models: list }));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <SettingsSection title={lang === "vi" ? "So sánh model" : "Eval compare"}>
      <TextField label={lang === "vi" ? "Thư mục scenario (*.json)" : "Scenario folder (*.json)"} value={folder} onChange={setFolder} />
      <TextField label={lang === "vi" ? "Model (phân tách bằng dấu phẩy)" : "Models (comma separated)"} value={models} onChange={setModels} />
      <Button onClick={() => void run()} disabled={busy}>
        {busy ? (lang === "vi" ? "Đang chạy…" : "Running…") : lang === "vi" ? "Chạy so sánh" : "Run comparison"}
      </Button>
      {error && <div className="text-[12.5px] text-destructive">{error}</div>}
      {results &&
        Object.entries(results).map(([model, rows]) => {
          const passed = rows.filter((r) => r.passed).length;
          const tokens = rows.reduce((acc, r) => acc + r.prompt_tokens + r.completion_tokens, 0);
          const secs = rows.reduce((acc, r) => acc + r.duration_secs, 0);
          return (
            <div key={model}>
              <div className="pb-1 text-[12.5px] font-semibold text-foreground">
                {model} — {passed}/{rows.length} · {tokens} tok · {secs.toFixed(1)}s
              </div>
              <div className="overflow-hidden rounded-lg border border-border">
                {rows.map((r) => (
                  <div key={r.name} className="flex items-center gap-2 border-b border-border px-2 py-1.5 text-[12px] last:border-0">
                    <Icon name={r.passed ? "check" : "close"} size={12} className={r.passed ? "text-success" : "text-destructive"} />
                    <span className="min-w-0 flex-1 truncate">{r.name}</span>
                    <span className="shrink-0 text-muted-foreground">{r.duration_secs.toFixed(1)}s</span>
                    <span className="shrink-0 text-muted-foreground">{r.prompt_tokens + r.completion_tokens} tok</span>
                  </div>
                ))}
              </div>
            </div>
          );
        })}
    </SettingsSection>
  );
}
