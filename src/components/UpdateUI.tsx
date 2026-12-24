import { useState } from "react";
import { useStore, useT } from "../store";
import { fmtBytes } from "../utils/format";
import { Icon } from "./Icon";
import { Button } from "@/components/ui/button";

/** Slim banner above the chat when a signed update is available / installing. */
export function UpdateBanner() {
  const t = useT();
  const update = useStore((s) => s.update);
  const openUpdateConfirm = useStore((s) => s.openUpdateConfirm);
  const [dismissed, setDismissed] = useState<string | null>(null);

  if (update.phase === "available") {
    if (dismissed !== null && dismissed === (update.version ?? "")) return null;
    return (
      <div className="flex shrink-0 items-center gap-2.5 border-b border-border bg-muted px-4 py-1.5">
        <span className="h-1.5 w-1.5 rounded-full bg-warning animate-pulse" />
        <span className="min-w-0 flex-1 truncate text-[12.5px] text-foreground">
          {t.updateAvailable}
          {update.version ? ` · v${update.version}` : ""}
        </span>
        <button type="button" className="inline-flex h-6 items-center rounded-md bg-primary px-2 text-[11.5px] font-medium text-primary-foreground hover:opacity-85" onClick={openUpdateConfirm}>
          {t.updateNow}
        </button>
        <button
          type="button"
          className="flex h-6 w-6 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
          title={t.cancel}
          onClick={() => setDismissed(update.version ?? "")}
        >
          <Icon name="close" size={13} />
        </button>
      </div>
    );
  }

  if (update.phase === "downloading" || update.phase === "ready") {
    return (
      <div className="flex shrink-0 items-center gap-2.5 border-b border-border bg-muted px-4 py-1.5">
        <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-success" />
        <span className="min-w-0 flex-1 truncate text-[12.5px] text-foreground">
          {update.phase === "ready"
            ? t.updateReady
            : `${t.updateDownloading}${update.version ? ` v${update.version}` : ""}`}
        </span>
        {update.phase === "downloading" && (
          <>
            <div className="h-1 w-28 overflow-hidden rounded-full bg-border">
              <div className="h-full bg-primary" style={{ width: `${update.progress ?? 8}%` }} />
            </div>
            {update.progress != null && <span className="text-[11px] text-muted-foreground">{update.progress}%</span>}
          </>
        )}
      </div>
    );
  }

  return null;
}

/** Confirmation popup: shows version, tag and "what's new" before downloading. */
export function UpdateConfirmModal() {
  const t = useT();
  const open = useStore((s) => s.updateConfirmOpen);
  const close = useStore((s) => s.closeUpdateConfirm);
  const installUpdate = useStore((s) => s.installUpdate);
  const update = useStore((s) => s.update);
  if (!open || update.phase !== "available") return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4" onClick={(e) => e.target === e.currentTarget && close()}>
      <div className="w-[460px] max-w-[95vw] rounded-xl border border-border bg-card p-4 shadow-2xl">
        <div className="flex items-center gap-2">
          <Icon name="sparkles" size={15} />
          <span className="text-sm font-semibold text-foreground">{t.updateWhatsNew}</span>
        </div>
        <div className="mt-1.5 flex items-center gap-2 text-[12px] text-muted-foreground">
          <span>
            {update.currentVersion ? `v${update.currentVersion} → ` : ""}v{update.version}
          </span>
          {update.tag && <span className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[11px]">{update.tag}</span>}
          {update.date && <span>{update.date.slice(0, 10)}</span>}
        </div>
        {update.notes ? (
          <pre className="update-confirm-notes">{update.notes}</pre>
        ) : (
          <div className="text-[12px] text-muted-foreground">{t.updateNotes}</div>
        )}
        <div className="mt-3 flex items-center justify-end gap-2">
          <Button variant="ghost" onClick={close}>
            {t.cancel}
          </Button>
          <Button
            onClick={() => {
              close();
              void installUpdate();
            }}
          >
            {t.updateInstallConfirm}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** Settings modal section: check / download / install the signed update. */
export function UpdatePanel() {
  const t = useT();
  const update = useStore((s) => s.update);
  const checkUpdate = useStore((s) => s.checkUpdate);
  const openUpdateConfirm = useStore((s) => s.openUpdateConfirm);

  const busy =
    update.phase === "checking" || update.phase === "downloading" || update.phase === "ready";

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className="inline-flex h-7 items-center rounded-md border border-border px-2.5 text-[12.5px] text-foreground hover:bg-muted" onClick={() => void checkUpdate()} disabled={busy}>
          {update.phase === "checking" ? t.updateChecking : t.checkUpdate}
        </button>
        {update.phase === "available" && (
          <button type="button" className="inline-flex h-7 items-center rounded-md bg-primary px-2.5 text-[12.5px] font-medium text-primary-foreground hover:opacity-85" onClick={openUpdateConfirm}>
            {t.updateNow}
            {update.version ? ` v${update.version}` : ""}
          </button>
        )}
        {update.currentVersion && <span className="text-[12px] text-muted-foreground">v{update.currentVersion}</span>}
      </div>

      {update.phase === "up-to-date" && <div className="text-[12px] text-muted-foreground">{t.updateUpToDate}</div>}
      {update.phase === "unsupported" && <div className="text-[12px] text-muted-foreground">{t.updateDesktopOnly}</div>}

      {update.phase === "available" && (
        <div className="space-y-2 rounded-lg border border-border p-3">
          <div className="text-[12px] text-muted-foreground">
            {t.updateWhatsNew}: v{update.version}
            {update.currentVersion ? ` (current v${update.currentVersion})` : ""}
            {update.tag ? ` · ${update.tag}` : ""}
          </div>
          {update.notes && (
            <>
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">{t.updateNotes}</div>
              <pre className="max-h-52 overflow-y-auto whitespace-pre-wrap rounded-lg border border-border bg-muted p-2.5 text-[12.5px] leading-relaxed text-foreground">{update.notes}</pre>
            </>
          )}
        </div>
      )}

      {update.phase === "downloading" && (
        <div className="update-block">
          <div className="text-[12px] text-muted-foreground">
            {t.updateDownloading}
            {update.version ? ` v${update.version}` : ""}
            {update.progress != null ? ` · ${update.progress}%` : ""}
          </div>
          <div className="h-1 w-full overflow-hidden rounded-full bg-border">
            <div
              className="update-progress-fill"
              style={{ width: `${update.progress ?? 8}%` }}
            />
          </div>
          {update.total != null && (
            <div className="text-[12px] text-muted-foreground">
              {fmtBytes(update.downloaded ?? 0)} / {fmtBytes(update.total)}
            </div>
          )}
        </div>
      )}

      {update.phase === "ready" && <div className="text-[12px] text-muted-foreground">{t.updateReady}</div>}

      {update.phase === "error" && (
        <div className="text-[12.5px] text-destructive">
          {t.updateFailed}: {update.error}
        </div>
      )}
    </div>
  );
}
