import { useEffect, useState } from "react";
import { useT } from "../store";
import type { StreamTool } from "../store";

const TOOL_ICONS: Record<string, string> = {
  read: "📄",
  write: "✏️",
  edit: "📝",
  bash: "⚡",
  glob: "🔍",
  grep: "🔎",
};

function summarize(name: string, input: unknown): string {
  const inp = (input ?? {}) as Record<string, unknown>;
  const pick = (k: string) => (typeof inp[k] === "string" ? (inp[k] as string) : "");
  const raw =
    name === "bash"
      ? pick("command")
      : name === "glob" || name === "grep"
        ? pick("pattern")
        : pick("path") || pick("command") || "";
  if (!raw) {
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
}: {
  name: string;
  input: unknown;
  running: boolean;
  output?: string;
  isError?: boolean;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (running) setOpen(true);
  }, [running]);

  const dotClass = running ? "dot running" : isError ? "dot error" : "dot done";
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
    />
  );
}
