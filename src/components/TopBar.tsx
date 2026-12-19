import { useStore, useT } from "../store";

export function TopBar() {
  const t = useT();
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const settings = useStore((s) => s.settings);
  const selectedModel = useStore((s) => s.selectedModel);
  const setSelectedModel = useStore((s) => s.setSelectedModel);
  const selectedAgent = useStore((s) => s.selectedAgent);
  const setSelectedAgent = useStore((s) => s.setSelectedAgent);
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
            <button className="icon-btn" title={t.changeFolder} onClick={() => void changeCwd()}>
              ↺
            </button>
          </>
        )}
      </div>

      <div className="topbar-right">
        {busy && (
          <>
            <span className={`status ${data?.status}`}>
              {data?.status === "waiting_permission" ? t.waitingApproval : t.running}
            </span>
            <button className="stop-btn" onClick={() => void stop()}>
              {t.stop}
            </button>
          </>
        )}
        <select
          className="agent-select"
          title={t.agentMode}
          value={selectedAgent}
          disabled={busy}
          onChange={(e) => setSelectedAgent(e.target.value)}
        >
          <option value="build" title={t.agentBuildDesc}>
            {t.agentBuild}
          </option>
          <option value="plan" title={t.agentPlanDesc}>
            {t.agentPlan}
          </option>
        </select>
        <select
          className="model-select"
          value={value}
          onChange={(e) => {
            const [provider, model] = e.target.value.split("||");
            if (provider && model) setSelectedModel({ provider, model });
          }}
        >
          {!settings || settings.providers.length === 0 ? (
            <option value="">{t.noProvider}</option>
          ) : (
            <>
              {value === "" && <option value="">{t.selectModel}</option>}
              {settings.providers.map((p) => (
                <optgroup key={p.name} label={p.name}>
                  {p.models.length === 0 ? (
                    <option value={`${p.name}||`}>
                      {p.name} {t.noModelsSuffix}
                    </option>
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
          <button className="icon-btn" onClick={openSettings} title={t.settings}>
            ⚙
          </button>
        )}
      </div>
    </div>
  );
}
