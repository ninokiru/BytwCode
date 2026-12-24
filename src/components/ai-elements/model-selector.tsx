import * as React from "react";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Icon } from "@/components/Icon";
import { cn } from "@/lib/utils";

export interface ModelSelectorGroup {
  name: string;
  models: { id: string; label: string }[];
}

/** Compact model chip that opens a searchable grouped command menu. */
export function ModelSelector({
  groups,
  value,
  onChange,
  className,
}: {
  groups: ModelSelectorGroup[];
  value: { provider: string; model: string } | null;
  onChange: (provider: string, model: string) => void;
  className?: string;
}) {
  const [open, setOpen] = React.useState(false);
  const label = value ? value.model : "Select model";
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          className={cn(
            "inline-flex h-7 max-w-[200px] items-center gap-1.5 rounded-md px-2 text-[12.5px] font-medium text-foreground transition-colors hover:bg-muted",
            className,
          )}
        >
          <span className="truncate">{label}</span>
          <Icon name="chevDown" size={12} className="shrink-0 opacity-60" />
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[280px] p-0">
        <Command>
          <CommandInput placeholder="Search models…" />
          <CommandList>
            <CommandEmpty>No matching models</CommandEmpty>
            {groups.map((g) => (
              <CommandGroup key={g.name} heading={g.name}>
                {g.models.map((m) => {
                  const active = value?.provider === g.name && value?.model === m.id;
                  return (
                    <CommandItem
                      key={`${g.name}::${m.id}`}
                      onSelect={() => {
                        onChange(g.name, m.id);
                        setOpen(false);
                      }}
                    >
                      <span className="min-w-0 flex-1 truncate">{m.label}</span>
                      {active && <Icon name="check" size={13} />}
                    </CommandItem>
                  );
                })}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
