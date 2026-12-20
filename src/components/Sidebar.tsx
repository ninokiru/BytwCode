import { useEffect, useMemo, useRef, useState } from "react";
import { useStore, useT } from "../store";
import { Icon } from "./Icon";
import { Mark } from "./Mark";

export function Sidebar() {
  const t = useT();
  const sessions = useStore((s) => s.sessions);
  const activeId = useStore((s) => s.activeId);
  const starredIds = useStore((s) => s.starredIds);
  const toggleStar = useStore((s) => s.toggleStar);
  const selectSession = useStore((s) => s.selectSession);
  const newSession = useStore((s) => s.newSession);
  const removeSession = useStore((s) => s.removeSession);
  const renameSession = useStore((s) => s.renameSession);
  const hideSession = useStore((s) => s.hideSession);
  const exportSession = useStore((s) => s.exportSession);
  const openSettings = useStore((s) => s.openSettings);
  const lang = useStore((s) => s.lang);
  const toggleLang = useStore((s) => s.toggleLang);
  const theme = useStore((s) => s.theme);
  const toggleTheme = useStore((s) => s.toggleTheme);
  const toggleSidebar = useStore((s) => s.toggleSidebar);

  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ id: string; hidden: boolean; x: number; y: number } | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState("");
  const [search, setSearch] = useState("");
  const [onlyStarred, setOnlyStarred] = useState(false);
  const editInputRef = useRef<HTMLInputElement>(null);

  const sessionData = useStore((s) => s.data);
  const starredSet = useMemo(() => new Set(starredIds), [starredIds]);

  const grouped = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = sessions.filter((s) => {
      if (onlyStarred && !starredSet.has(s.id)) return false;
      if (!q) return true;
      return s.title.toLowerCase().includes(q) || s.cwd.toLowerCase().includes(q);
    });

    const now = new Date();
    const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const startOfYesterday = startOfToday - 86_400_000;
    const startOfWeek = startOfToday - 7 * 86_400_000;

    const groups: { key: string; label: string; items: typeof list }[] = [
      { key: "starred", label: lang === "vi" ? "Đã gắn sao" : "Starred", items: [] },
      { key: "today", label: lang === "vi" ? "Hôm nay" : "Today", items: [] },
      { key: "yesterday", label: lang === "vi" ? "Hôm qua" : "Yesterday", items: [] },
      { key: "week", label: lang === "vi" ? "7 ngày qua" : "Previous 7 days", items: [] },
      { key: "older", label: lang === "vi" ? "Cũ hơn" : "Older", items: [] },
    ];

    for (const s of list) {
      if (starredSet.has(s.id)) {
        groups[0].items.push(s);
        continue;
      }
      const ts = Date.parse(s.updated_at || s.created_at || "");
      if (Number.isNaN(ts) || ts >= startOfToday) {
        groups[1].items.push(s);
      } else if (ts >= startOfYesterday) {
        groups[2].items.push(s);
      } else if (ts >= startOfWeek) {
        groups[3].items.push(s);
      } else {
        groups[4].items.push(s);
      }
    }

    const visible = groups.filter((g) => g.items.length > 0);
    const hiddenItems = list.filter((s) => s.hidden);
    if (hiddenItems.length > 0) {
      visible.push({
        key: "hidden",
        label: lang === "vi" ? "Đã ẩn" : "Hidden",
        items: hiddenItems,
      });
    }
    return visible;
  }, [sessions, search, onlyStarred, starredSet, lang]);

  // Close the context menu on any click or Escape.
  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenu(null);
    };
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [menu]);

  const startRename = (id: string, current: string) => {
    setEditingId(id);
    setEditTitle(current);
    requestAnimationFrame(() => editInputRef.current?.select());
  };

  const commitRename = () => {
    if (editingId && editTitle.trim()) {
      void renameSession(editingId, editTitle.trim());
    }
    setEditingId(null);
  };

  return (
    <aside className="sidebar">
      <div className="sidebar-top">
        <div className="sidebar-brand">
          <Mark className="brand-mark" />
          <span className="brand-name">BytwCode</span>
        </div>
        <button
          type="button"
          className="icon-btn small"
          title={t.toggleSidebar}
          onClick={toggleSidebar}
        >
          <Icon name="sidebar" size={15} />
        </button>
      </div>

      <button type="button" className="new-chat" onClick={() => void newSession()}>
        <span className="new-chat-left">
          <Icon name="plus" size={14} strokeWidth={2.1} />
          <span>{t.newChat}</span>
        </span>
        <kbd className="kbd-hint">Ctrl+N</kbd>
      </button>

      {sessions.length > 0 && (
        <div className="sidebar-search-row">
          <div className="sidebar-search">
            <Icon name="search" size={13} />
            <input
              value={search}
              placeholder={t.searchSessions}
              onChange={(e) => setSearch(e.target.value)}
              aria-label={t.searchSessions}
            />
            {search && (
              <button
                type="button"
                className="search-clear"
                onClick={() => setSearch("")}
                aria-label={t.close}
              >
                <Icon name="close" size={11} />
              </button>
            )}
          </div>
          <button
            type="button"
            className={`icon-btn small star-filter${onlyStarred ? " active" : ""}`}
            title={lang === "vi" ? "Lọc dấu sao" : "Starred only"}
            onClick={() => setOnlyStarred((v) => !v)}
          >
            <Icon name="star" size={14} filled={onlyStarred} />
          </button>
        </div>
      )}

      <div className="session-list">
        {grouped.map((g) => (
          <div className="session-group" key={g.key}>
            <div className="session-group-label">{g.label}</div>
            {g.items.map((s) => {
              const folder = s.cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? s.cwd;
              const isEditing = editingId === s.id;
              const isStarred = starredSet.has(s.id);
              const liveStatus = sessionData[s.id]?.status;
              const isLive = liveStatus === "running" || liveStatus === "waiting_permission";
              return (
                <div
                  key={s.id}
                  className={`session-item${s.id === activeId ? " active" : ""}${isStarred ? " starred" : ""}${s.hidden ? " hidden-session" : ""}`}
                  onClick={() => {
                    if (!isEditing) void selectSession(s.id);
                  }}
                  onDoubleClick={() => startRename(s.id, s.title)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ id: s.id, hidden: !!s.hidden, x: e.clientX, y: e.clientY });
                  }}
                >
                  {isEditing ? (
                    <input
                      ref={editInputRef}
                      className="session-rename-input"
                      value={editTitle}
                      onClick={(e) => e.stopPropagation()}
                      onChange={(e) => setEditTitle(e.target.value)}
                      onBlur={commitRename}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitRename();
                        if (e.key === "Escape") setEditingId(null);
                      }}
                    />
                  ) : (
                    <>
                      <div className="session-title" title={s.title}>
                        {isLive && (
                          <span
                            className={`session-live-dot${liveStatus === "waiting_permission" ? " waiting" : ""}`}
                            title={liveStatus === "waiting_permission" ? t.waitingApproval : t.running}
                          />
                        )}
                        {isStarred && (
                          <span className="inline-star" aria-hidden="true">
                            <Icon name="star" size={11} filled />
                          </span>
                        )}
                        <span>{s.title}</span>
                      </div>
                      <div className="session-sub" title={s.cwd}>
                        <Icon name="folder" size={11} /> <span>{folder}</span>
                      </div>
                      <div className="session-actions">
                        <button
                          type="button"
                          className={`session-act-btn session-star${isStarred ? " on" : ""}`}
                          title={isStarred ? (lang === "vi" ? "Bỏ dấu sao" : "Unstar") : (lang === "vi" ? "Gắn dấu sao" : "Star")}
                          onClick={(e) => {
                            e.stopPropagation();
                            toggleStar(s.id);
                          }}
                        >
                          <Icon name="star" size={12} filled={isStarred} />
                        </button>
                        <button
                          type="button"
                          className="session-act-btn"
                          title={t.renameSession}
                          onClick={(e) => {
                            e.stopPropagation();
                            startRename(s.id, s.title);
                          }}
                        >
                          <Icon name="pen" size={12} />
                        </button>
                        <button
                          type="button"
                          className={`session-act-btn session-delete${confirmId === s.id ? " sure" : ""}`}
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
                          {confirmId === s.id ? t.sure : <Icon name="trash" size={12} />}
                        </button>
                      </div>
                    </>
                  )}
                </div>
              );
            })}
          </div>
        ))}
        {grouped.length === 0 && <div className="session-empty">{t.noSessions}</div>}
      </div>

      <div className="sidebar-footer">
        <button type="button" className="sidebar-settings" onClick={openSettings}>
          <Icon name="gear" size={15} /> <span>{t.settings}</span>
        </button>
        <button type="button" className="icon-btn small" title={t.theme} onClick={toggleTheme}>
          <Icon name={theme === "light" ? "moon" : "sun"} size={15} />
        </button>
        <button type="button" className="lang-toggle" title={t.language} onClick={toggleLang}>
          <span className={lang === "en" ? "on" : ""}>EN</span>
          <span className="sep">/</span>
          <span className={lang === "vi" ? "on" : ""}>VI</span>
        </button>
      </div>

      {menu && (
        <div className="ctx-menu" style={{ left: menu.x, top: menu.y }} role="menu">
          <button
            type="button"
            className="ctx-item"
            onClick={() => {
              const meta = sessions.find((x) => x.id === menu.id);
              if (meta) startRename(menu.id, meta.title);
              setMenu(null);
            }}
          >
            <Icon name="pen" size={13} /> {t.menuRename}
          </button>
          <button
            type="button"
            className="ctx-item"
            onClick={() => {
              void exportSession(menu.id);
              setMenu(null);
            }}
          >
            <Icon name="download" size={13} /> {t.menuExport}
          </button>
          <button
            type="button"
            className="ctx-item"
            onClick={() => {
              void hideSession(menu.id, !menu.hidden);
              setMenu(null);
            }}
          >
            <Icon name={menu.hidden ? "eye" : "eyeOff"} size={13} />{" "}
            {menu.hidden ? t.menuUnhide : t.menuHide}
          </button>
        </div>
      )}
    </aside>
  );
}
