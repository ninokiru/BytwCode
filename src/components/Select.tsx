import { useEffect, useRef, useState } from "react";
import { Icon } from "./Icon";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  description?: string;
  /** Optional color dot(s) rendered before the label (e.g. for diff colors) */
  dots?: string[];
  disabled?: boolean;
}

interface SelectProps<T extends string = string> {
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  ariaLabel?: string;
  align?: "left" | "right";
  compact?: boolean;
}

/**
 * Custom accessible dropdown replacing native OS <select> menus so popovers
 * stay visually aligned with light/dark themes without system highlight boxes.
 */
export function Select<T extends string = string>({
  value,
  options,
  onChange,
  placeholder = "Select...",
  disabled = false,
  className = "",
  ariaLabel,
  align = "left",
  compact = false,
}: SelectProps<T>) {
  const [open, setOpen] = useState(false);
  const [focusIdx, setFocusIdx] = useState(-1);
  const rootRef = useRef<HTMLDivElement>(null);

  const active = options.find((o) => o.value === value);

  useEffect(() => {
    if (!open) return;
    const onDocDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDocDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const openMenu = () => {
    if (disabled) return;
    const idx = options.findIndex((o) => o.value === value);
    setFocusIdx(idx >= 0 ? idx : 0);
    setOpen((v) => !v);
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (disabled) return;
    if (!open) {
      if (e.key === "Enter" || e.key === " " || e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        openMenu();
      }
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setFocusIdx((i) => Math.min(options.length - 1, i + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setFocusIdx((i) => Math.max(0, i - 1));
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      const opt = options[focusIdx];
      if (opt && !opt.disabled) {
        onChange(opt.value);
        setOpen(false);
      }
    }
  };

  return (
    <div
      ref={rootRef}
      className={`ui-select ${open ? "is-open" : ""} ${compact ? "is-compact" : ""} ${disabled ? "is-disabled" : ""} ${className}`}
    >
      <button
        type="button"
        className="ui-select-trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={openMenu}
        onKeyDown={handleKeyDown}
      >
        <span className="ui-select-value">
          {active?.dots && active.dots.length > 0 && (
            <span className="ui-select-dots" aria-hidden="true">
              {active.dots.map((c, i) => (
                <span key={i} className="ui-select-dot" style={{ background: c }} />
              ))}
            </span>
          )}
          <span className="ui-select-label">{active ? active.label : placeholder}</span>
        </span>
        <span className="ui-select-chev" aria-hidden="true">
          <Icon name="chevDown" size={14} />
        </span>
      </button>

      {open && (
        <div
          className={`ui-select-menu ${align === "right" ? "is-right" : ""}`}
          role="listbox"
          aria-label={ariaLabel}
        >
          {options.map((opt, idx) => {
            const isSelected = opt.value === value;
            const isFocused = idx === focusIdx;
            return (
              <button
                key={opt.value}
                type="button"
                role="option"
                aria-selected={isSelected}
                disabled={opt.disabled}
                className={`ui-select-opt ${isSelected ? "is-selected" : ""} ${isFocused ? "is-focused" : ""}`}
                onMouseEnter={() => setFocusIdx(idx)}
                onClick={() => {
                  if (opt.disabled) return;
                  onChange(opt.value);
                  setOpen(false);
                }}
              >
                <span className="ui-select-opt-main">
                  {opt.dots && opt.dots.length > 0 && (
                    <span className="ui-select-dots" aria-hidden="true">
                      {opt.dots.map((c, i) => (
                        <span key={i} className="ui-select-dot" style={{ background: c }} />
                      ))}
                    </span>
                  )}
                  <span className="ui-select-opt-text">
                    <span className="ui-select-opt-label">{opt.label}</span>
                    {opt.description && (
                      <span className="ui-select-opt-desc">{opt.description}</span>
                    )}
                  </span>
                </span>
                {isSelected && (
                  <span className="ui-select-check" aria-hidden="true">
                    <Icon name="check" size={13} />
                  </span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
