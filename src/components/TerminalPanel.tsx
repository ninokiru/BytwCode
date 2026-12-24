import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { useT } from "../store";
import { Icon } from "./Icon";

/**
 * Integrated terminal: bottom dock with a real PTY (ConPTY on Windows).
 * Output streams over `terminal://output` (base64 frames — PTY reads can
 * split multi-byte UTF-8, so bytes travel and xterm.js decodes them).
 */
export function TerminalPanel({
  cwd,
  onClose,
}: {
  cwd: string | null;
  onClose: () => void;
}) {
  const t = useT();
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const idRef = useRef<string | null>(null);
  const [ready, setReady] = useState(false);
  const cwdRef = useRef(cwd);
  cwdRef.current = cwd;

  useEffect(() => {
    if (!hostRef.current || termRef.current) return;
    const term = new Terminal({
      fontSize: 12.5,
      fontFamily: "Consolas, 'Courier New', monospace",
      cursorBlink: true,
      allowProposedApi: true,
      theme: {
        background: "#00000000",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(hostRef.current);
    termRef.current = term;
    fitRef.current = fit;

    let unlisteners: UnlistenFn[] = [];
    let disposed = false;

    (async () => {
      term.onData((data) => {
        const id = idRef.current;
        if (!id) return;
        const b64 = btoa(
          Array.from(new TextEncoder().encode(data))
            .map((b) => String.fromCharCode(b))
            .join(""),
        );
        void invoke("terminal_write", { id, data: b64 }).catch(() => {});
      });

      unlisteners.push(
        await listen<{ id: string; data: string; closed?: boolean }>(
          "terminal://output",
          (e) => {
            if (e.payload.id !== idRef.current) return;
            if (e.payload.closed) {
              term.write("\r\n\x1b[2m[process exited]\x1b[0m\r\n");
              idRef.current = null;
              return;
            }
            const bytes = Uint8Array.from(atob(e.payload.data), (c) =>
              c.charCodeAt(0),
            );
            term.write(bytes);
          },
        ),
      );

      try {
        const id = await invoke<string>("terminal_create", {
          cwd: cwdRef.current,
          cols: term.cols,
          rows: term.rows,
        });
        if (disposed) {
          void invoke("terminal_close", { id }).catch(() => {});
          return;
        }
        idRef.current = id;
        setReady(true);
        requestAnimationFrame(() => {
          fitRef.current?.fit();
          term.focus();
        });
      } catch (e) {
        term.write(`\r\n\x1b[31m${String(e)}\x1b[0m\r\n`);
      }

      // keep ConPTY size in sync with the DOM
      const onResize = () => {
        const id = idRef.current;
        if (!id) return;
        fitRef.current?.fit();
        void invoke("terminal_resize", {
          id,
          cols: term.cols,
          rows: term.rows,
        }).catch(() => {});
      };
      window.addEventListener("resize", onResize);
      const ro = new ResizeObserver(onResize);
      ro.observe(hostRef.current!);
      unlisteners.push(() => window.removeEventListener("resize", onResize));
      unlisteners.push(() => ro.disconnect());
    })();

    return () => {
      disposed = true;
      for (const u of unlisteners) {
        try {
          u();
        } catch {
          /* ignore */
        }
      }
      const id = idRef.current;
      if (id) void invoke("terminal_close", { id }).catch(() => {});
      idRef.current = null;
      term.dispose();
      termRef.current = null;
    };
    // mount once — the panel is keyed by open state
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="terminal-panel">
      <div className="terminal-head">
        <span className="terminal-title">
          <Icon name="terminal" size={13} /> {t.terminalTitle}
          {cwd && <span className="terminal-cwd">{cwd}</span>}
        </span>
        <button
          type="button"
          className="flex h-6 w-6 items-center justify-center rounded-md text-zinc-400 hover:bg-white/10 hover:text-zinc-100"
          title={t.close}
          onClick={onClose}
        >
          <Icon name="close" size={13} />
        </button>
      </div>
      <div className="terminal-host" ref={hostRef} data-ready={ready} />
    </div>
  );
}
