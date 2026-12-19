import { useEffect, useState } from "react";
import { useStore } from "./store";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { Chat } from "./components/Chat";
import { PermissionModal } from "./components/PermissionModal";
import { SettingsModal } from "./components/SettingsModal";
import { UsageModal } from "./components/UsageModal";
import { UpdateBanner } from "./components/UpdateUI";
import { Palette } from "./components/Palette";

export default function App() {
  const init = useStore((s) => s.init);
  const permissionReq = useStore((s) => s.permissionReq);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const lastError = useStore((s) => s.lastError);
  const theme = useStore((s) => s.theme);
  const usageOpen = useStore((s) => s.usageOpen);
  const [paletteOpen, setPaletteOpen] = useState(false);

  useEffect(() => {
    void init();
  }, [init]);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  // Ctrl+K command palette.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="app">
      <Sidebar />
      <div className="main">
        <TopBar />
        <UpdateBanner />
        <Chat />
      </div>
      {permissionReq && <PermissionModal />}
      {settingsOpen && <SettingsModal />}
      {usageOpen && <UsageModal />}
      {paletteOpen && <Palette onClose={() => setPaletteOpen(false)} />}
      {lastError && <div className="toast error">⚠ {lastError}</div>}
    </div>
  );
}
