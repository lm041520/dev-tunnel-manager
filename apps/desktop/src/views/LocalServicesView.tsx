import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "motion/react";
import {
  Play,
  Square,
  RotateCw,
  Plus,
  Trash2,
  Pencil,
  FileText,
  X,
  FolderOpen,
  Power,
  Search,
  Eraser,
  Cpu,
  GripVertical,
} from "lucide-react";

const ANSI_RE = /\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;
function stripAnsi(s: string): string {
  return s.replace(ANSI_RE, "");
}

function classifyLogColor(line: string): string {
  if (line.startsWith("[DTM]")) return "text-[var(--accent)] font-medium";
  // Match explicit log severity first so logger names like "uvicorn.error" with INFO aren't painted red.
  if (/\bINFO\b/.test(line) && !/\b(ERROR|CRITICAL|FATAL|TRACEBACK)\b/i.test(line)) {
    return "text-[var(--text-secondary)]";
  }
  if (/\bWARN(ING)?\b/i.test(line)) {
    return "text-amber-600 dark:text-amber-400";
  }
  if (
    /\b(ERROR|CRITICAL|FATAL|EXCEPTION|TRACEBACK)\b/i.test(line) &&
    !/uvicorn\.error\s+(Started|Waiting|Application|Uvicorn running)/i.test(line)
  ) {
    return "text-rose-600 dark:text-rose-400";
  }
  return "text-[var(--text-secondary)]";
}
import type { LocalServiceConfig, LocalServiceRuntimeStatus } from "../types";
import { SpotlightCard } from "../components/SpotlightCard";
import { Modal } from "../components/Modal";
import { formatUptime } from "../lib/format";

interface LocalServicesViewProps {
  services: LocalServiceConfig[];
  runtimes: LocalServiceRuntimeStatus[];
  liveLogs: Record<string, string[]>;
  onStartService: (id: string) => void;
  onStopService: (id: string) => void;
  onRestartService: (id: string) => void;
  onStartGroup: (group: string) => void;
  onStopGroup: (group: string) => void;
  onStopAll: () => void;
  onUpsertService: (service: LocalServiceConfig) => void;
  onDeleteService: (id: string) => void;
  onReorderServices: (services: LocalServiceConfig[]) => void;
  onFetchLogs: (id: string) => void;
  onClearLogs: (id: string) => void;
}

