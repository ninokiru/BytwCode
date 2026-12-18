import { useStore, useT } from "../store";

export function PermissionModal() {
  const t = useT();
  const req = useStore((s) => s.permissionReq);
  const respondPermission = useStore((s) => s.respondPermission);
  if (!req) return null;

  return (
    <div className="overlay">
      <div className="modal perm-modal">
        <div className="modal-title">{t.permTitle}</div>
        <div className="perm-tool">
          <span className="tool-name">{req.tool}</span>
        </div>
        <p className="perm-summary">{req.summary}</p>
        <div className="tool-label">{t.input}</div>
        <pre className="perm-input">{JSON.stringify(req.input, null, 2)}</pre>
        <div className="modal-actions">
          <button className="ghost" onClick={() => respondPermission(false, false)}>
            {t.deny}
          </button>
          <button className="secondary" onClick={() => respondPermission(true, true)}>
            {t.permAlways}
          </button>
          <button className="primary" onClick={() => respondPermission(true, false)}>
            {t.permOnce}
          </button>
        </div>
      </div>
    </div>
  );
}
