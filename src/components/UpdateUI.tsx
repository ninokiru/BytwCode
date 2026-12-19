import { useState } from "react";
import { useStore, useT } from "../store";

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/** Slim banner above the chat when a signed update is available / installing. */
export function UpdateBanner() {
  const t = useT();
  const update = useStore((s) => s.update);
  const installUpdate = useStore((s) => s.installUpdate);
  const [dismissed, setDismissed] = useState<string | null>(null);

  if (update.phase === "available") {
    if (dismissed !== null && dismissed === (update.version ?? "")) return null;
    return (
      <div className="update-banner">
        <span className="update-dot" />
        <span className="update-text">
          {t.updateAvailable}
          {update.version ? ` · v${update.version}` : ""}
        </span>
        <button className="update-btn" onClick={() => void installUpdate()}>
          {t.updateNow}
        </button>
        <button
          className="icon-btn"
          title={t.cancel}
          onClick={() => setDismissed(update.version ?? "")}
        >
          ✕
        </button>
      </div>
    );
  }

  if (update.phase === "downloading" || update.phase === "ready") {
    return (
      <div className="update-banner">
        <span className="update-dot live" />
        <span className="update-text">
          {update.phase === "ready"
            ? t.updateReady
            : `${t.updateDownloading}${update.version ? ` v${update.version}` : ""}`}
        </span>
        {update.phase === "downloading" && (
          <>
            <div className="update-progress">
              <div
                className="update-progress-fill"
                style={{ width: `${update.progress ?? 8}%` }}
              />
            </div>
            {update.progress != null && (
              <span className="update-pct">{update.progress}%</span>
            )}
          </>
        )}
      </div>
    );
  }

  return null;
}

/** Settings modal section: check / download / install the signed update. */
export function UpdatePanel() {
  const t = useT();
  const update = useStore((s) => s.update);
  const checkUpdate = useStore((s) => s.checkUpdate);
  const installUpdate = useStore((s) => s.installUpdate);

  const busy =
    update.phase === "checking" || update.phase === "downloading" || update.phase === "ready";

  return (
    <div className="update-panel">
      <div className="update-row">
        <button className="ghost" onClick={() => void checkUpdate()} disabled={busy}>
          {update.phase === "checking" ? t.updateChecking : t.checkUpdate}
        </button>
        {update.phase === "available" && (
          <button className="primary" onClick={() => void installUpdate()}>
            {t.updateNow}
            {update.version ? ` v${update.version}` : ""}
          </button>
        )}
        {update.currentVersion && (
          <span className="update-current">v{update.currentVersion}</span>
        )}
      </div>

      {update.phase === "up-to-date" && <div className="update-hint">{t.updateUpToDate}</div>}
      {update.phase === "unsupported" && <div className="update-hint">{t.updateDesktopOnly}</div>}

      {update.phase === "available" && (
        <div className="update-block">
          <div className="update-hint">
            {t.updateAvailable}: v{update.version}
            {update.currentVersion ? ` (current v${update.currentVersion})` : ""}
          </div>
          {update.notes && (
            <>
              <div className="tool-label">{t.updateNotes}</div>
              <pre className="update-notes">{update.notes}</pre>
            </>
          )}
        </div>
      )}

      {update.phase === "downloading" && (
        <div className="update-block">
          <div className="update-hint">
            {t.updateDownloading}
            {update.version ? ` v${update.version}` : ""}
            {update.progress != null ? ` · ${update.progress}%` : ""}
          </div>
          <div className="update-progress">
            <div
              className="update-progress-fill"
              style={{ width: `${update.progress ?? 8}%` }}
            />
          </div>
          {update.total != null && (
            <div className="update-hint">
              {fmtBytes(update.downloaded ?? 0)} / {fmtBytes(update.total)}
            </div>
          )}
        </div>
      )}

      {update.phase === "ready" && <div className="update-hint">{t.updateReady}</div>}

      {update.phase === "error" && (
        <div className="form-error">
          {t.updateFailed}: {update.error}
        </div>
      )}
    </div>
  );
}
