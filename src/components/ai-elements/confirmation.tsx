import { Dialog, DialogContent, DialogTitle, DialogDescription } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/Icon";

/** Desktop confirmation dialog: title, explanation, an explicit list of
 * affected items, and Cancel/Confirm with distinct colors. */
export function Confirmation({
  open,
  onOpenChange,
  icon = "warn",
  title,
  description,
  items,
  confirmLabel,
  cancelLabel,
  onConfirm,
  busy,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  icon?: "warn" | "restore" | "refresh";
  title: string;
  description?: string;
  items?: { label: string; hint?: string }[];
  confirmLabel: string;
  cancelLabel: string;
  onConfirm: () => void;
  busy?: boolean;
}) {
  return (
    <Dialog open={open} onOpenChange={(v) => !busy && onOpenChange(v)}>
      <DialogContent className="w-[440px] max-w-[92vw] p-4" overlayClassName="z-40">
        <div className="flex items-center gap-2">
          <Icon name={icon} size={15} className="text-foreground" />
          <DialogTitle>{title}</DialogTitle>
        </div>
        {description && <DialogDescription className="mt-1.5">{description}</DialogDescription>}
        {items && items.length > 0 && (
          <div className="mt-3 max-h-56 overflow-y-auto rounded-lg border border-border p-2">
            {items.map((it, i) => (
              <div key={i} className="flex items-center gap-2 py-0.5 text-[12px]">
                <span className="min-w-0 flex-1 truncate font-mono text-foreground">{it.label}</span>
                {it.hint && <span className="shrink-0 text-[11px] text-muted-foreground">{it.hint}</span>}
              </div>
            ))}
          </div>
        )}
        <div className="mt-4 flex items-center justify-end gap-2">
          <Button variant="ghost" onClick={() => onOpenChange(false)} disabled={busy}>
            {cancelLabel}
          </Button>
          <Button onClick={onConfirm} disabled={busy}>
            {confirmLabel}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
