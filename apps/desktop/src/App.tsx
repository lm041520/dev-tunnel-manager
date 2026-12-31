import React, { useCallback, useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AnimatePresence, motion } from "motion/react";
import NumberFlow from "@number-flow/react";
import {
  LayoutGrid,
  Layers,
  ListTree,
  Database,
  GitCompare,
  Sparkles,
  Plus,
  Search,
  Minus,
  Square,
  X,
  Moon,
  Sun,
  Rocket,
  CheckCircle2,
  AlertCircle,
  ShieldCheck,
  Terminal,
  Power,
  Cpu,
  Languages,
  Pencil,
  Trash2,
} from "lucide-react";
import type {
  AgentConfig,
  DbKind,
  DbQueryResult,
  DockerDiskUsage,
  DockerOp,
  EnvInspectionReport,
  ExternalToolsConfig,
  FullSnapshot,
  LocalServiceConfig,
  PreflightReport,
  QuerySnippet,
  ServerProfile,
  SyncDirection,
  TunnelPreset,
  TunnelRule,
  UiLanguage,
} from "./types";
import { getDaemonStatus, ipcCall, onDaemonEvent, onDaemonStatus } from "./lib/ipc";
import {
  DEMO_QUERY_RESULT,
  DEMO_SNAPSHOT,
  getDemoInitialLang,
  getDemoInitialTab,
  isDemoMode,
} from "./lib/demoData";
import { I18nProvider } from "./lib/i18n";
import { Modal } from "./components/Modal";
import { LogDrawer } from "./components/LogDrawer";
import { MemoryDrawer, type MemoryDrawerTab } from "./components/MemoryDrawer";
import { TerminalDrawer } from "./components/TerminalDrawer";
import { OverviewView } from "./views/OverviewView";
import { DockerView } from "./views/DockerView";
import { LocalServicesView } from "./views/LocalServicesView";
import { DiagnosticsView } from "./views/DiagnosticsView";
import { DataQueryView } from "./views/DataQueryView";
import { SyncView } from "./views/SyncView";
import { AgentView, type AgentQuotedLog } from "./views/AgentView";

type TabId = "overview" | "local" | "docker" | "diagnostics" | "data" | "sync" | "agent";

const EMPTY_SNAPSHOT: FullSnapshot = {
  config: {
    profiles: [],
    ui: { theme: "light", language: "zh_cn", auto_launch: false },
    snippets: [],
    external_tools: {},
    agent: {
      base_url: "https://api.deepseek.com",
      model: "deepseek-flash",
      max_tool_steps: 6,
    },
    local_services: [],
  },
  tunnels: [],
  metrics: [],
  containers: [],
  snapshot_stats: { snapshot_count: 0, max_retained: 5, total_bytes: 0, items: [] },
  sync_progress: null,
  pending_prompts: [],
  recent_logs: [],
  agent_sessions: [],
  active_agent_session_id: null,
  agent_messages: [],
  agent_busy: false,
  query_history: [],
  custom_container_groups: {},
  container_group_overrides: {},
  local_services_runtime: [],
  cloud_checkpoints: {},
  cloud_checkpoint_progress: null,
};

