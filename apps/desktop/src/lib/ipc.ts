import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { DaemonStatusPayload } from "../types";

export async function ipcCall(req: Record<string, unknown>): Promise<any> {
  return invoke("ipc_request", { req });
}

export function terminalWriteFast(sessionId: string, dataB64: string): void {
  invoke("terminal_write_fast", { sessionId, dataB64 }).catch(() => {});
}

export async function getDaemonStatus(): Promise<DaemonStatusPayload> {
  return invoke("get_daemon_status");
}

export function onDaemonEvent(cb: (event: any) => void): Promise<UnlistenFn> {
  return listen("daemon-event", (ev) => cb(ev.payload));
}

export function onDaemonStatus(cb: (status: DaemonStatusPayload) => void): Promise<UnlistenFn> {
  return listen<DaemonStatusPayload>("daemon-status", (ev) => cb(ev.payload));
}
