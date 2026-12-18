import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { dict, type T } from "./i18n";
import type {
  AgentStatus,
  Message,
  PermissionRequest,
  ProviderConfig,
  Session,
  SessionMeta,
  Settings,
} from "./types";
import { detectLang, persistLang, type Lang } from "./i18n";

export type Theme = "light" | "dark";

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
}

export interface StreamState {
  text: string;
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
  selectedModel: { provider: string; model: string } | null;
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
  send: (text: string) => Promise<void>;
  stop: () => Promise<void>;
  respondPermission: (approve: boolean, always: boolean) => void;
  saveSettings: (s: Settings) => Promise<void>;
  setSelectedModel: (sel: { provider: string; model: string } | null) => void;
  openSettings: () => void;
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
  selectedModel: null,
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
      await get().refreshSessions();
      const sessions = get().sessions;
      if (sessions.length > 0) await get().selectSession(sessions[0].id);
    } catch (e) {
      showError(String(e));
    }
    set({ booted: true });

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
            tools: d.stream?.tools ?? [],
          },
        }));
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
              tools: [
                ...(d.stream?.tools ?? []).filter((t) => t.id !== id),
                { id, name, input, done: false, output: "", isError: false },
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
                  text: d.stream.text,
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
  },

  newSession: async () => {
    const cwd = await invoke<string | null>("pick_folder");
    if (!cwd) return;
    const session = await invoke<Session>("create_session", { cwd });
    await get().refreshSessions();
    set({
      activeId: session.id,
      data: { ...get().data, [session.id]: { session, status: "idle", stream: null } },
    });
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
    await get().refreshSessions();
  },

  send: async (text) => {
    const id = get().activeId;
    if (!id || !text.trim()) return;
    const sel = get().selectedModel;
    try {
      const session = await invoke<Session>("send_message", {
        sessionId: id,
        text,
        provider: sel?.provider ?? null,
        model: sel?.model ?? null,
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

  stop: async () => {
    const id = get().activeId;
    if (!id) return;
    try {
      await invoke("cancel_turn", { sessionId: id });
    } catch (e) {
      showError(String(e));
    }
  },

  respondPermission: (approve, always) => {
    const p = get().permissionReq;
    if (!p) return;
    set({ permissionReq: null });
    invoke("respond_permission", { id: p.id, approve, always }).catch((e) => showError(String(e)));
  },

  saveSettings: async (s) => {
    await invoke("save_settings", { settings: s });
    await get().refreshSettings();
    set({ settingsOpen: false });
  },

  setSelectedModel: (sel) => set({ selectedModel: sel }),
  openSettings: () => set({ settingsOpen: true }),
  closeSettings: () => set({ settingsOpen: false }),
}));

function showError(message: string) {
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
