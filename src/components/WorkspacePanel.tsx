import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useStore, useT, showError } from "@/store";
import { Icon } from "./Icon";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Confirmation } from "@/components/ai-elements/confirmation";
import { CheckpointRow, AgentTaskRow } from "@/components/ai-elements/checkpoint";
import type { CheckpointMeta } from "@/types";

/** Unified right-hand inspector: Diff · Files · Agents (+ checkpoints and a
 * localhost-only Preview). Replaces DiffDrawer + AgentWorkspace. */
export function WorkspacePanel({
  onClose,
  defaultTab = "diff",
}: {
  onClose: () => void;
  defaultTab?: "diff" | "files";
}) {
  const t = useT();
  const [tab, setTab] = useState<string>(defaultTab);
  return (
    <div className="flex h-full flex-col">
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-border px-2">
        <Tabs value={tab} onValueChange={setTab}>
          <TabsList>
            <TabsTrigger value="diff">{t.gitDiff}</TabsTrigger>
            <TabsTrigger value="files">{t.workspaceFiles}</TabsTrigger>
            <TabsTrigger value="agents">{t.workspaceAgents}</TabsTrigger>
            <TabsTrigger value="preview">{t.workspacePreview}</TabsTrigger>
          </TabsList>
        </Tabs>
        <button
          type="button"
          aria-label={t.close}
          onClick={onClose}
          className="mr-1 text-muted-foreground hover:text-foreground"
        >
          <Icon name="close" size={14} />
        </button>
      </div>
      {tab === "diff" && <DiffTab />}
      {tab === "files" && <FilesTab />}
      {tab === "agents" && <AgentsTab />}
      {tab === "preview" && <PreviewTab />}
    </div>
  );
}

function DiffTab() {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const [staged, setStaged] = useState(false);
  const [diffText, setDiffText] = useState("");
  const [statusText, setStatusText] = useState("");
  const [msg, setMsg] = useState("");
  const [loading, setLoading] = useState(false);

  const load = async () => {
    if (!activeId) return;
    setLoading(true);
    try {
      const [d, s] = await Promise.all([
        invoke<string>("git_diff", { sessionId: activeId, staged }).catch((e) => String(e)),
        invoke<string>("git_status", { sessionId: activeId }).catch((e) => String(e)),
      ]);
      setDiffText(d);
      setStatusText(s);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeId, staged]);

  const lines = diffText ? diffText.split("\n") : [];

  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-border px-2 py-1.5">
        <button
          type="button"
          className={`rounded-md px-2 py-0.5 text-[12px] ${!staged ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted"}`}
          onClick={() => setStaged(false)}
        >
          {t.diffUnstaged}
        </button>
        <button
          type="button"
          className={`rounded-md px-2 py-0.5 text-[12px] ${staged ? "bg-muted text-foreground" : "text-muted-foreground hover:bg-muted"}`}
          onClick={() => setStaged(true)}
        >
          {t.diffStaged}
        </button>
        <div className="flex-1" />
        <Button variant="ghost" size="icon" onClick={() => void load()} title={t.gitRefresh}>
          <Icon name="refresh" size={13} className={loading ? "animate-spin" : undefined} />
        </Button>
      </div>
      <ScrollArea className="min-h-0 flex-1">
        <div className="p-2 font-mono text-[12px] leading-[1.5]">
          {lines.length === 0 || !diffText.trim() ? (
            <div className="py-8 text-center text-[12.5px] text-muted-foreground">{t.diffEmpty}</div>
          ) : (
            lines.map((line, i) => {
              let cls = "text-muted-foreground";
              if (line.startsWith("+") && !line.startsWith("+++")) {
                cls = "bg-[var(--diff-add)] text-[var(--diff-add-fg)]";
              } else if (line.startsWith("-") && !line.startsWith("---")) {
                cls = "bg-[var(--diff-del)] text-[var(--diff-del-fg)]";
              } else if (line.startsWith("@@")) {
                cls = "text-foreground font-semibold";
              } else if (line.startsWith("diff --git") || line.startsWith("index ")) {
                cls = "text-muted-foreground font-semibold";
              }
              return (
                <div key={i} className={`whitespace-pre-wrap break-all px-2 py-px ${cls}`}>
                  {line || " "}
                </div>
              );
            })
          )}
        </div>
      </ScrollArea>
      <div className="shrink-0 border-t border-border p-2">
        <div className="flex gap-1.5">
          <Input
            placeholder={t.gitCommitMsg}
            value={msg}
            onChange={(e) => setMsg(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && msg.trim()) void commit();
            }}
          />
          <Button onClick={() => void commit()} disabled={!msg.trim()}>
            {t.gitCommit}
          </Button>
        </div>
        <div className="mt-1 text-[11px] text-muted-foreground">{statusText.split("\n")[0]}</div>
      </div>
    </div>
  );

  async function commit() {
    if (!activeId || !msg.trim()) return;
    try {
      await invoke("git_commit", { sessionId: activeId, message: msg, stageAll: !staged });
      setMsg("");
      await load();
    } catch (e) {
      showError(String(e));
    }
  }
}

