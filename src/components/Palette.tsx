import { useEffect, useMemo, useRef, useState } from "react";
import { cn } from "@/lib/utils";
import { useStore, useT, nextThinkLevel } from "../store";

interface PaletteItem {
  id: string;
  label: string;
  hint?: string;
  run: () => void;
}

export function Palette({ onClose }: { onClose: () => void }) {
  const t = useT();
  const sessions = useStore((s) => s.sessions);
  const selectSession = useStore((s) => s.selectSession);
  const newSession = useStore((s) => s.newSession);
  const openSettings = useStore((s) => s.openSettings);
  const commands = useStore((s) => s.commands);
  const activeId = useStore((s) => s.activeId);
  const send = useStore((s) => s.send);
  const compact = useStore((s) => s.compact);
  const toggleTheme = useStore((s) => s.toggleTheme);
  const toggleLang = useStore((s) => s.toggleLang);
  const toggleSidebar = useStore((s) => s.toggleSidebar);
  const thinkLevel = useStore((s) => s.thinkLevel);
  const setThinkLevel = useStore((s) => s.setThinkLevel);
  const openUsage = useStore((s) => s.openUsage);
  const setSelectedAgent = useStore((s) => s.setSelectedAgent);
  const [query, setQuery] = useState("");
  const [idx, setIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const match = (label: string, hint?: string) =>
      !q || label.toLowerCase().includes(q) || (hint ?? "").toLowerCase().includes(q);
    const out: PaletteItem[] = [];
    out.push({
      id: "new-chat",
      label: t.newChat,
      hint: "action",
      run: () => void newSession(),
    });
    out.push({
      id: "settings",
      label: t.settings,
      hint: "action",
      run: () => openSettings(),
    });
    out.push({ id: "sidebar", label: t.toggleSidebar, hint: "Ctrl+B", run: () => toggleSidebar() });
    out.push({
      id: "think-max",
      label: `Think level: ${thinkLevel}`,
      hint: "Ctrl+Shift+T",
      run: () => setThinkLevel(nextThinkLevel(thinkLevel)),
    });
    out.push({ id: "usage", label: "Token & Cost Usage", hint: "action", run: () => openUsage() });
    out.push({ id: "mode-build", label: `Mode: ${t.agentBuild}`, hint: t.agentBuildDesc, run: () => setSelectedAgent("build") });
    out.push({ id: "mode-plan", label: `Mode: ${t.agentPlan}`, hint: t.agentPlanDesc, run: () => setSelectedAgent("plan") });
    out.push({ id: "mode-review", label: `Mode: ${t.agentReview}`, hint: t.agentReviewDesc, run: () => setSelectedAgent("review") });
    out.push({ id: "theme", label: t.theme, hint: "action", run: () => toggleTheme() });
    out.push({ id: "lang", label: t.language, hint: "action", run: () => toggleLang() });
    out.push({
      id: "compact",
      label: "/compact",
      hint: "command",
      run: () => void compact(),
    });
    for (const c of commands) {
      out.push({
        id: `cmd-${c.name}`,
        label: `/${c.name}`,
        hint: c.description,
        run: () => void send(`/${c.name}`),
      });
    }
    for (const s of sessions.slice(0, 30)) {
      if (s.id === activeId) continue;
      out.push({
        id: `ses-${s.id}`,
        label: s.title,
        hint: s.cwd,
        run: () => void selectSession(s.id),
      });
    }
    return out.filter((it) => match(it.label, it.hint)).slice(0, 40);
  }, [query, sessions, commands, activeId, t, newSession, openSettings, toggleTheme, toggleLang, toggleSidebar, thinkLevel, setThinkLevel, openUsage, setSelectedAgent, compact, send, selectSession]);

  useEffect(() => {
    setIdx(0);
  }, [query]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      onClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setIdx((i) => Math.min(i + 1, items.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setIdx((i) => Math.max(i - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      items[idx]?.run();
      onClose();
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/45 pt-[12vh]" onClick={onClose}>
      <div
        className="w-[520px] max-w-[95vw] overflow-hidden rounded-xl border border-border bg-popover shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <input
          ref={inputRef}
          className="h-11 w-full border-b border-border bg-transparent px-3.5 text-[14px] text-foreground placeholder:text-muted-foreground focus:outline-none"
          placeholder={t.paletteHint}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
        />
        <div className="max-h-[420px] overflow-y-auto p-1.5">
          {items.length === 0 && <div className="py-5 text-center text-[12.5px] text-muted-foreground">—</div>}
          {items.map((it, i) => (
            <button
              key={it.id}
              className={cn(
                "flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-[13px]",
                i === idx ? "bg-muted text-foreground" : "text-foreground",
              )}
              onMouseEnter={() => setIdx(i)}
              onClick={() => {
                it.run();
                onClose();
              }}
            >
              <span className="min-w-0 flex-1 truncate">{it.label}</span>
              {it.hint && <span className="shrink-0 text-[11px] text-muted-foreground">{it.hint}</span>}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
