import { useStore, useT } from "@/store";
import { Icon } from "./Icon";
import { Button } from "@/components/ui/button";

/** Tool-permission approval card. */
export function PermissionModal() {
  const t = useT();
  const req = useStore((s) => s.permissionReq);
  const respondPermission = useStore((s) => s.respondPermission);
  if (!req) return null;

  const scoped = req.scoped ?? null;
  const scopedLabel = scoped?.startsWith("project::")
    ? t.permTrustProject
    : scoped?.startsWith("bash::")
      ? t.permScopedCmd
      : t.permScopedPath;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4">
      <div
        role="dialog"
        aria-modal="true"
        className="flex max-h-[88vh] w-[520px] max-w-[95vw] flex-col gap-3 overflow-y-auto rounded-xl border border-border bg-card p-4 shadow-2xl"
      >
        <div className="flex items-center gap-2">
          <Icon name="shield" size={16} className="text-foreground" />
          <span className="text-sm font-semibold text-foreground">{t.permTitle}</span>
        </div>
        <div className="rounded-md bg-muted px-2.5 py-1.5">
          <span className="font-mono text-[12.5px] font-medium text-foreground">{req.tool}</span>
        </div>
        <p className="text-[13px] leading-relaxed text-foreground">{req.summary}</p>
        {req.diff && (
          <>
            <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
              {t.diffPreview}
            </div>
            <pre className="max-h-56 overflow-y-auto whitespace-pre-wrap rounded-lg border border-border bg-[#0e1014] p-2.5 font-mono text-[12px] leading-relaxed">
              <span className="text-[var(--diff-add-fg)]">{req.diff}</span>
            </pre>
          </>
        )}
        <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">{t.input}</div>
        <pre className="max-h-40 overflow-y-auto whitespace-pre-wrap rounded-lg border border-border bg-muted p-2.5 font-mono text-[12px] text-foreground">
          {JSON.stringify(req.input, null, 2)}
        </pre>
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button variant="ghost" onClick={() => respondPermission(false, false)}>
            {t.deny}
          </Button>
          {scoped && (
            <Button variant="outline" title={scoped} onClick={() => respondPermission(true, true, true)}>
              {scopedLabel}
            </Button>
          )}
          <Button variant="outline" title={t.permWarnWide} onClick={() => respondPermission(true, true)}>
            {t.permAlwaysWide}
          </Button>
          <Button onClick={() => respondPermission(true, false)}>{t.permOnce}</Button>
        </div>
        <div className="text-[11.5px] text-muted-foreground">{t.permWarnWide}</div>
      </div>
    </div>
  );
}
