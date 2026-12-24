import { useEffect } from "react";
import { useStore, useT } from "@/store";
import { Button } from "@/components/ui/button";
import { Icon } from "./Icon";
import { fmtTokens, fmtCost, fmtTime } from "@/utils/format";
import type { ModelUsage, SessionUsage } from "@/types";

function StatTile({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex-1 rounded-lg border border-border bg-muted p-3">
      <div className="text-[15px] font-semibold text-foreground">{value}</div>
      <div className="text-[11.5px] text-muted-foreground">{label}</div>
    </div>
  );
}

function BreakTable({ rows }: { rows: { key: string; mu: ModelUsage }[] }) {
  const t = useT();
  if (rows.length === 0) return <div className="py-2 text-[12.5px] text-muted-foreground">{t.usageNoData}</div>;
  return (
    <div className="overflow-hidden rounded-lg border border-border">
      <table className="w-full text-[12.5px]">
        <thead>
          <tr className="bg-muted text-left text-muted-foreground">
            <th className="px-2.5 py-1.5 font-medium" />
            <th className="px-2.5 py-1.5 font-medium">{t.usageReq}</th>
            <th className="px-2.5 py-1.5 font-medium">{t.usageIn}</th>
            <th className="px-2.5 py-1.5 font-medium">{t.usageOut}</th>
            <th className="px-2.5 py-1.5 font-medium">{t.usageCost}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(({ key, mu }) => (
            <tr key={key} className="border-t border-border">
              <td className="max-w-[180px] truncate px-2.5 py-1.5 text-foreground">{key}</td>
              <td className="px-2.5 py-1.5 text-muted-foreground">{mu.requests}</td>
              <td className="px-2.5 py-1.5 text-muted-foreground">{fmtTokens(mu.prompt_tokens)}</td>
              <td className="px-2.5 py-1.5 text-muted-foreground">{fmtTokens(mu.completion_tokens)}</td>
              <td className="px-2.5 py-1.5 text-muted-foreground">{fmtCost(mu.cost_usd)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function UsageModal() {
  const t = useT();
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const closeUsage = useStore((s) => s.closeUsage);
  const usage: SessionUsage | undefined = data?.session.usage;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeUsage();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [closeUsage]);

  if (!usage) return null;

  const requests = usage.requests ?? 0;
  const byModel = Object.entries(usage.by_model ?? {}).sort(
    (a, b) => (b[1].cost_usd ?? 0) - (a[1].cost_usd ?? 0),
  );
  const byDay = Object.entries(usage.by_day ?? {}).sort((a, b) => (a[0] < b[0] ? 1 : -1));
  const recent = usage.recent ?? [];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4" onClick={closeUsage}>
      <div
        className="flex max-h-[86vh] w-[560px] max-w-[95vw] flex-col gap-3 overflow-y-auto rounded-xl border border-border bg-card p-4 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Icon name="checklist" size={16} />
            <span className="text-sm font-semibold text-foreground">{t.usageTitle}</span>
          </div>
          <button
            type="button"
            aria-label={t.close}
            onClick={closeUsage}
            className="text-muted-foreground hover:text-foreground"
          >
            <Icon name="close" size={15} />
          </button>
        </div>

        <div className="flex gap-2">
          <StatTile label={t.usageReq} value={String(requests)} />
          <StatTile label={t.usageIn} value={fmtTokens(usage.prompt_tokens)} />
          <StatTile label={t.usageOut} value={fmtTokens(usage.completion_tokens)} />
          <StatTile label={t.usageCost} value={fmtCost(usage.cost_usd)} />
        </div>

        <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
          {t.usageByModel}
        </div>
        <BreakTable rows={byModel.map(([k, mu]) => ({ key: k, mu }))} />

        <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
          {t.usageByDay}
        </div>
        <BreakTable rows={byDay.map(([k, mu]) => ({ key: k, mu }))} />

        <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
          {t.usageRecent}
        </div>
        {recent.length === 0 ? (
          <div className="py-2 text-[12.5px] text-muted-foreground">{t.usageNoData}</div>
        ) : (
          <div className="overflow-hidden rounded-lg border border-border">
            {recent.map((ev, i) => (
              <div key={i} className="flex items-center gap-3 border-b border-border px-2.5 py-1.5 text-[12px] last:border-0">
                <span className="shrink-0 text-muted-foreground">{fmtTime(ev.ts)}</span>
                <span className="min-w-0 flex-1 truncate text-foreground">{ev.model}</span>
                <span className="shrink-0 text-muted-foreground">
                  {fmtTokens(ev.prompt_tokens)}→{fmtTokens(ev.completion_tokens)}
                </span>
                <span className="shrink-0 text-muted-foreground">{fmtCost(ev.cost_usd)}</span>
              </div>
            ))}
          </div>
        )}

        <div className="flex justify-end">
          <Button variant="ghost" onClick={closeUsage}>
            {t.close}
          </Button>
        </div>
      </div>
    </div>
  );
}

