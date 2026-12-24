import { useEffect, useMemo, useRef, useState } from "react";
import { useStore, useT } from "@/store";
import { Mark } from "./Mark";
import { Icon } from "./Icon";
import type { Message } from "@/types";
import { MessageView, type ToolResults } from "./MessageView";
import { ToolCardFromStream } from "./ToolCard";
import { Composer, SuggestionChips } from "./Composer";
import { Markdown } from "./Markdown";
import { RestoreToTurnModal } from "./RestoreToTurnModal";
import { Reasoning } from "@/components/ai-elements/reasoning";

function collectResults(messages: Message[]): ToolResults {
  const map: ToolResults = {};
  for (const m of messages) {
    for (const b of m.blocks) {
      if (b.type === "tool_result") {
        map[b.tool_use_id] = { output: b.content, isError: b.is_error };
      }
    }
  }
  return map;
}

export function Chat() {
  const t = useT();
  const activeId = useStore((s) => s.activeId);
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const compacting = useStore((s) => s.compacting);
  const newSession = useStore((s) => s.newSession);
  const openSettings = useStore((s) => s.openSettings);
  const settings = useStore((s) => s.settings);
  const resumeTurn = useStore((s) => s.resumeTurn);

  // Find in timeline (Ctrl+F)
  const [findOpen, setFindOpen] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [findIdx, setFindIdx] = useState(0);
  const findInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setFindOpen(true);
        requestAnimationFrame(() => findInputRef.current?.focus());
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const busy =
    data?.status === "running" || data?.status === "waiting_permission" || compacting;
  const busyLabel = compacting ? t.compacting : t.thinking;

  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);

  // "Restore to this turn"
  const [restoreMsg, setRestoreMsg] = useState<Message | null>(null);
  const openRestore = (m: Message) => {
    if (!m.created_at) return;
    setRestoreMsg(m);
  };

  // NOTE: every hook runs before the early returns (React #310).
  const visible = (data?.session.messages ?? []).filter(
    (m) =>
      !(
        m.role === "user" &&
        m.blocks.every((b) => b.type === "tool_result") &&
        m.blocks.length > 0
      ),
  );

  const msgText = (m: Message): string =>
    m.blocks
      .map((b) =>
        b.type === "text"
          ? b.text
          : b.type === "tool_use"
            ? `[tool: ${b.name}]`
            : b.type === "tool_result"
              ? b.content
              : "",
      )
      .join("\n");
  const q = findQuery.trim().toLowerCase();
  const matchIds = useMemo(() => {
    if (!q) return [];
    return visible.filter((m) => msgText(m).toLowerCase().includes(q)).map((m) => m.id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visible, q]);
  const safeIdx = matchIds.length === 0 ? 0 : findIdx % matchIds.length;
  const results = useMemo(() => collectResults(data?.session.messages ?? []), [data?.session.messages]);

  useEffect(() => {
    if (!q || matchIds.length === 0) return;
    document
      .getElementById(`msg-${matchIds[safeIdx]}`)
      ?.scrollIntoView({ block: "center", behavior: "smooth" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [safeIdx, q, matchIds.length]);

  if (!activeId || !data) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-4 px-4">
        <Mark className="h-12 w-12" />
        <h1 className="text-2xl font-bold text-foreground">BytwCode</h1>
        <p className="text-[13px] text-muted-foreground">{t.pickFolderFirst}</p>
        <ol className="max-w-[380px] list-decimal space-y-1.5 pl-5 text-[13px] text-muted-foreground">
          <li>
            {settings && settings.providers.length > 0 ? (
              <span className="flex items-center gap-1.5 text-foreground">
                <Icon name="check" size={14} className="text-success" /> {t.step1done}
              </span>
            ) : (
              <>
                {t.step1}{" "}
                <button type="button" className="text-foreground underline underline-offset-2" onClick={openSettings}>
                  {t.settings}
                </button>
              </>
            )}
          </li>
          <li>{t.step2}</li>
          <li>{t.step3}</li>
        </ol>
        <button
          type="button"
          className="mt-1 inline-flex h-9 items-center gap-2 rounded-lg bg-primary px-4 text-[13.5px] font-semibold text-primary-foreground hover:opacity-85"
          onClick={() => void newSession()}
        >
          <Icon name="plus" size={15} />
          <span>{t.newChat}</span>
        </button>
      </div>
    );
  }

  if (visible.length === 0 && !data.stream) {
    return (
      <div className="flex flex-1 flex-col overflow-y-auto">
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-4 pt-6">
          <Mark className="h-10 w-10" />
          <h1 className="text-xl font-semibold text-foreground">{t.greeting}</h1>
        </div>
        <div className="pb-2">
          <Composer centered />
          <div className="pb-2">
            <SuggestionChips />
          </div>
        </div>
        {busy && (
          <div className="flex items-center justify-center gap-2 pb-3 text-[12.5px] text-muted-foreground">
            <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-foreground/60" />
            {busyLabel}
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {restoreMsg && activeId && (
        <RestoreToTurnModal
          session={activeId}
          message={restoreMsg}
          messages={visible}
          onClose={() => setRestoreMsg(null)}
        />
      )}
      {interrupted(data, busy) && (
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-warning/40 bg-warning/10 px-4 py-1.5">
          <span className="flex items-center gap-1.5 text-[12.5px] text-foreground">
            <Icon name="warn" size={13} /> {t.resumeTitle}
          </span>
          <button
            type="button"
            className="rounded-md bg-primary px-2.5 py-1 text-[12px] font-medium text-primary-foreground hover:opacity-85"
            onClick={() => void resumeTurn()}
          >
            {t.resumeBtn}
          </button>
        </div>
      )}

      {/* Find bar */}
      {findOpen && (
        <div className="flex shrink-0 items-center gap-2 border-b border-border px-4 py-1.5">
          <Icon name="search" size={13} className="text-muted-foreground" />
          <input
            ref={findInputRef}
            value={findQuery}
            onChange={(e) => setFindQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setFindOpen(false);
              if (e.key === "Enter") setFindIdx((i) => i + 1);
            }}
            placeholder={t.searchSessions}
            className="min-w-0 flex-1 bg-transparent text-[13px] text-foreground placeholder:text-muted-foreground focus:outline-none"
          />
          <span className="text-[11.5px] text-muted-foreground">
            {matchIds.length > 0 ? `${safeIdx + 1}/${matchIds.length}` : "0"}
          </span>
          <button
            type="button"
            aria-label={t.close}
            onClick={() => setFindOpen(false)}
            className="text-muted-foreground hover:text-foreground"
          >
            <Icon name="close" size={13} />
          </button>
        </div>
      )}

      {/* Thread */}
      <div
        ref={scroller}
        className="min-h-0 flex-1 overflow-y-auto"
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
        }}
      >
        <div className="mx-auto flex w-full max-w-[780px] flex-col gap-6 px-4 pb-4 pt-5">
          {visible.map((m, i) => {
            const dimmed = q !== "" && !matchIds.includes(m.id);
            const nextUser = visible.slice(i + 1).find((x) => x.role === "user");
            const canRestore =
              m.role === "user" && !busy && !!m.created_at && (!nextUser || !!nextUser.created_at);
            return (
              <div key={m.id} id={`msg-${m.id}`} className={dimmed ? "opacity-35" : undefined}>
                <div className="group">
                  <MessageView
                    message={m}
                    results={results}
                    onRestore={canRestore ? () => openRestore(m) : undefined}
                  />
                </div>
              </div>
            );
          })}

          {data.stream && (
            <div className="flex flex-col gap-2">
              <div className="flex items-center gap-2">
                <span className="flex h-[22px] w-[22px] items-center justify-center rounded-md bg-primary text-primary-foreground">
                  <Mark className="h-3.5 w-3.5" />
                </span>
                <span className="text-[13px] font-semibold text-foreground">BytwCode</span>
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-foreground/60" />
              </div>
              <div className="min-w-0 pl-[30px]">
                {data.stream.reasoning && (
                  <Reasoning text={data.stream.reasoning} streaming={!data.stream.text} />
                )}
                {data.stream.text && (
                  <div className="text-[14.5px] leading-[1.7] text-foreground">
                    <Markdown text={data.stream.text} />
                  </div>
                )}
                {data.stream.tools.map((tool) => (
                  <ToolCardFromStream key={tool.id} tool={tool} />
                ))}
              </div>
            </div>
          )}

          {busy && !data.stream && (
            <div className="flex items-center gap-2 pl-[30px] text-[12.5px] text-muted-foreground">
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-foreground/60" />
              {busyLabel}
            </div>
          )}
        </div>
      </div>

      {/* Deliverables */}
      {!busy && data.deliverables && data.deliverables.length > 0 && (
        <div className="mx-auto w-full max-w-[780px] px-4 pb-1">
          <div className="flex items-center gap-2 pb-1 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
            <Icon name="check" size={12} /> {t.deliverables}
          </div>
          <div className="flex flex-wrap gap-1.5">
            {data.deliverables.map((f, i) => (
              <span
                key={i}
                title={f.path}
                className="inline-flex max-w-[220px] items-center gap-1.5 rounded-md border border-border bg-card px-2 py-1 text-[11.5px] text-foreground"
              >
                <Icon name="file" size={11} className="shrink-0 text-muted-foreground" />
                <span className="truncate">{f.path.replace(/^.*[\\/]/, "")}</span>
                <em className="shrink-0 not-italic text-muted-foreground">{f.status}</em>
              </span>
            ))}
          </div>
        </div>
      )}
      <Composer />
    </div>
  );
}

function interrupted(data: { session: { messages: Message[] } } | undefined, busy: boolean): boolean {
  if (!data || busy) return false;
  const msgs = data.session.messages;
  const last = msgs[msgs.length - 1];
  if (!last || last.role !== "assistant") return false;
  const pending = last.blocks.filter((b) => b.type === "tool_use");
  if (pending.length === 0) return false;
  const answered = new Set(
    msgs.flatMap((m) =>
      m.blocks.filter((b) => b.type === "tool_result").map((b) => b.tool_use_id),
    ),
  );
  return pending.some((b) => !answered.has((b as { id: string }).id));
}
