import { useStore } from "../store";

export function TopBar() {
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const settings = useStore((s) => s.settings);
  const selectedModel = useStore((s) => s.selectedModel);
  const setSelectedModel = useStore((s) => s.setSelectedModel);
  const changeCwd = useStore((s) => s.changeCwd);
  const stop = useStore((s) => s.stop);
  const openSettings = useStore((s) => s.openSettings);

  const busy = data?.status === "running" || data?.status === "waiting_permission";
  const folder = data ? data.session.cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : null;

  const value = selectedModel ? `${selectedModel.provider}||${selectedModel.model}` : "";

  return (
    <div className="topbar">
      <div className="topbar-left">
        {folder && (
          <>
            <span className="cwd-badge" title={data?.session.cwd}>
              📁 {folder}
            </span>
            <button className="icon-btn" title="Change working folder" onClick={() => void changeCwd()}>
              ↺
            </button>
          </>
        )}
      </div>

      <div className="topbar-right">
        {busy && (
          <>
            <span className={`status ${data?.status}`}>
              {data?.status === "waiting_permission" ? "waiting approval" : "running"}
            </span>
            <button className="stop-btn" onClick={() => void stop()}>
              ■ Stop
            </button>
          </>
        )}
        <select
          className="model-select"
          value={value}
          onChange={(e) => {
            const [provider, model] = e.target.value.split("||");
            if (provider && model) setSelectedModel({ provider, model });
          }}
        >
          {!settings || settings.providers.length === 0 ? (
            <option value="">No provider — open Settings</option>
          ) : (
            <>
              {value === "" && <option value="">Select model…</option>}
              {settings.providers.map((p) => (
                <optgroup key={p.name} label={p.name}>
                  {p.models.length === 0 ? (
                    <option value={`${p.name}||`}>{p.name} (no models)</option>
                  ) : (
                    p.models.map((m) => (
                      <option key={m} value={`${p.name}||${m}`}>
                        {m}
                      </option>
                    ))
                  )}
                </optgroup>
              ))}
            </>
          )}
        </select>
        {(!settings || settings.providers.length === 0) && (
          <button className="icon-btn" onClick={openSettings} title="Open settings">
            ⚙
          </button>
        )}
      </div>
    </div>
  );
}
