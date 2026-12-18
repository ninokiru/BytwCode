import { useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "../store";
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

export function Chat() {
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const send = useStore((s) => s.send);
  const [draft, setDraft] = useState("");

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
    return <Welcome />;
  }

  const busy = data.status === "running" || data.status === "waiting_permission";
  const visible = data.session.messages.filter(
    (m) => !(m.role === "user" && m.blocks.every((b) => b.type === "tool_result") && m.blocks.length > 0),
  );

  const doSend = () => {
    const text = draft.trim();
    if (!text || busy) return;
    setDraft("");
    pinned.current = true;
    void send(text);
  };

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
        {visible.map((m) => (
          <MessageView key={m.id} message={m} results={results} />
        ))}

        {data.stream && (
          <div className="msg assistant streaming">
            <div className="msg-label">BytwCode</div>
            <div className="msg-assistant-body">
              {data.stream.text && <Markdown text={data.stream.text} />}
              {data.stream.tools.map((t) => (
                <ToolCardFromStream key={t.id} tool={t} />
              ))}
            </div>
          </div>
        )}

        {busy && !data.stream && <div className="thinking">Thinking…</div>}
      </div>

      <div className="composer">
        <textarea
          value={draft}
          placeholder={busy ? "Agent is working…" : "Ask anything about this codebase…"}
          disabled={busy}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              doSend();
            }
          }}
          rows={3}
        />
        <button className="send-btn" onClick={doSend} disabled={busy || !draft.trim()}>
          Send
        </button>
      </div>
    </div>
  );
}

function Welcome() {
  const newSession = useStore((s) => s.newSession);
  const openSettings = useStore((s) => s.openSettings);
  const settings = useStore((s) => s.settings);
  return (
    <div className="welcome">
      <div className="welcome-logo">⌘</div>
      <h1>BytwCode</h1>
      <p className="tagline">AI coding agent for your desktop</p>
      <ol className="welcome-steps">
        <li>
          {settings && settings.providers.length > 0 ? (
            <span className="ok">✓ Provider ready</span>
          ) : (
            <>
              Add a provider in <button className="link" onClick={openSettings}>Settings</button>
            </>
          )}
        </li>
        <li>New chat → pick your project folder</li>
        <li>Ask anything — agent reads, edits and runs code for you</li>
      </ol>
      <button className="primary" onClick={() => void newSession()}>
        + New chat
      </button>
    </div>
  );
}
