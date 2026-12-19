import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "./Icon";
import { useStore, useT, showError } from "../store";
import { fmtTokens, fmtCost } from "../utils/format";
import type { CheckpointMeta } from "../types";

function isSafePreviewUrl(raw: string): boolean {
  try {
    const u = new URL(raw.trim());
    if (u.protocol !== "http:") return false;
    if (u.hostname !== "localhost" && u.hostname !== "127.0.0.1") return false;
    if (u.port) {
      const p = Number(u.port);
      if (!Number.isInteger(p) || p < 1 || p > 65535) return false;
    }
    return true;
  } catch {
    return false;
  }
}

interface Props {
  onClose: () => void;
  onOpenDiff: () => void;
}

export function AgentWorkspace({ onClose, onOpenDiff }: Props) {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const sessions = useStore((s) => s.sessions);
  const sessionData = useStore((s) => s.data);
  const selectSession = useStore((s) => s.selectSession);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const selectedAgent = useStore((s) => s.selectedAgent);
  const selectedModel = useStore((s) => s.selectedModel);
  const settings = useStore((s) => s.settings);
  const changeCwd = useStore((s) => s.changeCwd);
  const compact = useStore((s) => s.compact);
  const revokeGrant = useStore((s) => s.revokeGrant);
  const openSettings = useStore((s) => s.openSettings);

  const [tab, setTab] = useState<"overview" | "agents" | "files" | "preview">("overview");
  const [previewUrl, setPreviewUrl] = useState("http://localhost:5173");
  const [previewKey, setPreviewKey] = useState(0);
  const [checkpoints, setCheckpoints] = useState<CheckpointMeta[]>([]);
  const [fileQuery, setFileQuery] = useState("");
  const [explorerFiles, setExplorerFiles] = useState<string[]>([]);
  const [explorerLoading, setExplorerLoading] = useState(false);
  const [viewingFile, setViewingFile] = useState<string | null>(null);
  const [fileContent, setFileContent] = useState("");
  const [fileLoading, setFileLoading] = useState(false);
  const [copied, setCopied] = useState(false);
  const fileReqRef = useRef(0);
  const explorerReqRef = useRef(0);
  const cpReqRef = useRef(0);

  const openFile = async (rel: string) => {
    if (!cwd) return;
    const reqId = ++fileReqRef.current;
    setViewingFile(rel);
    setFileLoading(true);
    setFileContent("");
    try {
      const content = await invoke<string>("read_workspace_file", { cwd, relPath: rel });
      if (fileReqRef.current === reqId) setFileContent(content);
    } catch (e) {
      if (fileReqRef.current === reqId) setFileContent(String(e));
    } finally {
      if (fileReqRef.current === reqId) setFileLoading(false);
    }
  };

  const loadCheckpoints = async () => {
    const reqId = ++cpReqRef.current;
    if (!activeId) {
      setCheckpoints([]);
      return;
    }
    try {
      const list = await invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: activeId });
      if (cpReqRef.current === reqId) setCheckpoints(list);
    } catch {
      if (cpReqRef.current === reqId) setCheckpoints([]);
    }
  };

  useEffect(() => {
    void loadCheckpoints();
  }, [activeId, data?.status]);

  const restore = async (id: string) => {
    if (!activeId) return;
    try {
      setCheckpoints(await invoke<CheckpointMeta[]>("restore_checkpoint", { sessionId: activeId, id }));
    } catch (e) {
      showError(String(e));
    }
  };

  const todos = data?.session.todos ?? [];
  const doneTodos = todos.filter((x) => x.status === "completed").length;
  const todoPct = todos.length > 0 ? Math.round((doneTodos / todos.length) * 100) : 0;

  const grants = data?.session.grants ?? [];
  const usage = data?.session.usage;
  const ctxLimit = settings?.context_limit || 128000;
  let estChars = 0;
  let estImages = 0;
  for (const m of data?.session.messages ?? []) {
    for (const b of m.blocks) {
      if (b.type === "text") estChars += b.text.length;
      else if (b.type === "thinking") estChars += b.thinking.length;
      else if (b.type === "tool_result") estChars += b.content.length;
      else if (b.type === "tool_use") estChars += JSON.stringify(b.input ?? "").length + b.name.length;
      else if (b.type === "image") estImages += 1;
    }
  }
  const estCtx = Math.round(estChars / 3.5) + estImages * 1600;
  const ctxPct = Math.min(100, Math.round((estCtx / ctxLimit) * 100));

  const cwd = data?.session.cwd ?? "";
  const folder = cwd ? cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() : "—";
  const status = data?.status ?? "idle";

  const loadExplorer = async (q: string) => {
    const reqId = ++explorerReqRef.current;
    if (!cwd) {
      setExplorerFiles([]);
      return;
    }
    setExplorerLoading(true);
    try {
      const list = await invoke<string[]>("suggest_files", { cwd, query: q });
      if (explorerReqRef.current === reqId) setExplorerFiles(list);
    } catch {
      if (explorerReqRef.current === reqId) setExplorerFiles([]);
    } finally {
      if (explorerReqRef.current === reqId) setExplorerLoading(false);
    }
  };

  useEffect(() => {
    if (tab !== "files") return;
    const timer = setTimeout(() => void loadExplorer(fileQuery), 180);
    return () => clearTimeout(timer);
  }, [tab, fileQuery, cwd]);

  const uniqueFiles = [
    ...new Map(checkpoints.flatMap((c) => c.paths).map((p) => [p.path, p])).values(),
  ];

  return (
    <aside className="aw-panel" aria-label="Agent Workspace">
      <div className="aw-head">
        <div className="aw-tabs">
          <button
            type="button"
            className={tab === "overview" ? "active" : ""}
            onClick={() => setTab("overview")}
          >
            Overview
          </button>
          <button
            type="button"
            className={tab === "agents" ? "active" : ""}
            onClick={() => setTab("agents")}
          >
            Sessions
          </button>
          <button
            type="button"
            className={tab === "files" ? "active" : ""}
            onClick={() => setTab("files")}
          >
            Files
          </button>
          <button
            type="button"
            className={tab === "preview" ? "active" : ""}
            onClick={() => setTab("preview")}
          >
            Preview
          </button>
        </div>
        <div className="aw-head-actions">
          <button
            type="button"
            className="icon-btn small"
            onClick={() => {
              if (tab === "preview") setPreviewKey((k) => k + 1);
              else void loadCheckpoints();
            }}
            title="Refresh"
          >
            <Icon name="refresh" size={13} />
          </button>
          <button type="button" className="icon-btn small" onClick={onClose} title={t.close}>
            <Icon name="close" size={14} />
          </button>
        </div>
      </div>

      <div className="aw-body">
        {tab === "agents" && (
          <section className="aw-card">
            <div className="aw-card-head">
              <span>Parallel sessions</span>
              <span className="aw-count">{sessions.length}</span>
            </div>
            <div className="aw-agents-list">
              {sessions.slice(0, 15).map((s) => {
                const st = sessionData[s.id]?.status ?? "idle";
                const active = s.id === activeId;
                return (
                  <button
                    key={s.id}
                    type="button"
                    className={`aw-agent-row${active ? " active" : ""}`}
                    onClick={() => void selectSession(s.id)}
                  >
                    <span className={`aw-agent-dot ${st}`} />
                    <span className="aw-agent-title">{s.title}</span>
                    <span className="aw-agent-state">{st === "running" ? "Run" : st === "waiting_permission" ? "Wait" : "Idle"}</span>
                  </button>
                );
              })}
            </div>
          </section>
        )}

        {tab === "files" && (
          <section className="aw-card">
            {viewingFile ? (
              <>
                <div className="aw-viewer-head">
                  <button
                    type="button"
                    className="aw-link"
                    onClick={() => setViewingFile(null)}
                  >
                    ← Back
                  </button>
                  <span className="aw-mono aw-file-rel" title={viewingFile}>
                    {viewingFile.split("/").pop()}
                  </span>
                  <button
                    type="button"
                    className="icon-btn small"
                    title="Copy"
                    onClick={async () => {
                      try {
                        if (!navigator.clipboard) throw new Error("Clipboard unavailable");
                        await navigator.clipboard.writeText(fileContent);
                        setCopied(true);
                        setTimeout(() => setCopied(false), 1500);
                      } catch {
                        showError("Failed to copy to clipboard.");
                      }
                    }}
                  >
                    <Icon name={copied ? "check" : "copy"} size={12} />
                  </button>
                </div>
                {fileLoading ? (
                  <div className="aw-empty">Reading file...</div>
                ) : (
                  <div className="aw-viewer-code aw-viewer-numbered">
                    {fileContent.split("\n").map((line, i) => (
                      <div className="aw-code-row" key={i}>
                        <span className="aw-line-num">{i + 1}</span>
                        <span className="aw-line-text">{line || " "}</span>
                      </div>
                    ))}
                  </div>
                )}
              </>
            ) : (
              <>
                <div className="aw-card-head">
                  <span>Workspace files</span>
                  <span className="aw-count">{explorerFiles.length}</span>
                </div>
                <div className="aw-explorer-search">
                  <Icon name="search" size={12} />
                  <input
                    value={fileQuery}
                    onChange={(e) => setFileQuery(e.target.value)}
                    placeholder="Filter files..."
                  />
                </div>
                {explorerLoading ? (
                  <div className="aw-empty">Loading files...</div>
                ) : explorerFiles.length === 0 ? (
                  <div className="aw-empty">No matching files</div>
                ) : (
                  <div className="aw-file-list">
                    {Object.entries(
                      explorerFiles.reduce<Record<string, string[]>>((acc, rel) => {
                        const slash = rel.lastIndexOf("/");
                        const dir = slash >= 0 ? rel.slice(0, slash) : ".";
                        (acc[dir] ??= []).push(rel);
                        return acc;
                      }, {}),
                    ).map(([dir, list]) => (
                      <div className="aw-folder-group" key={dir}>
                        <div className="aw-folder-label" title={dir}>
                          <Icon name="folder" size={11} />
                          <span>{dir}</span>
                        </div>
                        {list.map((rel) => {
                          const name = rel.split("/").pop() ?? rel;
                          return (
                            <button
                              type="button"
                              className="aw-file-item aw-file-btn aw-tree-file"
                              key={rel}
                              title={rel}
                              onClick={() => void openFile(rel)}
                            >
                              <Icon name="file" size={12} />
                              <span className="aw-mono aw-file-rel">{name}</span>
                            </button>
                          );
                        })}
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}
          </section>
        )}

        {tab === "preview" && (
          <section className="aw-preview-wrap">
            <div className="aw-preview-bar">
              <input
                value={previewUrl}
                onChange={(e) => setPreviewUrl(e.target.value)}
                placeholder="http://localhost:5173"
              />
              <button
                type="button"
                className="icon-btn small"
                onClick={() => setPreviewKey((k) => k + 1)}
                title="Reload"
              >
                <Icon name="refresh" size={13} />
              </button>
            </div>
            {isSafePreviewUrl(previewUrl) ? (
              <iframe
                key={previewKey}
                src={previewUrl.trim()}
                title="Browser Preview"
                className="aw-preview-frame"
                sandbox="allow-scripts allow-same-origin allow-forms"
              />
            ) : (
              <div className="aw-empty">
                Only local preview URLs are allowed (http://localhost or http://127.0.0.1 with optional valid port).
              </div>
            )}
          </section>
        )}

        {tab === "overview" && (
          <>
        {/* Session Overview */}
        <section className="aw-card">
          <div className="aw-card-head">
            <span>Session</span>
            <span className={`aw-status-pill ${status}`}>
              {status === "running"
                ? t.running
                : status === "waiting_permission"
                  ? t.waitingApproval
                  : "Idle"}
            </span>
          </div>
          <div className="aw-kv">
            <span className="aw-k">Mode</span>
            <span className="aw-v aw-mono">{selectedAgent}</span>
          </div>
          <div className="aw-kv">
            <span className="aw-k">Model</span>
            <span className="aw-v aw-mono" title={selectedModel ? `${selectedModel.provider}/${selectedModel.model}` : ""}>
              {selectedModel?.model || "—"}
            </span>
          </div>
          <div className="aw-kv">
            <span className="aw-k">Folder</span>
            <button type="button" className="aw-link" onClick={() => void changeCwd()} title={cwd}>
              <Icon name="folder" size={12} />
              <span>{folder}</span>
            </button>
          </div>
          {usage && (
            <div className="aw-ctx-wrap">
              <div className="aw-ctx-meta">
                <span>Est. context {ctxPct}%</span>
                <span className="aw-mono">~{fmtTokens(estCtx)} / {fmtTokens(ctxLimit)} · {fmtCost(usage.cost_usd)}</span>
              </div>
              <div className="aw-bar">
                <div
                  className={`aw-bar-fill${ctxPct >= 90 ? " high" : ctxPct >= 70 ? " warn" : ""}`}
                  style={{ width: `${ctxPct}%` }}
                />
              </div>
            </div>
          )}
        </section>

        {/* Quick Actions */}
        <section className="aw-card">
          <div className="aw-card-head">
            <span>Quick actions</span>
          </div>
          <div className="aw-actions-grid">
            <button type="button" className="aw-action-btn" onClick={onOpenDiff}>
              <Icon name="file" size={13} />
              <span>Open Diff</span>
            </button>
            <button type="button" className="aw-action-btn" onClick={() => void compact()} disabled={!activeId}>
              <Icon name="rewind" size={13} />
              <span>/compact</span>
            </button>
            <button type="button" className="aw-action-btn" onClick={() => void changeCwd()} disabled={!activeId}>
              <Icon name="folder" size={13} />
              <span>Folder</span>
            </button>
            <button type="button" className="aw-action-btn" onClick={openSettings}>
              <Icon name="gear" size={13} />
              <span>{t.settings}</span>
            </button>
          </div>
        </section>

        {/* Agent Todos */}
        <section className="aw-card">
          <div className="aw-card-head">
            <span>Tasks</span>
            <span className="aw-count">{doneTodos}/{todos.length}</span>
          </div>
          {todos.length === 0 ? (
            <div className="aw-empty">No active tasks</div>
          ) : (
            <>
              <div className="aw-bar" style={{ marginBottom: 8 }}>
                <div className="aw-bar-fill" style={{ width: `${todoPct}%` }} />
              </div>
              <ul className="aw-todo-list">
                {todos.map((item, idx) => (
                  <li key={idx} className={`aw-todo-item ${item.status}`}>
                    <span className="aw-todo-dot" />
                    <span className="aw-todo-text">{item.content}</span>
                  </li>
                ))}
              </ul>
            </>
          )}
        </section>

        {/* Changed Files */}
        <section className="aw-card">
          <div className="aw-card-head">
            <span>Files touched</span>
            <span className="aw-count">{uniqueFiles.length}</span>
          </div>
          {uniqueFiles.length === 0 ? (
            <div className="aw-empty">No files modified yet</div>
          ) : (
            <div className="aw-file-list">
              {uniqueFiles.slice(0, 12).map((p) => {
                const name = p.path.replace(/^.*[\\/]/, "");
                return (
                  <div className="aw-file-item" key={p.path} title={p.path}>
                    <Icon name="file" size={12} />
                    <span>{name}</span>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        {/* Checkpoints */}
        <section className="aw-card">
          <div className="aw-card-head">
            <span>{t.checkpointsTitle}</span>
            <span className="aw-count">{checkpoints.length}</span>
          </div>
          {checkpoints.length === 0 ? (
            <div className="aw-empty">{t.checkpointEmpty}</div>
          ) : (
            <div className="aw-cp-list">
              {checkpoints.slice(0, 6).map((c) => (
                <div className="aw-cp-row" key={c.id}>
                  <div className="aw-cp-info" title={c.summary}>
                    <span className="aw-mono">{c.tool}</span>
                    <span className="aw-muted">
                      {new Date(c.created_at).toLocaleTimeString()} · {c.paths.length}f
                    </span>
                  </div>
                  <button
                    type="button"
                    className="icon-btn small danger"
                    title={t.checkpointRestore}
                    onClick={() => void restore(c.id)}
                  >
                    <Icon name="restore" size={13} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* Grants */}
        {grants.length > 0 && (
          <section className="aw-card">
            <div className="aw-card-head">
              <span>{t.grantsTitle}</span>
              <button type="button" className="aw-text-btn" onClick={() => void revokeGrant()}>
                {t.revokeAll}
              </button>
            </div>
            <div className="aw-grant-list">
              {grants.map((g) => (
                <div className="aw-grant-row" key={g}>
                  <span className="aw-mono" title={g}>{g}</span>
                  <button
                    type="button"
                    className="icon-btn small danger"
                    onClick={() => void revokeGrant(g)}
                    title={t.revokeAll}
                  >
                    <Icon name="close" size={12} />
                  </button>
                </div>
              ))}
            </div>
          </section>
        )}
          </>
        )}
      </div>
    </aside>
  );
}
