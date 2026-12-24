import { cn } from "@/lib/utils";
import { Icon } from "@/components/Icon";

/** One checkpoint row inside the Agents tab: tool, summary and a restore
 * action. Restoring always goes through a Confirmation dialog upstream. */
export function CheckpointRow({
  tool,
  summary,
  createdAt,
  onRestore,
  restoreLabel,
}: {
  tool: string;
  summary: string;
  createdAt: string;
  onRestore: () => void;
  restoreLabel: string;
}) {
  return (
    <div className="flex items-center gap-2 rounded-md px-2 py-1.5 hover:bg-muted">
      <div className="min-w-0 flex-1">
        <div className="truncate text-[12.5px] text-foreground">{summary}</div>
        <div className="text-[11px] text-muted-foreground">
          {tool} · {createdAt.slice(0, 16).replace("T", " ")}
        </div>
      </div>
      <button
        type="button"
        onClick={onRestore}
        title={restoreLabel}
        className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
      >
        <Icon name="restore" size={13} />
      </button>
    </div>
  );
}

/** Subagent task row (running/queued/done states). */
export function AgentTaskRow({
  description,
  status,
  attempts,
}: {
  description: string;
  status: string;
  attempts?: number;
}) {
  const tone =
    status === "done"
      ? "text-success"
      : status === "failed"
        ? "text-destructive"
        : status === "running"
          ? "text-foreground"
          : "text-muted-foreground";
  return (
    <div className="flex items-center gap-2 rounded-md px-2 py-1.5">
      <span className={cn("h-1.5 w-1.5 shrink-0 rounded-full bg-current", tone)} />
      <span className="min-w-0 flex-1 truncate text-[12.5px] text-foreground" title={description}>
        {description}
      </span>
      <span className={cn("shrink-0 text-[11px]", tone)}>
        {status}
        {attempts && attempts > 1 ? ` ×${attempts}` : ""}
      </span>
    </div>
  );
}
