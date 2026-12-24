import { useEffect, useState } from "react";
import { useT } from "@/store";
import type { StreamTool } from "@/store";
import { Icon, type IconName } from "./Icon";
import { cn } from "@/lib/utils";

const TOOL_ICONS: Record<string, IconName> = {
  read: "file",
  write: "pen",
  edit: "pen",
  multi_edit: "code",
  bash: "terminal",
  glob: "search",
  grep: "search",
  list: "folder",
  fetch: "globe",
  todo_write: "checklist",
  task: "users",
};

function summarize(name: string, input: unknown): string {
  const inp = (input ?? {}) as Record<string, unknown>;
  const pick = (k: string) => (typeof inp[k] === "string" ? (inp[k] as string) : "");
  const count = (k: string) => (Array.isArray(inp[k]) ? (inp[k] as unknown[]).length : 0);
  let raw = "";
  switch (name) {
    case "task":
      raw = `${pick("subagent_type") || "general"}: ${pick("description")}`;
      break;
    case "bash":
      raw = pick("command");
      break;
    case "glob":
    case "grep":
      raw = pick("pattern");
      break;
    case "list":
      raw = pick("path") || ".";
      break;
    case "fetch":
      raw = pick("url");
      break;
    case "multi_edit":
      raw = `${count("edits")} edit(s)`;
      break;
    case "todo_write":
      raw = `${count("todos")} item(s)`;
      break;
    default:
      raw = pick("path") || pick("command") || "";
  }
  if (!raw || raw.trim() === "" || raw.trim() === "general:") {
    try {
      return JSON.stringify(input).slice(0, 80);
    } catch {
      return "";
    }
  }
  return raw.length > 80 ? raw.slice(0, 80) + "…" : raw;
}

const MAX_DIFF_LINES = 160;

function DiffBlock({ del, add }: { del: string; add: string }) {
  const delLines = del ? del.split("\n") : [];
  const addLines = add ? add.split("\n") : [];
  const delCut = delLines.slice(0, MAX_DIFF_LINES);
  const addCut = addLines.slice(0, Math.max(0, MAX_DIFF_LINES - delCut.length));
  return (
    <div className="overflow-hidden rounded-md border border-border font-mono text-[12px] leading-[1.55]">
      {delCut.map((l, i) => (
        <div key={`d${i}`} className="whitespace-pre-wrap break-all bg-[var(--diff-del)] px-2 py-px text-[var(--diff-del-fg)]">
          <span className="select-none opacity-60">−</span> {l}
        </div>
      ))}
      {addCut.map((l, i) => (
        <div key={`a${i}`} className="whitespace-pre-wrap break-all bg-[var(--diff-add)] px-2 py-px text-[var(--diff-add-fg)]">
          <span className="select-none opacity-60">+</span> {l}
        </div>
      ))}
      {delLines.length + addLines.length > MAX_DIFF_LINES && (
        <div className="bg-muted px-2 py-1 text-muted-foreground">…</div>
      )}
    </div>
  );
}

/** edit/write/multi_edit get a colored diff instead of raw JSON. */
function renderInput(name: string, input: unknown): React.ReactNode {
  const inp = (input ?? {}) as Record<string, unknown>;
  if (name === "edit" && typeof inp.old_string === "string") {
    return <DiffBlock del={inp.old_string} add={(inp.new_string as string) ?? ""} />;
  }
  if (name === "write" && typeof inp.content === "string") {
    return <DiffBlock del="" add={inp.content} />;
  }
  if (name === "multi_edit" && Array.isArray(inp.edits)) {
    return (
      <>
        {(inp.edits as { old_string?: string; new_string?: string }[]).map((e, i) => (
          <DiffBlock key={i} del={e.old_string ?? ""} add={e.new_string ?? ""} />
        ))}
      </>
    );
  }
  return (
    <pre className="max-h-52 overflow-y-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 font-mono text-[12px] text-foreground">
      {JSON.stringify(input, null, 2)}
    </pre>
  );
}

export function ToolCard({
  name,
  input,
  running,
  output,
  isError,
  progress,
}: {
  name: string;
  input: unknown;
  running: boolean;
  output?: string;
  isError?: boolean;
  progress?: string;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (running) setOpen(true);
    else setOpen(false); // collapse when finished
  }, [running]);

  const live = running && progress ? progress : "";
  const liveClean = live.replace(/^\n+/, "");

  return (
    <div
      className={cn(
        "overflow-hidden rounded-lg border bg-card",
        isError && !running ? "border-destructive/45" : "border-border",
      )}
    >
      <button type="button" className="flex w-full items-center gap-2 px-2.5 py-1.5 text-left" onClick={() => setOpen(!open)}>
        <Icon name={open ? "chevUp" : "chevDown"} size={11} className="shrink-0 text-muted-foreground" />
        <Icon name={TOOL_ICONS[name] ?? "code"} size={13} className={cn("shrink-0", running && "animate-pulse")} />
        <span className="shrink-0 font-mono text-[12px] font-medium text-foreground">{name}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-muted-foreground">{summarize(name, input)}</span>
        <span
          className={cn(
            "h-1.5 w-1.5 shrink-0 rounded-full",
            running ? "animate-pulse bg-success" : isError ? "bg-destructive" : "bg-foreground/40",
          )}
        />
      </button>
      {open && (
        <div className="space-y-2 border-t border-border p-2.5">
          <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">{t.input}</div>
          {renderInput(name, input)}
          {liveClean !== "" && (
            <>
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">{t.output}</div>
              <pre className="max-h-40 overflow-y-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 font-mono text-[12px] text-foreground">
                {liveClean}
              </pre>
            </>
          )}
          {output != null && output !== "" && (
            <>
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">{t.output}</div>
              <pre className="max-h-52 overflow-y-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 font-mono text-[12px] text-foreground">
                {output}
              </pre>
            </>
          )}
        </div>
      )}
    </div>
  );
}

export function ToolCardFromStream({ tool }: { tool: StreamTool }) {
  return (
    <ToolCard
      name={tool.name}
      input={tool.input}
      running={!tool.done}
      output={tool.done ? tool.output : undefined}
      isError={tool.done ? tool.isError : undefined}
      progress={tool.progress}
    />
  );
}
