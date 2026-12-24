import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useT, showError } from "@/store";
import { Confirmation } from "@/components/ai-elements/confirmation";
import type { CheckpointMeta, Message } from "@/types";

/**
 * "Restore to this turn" — previews every checkpoint captured after the
 * selected user message (everything the agent changed during that turn) and
 * rolls them back newest-first on confirm. Checkpoint snapshots are pre-edit
 * copies, so the oldest restore lands each file at its pre-turn state.
 */
export function RestoreToTurnModal({
  session,
  message,
  messages,
  onClose,
}: {
  session: string;
  message: Message;
  messages: Message[];
  onClose: () => void;
}) {
  const t = useT();
  const [loading, setLoading] = useState(true);
  const [cps, setCps] = useState<CheckpointMeta[]>([]);
  const [busy, setBusy] = useState(false);
  const [doneCount, setDoneCount] = useState(0);

  useEffect(() => {
    invoke<CheckpointMeta[]>("list_checkpoints", { sessionId: session })
      .then(setCps)
      .catch((e) => showError(String(e)))
      .finally(() => setLoading(false));
  }, [session]);

  const turnEnd = (() => {
    const idx = messages.findIndex((m) => m.id === message.id);
    for (let i = idx + 1; i < messages.length; i++) {
      if (messages[i].role === "user" && messages[i].created_at) {
        return messages[i].created_at as string;
      }
    }
    return "9999-12-31T23:59:59Z";
  })();

  const turnCps = cps
    .filter((c) => c.created_at > (message.created_at ?? "") && c.created_at < turnEnd)
    .sort((a, b) => (a.created_at < b.created_at ? 1 : -1)); // newest first
  const files = [...new Map(turnCps.flatMap((c) => c.paths).map((p) => [p.path, p])).values()];

  const restore = async () => {
    if (!turnCps.length || busy) return;
    setBusy(true);
    let n = 0;
    try {
      for (const c of turnCps) {
        await invoke("restore_checkpoint", { sessionId: session, id: c.id });
        n += 1;
        setDoneCount(n);
      }
    } catch (e) {
      showError(String(e));
    } finally {
      setBusy(false);
      onClose();
    }
  };

  return (
    <Confirmation
      open
      onOpenChange={(v) => !v && !busy && onClose()}
      icon="restore"
      title={t.restoreTitle}
      description={t.restoreSubtitle}
      items={files.map((f) => ({
        label: f.path,
        hint: f.existed ? t.restoreRevert : t.restoreDelete,
      }))}
      confirmLabel={busy ? `${t.restoreBusy} (${doneCount}/${turnCps.length})` : `${t.restoreConfirm} (${turnCps.length})`}
      cancelLabel={t.cancel}
      onConfirm={() => void restore()}
      busy={busy || loading}
    />
  );
}
