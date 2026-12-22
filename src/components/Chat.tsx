import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError, THINK_BUDGET, THINK_LABELS, type ThinkLevel, type AgentMode } from "../store";
import { ModelPicker } from "./ModelPicker";
import { fmtCost } from "../utils/format";
import { Mark } from "./Mark";
import { Icon, type IconName } from "./Icon";
import type { CheckpointMeta, ImageAttachment, Message } from "../types";
import { Markdown } from "./Markdown";
import { MessageView, type ToolResults } from "./MessageView";
import { ToolCardFromStream } from "./ToolCard";

function collectResults(messages: Message[]): ToolResults {
  const map: ToolResults = {};
  for (const m of messages) {
    for (const b of m.blocks) {
      if (b.type === "tool_result") {
        map[b.tool_use_id] = { output: b.content, isError: b.is_error };
      }
    }
  }
  return map;
}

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
  const value = selectedModel ? `${selectedModel.provider}||${selectedModel.model}` : "";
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

  // Auto-resize textarea height cleanly up to max-height.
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
    return commands
      .filter((c) => c.name.toLowerCase().startsWith(slashQuery))
      .slice(0, 8);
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
            {
              id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
              media_type: f.type || "image/png",
              data: content,
            },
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
    const payload: ImageAttachment[] = sending.map((a) => ({
      media_type: a.media_type,
      data: a.data,
    }));
    const files = fileAtts;
    const thinking = thinkLevel === "default" ? null : THINK_BUDGET[thinkLevel];
    setDraft("");
    setAtts([]);
    setFileAtts([]);
    setFileSugs([]);
    void send(value, payload, { files, thinking });
  };

  const showSlash = slashItems.length > 0;
  const showFiles = !showSlash && fileSugs.length > 0;
  const activeSlash = Math.min(slashIdx, Math.max(0, slashItems.length - 1));
  const activeFile = Math.min(fileIdx, Math.max(0, fileSugs.length - 1));

  return (
    <div className={`composer${centered ? " centered" : ""}`}>
      <div className="composer-inner">
        {showSlash && (
          <div className="composer-menu">
            {slashItems.map((c, i) => (
              <button
                type="button"
                key={c.name}
                className={`composer-menu-item${i === activeSlash ? " active" : ""}`}
                onMouseDown={(e) => {
                  e.preventDefault();
                  applySlash(c.name);
                }}
              >
                <span className="menu-name">/{c.name}</span>
                <span className="menu-desc">{c.description}</span>
                {c.source === "project" && <span className="menu-badge">project</span>}
              </button>
            ))}
          </div>
        )}
        {showFiles && (
          <div className="composer-menu">
            {fileSugs.map((p, i) => (
              <button
                type="button"
                key={p}
                className={`composer-menu-item${i === activeFile ? " active" : ""}`}
                onMouseDown={(e) => {
                  e.preventDefault();
                  applyFile(p);
                }}
              >
                <Icon name="file" size={13} />
                <span className="menu-name">@{p}</span>
              </button>
            ))}
          </div>
        )}
        {(atts.length > 0 || fileAtts.length > 0) && (
          <div className="attachments">
            {atts.map((a) => (
              <div className="att-preview" key={a.id}>
                <img src={`data:${a.media_type};base64,${a.data}`} alt="" />
                <button
                  type="button"
                  className="att-remove"
                  title={t.removeImage}
                  onClick={() => setAtts((prev) => prev.filter((x) => x.id !== a.id))}
                >
                  <Icon name="close" size={11} strokeWidth={2.2} />
                </button>
              </div>
            ))}
            {fileAtts.map((p) => (
              <div className="att-file" key={p} title={p}>
                <Icon name="file" size={12} />
                <span>{p.replace(/^.*[\\/]/, "")}</span>
                <button
                  type="button"
                  className="att-remove"
                  title={t.removeImage}
                  onClick={() => setFileAtts((prev) => prev.filter((x) => x !== p))}
                >
                  <Icon name="close" size={11} strokeWidth={2.2} />
                </button>
              </div>
            ))}
          </div>
        )}
        <div
          className={`composer-box${running ? " is-running" : ""}${thinkLevel !== "default" && thinkLevel !== "none" ? " think-max" : ""}`}
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            if (e.dataTransfer?.files?.length) readFiles(e.dataTransfer.files);
          }}
        >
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
            className="attach-btn"
            title={t.attachImage}
            disabled={locked}
            onClick={() => fileInput.current?.click()}
          >
            <Icon name="clip" size={16} />
          </button>
          {(running || locked) && (
            <div className="composer-status">
              <span className={`status ${data?.status}`}>
                <span className="status-dot" />
                {data?.status === "waiting_permission" ? t.waitingApproval : t.running}
              </span>
              <button type="button" className="stop-btn" onClick={() => void stop()}>
                <Icon name="stop" size={11} />
                <span>{t.stop}</span>
              </button>
            </div>
          )}
          <div className="composer-input-row">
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
              if (cd.files && cd.files.length > 0) {
                files = Array.from(cd.files);
              } else if (cd.items) {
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
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setSlashIdx((i) => (i + 1) % slashItems.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setSlashIdx((i) => (i - 1 + slashItems.length) % slashItems.length);
                  return;
                }
                if (e.key === "Enter" || e.key === "Tab") {
                  e.preventDefault();
                  const item = slashItems[activeSlash];
                  if (item) applySlash(item.name);
                  return;
                }
                if (e.key === "Escape") {
                  e.preventDefault();
                  setDraft(draft + " ");
                  return;
                }
              }
              if (showFiles) {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setFileIdx((i) => (i + 1) % fileSugs.length);
                  return;
                }
                if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setFileIdx((i) => (i - 1 + fileSugs.length) % fileSugs.length);
                  return;
                }
                if (e.key === "Enter" || e.key === "Tab") {
                  e.preventDefault();
                  const pick = fileSugs[activeFile];
                  if (pick) applyFile(pick);
                  return;
                }
              }
              if (e.key === "Enter" && (sendOnEnter ? !e.shiftKey : (e.ctrlKey || e.metaKey))) {
                e.preventDefault();
                doSend();
              }
            }}
            rows={centered ? 2 : 1}
          />
          </div>
          <div className="composer-foot">
          <button
            type="button"
            className="attach-btn"
            title={t.attachFiles}
            disabled={locked}
            onClick={() => {
              invoke<string[]>("pick_files")
                .then((ps) => {
                  if (ps.length) setFileAtts((prev) => [...new Set([...prev, ...ps])]);
                })
                .catch((e) => showError(String(e)));
            }}
          >
            <Icon name="file" size={15} />
          </button>
          {modelSupportsThink && (
          <div className="think-wrap" ref={thinkWrapRef}>
            <button
              type="button"
              className={`think-max-btn${thinkLevel !== "default" && thinkLevel !== "none" ? " active" : ""}`}
              title={`${t.thinkTitle}: ${THINK_LABELS[thinkLevel]}`}
              onClick={() => setThinkOpen((v) => !v)}
            >
              <Icon name="sparkles" size={14} />
              {thinkLevel !== "default" && (
                <span className="think-max-label">{THINK_LABELS[thinkLevel]}</span>
              )}
            </button>
            {thinkOpen && (
              <div className="think-menu">
                {(
                  [
                    "default",
                    "none",
                    "low",
                    "medium",
                    "high",
                    "extra",
                    "max",
                  ] as ThinkLevel[]
                ).map((id) => (
                  <button
                    type="button"
                    key={id}
                    className={`composer-menu-item${thinkLevel === id ? " active" : ""}`}
                    onClick={() => {
                      setThinkLevel(id);
                      setThinkOpen(false);
                    }}
                  >
                    <Icon name="sparkles" size={12} />
                    <span className="menu-name">{THINK_LABELS[id]}</span>
                    {thinkLevel === id && <Icon name="check" size={12} />}
                  </button>
                ))}
              </div>
            )}
          </div>
          )}
          <div className="composer-sep" aria-hidden="true" />
          <div className="agent-seg" role="group" aria-label={t.agentMode}>
            {agentModes.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`agent-seg-btn${selectedAgent === m.id ? " active" : ""}`}
                title={m.desc}
                disabled={locked}
                onClick={() => setSelectedAgent(m.id)}
              >
                {m.label}
              </button>
            ))}
          </div>
          <ModelPicker
            providers={settings?.providers ?? []}
            value={value}
            onChange={(provider, model) => setSelectedModel({ provider, model })}
          />
          <div className="composer-spacer" />
          {usage && (usage.prompt_tokens > 0 || usage.completion_tokens > 0) && (
            <button
              type="button"
              className="usage-chip"
              title={`${fmtTokens(usage.prompt_tokens)} in / ${fmtTokens(usage.completion_tokens)} out · ~${fmtCost(usage.cost_usd)}`}
              onClick={openUsage}
            >
              {fmtTokens(usage.prompt_tokens)}→{fmtTokens(usage.completion_tokens)} · {fmtCost(usage.cost_usd)}
            </button>
          )}
          <button
            type="button"
            className="send-btn"
            onClick={() => doSend()}
            disabled={locked || (!draft.trim() && atts.length === 0 && fileAtts.length === 0)}
            aria-label={t.send}
          >
            <Icon name="send" size={16} strokeWidth={2.2} />
          </button>
          </div>
        </div>
        {!centered && <div className="composer-hint">{t.composerHint}</div>}
      </div>
    </div>
  );
}

