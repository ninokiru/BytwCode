import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { UpdateCheck } from "./types";
import type { ContextDiagnostics, EvalResultRow, ModelCaps } from "./types";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { dict, type T, detectLang, persistLang, type Lang } from "./i18n";
import { logDiagnostic } from "./utils/diagnostics";
import type {
  AgentInfo,
  AgentStatus,
  DeliverableFile,
  QuestionRequest,
  ImageAttachment,
  Message,
  PermissionRequest,
  ProviderConfig,
  Session,
  SessionMeta,
  SessionUsage,
  Settings,
  SlashCommand,
  TodoItem,
  UpdateState,
} from "./types";

export type Theme = "light" | "dark";
export type AgentMode = "build" | "plan" | "review";
export type FontScale = "compact" | "normal" | "comfort";

function detectStarred(): string[] {
  try {
    const raw = localStorage.getItem("bytw.starred");
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function detectBool(key: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(key);
    if (v === "1") return true;
    if (v === "0") return false;
  } catch {
    /* ignore */
  }
  return fallback;
}

function detectFontScale(): FontScale {
  try {
    const v = localStorage.getItem("bytw.fontScale");
    if (v === "compact" || v === "normal" || v === "comfort") return v;
  } catch {
    /* ignore */
  }
  return "normal";
}



function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function detectAgent(): AgentMode {
  try {
    const saved = localStorage.getItem("bytw.agent");
    if (saved === "build" || saved === "plan" || saved === "review") return saved;
  } catch {
    /* ignore */
  }
  return "build";
}

function detectTheme(): Theme {
  try {
    const saved = localStorage.getItem("bytw.theme");
    if (saved === "light" || saved === "dark") return saved;
  } catch {
    /* ignore */
  }
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function detectSidebarOpen(): boolean {
  if (typeof window !== "undefined" && window.innerWidth <= 860) return false;
  try {
    const saved = localStorage.getItem("bytw.sidebar");
    if (saved === "0") return false;
    if (saved === "1") return true;
  } catch {
    /* ignore */
  }
  return true;
}

export interface StreamTool {
  id: string;
  name: string;
  input: unknown;
  done: boolean;
  output: string;
  isError: boolean;
  /** Live output for long-running tools (subagent activity stream). */
  progress?: string;
}

export interface StreamState {
  text: string;
  /** Model reasoning stream (Anthropic thinking / DeepSeek reasoning_content). */
  reasoning?: string;
  tools: StreamTool[];
}

export interface SessionData {
  session: Session;
  status: AgentStatus;
  stream: StreamState | null;
  /** Latest per-step context usage snapshot (see agent://context-diagnostics). */
  contextDiag?: ContextDiagnostics | null;
  /** Orchestrated background tasks, populated from agent://task-progress. */
  tasks?: Record<
    string,
    { status: string; description: string; subagent_type: string; depends_on: string[]; attempts: number; result?: string }
  >;
}

interface Store {
  settings: Settings | null;
  sessions: SessionMeta[];
  activeId: string | null;
  data: Record<string, SessionData & { deliverables?: DeliverableFile[] }>;
  permissionReq: PermissionRequest | null;
  questionReq: QuestionRequest | null;
  respondQuestion: (answer: string) => void;
  settingsOpen: boolean;
  updateConfirmOpen: boolean;
  terminalOpen: boolean;
  usageOpen: boolean;
  sidebarOpen: boolean;
  starredIds: string[];
  thinkLevel: ThinkLevel;
  modelCaps: Record<string, ModelCaps>;
  loadModelCaps: (model: string) => Promise<void>;
  fontScale: FontScale;
  sendOnEnter: boolean;
  reducedMotion: boolean;
  selectedModel: { provider: string; model: string } | null;
  selectedAgent: AgentMode;
  agents: AgentInfo[];
  /** Slash commands available in the active session's project. */
  commands: SlashCommand[];
  /** True while `/compact` is summarizing older turns. */
  compacting: boolean;
  update: UpdateState;
  lastError: string | null;
  booted: boolean;
  lang: Lang;
  toggleLang: () => void;
  theme: Theme;
  toggleTheme: () => void;
  toggleSidebar: () => void;
  setSidebarOpen: (open: boolean) => void;
  toggleStar: (id: string) => void;
  setThinkLevel: (level: ThinkLevel) => void;
  setFontScale: (scale: FontScale) => void;
  setSendOnEnter: (v: boolean) => void;
  setReducedMotion: (v: boolean) => void;

  init: () => Promise<void>;
  cleanup: () => void;
  refreshSettings: () => Promise<void>;
  refreshSessions: () => Promise<void>;
  selectSession: (id: string) => Promise<void>;
  newSession: () => Promise<void>;
  removeSession: (id: string) => Promise<void>;
  renameSession: (id: string, title: string) => Promise<void>;
  hideSession: (id: string, hidden: boolean) => Promise<void>;
  addProject: (id: string, path: string) => Promise<void>;
  removeProject: (id: string, path: string) => Promise<void>;
  switchProject: (id: string, path: string) => Promise<void>;
  exportSession: (id: string) => Promise<void>;
  changeCwd: () => Promise<void>;
  send: (
    text: string,
    attachments?: ImageAttachment[],
    opts?: { files?: string[]; thinking?: number | null },
  ) => Promise<void>;
  resumeTurn: () => Promise<void>;
  compact: () => Promise<void>;
  refreshCommands: (cwd: string) => Promise<void>;
  stop: () => Promise<void>;
  respondPermission: (approve: boolean, always: boolean, scoped?: boolean) => void;
  revokeGrant: (grant?: string) => Promise<void>;
  saveSettings: (s: Settings) => Promise<void>;
  setSelectedModel: (sel: { provider: string; model: string } | null) => void;
  setSelectedAgent: (name: string) => void;
  checkUpdate: () => Promise<void>;
  installUpdate: () => Promise<void>;
  openSettings: () => void;
  openUpdateConfirm: () => void;
  closeUpdateConfirm: () => void;
  toggleTerminal: () => void;
  openUsage: () => void;
  closeUsage: () => void;
  closeSettings: () => void;
}

let unlisteners: UnlistenFn[] = [];
let booted = false;
let errorTimer: ReturnType<typeof setTimeout> | null = null;

/** OS-level toast — used when the window is not focused (permission asked,
 * question asked, turn errored). Fails silently when notifications are denied
 * or unavailable. */
let notifRequested = false;
let updateTimer: number | undefined;

/** Reads the append-only permission audit log (newest last). */
export async function readAuditLog(limit = 500): Promise<string[]> {
  return invoke<string[]>("read_audit_log", { limit });
}

/** Runs the same eval scenarios once per model and returns per-model rows. */
export async function runEvalCompare(
  folder: string,
  models: string[],
): Promise<Record<string, EvalResultRow[]>> {
  return invoke<Record<string, EvalResultRow[]>>("eval_compare", { folder, models });
}

export async function notifyOS(title: string, body: string): Promise<void> {
  try {
    if (!document.hasFocus()) {
      let granted = await isPermissionGranted();
      if (!granted) {
        if (notifRequested) return; // don't re-prompt every event
        notifRequested = true;
        granted = (await requestPermission()) === "granted";
      }
      if (granted) await sendNotification({ title, body });
    }
  } catch {
    /* notifications unavailable — ignore */
  }
}

export const useStore = create<Store>()((set, get) => ({
  settings: null,
  sessions: [],
  activeId: null,
  data: {},
  permissionReq: null,
  questionReq: null,
  settingsOpen: false,
  updateConfirmOpen: false,
  terminalOpen: false,
  usageOpen: false,
  sidebarOpen: detectSidebarOpen(),
  starredIds: detectStarred(),
  thinkLevel: detectThinkLevel(),
  modelCaps: {},
  fontScale: detectFontScale(),
  sendOnEnter: detectBool("bytw.sendOnEnter", true),
  reducedMotion: detectBool("bytw.reducedMotion", false),
  selectedModel: null,
  selectedAgent: detectAgent(),
  agents: [],
  commands: [],
  compacting: false,
  update: { phase: "idle" },
  lastError: null,
  booted: false,
  lang: detectLang(),
  theme: detectTheme(),

  toggleLang: () => {
    const lang: Lang = get().lang === "vi" ? "en" : "vi";
    persistLang(lang);
    set({ lang });
  },

  toggleTheme: () => {
    const theme: Theme = get().theme === "light" ? "dark" : "light";
    try {
      localStorage.setItem("bytw.theme", theme);
    } catch {
      /* ignore */
    }
    set({ theme });
  },

  toggleSidebar: () => {
    const next = !get().sidebarOpen;
    try {
      localStorage.setItem("bytw.sidebar", next ? "1" : "0");
    } catch {
      /* ignore */
    }
    set({ sidebarOpen: next });
  },

  setSidebarOpen: (open) => {
    try {
      localStorage.setItem("bytw.sidebar", open ? "1" : "0");
    } catch {
      /* ignore */
    }
    set({ sidebarOpen: open });
  },

  toggleStar: (id) => {
    set((st) => {
      const has = st.starredIds.includes(id);
      const next = has ? st.starredIds.filter((x) => x !== id) : [id, ...st.starredIds];
      try {
        localStorage.setItem("bytw.starred", JSON.stringify(next));
      } catch {
        /* ignore */
      }
      return { starredIds: next };
    });
  },

  loadModelCaps: async (model) => {
    if (!model || get().modelCaps[model]) return;
    try {
      const caps = await invoke<ModelCaps>("model_caps", { model });
      set((st) => ({ modelCaps: { ...st.modelCaps, [model]: caps } }));
    } catch {
      /* caps unknown — UI defaults to showing the picker */
    }
  },
  setThinkLevel: (level) => {
    try {
      localStorage.setItem("bytw.think", level);
    } catch {
      /* ignore */
    }
    set({ thinkLevel: level });
  },

  setFontScale: (scale) => {
    try {
      localStorage.setItem("bytw.fontScale", scale);
    } catch {
      /* ignore */
    }
    set({ fontScale: scale });
  },

  setSendOnEnter: (v) => {
    try {
      localStorage.setItem("bytw.sendOnEnter", v ? "1" : "0");
    } catch {
      /* ignore */
    }
    set({ sendOnEnter: v });
  },

  setReducedMotion: (v) => {
    try {
      localStorage.setItem("bytw.reducedMotion", v ? "1" : "0");
    } catch {
      /* ignore */
    }
    set({ reducedMotion: v });
  },

  cleanup: () => {
    if (updateTimer) {
      clearInterval(updateTimer);
      updateTimer = undefined;
    }
    for (const fn of unlisteners) {
      try {
        fn();
      } catch {
        /* ignore */
      }
    }
    unlisteners = [];
    booted = false;
  },

  init: async () => {
    if (booted) return;
    booted = true;
    try {
      await get().refreshSettings();
    } catch (e) {
      showError(String(e));
    }
    try {
      const agents = await invoke<AgentInfo[]>("list_agents");
      set({ agents });
    } catch {
      /* agent list is cosmetic — the backend falls back to "build" */
    }
    try {
      await get().refreshSessions();
      const sessions = get().sessions;
      if (sessions.length > 0) await get().selectSession(sessions[0].id);
      // Open a fresh chat on every launch (like modern chat apps) — and keep
      // the sidebar tidy by dropping yesterday's empty leftovers.
      const today = new Date().toISOString().slice(0, 10);
      for (const old of sessions) {
        if (old.message_count === 0 && !old.hidden && old.updated_at.slice(0, 10) !== today) {
          await invoke("delete_session", { id: old.id }).catch(() => undefined);
        }
      }
      await get().newSession();
    } catch (e) {
      showError(String(e));
    }
    set({ booted: true });

    // Silent update probe on startup (desktop builds only).
    if (isTauri()) void get().checkUpdate();

    // Functional update prevents lost writes when stream events arrive back-to-back.
    const upd = (sessionId: string, patch: (d: SessionData) => SessionData) => {
      set((st) => {
        const d = st.data[sessionId];
        if (!d) return st;
        return { data: { ...st.data, [sessionId]: patch(d) } };
      });
    };

    const nextListeners: UnlistenFn[] = [];

    nextListeners.push(
      await listen<{ session: string; delta: string }>("agent://token", (e) => {
        const { session, delta } = e.payload;
        upd(session, (d) => ({
          ...d,
          stream: {
            text: (d.stream?.text ?? "") + delta,
            reasoning: d.stream?.reasoning,
            tools: d.stream?.tools ?? [],
          },
        }));
      }),
    );

    nextListeners.push(
      await listen<{ session: string; id?: string; delta: string }>("agent://reasoning", (e) => {
        const { session, delta, id } = e.payload;
        if (id) return; // subagent reasoning stays out of the main stream
        upd(session, (d) => ({
          ...d,
          stream: {
            text: d.stream?.text ?? "",
            reasoning: (d.stream?.reasoning ?? "") + delta,
            tools: d.stream?.tools ?? [],
          },
        }));
      }),
    );

    nextListeners.push(
      await listen<{ session: string; todos: TodoItem[] }>("agent://todos", (e) => {
        const { session, todos } = e.payload;
        upd(session, (d) => ({ ...d, session: { ...d.session, todos } }));
      }),
    );

    nextListeners.push(
      await listen<{ session: string; id: string; name: string; input: unknown }>(
        "agent://tool-start",
        (e) => {
          const { session, id, name, input } = e.payload;
          upd(session, (d) => ({
            ...d,
            stream: {
              text: d.stream?.text ?? "",
              reasoning: d.stream?.reasoning,
              tools: [
                ...(d.stream?.tools ?? []).filter((t) => t.id !== id),
                { id, name, input, done: false, output: "", isError: false, progress: "" },
              ],
            },
          }));
        },
      ),
    );

    nextListeners.push(
      await listen<{ session: string; id: string; output: string; is_error: boolean }>(
        "agent://tool-end",
        (e) => {
          const { session, id, output, is_error } = e.payload;
          upd(session, (d) => ({
            ...d,
            stream: d.stream
              ? {
                  ...d.stream,
                  tools: d.stream.tools.map((t) =>
                    t.id === id ? { ...t, done: true, output, isError: is_error } : t,
                  ),
                }
              : null,
          }));
        },
      ),
    );

    nextListeners.push(
      await listen<{ session: string; id: string; delta: string }>(
        "agent://task-progress",
        (e) => {
          const { session, id, delta } = e.payload;
          upd(session, (d) => ({
            ...d,
            stream: d.stream
              ? {
                  ...d.stream,
                  tools: d.stream.tools.map((t) =>
                    t.id === id ? { ...t, progress: (t.progress ?? "") + delta } : t,
                  ),
                }
              : d.stream,
          }));
        },
      ),
    );

    nextListeners.push(
      await listen<{ session: string; message: Message }>("agent://message-complete", (e) => {
        const { session, message } = e.payload;
        upd(session, (d) => {
          const isAssistant = message.role === "assistant";
          const skip =
            message.role === "user" && message.blocks.every((b) => b.type === "tool_result");
          const messages = skip ? d.session.messages : [...d.session.messages, message];
          return {
            ...d,
            session: { ...d.session, messages, updated_at: new Date().toISOString() },
            stream: isAssistant ? null : d.stream,
          };
        });
        get().refreshSessions().catch(() => {});
      }),
    );

    nextListeners.push(
      await listen<{ session: string; state: AgentStatus }>("agent://status", (e) => {
        upd(e.payload.session, (d) => ({ ...d, status: e.payload.state }));
      }),
    );

    nextListeners.push(
      await listen<{
        session: string;
        usage: SessionUsage;
        fallback?: string;
      }>("agent://usage", (e) => {
        upd(e.payload.session, (d) => ({
          ...d,
          session: { ...d.session, usage: e.payload.usage },
        }));
      }),
    );

    nextListeners.push(
      await listen<ContextDiagnostics>("agent://context-diagnostics", (e) => {
        upd(e.payload.session, (d) => ({ ...d, contextDiag: e.payload }));
      }),
    );

    nextListeners.push(
      await listen<PermissionRequest>("agent://permission-request", (e) => {
        set({ permissionReq: e.payload });
        notifyOS(
          "BytwCode — " + (e.payload.tool || "permission"),
          e.payload.summary || "Agent is waiting for your approval",
        );
      }),
    );

    nextListeners.push(
      await listen<QuestionRequest>("agent://question", (e) => {
        set({ questionReq: e.payload });
        notifyOS(
          "BytwCode — question",
          (e.payload.question || "The agent has a question").slice(0, 140),
        );
      }),
    );

    nextListeners.push(
      await listen<{ session: string; message: string }>("agent://error", (e) => {
        showError(e.payload.message);
        notifyOS("BytwCode", e.payload.message.slice(0, 140));
      }),
    );

    // Updater progress (Rust owns the download; payload mirrors its emit).
    nextListeners.push(
      await listen<{ session: string; downloaded: number; total: number; progress: number }>(
        "update://progress",
        (e) => {
          set((st) => {
            if (st.update.phase !== "downloading") return st;
            return {
              update: {
                ...st.update,
                downloaded: e.payload.downloaded,
                total: e.payload.total,
                progress: e.payload.progress,
              },
            };
          });
        },
      ),
    );

    // If cleanup() ran while awaiting listeners, immediately dispose newly registered ones.
    if (!booted) {
      for (const fn of nextListeners) {
        try {
          fn();
        } catch {
          /* ignore */
        }
      }
      return;
    }
    unlisteners.push(...nextListeners);

    // Periodic update re-check while the app stays open (every 6 hours).
    updateTimer = window.setInterval(() => {
      if (isTauri()) void get().checkUpdate();
    }, 6 * 60 * 60 * 1000);
  },

  refreshSettings: async () => {
    const settings = await invoke<Settings>("get_settings");
    const sel =
      get().selectedModel ??
      (settings.default_provider && settings.default_model
        ? { provider: settings.default_provider, model: settings.default_model }
        : null);
    set({ settings, selectedModel: sel });
  },

  refreshSessions: async () => {
    set({ sessions: await invoke<SessionMeta[]>("list_sessions") });
  },

  selectSession: async (id) => {
    const session = await invoke<Session | null>("get_session", { id });
    if (!session) return;
    set((st) => ({
      activeId: id,
      data: {
        ...st.data,
        [id]: {
          session,
          status: st.data[id]?.status ?? "idle",
          stream: st.data[id]?.stream ?? null,
        },
      },
    }));
    await get().refreshCommands(session.cwd);
  },

  newSession: async () => {
    const session = await invoke<Session>("create_session", { cwd: null });
    await get().refreshSessions();
    set((st) => ({
      activeId: session.id,
      data: { ...st.data, [session.id]: { session, status: "idle", stream: null } },
    }));
    await get().refreshCommands(session.cwd);
  },

  removeSession: async (id) => {
    await invoke("delete_session", { id });
    const sessions = await invoke<SessionMeta[]>("list_sessions");
    set((st) => {
      const data = { ...st.data };
      delete data[id];
      return { sessions, data, activeId: st.activeId === id ? null : st.activeId };
    });
    if (!get().activeId && sessions.length > 0) {
      await get().selectSession(sessions[0].id);
    }
  },

  renameSession: async (id, title) => {
    const clean = title.trim();
    if (!clean) return;
    await invoke("rename_session", { id, title: clean });
    set((st) => {
      const cur = st.data[id];
      return {
        sessions: st.sessions.map((s) => (s.id === id ? { ...s, title: clean } : s)),
        data: cur
          ? { ...st.data, [id]: { ...cur, session: { ...cur.session, title: clean } } }
          : st.data,
      };
    });
    await get().refreshSessions();
  },

  hideSession: async (id, hidden) => {
    await invoke("hide_session", { id, hidden });
    set((st) => ({
      sessions: st.sessions.map((x) => (x.id === id ? { ...x, hidden } : x)),
      data:
        st.data[id] && st.activeId === id
          ? { ...st.data, [id]: { ...st.data[id], session: { ...st.data[id].session, hidden } } }
          : st.data,
    }));
  },

  addProject: async (id, path) => {
    const session = await invoke<Session>("add_project", { id, path });
    set((st) => ({ data: { ...st.data, [id]: { ...st.data[id], session } } }));
    await get().refreshSessions();
  },
  removeProject: async (id, path) => {
    const session = await invoke<Session>("remove_project", { id, path });
    set((st) => ({ data: { ...st.data, [id]: { ...st.data[id], session } } }));
  },
  switchProject: async (id, path) => {
    const session = await invoke<Session>("switch_project", { id, path });
    set((st) => ({ data: { ...st.data, [id]: { ...st.data[id], session } } }));
    await get().refreshSessions();
  },

  exportSession: async (id) => {
    const md = await invoke<string>("export_session", { id });
    const st = get();
    const meta = st.sessions.find((x) => x.id === id);
    const safe = (meta?.title || "session").replace(/[^w-]+/g, "_").slice(0, 60);
    const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `${safe}.md`;
    a.click();
    URL.revokeObjectURL(url);
  },

  changeCwd: async () => {
    const id = get().activeId;
    if (!id) return;
    const cwd = await invoke<string | null>("pick_folder");
    if (!cwd) return;
    const session = await invoke<Session>("set_session_cwd", { id, cwd });
    set((st) => ({
      data: { ...st.data, [id]: { ...st.data[id], session } },
    }));
    await get().refreshCommands(cwd);
    await get().refreshSessions();
  },

  refreshCommands: async (cwd) => {
    if (!cwd) {
      set({ commands: [] });
      return;
    }
    try {
      const commands = await invoke<SlashCommand[]>("list_commands", { cwd });
      set({ commands });
    } catch {
      set({ commands: [] });
    }
  },

  send: async (text, attachments, opts) => {
    const id = get().activeId;
    const hasAttachments = !!attachments && attachments.length > 0;
    if (!id || (!text.trim() && !hasAttachments)) return;
    const sel = get().selectedModel;
    try {
      const session = await invoke<Session>("send_message", {
        sessionId: id,
        text,
        provider: sel?.provider ?? null,
        model: sel?.model ?? null,
        agent: get().selectedAgent,
        attachments: hasAttachments ? attachments : null,
        files: opts?.files?.length ? opts.files : null,
        thinking: opts?.thinking ?? null,
      });
      set((st) => ({
        data: {
          ...st.data,
          [id]: { session, status: "running", stream: null },
        },
      }));
      get().refreshSessions().catch(() => {});
    } catch (e) {
      showError(String(e));
    }
  },

  resumeTurn: async () => {
    const id = get().activeId;
    if (!id) return;
    const sel = get().selectedModel;
    try {
      const session = await invoke<Session>("resume_turn", {
        sessionId: id,
        provider: sel?.provider ?? null,
        model: sel?.model ?? null,
        agent: get().selectedAgent,
      });
      set((st) => ({
        data: {
          ...st.data,
          [id]: { session, status: "running", stream: null },
        },
      }));
      get().refreshSessions().catch(() => {});
    } catch (e) {
      showError(String(e));
    }
  },

  compact: async () => {
    const id = get().activeId;
    if (!id || get().compacting) return;
    const sel = get().selectedModel;
    set({ compacting: true });
    try {
      const session = await invoke<Session>("compact_session", {
        sessionId: id,
        provider: sel?.provider ?? null,
        model: sel?.model ?? null,
      });
      set((st) => {
        const d = st.data[id];
        return d ? { data: { ...st.data, [id]: { ...d, session } } } : st;
      });
      get().refreshSessions().catch(() => {});
    } catch (e) {
      showError(String(e));
    } finally {
      set({ compacting: false });
    }
  },

  stop: async () => {
    const id = get().activeId;
    if (!id) return;
    try {
      await invoke("cancel_turn", { sessionId: id });
    } catch (e) {
      showError(String(e));
    }
  },

  respondQuestion: (answer) => {
    const q = get().questionReq;
    if (!q) return;
    set({ questionReq: null });
    invoke("respond_question", { id: q.id, answer }).catch((e) => showError(String(e)));
  },

  respondPermission: (approve, always, scoped) => {
    const p = get().permissionReq;
    if (!p) return;
    set({ permissionReq: null });
    invoke("respond_permission", {
      id: p.id,
      approve,
      always,
      scoped: scoped ?? false,
    }).catch((e) => showError(String(e)));
  },

  revokeGrant: async (grant) => {
    const id = get().activeId;
    if (!id) return;
    try {
      const session = await invoke<Session>("revoke_grant", {
        sessionId: id,
        grant: grant ?? null,
      });
      set((st) => {
        const d = st.data[id];
        return d ? { data: { ...st.data, [id]: { ...d, session } } } : st;
      });
    } catch (e) {
      showError(String(e));
    }
  },

  saveSettings: async (s) => {
    await invoke("save_settings", { settings: s });
    await get().refreshSettings();
    set({ settingsOpen: false });
  },

  setSelectedModel: (sel) => set({ selectedModel: sel }),

  setSelectedAgent: (name) => {
    const clean: AgentMode = name === "plan" || name === "review" ? name : "build";
    try {
      localStorage.setItem("bytw.agent", clean);
    } catch {
      /* ignore */
    }
    set({ selectedAgent: clean });
  },

  checkUpdate: async () => {
    if (!isTauri()) {
      set({ update: { phase: "unsupported" } });
      return;
    }
    const cur = get().update;
    if (cur.phase === "checking" || cur.phase === "downloading" || cur.phase === "ready") return;
    set({ update: { phase: "checking" } });
    try {
      const check = await invoke<UpdateCheck>("check_update");
      if (!check.available) {
        set({ update: { phase: "up-to-date" } });
        return;
      }
      set({
        update: {
          phase: "available",
          version: check.version,
          tag: check.tag || undefined,
          currentVersion: check.currentVersion,
          notes: check.notes || undefined,
          date: check.pubDate || undefined,
        },
      });
    } catch (e) {
      set({ update: { phase: "error", error: String(e) } });
    }
  },

  installUpdate: async () => {
    const cur = get().update;
    if (cur.phase === "downloading" || cur.phase === "ready") return;
    set({
      update: {
        ...cur,
        phase: "downloading",
        downloaded: 0,
        total: undefined,
        progress: 0,
        error: undefined,
      },
    });
    try {
      // Progress arrives via update://progress events (see init listener).
      // On success Rust spawns the installer detached and exits the app;
      // the installer's /RELAUNCH flag starts the updated build.
      await invoke("download_and_install_update");
      set((st) => ({ update: { ...st.update, phase: "ready", progress: 100 } }));
    } catch (e) {
      set((st) => ({ update: { ...st.update, phase: "error", error: String(e) } }));
    }
  },
  openSettings: () => set({ settingsOpen: true }),
  openUpdateConfirm: () => set({ updateConfirmOpen: true }),
  closeUpdateConfirm: () => set({ updateConfirmOpen: false }),
  toggleTerminal: () => set((st) => ({ terminalOpen: !st.terminalOpen })),
  openUsage: () => set({ usageOpen: true }),
  closeUsage: () => set({ usageOpen: false }),
  closeSettings: () => set({ settingsOpen: false }),
}));

export function showError(message: string, source = "app") {
  logDiagnostic("error", source, message);
  set2({ lastError: message });
  if (errorTimer) clearTimeout(errorTimer);
  errorTimer = setTimeout(() => set2({ lastError: null }), 8000);
}

function set2(patch: Partial<Store>) {
  useStore.setState(patch);
}

export function providerDisplayName(p: ProviderConfig): string {
  return p.name || (p.kind === "anthropic" ? "Anthropic" : "OpenAI-compatible");
}

export function useT(): T {
  return dict[useStore((s) => s.lang)];
}

// ===== Think levels =====
export type ThinkLevel = "default" | "none" | "low" | "medium" | "high" | "extra" | "max";

export const THINK_BUDGET: Record<Exclude<ThinkLevel, "default">, number> = {
  none: 0,
  low: 4096,
  medium: 8192,
  high: 16384,
  extra: 32768,
  max: 63999,
};

/** Legacy ids from earlier builds map onto the current scale. */
const THINK_ALIASES: Record<string, ThinkLevel> = {
  auto: "default",
  off: "none",
  ultra: "max",
};

/** Reasoning-effort labels — English in every locale (level identifiers,
 * like Build/Plan/Review). */
export const THINK_LABELS: Record<ThinkLevel, string> = {
  default: "Default",
  none: "None",
  low: "Low",
  medium: "Medium",
  high: "High",
  extra: "Extra high",
  max: "Max",
};

export function nextThinkLevel(level: ThinkLevel): ThinkLevel {
  const order: ThinkLevel[] = ["default", "none", "low", "medium", "high", "extra", "max"];
  return order[(order.indexOf(level) + 1) % order.length];
}

function detectThinkLevel(): ThinkLevel {
  try {
    const v = localStorage.getItem("bytw.think");
    const id = v && (THINK_ALIASES[v] ?? v);
    if (id && ["default", "none", "low", "medium", "high", "extra", "max"].includes(id)) {
      return id as ThinkLevel;
    }
  } catch {
    /* ignore */
  }
  return "default";
}
