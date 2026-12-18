import { useT } from "../store";
import type { Block, Message } from "../types";
import { Markdown } from "./Markdown";
import { ToolCard } from "./ToolCard";

export type ToolResults = Record<string, { output: string; isError: boolean }>;

export function MessageView({ message, results }: { message: Message; results: ToolResults }) {
  const t = useT();
  if (message.role === "user") {
    const text = message.blocks
      .filter((b): b is Extract<Block, { type: "text" }> => b.type === "text")
      .map((b) => b.text)
      .join("\n");
    if (!text) return null;
    return (
      <div className="msg user">
        <div className="msg-label">{t.you}</div>
        <div className="msg-user-body">{text}</div>
      </div>
    );
  }

  return (
    <div className="msg assistant">
      <div className="msg-label">BytwCode</div>
      <div className="msg-assistant-body">
        {message.blocks.map((b, i) => {
          if (b.type === "text") {
            return <Markdown key={i} text={b.text} />;
          }
          if (b.type === "tool_use") {
            const r = results[b.id];
            return (
              <ToolCard
                key={b.id}
                name={b.name}
                input={b.input}
                running={false}
                output={r?.output}
                isError={r?.isError}
              />
            );
          }
          return null;
        })}
      </div>
    </div>
  );
}
