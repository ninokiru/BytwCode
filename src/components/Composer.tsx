import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError, THINK_BUDGET, THINK_LABELS, type ThinkLevel, type AgentMode } from "@/store";
import { ModelSelector } from "@/components/ai-elements/model-selector";
import { ContextMeter } from "@/components/ai-elements/context";
import { Icon, type IconName } from "./Icon";
import { cn } from "@/lib/utils";

interface PendingImage {
  id: string;
  media_type: string;
  data: string;
}

const MAX_IMAGES = 8;
const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

export function Composer({ centered }: { centered?: boolean }) {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const commands = useStore((s) => s.commands);
  const compacting = useStore((s) => s.compacting);
  const send = useStore((s) => s.send);
  const compact = useStore((s) => s.compact);
  const settings = useStore((s) => s.settings);
  const thinkLevel = useStore((s) => s.thinkLevel);
  const setThinkLevel = useStore((s) => s.setThinkLevel);
  const modelCaps = useStore((s) => s.modelCaps);
  const loadModelCaps = useStore((s) => s.loadModelCaps);
  const selectedModel = useStore((s) => s.selectedModel);
  const setSelectedModel = useStore((s) => s.setSelectedModel);
  const selectedAgent = useStore((s) => s.selectedAgent);
  const setSelectedAgent = useStore((s) => s.setSelectedAgent);
  const stop = useStore((s) => s.stop);
  const openUsage = useStore((s) => s.openUsage);
  const sendOnEnter = useStore((s) => s.sendOnEnter);
  const agentModes: { id: AgentMode; label: string; desc: string }[] = [
    { id: "build", label: t.agentBuild, desc: t.agentBuildDesc },
    { id: "plan", label: t.agentPlan, desc: t.agentPlanDesc },
    { id: "review", label: t.agentReview, desc: t.agentReviewDesc },
  ];
  const usage = data?.session.usage;
  const currentModel = selectedModel?.model ?? "";
  const caps = currentModel ? modelCaps[currentModel] : undefined;
  // Unknown models default to showing the picker (never hides capability).
  const modelSupportsThink = caps ? caps.reasoning : true;

  useEffect(() => {
    if (currentModel && !modelCaps[currentModel]) void loadModelCaps(currentModel);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentModel]);

  const [draft, setDraft] = useState("");
  const [atts, setAtts] = useState<PendingImage[]>([]);
  const [fileAtts, setFileAtts] = useState<string[]>([]);
  const [slashIdx, setSlashIdx] = useState(0);
  const [fileSugs, setFileSugs] = useState<string[]>([]);
  const [fileIdx, setFileIdx] = useState(0);
  const [thinkOpen, setThinkOpen] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const thinkWrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!thinkOpen) return;
    const onDown = (e: MouseEvent) => {
      if (thinkWrapRef.current && !thinkWrapRef.current.contains(e.target as Node)) {
        setThinkOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [thinkOpen]);

  const waiting = data?.status === "waiting_permission";
  const locked = waiting || compacting;
  const running = data?.status === "running";
  const cwd = data?.session.cwd ?? "";

  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
  }, [draft, centered]);

  const slashQuery = useMemo(() => {
    if (!draft.startsWith("/")) return null;
    const m = draft.match(/^\/([^\s]*)$/);
    return m ? m[1].toLowerCase() : null;
  }, [draft]);

  const slashItems = useMemo(() => {
    if (slashQuery === null || locked) return [];
    return commands.filter((c) => c.name.toLowerCase().startsWith(slashQuery)).slice(0, 8);
  }, [slashQuery, commands, locked]);

  const atQuery = useMemo(() => {
    const m = draft.match(/(?:^|\s)@([^\s@]*)$/);
    return m ? m[1] : null;
  }, [draft]);

  useEffect(() => {
    setSlashIdx(0);
  }, [slashQuery]);

  useEffect(() => {
    if (atQuery === null || atQuery.length === 0 || !cwd || locked) {
      setFileSugs([]);
      return;
    }
    let alive = true;
    const timer = setTimeout(() => {
      invoke<string[]>("suggest_files", { cwd, query: atQuery })
        .then((list) => {
          if (alive) {
            setFileSugs(list.slice(0, 8));
            setFileIdx(0);
          }
        })
        .catch(() => {
          if (alive) setFileSugs([]);
        });
    }, 180);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [atQuery, cwd, locked]);

  const readFiles = (files: FileList | File[]) => {
    const images = Array.from(files).filter(
      (f) => f.type.startsWith("image/") && f.size > 0 && f.size <= MAX_IMAGE_BYTES,
    );
    for (const f of images) {
      const reader = new FileReader();
      reader.onload = () => {
        const res = typeof reader.result === "string" ? reader.result : "";
        const comma = res.indexOf(",");
        const content = comma >= 0 ? res.slice(comma + 1) : "";
        if (!content) return;
        setAtts((prev) => {
          if (prev.length >= MAX_IMAGES) return prev;
          return [
            ...prev,
            { id: `${Date.now()}-${Math.random().toString(36).slice(2)}`, media_type: f.type || "image/png", data: content },
          ];
        });
      };
      reader.readAsDataURL(f);
    }
  };

  const applySlash = (name: string) => {
    setDraft(`/${name} `);
    textareaRef.current?.focus();
  };

  const applyFile = (path: string) => {
    const m = draft.match(/(?:^|\s)@([^\s@]*)$/);
    if (!m) return;
    const before = draft.slice(0, draft.length - m[1].length - 1);
    setDraft(`${before}@${path} `);
    setFileSugs([]);
    textareaRef.current?.focus();
  };

  const doSend = (text?: string) => {
    const value = (text ?? draft).trim();
    const sending = text === undefined ? atts : [];
    if ((!value && sending.length === 0) || locked || !activeId) return;
    if (value === "/compact" && sending.length === 0) {
      setDraft("");
      setFileSugs([]);
      void compact();
      return;
    }
    const payload = sending.map((a) => ({ media_type: a.media_type, data: a.data }));
    const files = fileAtts;
    const thinking = thinkLevel === "default" ? null : THINK_BUDGET[thinkLevel];
    setDraft("");
    setAtts([]);
    setFileSugs([]);
    void send(value, payload.length > 0 ? payload : undefined, {
      files: files.length > 0 ? files : undefined,
      thinking,
    });
  };

  const ctxLimit = settings?.context_limit || 128000;
  let estChars = 0;
  let estImages = 0;
  for (const m of data?.session.messages ?? []) {
    for (const b of m.blocks) {
      if (b.type === "text") estChars += b.text.length;
      else if (b.type === "thinking") estChars += b.thinking.length;
      else if (b.type === "tool_result") estChars += b.content.length;
      else if (b.type === "tool_use") estChars += JSON.stringify(b.input ?? "").length + b.name.length;
      else if (b.type === "image") estImages += 1;
    }
  }
  const estCtx = Math.round(estChars / 3.5) + estImages * 1600;
  const activeSlash = Math.min(slashIdx, Math.max(0, slashItems.length - 1));
  const activeFile = Math.min(fileIdx, Math.max(0, fileSugs.length - 1));
  const showSlash = slashQuery !== null && slashItems.length > 0;
  const showFiles = atQuery !== null && fileSugs.length > 0;

  return (
    <div className={cn("px-4 pb-4", centered && "pt-2")}>
      <div className="mx-auto w-full max-w-[780px]">
        {/* attachment chips */}
        {(atts.length > 0 || fileAtts.length > 0) && (
          <div className="mb-1.5 flex flex-wrap gap-1.5">
            {atts.map((a) => (
              <span key={a.id} className="inline-flex items-center gap-1.5 rounded-md border border-border bg-card px-2 py-1 text-[12px] text-foreground">
                <Icon name="clip" size={12} className="text-muted-foreground" />
                <span>image · {a.media_type.split("/")[1]}</span>
                <button
                  type="button"
                  aria-label={t.removeImage}
                  onClick={() => setAtts((prev) => prev.filter((x) => x.id !== a.id))}
                  className="text-muted-foreground hover:text-foreground"
                >
                  <Icon name="close" size={11} strokeWidth={2.2} />
                </button>
              </span>
            ))}
            {fileAtts.map((p) => (
              <span key={p} className="inline-flex max-w-[200px] items-center gap-1.5 rounded-md border border-border bg-card px-2 py-1 text-[12px] text-foreground">
                <Icon name="file" size={12} className="shrink-0 text-muted-foreground" />
                <span className="truncate">{p.replace(/^.*[\\/]/, "")}</span>
                <button
                  type="button"
                  aria-label={t.removeImage}
                  onClick={() => setFileAtts((prev) => prev.filter((x) => x !== p))}
                  className="shrink-0 text-muted-foreground hover:text-foreground"
                >
                  <Icon name="close" size={11} strokeWidth={2.2} />
                </button>
              </span>
            ))}
          </div>
        )}

        {/* input card */}
        <div
          className={cn(
            "rounded-2xl border bg-card shadow-sm transition-colors",
            running || locked ? "border-border" : "border-border focus-within:border-foreground/25",
          )}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            if (e.dataTransfer?.files?.length) readFiles(e.dataTransfer.files);
          }}
        >
          {(running || locked) && (
            <div className="flex items-center justify-between px-3.5 pt-2.5">
              <span className="flex items-center gap-1.5 text-[12px] text-muted-foreground">
                <span className={cn("h-1.5 w-1.5 rounded-full", waiting ? "bg-warning animate-pulse" : "bg-success animate-pulse")} />
                {waiting ? t.waitingApproval : running ? t.thinking : t.composerBusy}
              </span>
              {running && (
                <button
                  type="button"
                  onClick={() => void stop()}
                  className="inline-flex h-6 items-center gap-1 rounded-md border border-border px-2 text-[11.5px] text-foreground hover:bg-muted"
                >
                  <Icon name="stop" size={10} /> {t.stop}
                </button>
              )}
            </div>
          )}
          <div className="relative">
            {showSlash && slashItems.length > 0 && (
              <div className="absolute bottom-full left-3 z-30 mb-1 w-[280px] overflow-hidden rounded-lg border border-border bg-popover shadow-xl">
                {slashItems.map((c, i) => (
                  <button
                    key={c.name}
                    type="button"
                    className={cn(
                      "flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[13px]",
                      i === activeSlash ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted",
                    )}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      applySlash(c.name);
                    }}
                  >
                    <span className="font-mono font-medium text-foreground">/{c.name}</span>
                    <span className="min-w-0 flex-1 truncate text-[11.5px]">{c.description}</span>
                  </button>
                ))}
              </div>
            )}
            {showFiles && fileSugs.length > 0 && (
              <div className="absolute bottom-full left-3 z-30 mb-1 w-[320px] overflow-hidden rounded-lg border border-border bg-popover shadow-xl">
                {fileSugs.map((p, i) => (
                  <button
                    key={p}
                    type="button"
                    className={cn(
                      "flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[13px]",
                      i === activeFile ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted",
                    )}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      applyFile(p);
                    }}
                  >
                    <Icon name="file" size={12} />
                    <span className="min-w-0 flex-1 truncate">{p}</span>
                  </button>
                ))}
              </div>
            )}
            <textarea
              ref={textareaRef}
              value={draft}
              placeholder={locked ? t.composerBusy : running ? t.composerQueued : t.composerIdle}
              disabled={locked}
              onChange={(e) => setDraft(e.target.value)}
              onPaste={(e) => {
                const cd = e.clipboardData;
                if (!cd) return;
                let files: File[] = [];
                if (cd.files && cd.files.length > 0) files = Array.from(cd.files);
                else if (cd.items) {
                  for (const it of Array.from(cd.items)) {
                    if (it.kind === "file" && it.type.startsWith("image/")) {
                      const f = it.getAsFile();
                      if (f) files.push(f);
                    }
                  }
                }
                const imgs = files.filter((f) => f.type.startsWith("image/"));
                if (imgs.length > 0) {
                  e.preventDefault();
                  readFiles(imgs);
                }
              }}
              onKeyDown={(e) => {
                if (showSlash) {
                  if (e.key === "ArrowDown") { e.preventDefault(); setSlashIdx((i) => (i + 1) % slashItems.length); return; }
                  if (e.key === "ArrowUp") { e.preventDefault(); setSlashIdx((i) => (i - 1 + slashItems.length) % slashItems.length); return; }
                  if (e.key === "Enter" || e.key === "Tab") {
                    e.preventDefault();
                    const item = slashItems[activeSlash];
                    if (item) applySlash(item.name);
                    return;
                  }
                  if (e.key === "Escape") { setDraft(draft + " "); return; }
                }
                if (showFiles) {
                  if (e.key === "ArrowDown") { e.preventDefault(); setFileIdx((i) => (i + 1) % fileSugs.length); return; }
                  if (e.key === "ArrowUp") { e.preventDefault(); setFileIdx((i) => (i - 1 + fileSugs.length) % fileSugs.length); return; }
                  if (e.key === "Enter" || e.key === "Tab") {
                    e.preventDefault();
                    const pick = fileSugs[activeFile];
                    if (pick) applyFile(pick);
                    return;
                  }
                }
                if (e.key === "Enter" && (sendOnEnter ? !e.shiftKey : e.ctrlKey || e.metaKey)) {
                  e.preventDefault();
                  doSend();
                }
              }}
              rows={centered ? 2 : 1}
              className="w-full resize-none bg-transparent px-3.5 py-3 text-[14.5px] leading-relaxed text-foreground placeholder:text-muted-foreground focus:outline-none"
            />
          </div>

          {/* controls row */}
          <div className="flex items-center gap-1 px-2 pb-2">
            <input
              ref={fileInput}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              multiple
              hidden
              onChange={(e) => {
                if (e.target.files) readFiles(e.target.files);
                e.target.value = "";
              }}
            />
            <button
              type="button"
              aria-label={t.attachImage}
              disabled={locked}
              onClick={() => fileInput.current?.click()}
              className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-40"
            >
              <Icon name="clip" size={15} />
            </button>
            <button
              type="button"
              aria-label={t.attachFiles}
              disabled={locked}
              onClick={() => {
                invoke<string[]>("pick_files")
                  .then((ps) => {
                    if (ps.length) setFileAtts((prev) => [...new Set([...prev, ...ps])]);
                  })
                  .catch((e) => showError(String(e)));
              }}
              className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-40"
            >
              <Icon name="file" size={15} />
            </button>

            {modelSupportsThink && (
              <div className="relative" ref={thinkWrapRef}>
                <button
                  type="button"
                  className={cn(
                    "inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] font-medium transition-colors",
                    thinkLevel !== "default" && thinkLevel !== "none"
                      ? "bg-muted text-foreground"
                      : "text-muted-foreground hover:bg-muted hover:text-foreground",
                  )}
                  title={`${t.thinkTitle}: ${THINK_LABELS[thinkLevel]}`}
                  onClick={() => setThinkOpen((v) => !v)}
                >
                  <Icon name="sparkles" size={13} />
                  {thinkLevel !== "default" && <span>{THINK_LABELS[thinkLevel]}</span>}
                </button>
                {thinkOpen && (
                  <div className="absolute bottom-full left-0 z-30 mb-1.5 min-w-[168px] rounded-lg border border-border bg-popover p-1 shadow-xl">
                    {(["default", "none", "low", "medium", "high", "extra", "max"] as ThinkLevel[]).map((id) => (
                      <button
                        key={id}
                        type="button"
                        className={cn(
                          "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[13px] text-foreground hover:bg-muted",
                          thinkLevel === id && "bg-muted",
                        )}
                        onClick={() => {
                          setThinkLevel(id);
                          setThinkOpen(false);
                        }}
                      >
                        <Icon name="sparkles" size={12} className="text-muted-foreground" />
                        <span className="flex-1">{THINK_LABELS[id]}</span>
                        {thinkLevel === id && <Icon name="check" size={12} />}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}

            <div className="mx-1 h-4 w-px bg-border" />

            <div className="flex items-center gap-0.5">
              {agentModes.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  title={m.desc}
                  disabled={locked}
                  onClick={() => setSelectedAgent(m.id)}
                  className={cn(
                    "h-7 rounded-md px-2.5 text-[12px] font-medium transition-colors disabled:opacity-40",
                    selectedAgent === m.id ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted hover:text-foreground",
                  )}
                >
                  {m.label}
                </button>
              ))}
            </div>

            <ModelSelector
              groups={(settings?.providers ?? [])
                .filter((p) => p.models.length > 0)
                .map((p) => ({ name: p.name, models: p.models.map((m) => ({ id: m, label: m })) }))}
              value={selectedModel}
              onChange={(provider, model) => setSelectedModel({ provider, model })}
            />

            <div className="flex-1" />

            {usage && (usage.prompt_tokens > 0 || usage.completion_tokens > 0) && (
              <ContextMeter
                promptTokens={usage.prompt_tokens}
                completionTokens={usage.completion_tokens}
                cost={usage.cost_usd}
                estTokens={estCtx}
                limit={ctxLimit}
                onClick={openUsage}
              />
            )}

            <button
              type="button"
              aria-label={t.send}
              onClick={() => doSend()}
              disabled={locked || (!draft.trim() && atts.length === 0 && fileAtts.length === 0)}
              className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground transition-opacity hover:opacity-85 disabled:opacity-30"
            >
              <Icon name="send" size={15} strokeWidth={2.2} />
            </button>
          </div>
        </div>
        {!centered && <div className="pt-1.5 text-center text-[11.5px] text-muted-foreground">{t.composerHint}</div>}
      </div>
    </div>
  );
}

/** Welcome-screen suggestion chips. */
export function SuggestionChips() {
  const t = useT();
  const send = useStore((s) => s.send);
  const chips: { text: string; icon: IconName }[] = [
    { text: t.chip1, icon: "search" },
    { text: t.chip2, icon: "file" },
    { text: t.chip3, icon: "warn" },
    { text: t.chip4, icon: "checklist" },
  ];
  return (
    <div className="flex flex-wrap justify-center gap-1.5">
      {chips.map((c) => (
        <button
          key={c.text}
          type="button"
          className="inline-flex items-center gap-1.5 rounded-full border border-border bg-card px-3 py-1.5 text-[12.5px] text-foreground hover:bg-muted"
          onClick={() => void send(c.text)}
        >
          <Icon name={c.icon} size={13} />
          <span>{c.text}</span>
        </button>
      ))}
    </div>
  );
}
