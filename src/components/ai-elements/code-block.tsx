import { cn } from "@/lib/utils";

/** Thin wrapper giving code blocks the card look; the Markdown component
 * keeps its own highlighter. Mono only here, diff and terminal. */
export function CodeBlock({
  code,
  lang,
  className,
}: {
  code: string;
  lang?: string;
  className?: string;
}) {
  return (
    <div className={cn("overflow-hidden rounded-lg border border-border bg-[#0e1014]", className)}>
      {lang && (
        <div className="border-b border-white/10 px-3 py-1 text-[11px] uppercase tracking-wider text-zinc-400">
          {lang}
        </div>
      )}
      <pre className="overflow-x-auto p-3 text-[12.5px] leading-relaxed text-zinc-200">
        <code className="font-mono">{code}</code>
      </pre>
    </div>
  );
}
