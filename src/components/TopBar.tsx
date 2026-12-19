import { useState } from "react";
import { Icon } from "./Icon";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError } from "../store";
import type { CheckpointMeta, SessionUsage } from "../types";

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function fmtCost(usd: number): string {
  if (usd >= 1) return `$${usd.toFixed(2)}`;
  if (usd >= 0.01) return `$${usd.toFixed(3)}`;
  return `$${usd.toFixed(4)}`;
}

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
  const openUsage = useStore((s) => s.openUsage);
  const revokeGrant = useStore((s) => s.revokeGrant);
  const [grantsOpen, setGrantsOpen] = useState(false);
  const [cpOpen, setCpOpen] = useState(false);
  const [checkpoints, setCheckpoints] = useState<CheckpointMeta[] | null>(null);
  const [gitOpen, setGitOpen] = useState(false);
  const [gitTab, setGitTab] = useState<"status" | "diff">("status");
  const [gitBody, setGitBody] = useState<string>("");
  const [gitBranchName, setGitBranchName] = useState<string>("");
  const [commitMsg, setCommitMsg] = useState("");
  // Default OFF — `git add -A` would sweep user edits / secrets into commits.
  const [stageAll, setStageAll] = useState(false);

  const busy = data?.status === "running" || data?.status === "waiting_permission";
  const sid = data?.session.id ?? null;
  const cwd = data?.session.cwd ?? null;
  const folder = cwd ? cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : null;
  const grants = data?.session.grants ?? [];
  const usage: SessionUsage | undefined = data?.session.usage;

  const value = selectedModel ? `${selectedModel.provider}||${selectedModel.model}` : "";

  const loadCheckpoints = async () => {
    if (!sid) return;
    try {
      setCheckpoints(await invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: sid }));
    } catch (e) {
      setCheckpoints([]);
      showError(String(e));
    }
  };

  const restore = async (id: string) => {
    if (!sid) return;
    try {
      setCheckpoints(await invoke<CheckpointMeta[]>("restore_checkpoint", { sessionId: sid, id }));
    } catch (e) {
      showError(String(e));
    }
  };

  const loadGit = async (tab: "status" | "diff") => {
    if (!sid) return;
    try {
      setGitBody(
        tab === "status"
          ? await invoke<string>("git_status", { sessionId: sid })
          : await invoke<string>("git_diff", { sessionId: sid, staged: false }),
      );
    } catch (e) {
      setGitBody(String(e));
    }
  };

  const openGit = async () => {
    const next = !gitOpen;
    setGitOpen(next);
    if (next) void loadGit(gitTab);
  };

  const doCommit = async () => {
    if (!sid || !commitMsg.trim()) return;
    try {
      await invoke<string>("git_commit", {
        sessionId: sid,
        message: commitMsg.trim(),
        stageAll,
      });
      setCommitMsg("");
      await loadGit("status");
    } catch (e) {
      showError(String(e));
    }
  };

  const doCreateBranch = async () => {
    if (!sid || !gitBranchName.trim()) return;
    try {
      await invoke<string>("git_create_branch", { sessionId: sid, name: gitBranchName.trim() });
      setGitBranchName("");
      await loadGit("status");
    } catch (e) {
      showError(String(e));
    }
  };

  return (
    <div className="topbar">
      <div className="topbar-left">
        {folder && (
          <>
            <span className="cwd-badge" title={cwd ?? undefined}>
              <Icon name="folder" size={13} /> {folder}
            </span>
            <button className="icon-btn" title={t.changeFolder} onClick={() => void changeCwd()}>
              <Icon name="refresh" size={14} />
            </button>
          </>
        )}
        {sid && (
          <div className="grants-wrap">
            <button
              className="icon-btn grants-btn"
              title={t.checkpointsTitle}
              onClick={() => {
                const next = !cpOpen;
                setCpOpen(next);
                setGitOpen(false);
                if (next) void loadCheckpoints();
              }}
            >
              <Icon name="rewind" size={15} />
            </button>
            {cpOpen && (
              <div className="grants-panel">
                <div className="grants-head">{t.checkpointsTitle}</div>
                {!checkpoints?.length && <div className="grant-row"><span>{t.checkpointEmpty}</span></div>}
                {checkpoints?.map((c) => (
                  <div className="grant-row" key={c.id}>
                    <span title={`${c.tool}: ${c.summary}\n${c.paths.map((p) => p.path).join("\n")}`}>
                      {new Date(c.created_at).toLocaleTimeString()} · {c.tool} · {c.paths.length}
                    </span>
                    <button
                      className="icon-btn danger"
                      title={t.checkpointRestore}
                      onClick={() => void restore(c.id)}
                    >
                      <Icon name="restore" size={14} />
                    </button>
                  </div>
                ))}
                {checkpoints && checkpoints.length > 0 && (
                  <>
                    <div className="grants-head">{t.filesChanged}</div>
                    {[...new Map(checkpoints.flatMap((c) => c.paths).map((p) => [p.path, p])).values()].map(
                      (p) => (
                        <div className="grant-row" key={p.path}>
                          <span title={p.path}>
                            {p.path.replace(/^.*[\\/]/, "")}
                          </span>
                          <span className="palette-hint" title={p.path}>
                            {p.path.split(/[\\/]/).slice(-2, -1)[0] ?? ""}
                          </span>
                        </div>
                      ),
                    )}
                  </>
                )}
              </div>
            )}
          </div>
        )}
        {sid && (
          <div className="grants-wrap">
            <button
              className="icon-btn grants-btn"
              title={t.gitTitle}
              onClick={() => {
                setCpOpen(false);
                void openGit();
              }}
            >
              <Icon name="branch" size={15} />
            </button>
            {gitOpen && (
              <div className="grants-panel git-panel">
                <div className="grants-head">{t.gitTitle}</div>
                <div className="git-tabs">
                  <button
                    className={gitTab === "status" ? "active" : ""}
                    onClick={() => {
                      setGitTab("status");
                      void loadGit("status");
                    }}
                  >
                    {t.gitStatus}
                  </button>
                  <button
                    className={gitTab === "diff" ? "active" : ""}
                    onClick={() => {
                      setGitTab("diff");
                      void loadGit("diff");
                    }}
                  >
                    {t.gitDiff}
                  </button>
                  <button className="icon-btn" title={t.gitRefresh} onClick={() => void loadGit(gitTab)}>
                    <Icon name="refresh" size={13} />
                  </button>
                </div>
                <pre className="git-body">{gitBody || t.gitNotRepo}</pre>
                <div className="git-commit-row">
                  <input
                    placeholder={t.gitCommitMsg}
                    value={commitMsg}
                    onChange={(e) => setCommitMsg(e.target.value)}
                  />
                  <label className="check-row" title={t.gitStageWarn}>
                    <input type="checkbox" checked={stageAll} onChange={(e) => setStageAll(e.target.checked)} />
                    <span>{t.gitStageAll}</span>
                  </label>
                  <button className="primary" disabled={!commitMsg.trim()} onClick={() => void doCommit()}>
                    {t.gitCommit}
                  </button>
                </div>
                <div className="git-commit-row">
                  <input
                    placeholder={t.gitNewBranch}
                    value={gitBranchName}
                    onChange={(e) => setGitBranchName(e.target.value)}
                  />
                  <button
                    className="ghost"
                    disabled={!gitBranchName.trim()}
                    onClick={() => void doCreateBranch()}
                  >
                    {t.gitCreate}
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
        {grants.length > 0 && (
          <div className="grants-wrap">
            <button
              className="icon-btn grants-btn"
              title={t.grantsTitle}
              onClick={() => {
                setGrantsOpen((v) => !v);
                setCpOpen(false);
                setGitOpen(false);
              }}
            >
              <Icon name="shield" size={15} /> {grants.length}
            </button>
            {grantsOpen && (
              <div className="grants-panel">
                <div className="grants-head">{t.grantsTitle}</div>
                {grants.map((g) => (
                  <div className="grant-row" key={g}>
                    <span title={g}>{g}</span>
                    <button
                      className="icon-btn danger"
                      title={t.revokeAll}
                      onClick={() => void revokeGrant(g)}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  </div>
                ))}
                <button className="ghost" onClick={() => void revokeGrant()}>
                  {t.revokeAll}
                </button>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="topbar-right">
        {usage && (usage.prompt_tokens > 0 || usage.completion_tokens > 0) && (
          <span
            className="usage-chip"
            role="button"
            title={`${fmtTokens(usage.prompt_tokens)} in / ${fmtTokens(usage.completion_tokens)} out · ~${fmtCost(usage.cost_usd)} (estimated) — click for details`}
            onClick={openUsage}
          >
            {fmtTokens(usage.prompt_tokens)}→{fmtTokens(usage.completion_tokens)} · {fmtCost(usage.cost_usd)}
          </span>
        )}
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
          <option value="review" title={t.agentReviewDesc}>
            {t.agentReview}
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
            <Icon name="gear" size={15} />
          </button>
        )}
      </div>
    </div>
  );
}
