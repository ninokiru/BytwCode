import { cn } from "@/lib/utils";

/** Slim context-window meter: thin progress + percentage, full detail in
 * the tooltip (tokens in/out, cost, estimate vs limit). */
export function ContextMeter({
  promptTokens,
  completionTokens,
  cost,
  estTokens,
  limit,
  className,
  onClick,
}: {
  promptTokens: number;
  completionTokens: number;
  cost?: number;
  estTokens: number;
  limit: number;
  className?: string;
  onClick?: () => void;
}) {
  const pct = limit > 0 ? Math.min(100, Math.round((estTokens / limit) * 100)) : 0;
  const level = pct >= 90 ? "bg-destructive" : pct >= 70 ? "bg-warning" : "bg-foreground/50";
  return (
    <button
      type="button"
      onClick={onClick}
      title={`In/out: ${promptTokens} / ${completionTokens} · ~${estTokens}/${limit} tokens (${pct}%)${cost != null ? ` · $${cost.toFixed(2)}` : ""}`}
      className={cn(
        "inline-flex h-7 items-center gap-2 rounded-md px-2 text-[11.5px] text-muted-foreground transition-colors hover:bg-muted",
        className,
      )}
    >
      <span className="h-1 w-14 overflow-hidden rounded-full bg-border" aria-hidden="true">
        <span className={`block h-full ${level}`} style={{ width: `${pct}%` }} />
      </span>
      <span>{pct}%</span>
    </button>
  );
}
