import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError } from "../store";
import { Icon } from "./Icon";
import type { CheckpointMeta } from "../types";

/** Single-row title bar: project + conversation identity on the left, one
 * button per action on the right (Changes / Terminal / Palette / Settings).
 * No duplicated controls anywhere. */
export function TopBar({
  onOpenPalette,
  diffOpen,
  onToggleDiff,
  terminalOpen,
  onToggleTerminal,
}: {
  onOpenPalette: () => void;
  diffOpen: boolean;
  onToggleDiff: () => void;
  terminalOpen: boolean;
  onToggleTerminal: () => void;
}) {
  const t = useT();
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const changeCwd = useStore((s) => s.changeCwd);
  const addProject = useStore((s) => s.addProject);
  const removeProject = useStore((s) => s.removeProject);
  const switchProject = useStore((s) => s.switchProject);
  const openSettings = useStore((s) => s.openSettings);
  const revokeGrant = useStore((s) => s.revokeGrant);
  const toggleSidebar = useStore((s) => s.toggleSidebar);

  const [grantsOpen, setGrantsOpen] = useState(false);
  const [cpOpen, setCpOpen] = useState(false);
  const [gitOpen, setGitOpen] = useState(false);
  const [projectsOpen, setProjectsOpen] = useState(false);
  const [checkpoints, setCheckpoints] = useState<CheckpointMeta[] | null>(null);

  const sid = data?.session.id ?? null;
  const cwd = data?.session.cwd ?? null;
  const projects = data?.session.projects ?? [];
  const folder = cwd ? cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : null;
  const grants = data?.session.grants ?? [];
  const title = data?.session.title ?? "";

  const changedCount = checkpoints
    ? new Set(checkpoints.flatMap((c) => c.paths.map((p) => p.path))).size
    : 0;

  const loadCheckpoints = async () => {
    if (!sid) return;
    try {
      setCheckpoints(await invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: sid }));
    } catch {
      setCheckpoints(null);
    }
  };

  useEffect(() => {
    void loadCheckpoints();
    // Refresh after each turn so the Changes badge tracks recent edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sid, data?.status, data?.session.updated_at]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      const el = e.target as HTMLElement;
      if (!el.closest(".topbar-popover")) {
        setGrantsOpen(false);
        setCpOpen(false);
        setGitOpen(false);
        setProjectsOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setGrantsOpen(false);
        setCpOpen(false);
        setGitOpen(false);
        setProjectsOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  return (
    <header className="flex h-11 shrink-0 items-center gap-2 border-b border-border bg-background px-2.5">
      <button
        type="button"
        className="inline-flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        title={t.toggleSidebar}
        onClick={toggleSidebar}
      >
        <Icon name="sidebar" size={15} />
      </button>

      {/* Project identity + quick switcher */}
      <div className="relative topbar-popover">
        <button
          type="button"
          className="inline-flex h-7 max-w-[200px] items-center gap-1.5 rounded-md px-2 text-[12.5px] font-semibold text-foreground hover:bg-muted"
          title={cwd ?? ""}
          onClick={() => (projects.length > 0 ? setProjectsOpen((v) => !v) : void changeCwd())}
        >
          <Icon name="folder" size={14} className="text-muted-foreground" />
          <span className="truncate">{folder ?? t.pickFolderFirst}</span>
          {projects.length > 0 && <Icon name="chevDown" size={11} className="opacity-60" />}
        </button>
        {projectsOpen && projects.length > 0 && (
          <div className="absolute left-0 top-full z-40 mt-1 w-[320px] rounded-lg border border-border bg-popover p-1 shadow-xl">
            <button
              type="button"
              className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-[12.5px] text-foreground hover:bg-muted"
              onClick={() => {
                void changeCwd();
                setProjectsOpen(false);
              }}
            >
              <Icon name="folder" size={13} /> {folder}
            </button>
            {projects.map((p) => (
              <div key={p} className="flex items-center gap-1 rounded-md px-2 py-1.5 hover:bg-muted">
                <button
                  type="button"
                  className="min-w-0 flex-1 truncate text-left text-[12.5px] text-foreground"
                  title={p}
                  onClick={() => {
                    sid ? void switchProject(sid, p) : undefined;
                    setProjectsOpen(false);
                  }}
                >
                  {p.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}
                </button>
                <button
                  type="button"
                  className="shrink-0 text-muted-foreground hover:text-destructive"
                  title={t.close}
                  onClick={() => sid ? void removeProject(sid, p) : undefined}
                >
                  <Icon name="close" size={12} />
                </button>
              </div>
            ))}
            <button
              type="button"
              className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-[12.5px] text-muted-foreground hover:bg-muted"
              onClick={() => {
                sid ? void addProject(sid, t.addProjectTitle.replace(/…$/, "")) : undefined;
                setProjectsOpen(false);
              }}
            >
              <Icon name="plus" size={13} /> {t.addProjectTitle}
            </button>
          </div>
        )}
      </div>

      {/* Conversation identity */}
      <span className="min-w-0 flex-1 truncate px-1 text-[13px] font-semibold text-foreground" title={title}>
        {title || "\u00a0"}
      </span>

      {/* Grants / checkpoints / git dropdowns — ghost icon + tiny count */}
      {sid && (
        <div className="relative topbar-popover">
          <button
            type="button"
            className={`inline-flex h-7 items-center gap-1 rounded-md px-1.5 text-muted-foreground hover:bg-muted hover:text-foreground${cpOpen ? " bg-muted text-foreground" : ""}`}
            title={t.checkpointsTitle}
            onClick={() => {
              setCpOpen((v) => !v);
              setGrantsOpen(false);
              setGitOpen(false);
            }}
          >
            <Icon name="restore" size={14} />
          </button>
          {cpOpen && (
            <div className="absolute right-0 top-full z-40 mt-1 w-[320px] rounded-lg border border-border bg-popover p-1.5 shadow-xl">
              <div className="px-1.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                {t.checkpointsTitle}
              </div>
              {(checkpoints ?? []).slice(0, 8).map((c) => (
                <div className="flex items-center gap-2 rounded-md px-1.5 py-1 hover:bg-muted" key={c.id}>
                  <span className="min-w-0 flex-1 truncate text-[12px] text-foreground" title={c.summary}>
                    {c.summary}
                  </span>
                  <button
                    type="button"
                    className="shrink-0 text-muted-foreground hover:text-destructive"
                    title={t.checkpointRestore}
                    onClick={() => void restore(c.id)}
                  >
                    <Icon name="restore" size={13} />
                  </button>
                </div>
              ))}
              {checkpoints && checkpoints.length > 0 && (
                <>
                  <div className="px-1.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                    {t.filesChanged}
                  </div>
                  {[
                    ...new Map(checkpoints.flatMap((c) => c.paths).map((p) => [p.path, p])).values(),
                  ].map((p) => (
                    <div className="truncate px-1.5 py-0.5 font-mono text-[11.5px] text-muted-foreground" key={p.path} title={p.path}>
                      {p.path}
                    </div>
                  ))}
                </>
              )}
            </div>
          )}
        </div>
      )}

      {sid && (
        <div className="relative topbar-popover">
          <button
            type="button"
            className={`inline-flex h-7 items-center gap-1 rounded-md px-1.5 text-muted-foreground hover:bg-muted hover:text-foreground${gitOpen ? " bg-muted text-foreground" : ""}`}
            title={t.gitTitle}
            onClick={() => {
              setGitOpen((v) => !v);
              setGrantsOpen(false);
              setCpOpen(false);
            }}
          >
            <Icon name="branch" size={14} />
          </button>
          {gitOpen && <GitPanel sid={sid} />}
        </div>
      )}

      {sid && grants.length > 0 && (
        <div className="relative topbar-popover">
          <button
            type="button"
            className={`inline-flex h-7 items-center gap-1 rounded-md px-1.5 text-muted-foreground hover:bg-muted hover:text-foreground${grantsOpen ? " bg-muted text-foreground" : ""}`}
            title={t.grantsTitle}
            onClick={() => {
              setGrantsOpen((v) => !v);
              setCpOpen(false);
              setGitOpen(false);
            }}
          >
            <Icon name="shield" size={14} />
            <span className="inline-flex h-[15px] min-w-[15px] items-center justify-center rounded-full bg-muted px-1 text-[10px] font-bold text-foreground">
              {grants.length}
            </span>
          </button>
          {grantsOpen && (
            <div className="absolute right-0 top-full z-40 mt-1 w-[320px] rounded-lg border border-border bg-popover p-1.5 shadow-xl">
              <div className="px-1.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                {t.grantsTitle}
              </div>
              {grants.map((g) => (
                <div className="flex items-center gap-2 rounded-md px-1.5 py-1 hover:bg-muted" key={g}>
                  <span className="min-w-0 flex-1 truncate text-[12px] text-foreground" title={g}>
                    {g}
                  </span>
                  <button
                    type="button"
                    className="shrink-0 text-muted-foreground hover:text-destructive"
                    title={t.revokeAll}
                    onClick={() => void revokeGrant(g)}
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
              ))}
              <button
                type="button"
                className="mt-1 w-full rounded-md px-1.5 py-1 text-[12px] text-muted-foreground hover:bg-muted hover:text-foreground"
                onClick={() => void revokeGrant()}
              >
                {t.revokeAll}
              </button>
            </div>
          )}
        </div>
      )}

      <div className="mx-1 h-4 w-px bg-border" />

      {/* One button per action */}
      {sid && (
        <button
          type="button"
          className={`inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12.5px] font-medium transition-colors ${
            diffOpen ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted hover:text-foreground"
          }`}
          title={t.gitDiff}
          onClick={onToggleDiff}
        >
          <Icon name="file" size={14} />
          <span>{t.changesLabel}</span>
          {changedCount > 0 && (
            <span className="inline-flex h-4 min-w-4 items-center justify-center rounded px-1 text-[10.5px] font-bold leading-4 bg-foreground text-background">
              {changedCount}
            </span>
          )}
        </button>
      )}
      {sid && (
        <button
          type="button"
          className={`inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12.5px] font-medium transition-colors ${
            terminalOpen ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted hover:text-foreground"
          }`}
          title="Terminal"
          onClick={onToggleTerminal}
        >
          <Icon name="terminal" size={14} />
          <span>{t.terminalLabel}</span>
        </button>
      )}
      <button
        type="button"
        className="inline-flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        title={`${t.commandPalette} (Ctrl+K)`}
        onClick={onOpenPalette}
      >
        <Icon name="search" size={15} />
      </button>
      <button
        type="button"
        className={`inline-flex h-7 w-7 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground`}
        title={t.settings}
        onClick={openSettings}
      >
        <Icon name="gear" size={15} />
      </button>
    </header>
  );

  async function restore(id: string) {
    if (!sid) return;
    try {
      await invoke("restore_checkpoint", { sessionId: sid, id });
      await loadCheckpoints();
    } catch (e) {
      showError(String(e));
    }
  }
}

/** Git quick-panel: status/diff tabs + commit + branch create. */
function GitPanel({ sid }: { sid: string }) {
  const t = useT();
  const [tab, setTab] = useState<"status" | "diff">("status");
  const [statusText, setStatusText] = useState("");
  const [diffText, setDiffText] = useState("");
  const [msg, setMsg] = useState("");
  const [branch, setBranch] = useState("");
  const load = async () => {
    try {
      const [s, d] = await Promise.all([
        invoke<string>("git_status", { sessionId: sid }).catch(String),
        invoke<string>("git_diff", { sessionId: sid, staged: false }).catch(String),
      ]);
      setStatusText(s);
      setDiffText(d);
    } catch (e) {
      setStatusText(String(e));
    }
  };
  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sid]);
  return (
    <div className="absolute right-0 top-full z-40 mt-1 w-[360px] rounded-lg border border-border bg-popover p-2 shadow-xl">
      <div className="mb-1.5 flex items-center gap-1">
        <button
          type="button"
          className={`rounded-md px-2 py-0.5 text-[12px] ${tab === "status" ? "bg-muted text-foreground" : "text-muted-foreground"}`}
          onClick={() => setTab("status")}
        >
          {t.gitStatus}
        </button>
        <button
          type="button"
          className={`rounded-md px-2 py-0.5 text-[12px] ${tab === "diff" ? "bg-muted text-foreground" : "text-muted-foreground"}`}
          onClick={() => setTab("diff")}
        >
          {t.gitDiff}
        </button>
        <div className="flex-1" />
        <button
          type="button"
          className="text-muted-foreground hover:text-foreground"
          title={t.gitRefresh}
          onClick={() => void load()}
        >
          <Icon name="refresh" size={13} />
        </button>
      </div>
      <pre className="max-h-44 overflow-auto whitespace-pre-wrap rounded-md bg-muted p-2 text-[11.5px] text-foreground">
        {tab === "status" ? statusText || t.gitNotRepo : diffText || t.gitNotRepo}
      </pre>
      <div className="mt-1.5 flex gap-1">
        <input
          className="h-7 min-w-0 flex-1 rounded-md border border-input bg-transparent px-2 text-[12px] text-foreground placeholder:text-muted-foreground"
          placeholder={t.gitCommitMsg}
          value={msg}
          onChange={(e) => setMsg(e.target.value)}
        />
        <button
          type="button"
          className="rounded-md bg-primary px-2.5 text-[12px] font-medium text-primary-foreground hover:opacity-85"
          onClick={async () => {
            if (!msg.trim()) return;
            try {
              await invoke("git_commit", { sessionId: sid, message: msg, stageAll: true });
              setMsg("");
              await load();
            } catch (e) {
              showError(String(e));
            }
          }}
        >
          {t.gitCommit}
        </button>
      </div>
      <div className="mt-1 flex gap-1">
        <input
          className="h-7 min-w-0 flex-1 rounded-md border border-input bg-transparent px-2 text-[12px] text-foreground placeholder:text-muted-foreground"
          placeholder={t.gitNewBranch}
          value={branch}
          onChange={(e) => setBranch(e.target.value)}
        />
        <button
          type="button"
          className="rounded-md border border-border px-2.5 text-[12px] text-foreground hover:bg-muted"
          onClick={async () => {
            if (!branch.trim()) return;
            try {
              await invoke("git_create_branch", { sessionId: sid, name: branch });
              setBranch("");
              await load();
            } catch (e) {
              showError(String(e));
            }
          }}
        >
          {t.gitCreate}
        </button>
      </div>
    </div>
  );
}
