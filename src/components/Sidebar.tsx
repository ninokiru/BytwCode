import { useState } from "react";
import { useStore } from "../store";

export function Sidebar() {
  const sessions = useStore((s) => s.sessions);
  const activeId = useStore((s) => s.activeId);
  const selectSession = useStore((s) => s.selectSession);
  const newSession = useStore((s) => s.newSession);
  const removeSession = useStore((s) => s.removeSession);
  const openSettings = useStore((s) => s.openSettings);
  const [confirmId, setConfirmId] = useState<string | null>(null);

  return (
    <aside className="sidebar">
      <div className="sidebar-brand">⌘ BytwCode</div>
      <button className="new-chat" onClick={() => void newSession()}>
        + New chat
      </button>
      <div className="session-list">
        {sessions.map((s) => {
          const folder = s.cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? s.cwd;
          return (
            <div
              key={s.id}
              className={`session-item${s.id === activeId ? " active" : ""}`}
              onClick={() => void selectSession(s.id)}
            >
              <div className="session-title">{s.title}</div>
              <div className="session-sub">📁 {folder}</div>
              <button
                className={`session-delete${confirmId === s.id ? " sure" : ""}`}
                title="Delete session"
                onClick={(e) => {
                  e.stopPropagation();
                  if (confirmId === s.id) {
                    setConfirmId(null);
                    void removeSession(s.id);
                  } else {
                    setConfirmId(s.id);
                    setTimeout(() => {
                      setConfirmId((cur) => (cur === s.id ? null : cur));
                    }, 2500);
                  }
                }}
              >
                {confirmId === s.id ? "sure?" : "✕"}
              </button>
            </div>
          );
        })}
        {sessions.length === 0 && <div className="session-empty">No sessions yet</div>}
      </div>
      <button className="sidebar-settings" onClick={openSettings}>
        ⚙ Settings
      </button>
    </aside>
  );
}
