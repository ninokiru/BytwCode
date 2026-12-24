import React from "react";
import { useT } from "@/store";
import { Icon } from "./Icon";
import { Markdown } from "./Markdown";
import { cn } from "@/lib/utils";
import type { Block, Message } from "@/types";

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
      <div className="flex items-start justify-end gap-2">
        <div className="max-w-[78%] rounded-2xl rounded-br-md bg-muted px-3.5 py-2.5">
          {text && <div className="whitespace-pre-wrap break-words text-[14.5px] leading-relaxed text-foreground">{text}</div>}
          {images.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-2">
              {images.map((img, i) => (
                <img
                  key={i}
                  className="max-h-40 rounded-lg border border-border"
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
            aria-label={t.restoreTurn}
            title={t.restoreTurn}
            onClick={onRestore}
            className="mt-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground opacity-0 transition-opacity hover:bg-muted hover:text-foreground focus-visible:opacity-100 group-hover:opacity-100"
          >
            <Icon name="restore" size={13} />
          </button>
        )}
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <span className="flex h-[22px] w-[22px] items-center justify-center rounded-md bg-primary text-primary-foreground">
          <Icon name="bot" size={13} />
        </span>
        <span className="text-[13px] font-semibold text-foreground">BytwCode</span>
      </div>
      <div className="min-w-0 pl-[30px]">
        {message.blocks.map((b, i) => {
          if (b.type === "text") {
            return (
              <div key={i} className="text-[14.5px] leading-[1.7] text-foreground">
                <Markdown text={b.text} />
              </div>
            );
          }
          if (b.type === "tool_use") {
            const r = results[b.id];
            return (
              <ToolCardInline
                key={b.id}
                name={b.name}
                input={b.input}
                output={r?.output}
                isError={r?.isError}
              />
            );
          }
          if (b.type === "tool_result") {
            return (
              <div
                key={i}
                className={cn(
                  "mb-1.5 rounded-lg border px-2.5 py-1.5 font-mono text-[12px] leading-relaxed",
                  b.is_error
                    ? "border-destructive/40 bg-destructive/5 text-destructive"
                    : "border-border bg-muted text-muted-foreground",
                )}
              >
                <pre className="max-h-40 overflow-y-auto whitespace-pre-wrap break-all">{b.content}</pre>
              </div>
            );
          }
          return null;
        })}
      </div>
    </div>
  );
}

function ToolCardInline({
  name,
  input,
  output,
  isError,
}: {
  name: string;
  input: unknown;
  isError?: boolean;
  output?: string;
}) {
  const [open, setOpen] = React.useState(false);
  const summary = React.useMemo(() => {
    if (input && typeof input === "object") {
      const o = input as Record<string, unknown>;
      return String(o.path ?? o.command ?? o.pattern ?? o.query ?? o.url ?? o.description ?? "");
    }
    return "";
  }, [input]);
  return (
    <div className="mb-1.5">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className={cn(
          "flex w-full items-center gap-2 rounded-lg border px-2.5 py-1.5 text-left transition-colors",
          isError ? "border-destructive/40" : "border-border hover:bg-muted/60",
        )}
      >
        <Icon name={open ? "chevUp" : "chevDown"} size={11} className="shrink-0 text-muted-foreground" />
        <span className="font-mono text-[12px] font-medium text-foreground">{name}</span>
        {summary && <span className="min-w-0 flex-1 truncate text-[12px] text-muted-foreground">{summary}</span>}
      </button>
      {open && (
        <div className="rounded-b-lg border border-t-0 border-border p-2">
          {output !== undefined && (
            <pre className="max-h-52 overflow-y-auto whitespace-pre-wrap break-all rounded bg-muted p-2 font-mono text-[12px] text-foreground">
              {output}
            </pre>
          )}
        </div>
      )}
    </div>
  );
}