export const App: React.FC = () => {
  const [connected, setConnected] = useState(() => isDemoMode());
  const [daemonVersion, setDaemonVersion] = useState<string | null>(() =>
    isDemoMode() ? "0.1.0" : null
  );
  const [snapshot, setSnapshot] = useState<FullSnapshot>(() =>
    isDemoMode() ? DEMO_SNAPSHOT : EMPTY_SNAPSHOT
  );
  const [activeTab, setActiveTab] = useState<TabId>(() => {
    if (isDemoMode()) {
      const t = getDemoInitialTab();
      const valid: TabId[] = ["overview", "local", "docker", "diagnostics", "data", "sync", "agent"];
      if (t && valid.includes(t as TabId)) return t as TabId;
    }
    return "overview";
  });
  const [selectedProfileId, setSelectedProfileId] = useState<string | null>(() =>
    isDemoMode() ? DEMO_SNAPSHOT.config.profiles[0]?.id ?? null : null
  );
  const [dark, setDark] = useState(false);
  const [lang, setLang] = useState<UiLanguage>(() =>
    isDemoMode() ? getDemoInitialLang() ?? "zh_cn" : "zh_cn"
  );
  const isEn = lang === "en_us";
  const t = useCallback((zh: string, en: string) => (isEn ? en : zh), [isEn]);
  const [toast, setToast] = useState<{
    msg: string;
    isError: boolean;
    action?: { label: string; onClick: () => void };
  } | null>(null);

  // Sub-view state & modals
  const [dockerDisk, setDockerDisk] = useState<DockerDiskUsage | null>(null);
  const [queryResult, setQueryResult] = useState<DbQueryResult | null>(() =>
    isDemoMode() ? DEMO_QUERY_RESULT : null
  );
  const [queryLoading, setQueryLoading] = useState(false);
  const [envReport, setEnvReport] = useState<EnvInspectionReport | null>(null);
  const [preflightModal, setPreflightModal] = useState<PreflightReport | null>(null);
  const [logsDrawer, setLogsDrawer] = useState<{
    profileId: string;
    name: string;
    logs: string;
    tail: number;
  } | null>(null);
  const [profileModalOpen, setProfileModalOpen] = useState(false);
  const [editingProfileId, setEditingProfileId] = useState<string | null>(null);
  const [deleteProfileConfirm, setDeleteProfileConfirm] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [memoryOpen, setMemoryOpen] = useState(false);
  const [memoryInitialTab, setMemoryInitialTab] = useState<MemoryDrawerTab>("global");
  const [cmdOpen, setCmdOpen] = useState(false);
  const [cmdQuery, setCmdQuery] = useState("");
  const [localServiceLogs, setLocalServiceLogs] = useState<Record<string, string[]>>({});
  const [agentQuotes, setAgentQuotes] = useState<AgentQuotedLog[]>([]);
  const [pendingDbDraft, setPendingDbDraft] = useState<{ dbKind: DbKind; query: string } | null>(null);

  const handleQuoteToAgent = useCallback(
    (q: { source: string; content: string; lineCount: number }) => {
      if (q.content) {
        setAgentQuotes((prev) => [
          ...prev.slice(-2),
          {
            id: `q-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
            source: q.source,
            content: q.content,
            lineCount: q.lineCount,
          },
        ]);
      }
      setActiveTab("agent");
    },
    []
  );

  // Add server profile form
  const [srvName, setSrvName] = useState("");
  const [srvHost, setSrvHost] = useState("");
  const [srvUser, setSrvUser] = useState("ubuntu");
  const [srvPort, setSrvPort] = useState("22");
  const [srvKey, setSrvKey] = useState("~/.ssh/id_rsa");

  const showToast = useCallback(
    (msg: string, isError = false, action?: { label: string; onClick: () => void }) => {
      setToast({ msg, isError, action });
    },
    []
  );

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), toast.action ? 10000 : 4200);
    return () => clearTimeout(t);
  }, [toast]);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark);
  }, [dark]);

  // Clear per-server transient view caches whenever active server switches
  useEffect(() => {
    setDockerDisk(null);
    setEnvReport(null);
    if (!isDemoMode()) setQueryResult(null);
  }, [selectedProfileId]);

  const fetchSnapshot = useCallback(async () => {
    try {
      const resp = await ipcCall({ type: "get_snapshot" });
      if (resp?.type === "snapshot") {
        setSnapshot(resp as FullSnapshot);
        setDark(resp.config?.ui?.theme === "dark");
        if (!isDemoMode() && (resp.config?.ui?.language === "en_us" || resp.config?.ui?.language === "zh_cn")) {
          setLang(resp.config.ui.language);
        }
        setSelectedProfileId((prev) =>
          prev && resp.config.profiles.some((p: ServerProfile) => p.id === prev)
            ? prev
            : resp.config.profiles[0]?.id ?? null
        );
      }
    } catch {
      // Daemon might still be connecting
    }
  }, []);

  useEffect(() => {
    let unlistenEv: (() => void) | undefined;
    let unlistenSt: (() => void) | undefined;

    (async () => {
      const st = await getDaemonStatus();
      setConnected(st.connected);
      setDaemonVersion(st.daemon_version ?? null);
      if (st.connected) fetchSnapshot();

      unlistenSt = await onDaemonStatus((s) => {
        setConnected(s.connected);
        setDaemonVersion(s.daemon_version ?? null);
        if (s.connected) fetchSnapshot();
        else if (s.error) showToast(s.error, true);
      });

      unlistenEv = await onDaemonEvent((ev: any) => {
        switch (ev.type) {
          case "tunnel_status_changed":
            setSnapshot((prev) => {
              const idx = prev.tunnels.findIndex(
                (t) => t.profile_id === ev.profile_id && t.tunnel_id === ev.tunnel_id
              );
              const next = [...prev.tunnels];
              if (idx >= 0) next[idx] = ev;
              else next.push(ev);
              return { ...prev, tunnels: next };
            });
            break;
          case "metrics_updated":
            setSnapshot((prev) => {
              const idx = prev.metrics.findIndex((m) => m.profile_id === ev.profile_id);
              const next = [...prev.metrics];
              if (idx >= 0) next[idx] = ev;
              else next.push(ev);
              return { ...prev, metrics: next };
            });
            break;
          case "containers_updated":
            setSnapshot((prev) => ({
              ...prev,
              containers: [
                ...prev.containers.filter(
                  (c) => c.profile_id && c.profile_id !== ev.profile_id
                ),
                ...(ev.containers ?? []).map((c: any) => ({
                  ...c,
                  profile_id: c.profile_id || ev.profile_id,
                })),
              ],
            }));
            break;
          case "diagnostic_log":
            setSnapshot((prev) => ({
              ...prev,
              recent_logs: [...prev.recent_logs.slice(-199), ev],
            }));
            break;
          case "sync_progress_updated":
            setSnapshot((prev) => ({ ...prev, sync_progress: ev }));
            if (!ev.is_running) fetchSnapshot();
            break;
          case "prompt_added":
            setSnapshot((prev) => ({
              ...prev,
              pending_prompts: [...prev.pending_prompts, ev],
            }));
            break;
          case "prompt_resolved":
            setSnapshot((prev) => ({
              ...prev,
              pending_prompts: prev.pending_prompts.filter((p) => p.id !== ev.prompt_id),
            }));
            break;
          case "agent_message_added":
            setSnapshot((prev) => ({
              ...prev,
              agent_messages: [...prev.agent_messages.slice(-59), ev],
            }));
            break;
          case "agent_busy_changed":
            setSnapshot((prev) => ({ ...prev, agent_busy: ev.busy }));
            if (!ev.busy) fetchSnapshot();
            break;
          case "agent_usage_updated":
            setSnapshot((prev) => ({ ...prev, agent_usage: ev }));
            break;
          case "local_host_metrics_updated":
            setSnapshot((prev) => ({ ...prev, local_host_metrics: ev }));
            break;
          case "alert":
            showToast(`${ev.title} · ${ev.body}`, true);
            break;
          case "idle_container_reminder":
            showToast(`容器 ${ev.container_name} 已空闲 ${ev.idle_mins} 分钟，可停止释放内存`);
            break;
          case "local_service_status_changed":
            setSnapshot((prev) => {
              const idx = prev.local_services_runtime.findIndex((s) => s.id === ev.id);
              const next = [...prev.local_services_runtime];
              if (idx >= 0) next[idx] = ev;
              else next.push(ev);
              return { ...prev, local_services_runtime: next };
            });
            break;
          case "local_service_log_line":
            setLocalServiceLogs((prev) => {
              const existing = prev[ev.service_id] ?? [];
              const next =
                existing.length >= 600
                  ? [...existing.slice(existing.length - 599), ev.line]
                  : [...existing, ev.line];
              return { ...prev, [ev.service_id]: next };
            });
            break;
          case "cloud_checkpoint_progress_updated":
            setSnapshot((prev) => ({ ...prev, cloud_checkpoint_progress: ev }));
            break;
          case "cloud_checkpoints_updated":
            setSnapshot((prev) => ({
              ...prev,
              cloud_checkpoints: {
                ...prev.cloud_checkpoints,
                [ev.profile_id]: ev.items,
              },
            }));
            break;
          case "resync_required":
            fetchSnapshot();
            break;
        }
      });
    })();

    return () => {
      unlistenEv?.();
      unlistenSt?.();
    };
  }, [fetchSnapshot, showToast]);

  // Notify daemon when Docker Monitor tab is active (controls on-demand docker stats)
  useEffect(() => {
    if (!connected) return;
    ipcCall({ type: "set_monitor_view_active", active: activeTab === "docker" }).catch(() => {});
  }, [activeTab, connected]);

  // Global Ctrl+K shortcut
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setCmdOpen((v) => !v);
        setCmdQuery("");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const activeProfile = useMemo(
    () =>
      snapshot.config.profiles.find((p) => p.id === selectedProfileId) ??
      snapshot.config.profiles[0],
    [snapshot.config.profiles, selectedProfileId]
  );

  const activeMetrics = useMemo(
    () => snapshot.metrics.find((m) => m.profile_id === activeProfile?.id),
    [snapshot.metrics, activeProfile?.id]
  );

  const activeContainers = useMemo(() => {
    const pid = activeProfile?.id;
    if (!pid) return [];
    return snapshot.containers.filter((c) => c.profile_id === pid);
  }, [snapshot.containers, activeProfile?.id]);

  const activeTunnelsCount = snapshot.tunnels.filter(
    (t) => t.profile_id === activeProfile?.id && t.state.state === "connected"
  ).length;

  const runningLocalCount = snapshot.local_services_runtime.filter(
    (s) => s.state.state === "running" || s.state.state === "starting"
  ).length;

  const memPct =
    activeMetrics && activeMetrics.mem_total_mb > 0
      ? (activeMetrics.mem_used_mb / activeMetrics.mem_total_mb) * 100
      : 0;

  const localServiceGroups = useMemo(() => {
    const set = new Set<string>();
    for (const s of snapshot.config.local_services) {
      set.add(s.group?.trim() || "默认分组");
    }
    return Array.from(set);
  }, [snapshot.config.local_services]);

  const remoteContainerGroups = useMemo(() => {
    const set = new Set<string>();
    const pid = activeProfile?.id;
    const custom = pid ? snapshot.custom_container_groups[pid] ?? [] : [];
    const overrides = pid ? snapshot.container_group_overrides[pid] ?? {} : {};
    for (const g of custom) set.add(g);
    for (const c of activeContainers) {
      const grp = overrides[c.name] || c.project?.trim() || "独立容器";
      set.add(grp);
    }
    return Array.from(set);
  }, [
    activeProfile?.id,
    activeContainers,
    snapshot.custom_container_groups,
    snapshot.container_group_overrides,
  ]);

  const callAction = async (req: Record<string, unknown>, successMsg?: string): Promise<any> => {
    try {
      const resp = await ipcCall(req);
      if (resp?.type === "error") {
        showToast(resp.message, true);
        return null;
      }
      if (resp?.type === "port_conflict") {
        const conflictPid: number = resp.pid;
        showToast(
          t(
            `端口 ${resp.port} 被 ${resp.process_name} (PID ${conflictPid}) 占用`,
            `Port ${resp.port} in use by ${resp.process_name} (PID ${conflictPid})`
          ),
          true,
          conflictPid > 0
            ? {
                label: t("结束进程并重试", "Kill & Retry"),
                onClick: async () => {
                  setToast(null);
                  const k = await ipcCall({ type: "kill_process", pid: conflictPid });
                  if (k?.type === "error") {
                    showToast(k.message, true);
                    return;
                  }
                  showToast(
                    t(`已结束 PID ${conflictPid}，正在重试...`, `Killed PID ${conflictPid}, retrying...`)
                  );
                  await new Promise((r) => setTimeout(r, 350));
                  await callAction(req, successMsg);
                },
              }
            : undefined
        );
        return null;
      }
      if (successMsg) showToast(successMsg);
      return resp;
    } catch (e: any) {
      showToast(String(e), true);
      return null;
    }
  };

  const win = useMemo(() => {
    try {
      return getCurrentWindow();
    } catch {
      return null;
    }
  }, []);
  const activePrompt = snapshot.pending_prompts[0];

  const navItem = (
    id: TabId,
    label: string,
    Icon: React.FC<{ className?: string }>,
    badge?: number
  ) => {
    const active = activeTab === id;
    return (
      <button
        onClick={() => setActiveTab(id)}
        className={`relative w-full flex items-center justify-between px-3 py-2 rounded-xl text-[13px] transition-colors cursor-pointer ${
          active
            ? "text-[var(--text-primary)] font-medium"
            : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-black/[0.03] dark:hover:bg-white/[0.04]"
        }`}
      >
        {active && (
          <motion.span
            layoutId="sidebar-active-pill"
            transition={{ type: "spring", stiffness: 460, damping: 34 }}
            className="absolute inset-0 rounded-xl liquid-glass"
          />
        )}
        <span className="relative z-10 flex items-center gap-2.5">
          <Icon
            className={`w-4 h-4 transition-colors ${
              active ? "text-[var(--accent)]" : "text-[var(--text-muted)]"
            }`}
          />
          {label}
        </span>
        {badge !== undefined && (
          <span
            className={`relative z-10 font-mono text-[11px] font-semibold px-1.5 py-0.2 rounded-md ${
              id === "overview" && badge > 0
                ? "text-emerald-600 bg-emerald-500/12"
                : "text-[var(--text-muted)]"
            }`}
          >
            <NumberFlow value={badge} />
          </span>
        )}
      </button>
    );
  };

  const handleToggleLang = useCallback(
    (nextLang: UiLanguage) => {
      setLang(nextLang);
      setSnapshot((prev) => ({
        ...prev,
        config: {
          ...prev.config,
          ui: { ...prev.config.ui, language: nextLang },
        },
      }));
      callAction({
        type: "update_ui_config",
        ui: {
          ...snapshot.config.ui,
          language: nextLang,
        },
      });
    },
    [snapshot.config.ui]
  );

  return (
    <I18nProvider lang={lang} setLang={handleToggleLang}>
    <div className="h-screen w-screen overflow-hidden border border-[var(--border-strong)] ambient-canvas flex flex-col">
      {/* Custom Liquid Glass Titlebar */}
      <header
        data-tauri-drag-region
        className="h-12 px-4 flex items-center justify-between border-b border-[var(--border)] liquid-sidebar shrink-0"
      >
        <div className="flex items-center gap-2.5" data-tauri-drag-region>
          <svg
            viewBox="0 0 32 32"
            className="w-6 h-6 shrink-0 drop-shadow-xs"
            aria-hidden="true"
          >
            <defs>
              <linearGradient id="dtmBrandGrad" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0%" stopColor="#3a5cf8" />
                <stop offset="100%" stopColor="#7c3aed" />
              </linearGradient>
            </defs>
            <rect x="1.5" y="1.5" width="29" height="29" rx="7.5" fill="url(#dtmBrandGrad)" />
            <path
              d="M8 17.5 C10.5 8 21.5 8 24 17.5"
              fill="none"
              stroke="#ffffff"
              strokeWidth="2.6"
              strokeLinecap="round"
            />
            <path
              d="M10.5 21.5 C14 25 18 25 21.5 21.5"
              fill="none"
              stroke="#67e8f9"
              strokeWidth="1.9"
              strokeLinecap="round"
            />
            <circle cx="8" cy="18" r="2.8" fill="#ffffff" />
            <circle cx="24" cy="18" r="2.8" fill="#34d399" />
          </svg>
          <span className="text-[13.5px] font-semibold tracking-tight">
            DevTunnelManager
          </span>
          <span
            className={`text-[11px] font-mono px-2 py-0.5 rounded-full ${
              connected
                ? "bg-emerald-500/12 text-emerald-600"
                : "bg-rose-500/12 text-rose-600"
            }`}
          >
            ● {connected ? `daemon v${daemonVersion ?? "0.1.0"}` : t("离线", "Offline")}
          </span>

          <div className="h-4 w-px bg-[var(--border-strong)] mx-1" />

          <select
            value={activeProfile?.id ?? ""}
            onChange={(e) => setSelectedProfileId(e.target.value)}
            className="bg-[var(--card)] border border-[var(--border)] rounded-lg px-2.5 py-1 text-[12px] text-[var(--text-secondary)] outline-none cursor-pointer"
          >
            {snapshot.config.profiles.length === 0 ? (
              <option value="">{t("选择服务器", "Select Server")}</option>
            ) : (
              snapshot.config.profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} · {p.host}
                </option>
              ))
            )}
          </select>

          <button
            onClick={() => {
              setEditingProfileId(null);
              setSrvName("");
              setSrvHost("");
              setSrvUser("ubuntu");
              setSrvPort("22");
              setSrvKey("~/.ssh/id_rsa");
              setProfileModalOpen(true);
            }}
            title={t("新增服务器 Profile", "Add Server Profile")}
            className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
          >
            <Plus className="w-4 h-4" />
          </button>

          {activeProfile && (
            <>
              <button
                onClick={() => {
                  setEditingProfileId(activeProfile.id);
                  setSrvName(activeProfile.name);
                  setSrvHost(activeProfile.host);
                  setSrvUser(activeProfile.username);
                  setSrvPort(String(activeProfile.ssh_port));
                  setSrvKey(
                    activeProfile.auth.type === "private_key"
                      ? activeProfile.auth.path
                      : ""
                  );
                  setProfileModalOpen(true);
                }}
                title={t("编辑当前服务器", "Edit current server")}
                className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
              >
                <Pencil className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => setDeleteProfileConfirm(true)}
                title={t("删除当前服务器", "Delete current server")}
                className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            </>
          )}

          <button
            onClick={() => {
              setCmdOpen(true);
              setCmdQuery("");
            }}
            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11.5px] text-[var(--text-muted)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
          >
            <Search className="w-3.5 h-3.5" />
            <span className="font-mono">Ctrl+K</span>
          </button>
        </div>

        {/* Window controls */}
        <div className="flex items-center gap-0.5">
          <button
            onClick={() => win?.minimize()}
            className="w-8 h-7 rounded-lg flex items-center justify-center text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => win?.toggleMaximize()}
            className="w-8 h-7 rounded-lg flex items-center justify-center text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
          >
            <Square className="w-3 h-3" />
          </button>
          <button
            onClick={() => win?.close()}
            className="w-8 h-7 rounded-lg flex items-center justify-center text-[var(--text-secondary)] hover:bg-rose-500 hover:text-white transition cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      {/* Main Body */}
      <div className="flex flex-1 min-h-0">
        {/* Frosted Liquid Glass Sidebar */}
        <aside className="w-[220px] shrink-0 liquid-sidebar border-r border-[var(--border)] p-3.5 flex flex-col justify-between">
          <div className="space-y-4">
            <div className="space-y-1">
              <div className="px-3 text-[11px] font-medium text-[var(--text-muted)] mb-1">
                {t("工作区", "Workspace")}
              </div>
              {navItem("overview", t("总览与隧道", "Overview"), LayoutGrid, activeTunnelsCount)}
              {navItem("local", t("本地服务", "Local Services"), Cpu, runningLocalCount)}
              {navItem("docker", t("容器与磁盘", "Containers"), Layers, activeContainers.length)}
              {navItem("diagnostics", t("诊断日志", "Diagnostics"), ListTree)}
            </div>

            <div className="space-y-1">
              <div className="px-3 text-[11px] font-medium text-[var(--text-muted)] mb-1">
                {t("数据与智能", "Data & AI")}
              </div>
              {navItem("data", t("轻量查库", "DB Console"), Database)}
              {navItem("sync", t("数据同步", "Sync & Snapshots"), GitCompare)}
              {navItem("agent", t("运维 Agent", "Ops Agent"), Sparkles)}
            </div>
          </div>

          <div className="space-y-2.5">
            {/* Compact Unified Local + Cloud Load Widget */}
            <div className="liquid-glass rounded-2xl p-3 space-y-2.5">
              {snapshot.local_host_metrics && (() => {
                const lm = snapshot.local_host_metrics;
                const lCpu = lm.cpu_percent;
                const lMem = lm.mem_percent;
                return (
                  <div
                    title={t(
                      `本机内存 ${(lm.mem_used_mb / 1024).toFixed(1)} / ${(lm.mem_total_mb / 1024).toFixed(0)} GB · CPU ${lCpu.toFixed(0)}%`,
                      `Local RAM ${(lm.mem_used_mb / 1024).toFixed(1)} / ${(lm.mem_total_mb / 1024).toFixed(0)} GB · CPU ${lCpu.toFixed(0)}%`
                    )}
                    className="space-y-1"
                  >
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="text-[var(--text-secondary)] font-medium">
                        {t("本机", "Local")}
                      </span>
                      <span className="font-mono tabular-nums text-[10.5px]">
                        <span className="text-[var(--text-muted)]">CPU {lCpu.toFixed(0)}%</span>
                        <span className="text-[var(--text-muted)] mx-1">·</span>
                        <span
                          className={`font-semibold ${
                            lMem >= 85
                              ? "text-rose-600"
                              : lMem >= 70
                                ? "text-amber-600"
                                : "text-emerald-600"
                          }`}
                        >
                          {lMem.toFixed(0)}%
                        </span>
                      </span>
                    </div>
                    <div className="h-1 rounded-full bg-[var(--subtle)] overflow-hidden">
                      <div
                        className={`h-full rounded-full transition-all duration-300 ${
                          lMem >= 85
                            ? "bg-rose-500"
                            : lMem >= 70
                              ? "bg-amber-500"
                              : "bg-indigo-500"
                        }`}
                        style={{ width: `${Math.min(100, lMem)}%` }}
                      />
                    </div>
                  </div>
                );
              })()}

              <div
                title={
                  activeMetrics
                    ? t(
                        `云端内存 ${activeMetrics.mem_used_mb} MB / ${(activeMetrics.mem_total_mb / 1024).toFixed(1)} GB`,
                        `Cloud RAM ${activeMetrics.mem_used_mb} MB / ${(activeMetrics.mem_total_mb / 1024).toFixed(1)} GB`
                      )
                    : t("云端内存暂未采集", "Cloud RAM unavailable")
                }
                className="space-y-1"
              >
                <div className="flex items-center justify-between text-[11px]">
                  <span className="text-[var(--text-secondary)] font-medium">
                    {t("云端", "Cloud")}
                  </span>
                  <span
                    className={`font-mono font-semibold tabular-nums text-[10.5px] ${
                      memPct >= 85
                        ? "text-rose-600"
                        : memPct >= 70
                          ? "text-amber-600"
                          : "text-emerald-600"
                    }`}
                  >
                    {memPct.toFixed(0)}%
                  </span>
                </div>
                <div className="h-1 rounded-full bg-[var(--subtle)] overflow-hidden">
                  <div
                    className={`h-full rounded-full transition-all duration-300 ${
                      memPct >= 85
                        ? "bg-rose-500"
                        : memPct >= 70
                          ? "bg-amber-500"
                          : "bg-emerald-500"
                    }`}
                    style={{ width: `${Math.min(100, memPct)}%` }}
                  />
                </div>
              </div>
            </div>

            {/* Footer Controls */}
            <div className="flex items-center justify-between px-1 pt-1 border-t border-[var(--border)]">
              <button
                onClick={() => {
                  const nextDark = !dark;
                  setDark(nextDark);
                  callAction({
                    type: "update_ui_config",
                    ui: {
                      ...snapshot.config.ui,
                      theme: nextDark ? "dark" : "light",
                    },
                  });
                }}
                className="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
              >
                {dark ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
                {dark ? t("浅色", "Light") : t("深色", "Dark")}
              </button>

              <div className="flex items-center gap-1">
                <button
                  title={t("切换语言 (中 / EN)", "Switch Language (EN / 中文)")}
                  onClick={() => handleToggleLang(isEn ? "zh_cn" : "en_us")}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11.5px] font-medium text-[var(--text-secondary)] hover:bg-black/5 dark:hover:bg-white/10 transition cursor-pointer"
                >
                  <Languages className="w-3.5 h-3.5" />
                  {isEn ? "中" : "EN"}
                </button>

                <button
                  title={t("开机自启后台守护进程", "Launch daemon on startup")}
                  onClick={() => {
                    const nextAuto = !snapshot.config.ui.auto_launch;
                    callAction(
                      {
                        type: "update_ui_config",
                        ui: { ...snapshot.config.ui, auto_launch: nextAuto },
                      },
                      nextAuto
                        ? t("已开启开机自启", "Auto-launch enabled")
                        : t("已关闭开机自启", "Auto-launch disabled")
                    ).then(fetchSnapshot);
                  }}
                  className={`p-1.5 rounded-lg transition cursor-pointer ${
                    snapshot.config.ui.auto_launch
                      ? "text-emerald-600 bg-emerald-500/12"
                      : "text-[var(--text-muted)] hover:bg-black/5"
                  }`}
                >
                  <Rocket className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </div>
        </aside>

        {/* Main Content Area with Smooth Spring View Transitions */}
        <main className="flex-1 min-w-0 p-6 overflow-y-auto">
          <AnimatePresence mode="wait">
            <motion.div
              key={activeTab}
              initial={{ opacity: 0, y: 7 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.16, ease: "easeOut" }}
              className={activeTab === "agent" ? "h-full" : ""}
            >
          {activeTab === "overview" && (
            <OverviewView
              profile={activeProfile}
              metrics={activeMetrics}
              tunnels={snapshot.tunnels}
              containers={activeContainers}
              containerGroupOverrides={
                activeProfile
                  ? snapshot.container_group_overrides[activeProfile.id] ?? {}
                  : {}
              }
              remoteContainerGroups={remoteContainerGroups}
              localServiceGroups={localServiceGroups}
              onStartTunnel={(pid, tid) =>
                callAction({ type: "start_tunnel", profile_id: pid, tunnel_id: tid })
              }
              onStopTunnel={(pid, tid) =>
                callAction({ type: "stop_tunnel", profile_id: pid, tunnel_id: tid })
              }
              onStopAll={(pauseContainers) => {
                if (!activeProfile) {
                  callAction({ type: "stop_all_tunnels" }, t("已断开全部隧道", "All tunnels disconnected"));
                  return;
                }
                if (pauseContainers) {
                  showToast(
                    t(
                      "正在停止本地服务、断开隧道并暂停云端容器...",
                      "Stopping local services, tunnels & cloud containers..."
                    )
                  );
                }
                callAction(
                  {
                    type: "stop_all_with_containers",
                    profile_id: activeProfile.id,
                    pause_containers: pauseContainers,
                    stop_local_services: pauseContainers,
                  },
                  pauseContainers
                    ? t("一键收工完成：本地服务、隧道与云端容器均已停止", "Full shutdown complete")
                    : t("已断开全部隧道", "All tunnels disconnected")
                );
              }}
              onStartPreset={async (pid, presetId) => {
                showToast("正在按场景批量启动隧道与容器...");
                await callAction(
                  { type: "start_preset", profile_id: pid, preset_id: presetId },
                  "场景已全部启动就绪"
                );
                fetchSnapshot();
              }}
              onUpsertPreset={async (pid, preset: TunnelPreset) => {
                await callAction(
                  { type: "upsert_preset", profile_id: pid, preset },
                  `已保存场景「${preset.name}」`
                );
                fetchSnapshot();
              }}
              onDeletePreset={async (pid, presetId) => {
                await callAction(
                  { type: "delete_preset", profile_id: pid, preset_id: presetId },
                  "已删除场景预设"
                );
                fetchSnapshot();
              }}
              onPreflight={async (pid) => {
                showToast("正在执行 5 步环境自检...");
                const r = await callAction({ type: "run_preflight", profile_id: pid });
                if (r?.type === "preflight") setPreflightModal(r);
              }}
              onTestConn={async (pid) => {
                const r = await callAction({ type: "test_connection", profile_id: pid });
                if (r?.type === "connection_test") {
                  showToast(`${r.profile_id} · ${r.message}`, !r.ok);
                }
              }}
              onOpenTerminal={() => setTerminalOpen(true)}
              onImportSsh={async () => {
                const r = await callAction({ type: "import_ssh_config", path: null });
                if (r?.type === "imported_profiles") {
                  showToast(`已导入 ${r.count} 个服务器配置`);
                  fetchSnapshot();
                }
              }}
              onUpsertTunnel={async (pid, rule: TunnelRule) => {
                await callAction(
                  { type: "upsert_tunnel", profile_id: pid, rule },
                  "已保存端口转发规则"
                );
                fetchSnapshot();
              }}
              onDeleteTunnel={async (pid, tid) => {
                await callAction(
                  { type: "delete_tunnel", profile_id: pid, tunnel_id: tid },
                  "已删除转发规则"
                );
                fetchSnapshot();
              }}
            />
          )}

          {activeTab === "local" && (
            <LocalServicesView
              services={snapshot.config.local_services ?? []}
              runtimes={snapshot.local_services_runtime ?? []}
              liveLogs={localServiceLogs}
              onStartService={(id) =>
                callAction({ type: "start_local_service", service_id: id })
              }
              onStopService={(id) =>
                callAction({ type: "stop_local_service", service_id: id })
              }
              onRestartService={(id) =>
                callAction({ type: "restart_local_service", service_id: id }, "服务已重启")
              }
              onStartGroup={(group) =>
                callAction({ type: "start_local_group", group }, `已启动分组「${group}」`)
              }
              onStopGroup={(group) =>
                callAction({ type: "stop_local_group", group }, `已停止分组「${group}」`)
              }
              onStopAll={() =>
                callAction({ type: "stop_all_local_services" }, "已停止全部本地服务")
              }
              onUpsertService={async (service: LocalServiceConfig) => {
                await callAction(
                  { type: "upsert_local_service", service },
                  `已保存本地服务「${service.name}」`
                );
                fetchSnapshot();
              }}
              onDeleteService={async (id) => {
                await callAction(
                  { type: "delete_local_service", service_id: id },
                  "已删除本地服务"
                );
                fetchSnapshot();
              }}
              onReorderServices={async (services) => {
                // Optimistically reflect drag order immediately, then persist to config.toml
                setSnapshot((prev) => ({
                  ...prev,
                  config: { ...prev.config, local_services: services },
                }));
                await callAction({ type: "reorder_local_services", services });
              }}
              onFetchLogs={async (id) => {
                const r = await callAction({
                  type: "get_local_service_logs",
                  service_id: id,
                  tail: 400,
                });
                if (r?.type === "local_service_logs") {
                  setLocalServiceLogs((prev) => ({ ...prev, [id]: r.lines }));
                }
              }}
              onClearLogs={async (id) => {
                await callAction({ type: "clear_local_service_logs", service_id: id });
                setLocalServiceLogs((prev) => ({ ...prev, [id]: [] }));
              }}
              onQuoteToAgent={handleQuoteToAgent}
            />
          )}

          {activeTab === "docker" && (
            <DockerView
              profileId={activeProfile?.id}
              containers={activeContainers}
              customGroups={
                activeProfile
                  ? snapshot.custom_container_groups[activeProfile.id] ?? []
                  : []
              }
              groupOverrides={
                activeProfile
                  ? snapshot.container_group_overrides[activeProfile.id] ?? {}
                  : {}
              }
              dockerDisk={dockerDisk}
              onCreateGroup={async (pid, groupName) => {
                await callAction(
                  { type: "create_container_group", profile_id: pid, group_name: groupName },
                  `已创建分组「${groupName}」`
                );
                fetchSnapshot();
              }}
              onDeleteGroup={async (pid, groupName) => {
                await callAction(
                  { type: "delete_container_group", profile_id: pid, group_name: groupName },
                  `已删除自定义分组「${groupName}」`
                );
                fetchSnapshot();
              }}
              onAssignGroup={async (pid, containerName, groupName) => {
                await callAction(
                  {
                    type: "assign_container_group",
                    profile_id: pid,
                    container_name: containerName,
                    group_name: groupName,
                  },
                  groupName ? `已将 ${containerName} 移至「${groupName}」` : `已恢复 ${containerName} 自动分组`
                );
                fetchSnapshot();
              }}
              onQueryDisk={async (pid) => {
                const r = await callAction({ type: "query_docker_disk_usage", profile_id: pid });
                if (r?.type === "docker_disk") setDockerDisk(r);
              }}
              onPruneSafe={(pid) =>
                callAction({ type: "prune_docker_safe", profile_id: pid }, "已完成安全清理")
              }
              onDockerAction={(pid, name, op: DockerOp) =>
                callAction({
                  type: "docker_action",
                  profile_id: pid,
                  container_name: name,
                  op,
                })
              }
              onViewLogs={async (pid, name) => {
                const tail = logsDrawer?.tail ?? 120;
                const r = await callAction({
                  type: "get_container_logs",
                  profile_id: pid,
                  container_name: name,
                  tail,
                });
                if (r?.type === "container_logs") {
                  setLogsDrawer({ profileId: pid, name: r.container_name, logs: r.logs, tail });
                }
              }}
            />
          )}

          {activeTab === "diagnostics" && <DiagnosticsView logs={snapshot.recent_logs} />}

          {activeTab === "data" && (
            <DataQueryView
              profile={activeProfile}
              snippets={snapshot.config.snippets}
              queryHistory={snapshot.query_history}
              tools={snapshot.config.external_tools}
              queryResult={queryResult}
              envReport={envReport}
              isLoading={queryLoading}
              pendingQueryDraft={pendingDbDraft}
              onConsumeQueryDraft={() => setPendingDbDraft(null)}
              onRunQuery={async (pid, dbKind: DbKind, query, allowWrite) => {
                setQueryLoading(true);
                const r = await callAction({
                  type: "run_db_query",
                  profile_id: pid,
                  db_kind: dbKind,
                  query,
                  allow_write: allowWrite,
                });
                setQueryLoading(false);
                if (r?.type === "db_query") setQueryResult(r);
                fetchSnapshot();
              }}
              onClearHistory={async () => {
                await callAction({ type: "clear_query_history" }, "已清空查询历史");
                fetchSnapshot();
              }}
              onLaunchClient={(pid, dbKind) =>
                callAction(
                  { type: "launch_external_client", profile_id: pid, db_kind: dbKind },
                  "正在唤起外部客户端..."
                )
              }
              onSaveDbSettings={async (
                pid,
                nextProfile,
                envPath,
                pgPass,
                redisPass,
                neo4jPass,
                tools: ExternalToolsConfig
              ) => {
                await callAction({
                  type: "upsert_profile",
                  profile: { ...nextProfile, env_file_path: envPath || null },
                });
                await callAction({
                  type: "save_db_connection",
                  profile_id: pid,
                  db: nextProfile.db,
                  pg_password: pgPass || null,
                  redis_password: redisPass || null,
                  neo4j_password: neo4jPass || null,
                });
                await callAction({ type: "update_external_tools", tools });
                showToast("已保存数据库与外联配置");
                fetchSnapshot();
              }}
              onImportEnv={async (pid, envPath) => {
                const r = await callAction({
                  type: "import_from_env_file",
                  profile_id: pid,
                  env_path: envPath,
                });
                if (r?.type === "imported_profiles") {
                  showToast("已从 .env 反向导入连接配置与密钥链凭据");
                  fetchSnapshot();
                }
              }}
              onInspectEnv={async (pid) => {
                const r = await callAction({
                  type: "inspect_env_file",
                  profile_id: pid,
                  env_path: null,
                });
                if (r?.type === "env_inspection") {
                  setEnvReport(r);
                  showToast(r.summary);
                }
              }}
              onSwitchEnv={(pid, toCloud) =>
                callAction(
                  { type: "switch_env_mode", profile_id: pid, to_cloud: toCloud },
                  toCloud ? "已切换至云端底座模式（已备份 .env.bak）" : "已切换至本地 Docker 模式"
                )
              }
              onSaveSnippet={async (snippet: QuerySnippet) => {
                await callAction({ type: "upsert_snippet", snippet });
                fetchSnapshot();
              }}
              onDeleteSnippet={async (snippetId: string) => {
                await callAction({ type: "delete_snippet", snippet_id: snippetId });
                fetchSnapshot();
              }}
              onToast={showToast}
            />
          )}

          {activeTab === "sync" && (
            <SyncView
              profile={activeProfile}
              containers={activeContainers}
              progress={snapshot.sync_progress}
              snapshotStats={snapshot.snapshot_stats}
              cloudCheckpoints={
                activeProfile ? snapshot.cloud_checkpoints[activeProfile.id] ?? [] : []
              }
              cloudProgress={snapshot.cloud_checkpoint_progress}
              onStartSync={(pid, direction: SyncDirection, pg, neo4j, redis) =>
                callAction(
                  {
                    type: "start_sync",
                    profile_id: pid,
                    direction,
                    include_postgres: pg,
                    include_neo4j: neo4j,
                    include_redis: redis,
                  },
                  "已启动数据同步任务"
                )
              }
              onCancelSync={() =>
                callAction({ type: "cancel_sync" }, "已发送取消信号，正在善后清理...")
              }
              onRollback={async (pid, snapId) => {
                await callAction(
                  { type: "rollback_snapshot", profile_id: pid, snapshot_id: snapId },
                  t("本地快照回滚完成", "Snapshot restored")
                );
                fetchSnapshot();
              }}
              onRenameSnapshot={async (snapId, label) => {
                await callAction(
                  { type: "rename_local_snapshot", snapshot_id: snapId, label },
                  t("已更新快照名称", "Snapshot renamed")
                );
                fetchSnapshot();
              }}
              onDeleteSnapshot={async (snapId) => {
                await callAction(
                  { type: "delete_local_snapshot", snapshot_id: snapId },
                  t("已删除本地快照", "Snapshot deleted")
                );
                fetchSnapshot();
              }}
              onSaveSyncConfig={async (updated) => {
                await callAction({ type: "upsert_profile", profile: updated }, "同步容器映射已保存");
                fetchSnapshot();
              }}
              onRefresh={fetchSnapshot}
              onListCheckpoints={async (pid) => {
                const r = await callAction({ type: "list_cloud_checkpoints", profile_id: pid });
                if (r?.type === "cloud_checkpoints") {
                  setSnapshot((prev) => ({
                    ...prev,
                    cloud_checkpoints: { ...prev.cloud_checkpoints, [pid]: r.items },
                  }));
                }
              }}
              onCreateCheckpoint={async (pid, name, note, includePg, includeNeo4j) => {
                showToast(`正在云端创建实验快照「${name}」...`);
                const r = await callAction(
                  {
                    type: "create_cloud_checkpoint",
                    profile_id: pid,
                    name,
                    note,
                    include_postgres: includePg,
                    include_neo4j: includeNeo4j,
                  },
                  `云端实验快照「${name}」创建成功`
                );
                if (r) fetchSnapshot();
              }}
              onRestoreCheckpoint={async (pid, ckptId) => {
                showToast("正在云端回滚实验快照...");
                const r = await callAction(
                  {
                    type: "restore_cloud_checkpoint",
                    profile_id: pid,
                    checkpoint_id: ckptId,
                  },
                  "已成功回滚云端数据库并重新就绪"
                );
                if (r) fetchSnapshot();
              }}
              onDeleteCheckpoint={async (pid, ckptId) => {
                await callAction(
                  {
                    type: "delete_cloud_checkpoint",
                    profile_id: pid,
                    checkpoint_id: ckptId,
                  },
                  "已删除云端快照"
                );
              }}
              onToast={showToast}
            />
          )}

          {activeTab === "agent" && (
            <AgentView
              agentConfig={snapshot.config.agent}
              sessions={snapshot.agent_sessions}
              activeSessionId={snapshot.active_agent_session_id}
              messages={snapshot.agent_messages}
              busy={snapshot.agent_busy}
              usage={snapshot.agent_usage}
              activeProfileId={activeProfile?.id}
              containers={activeContainers}
              containerGroupOverrides={
                activeProfile
                  ? snapshot.container_group_overrides[activeProfile.id] ?? {}
                  : {}
              }
              localServices={snapshot.config.local_services ?? []}
              tunnels={activeProfile?.tunnels ?? []}
              quotedLogs={agentQuotes}
              onAddQuote={(quote) => {
                setAgentQuotes((prev) => [
                  ...prev.slice(-3),
                  { id: `q-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, ...quote },
                ]);
              }}
              onRemoveQuote={(id) =>
                setAgentQuotes((prev) => prev.filter((q) => q.id !== id))
              }
              onClearQuotes={() => setAgentQuotes([])}
              onSend={(pid, message, images) =>
                callAction({
                  type: "agent_send_message",
                  profile_id: pid ?? null,
                  message,
                  images: images ?? [],
                })
              }
              onCancel={() => callAction({ type: "agent_cancel" })}
              onNewSession={async (pid) => {
                await callAction({ type: "agent_new_session", profile_id: pid ?? null });
                fetchSnapshot();
              }}
              onSelectSession={async (sessionId) => {
                await callAction({ type: "agent_select_session", session_id: sessionId });
                fetchSnapshot();
              }}
              onDeleteSession={async (sessionId) => {
                await callAction({ type: "agent_delete_session", session_id: sessionId });
                fetchSnapshot();
              }}
              onOpenMemory={(tab) => {
                setMemoryInitialTab(tab ?? "global");
                setMemoryOpen(true);
              }}
              onOpenInDbConsole={(dbKind, query) => {
                setPendingDbDraft({ dbKind, query });
                setActiveTab("data");
                showToast(t("已填入轻量查库台", "Loaded into DB Console"));
              }}
              onClear={async () => {
                await callAction({ type: "agent_clear_history" });
                fetchSnapshot();
              }}
              onSaveConfig={async (config: AgentConfig, apiKey) => {
                await callAction(
                  { type: "save_agent_config", config, api_key: apiKey ?? null },
                  "Agent API 配置已保存"
                );
                fetchSnapshot();
              }}
              onTestConnection={async (baseUrl, model, apiKeyOverride) => {
                showToast("正在测试 LLM 连接...");
                const r = await callAction({
                  type: "test_agent_connection",
                  base_url: baseUrl,
                  model,
                  api_key_override: apiKeyOverride ?? null,
                });
                if (r?.type === "connection_test") {
                  showToast(r.message, !r.ok);
                }
              }}
            />
          )}
            </motion.div>
          </AnimatePresence>
        </main>
      </div>

      {/* Global Security Confirmation Modal */}
      <Modal
        open={!!activePrompt}
        onClose={() =>
          activePrompt &&
          callAction({
            type: "resolve_prompt",
            prompt_id: activePrompt.id,
            approved: false,
          })
        }
        title={t("安全确认", "Security Confirmation")}
        widthClass="max-w-[460px]"
      >
        {activePrompt && (
          <div className="space-y-3 text-[13px]">
            {activePrompt.detail.kind === "host_key_verify" ? (
              <>
                <span
                  className={`inline-block px-2.5 py-0.5 rounded-full text-[11.5px] font-medium ${
                    activePrompt.detail.fingerprint_changed
                      ? "bg-rose-500/15 text-rose-600"
                      : "bg-amber-500/15 text-amber-600"
                  }`}
                >
                  {activePrompt.detail.fingerprint_changed
                    ? t("警告：服务器指纹已变更", "Warning: Host key changed")
                    : t("首次连接指纹确认", "Verify Host Key Fingerprint")}
                </span>
                <p className="text-[var(--text-secondary)]">
                  {activePrompt.detail.host}:{activePrompt.detail.port} (
                  {activePrompt.detail.algorithm})
                </p>
                <div className="nordic-subtle rounded-xl p-3 font-mono text-[11.5px] break-all select-text">
                  {activePrompt.detail.fingerprint_sha256}
                </div>
              </>
            ) : (
              <>
                <span className="inline-block px-2.5 py-0.5 rounded-full text-[11.5px] font-medium bg-rose-500/15 text-rose-600">
                  {t("L3 高危操作审批", "L3 High-Risk Approval")}
                </span>
                <p className="font-semibold">
                  {activePrompt.detail.action} → {activePrompt.detail.target}
                </p>
                <p className="text-[var(--text-secondary)]">{activePrompt.detail.summary}</p>
              </>
            )}
            <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
              <button
                onClick={() =>
                  callAction({
                    type: "resolve_prompt",
                    prompt_id: activePrompt.id,
                    approved: false,
                  })
                }
                className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
              >
                {t("拒绝", "Deny")}
              </button>
              <button
                onClick={() =>
                  callAction({
                    type: "resolve_prompt",
                    prompt_id: activePrompt.id,
                    approved: true,
                  })
                }
                className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
              >
                {t("信任并继续", "Trust & Continue")}
              </button>
            </div>
          </div>
        )}
      </Modal>

      {/* Preflight Doctor Modal */}
      <Modal
        open={!!preflightModal}
        onClose={() => setPreflightModal(null)}
        title={t("开发环境一键自检", "Preflight Doctor")}
        widthClass="max-w-[520px]"
      >
        <div className="space-y-2.5">
          {preflightModal?.items.map((item, idx) => (
            <div key={idx} className="nordic-subtle rounded-xl p-3 space-y-1">
              <div className="flex items-center gap-2">
                <span
                  className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold ${
                    item.ok
                      ? "bg-emerald-500/15 text-emerald-600"
                      : "bg-rose-500/15 text-rose-600"
                  }`}
                >
                  {item.ok ? "PASS" : "FAIL"}
                </span>
                <span className="text-[13px] font-semibold">{item.step}</span>
              </div>
              <p className="text-[12px] text-[var(--text-secondary)]">{item.detail}</p>
              {item.fix_hint && (
                <p className="text-[11.5px] text-amber-600">建议：{item.fix_hint}</p>
              )}
            </div>
          ))}
        </div>
      </Modal>

      {/* Agent Local Markdown Memory Drawer */}
      <MemoryDrawer
        open={memoryOpen}
        initialTab={memoryInitialTab}
        activeProfileId={activeProfile?.id}
        activeProfileName={activeProfile?.name}
        activeProject={snapshot.config.agent.active_project}
        onActiveProjectChanged={fetchSnapshot}
        onClose={() => setMemoryOpen(false)}
        onToast={showToast}
      />

      {/* Built-In Interactive SSH Terminal Drawer (russh PTY + xterm.js) */}
      <TerminalDrawer
        open={terminalOpen}
        profile={activeProfile}
        onClose={() => setTerminalOpen(false)}
        onOpenExternal={(pid) =>
          callAction({ type: "open_system_terminal", profile_id: pid })
        }
        onToast={showToast}
      />

      {/* Slide-over Container Log Drawer (non-blocking, with search/level filter/tail/restart) */}
      <LogDrawer
        open={!!logsDrawer}
        containerName={logsDrawer?.name ?? ""}
        logs={logsDrawer?.logs ?? ""}
        tail={logsDrawer?.tail ?? 120}
        onChangeTail={async (nextTail) => {
          if (!logsDrawer) return;
          const r = await callAction({
            type: "get_container_logs",
            profile_id: logsDrawer.profileId,
            container_name: logsDrawer.name,
            tail: nextTail,
          });
          if (r?.type === "container_logs") {
            setLogsDrawer({ ...logsDrawer, logs: r.logs, tail: nextTail });
          }
        }}
        onRefresh={async () => {
          if (!logsDrawer) return;
          const r = await callAction({
            type: "get_container_logs",
            profile_id: logsDrawer.profileId,
            container_name: logsDrawer.name,
            tail: logsDrawer.tail,
          });
          if (r?.type === "container_logs") {
            setLogsDrawer({ ...logsDrawer, logs: r.logs });
            showToast("日志已刷新");
          }
        }}
        onRestart={async () => {
          if (!logsDrawer) return;
          await callAction(
            {
              type: "docker_action",
              profile_id: logsDrawer.profileId,
              container_name: logsDrawer.name,
              op: "restart",
            },
            `已重启容器 ${logsDrawer.name}`
          );
        }}
        onQuoteToAgent={handleQuoteToAgent}
        onClose={() => setLogsDrawer(null)}
        onToast={(m) => showToast(m)}
      />

      {/* Add / Edit Server Profile Modal */}
      <Modal
        open={profileModalOpen}
        onClose={() => setProfileModalOpen(false)}
        title={
          editingProfileId
            ? t("编辑服务器 Profile", "Edit Server Profile")
            : t("新增服务器 Profile", "Add Server Profile")
        }
        subtitle={t(
          "支持私钥与系统 ssh-agent，凭据零明文落盘",
          "Supports private keys & ssh-agent; zero plaintext secrets"
        )}
      >
        <div className="space-y-3 text-[12.5px]">
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">显示名称</label>
            <input
              value={srvName}
              onChange={(e) => setSrvName(e.target.value)}
              placeholder="例如：腾讯云开发底座"
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
            />
          </div>
          <div className="grid grid-cols-3 gap-2.5">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">主机 IP / 域名</label>
              <input
                value={srvHost}
                onChange={(e) => setSrvHost(e.target.value)}
                placeholder="203.0.113.10"
                className="w-full px-2.5 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">用户名</label>
              <input
                value={srvUser}
                onChange={(e) => setSrvUser(e.target.value)}
                className="w-full px-2.5 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">SSH 端口</label>
              <input
                value={srvPort}
                onChange={(e) => setSrvPort(e.target.value)}
                className="w-full px-2.5 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">
              私钥路径（留空则使用系统 ssh-agent）
            </label>
            <input
              value={srvKey}
              onChange={(e) => setSrvKey(e.target.value)}
              className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
            />
          </div>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setProfileModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              取消
            </button>
            <button
              onClick={async () => {
                if (!srvHost.trim()) return;
                const existing = editingProfileId
                  ? snapshot.config.profiles.find((p) => p.id === editingProfileId)
                  : undefined;
                const id = existing?.id ?? `srv-${Date.now()}`;
                const profile: ServerProfile = {
                  ...(existing ?? {
                    tunnels: [],
                    env_cloud_overrides: {},
                    env_local_overrides: {},
                    db: {
                      pg_user: "postgres",
                      pg_database: "postgres",
                      pg_local_port: 5432,
                      redis_local_port: 6379,
                      redis_db: 0,
                      neo4j_http_local_port: 7474,
                      neo4j_user: "neo4j",
                      neo4j_database: "neo4j",
                    },
                    sync: {
                      local_pg_container: "local-postgres",
                      remote_pg_container: "postgres",
                      local_neo4j_container: "local-neo4j",
                      remote_neo4j_container: "neo4j",
                      daily_readonly_backup: false,
                    },
                    presets: [],
                  }),
                  id,
                  name: srvName.trim() || srvHost.trim(),
                  host: srvHost.trim(),
                  ssh_port: parseInt(srvPort, 10) || 22,
                  username: srvUser.trim() || "ubuntu",
                  auth: srvKey.trim()
                    ? { type: "private_key", path: srvKey.trim() }
                    : { type: "ssh_agent" },
                };
                await callAction(
                  { type: "upsert_profile", profile },
                  t("已保存服务器配置", "Server profile saved")
                );
                setSelectedProfileId(id);
                setEditingProfileId(null);
                setProfileModalOpen(false);
                fetchSnapshot();
              }}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
            >
              {t("保存服务器", "Save Server")}
            </button>
          </div>
        </div>
      </Modal>

      {/* Delete Server Profile Confirmation Modal */}
      <Modal
        open={deleteProfileConfirm && !!activeProfile}
        onClose={() => setDeleteProfileConfirm(false)}
        title={t("删除服务器 Profile", "Delete Server Profile")}
        widthClass="max-w-[400px]"
      >
        {activeProfile && (
          <div className="space-y-4 text-[13px]">
            <p className="text-[var(--text-secondary)]">
              {t(
                `确定删除服务器「${activeProfile.name} (${activeProfile.host})」吗？仅移除本地配置，不会影响远端服务器或容器。`,
                `Delete server "${activeProfile.name} (${activeProfile.host})"? Only removes local config; remote server is untouched.`
              )}
            </p>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setDeleteProfileConfirm(false)}
                className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
              >
                {t("取消", "Cancel")}
              </button>
              <button
                onClick={async () => {
                  const delId = activeProfile.id;
                  setDeleteProfileConfirm(false);
                  await callAction(
                    { type: "delete_profile", profile_id: delId },
                    t("已删除服务器配置", "Server profile deleted")
                  );
                  fetchSnapshot();
                }}
                className="px-4 py-1.5 rounded-lg bg-rose-600 text-white font-medium hover:bg-rose-700 cursor-pointer"
              >
                {t("确认删除", "Delete")}
              </button>
            </div>
          </div>
        )}
      </Modal>

      {/* Spotlight Ctrl+K Quick Command Palette */}
      <Modal open={cmdOpen} onClose={() => setCmdOpen(false)} widthClass="max-w-[540px]">
        <div className="space-y-3">
          <div className="flex items-center gap-2.5 pb-2 border-b border-[var(--border)]">
            <Sparkles className="w-4 h-4 text-[var(--accent)] shrink-0" />
            <input
              autoFocus
              value={cmdQuery}
              onChange={(e) => setCmdQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && cmdQuery.trim()) {
                  callAction({
                    type: "agent_send_message",
                    profile_id: activeProfile?.id ?? null,
                    message: cmdQuery.trim(),
                  });
                  setActiveTab("agent");
                  setCmdOpen(false);
                }
              }}
              placeholder={t(
                "输入运维问题直达 Agent，或点选下方快捷操作（ESC 关闭）",
                "Ask Ops Agent anything, or pick a quick action below (ESC to close)"
              )}
              className="flex-1 bg-transparent text-[13.5px] outline-none"
            />
            <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
              ESC
            </span>
          </div>
          <div className="flex flex-wrap gap-2 text-[12px]">
            {activeProfile && (
              <>
                <button
                  onClick={async () => {
                    setCmdOpen(false);
                    const r = await callAction({
                      type: "run_preflight",
                      profile_id: activeProfile.id,
                    });
                    if (r?.type === "preflight") setPreflightModal(r);
                  }}
                  className="nordic-subtle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
                >
                  <ShieldCheck className="w-3.5 h-3.5" />
                  {t("一键自检", "Preflight Doctor")}
                </button>
                <button
                  onClick={() => {
                    setTerminalOpen(true);
                    setCmdOpen(false);
                  }}
                  className="nordic-subtle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
                >
                  <Terminal className="w-3.5 h-3.5" />
                  {t("打开内置 SSH 终端", "Open SSH Terminal")}
                </button>
              </>
            )}
            <button
              onClick={() => {
                setActiveTab("data");
                setCmdOpen(false);
              }}
              className="nordic-subtle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
            >
              <Database className="w-3.5 h-3.5" />
              {t("轻量查库", "DB Console")}
            </button>
            <button
              onClick={() => {
                setActiveTab("sync");
                setCmdOpen(false);
              }}
              className="nordic-subtle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
            >
              <GitCompare className="w-3.5 h-3.5" />
              {t("数据同步", "Sync & Snapshots")}
            </button>
            <button
              onClick={() => {
                callAction({ type: "stop_all_tunnels" }, t("已断开全部隧道", "All tunnels disconnected"));
                setCmdOpen(false);
              }}
              className="nordic-subtle inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-rose-600 hover:bg-rose-500/10 cursor-pointer"
            >
              <Power className="w-3.5 h-3.5" />
              {t("断开全部隧道", "Disconnect All")}
            </button>
          </div>
        </div>
      </Modal>

      {/* Floating Bottom-Right Auto-Dismiss Liquid Glass Toast */}
      <AnimatePresence>
        {toast && (
          <motion.div
            initial={{ opacity: 0, y: 14, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 10, scale: 0.96 }}
            transition={{ type: "spring", stiffness: 460, damping: 32 }}
            className="fixed bottom-4 right-4 z-[60] liquid-glass rounded-xl px-4 py-2.5 flex items-center gap-2.5 text-[12.5px] shadow-xl max-w-[540px]"
          >
            {toast.isError ? (
              <AlertCircle className="w-4 h-4 text-rose-600 shrink-0" />
            ) : (
              <CheckCircle2 className="w-4 h-4 text-emerald-600 shrink-0" />
            )}
            <span className="truncate">{toast.msg}</span>
            {toast.action && (
              <button
                onClick={toast.action.onClick}
                className="shrink-0 px-2.5 py-1 rounded-lg bg-rose-600 text-white text-[11.5px] font-medium hover:bg-rose-700 transition cursor-pointer"
              >
                {toast.action.label}
              </button>
            )}
            <button
              onClick={() => setToast(null)}
              className="p-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
    </I18nProvider>
  );
};
