import { useEffect } from "react";
import { useStore } from "./store";
import { Sidebar } from "./components/Sidebar";
import { TopBar } from "./components/TopBar";
import { Chat } from "./components/Chat";
import { PermissionModal } from "./components/PermissionModal";
import { SettingsModal } from "./components/SettingsModal";
import { UpdateBanner } from "./components/UpdateUI";

export default function App() {
  const init = useStore((s) => s.init);
  const permissionReq = useStore((s) => s.permissionReq);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const lastError = useStore((s) => s.lastError);
  const theme = useStore((s) => s.theme);

  useEffect(() => {
    void init();
  }, [init]);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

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
      {lastError && <div className="toast error">⚠ {lastError}</div>}
    </div>
  );
}
