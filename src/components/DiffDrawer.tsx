import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "./Icon";
import { useStore, useT } from "../store";
import type { CheckpointMeta } from "../types";

interface Props {
  onClose: () => void;
}

export function DiffDrawer({ onClose }: Props) {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const [tab, setTab] = useState<"diff" | "status" | "files">("diff");
  const [diffText, setDiffText] = useState("");
  const [statusText, setStatusText] = useState("");
  const [files, setFiles] = useState<{ path: string; tool: string }[]>([]);
  const [loading, setLoading] = useState(false);

  const load = async () => {
    if (!activeId) return;
    setLoading(true);
    try {
      const [d, s, cps] = await Promise.all([
        invoke<string>("git_diff", { sessionId: activeId, staged: false }).catch((e) => String(e)),
        invoke<string>("git_status", { sessionId: activeId }).catch((e) => String(e)),
        invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: activeId }).catch(() => []),
      ]);
      setDiffText(d);
      setStatusText(s);
      const map = new Map<string, { path: string; tool: string }>();
      for (const c of cps) {
        for (const p of c.paths) {
          if (!map.has(p.path)) map.set(p.path, { path: p.path, tool: c.tool });
        }
      }
      setFiles([...map.values()]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, [activeId]);

  const diffLines = diffText ? diffText.split("\n") : [];

  return (
    <aside className="diff-drawer" aria-label={t.gitDiff}>
      <div className="diff-drawer-head">
        <div className="diff-drawer-tabs">
          <button
            type="button"
            className={tab === "diff" ? "active" : ""}
            onClick={() => setTab("diff")}
          >
            Diff
          </button>
          <button
            type="button"
            className={tab === "status" ? "active" : ""}
            onClick={() => setTab("status")}
          >
            Status
          </button>
          <button
            type="button"
            className={tab === "files" ? "active" : ""}
            onClick={() => setTab("files")}
          >
            Files ({files.length})
          </button>
        </div>
        <div className="diff-drawer-actions">
          <button
            type="button"
            className={`icon-btn small${loading ? " spinning" : ""}`}
            onClick={() => void load()}
            title={t.gitRefresh}
          >
            <Icon name="refresh" size={13} />
          </button>
          <button type="button" className="icon-btn small" onClick={onClose} title={t.close}>
            <Icon name="close" size={14} />
          </button>
        </div>
      </div>

      <div className="diff-drawer-body">
        {tab === "diff" && (
          <div className="diff-code">
            {diffLines.length === 0 || !diffText.trim() ? (
              <div className="diff-empty">No unstaged changes</div>
            ) : (
              diffLines.map((line, i) => {
                let cls = "diff-line";
                if (line.startsWith("+") && !line.startsWith("+++")) cls += " add";
                else if (line.startsWith("-") && !line.startsWith("---")) cls += " del";
                else if (line.startsWith("@@")) cls += " hunk";
                else if (line.startsWith("diff --git") || line.startsWith("index ")) cls += " meta";
                return (
                  <div key={i} className={cls}>
                    {line || " "}
                  </div>
                );
              })
            )}
          </div>
        )}

        {tab === "status" && (
          <pre className="diff-status-pre">{statusText || t.gitNotRepo}</pre>
        )}

        {tab === "files" && (
          <div className="diff-files-list">
            {files.length === 0 && <div className="diff-empty">No modified files yet</div>}
            {files.map((f) => {
              const name = f.path.replace(/^.*[\\/]/, "");
              const dir = f.path.slice(0, Math.max(0, f.path.length - name.length));
              return (
                <div className="diff-file-row" key={f.path} title={f.path}>
                  <Icon name="file" size={13} />
                  <span className="diff-file-name">{name}</span>
                  <span className="diff-file-dir">{dir}</span>
                  <span className="diff-file-tool">{f.tool}</span>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </aside>
  );
}
