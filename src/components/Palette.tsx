import { useEffect, useMemo, useRef, useState } from "react";
import { useStore, useT } from "../store";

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
      run: () => {
        const order = ["auto", "off", "low", "medium", "high", "max"] as const;
        const idx = order.indexOf(thinkLevel);
        setThinkLevel(order[(idx + 1) % order.length]);
      },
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
    <div className="overlay" onClick={onClose}>
      <div className="modal palette" onClick={(e) => e.stopPropagation()}>
        <input
          ref={inputRef}
          className="palette-input"
          placeholder={t.paletteHint}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={onKeyDown}
        />
        <div className="palette-list">
          {items.length === 0 && <div className="empty-hint">—</div>}
          {items.map((it, i) => (
            <button
              key={it.id}
              className={`palette-item ${i === idx ? "active" : ""}`}
              onMouseEnter={() => setIdx(i)}
              onClick={() => {
                it.run();
                onClose();
              }}
            >
              <span className="palette-label">{it.label}</span>
              {it.hint && <span className="palette-hint">{it.hint}</span>}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
