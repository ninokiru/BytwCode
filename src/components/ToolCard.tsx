import { useEffect, useState } from "react";
import { useT } from "../store";
import type { StreamTool } from "../store";
import { Icon, type IconName } from "./Icon";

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
    <div className="diff">
      {delCut.map((l, i) => (
        <div key={`d${i}`} className="diff-del">
          <span className="diff-sign">−</span> {l}
        </div>
      ))}
      {addCut.map((l, i) => (
        <div key={`a${i}`} className="diff-add">
          <span className="diff-sign">+</span> {l}
        </div>
      ))}
      {delLines.length + addLines.length > MAX_DIFF_LINES && <div className="diff-more">…</div>}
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
  return <pre>{JSON.stringify(input, null, 2)}</pre>;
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
  }, [running]);

  const dotClass = running ? "dot running" : isError ? "dot error" : "dot done";
  const live = running && progress ? progress : "";
  const liveClean = live.replace(/^\n+/, "");

  return (
    <div className={`tool-card${isError && !running ? " tool-error" : ""}${running ? " tool-running" : ""}`}>
      <button type="button" className="tool-head" onClick={() => setOpen(!open)}>
        <span className={`tool-chevron${open ? " open" : ""}`}>▸</span>
        <span className="tool-icon">
          <Icon name={TOOL_ICONS[name] ?? "code"} size={13} />
        </span>
        <span className="tool-name">{name}</span>
        <span className="tool-summary">{summarize(name, input)}</span>
        <span className={dotClass} />
      </button>
      {open && (
        <div className="tool-body">
          <div className="tool-label">{t.input}</div>
          {renderInput(name, input)}
          {liveClean !== "" && (
            <>
              <div className="tool-label">{t.output}</div>
              <pre className="tool-output tool-progress">{liveClean}</pre>
            </>
          )}
          {output != null && output !== "" && (
            <>
              <div className="tool-label">{t.output}</div>
              <pre className="tool-output">{output}</pre>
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
