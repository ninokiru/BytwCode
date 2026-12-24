import * as React from "react";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "@/components/Icon";

/** One compact step in the agent's activity trail ("Read 3 files · 2
 * searches"). Clicking expands the underlying raw tool calls. */
export function ChainOfThoughtStep({
  icon = "check",
  label,
  children,
  defaultOpen = false,
}: {
  icon?: IconName;
  label: React.ReactNode;
  children?: React.ReactNode;
  defaultOpen?: boolean;
}) {
  const [open, setOpen] = React.useState(defaultOpen);
  const hasDetail = React.Children.count(children) > 0;
  return (
    <div className="border-b border-border/60 last:border-0">
      <button
        type="button"
        className={cn(
          "flex w-full items-center gap-2 px-2 py-1.5 text-left text-[12.5px] text-muted-foreground hover:text-foreground",
          hasDetail && "cursor-pointer",
        )}
        onClick={() => hasDetail && setOpen((v) => !v)}
      >
        <Icon name={icon} size={12} />
        <span className="flex-1">{label}</span>
        {hasDetail && <Icon name={open ? "chevUp" : "chevDown"} size={11} />}
      </button>
      {open && <div className="px-2 pb-2">{children}</div>}
    </div>
  );
}

/** Container: groups consecutive read/search tool calls into one card. */
export function ChainOfThought({ children, className }: { children: React.ReactNode; className?: string }) {
  return (
    <div className={cn("overflow-hidden rounded-lg border border-border bg-card", className)}>{children}</div>
  );
}
