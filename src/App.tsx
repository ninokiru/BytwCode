import { useEffect, useState } from "react";
import { useStore, nextThinkLevel } from "./store";
import { Sidebar } from "@/components/Sidebar";
import { TopBar } from "@/components/TopBar";
import { Chat } from "@/components/Chat";
import { PermissionModal } from "@/components/PermissionModal";
import { SettingsModal } from "@/components/settings/SettingsModal";
import { UsageModal } from "@/components/UsageModal";
import { QuestionModal } from "@/components/QuestionModal";
import { UpdateBanner, UpdateConfirmModal } from "@/components/UpdateUI";
import { Palette } from "@/components/Palette";
import { WorkspacePanel } from "@/components/WorkspacePanel";
import { Icon } from "@/components/Icon";
import { TerminalPanel } from "@/components/TerminalPanel";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useT } from "@/store";

/** Terminal opens as a bottom drawer — never takes over the whole app. */
function TerminalDrawer() {
  const activeId = useStore((s) => s.activeId);
  const cwd = useStore((s) => (activeId ? s.data[activeId]?.session.cwd : null));
  const toggleTerminal = useStore((s) => s.toggleTerminal);
  const t = useT();
  return (
    <div className="h-[240px] shrink-0 border-t border-border bg-[#0e1014]">
      <div className="flex h-8 items-center justify-between border-b border-white/10 px-2.5">
        <span className="text-[11.5px] font-medium uppercase tracking-wider text-zinc-400">Terminal</span>
        <button
          type="button"
          aria-label={t.close}
          onClick={toggleTerminal}
          className="text-zinc-400 hover:text-zinc-100"
        >
          <Icon name="close" size={13} />
        </button>
      </div>
      <TerminalPanel cwd={cwd} onClose={toggleTerminal} />
    </div>
  );
}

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
  const thinkLevel = useStore((s) => s.thinkLevel);
  const setThinkLevel = useStore((s) => s.setThinkLevel);
  const newSession = useStore((s) => s.newSession);
  const terminalOpen = useStore((s) => s.terminalOpen);
  const toggleTerminal = useStore((s) => s.toggleTerminal);
  const openSettings = useStore((s) => s.openSettings);
  const t = useT();

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [rightPanel, setRightPanel] = useState<"none" | "diff" | "workspace">("none");
  const [panelWidth, setPanelWidth] = useState<number>(() => {
    const saved = Number(localStorage.getItem("bytw.right_panel_w") || "340");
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
      localStorage.setItem("bytw.right_panel_w", String(latest));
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
    // index.css keys the whole palette off the `.dark` class.
    document.documentElement.classList.toggle("dark", theme === "dark");
  }, [theme]);

  // Font scale → root font-size (rem-driven utilities scale with it).
  useEffect(() => {
    const px = fontScale === "compact" ? "13px" : fontScale === "comfort" ? "15.5px" : "14px";
    document.documentElement.style.fontSize = px;
  }, [fontScale]);

  useEffect(() => {
    document.documentElement.setAttribute("data-reduced-motion", reducedMotion ? "on" : "off");
  }, [reducedMotion]);

  // Global shortcuts: Ctrl+K palette · Ctrl+B sidebar · Ctrl+Shift+T think ·
  // Ctrl+N new chat · Ctrl+, settings · Ctrl+` terminal · Ctrl+Shift+D diff.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (mod && k === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      } else if (mod && k === "b") {
        e.preventDefault();
        useStore.getState().toggleSidebar();
      } else if (mod && e.shiftKey && k === "t") {
        e.preventDefault();
        setThinkLevel(nextThinkLevel(thinkLevel));
      } else if (mod && k === "n") {
        e.preventDefault();
        void newSession();
      } else if (mod && e.key === ",") {
        e.preventDefault();
        openSettings();
      } else if (mod && k === "`") {
        e.preventDefault();
        toggleTerminal();
      } else if (mod && e.shiftKey && k === "d") {
        e.preventDefault();
        setRightPanel((p) => (p === "diff" ? "none" : "diff"));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [thinkLevel, setThinkLevel, newSession, openSettings, toggleTerminal]);

  return (
    <TooltipProvider delayDuration={350}>
      <div className="flex h-full w-full overflow-hidden">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col">
          <TopBar
            onOpenPalette={() => setPaletteOpen(true)}
            diffOpen={rightPanel === "diff"}
            onToggleDiff={() => setRightPanel((p) => (p === "diff" ? "none" : "diff"))}
            terminalOpen={terminalOpen}
            onToggleTerminal={toggleTerminal}
          />
          <UpdateBanner />
          <UpdateConfirmModal />
          <div className="flex min-h-0 flex-1 flex-col">
            <Chat />
            {terminalOpen && <TerminalDrawer />}
          </div>
        </div>
        {rightPanel !== "none" && (
          <div className="flex h-full shrink-0 border-l border-border" style={{ width: `${panelWidth}px` }}>
            <div
              className="h-full w-1 cursor-col-resize bg-transparent transition-colors hover:bg-border"
              role="separator"
              aria-orientation="vertical"
              aria-label={t.resizePanel}
              onMouseDown={startResize}
            />
            <div className="flex min-w-0 flex-1 flex-col bg-card">
              <WorkspacePanel
                onClose={() => setRightPanel("none")}
                defaultTab={rightPanel === "diff" ? "diff" : "files"}
              />
            </div>
          </div>
        )}
        {permissionReq && <PermissionModal />}
        {settingsOpen && <SettingsModal />}
        {usageOpen && <UsageModal />}
        {questionReq && <QuestionModal />}
        {paletteOpen && <Palette onClose={() => setPaletteOpen(false)} />}
        {lastError && (
          <div className="fixed bottom-4 right-4 z-50 flex max-w-[420px] items-start gap-2 rounded-lg border border-destructive/40 bg-card px-3 py-2.5 shadow-xl">
            <Icon name="warn" size={15} className="mt-0.5 shrink-0 text-destructive" />
            <span className="min-w-0 flex-1 break-words text-[13px] text-foreground">{lastError}</span>
            <button
              type="button"
              aria-label={t.close}
              onClick={() => useStore.setState({ lastError: undefined })}
              className="shrink-0 text-muted-foreground hover:text-foreground"
            >
              <Icon name="close" size={13} />
            </button>
          </div>
        )}
      </div>
    </TooltipProvider>
  );
}
