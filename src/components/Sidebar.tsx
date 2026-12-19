import { useState } from "react";
import { useStore, useT } from "../store";
import { Icon } from "./Icon";
import { Mark } from "./Mark";

export function Sidebar() {
  const t = useT();
  const sessions = useStore((s) => s.sessions);
  const activeId = useStore((s) => s.activeId);
  const selectSession = useStore((s) => s.selectSession);
  const newSession = useStore((s) => s.newSession);
  const removeSession = useStore((s) => s.removeSession);
  const openSettings = useStore((s) => s.openSettings);
  const lang = useStore((s) => s.lang);
  const toggleLang = useStore((s) => s.toggleLang);
  const theme = useStore((s) => s.theme);
  const toggleTheme = useStore((s) => s.toggleTheme);
  const [confirmId, setConfirmId] = useState<string | null>(null);

  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <Mark className="brand-mark" />
        BytwCode
      </div>
      <button className="new-chat" onClick={() => void newSession()}>
        {t.newChat}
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
              <div className="session-sub">
                <Icon name="folder" size={12} /> {folder}
              </div>
              <button
                className={`session-delete${confirmId === s.id ? " sure" : ""}`}
                title={t.deleteSession}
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
                {confirmId === s.id ? t.sure : <Icon name="close" size={13} />}
              </button>
            </div>
          );
        })}
        {sessions.length === 0 && <div className="session-empty">{t.noSessions}</div>}
      </div>
      <div className="sidebar-footer">
        <button className="sidebar-settings" onClick={openSettings}>
          <Icon name="gear" size={15} /> {t.settings}
        </button>
        <button className="icon-btn small" title={t.theme} onClick={toggleTheme}>
          <Icon name={theme === "light" ? "moon" : "sun"} size={15} />
        </button>
        <button className="lang-toggle" title={t.language} onClick={toggleLang}>
          <span className={lang === "en" ? "on" : ""}>EN</span>
          <span className="sep">·</span>
          <span className={lang === "vi" ? "on" : ""}>VI</span>
        </button>
      </div>
    </aside>
  );
}