export const LocalServicesView: React.FC<LocalServicesViewProps> = ({
  services,
  runtimes,
  liveLogs,
  onStartService,
  onStopService,
  onRestartService,
  onStartGroup,
  onStopGroup,
  onStopAll,
  onUpsertService,
  onDeleteService,
  onReorderServices,
  onFetchLogs,
  onClearLogs,
}) => {
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [group, setGroup] = useState("默认分组");
  const [command, setCommand] = useState("");
  const [cwd, setCwd] = useState("");
  const [port, setPort] = useState("");

  const [logServiceId, setLogServiceId] = useState<string | null>(null);
  const [logFilter, setLogFilter] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const logEndRef = useRef<HTMLDivElement>(null);

  // Pointer-based drag-and-drop state (100% reliable inside Tauri WebView2)
  const [dragState, setDragState] = useState<{
    kind: "group" | "card";
    id: string;
    label: string;
    x: number;
    y: number;
  } | null>(null);
  const [dragOverKey, setDragOverKey] = useState<string | null>(null);
  const dragOverRef = useRef<string | null>(null);
  const servicesRef = useRef(services);
  servicesRef.current = services;
  const groupedRef = useRef<[string, LocalServiceConfig[]][]>([]);

  const reorderGroups = (fromGroup: string, toGroup: string) => {
    if (fromGroup === toGroup) return;
    const curGrouped = groupedRef.current;
    const names = curGrouped.map(([g]) => g);
    const fi = names.indexOf(fromGroup);
    const ti = names.indexOf(toGroup);
    if (fi < 0 || ti < 0) return;
    const nextNames = [...names];
    const [moved] = nextNames.splice(fi, 1);
    nextNames.splice(ti, 0, moved);
    const byGroup = new Map(curGrouped);
    const flattened: LocalServiceConfig[] = [];
    for (const g of nextNames) {
      flattened.push(...(byGroup.get(g) ?? []));
    }
    onReorderServices(flattened);
  };

  const reorderCard = (fromServiceId: string, toServiceId: string) => {
    if (fromServiceId === toServiceId) return;
    const cur = servicesRef.current;
    const target = cur.find((s) => s.id === toServiceId);
    if (!target) return;
    const next = [...cur];
    const fromIdx = next.findIndex((s) => s.id === fromServiceId);
    if (fromIdx < 0) return;
    const [moved] = next.splice(fromIdx, 1);
    const updatedMoved: LocalServiceConfig = {
      ...moved,
      group: target.group,
    };
    const toIdx = next.findIndex((s) => s.id === toServiceId);
    next.splice(toIdx, 0, updatedMoved);
    onReorderServices(next);
  };

  const moveCardToGroup = (fromServiceId: string, targetGroup: string) => {
    const cur = servicesRef.current;
    const next = [...cur];
    const fromIdx = next.findIndex((s) => s.id === fromServiceId);
    if (fromIdx < 0) return;
    if ((next[fromIdx].group || "默认分组") === targetGroup) return;
    const [moved] = next.splice(fromIdx, 1);
    next.push({ ...moved, group: targetGroup });
    onReorderServices(next);
  };

  useEffect(() => {
    if (!dragState) return;
    const { kind, id } = dragState;
    const onMove = (e: PointerEvent) => {
      setDragState((prev) => (prev ? { ...prev, x: e.clientX, y: e.clientY } : null));
      const els = document.elementsFromPoint(e.clientX, e.clientY);
      let nextKey: string | null = null;
      if (kind === "group") {
        const hitGroup = els
          .map((el) =>
            (el as HTMLElement).closest?.("[data-local-group]")?.getAttribute("data-local-group")
          )
          .find((v): v is string => Boolean(v));
        if (hitGroup && hitGroup !== id) nextKey = `group:${hitGroup}`;
      } else {
        const hitCard = els
          .map((el) =>
            (el as HTMLElement).closest?.("[data-local-card]")?.getAttribute("data-local-card")
          )
          .find((v): v is string => Boolean(v));
        if (hitCard && hitCard !== id) {
          nextKey = `card:${hitCard}`;
        } else {
          const hitGroup = els
            .map((el) =>
              (el as HTMLElement).closest?.("[data-local-group]")?.getAttribute("data-local-group")
            )
            .find((v): v is string => Boolean(v));
          if (hitGroup) nextKey = `group-drop:${hitGroup}`;
        }
      }
      dragOverRef.current = nextKey;
      setDragOverKey(nextKey);
    };
    const onUp = () => {
      const targetKey = dragOverRef.current;
      if (targetKey) {
        if (kind === "group" && targetKey.startsWith("group:")) {
          reorderGroups(id, targetKey.slice("group:".length));
        } else if (kind === "card" && targetKey.startsWith("card:")) {
          reorderCard(id, targetKey.slice("card:".length));
        } else if (kind === "card" && targetKey.startsWith("group-drop:")) {
          moveCardToGroup(id, targetKey.slice("group-drop:".length));
        }
      }
      dragOverRef.current = null;
      setDragState(null);
      setDragOverKey(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [dragState?.kind, dragState?.id]);

  const runtimeMap = useMemo(() => {
    const m = new Map<string, LocalServiceRuntimeStatus>();
    for (const r of runtimes) m.set(r.id, r);
    return m;
  }, [runtimes]);

  const grouped = useMemo(() => {
    const map = new Map<string, LocalServiceConfig[]>();
    for (const svc of services) {
      const g = svc.group?.trim() || "默认分组";
      const arr = map.get(g) ?? [];
      arr.push(svc);
      map.set(g, arr);
    }
    return Array.from(map.entries());
  }, [services]);
  groupedRef.current = grouped;

  const runningCount = useMemo(
    () =>
      runtimes.filter(
        (r) => r.state.state === "running" || r.state.state === "starting"
      ).length,
    [runtimes]
  );

  const activeLogService = useMemo(
    () => services.find((s) => s.id === logServiceId) ?? null,
    [services, logServiceId]
  );

  const activeLines = useMemo(() => {
    if (!logServiceId) return [];
    const lines = liveLogs[logServiceId] ?? [];
    if (!logFilter.trim()) return lines;
    const q = logFilter.trim().toLowerCase();
    return lines.filter((l) => l.toLowerCase().includes(q));
  }, [liveLogs, logServiceId, logFilter]);

  useEffect(() => {
    if (logServiceId && autoScroll) {
      logEndRef.current?.scrollIntoView({ behavior: "auto" });
    }
  }, [activeLines.length, logServiceId, autoScroll]);

  const openCreateModal = (defaultGroup?: string) => {
    setEditingId(null);
    setName("");
    setGroup(defaultGroup ?? (grouped[0]?.[0] || "后端服务"));
    setCommand("");
    setCwd("");
    setPort("");
    setModalOpen(true);
  };

  const openEditModal = (svc: LocalServiceConfig) => {
    setEditingId(svc.id);
    setName(svc.name);
    setGroup(svc.group || "默认分组");
    setCommand(svc.command);
    setCwd(svc.cwd);
    setPort(svc.port ? String(svc.port) : "");
    setModalOpen(true);
  };

  const submitService = () => {
    if (!name.trim() || !command.trim()) return;
    const parsedPort = port.trim() ? parseInt(port.trim(), 10) : null;
    const prev = editingId ? services.find((s) => s.id === editingId) : undefined;
    onUpsertService({
      id: editingId ?? `svc-${Date.now()}`,
      name: name.trim(),
      group: group.trim() || "默认分组",
      command: command.trim(),
      cwd: cwd.trim(),
      port: parsedPort && !Number.isNaN(parsedPort) ? parsedPort : null,
      env: prev?.env ?? {},
    });
    setModalOpen(false);
  };

  const openLogs = (id: string) => {
    setLogServiceId(id);
    setLogFilter("");
    onFetchLogs(id);
  };

  return (
    <div className="space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <h1 className="text-[19px] font-semibold tracking-tight">本地服务托管</h1>
          <span className="font-mono text-[11.5px] px-2 py-0.5 rounded-full bg-[var(--subtle)] text-[var(--text-secondary)]">
            {runningCount} / {services.length} 运行中
          </span>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={() => openCreateModal()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 transition cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            新增服务
          </button>
          {runningCount > 0 && (
            <button
              onClick={onStopAll}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
            >
              <Power className="w-3.5 h-3.5" />
              停止全部
            </button>
          )}
        </div>
      </div>

      {services.length === 0 ? (
        <SpotlightCard className="p-10 text-center space-y-3">
          <Cpu className="w-8 h-8 mx-auto text-[var(--text-muted)]" />
          <p className="text-[14px] font-medium">尚未配置本地开发服务</p>
          <p className="text-[12.5px] text-[var(--text-muted)] max-w-md mx-auto">
            把 API、微服务、Worker 或前端 Dev Server 托管到守护进程中，一键按组启停、随时看实时日志，关掉窗口后台也不会中断。
          </p>
          <button
            onClick={() => openCreateModal()}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            添加第一个本地服务
          </button>
        </SpotlightCard>
      ) : (
        <div className="space-y-5">
          {grouped.map(([groupName, items]) => {
            const groupRunning = items.filter((s) => {
              const st = runtimeMap.get(s.id)?.state.state;
              return st === "running" || st === "starting";
            }).length;

            return (
              <div
                key={groupName}
                data-local-group={groupName}
                className={`space-y-2.5 rounded-2xl p-2 -mx-2 transition-all ${
                  dragOverKey === `group:${groupName}` ||
                  dragOverKey === `group-drop:${groupName}`
                    ? "ring-2 ring-[var(--accent)]/60 bg-[var(--accent)]/[0.03]"
                    : ""
                } ${
                  dragState?.kind === "group" && dragState.id === groupName
                    ? "opacity-55"
                    : ""
                }`}
              >
                <div className="flex items-center justify-between px-1 select-none">
                  <div className="flex items-center gap-1.5">
                    <span
                      onPointerDown={(e) => {
                        e.preventDefault();
                        setDragState({
                          kind: "group",
                          id: groupName,
                          label: `小组：${groupName}`,
                          x: e.clientX,
                          y: e.clientY,
                        });
                      }}
                      title="按住拖动调整小组顺序"
                      className="cursor-grab active:cursor-grabbing text-[var(--text-muted)] hover:text-[var(--text-primary)] p-1 -ml-1 rounded hover:bg-[var(--hover)]"
                    >
                      <GripVertical className="w-3.5 h-3.5" />
                    </span>
                    <span className="text-[13.5px] font-semibold">{groupName}</span>
                    <span className="font-mono text-[11px] text-[var(--text-muted)]">
                      {groupRunning}/{items.length}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      onClick={() => onStartGroup(groupName)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-emerald-500/12 text-emerald-600 hover:bg-emerald-500/20 transition cursor-pointer"
                    >
                      <Play className="w-3 h-3 fill-current" />
                      启动全组
                    </button>
                    {groupRunning > 0 && (
                      <button
                        onClick={() => onStopGroup(groupName)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                      >
                        <Square className="w-3 h-3 fill-current" />
                        停止全组
                      </button>
                    )}
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-3.5">
                  {items.map((svc) => {
                    const rt = runtimeMap.get(svc.id);
                    const st = rt?.state.state ?? "stopped";
                    const isRunning = st === "running" || st === "starting";

                    let statusPill = (
                      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-[var(--subtle)] text-[var(--text-muted)]">
                        ● 已停止
                      </span>
                    );
                    if (st === "running") {
                      statusPill = (
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-emerald-500/12 text-emerald-600 font-medium">
                          ● 运行中{rt?.port_ready ? " · 端口活" : ""}
                        </span>
                      );
                    } else if (st === "starting") {
                      statusPill = (
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-amber-500/12 text-amber-600 font-medium">
                          ● 启动中...
                        </span>
                      );
                    } else if (st === "exited" && rt?.state.state === "exited") {
                      statusPill = (
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-rose-500/12 text-rose-600">
                          ● 已退出 ({rt.state.code ?? "?"})
                        </span>
                      );
                    } else if (st === "error" && rt?.state.state === "error") {
                      statusPill = (
                        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-rose-500/12 text-rose-600">
                          ● 异常
                        </span>
                      );
                    }

                    return (
                      <div
                        key={svc.id}
                        data-local-card={svc.id}
                        className={`rounded-2xl transition-all ${
                          dragOverKey === `card:${svc.id}`
                            ? "ring-2 ring-[var(--accent)] scale-[1.01]"
                            : ""
                        } ${
                          dragState?.kind === "card" && dragState.id === svc.id
                            ? "opacity-55"
                            : ""
                        }`}
                      >
                      <SpotlightCard
                        hoverLift
                        spotlightColor={
                          isRunning
                            ? "rgba(16, 185, 129, 0.13)"
                            : "rgba(79, 108, 245, 0.09)"
                        }
                        className="p-4 group flex flex-col justify-between gap-3 h-full"
                      >
                        <div className="space-y-1.5">
                          <div className="flex items-center justify-between gap-2 select-none">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <span
                                onPointerDown={(e) => {
                                  e.preventDefault();
                                  e.stopPropagation();
                                  setDragState({
                                    kind: "card",
                                    id: svc.id,
                                    label: svc.name,
                                    x: e.clientX,
                                    y: e.clientY,
                                  });
                                }}
                                title="按住拖动调整卡片顺序或跨组移动"
                                className="cursor-grab active:cursor-grabbing text-[var(--text-muted)] hover:text-[var(--text-primary)] p-1 -ml-1 rounded hover:bg-[var(--hover)] shrink-0"
                              >
                                <GripVertical className="w-3.5 h-3.5" />
                              </span>
                              <span className="text-[14px] font-semibold truncate">
                                {svc.name}
                              </span>
                              {svc.port && (
                                <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-secondary)]">
                                  :{svc.port}
                                </span>
                              )}
                            </div>
                            {statusPill}
                          </div>

                          <div
                            className="font-mono text-[11.5px] text-[var(--text-secondary)] truncate"
                            title={svc.command}
                          >
                            {svc.command}
                          </div>
                          {svc.cwd && (
                            <div
                              className="flex items-center gap-1 font-mono text-[11px] text-[var(--text-muted)] truncate"
                              title={svc.cwd}
                            >
                              <FolderOpen className="w-3 h-3 shrink-0" />
                              <span className="truncate">{svc.cwd}</span>
                            </div>
                          )}
                        </div>

                        <div className="pt-2.5 border-t border-[var(--border)] flex items-center justify-between gap-2 text-[11.5px]">
                          <div className="flex items-center gap-1.5">
                            {isRunning ? (
                              <>
                                <button
                                  onClick={() => onStopService(svc.id)}
                                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-rose-500/10 text-rose-600 hover:bg-rose-500/20 font-medium transition cursor-pointer"
                                >
                                  <Square className="w-3 h-3 fill-current" />
                                  停止
                                </button>
                                <button
                                  onClick={() => onRestartService(svc.id)}
                                  className="inline-flex items-center gap-1 px-2 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] transition cursor-pointer"
                                  title="重启服务"
                                >
                                  <RotateCw className="w-3 h-3" />
                                </button>
                              </>
                            ) : (
                              <button
                                onClick={() => onStartService(svc.id)}
                                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-emerald-500/12 text-emerald-600 hover:bg-emerald-500/20 font-medium transition cursor-pointer"
                              >
                                <Play className="w-3 h-3 fill-current" />
                                启动
                              </button>
                            )}
                            <button
                              onClick={() => openLogs(svc.id)}
                              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] transition cursor-pointer"
                            >
                              <FileText className="w-3 h-3" />
                              日志
                            </button>
                          </div>

                          <div className="flex items-center gap-1 text-[var(--text-muted)]">
                            {isRunning && rt?.started_at && (
                              <span className="font-mono text-[10.5px] mr-1">
                                {formatUptime(rt.started_at)}
                              </span>
                            )}
                            <button
                              onClick={() => openEditModal(svc)}
                              title="编辑服务"
                              className="opacity-0 group-hover:opacity-100 p-1 rounded hover:text-[var(--text-primary)] transition cursor-pointer"
                            >
                              <Pencil className="w-3.5 h-3.5" />
                            </button>
                            <button
                              onClick={() => onDeleteService(svc.id)}
                              title="删除服务"
                              className="opacity-0 group-hover:opacity-100 p-1 rounded hover:text-rose-600 transition cursor-pointer"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>
                      </SpotlightCard>
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Floating Drag Ghost Badge */}
      {dragState && (
        <div
          style={{ left: dragState.x + 14, top: dragState.y + 12 }}
          className="fixed z-50 pointer-events-none px-3 py-1.5 rounded-xl bg-[var(--primary-bg)] text-[var(--primary-fg)] text-[12px] font-medium shadow-xl flex items-center gap-1.5"
        >
          <GripVertical className="w-3.5 h-3.5 opacity-80" />
          正在移动：{dragState.label}
        </div>
      )}

      {/* Opaque Slide-Over Real-time Process Log Drawer */}
      <AnimatePresence>
        {activeLogService && (
          <>
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              onClick={() => setLogServiceId(null)}
              className="fixed inset-0 bg-black/30 backdrop-blur-[2px] z-40"
            />
            <motion.div
              initial={{ x: "100%" }}
              animate={{ x: 0 }}
              exit={{ x: "100%" }}
              transition={{ type: "spring", stiffness: 360, damping: 34 }}
              className="fixed top-0 right-0 bottom-0 w-[620px] max-w-[92vw] bg-white dark:bg-[#14171f] border-l border-[var(--border-strong)] shadow-2xl z-50 flex flex-col"
            >
              <div className="px-4 py-3 border-b border-[var(--border)] bg-white dark:bg-[#14171f] flex items-center justify-between gap-2">
                <div className="min-w-0">
                  <div className="text-[14px] font-semibold truncate">
                    {activeLogService.name} · 实时日志
                  </div>
                  <div className="font-mono text-[11px] text-[var(--text-muted)] truncate">
                    {activeLogService.command}
                  </div>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    onClick={() => onClearLogs(activeLogService.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
                  >
                    <Eraser className="w-3.5 h-3.5" />
                    清空
                  </button>
                  <button
                    onClick={() => setLogServiceId(null)}
                    className="p-1.5 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
                  >
                    <X className="w-4 h-4" />
                  </button>
                </div>
              </div>

              <div className="px-4 py-2 border-b border-[var(--border)] bg-zinc-50 dark:bg-[#1a1e28] flex items-center justify-between gap-3 text-[12px]">
                <div className="relative flex-1">
                  <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
                  <input
                    value={logFilter}
                    onChange={(e) => setLogFilter(e.target.value)}
                    placeholder="过滤关键词（如 ERROR / 404 / Traceback）"
                    className="w-full pl-8 pr-3 py-1 rounded-lg bg-white dark:bg-[#11141c] border border-[var(--border)] text-[12px] outline-none"
                  />
                </div>
                <label className="inline-flex items-center gap-1.5 text-[11.5px] text-[var(--text-secondary)] cursor-pointer shrink-0">
                  <input
                    type="checkbox"
                    checked={autoScroll}
                    onChange={(e) => setAutoScroll(e.target.checked)}
                  />
                  自动滚底
                </label>
              </div>

              <div className="flex-1 overflow-y-auto p-4 font-mono text-[12px] leading-relaxed select-text bg-[#f8fafc] dark:bg-[#0e1117]">
                {activeLines.length === 0 ? (
                  <div className="py-12 text-center text-[var(--text-muted)]">
                    暂无输出日志（启动服务后 stdout / stderr 会实时流式显示）
                  </div>
                ) : (
                  activeLines.map((rawLine, i) => {
                    const line = stripAnsi(rawLine);
                    const color = classifyLogColor(line);
                    return (
                      <div key={i} className={`${color} whitespace-pre-wrap break-all`}>
                        {line}
                      </div>
                    );
                  })
                )}
                <div ref={logEndRef} />
              </div>
            </motion.div>
          </>
        )}
      </AnimatePresence>

      {/* Add / Edit Service Modal */}
      <Modal
        open={modalOpen}
        onClose={() => setModalOpen(false)}
        title={editingId ? "编辑本地服务" : "新增本地服务"}
        subtitle="由守护进程后台静默运行（不弹黑框），停止时自动清理完整进程树"
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">服务名称</label>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="例如：API 后端"
                className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">所属分组</label>
              <input
                value={group}
                onChange={(e) => setGroup(e.target.value)}
                placeholder="例如：后端核心 / 前端"
                className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
              />
            </div>
          </div>
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">启动命令</label>
            <input
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              placeholder="例如：uv run uvicorn app.main:app --host 127.0.0.1 --port 8000"
              className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
          </div>
          <div className="grid grid-cols-[1fr_110px] gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">工作目录 (cwd)</label>
              <input
                value={cwd}
                onChange={(e) => setCwd(e.target.value)}
                placeholder="例如：E:\Projects\my-app\api"
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">探活端口</label>
              <input
                value={port}
                onChange={(e) => setPort(e.target.value)}
                placeholder="如 8000"
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              取消
            </button>
            <button
              disabled={!name.trim() || !command.trim()}
              onClick={submitService}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium disabled:opacity-50 cursor-pointer"
            >
              保存服务
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
