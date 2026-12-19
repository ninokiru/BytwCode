import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT } from "../store";
import { Mark } from "./Mark";
import { Icon } from "./Icon";
import type { ImageAttachment, Message } from "../types";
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
  const [draft, setDraft] = useState("");
  const [atts, setAtts] = useState<PendingImage[]>([]);
  const [slashIdx, setSlashIdx] = useState(0);
  const [fileSugs, setFileSugs] = useState<string[]>([]);
  const [fileIdx, setFileIdx] = useState(0);
  const fileInput = useRef<HTMLInputElement>(null);

  const waiting = data?.status === "waiting_permission";
  // Composer stays open while the agent runs — messages typed then are queued
  // and picked up by the running turn instead of blocking the user.
  const locked = waiting || compacting;
  const running = data?.status === "running";
  const cwd = data?.session.cwd ?? "";

  // "/" prefix -> slash command suggestions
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

  // "@" token -> project file suggestions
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
        const data = comma >= 0 ? res.slice(comma + 1) : "";
        if (!data) return;
        setAtts((prev) => {
          if (prev.length >= MAX_IMAGES) return prev;
          return [
            ...prev,
            {
              id: `${Date.now()}-${Math.random().toString(36).slice(2)}`,
              media_type: f.type || "image/png",
              data,
            },
          ];
        });
      };
      reader.readAsDataURL(f);
    }
  };

  const applySlash = (name: string) => {
    setDraft(`/${name} `);
  };

  const applyFile = (path: string) => {
    const m = draft.match(/(?:^|\s)@([^\s@]*)$/);
    if (!m) return;
    const before = draft.slice(0, draft.length - m[1].length - 1);
    setDraft(`${before}@${path} `);
    setFileSugs([]);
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
    setDraft("");
    setAtts([]);
    setFileSugs([]);
    void send(value, payload);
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
                <span className="menu-name">@{p}</span>
              </button>
            ))}
          </div>
        )}
        {atts.length > 0 && (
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
                  ✕
                </button>
              </div>
            ))}
          </div>
        )}
        <div
          className="composer-box"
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
            📎
          </button>
          <textarea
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
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                doSend();
              }
            }}
            rows={centered ? 2 : 1}
          />
          <button
            className="send-btn"
            onClick={() => doSend()}
            disabled={locked || (!draft.trim() && atts.length === 0)}
            aria-label={t.send}
          >
            ↑
          </button>
        </div>
      </div>
    </div>
  );
}

function SuggestionChips() {
  const t = useT();
  const send = useStore((s) => s.send);
  const chips = [t.chip1, t.chip2, t.chip3, t.chip4];
  return (
    <div className="chips">
      {chips.map((c) => (
        <button key={c} className="chip" onClick={() => void send(c)}>
          {c}
        </button>
      ))}
    </div>
  );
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

  const busy =
    data?.status === "running" || data?.status === "waiting_permission" || compacting;
  const busyLabel = compacting ? t.compacting : t.thinking;

  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);

  const results = useMemo(
    () => collectResults(data?.session.messages ?? []),
    [data?.session.messages],
  );

  useEffect(() => {
    const el = scroller.current;
    if (el && pinned.current) {
      el.scrollTop = el.scrollHeight;
    }
  });

  // Task resume: last assistant message has tool_use blocks that never got a
  // tool_result (app closed / turn killed mid-flight). MUST run on every
  // render — a hook after the early return below crashes on session load.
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

  if (!activeId || !data) {
    return (
      <div className="welcome">
        <Mark className="welcome-logo" />
        <h1>BytwCode</h1>
        <p className="tagline">{t.tagline}</p>
        <p className="welcome-pick">{t.pickFolderFirst}</p>
        <ol className="welcome-steps">
          <li>
            {settings && settings.providers.length > 0 ? (
              t.step1done
            ) : (
              <>
                {t.step1}{" "}
                <button className="link" onClick={openSettings}>
                  {t.settings}
                </button>
              </>
            )}
          </li>
          <li>{t.step2}</li>
          <li>{t.step3}</li>
        </ol>
        <button className="primary" onClick={() => void newSession()}>
          {t.newChat}
        </button>
      </div>
    );
  }

  const visible = data.session.messages.filter(
    (m) => !(m.role === "user" && m.blocks.every((b) => b.type === "tool_result") && m.blocks.length > 0),
  );

  // ChatGPT-style empty state: greeting + centered composer
  if (visible.length === 0 && !data.stream) {
    return (
      <div className="thread">
        <div className="greeting-wrap">
          <h1 className="greeting">{t.greeting}</h1>
          <Composer centered />
          <SuggestionChips />
        </div>
        {busy && <div className="thinking center">{busyLabel}</div>}
      </div>
    );
  }

  return (
    <div className="chat">
      {interrupted && (
        <div className="resume-bar">
          <span className="resume-warn"><Icon name="warn" size={14} /> {t.resumeTitle}</span>
          <button className="primary" onClick={() => void resumeTurn()}>
            {t.resumeBtn}
          </button>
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
      <div
        className="thread"
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
        }}
      >
        <div className="thread-col">
          {visible.map((m) => (
            <MessageView key={m.id} message={m} results={results} />
          ))}

          {data.stream && (
            <div className="msg assistant streaming">
              <div className="assistant-head">
                <span className="avatar"><Mark /></span>
                <span className="assistant-name">BytwCode</span>
              </div>
              <div className="msg-assistant-body">
                {data.stream.reasoning && (
                  <details className="reasoning" open={!data.stream.text}>
                    <summary>{t.reasoning}</summary>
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

          {busy && !data.stream && <div className="thinking">{busyLabel}</div>}
        </div>
      </div>

      <Composer />
    </div>
  );
}
