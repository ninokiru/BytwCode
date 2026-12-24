export type LogLevel = "error" | "warn" | "info";

export interface DiagnosticEntry {
  id: string;
  ts: string;
  level: LogLevel;
  source: string;
  message: string;
  detail?: string;
}

const MAX_LOGS = 80;
const STORAGE_KEY = "bytw.diagnostics";;

type Listener = (entries: DiagnosticEntry[]) => void;

let entries: DiagnosticEntry[] = loadInitial();
const listeners = new Set<Listener>();
let installed = false;

function loadInitial(): DiagnosticEntry[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.slice(0, MAX_LOGS) : [];
  } catch {
    return [];
  }
}

function persist() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(entries.slice(0, MAX_LOGS)));
  } catch {
    /* ignore quota errors */
  }
}

function emit() {
  const snapshot = entries.slice();
  for (const fn of listeners) {
    try {
      fn(snapshot);
    } catch {
      /* ignore */
    }
  }
}

export function logDiagnostic(
  level: LogLevel,
  source: string,
  message: string,
  detail?: string,
): void {
  const entry: DiagnosticEntry = {
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    ts: new Date().toISOString(),
    level,
    source,
    message,
    detail,
  };
  entries = [entry, ...entries].slice(0, MAX_LOGS);
  persist();
  emit();
}

export function getDiagnostics(): DiagnosticEntry[] {
  return entries.slice();
}

export function clearDiagnostics(): void {
  entries = [];
  persist();
  emit();
}

export function subscribeDiagnostics(listener: Listener): () => void {
  listeners.add(listener);
  listener(entries.slice());
  return () => {
    listeners.delete(listener);
  };
}

export function formatDiagnosticsReport(): string {
  const lines = [
    `BytwCode Diagnostics Report`,
    `Generated: ${new Date().toISOString()}`,
    `Entries: ${entries.length}`,
    `UserAgent: ${typeof navigator !== "undefined" ? navigator.userAgent : "unknown"}`,
    "",
  ];
  for (const e of entries) {
    lines.push(`[${e.ts}] [${e.level.toUpperCase()}] (${e.source}) ${e.message}`);
    if (e.detail) lines.push(`  ${e.detail.replace(/\n/g, "\n  ")}`);
  }
  return lines.join("\n");
}

/** Installs global window error / unhandledrejection handlers once. */
export function installGlobalErrorCapture(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;
  window.addEventListener("error", (ev) => {
    logDiagnostic(
      "error",
      "window.error",
      ev.message || "Unhandled runtime error",
      ev.error?.stack || `${ev.filename ?? ""}:${ev.lineno ?? 0}:${ev.colno ?? 0}`,
    );
  });
  window.addEventListener("unhandledrejection", (ev) => {
    const reason = ev.reason;
    const msg =
      reason instanceof Error ? reason.message : typeof reason === "string" ? reason : String(reason);
    const detail = reason instanceof Error ? reason.stack : undefined;
    logDiagnostic("error", "unhandledrejection", msg, detail);
  });
}
