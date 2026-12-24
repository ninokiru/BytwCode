import { useEffect, useMemo, useRef, useState } from "react";
import { useStore, useT } from "@/store";
import { Icon } from "./Icon";
import { Mark } from "./Mark";
import { ScrollArea } from "@/components/ui/scroll-area";
import { cn } from "@/lib/utils";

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
  const editInputRef = useRef<HTMLTextAreaElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const sessionData = useStore((s) => s.data);
  const starredSet = useMemo(() => new Set(starredIds), [starredIds]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenu(null);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, []);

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
    return groups.filter((g) => g.items.length > 0);
  }, [sessions, search, onlyStarred, starredSet, lang]);

  const startRename = (id: string, title: string) => {
    setEditingId(id);
    setEditTitle(title);
    requestAnimationFrame(() => editInputRef.current?.focus());
  };

  const commitRename = () => {
    if (editingId && editTitle.trim()) {
      void renameSession(editingId, editTitle.trim());
    }
    setEditingId(null);
  };

  return (
    <aside className="flex h-full w-[256px] shrink-0 flex-col border-r border-border bg-sidebar">
      {/* Brand */}
      <div className="flex items-center justify-between px-3 pb-1 pt-3">
        <div className="flex items-center gap-2">
          <Mark className="h-5 w-5" />
          <span className="text-[13.5px] font-semibold text-foreground">BytwCode</span>
        </div>
        <button
          type="button"
          aria-label={t.toggleSidebar}
          onClick={toggleSidebar}
          className="flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <Icon name="sidebar" size={15} />
        </button>
      </div>

      {/* New chat — the one loud element */}
      <div className="px-3 pb-1 pt-2">
        <button
          type="button"
          onClick={() => void newSession()}
          className="flex h-9 w-full items-center justify-between rounded-lg bg-primary px-3 text-[13.5px] font-semibold text-primary-foreground transition-opacity hover:opacity-85"
        >
          <span className="flex items-center gap-2">
            <Icon name="plus" size={14} strokeWidth={2.1} />
            {t.newChat}
          </span>
          <kbd className="rounded border border-white/25 px-1 text-[10px] text-white/60">Ctrl+N</kbd>
        </button>
      </div>

      {/* Search + starred filter */}
      {sessions.length > 0 && (
        <div className="flex items-center gap-1.5 px-3 pb-2 pt-1.5">
          <div className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-lg bg-muted px-2.5">
            <Icon name="search" size={13} className="shrink-0 text-muted-foreground" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={t.searchSessions}
              aria-label={t.searchSessions}
              className="min-w-0 flex-1 bg-transparent text-[12.5px] text-foreground placeholder:text-muted-foreground focus:outline-none"
            />
            {search && (
              <button
                type="button"
                aria-label={t.close}
                onClick={() => setSearch("")}
                className="shrink-0 text-muted-foreground hover:text-foreground"
              >
                <Icon name="close" size={11} />
              </button>
            )}
          </div>
          <button
            type="button"
            aria-label={lang === "vi" ? "Lọc dấu sao" : "Starred only"}
            onClick={() => setOnlyStarred((v) => !v)}
            className={cn(
              "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg transition-colors",
              onlyStarred ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted hover:text-foreground",
            )}
          >
            <Icon name="star" size={14} filled={onlyStarred} />
          </button>
        </div>
      )}

      {/* Sessions */}
      <ScrollArea className="min-h-0 flex-1 px-2">
        {grouped.map((g) => (
          <div key={g.key} className="mb-1">
            <div className="px-2 pb-1 pt-3 text-[10.5px] font-bold uppercase tracking-wider text-muted-foreground">
              {g.label}
            </div>
            {g.items.map((s) => {
              const folder = s.cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? s.cwd;
              const isEditing = editingId === s.id;
              const isStarred = starredSet.has(s.id);
              const liveStatus = sessionData[s.id]?.status;
              const isLive = liveStatus === "running" || liveStatus === "waiting_permission";
              const isActive = s.id === activeId;
              return (
                <div
                  key={s.id}
                  className={cn(
                    "group relative flex min-h-[36px] cursor-pointer items-center rounded-lg px-2.5 py-1.5 transition-colors",
                    isActive ? "bg-foreground/10" : "hover:bg-foreground/5",
                    s.hidden && "opacity-55",
                  )}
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
                      ref={editInputRef as unknown as React.Ref<HTMLInputElement>}
                      className="w-full rounded border border-border bg-background px-1.5 py-0.5 text-[13px] text-foreground focus:outline-none"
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
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          {isLive && (
                            <span
                              className={cn(
                                "h-1.5 w-1.5 shrink-0 rounded-full",
                                liveStatus === "waiting_permission" ? "bg-warning animate-pulse" : "bg-success animate-pulse",
                              )}
                              title={liveStatus === "waiting_permission" ? t.waitingApproval : t.running}
                            />
                          )}
                          {isStarred && <Icon name="star" size={11} filled className="shrink-0 text-muted-foreground" />}
                          <span className="truncate text-[13px] text-foreground">{s.title}</span>
                        </div>
                        <div className="flex items-center gap-1 text-[11px] text-muted-foreground" title={s.cwd}>
                          <Icon name="folder" size={10} />
                          <span className="truncate">{folder}</span>
                        </div>
                      </div>
                      <div className="absolute right-2 flex items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100">
                        <button
                          type="button"
                          aria-label={isStarred ? (lang === "vi" ? "Bỏ dấu sao" : "Unstar") : lang === "vi" ? "Gắn dấu sao" : "Star"}
                          className="flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:bg-foreground/10 hover:text-foreground"
                          onClick={(e) => {
                            e.stopPropagation();
                            toggleStar(s.id);
                          }}
                        >
                          <Icon name="star" size={12} filled={isStarred} />
                        </button>
                        <button
                          type="button"
                          aria-label={t.renameSession}
                          className="flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:bg-foreground/10 hover:text-foreground"
                          onClick={(e) => {
                            e.stopPropagation();
                            startRename(s.id, s.title);
                          }}
                        >
                          <Icon name="pen" size={12} />
                        </button>
                        <button
                          type="button"
                          aria-label={t.deleteSession}
                          className={cn(
                            "flex h-6 items-center justify-center rounded px-1 text-[10px] text-muted-foreground hover:bg-destructive/15 hover:text-destructive",
                            confirmId === s.id && "bg-destructive/15 text-destructive",
                          )}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (confirmId === s.id) {
                              setConfirmId(null);
                              void removeSession(s.id);
                            } else {
                              setConfirmId(s.id);
                              setTimeout(() => setConfirmId((cur) => (cur === s.id ? null : cur)), 2500);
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
        {grouped.length === 0 && (
          <div className="px-3 py-6 text-center text-[12.5px] text-muted-foreground">{t.noSessions}</div>
        )}
      </ScrollArea>

      {/* Footer: settings / theme / language */}
      <div className="flex shrink-0 items-center gap-1.5 border-t border-border p-2.5">
        <button
          type="button"
          onClick={openSettings}
          className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-md px-2 text-[12.5px] text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <Icon name="gear" size={15} /> <span className="truncate">{t.settings}</span>
        </button>
        <button
          type="button"
          aria-label={t.theme}
          onClick={toggleTheme}
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <Icon name={theme === "light" ? "moon" : "sun"} size={15} />
        </button>
        <button
          type="button"
          aria-label={t.language}
          onClick={toggleLang}
          className="flex h-7 shrink-0 items-center rounded-md px-1.5 text-[11px] text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <span className={lang === "en" ? "font-semibold text-foreground" : ""}>EN</span>
          <span className="px-0.5 opacity-50">/</span>
          <span className={lang === "vi" ? "font-semibold text-foreground" : ""}>VI</span>
        </button>
      </div>

      {/* Context menu */}
      {menu && (
        <div
          ref={menuRef}
          className="fixed z-50 w-44 rounded-lg border border-border bg-popover p-1 shadow-xl"
          style={{ left: menu.x, top: menu.y }}
          role="menu"
        >
          <button
            type="button"
            className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-[13px] text-foreground hover:bg-muted"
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
            className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-[13px] text-foreground hover:bg-muted"
            onClick={() => {
              void exportSession(menu.id);
              setMenu(null);
            }}
          >
            <Icon name="download" size={13} /> {t.menuExport}
          </button>
          <button
            type="button"
            className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-[13px] text-foreground hover:bg-muted"
            onClick={() => {
              void hideSession(menu.id, !menu.hidden);
              setMenu(null);
            }}
          >
            <Icon name="eyeOff" size={13} /> {menu.hidden ? t.menuShow : t.menuHide}
          </button>
        </div>
      )}
    </aside>
  );
}
