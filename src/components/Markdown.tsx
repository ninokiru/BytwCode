import { useState } from "react";
import { cn } from "@/lib/utils";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { useT } from "../store";
import { Icon } from "./Icon";

function CodeBlock({ children, className }: { children?: React.ReactNode; className?: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const langMatch = /language-([^\s]+)/.exec(className ?? "");
  const lang = langMatch ? langMatch[1] : "code";

  const copy = () => {
    const text = extractText(children);
    navigator.clipboard.writeText(text).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
      },
      () => {},
    );
  };

  return (
    <div className="my-2 overflow-hidden rounded-lg border border-white/10 bg-[#0e1014]">
      <div className="flex items-center justify-between border-b border-white/10 px-3 py-1">
        <span className="text-[10.5px] uppercase tracking-wider text-zinc-500">{lang}</span>
        <button type="button" className="flex items-center gap-1 text-[11px] text-zinc-400 hover:text-zinc-200" onClick={copy}>
          <Icon name={copied ? "check" : "copy"} size={12} />
          <span>{copied ? t.copied : t.copy}</span>
        </button>
      </div>
      <pre>
        <code className={cn(className, "font-mono")}>{children}</code>
      </pre>
    </div>
  );
}

function extractText(node: React.ReactNode): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(extractText).join("");
  if (
    typeof node === "object" &&
    node !== null &&
    "props" in (node as unknown as Record<string, unknown>)
  ) {
    const props = (node as unknown as { props?: { children?: React.ReactNode } }).props;
    return extractText(props?.children);
  }
  return "";
}

export function Markdown({ text }: { text: string }) {
  return (
    <div
      className="md text-[14.5px] leading-[1.7] text-foreground [&_p]:mb-2.5 [&_ul]:mb-2.5 [&_ol]:mb-2.5 [&_li]:ml-4 [&_strong]:font-semibold [&_a]:underline [&_h1]:mb-2 [&_h1]:text-lg [&_h1]:font-bold [&_h2]:mb-2 [&_h2]:text-base [&_h2]:font-bold [&_h3]:mb-1.5 [&_h3]:font-semibold [&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-3 [&_blockquote]:text-muted-foreground [&_table]:w-full [&_table]:border-collapse [&_th]:border [&_th]:border-border [&_th]:px-2 [&_th]:py-1 [&_td]:border [&_td]:border-border [&_td]:px-2 [&_td]:py-1"
    >
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          code({ className, children, ...rest }: any) {
            const isBlock = /language-/.test(className ?? "") || String(children).includes("\n");
            if (isBlock) {
              return <CodeBlock className={className}>{children}</CodeBlock>;
            }
            return (
              <code className="inline-code" {...rest}>
                {children}
              </code>
            );
          },
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