/* ── Files tab: fuzzy explorer + read-only viewer ── */
function FilesTab() {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const cwd = useStore((s) => (activeId ? s.data[activeId]?.session.cwd : ""));
  const [query, setQuery] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [viewing, setViewing] = useState<string | null>(null);
  const [content, setContent] = useState("");
  const [fileLoading, setFileLoading] = useState(false);
  const reqRef = useRef(0);

  useEffect(() => {
    let alive = true;
    const run = async () => {
      if (!cwd) {
        setFiles([]);
        return;
      }
      setLoading(true);
      try {
        const list = await invoke<string[]>("suggest_files", { cwd, query });
        if (alive) setFiles(list);
      } catch {
        if (alive) setFiles([]);
      } finally {
        if (alive) setLoading(false);
      }
    };
    const timer = setTimeout(run, 150);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [cwd, query]);

  const openFile = async (rel: string) => {
    if (!cwd) return;
    const reqId = ++reqRef.current;
    setViewing(rel);
    setFileLoading(true);
    setContent("");
    try {
      const text = await invoke<string>("read_workspace_file", { cwd, relPath: rel });
      if (reqRef.current === reqId) setContent(text);
    } catch (e) {
      if (reqRef.current === reqId) setContent(String(e));
    } finally {
      if (reqRef.current === reqId) setFileLoading(false);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="shrink-0 border-b border-border p-2">
        <Input placeholder={t.searchFiles} value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <ScrollArea className="min-h-0 flex-1 p-1.5">
        {viewing ? (
          <div className="flex h-full flex-col">
            <div className="flex items-center gap-2 pb-1.5">
              <Button variant="ghost" size="sm" onClick={() => setViewing(null)}>
                <Icon name="chevDown" size={12} className="rotate-90" /> {t.back}
              </Button>
              <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-muted-foreground" title={viewing}>
                {viewing}
              </span>
              {fileLoading && <span className="text-[11px] text-muted-foreground">…</span>}
            </div>
            <pre className="whitespace-pre-wrap break-all rounded-lg border border-border bg-muted p-2.5 font-mono text-[12px] leading-relaxed text-foreground">
              {content}
            </pre>
          </div>
        ) : (
          <>
            {files.length === 0 && !loading && (
              <div className="py-8 text-center text-[12.5px] text-muted-foreground">{t.noResults}</div>
            )}
            {files.map((f) => (
              <button
                key={f}
                type="button"
                className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-muted"
                onClick={() => void openFile(f)}
              >
                <Icon name="file" size={13} className="shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1 truncate text-[12.5px] text-foreground" title={f}>
                  {f}
                </span>
              </button>
            ))}
          </>
        )}
      </ScrollArea>
    </div>
  );
}

/* ── Agents tab: subagent tasks + checkpoints with confirm-on-restore ── */
function AgentsTab() {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (activeId ? s.data[activeId] : undefined));
  const [checkpoints, setCheckpoints] = useState<CheckpointMeta[]>([]);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const cpReqRef = useRef(0);

  const loadCheckpoints = async () => {
    if (!activeId) {
      setCheckpoints([]);
      return;
    }
    const reqId = ++cpReqRef.current;
    try {
      const list = await invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: activeId });
      if (cpReqRef.current === reqId) setCheckpoints(list);
    } catch {
      if (cpReqRef.current === reqId) setCheckpoints([]);
    }
  };

  const [tasks, setTasks] = useState<Record<string, { status: string; description: string; attempts: number }>>({});

  useEffect(() => {
    void loadCheckpoints();
    if (!activeId) return;
    invoke<{ id: string; status: string; description: string; attempts: number }[]>(
      "task_list_for_session",
      { sessionId: activeId },
    )
      .then((list) => {
        const map: Record<string, { status: string; description: string; attempts: number }> = {};
        for (const item of list) map[item.id] = item;
        setTasks(map);
      })
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeId, data?.status]);

  const restore = async (id: string) => {
    if (!activeId) return;
    try {
      setCheckpoints(await invoke<CheckpointMeta[]>("restore_checkpoint", { sessionId: activeId, id }));
    } catch (e) {
      showError(String(e));
    }
  };

  const taskRows = Object.entries(tasks);
  const confirmCp = checkpoints.find((c) => c.id === confirmId);

  return (
    <div className="flex h-full flex-col">
      <ScrollArea className="min-h-0 flex-1 p-2">
        <div className="pb-1 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
          {t.workspaceAgents}
        </div>
        {taskRows.length === 0 && (
          <div className="px-2 py-1 text-[12px] text-muted-foreground">{t.noTasks}</div>
        )}
        {taskRows.map(([id, task]) => (
          <AgentTaskRow
            key={id}
            description={task.description}
            status={task.status}
            attempts={task.attempts}
          />
        ))}
        <div className="pb-1 pt-3 text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
          {t.checkpointsTitle}
        </div>
        {checkpoints.length === 0 && (
          <div className="px-2 py-1 text-[12px] text-muted-foreground">{t.restoreNone}</div>
        )}
        {checkpoints.map((c) => (
          <CheckpointRow
            key={c.id}
            tool={c.tool}
            summary={c.summary}
            createdAt={c.created_at}
            onRestore={() => setConfirmId(c.id)}
            restoreLabel={t.checkpointRestore}
          />
        ))}
      </ScrollArea>
      <Confirmation
        open={!!confirmId}
        onOpenChange={(v) => !v && setConfirmId(null)}
        icon="restore"
        title={t.checkpointRestore}
        description={t.restoreSubtitle}
        items={confirmCp?.paths.map((p) => ({
          label: p.path,
          hint: p.existed ? t.restoreRevert : t.restoreDelete,
        }))}
        confirmLabel={t.restoreConfirm}
        cancelLabel={t.cancel}
        onConfirm={() => {
          if (confirmId) void restore(confirmId);
          setConfirmId(null);
        }}
      />
    </div>
  );
}

/* ── Preview tab: strictly localhost iframe ── */
function isSafePreviewUrl(u: string): boolean {
  try {
    const url = new URL(u);
    return (
      (url.protocol === "http:" || url.protocol === "https:") &&
      (url.hostname === "localhost" || url.hostname === "127.0.0.1")
    );
  } catch {
    return false;
  }
}

function PreviewTab() {
  const t = useT();
  const [url, setUrl] = useState("http://localhost:5173");
  const [key, setKey] = useState(0);
  const safe = isSafePreviewUrl(url);
  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center gap-1.5 border-b border-border p-2">
        <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="http://localhost:5173" />
        <Button variant="outline" onClick={() => setKey((k) => k + 1)} title={t.gitRefresh}>
          <Icon name="refresh" size={13} />
        </Button>
      </div>
      {safe ? (
        <iframe key={key} src={url.trim()} className="min-h-0 flex-1 bg-white" sandbox="allow-scripts allow-forms" />
      ) : (
        <div className="flex flex-1 items-center justify-center p-4 text-center text-[12.5px] text-muted-foreground">
          {t.previewLocalOnly}
        </div>
      )}
    </div>
  );
}
