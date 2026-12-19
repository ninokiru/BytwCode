import { useEffect, useState } from "react";
import { useT } from "../store";
import type { StreamTool } from "../store";

const TOOL_ICONS: Record<string, string> = {
  read: "📄",
  write: "✏️",
  edit: "📝",
  multi_edit: "🧩",
  bash: "⚡",
  glob: "🔍",
  grep: "🔎",
  list: "📁",
  fetch: "🌐",
  todo_write: "✅",
  task: "🧭",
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
    <div className={`tool-card${isError && !running ? " tool-error" : ""}`}>
      <button className="tool-head" onClick={() => setOpen(!open)}>
        <span className={`tool-chevron${open ? " open" : ""}`}>▸</span>
        <span className="tool-icon">{TOOL_ICONS[name] ?? "🔧"}</span>
        <span className="tool-name">{name}</span>
        <span className="tool-summary">{summarize(name, input)}</span>
        <span className={dotClass} />
      </button>
      {open && (
        <div className="tool-body">
          <div className="tool-label">{t.input}</div>
          <pre>{JSON.stringify(input, null, 2)}</pre>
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
