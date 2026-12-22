import { useEffect, useState } from "react";
import { useStore, nextThinkLevel } from "./store";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { Chat } from "./components/Chat";
import { PermissionModal } from "./components/PermissionModal";
import { SettingsModal } from "./components/SettingsModal";
import { UsageModal } from "./components/UsageModal";
import { QuestionModal } from "./components/QuestionModal";
import { UpdateBanner, UpdateConfirmModal } from "./components/UpdateUI"
import { Palette } from "./components/Palette";
import { DiffDrawer } from "./components/DiffDrawer";
import { AgentWorkspace } from "./components/AgentWorkspace";
import { Icon } from "./components/Icon";
import { TerminalPanel } from "./components/TerminalPanel";

export default function App() {
  const init = useStore((s) => s.init);
  const cleanup = useStore((s) => s.cleanup);
  const permissionReq = useStore((s) => s.permissionReq);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const lastError = useStore((s) => s.lastError);
  const theme = useStore((s) => s.theme);
  const questionReq = useStore((s) => s.questionReq);
  const fontScale = useStore((s) => s.fontScale);
  const reducedMotion = useStore((s) => s.reducedMotion);
  const usageOpen = useStore((s) => s.usageOpen);
  const sidebarOpen = useStore((s) => s.sidebarOpen);
  const toggleSidebar = useStore((s) => s.toggleSidebar);
  const thinkLevel = useStore((s) => s.thinkLevel);
  const setThinkLevel = useStore((s) => s.setThinkLevel);
  const newSession = useStore((s) => s.newSession);
  const terminalOpen = useStore((s) => s.terminalOpen);
  const toggleTerminal = useStore((s) => s.toggleTerminal);
  const activeSession = useStore((s) => (s.activeId ? s.data[s.activeId]?.session : undefined));
  const openSettings = useStore((s) => s.openSettings);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [rightPanel, setRightPanel] = useState<"none" | "diff" | "workspace">("none");
  const [panelWidth, setPanelWidth] = useState<number>(() => {
    const saved = Number(localStorage.getItem("bytw_right_panel_w") || "340");
    return Number.isFinite(saved) ? Math.min(680, Math.max(260, saved)) : 340;
  });

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = panelWidth;
    let latest = startW;
    const onMove = (ev: MouseEvent) => {
      latest = Math.min(680, Math.max(260, startW + (startX - ev.clientX)));
      setPanelWidth(latest);
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      localStorage.setItem("bytw_right_panel_w", String(latest));
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  useEffect(() => {
    void init();
    return () => {
      cleanup();
    };
  }, [init, cleanup]);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  useEffect(() => {
    document.documentElement.setAttribute("data-font", fontScale);
  }, [fontScale]);

  useEffect(() => {
    const active = thinkLevel !== "default" && thinkLevel !== "none";
    document.documentElement.setAttribute("data-think-max", active ? "on" : "off");
  }, [thinkLevel]);

  useEffect(() => {
    document.documentElement.setAttribute("data-reduced-motion", reducedMotion ? "on" : "off");
  }, [reducedMotion]);

  // Global keyboard shortcuts: Ctrl+K palette, Ctrl+B sidebar, Ctrl+Shift+T Think Max, Ctrl+N new chat, Ctrl+, settings.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (mod && k === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (mod && k === "b") {
        e.preventDefault();
        toggleSidebar();
      } else if (mod && e.shiftKey && k === "t") {
        e.preventDefault();
        setThinkLevel(nextThinkLevel(thinkLevel));
      } else if (mod && k === "n") {
        e.preventDefault();
        void newSession();
      } else if (mod && e.key === ",") {
        e.preventDefault();
        openSettings();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleSidebar, thinkLevel, setThinkLevel, newSession, openSettings]);

  return (
    <div className={`app${sidebarOpen ? "" : " sidebar-collapsed"}${thinkLevel !== "default" && thinkLevel !== "none" ? " think-max-active" : ""}`}>
      <Sidebar />
      {sidebarOpen && <div className="sidebar-backdrop" onClick={toggleSidebar} />}
      <div className="main">
        <TopBar
          onOpenPalette={() => setPaletteOpen(true)}
          diffOpen={rightPanel === "diff"}
          onToggleDiff={() => setRightPanel((p) => (p === "diff" ? "none" : "diff"))}
          workspaceOpen={rightPanel === "workspace"}
          onToggleWorkspace={() => setRightPanel((p) => (p === "workspace" ? "none" : "workspace"))}
          terminalOpen={terminalOpen}
          onToggleTerminal={toggleTerminal}
        />
        <UpdateBanner />
      <UpdateConfirmModal />
        <div className="chat-column">
          <Chat />
          {terminalOpen && (
            <TerminalPanel cwd={activeSession?.cwd ?? null} onClose={toggleTerminal} />
          )}
        </div>
      </div>
      {rightPanel !== "none" && (
        <div
          className="right-panel-shell"
          style={{ width: `${panelWidth}px` }}
        >
          <div
            className="panel-resizer"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize panel"
            onMouseDown={startResize}
          />
          {rightPanel === "diff" && <DiffDrawer onClose={() => setRightPanel("none")} />}
          {rightPanel === "workspace" && (
            <AgentWorkspace
              onClose={() => setRightPanel("none")}
              onOpenDiff={() => setRightPanel("diff")}
            />
          )}
        </div>
      )}
      {permissionReq && <PermissionModal />}
      {settingsOpen && <SettingsModal />}
      {usageOpen && <UsageModal />}
      {questionReq && <QuestionModal />}
      {paletteOpen && <Palette onClose={() => setPaletteOpen(false)} />}
      {lastError && (
        <div className="toast error" role="alert">
          <Icon name="warn" size={15} />
          <span>{lastError}</span>
          <button
            type="button"
            className="toast-action"
            onClick={openSettings}
          >
            <Icon name="bug" size={13} />
          </button>
        </div>
      )}
    </div>
  );
}
