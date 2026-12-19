import { useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./Icon";
import { useT } from "../store";
import type { ProviderConfig } from "../types";

interface Props {
  providers: ProviderConfig[];
  value: string; // "provider||model"
  onChange: (provider: string, model: string) => void;
}

export function ModelPicker({ providers, value, onChange }: Props) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const wrapRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    requestAnimationFrame(() => inputRef.current?.focus());
    const onDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const currentModel = value.includes("||") ? value.split("||")[1] : "";
  const currentProvider = value.includes("||") ? value.split("||")[0] : "";

  const groups = useMemo(() => {
    const q = query.trim().toLowerCase();
    return providers
      .map((p) => ({
        name: p.name,
        models: p.models.filter(
          (m) =>
            !q ||
            m.toLowerCase().includes(q) ||
            p.name.toLowerCase().includes(q),
        ),
      }))
      .filter((g) => g.models.length > 0);
  }, [providers, query]);

  return (
    <div className="model-picker" ref={wrapRef}>
      <button
        type="button"
        className={`model-picker-btn${open ? " open" : ""}`}
        onClick={() => {
          setOpen((v) => !v);
          setQuery("");
        }}
        title={value ? `${currentProvider} / ${currentModel}` : t.selectModel}
      >
        <span className="model-picker-name">
          {providers.length === 0
            ? t.noProvider
            : currentModel || t.selectModel}
        </span>
        <Icon name="chevDown" size={13} />
      </button>

      {open && (
        <div className="model-picker-menu">
          <div className="model-picker-search">
            <Icon name="search" size={13} />
            <input
              ref={inputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search models..."
            />
          </div>
          <div className="model-picker-list">
            {groups.length === 0 && (
              <div className="model-picker-empty">No matching models</div>
            )}
            {groups.map((g) => (
              <div key={g.name} className="model-picker-group">
                <div className="model-picker-group-label">{g.name}</div>
                {g.models.map((m) => {
                  const key = `${g.name}||${m}`;
                  const active = key === value;
                  return (
                    <button
                      key={key}
                      type="button"
                      className={`model-picker-item${active ? " active" : ""}`}
                      onClick={() => {
                        onChange(g.name, m);
                        setOpen(false);
                      }}
                    >
                      <span className="model-picker-item-name">{m}</span>
                      {active && <Icon name="check" size={13} />}
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
