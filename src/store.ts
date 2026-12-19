import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { dict, type T } from "./i18n";
import type {
  AgentInfo,
  AgentStatus,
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
import { detectLang, persistLang, type Lang } from "./i18n";

export type Theme = "light" | "dark";

let pendingUpdate: Update | null = null;

function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function detectAgent(): string {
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
}

interface Store {
  settings: Settings | null;
  sessions: SessionMeta[];
  activeId: string | null;
  data: Record<string, SessionData>;
  permissionReq: PermissionRequest | null;
  settingsOpen: boolean;
  usageOpen: boolean;
  selectedModel: { provider: string; model: string } | null;
  selectedAgent: string;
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

  init: () => Promise<void>;
  refreshSettings: () => Promise<void>;
  refreshSessions: () => Promise<void>;
  selectSession: (id: string) => Promise<void>;
  newSession: () => Promise<void>;
  removeSession: (id: string) => Promise<void>;
  renameSession: (id: string, title: string) => Promise<void>;
  changeCwd: () => Promise<void>;
  send: (text: string, attachments?: ImageAttachment[]) => Promise<void>;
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
  openUsage: () => void;
  closeUsage: () => void;
  closeSettings: () => void;
}

let unlisteners: UnlistenFn[] = [];
let booted = false;
let errorTimer: ReturnType<typeof setTimeout> | null = null;

export const useStore = create<Store>()((set, get) => ({
  settings: null,
  sessions: [],
  activeId: null,
  data: {},
  permissionReq: null,
  settingsOpen: false,
  usageOpen: false,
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
    } catch (e) {
      showError(String(e));
    }
    set({ booted: true });

    // Silent update probe on startup (desktop builds only).
    if (isTauri()) void get().checkUpdate();

    const upd = (sessionId: string, patch: (d: SessionData) => SessionData) => {
      const d = get().data[sessionId];
      if (!d) return;
      set({ data: { ...get().data, [sessionId]: patch(d) } });
    };

    unlisteners.push(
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

    unlisteners.push(
      await listen<{ session: string; id?: string; delta: string }>("agent://reasoning", (e) => {
        const { session, delta, id } = e.payload;
        if (id) return; // subagent reasoning stays out of the main stream
        upd(session, (d) => ({
          ...d,
          stream: d.stream
            ? { ...d.stream, reasoning: (d.stream.reasoning ?? "") + delta }
            : d.stream,
        }));
      }),
    );

    unlisteners.push(
      await listen<{ session: string; todos: TodoItem[] }>("agent://todos", (e) => {
        const { session, todos } = e.payload;
        upd(session, (d) => ({ ...d, session: { ...d.session, todos } }));
      }),
    );

    unlisteners.push(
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

    unlisteners.push(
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

    unlisteners.push(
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

    unlisteners.push(
      await listen<{ session: string; message: Message }>("agent://message-complete", (e) => {
        const { session, message } = e.payload;
        upd(session, (d) => {
          const isAssistant = message.role === "assistant";
          const skip = message.role === "user" && message.blocks.every((b) => b.type === "tool_result");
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

    unlisteners.push(
      await listen<{ session: string; state: AgentStatus }>("agent://status", (e) => {
        upd(e.payload.session, (d) => ({ ...d, status: e.payload.state }));
      }),
    );

    unlisteners.push(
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

    unlisteners.push(
      await listen<PermissionRequest>("agent://permission-request", (e) => {
        set({ permissionReq: e.payload });
      }),
    );

    unlisteners.push(
      await listen<{ session: string; message: string }>("agent://error", (e) => {
        showError(e.payload.message);
      }),
    );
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
    set({
      activeId: id,
      data: { ...get().data, [id]: { session, status: "idle", stream: null } },
    });
    await get().refreshCommands(session.cwd);
  },

  newSession: async () => {
    // No folder picker — start chatting immediately (opencode-style). The
    // working directory defaults to the last used one (or home) and can be
    // changed any time from the top bar.
    const session = await invoke<Session>("create_session", { cwd: null });
    await get().refreshSessions();
    set({
      activeId: session.id,
      data: { ...get().data, [session.id]: { session, status: "idle", stream: null } },
    });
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
    await invoke("rename_session", { id, title });
    await get().refreshSessions();
  },

  changeCwd: async () => {
    const id = get().activeId;
    if (!id) return;
    const cwd = await invoke<string | null>("pick_folder");
    if (!cwd) return;
    const session = await invoke<Session>("set_session_cwd", { id, cwd });
    set({ data: { ...get().data, [id]: { ...get().data[id], session } } });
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

  send: async (text, attachments) => {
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
      });
      set({
        data: {
          ...get().data,
          [id]: { session, status: "running", stream: null },
        },
      });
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
      set({
        data: {
          ...get().data,
          [id]: { session, status: "running", stream: null },
        },
      });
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
      const d = get().data[id];
      if (d) {
        set({ data: { ...get().data, [id]: { ...d, session } } });
      }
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
      const d = get().data[id];
      if (d) set({ data: { ...get().data, [id]: { ...d, session } } });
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
    const clean = name === "plan" ? "plan" : "build";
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
    if (cur.phase === "available" && pendingUpdate) return;
    set({ update: { phase: "checking" } });
    try {
      const update = await check();
      if (!update) {
        pendingUpdate = null;
        set({ update: { phase: "up-to-date" } });
        return;
      }
      pendingUpdate = update;
      set({
        update: {
          phase: "available",
          version: update.version,
          currentVersion: update.currentVersion,
          notes: update.body ?? undefined,
          date: update.date ?? undefined,
        },
      });
    } catch (e) {
      set({ update: { phase: "error", error: String(e) } });
    }
  },

  installUpdate: async () => {
    const update = pendingUpdate;
    if (!update) return;
    const cur = get().update;
    if (cur.phase === "downloading" || cur.phase === "ready") return;
    let downloaded = 0;
    let total: number | undefined;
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
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength;
          set({
            update: { ...get().update, phase: "downloading", total, downloaded: 0, progress: 0 },
          });
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          const progress =
            total && total > 0 ? Math.min(100, Math.round((downloaded / total) * 100)) : undefined;
          set({ update: { ...get().update, downloaded, total, progress } });
        } else {
          set({ update: { ...get().update, phase: "ready", progress: 100 } });
        }
      });
      set({ update: { ...get().update, phase: "ready", progress: 100 } });
      // Windows: the passive installer was launched and the app is exiting.
      // macOS/Linux: relaunch picks up the freshly installed version.
      await relaunch();
    } catch (e) {
      set({ update: { ...get().update, phase: "error", error: String(e) } });
    }
  },

  openSettings: () => set({ settingsOpen: true }),
  openUsage: () => set({ usageOpen: true }),
  closeUsage: () => set({ usageOpen: false }),
  closeSettings: () => set({ settingsOpen: false }),
}));

export function showError(message: string) {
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
