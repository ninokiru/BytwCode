import * as React from "react";
import { cn } from "@/lib/utils";
import { Icon } from "@/components/Icon";

/** Collapsible extended-thinking block. Open while streaming, auto-collapses
 * when the answer arrives (pass `open` explicitly to control it). */
export function Reasoning({
  text,
  streaming,
  defaultOpen = false,
}: {
  text: string;
  streaming?: boolean;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = React.useState(defaultOpen);
  const effectiveOpen = streaming ? true : open;
  if (!text.trim()) return null;
  return (
    <div className="mb-2">
      <button
        type="button"
        className="flex items-center gap-1.5 text-[12px] font-medium text-muted-foreground hover:text-foreground"
        onClick={() => setOpen((v) => !v)}
      >
        <Icon name="sparkles" size={12} className={streaming ? "animate-pulse" : undefined} />
        {streaming ? "Thinking…" : "Thought process"}
        <Icon name={effectiveOpen ? "chevUp" : "chevDown"} size={11} />
      </button>
      {effectiveOpen && (
        <div className="mt-1.5 whitespace-pre-wrap border-l-2 border-border pl-3 text-[13px] leading-relaxed text-muted-foreground">
          {text}
        </div>
      )}
    </div>
  );
}

export const ReasoningTrigger = ({ className, ...props }: React.ButtonHTMLAttributes<HTMLButtonElement>) => (
  <button type="button" className={cn("text-[12px] text-muted-foreground", className)} {...props} />
);
