import { Mark } from "./Mark";
import type { Block, Message } from "../types";
import { useT } from "../store";
import { Markdown } from "./Markdown";
import { ToolCard } from "./ToolCard";
import { Icon } from "./Icon";

export type ToolResults = Record<string, { output: string; isError: boolean }>;

export function MessageView({
  message,
  results,
  onRestore,
}: {
  message: Message;
  results: ToolResults;
  onRestore?: () => void;
}) {
  const t = useT();

  if (message.role === "user") {
    const text = message.blocks
      .filter((b): b is Extract<Block, { type: "text" }> => b.type === "text")
      .map((b) => b.text)
      .join("\n");
    const images = message.blocks.filter(
      (b): b is Extract<Block, { type: "image" }> => b.type === "image",
    );
    if (!text && images.length === 0) return null;
    return (
      <div className="msg user">
        <div className="user-bubble-wrap">
          <div className="user-bubble">
            {text && <div className="user-text">{text}</div>}
            {images.length > 0 && (
              <div className="user-images">
                {images.map((img, i) => (
                  <img
                    key={i}
                    className="msg-img"
                    src={`data:${img.media_type};base64,${img.data}`}
                    alt=""
                  />
                ))}
              </div>
            )}
          </div>
          {onRestore && (
            <button
              type="button"
              className="msg-restore-btn"
              title={t.restoreTurn}
              onClick={onRestore}
            >
              <Icon name="restore" size={13} />
            </button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="msg assistant">
      <div className="assistant-head">
        <span className="avatar"><Mark /></span>
        <span className="assistant-name">BytwCode</span>
      </div>
      <div className="msg-assistant-body">
        {message.blocks.map((b, i) => {
          if (b.type === "thinking") {
            if (!b.thinking.trim()) return null;
            return (
              <details key={i} className="reasoning">
                <summary>{t.reasoning}</summary>
                <pre>{b.thinking}</pre>
              </details>
            );
          }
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
