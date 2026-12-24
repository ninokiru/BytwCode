import * as React from "react";
import { cn } from "@/lib/utils";
import { Icon } from "@/components/Icon";

/** One conversation turn. User = right-aligned tinted bubble; assistant =
 * plain document flow with a small header (DeepSeek / new-ChatGPT layout). */
export function Message({
  role,
  children,
  className,
}: {
  role: "user" | "assistant";
  children: React.ReactNode;
  className?: string;
}) {
  if (role === "user") {
    return (
      <div className={cn("flex justify-end gap-2", className)}>
        <div className="max-w-[78%] rounded-2xl rounded-br-md bg-muted px-3.5 py-2.5 text-[14.5px] leading-relaxed text-foreground">
          {children}
        </div>
      </div>
    );
  }
  return (
    <div className={cn("flex flex-col gap-2", className)}>
      <div className="flex items-center gap-2">
        <span className="flex h-5.5 w-5.5 h-[22px] w-[22px] items-center justify-center rounded-md bg-primary text-primary-foreground">
          <Icon name="bot" size={13} />
        </span>
        <span className="text-[13px] font-semibold text-foreground">BytwCode</span>
      </div>
      <div className="min-w-0 pl-[30px] text-[14.5px] leading-[1.7] text-foreground">{children}</div>
    </div>
  );
}
