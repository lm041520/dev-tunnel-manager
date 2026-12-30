import React, { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import {
  Terminal as TerminalIcon,
  X,
  Maximize2,
  Minimize2,
  RotateCw,
  Trash2,
  ExternalLink,
} from "lucide-react";
import type { ServerProfile } from "../types";
import { ipcCall, onDaemonEvent, terminalWriteFast } from "../lib/ipc";

interface TerminalDrawerProps {
  open: boolean;
  profile?: ServerProfile;
  onClose: () => void;
  onOpenExternal: (profileId: string) => void;
  onToast: (msg: string, isError?: boolean) => void;
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export const TerminalDrawer: React.FC<TerminalDrawerProps> = ({
  open,
  profile,
  onClose,
  onOpenExternal,
  onToast,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const sessionIdRef = useRef<string | null>(null);

  const [expanded, setExpanded] = useState(false);
  const [status, setStatus] = useState<"connecting" | "connected" | "closed">("connecting");
  const [reconnectSeq, setReconnectSeq] = useState(0);

  useEffect(() => {
    if (!open || !profile) return;

    let cancelled = false;
    let unlisten: (() => void) | undefined;
    const encoder = new TextEncoder();

    const term = new Terminal({
      cursorBlink: true,
      cursorStyle: "bar",
      fontFamily: '"Cascadia Code", "JetBrains Mono", Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.35,
      scrollback: 3000,
      theme: {
        background: "#11131a",
        foreground: "#e4e7f0",
        cursor: "#738aff",
        selectionBackground: "rgba(115, 138, 255, 0.28)",
        black: "#1e212b",
        red: "#fb7185",
        green: "#34d399",
        yellow: "#fbbf24",
        blue: "#60a5fa",
        magenta: "#c084fc",
        cyan: "#22d3ee",
        white: "#e2e8f0",
        brightBlack: "#525866",
        brightRed: "#fda4af",
        brightGreen: "#6ee7b7",
        brightYellow: "#fde68a",
        brightBlue: "#93c5fd",
        brightMagenta: "#d8b4fe",
        brightCyan: "#67e8f9",
        brightWhite: "#ffffff",
      },
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    termRef.current = term;
    fitRef.current = fitAddon;

    if (containerRef.current) {
      containerRef.current.innerHTML = "";
      term.open(containerRef.current);
      fitAddon.fit();
      term.focus();
    }

    // Smart Ctrl+C / Ctrl+V: copy when text is selected, send ^C (SIGINT) when nothing selected.
    term.attachCustomKeyEventHandler((ev) => {
      if (ev.type !== "keydown") return true;
      const key = ev.key.toLowerCase();
      if ((ev.ctrlKey || ev.metaKey) && !ev.altKey && key === "c") {
        if (term.hasSelection()) {
          const text = term.getSelection();
          if (text) {
            navigator.clipboard.writeText(text).catch(() => {});
            onToast("已复制选中内容");
          }
          term.clearSelection();
          return false;
        }
        return true; // No selection -> let xterm send ^C (SIGINT)
      }
      if ((ev.ctrlKey || ev.metaKey) && !ev.altKey && key === "v") {
        navigator.clipboard
          .readText()
          .then((clip) => {
            const sid = sessionIdRef.current;
            if (sid && clip) {
              terminalWriteFast(sid, bytesToBase64(encoder.encode(clip)));
            }
          })
          .catch(() => {});
        return false;
      }
      return true;
    });

    setStatus("connecting");
    term.writeln(
      `\x1b[38;5;105m● 正在通过复用 SSH 通道连接 ${profile.username}@${profile.host}:${profile.ssh_port} ...\x1b[0m`
    );

    const dataDisposable = term.onData((data) => {
      const sid = sessionIdRef.current;
      if (!sid) return;
      const b64 = bytesToBase64(encoder.encode(data));
      terminalWriteFast(sid, b64);
    });

    const resizeObserver = new ResizeObserver(() => {
      if (!fitRef.current || !termRef.current) return;
      try {
        fitRef.current.fit();
        const sid = sessionIdRef.current;
        if (sid) {
          ipcCall({
            type: "terminal_resize",
            session_id: sid,
            cols: termRef.current.cols,
            rows: termRef.current.rows,
          }).catch(() => {});
        }
      } catch {
        // Ignore transient layout measurements
      }
    });
    if (containerRef.current) resizeObserver.observe(containerRef.current);

    (async () => {
      unlisten = await onDaemonEvent((ev: any) => {
        if (cancelled) return;
        if (ev.type === "terminal_output" && ev.session_id === sessionIdRef.current) {
          try {
            term.write(base64ToBytes(ev.data_b64));
          } catch {
            // ignore malformed frame
          }
        } else if (ev.type === "terminal_closed" && ev.session_id === sessionIdRef.current) {
          setStatus("closed");
          sessionIdRef.current = null;
          term.writeln(`\r\n\x1b[33m● ${ev.reason || "终端连接已关闭"}\x1b[0m`);
        }
      });

      try {
        const cols = term.cols || 100;
        const rows = term.rows || 28;
        const resp = await ipcCall({
          type: "open_terminal",
          profile_id: profile.id,
          cols,
          rows,
        });
        if (cancelled) {
          if (resp?.type === "terminal_opened") {
            ipcCall({ type: "close_terminal", session_id: resp.session_id }).catch(() => {});
          }
          return;
        }
        if (resp?.type === "terminal_opened") {
          sessionIdRef.current = resp.session_id;
          setStatus("connected");
          term.clear();
          term.focus();
        } else {
          const msg = resp?.message || "无法打开内置 SSH 终端";
          setStatus("closed");
          term.writeln(`\r\n\x1b[31m✖ ${msg}\x1b[0m`);
          onToast(msg, true);
        }
      } catch (err: any) {
        if (!cancelled) {
          setStatus("closed");
          term.writeln(`\r\n\x1b[31m✖ ${String(err)}\x1b[0m`);
        }
      }
    })();

    return () => {
      cancelled = true;
      resizeObserver.disconnect();
      dataDisposable.dispose();
      unlisten?.();
      const sid = sessionIdRef.current;
      sessionIdRef.current = null;
      if (sid) {
        ipcCall({ type: "close_terminal", session_id: sid }).catch(() => {});
      }
      term.dispose();
      termRef.current = null;
      fitRef.current = null;
    };
  }, [open, profile?.id, reconnectSeq]);

  // Refit terminal when expand/collapse transition completes
  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => {
      try {
        fitRef.current?.fit();
        const sid = sessionIdRef.current;
        if (sid && termRef.current) {
          ipcCall({
            type: "terminal_resize",
            session_id: sid,
            cols: termRef.current.cols,
            rows: termRef.current.rows,
          }).catch(() => {});
        }
      } catch {
        // ignore
      }
    }, 240);
    return () => clearTimeout(t);
  }, [expanded, open]);

  return (
    <AnimatePresence>
      {open && profile && (
        <motion.section
          initial={{ y: "100%", opacity: 0.8 }}
          animate={{ y: 0, opacity: 1 }}
          exit={{ y: "100%", opacity: 0.8 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
          className={`fixed left-[220px] right-0 bottom-0 z-40 bg-[#11131a]/98 backdrop-blur-2xl border-t border-white/10 shadow-[0_-16px_48px_rgba(0,0,0,0.45)] flex flex-col ${
            expanded ? "top-12" : "h-[420px]"
          }`}
        >
          {/* Terminal Top Bar */}
          <div className="h-10 px-4 border-b border-white/10 flex items-center justify-between gap-2 shrink-0 bg-white/[0.02]">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-6 h-6 rounded-md bg-indigo-500/20 text-indigo-400 flex items-center justify-center shrink-0">
                <TerminalIcon className="w-3.5 h-3.5" />
              </div>
              <span className="font-mono text-[12.5px] font-medium text-zinc-100 truncate">
                {profile.username}@{profile.host}
              </span>
              <span
                className={`text-[11px] px-2 py-0.5 rounded-full font-medium ${
                  status === "connected"
                    ? "bg-emerald-500/15 text-emerald-400"
                    : status === "connecting"
                      ? "bg-amber-500/15 text-amber-300"
                      : "bg-rose-500/15 text-rose-400"
                }`}
              >
                ●{" "}
                {status === "connected"
                  ? "已连接 · PTY"
                  : status === "connecting"
                    ? "连接中..."
                    : "已断开"}
              </span>
            </div>

            <div className="flex items-center gap-1 text-zinc-400">
              <button
                onClick={() => termRef.current?.clear()}
                title="清屏"
                className="p-1.5 rounded-lg hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => setReconnectSeq((n) => n + 1)}
                title="重新连接"
                className="p-1.5 rounded-lg hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                <RotateCw className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => onOpenExternal(profile.id)}
                title="在系统外部终端打开"
                className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                <ExternalLink className="w-3 h-3" />
                外部终端
              </button>
              <button
                onClick={() => setExpanded(!expanded)}
                title={expanded ? "还原高度" : "全屏展开"}
                className="p-1.5 rounded-lg hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                {expanded ? (
                  <Minimize2 className="w-3.5 h-3.5" />
                ) : (
                  <Maximize2 className="w-3.5 h-3.5" />
                )}
              </button>
              <button
                onClick={onClose}
                title="关闭终端"
                className="p-1.5 rounded-lg hover:text-white hover:bg-rose-500/80 transition cursor-pointer ml-0.5"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          {/* xterm.js Canvas */}
          <div ref={containerRef} className="flex-1 min-h-0 p-2.5 overflow-hidden select-text" />
        </motion.section>
      )}
    </AnimatePresence>
  );
};
