import * as React from "react";
import { cn } from "@/lib/utils";
import { Icon } from "@/components/Icon";

/** Bottom toolbar slot container for the prompt input. */
export function PromptInput({ children, className }: { children: React.ReactNode; className?: string }) {
  return <div className={cn("flex items-center gap-1.5 pt-1.5", className)}>{children}</div>;
}

export function PromptInputButton({
  active,
  className,
  ...props
}: React.ButtonHTMLAttributes<HTMLButtonElement> & { active?: boolean }) {
  return (
    <button
      type="button"
      className={cn(
        "inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground",
        active && "bg-muted text-foreground",
        className,
      )}
      {...props}
    />
  );
}

export function PromptInputSubmit({
  disabled,
  onClick,
}: {
  disabled?: boolean;
  onClick?: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label="Send"
      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground transition-opacity hover:opacity-85 disabled:opacity-30"
    >
      <Icon name="send" size={15} strokeWidth={2.2} />
    </button>
  );
}

/** Attachment chip (image or file) with remove button. */
export function PromptAttachment({
  name,
  onRemove,
}: {
  name: string;
  onRemove: () => void;
}) {
  return (
    <span className="inline-flex max-w-[180px] items-center gap-1.5 rounded-md border border-border bg-muted px-2 py-1 text-[12px] text-foreground">
      <Icon name="file" size={12} className="shrink-0 text-muted-foreground" />
      <span className="truncate">{name}</span>
      <button
        type="button"
        onClick={onRemove}
        aria-label="Remove attachment"
        className="shrink-0 text-muted-foreground hover:text-foreground"
      >
        <Icon name="close" size={11} strokeWidth={2.2} />
      </button>
    </span>
  );
}