function SuggestionChips() {
  const t = useT();
  const send = useStore((s) => s.send);
  const chips: { text: string; icon: IconName }[] = [
    { text: t.chip1, icon: "search" },
    { text: t.chip2, icon: "file" },
    { text: t.chip3, icon: "warn" },
    { text: t.chip4, icon: "checklist" },
  ];
  return (
    <div className="chips">
      {chips.map((c) => (
        <button key={c.text} type="button" className="chip" onClick={() => void send(c.text)}>
          <Icon name={c.icon} size={13} />
          <span>{c.text}</span>
        </button>
      ))}
    </div>
  );
}

function fmtTokens(n: number): string {
  if (n >= 1000) return `${(n / 1000).toFixed(n >= 10000 ? 0 : 1)}k`;
  return String(n);
}

export function Chat() {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const compacting = useStore((s) => s.compacting);
  const newSession = useStore((s) => s.newSession);
  const openSettings = useStore((s) => s.openSettings);
  const settings = useStore((s) => s.settings);
  const resumeTurn = useStore((s) => s.resumeTurn);

  // Find in timeline (Ctrl+F)
  const [findOpen, setFindOpen] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [findIdx, setFindIdx] = useState(0);
  const findInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setFindOpen(true);
        requestAnimationFrame(() => findInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const busy =
    data?.status === "running" || data?.status === "waiting_permission" || compacting;
  const busyLabel = compacting ? t.compacting : t.thinking;

  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);

  // "Restore to this turn": preview + apply checkpoint rollback per message.
  const [restoreMsg, setRestoreMsg] = useState<Message | null>(null);
  const openRestore = (m: Message) => {
    if (!m.created_at) return;
    setRestoreMsg(m);
  };

  const results = useMemo(
    () => collectResults(data?.session.messages ?? []),
    [data?.session.messages],
  );

  // Explicit dependency array avoids running DOM scroll layout on unrelated renders.
  const msgCount = data?.session.messages.length ?? 0;
  const streamText = data?.stream?.text ?? "";
  const streamReasoning = data?.stream?.reasoning ?? "";
  const streamToolsCount = data?.stream?.tools.length ?? 0;

  useEffect(() => {
    const el = scroller.current;
    if (el && pinned.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [activeId, msgCount, streamText, streamReasoning, streamToolsCount, busy]);

  const interrupted = useMemo(() => {
    if (!data || busy) return false;
    const msgs = data.session.messages;
    const last = msgs[msgs.length - 1];
    if (!last || last.role !== "assistant") return false;
    const pending = last.blocks.filter((b) => b.type === "tool_use");
    if (pending.length === 0) return false;
    const answered = new Set(
      msgs.flatMap((m) =>
        m.blocks.filter((b) => b.type === "tool_result").map((b) => b.tool_use_id),
      ),
    );
    return pending.some((b) => !answered.has((b as { id: string }).id));
  }, [data, busy]);

  // NOTE: every hook in Chat must run BEFORE these early returns — a hook
  // after one of them throws "Rendered more hooks than during the previous
  // render" (#310) the moment a session becomes active.
  const visible = (data?.session.messages ?? []).filter(
    (m) =>
      !(
        m.role === "user" &&
        m.blocks.every((b) => b.type === "tool_result") &&
        m.blocks.length > 0
      ),
  );

  const msgText = (m: Message): string =>
    m.blocks
      .map((b) =>
        b.type === "text"
          ? b.text
          : b.type === "tool_use"
            ? `[tool: ${b.name}]`
            : b.type === "tool_result"
              ? b.content
              : "",
      )
      .join("\n");
  const q = findQuery.trim().toLowerCase();
  const matchIds = useMemo(() => {
    if (!q) return [];
    const ids = visible.filter((m) => msgText(m).toLowerCase().includes(q)).map((m) => m.id);
    return ids;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, q]);
  const safeIdx = matchIds.length === 0 ? 0 : findIdx % matchIds.length;

  useEffect(() => {
    if (!q || matchIds.length === 0) return;
    document
      .getElementById(`msg-${matchIds[safeIdx]}`)
      ?.scrollIntoView({ block: "center", behavior: "smooth" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [safeIdx, q, matchIds.length]);

  if (!activeId || !data) {
    return (
      <div className="welcome">
        <div className="welcome-badge">
          <Mark className="welcome-logo" />
        </div>
        <h1>BytwCode</h1>
        <p className="tagline">{t.tagline}</p>
        <p className="welcome-pick">{t.pickFolderFirst}</p>
        <ol className="welcome-steps">
          <li>
            {settings && settings.providers.length > 0 ? (
              <span className="step-done">
                <Icon name="check" size={14} /> {t.step1done}
              </span>
            ) : (
              <>
                {t.step1}{" "}
                <button type="button" className="link" onClick={openSettings}>
                  {t.settings}
                </button>
              </>
            )}
          </li>
          <li>{t.step2}</li>
          <li>{t.step3}</li>
        </ol>
        <button type="button" className="primary welcome-cta" onClick={() => void newSession()}>
          <Icon name="plus" size={15} />
          <span>{t.newChat}</span>
        </button>
      </div>
    );
  }

  if (visible.length === 0 && !data.stream) {
    return (
      <div className="thread">
        <div className="greeting-wrap">
          <div className="greeting-mark">
            <Mark className="welcome-logo" />
          </div>
          <h1 className="greeting">{t.greeting}</h1>
          <Composer centered />
          <SuggestionChips />
          <div className="composer-hint center">{t.composerHint}</div>
        </div>
        {busy && (
          <div className="thinking center">
            <span className="thinking-dots" />
            <span>{busyLabel}</span>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="chat">
      {restoreMsg && activeId && (
        <RestoreDialog
          session={activeId}
          message={restoreMsg}
          messages={visible}
          onClose={() => setRestoreMsg(null)}
        />
      )}
      {interrupted && (
        <div className="resume-bar">
          <span className="resume-warn">
            <Icon name="warn" size={14} /> {t.resumeTitle}
          </span>
          <button type="button" className="primary" onClick={() => void resumeTurn()}>
            {t.resumeBtn}
          </button>
        </div>
      )}
      {data.contextDiag && data.contextDiag.limit > 0 && (
        <div
          className="ctx-bar"
          title={[
            `${t.ctxSystem}: ${fmtTokens(data.contextDiag.system_tokens)}`,
            `${t.ctxTools}: ${fmtTokens(data.contextDiag.tool_tokens)}`,
            `${t.ctxHistory}: ${fmtTokens(data.contextDiag.history_tokens)}`,
            `${t.ctxReserve}: ${fmtTokens(data.contextDiag.output_reserve)}`,
            `${t.ctxLimit}: ${fmtTokens(data.contextDiag.limit)}`,
            data.contextDiag.dropped > 0
              ? `${t.ctxDropped}: ${data.contextDiag.dropped}`
              : undefined,
          ]
            .filter(Boolean)
            .join("\n")}
        >
          <span className="ctx-bar-label">{t.ctxLabel}</span>
          <span className="ctx-bar-track">
            <span
              className="ctx-seg sys"
              style={{
                width: `${Math.min(100, (data.contextDiag.system_tokens / data.contextDiag.limit) * 100)}%`,
              }}
            />
            <span
              className="ctx-seg tools"
              style={{
                width: `${Math.min(100, (data.contextDiag.tool_tokens / data.contextDiag.limit) * 100)}%`,
              }}
            />
            <span
              className="ctx-seg hist"
              style={{
                width: `${Math.min(100, (data.contextDiag.history_tokens / data.contextDiag.limit) * 100)}%`,
              }}
            />
          </span>
          <span
            className={`ctx-bar-pct${data.contextDiag.pct >= 80 ? " hot" : ""}`}
          >
            {data.contextDiag.pct}%
          </span>
        </div>
      )}
      {data.session.todos && data.session.todos.length > 0 && (
        <div className="todo-bar" aria-label={t.todoTitle}>
          {data.session.todos.map((td, i) => (
            <span
              key={`${i}-${td.content}`}
              className={`todo-item ${td.status || "pending"}`}
              title={td.priority ? `${t.todoTitle} · ${td.priority}` : undefined}
            >
              <span className="todo-mark">
                {td.status === "completed" ? "✓" : td.status === "in_progress" ? "◐" : "○"}
              </span>
              {td.content}
            </span>
          ))}
        </div>
      )}
      {findOpen && (
        <div className="find-bar">
          <Icon name="search" size={13} />
          <input
            ref={findInputRef}
            value={findQuery}
            placeholder={t.findPlaceholder}
            onChange={(e) => {
              setFindQuery(e.target.value);
              setFindIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                setFindIdx((i) => (matchIds.length ? (i + 1) % matchIds.length : 0));
              }
              if (e.key === "Escape") {
                setFindOpen(false);
                setFindQuery("");
              }
            }}
            aria-label={t.findPlaceholder}
          />
          <span className="find-count">
            {q === ""
              ? ""
              : matchIds.length === 0
                ? t.findNoResults
                : `${safeIdx + 1}/${matchIds.length}`}
          </span>
          <button
            type="button"
            className="icon-btn small"
            title={t.findPrev}
            disabled={matchIds.length === 0}
            onClick={() => setFindIdx((i) => (matchIds.length ? (i - 1 + matchIds.length) % matchIds.length : 0))}
          >
            <Icon name="chevUp" size={13} />
          </button>
          <button
            type="button"
            className="icon-btn small"
            title={t.findNext}
            disabled={matchIds.length === 0}
            onClick={() => setFindIdx((i) => (matchIds.length ? (i + 1) % matchIds.length : 0))}
          >
            <Icon name="chevDown" size={13} />
          </button>
          <button
            type="button"
            className="icon-btn small"
            title={t.findClose}
            onClick={() => {
              setFindOpen(false);
              setFindQuery("");
            }}
          >
            <Icon name="close" size={13} />
          </button>
        </div>
      )}
      <div
        className="thread"
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
        }}
      >
        <div className="thread-col">
          {visible.map((m, i) => {
            const dimmed = q !== "" && !matchIds.includes(m.id);
            const nextUser = visible.slice(i + 1).find((x) => x.role === "user");
            const canRestore =
              m.role === "user" &&
              !busy &&
              !!m.created_at &&
              (!nextUser || !!nextUser.created_at);
            return (
              <div
                key={m.id}
                id={`msg-${m.id}`}
                className={dimmed ? "msg-dimmed" : undefined}
              >
                <MessageView
                  message={m}
                  results={results}
                  onRestore={canRestore ? () => openRestore(m) : undefined}
                />
              </div>
            );
          })}

          {data.stream && (
            <div className="msg assistant streaming">
              <div className="assistant-head">
                <span className="avatar">
                  <Mark />
                </span>
                <span className="assistant-name">BytwCode</span>
                <span className="stream-pill" />
              </div>
              <div className="msg-assistant-body">
                {data.stream.reasoning && (
                  <details className="reasoning" open={!data.stream.text}>
                    <summary>
                      <Icon name="sparkles" size={13} />
                      <span>{t.reasoning}</span>
                    </summary>
                    <pre>{data.stream.reasoning}</pre>
                  </details>
                )}
                {data.stream.text && <Markdown text={data.stream.text} />}
                {data.stream.tools.map((tool) => (
                  <ToolCardFromStream key={tool.id} tool={tool} />
                ))}
              </div>
            </div>
          )}

          {busy && !data.stream && (
            <div className="thinking">
              <span className="thinking-dots" />
              <span>{busyLabel}</span>
            </div>
          )}
        </div>
      </div>

      {!busy && data.deliverables && data.deliverables.length > 0 && (
        <div className="deliverables">
          <div className="deliverables-head">
            <Icon name="check" size={13} /> {t.deliverables}
          </div>
          <div className="deliverables-list">
            {data.deliverables.map((f, i) => (
              <span key={i} className="deliv-file" title={f.path}>
                <Icon name="file" size={12} />
                {f.path.replace(/^.*[\/]/, "")}
                <em>{f.status}</em>
              </span>
            ))}
          </div>
        </div>
      )}
      <Composer />
    </div>
  );
}

/**
 * "Restore to this turn" — previews every checkpoint captured after the
 * selected user message (i.e. everything the agent changed during that turn)
 * and rolls them back newest-first on confirm. Backend: checkpoint.rs
 * snapshots are pre-edit copies, so restoring the oldest checkpoint of the
 * turn lands each file exactly at its pre-turn state.
 */
function RestoreDialog({
  session,
  message,
  messages,
  onClose,
}: {
  session: string;
  message: Message;
  messages: Message[];
  onClose: () => void;
}) {
  const t = useT();
  const [loading, setLoading] = useState(true);
  const [cps, setCps] = useState<CheckpointMeta[]>([]);
  const [busy, setBusy] = useState(false);
  const [doneCount, setDoneCount] = useState(0);

  useEffect(() => {
    invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: session })
      .then(setCps)
      .catch((e) => showError(String(e)))
      .finally(() => setLoading(false));
  }, [session]);

  // Checkpoints captured strictly after this message and before the next
  // user message (= the turn that followed this prompt).
  const turnEnd = (() => {
    const idx = messages.findIndex((m) => m.id === message.id);
    for (let i = idx + 1; i < messages.length; i++) {
      if (messages[i].role === "user" && messages[i].created_at) {
        return messages[i].created_at as string;
      }
    }
    return "9999-12-31T23:59:59Z";
  })();
  const turnCps = cps
    .filter((c) => c.created_at > (message.created_at ?? "") && c.created_at < turnEnd)
    .sort((a, b) => (a.created_at < b.created_at ? 1 : -1)); // newest first
  const files = [
    ...new Map(turnCps.flatMap((c) => c.paths).map((p) => [p.path, p])).values(),
  ];

  const restore = async () => {
    if (!turnCps.length || busy) return;
    setBusy(true);
    let n = 0;
    try {
      for (const c of turnCps) {
        await invoke("restore_checkpoint", { sessionId: session, id: c.id });
        n += 1;
        setDoneCount(n);
      }
    } catch (e) {
      showError(String(e));
    } finally {
      setBusy(false);
      onClose();
    }
  };

  return (
    <div className="overlay" onClick={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div className="modal perm-modal">
        <div className="modal-title">
          <Icon name="restore" size={16} /> {t.restoreTitle}
        </div>
        <p className="perm-summary">{t.restoreSubtitle}</p>
        {loading && <div className="update-hint">…</div>}
        {!loading && turnCps.length === 0 && (
          <div className="update-hint">{t.restoreNone}</div>
        )}
        {!loading && turnCps.length > 0 && (
          <>
            <div className="tool-label">
              {t.restoreFilesLabel} ({files.length})
            </div>
            <div className="restore-file-list">
              {files.map((f) => (
                <div className="restore-file-row" key={f.path}>
                  <Icon name={f.existed ? "camera" : "close"} size={12} />
                  <code>{f.path}</code>
                  <span className="restore-file-hint">
                    {f.existed ? t.restoreRevert : t.restoreDelete}
                  </span>
                </div>
              ))}
            </div>
            {busy ? (
              <div className="update-hint">
                {t.restoreBusy} ({doneCount}/{turnCps.length})
              </div>
            ) : (
              <div className="perm-actions">
                <button type="button" className="ghost" onClick={onClose}>
                  {t.cancel}
                </button>
                <button type="button" className="primary" onClick={() => void restore()}>
                  <Icon name="restore" size={14} /> {t.restoreConfirm} ({turnCps.length})
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
