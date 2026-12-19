import { useStore, useT } from "../store";
import { Icon } from "./Icon";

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
    <div className="overlay">
      <div className="modal perm-modal" role="dialog" aria-modal="true">
        <div className="modal-head">
          <div className="modal-title perm-head-warn">
            <Icon name="shield" size={17} /> {t.permTitle}
          </div>
        </div>
        <div className="perm-tool">
          <span className="tool-name">{req.tool}</span>
        </div>
        <p className="perm-summary">{req.summary}</p>
        {req.diff && (
          <>
            <div className="tool-label">{t.diffPreview}</div>
            <pre className="perm-diff">{req.diff}</pre>
          </>
        )}
        <div className="tool-label">{t.input}</div>
        <pre className="perm-input">{JSON.stringify(req.input, null, 2)}</pre>
        <div className="modal-actions">
          <button type="button" className="ghost" onClick={() => respondPermission(false, false)}>
            {t.deny}
          </button>
          {scoped && (
            <button
              type="button"
              className="secondary"
              title={scoped}
              onClick={() => respondPermission(true, true, true)}
            >
              {scopedLabel}
            </button>
          )}
          <button
            type="button"
            className="secondary"
            title={t.permWarnWide}
            onClick={() => respondPermission(true, true)}
          >
            {t.permAlwaysWide}
          </button>
          <button type="button" className="primary" onClick={() => respondPermission(true, false)}>
            {t.permOnce}
          </button>
        </div>
        <div className="provider-hint">{t.permWarnWide}</div>
      </div>
    </div>
  );
}
