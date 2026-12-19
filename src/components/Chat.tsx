import { useEffect, useMemo, useRef, useState } from "react";
import { useStore, useT } from "../store";
import bytwMark from "../assets/bytw.svg";
import type { Message } from "../types";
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

export function Composer({ centered }: { centered?: boolean }) {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const send = useStore((s) => s.send);
  const [draft, setDraft] = useState("");

  const busy = data?.status === "running" || data?.status === "waiting_permission";

  const doSend = (text?: string) => {
    const value = (text ?? draft).trim();
    if (!value || busy || !activeId) return;
    setDraft("");
    void send(value);
  };

  return (
    <div className={`composer${centered ? " centered" : ""}`}>
      <div className="composer-box">
        <textarea
          value={draft}
          placeholder={busy ? t.composerBusy : t.composerIdle}
          disabled={busy}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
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
          disabled={busy || !draft.trim()}
          aria-label={t.send}
        >
          ↑
        </button>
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
  const newSession = useStore((s) => s.newSession);
  const openSettings = useStore((s) => s.openSettings);
  const settings = useStore((s) => s.settings);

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

  if (!activeId || !data) {
    return (
      <div className="welcome">
        <img src={bytwMark} alt="Bytw" className="welcome-logo" />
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

  const busy = data.status === "running" || data.status === "waiting_permission";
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
        {busy && <div className="thinking center">{t.thinking}</div>}
      </div>
    );
  }

  return (
    <div className="chat">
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
                <span className="avatar"><img src={bytwMark} alt="" /></span>
                <span className="assistant-name">BytwCode</span>
              </div>
              <div className="msg-assistant-body">
                {data.stream.text && <Markdown text={data.stream.text} />}
                {data.stream.tools.map((tool) => (
                  <ToolCardFromStream key={tool.id} tool={tool} />
                ))}
              </div>
            </div>
          )}

          {busy && !data.stream && <div className="thinking">{t.thinking}</div>}
        </div>
      </div>

      <Composer />
    </div>
  );
}
