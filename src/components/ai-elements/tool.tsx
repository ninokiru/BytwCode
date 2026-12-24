import * as React from "react";
import { cn } from "@/lib/utils";
import { Icon, type IconName } from "@/components/Icon";

/** Collapsible tool-call card. Collapsed by default once finished; the
 * header shows the tool name + one-line summary, body holds the payload. */
export function Tool({
  name,
  summary,
  error,
  running,
  children,
  defaultOpen = false,
  actions,
}: {
  name: string;
  summary?: string;
  error?: boolean;
  running?: boolean;
  children?: React.ReactNode;
  defaultOpen?: boolean;
  actions?: React.ReactNode;
}) {
  const [open, setOpen] = React.useState(defaultOpen);
  return (
    <div
      className={cn(
        "overflow-hidden rounded-lg border bg-card",
        error ? "border-destructive/45" : "border-border",
      )}
    >
      <button
        type="button"
        className="flex w-full items-center gap-2 px-2.5 py-1.5 text-left"
        onClick={() => setOpen((v) => !v)}
      >
        <Icon name={TOOL_ICONS[name] ?? "cpu"} size={13} className={running ? "animate-pulse" : undefined} />
        <span className="font-mono text-[12px] font-medium text-foreground">{name}</span>
        {summary && <span className="min-w-0 flex-1 truncate text-[12px] text-muted-foreground">{summary}</span>}
        {running && <span className="text-[11px] text-muted-foreground">running…</span>}
        {error && <span className="text-[11px] text-destructive">error</span>}
        {actions}
        <Icon name={open ? "chevUp" : "chevDown"} size={11} className="shrink-0 text-muted-foreground" />
      </button>
      {open && <div className="border-t border-border px-2.5 py-2">{children}</div>}
    </div>
  );
}

const TOOL_ICONS: Record<string, IconName> = {
  read: "file",
  write: "pen",
  edit: "pen",
  multi_edit: "pen",
  bash: "terminal",
  glob: "search",
  grep: "search",
  list: "folder",
  fetch: "globe",
  web_search: "globe",
  semantic_search: "search",
  todo_write: "checklist",
  task: "users",
  task_list: "users",
  task_result: "users",
  task_cancel: "close",
  lsp_diagnostics: "warn",
  lsp_definition: "search",
  lsp_references: "search",
  impact_analysis: "chart",
  find_symbol: "search",
  code_refs: "code",
};
