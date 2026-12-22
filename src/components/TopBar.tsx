import { useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError } from "../store";
import type { CheckpointMeta } from "../types";

export function TopBar({
  onOpenPalette,
  diffOpen,
  onToggleDiff,
  workspaceOpen,
  onToggleWorkspace,
  terminalOpen,
  onToggleTerminal,
}: {
  onOpenPalette: () => void;
  diffOpen?: boolean;
  onToggleDiff?: () => void;
  workspaceOpen?: boolean;
  onToggleWorkspace?: () => void;
  terminalOpen?: boolean;
  onToggleTerminal?: () => void;
}) {
  const t = useT();
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const settings = useStore((s) => s.settings);
  const changeCwd = useStore((s) => s.changeCwd);
  const addProject = useStore((s) => s.addProject);
  const removeProject = useStore((s) => s.removeProject);
  const switchProject = useStore((s) => s.switchProject);
  const openSettings = useStore((s) => s.openSettings);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const revokeGrant = useStore((s) => s.revokeGrant);
  const sidebarOpen = useStore((s) => s.sidebarOpen);
  const toggleSidebar = useStore((s) => s.toggleSidebar);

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
  const leftRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!grantsOpen && !cpOpen && !gitOpen) return;
    const onDown = (e: MouseEvent) => {
      if (leftRef.current && !leftRef.current.contains(e.target as Node)) {
        setGrantsOpen(false);
        setCpOpen(false);
        setGitOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setGrantsOpen(false);
        setCpOpen(false);
        setGitOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [grantsOpen, cpOpen, gitOpen]);

  const sid = data?.session.id ?? null;
  const cwd = data?.session.cwd ?? null;
  const projects = data?.session.projects ?? [];
  const folder = cwd ? cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : null;
  const grants = data?.session.grants ?? [];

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

  const changedCount = checkpoints
    ? new Set(checkpoints.flatMap((c) => c.paths.map((p) => p.path))).size
    : 0;

  return (
    <header className="topbar">
      <div className="topbar-left" ref={leftRef}>
        {!sidebarOpen && (
          <button
            type="button"
            className="icon-btn"
            title={t.toggleSidebar}
            onClick={toggleSidebar}
          >
            <Icon name="sidebar" size={16} />
          </button>
        )}

        {folder && (
          <button
            type="button"
            className="cwd-pill"
            title={`${cwd ?? ""} — ${t.changeFolder}`}
            onClick={() => void changeCwd()}
          >
            <Icon name="folder" size={13} />
            <span className="cwd-name">{folder}</span>
          </button>
        )}
        {sid && (
          <div className="projects-wrap">
            {projects.map((p) => {
              const pName = p.replace(/[\/]+$/, "").split(/[\/]/).pop() ?? p;
              return (
                <span key={p} className="project-chip" title={p}>
                  <button
                    type="button"
                    className="project-switch"
                    onClick={() => sid && void switchProject(sid, p)}
                  >
                    <Icon name="folder" size={11} /> {pName}
                  </button>
                  <button
                    type="button"
                    className="project-remove"
                    title={t.close}
                    onClick={() => sid && void removeProject(sid, p)}
                  >
                    <Icon name="close" size={9} />
                  </button>
                </span>
              );
            })}
            <button
              type="button"
              className="icon-btn small project-add"
              title={t.addProjectTitle}
              onClick={() => {
                void invoke<{ path: string | null } | string>("pick_folder").then((r) => {
                  const path = typeof r === "string" ? r : r?.path;
                  if (path && sid) void addProject(sid, path);
                });
              }}
            >
              <Icon name="plus" size={11} />
            </button>
          </div>
        )}

        {sid && (
          <div className="grants-wrap">
            <button
              type="button"
              className={`icon-btn grants-btn${cpOpen ? " active" : ""}`}
              title={t.checkpointsTitle}
              onClick={() => {
                const next = !cpOpen;
                setCpOpen(next);
                setGitOpen(false);
                setGrantsOpen(false);
                if (next) void loadCheckpoints();
              }}
            >
              <Icon name="rewind" size={15} />
            </button>
            {cpOpen && (
              <div className="grants-panel">
                <div className="grants-head">{t.checkpointsTitle}</div>
                {!checkpoints?.length && (
                  <div className="grant-row">
                    <span>{t.checkpointEmpty}</span>
                  </div>
                )}
                {checkpoints?.map((c) => (
                  <div className="grant-row" key={c.id}>
                    <span
                      title={`${c.tool}: ${c.summary}\n${c.paths.map((p) => p.path).join("\n")}`}
                    >
                      {new Date(c.created_at).toLocaleTimeString()} · {c.tool} · {c.paths.length}
                    </span>
                    <button
                      type="button"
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
                    {[
                      ...new Map(checkpoints.flatMap((c) => c.paths).map((p) => [p.path, p])).values(),
                    ].map((p) => (
                      <div className="grant-row" key={p.path}>
                        <span title={p.path}>{p.path.replace(/^.*[\\/]/, "")}</span>
                        <span className="palette-hint" title={p.path}>
                          {p.path.split(/[\\/]/).slice(-2, -1)[0] ?? ""}
                        </span>
                      </div>
                    ))}
                  </>
                )}
              </div>
            )}
          </div>
        )}

        {sid && (
          <div className="grants-wrap">
            <button
              type="button"
              className={`icon-btn grants-btn${gitOpen ? " active" : ""}`}
              title={t.gitTitle}
              onClick={() => {
                setCpOpen(false);
                setGrantsOpen(false);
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
                    type="button"
                    className={gitTab === "status" ? "active" : ""}
                    onClick={() => {
                      setGitTab("status");
                      void loadGit("status");
                    }}
                  >
                    {t.gitStatus}
                  </button>
                  <button
                    type="button"
                    className={gitTab === "diff" ? "active" : ""}
                    onClick={() => {
                      setGitTab("diff");
                      void loadGit("diff");
                    }}
                  >
                    {t.gitDiff}
                  </button>
                  <button
                    type="button"
                    className="icon-btn"
                    title={t.gitRefresh}
                    onClick={() => void loadGit(gitTab)}
                  >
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
                    <input
                      type="checkbox"
                      checked={stageAll}
                      onChange={(e) => setStageAll(e.target.checked)}
                    />
                    <span>{t.gitStageAll}</span>
                  </label>
                  <button
                    type="button"
                    className="primary"
                    disabled={!commitMsg.trim()}
                    onClick={() => void doCommit()}
                  >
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
                    type="button"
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
              type="button"
              className={`icon-btn grants-btn${grantsOpen ? " active" : ""}`}
              title={t.grantsTitle}
              onClick={() => {
                setGrantsOpen((v) => !v);
                setCpOpen(false);
                setGitOpen(false);
              }}
            >
              <Icon name="shield" size={15} />
              <span className="grant-count">{grants.length}</span>
            </button>
            {grantsOpen && (
              <div className="grants-panel">
                <div className="grants-head">{t.grantsTitle}</div>
                {grants.map((g) => (
                  <div className="grant-row" key={g}>
                    <span title={g}>{g}</span>
                    <button
                      type="button"
                      className="icon-btn danger"
                      title={t.revokeAll}
                      onClick={() => void revokeGrant(g)}
                    >
                      <Icon name="close" size={13} />
                    </button>
                  </div>
                ))}
                <button type="button" className="ghost" onClick={() => void revokeGrant()}>
                  {t.revokeAll}
                </button>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="topbar-title" title={data?.session.title ?? ""}>
        {data?.session.title || " "}
      </div>

      <div className="topbar-right">
        {sid && (
          <button
            type="button"
            className={`titlebar-btn${diffOpen ? " active" : ""}`}
            title={t.gitDiff}
            onClick={onToggleDiff}
          >
            <Icon name="file" size={15} />
            <span>{t.changesLabel}</span>
            {changedCount > 0 && <span className="titlebar-count">{changedCount}</span>}
          </button>
        )}
        {sid && onToggleTerminal && (
          <button
            type="button"
            className={`titlebar-btn${terminalOpen ? " active" : ""}`}
            title="Terminal"
            onClick={onToggleTerminal}
          >
            <Icon name="terminal" size={15} />
            <span>Terminal</span>
          </button>
        )}
        <button
          type="button"
          className={`titlebar-btn${settingsOpen ? " active" : ""}`}
          title={t.settings}
          onClick={openSettings}
        >
          <Icon name="gear" size={15} />
          <span>{t.settings}</span>
        </button>

        {sid && onToggleTerminal && (
          <button
            type="button"
            className={`icon-btn${terminalOpen ? " active" : ""}`}
            title="Terminal"
            onClick={onToggleTerminal}
          >
            <Icon name="terminal" size={15} />
          </button>
        )}
        {sid && onToggleWorkspace && (
          <button
            type="button"
            className={`icon-btn${workspaceOpen ? " active" : ""}`}
            title="Agent Workspace"
            onClick={onToggleWorkspace}
          >
            <Icon name="sparkles" size={15} />
          </button>
        )}

        {sid && onToggleDiff && (
          <button
            type="button"
            className={`icon-btn${diffOpen ? " active" : ""}`}
            title={t.gitDiff}
            onClick={onToggleDiff}
          >
            <Icon name="file" size={15} />
          </button>
        )}

        <button
          type="button"
          className="icon-btn"
          title={`${t.commandPalette} (Ctrl+K)`}
          onClick={onOpenPalette}
        >
          <Icon name="search" size={15} />
        </button>

        {(!settings || settings.providers.length === 0) && (
          <button type="button" className="icon-btn" onClick={openSettings} title={t.settings}>
            <Icon name="gear" size={15} />
          </button>
        )}
      </div>
    </header>
  );
}
