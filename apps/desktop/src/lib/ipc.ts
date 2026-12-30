import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { DaemonStatusPayload } from "../types";
import { DEMO_QUERY_RESULT, DEMO_SNAPSHOT, isDemoMode } from "./demoData";

export async function ipcCall(req: Record<string, unknown>): Promise<any> {
  if (isDemoMode()) {
    switch (req.type) {
      case "get_snapshot":
        return { type: "snapshot", ...DEMO_SNAPSHOT };
      case "run_db_query":
        return { type: "db_query", ...DEMO_QUERY_RESULT };
      case "list_cloud_checkpoints":
        return {
          type: "cloud_checkpoints",
          profile_id: "dev-cloud",
          items: DEMO_SNAPSHOT.cloud_checkpoints["dev-cloud"] ?? [],
        };
      default:
        return { type: "ok" };
    }
  }
  return invoke("ipc_request", { req });
}

export function terminalWriteFast(sessionId: string, dataB64: string): void {
  if (isDemoMode()) return;
  invoke("terminal_write_fast", { sessionId, dataB64 }).catch(() => {});
}

export async function getDaemonStatus(): Promise<DaemonStatusPayload> {
  if (isDemoMode()) {
    return { connected: true, daemon_version: "0.1.0", error: null };
  }
  return invoke("get_daemon_status");
}

export function onDaemonEvent(cb: (event: any) => void): Promise<UnlistenFn> {
  if (isDemoMode()) return Promise.resolve(() => {});
  return listen("daemon-event", (ev) => cb(ev.payload));
}

export function onDaemonStatus(cb: (status: DaemonStatusPayload) => void): Promise<UnlistenFn> {
  if (isDemoMode()) return Promise.resolve(() => {});
  return listen<DaemonStatusPayload>("daemon-status", (ev) => cb(ev.payload));
}
