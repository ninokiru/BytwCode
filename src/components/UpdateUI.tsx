import { useState } from "react";
import { useStore, useT } from "../store";
import { fmtBytes } from "../utils/format";
import { Icon } from "./Icon";

/** Slim banner above the chat when a signed update is available / installing. */
export function UpdateBanner() {
  const t = useT();
  const update = useStore((s) => s.update);
  const openUpdateConfirm = useStore((s) => s.openUpdateConfirm);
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
        <button type="button" className="update-btn" onClick={openUpdateConfirm}>
          {t.updateNow}
        </button>
        <button
          type="button"
          className="icon-btn small"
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
            {update.progress != null && <span className="update-pct">{update.progress}%</span>}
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
    <div className="overlay" onClick={(e) => e.target === e.currentTarget && close()}>
      <div className="modal perm-modal">
        <div className="modal-title">
          <Icon name="sparkles" size={16} /> {t.updateWhatsNew}
        </div>
        <div className="update-confirm-meta">
          <span>
            {update.currentVersion ? `v${update.currentVersion} → ` : ""}v{update.version}
          </span>
          {update.tag && <span className="update-confirm-tag">{update.tag}</span>}
          {update.date && <span>{update.date.slice(0, 10)}</span>}
        </div>
        {update.notes ? (
          <pre className="update-confirm-notes">{update.notes}</pre>
        ) : (
          <div className="update-hint">{t.updateNotes}</div>
        )}
        <div className="perm-actions">
          <button type="button" className="ghost" onClick={close}>
            {t.cancel}
          </button>
          <button
            type="button"
            className="primary"
            onClick={() => {
              close();
              void installUpdate();
            }}
          >
            {t.updateInstallConfirm}
          </button>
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
    <div className="update-panel">
      <div className="update-row">
        <button type="button" className="ghost" onClick={() => void checkUpdate()} disabled={busy}>
          {update.phase === "checking" ? t.updateChecking : t.checkUpdate}
        </button>
        {update.phase === "available" && (
          <button type="button" className="primary" onClick={openUpdateConfirm}>
            {t.updateNow}
            {update.version ? ` v${update.version}` : ""}
          </button>
        )}
        {update.currentVersion && <span className="update-current">v{update.currentVersion}</span>}
      </div>

      {update.phase === "up-to-date" && <div className="update-hint">{t.updateUpToDate}</div>}
      {update.phase === "unsupported" && <div className="update-hint">{t.updateDesktopOnly}</div>}

      {update.phase === "available" && (
        <div className="update-block">
          <div className="update-hint">
            {t.updateWhatsNew}: v{update.version}
            {update.currentVersion ? ` (current v${update.currentVersion})` : ""}
            {update.tag ? ` · ${update.tag}` : ""}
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
