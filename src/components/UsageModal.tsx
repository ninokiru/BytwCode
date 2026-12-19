import { useStore, useT } from "../store";
import { Icon } from "./Icon";
import type { ModelUsage, SessionUsage } from "../types";

function fmtTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

function fmtCost(usd: number): string {
  if (usd >= 1) return `$${usd.toFixed(2)}`;
  if (usd >= 0.01) return `$${usd.toFixed(3)}`;
  return `$${usd.toFixed(4)}`;
}

function fmtTime(ts: string): string {
  const d = new Date(ts);
  return isNaN(d.getTime()) ? ts : d.toLocaleTimeString();
}

function StatTile({ label, value }: { label: string; value: string }) {
  return (
    <div className="stat-tile">
      <div className="stat-value">{value}</div>
      <div className="stat-label">{label}</div>
    </div>
  );
}

function BreakTable({
  rows,
}: {
  rows: { key: string; mu: ModelUsage }[];
}) {
  const t = useT();
  if (rows.length === 0) return <div className="usage-empty">{t.usageNoData}</div>;
  return (
    <table className="usage-table">
      <thead>
        <tr>
          <th />
          <th>{t.usageReq}</th>
          <th>{t.usageIn}</th>
          <th>{t.usageOut}</th>
          <th>{t.usageCost}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(({ key, mu }) => (
          <tr key={key}>
            <td className="usage-key">{key}</td>
            <td>{mu.requests}</td>
            <td>{fmtTokens(mu.prompt_tokens)}</td>
            <td>{fmtTokens(mu.completion_tokens)}</td>
            <td>{fmtCost(mu.cost_usd)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export function UsageModal() {
  const t = useT();
  const data = useStore((s) => (s.activeId ? s.data[s.activeId] : undefined));
  const closeUsage = useStore((s) => s.closeUsage);
  const usage: SessionUsage | undefined = data?.session.usage;
  if (!usage) return null;

  const requests = usage.requests ?? 0;
  const byModel = Object.entries(usage.by_model ?? {}).sort(
    (a, b) => (b[1].cost_usd ?? 0) - (a[1].cost_usd ?? 0),
  );
  const byDay = Object.entries(usage.by_day ?? {}).sort((a, b) => (a[0] < b[0] ? 1 : -1));
  const recent = usage.recent ?? [];

  return (
    <div className="overlay" onClick={closeUsage}>
      <div className="modal usage-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-title">
          <Icon name="checklist" size={17} /> {t.usageTitle}
        </div>

        <div className="usage-tiles">
          <StatTile label={t.usageReq} value={String(requests)} />
          <StatTile label={t.usageIn} value={fmtTokens(usage.prompt_tokens)} />
          <StatTile label={t.usageOut} value={fmtTokens(usage.completion_tokens)} />
          <StatTile label={t.usageCost} value={fmtCost(usage.cost_usd)} />
        </div>

        <div className="section-label">{t.usageByModel}</div>
        <BreakTable rows={byModel.map(([k, mu]) => ({ key: k, mu }))} />

        <div className="section-label">{t.usageByDay}</div>
        <BreakTable rows={byDay.map(([k, mu]) => ({ key: k, mu }))} />

        <div className="section-label">{t.usageRecent}</div>
        {recent.length === 0 ? (
          <div className="usage-empty">{t.usageNoData}</div>
        ) : (
          <div className="usage-recent">
            {recent.map((ev, i) => (
              <div className="usage-row" key={i}>
                <span className="usage-time">{fmtTime(ev.ts)}</span>
                <span className="usage-model">{ev.model}</span>
                <span className="usage-io">
                  {fmtTokens(ev.prompt_tokens)}→{fmtTokens(ev.completion_tokens)}
                </span>
                <span className="usage-cost">{fmtCost(ev.cost_usd)}</span>
              </div>
            ))}
          </div>
        )}

        <div className="modal-actions">
          <button className="ghost" onClick={closeUsage}>
            {t.cancel}
          </button>
        </div>
      </div>
    </div>
  );
}
