import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "motion/react";
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  closestCenter,
  defaultDropAnimationSideEffects,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  arrayMove,
  rectSortingStrategy,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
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
  Sparkles,
} from "lucide-react";
import type { LocalServiceConfig, LocalServiceRuntimeStatus } from "../types";
import { SpotlightCard } from "../components/SpotlightCard";
import { useI18n } from "../lib/i18n";
import { Modal } from "../components/Modal";
import { SelectionPopover } from "../components/SelectionPopover";
import { formatUptime } from "../lib/format";

const ANSI_RE = /\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;
function stripAnsi(s: string): string {
  return s.replace(ANSI_RE, "");
}

function classifyLogColor(line: string): string {
  if (line.startsWith("[DTM]")) return "text-[var(--accent)] font-medium";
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

function renderStatusPill(
  rt: LocalServiceRuntimeStatus | undefined,
  t: (zh: string, en: string) => string
) {
  const st = rt?.state.state ?? "stopped";
  if (st === "running") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-emerald-500/12 text-emerald-600 font-medium shrink-0">
        ● {t("运行中", "Running")}{rt?.port_ready ? t(" · 端口活", " · Port OK") : ""}
      </span>
    );
  }
  if (st === "starting") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-amber-500/12 text-amber-600 font-medium shrink-0">
        ● {t("启动中...", "Starting...")}
      </span>
    );
  }
  if (st === "exited" && rt?.state.state === "exited") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-rose-500/12 text-rose-600 shrink-0">
        ● {t("已退出", "Exited")} ({rt.state.code ?? "?"})
      </span>
    );
  }
  if (st === "error") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-rose-500/12 text-rose-600 shrink-0">
        ● {t("异常", "Error")}
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] bg-[var(--subtle)] text-[var(--text-muted)] shrink-0">
      ● {t("已停止", "Stopped")}
    </span>
  );
}

interface SortableServiceCardProps {
  svc: LocalServiceConfig;
  rt?: LocalServiceRuntimeStatus;
  onStart: () => void;
  onStop: () => void;
  onRestart: () => void;
  onLogs: () => void;
  onEdit: () => void;
  onDelete: () => void;
}

const SortableServiceCard: React.FC<SortableServiceCardProps> = ({
  svc,
  rt,
  onStart,
  onStop,
  onRestart,
  onLogs,
  onEdit,
  onDelete,
}) => {
  const { t } = useI18n();
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: `card:${svc.id}` });

  const st = rt?.state.state ?? "stopped";
  const isRunning = st === "running" || st === "starting";

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    transition: transition ?? "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
    zIndex: isDragging ? 30 : undefined,
  };

  return (
    <div
      ref={setNodeRef}
      style={style}
      className={isDragging ? "opacity-30" : ""}
    >
      <SpotlightCard
        hoverLift={!isDragging}
        spotlightColor={
          isRunning ? "rgba(16, 185, 129, 0.13)" : "rgba(79, 108, 245, 0.09)"
        }
        className={`p-4 group flex flex-col justify-between gap-3 h-full ${
          isDragging ? "ring-2 ring-[var(--accent)]/50 border-dashed" : ""
        }`}
      >
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2 select-none">
            <div className="flex items-center gap-1.5 min-w-0">
              <button
                type="button"
                {...attributes}
                {...listeners}
                title="按住拖动调整顺序或跨组移动"
                className="cursor-grab active:cursor-grabbing text-[var(--text-muted)] hover:text-[var(--text-primary)] p-1 -ml-1 rounded hover:bg-[var(--hover)] shrink-0 touch-none"
              >
                <GripVertical className="w-3.5 h-3.5" />
              </button>
              <span className="text-[14px] font-semibold truncate">{svc.name}</span>
              {svc.port && (
                <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-secondary)]">
                  :{svc.port}
                </span>
              )}
            </div>
            {renderStatusPill(rt, t)}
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
                  onClick={onStop}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-rose-500/10 text-rose-600 hover:bg-rose-500/20 font-medium transition cursor-pointer"
                >
                  <Square className="w-3 h-3 fill-current" />
                  {t("停止", "Stop")}
                </button>
                <button
                  onClick={onRestart}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] transition cursor-pointer"
                  title={t("重启服务", "Restart")}
                >
                  <RotateCw className="w-3 h-3" />
                </button>
              </>
            ) : (
              <button
                onClick={onStart}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-emerald-500/12 text-emerald-600 hover:bg-emerald-500/20 font-medium transition cursor-pointer"
              >
                <Play className="w-3 h-3 fill-current" />
                {t("启动", "Start")}
              </button>
            )}
            <button
              onClick={onLogs}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <FileText className="w-3 h-3" />
              {t("日志", "Logs")}
            </button>
          </div>

          <div className="flex items-center gap-1 text-[var(--text-muted)]">
            {isRunning && rt?.started_at && (
              <span className="font-mono text-[10.5px] mr-1">
                {formatUptime(rt.started_at)}
              </span>
            )}
            <button
              onClick={onEdit}
              title="编辑服务"
              className="opacity-0 group-hover:opacity-100 p-1 rounded hover:text-[var(--text-primary)] transition cursor-pointer"
            >
              <Pencil className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={onDelete}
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
};

interface SortableServiceGroupProps {
  groupName: string;
  items: LocalServiceConfig[];
  runtimeMap: Map<string, LocalServiceRuntimeStatus>;
  onStartGroup: () => void;
  onStopGroup: () => void;
  onStartService: (id: string) => void;
  onStopService: (id: string) => void;
  onRestartService: (id: string) => void;
  onOpenLogs: (id: string) => void;
  onEditService: (svc: LocalServiceConfig) => void;
  onDeleteService: (id: string) => void;
}

const SortableServiceGroup: React.FC<SortableServiceGroupProps> = ({
  groupName,
  items,
  runtimeMap,
  onStartGroup,
  onStopGroup,
  onStartService,
  onStopService,
  onRestartService,
  onOpenLogs,
  onEditService,
  onDeleteService,
}) => {
  const { t } = useI18n();
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: `group:${groupName}` });

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    transition: transition ?? "transform 240ms cubic-bezier(0.22, 1, 0.36, 1)",
    zIndex: isDragging ? 25 : undefined,
  };

  const groupRunning = items.filter((s) => {
    const st = runtimeMap.get(s.id)?.state.state;
    return st === "running" || st === "starting";
  }).length;

  return (
    <div
      ref={setNodeRef}
      style={style}
      className={`space-y-2.5 rounded-2xl p-2 -mx-2 ${
        isDragging ? "opacity-35 ring-2 ring-[var(--accent)]/50 border-dashed" : ""
      }`}
    >
      <div className="flex items-center justify-between px-1 select-none">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            {...attributes}
            {...listeners}
            title="按住拖动调整小组顺序"
            className="cursor-grab active:cursor-grabbing text-[var(--text-muted)] hover:text-[var(--text-primary)] p-1 -ml-1 rounded hover:bg-[var(--hover)] touch-none"
          >
            <GripVertical className="w-3.5 h-3.5" />
          </button>
          <span className="text-[13.5px] font-semibold">{groupName}</span>
          <span className="font-mono text-[11px] text-[var(--text-muted)]">
            {groupRunning}/{items.length}
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          <button
            onClick={onStartGroup}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-emerald-500/12 text-emerald-600 hover:bg-emerald-500/20 transition cursor-pointer"
          >
            <Play className="w-3 h-3 fill-current" />
            {t("启动全组", "Start Group")}
          </button>
          {groupRunning > 0 && (
            <button
              onClick={onStopGroup}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
            >
              <Square className="w-3 h-3 fill-current" />
              {t("停止全组", "Stop Group")}
            </button>
          )}
        </div>
      </div>

      <SortableContext
        items={items.map((s) => `card:${s.id}`)}
        strategy={rectSortingStrategy}
      >
        <div className="grid grid-cols-2 gap-3.5">
          {items.map((svc) => (
            <SortableServiceCard
              key={svc.id}
              svc={svc}
              rt={runtimeMap.get(svc.id)}
              onStart={() => onStartService(svc.id)}
              onStop={() => onStopService(svc.id)}
              onRestart={() => onRestartService(svc.id)}
              onLogs={() => onOpenLogs(svc.id)}
              onEdit={() => onEditService(svc)}
              onDelete={() => onDeleteService(svc.id)}
            />
          ))}
        </div>
      </SortableContext>
    </div>
  );
};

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
  onQuoteToAgent: (quote: { source: string; content: string; lineCount: number }) => void;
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
  onQuoteToAgent,
}) => {
  const { t } = useI18n();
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
  const [logCtxMenu, setLogCtxMenu] = useState<{ x: number; y: number; selected: string } | null>(null);
  const logBodyRef = useRef<HTMLDivElement>(null);
  const logEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!logCtxMenu) return;
    const close = () => setLogCtxMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [logCtxMenu]);

  // Live draft state during dragging so cards/groups physically displace smoothly at 60fps
  const [draftServices, setDraftServices] = useState<LocalServiceConfig[] | null>(null);
  const [activeDragId, setActiveDragId] = useState<string | null>(null);
  const draftRef = useRef<LocalServiceConfig[] | null>(null);
  draftRef.current = draftServices;

  const displayServices = draftServices ?? services;

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } })
  );

  const runtimeMap = useMemo(() => {
    const m = new Map<string, LocalServiceRuntimeStatus>();
    for (const r of runtimes) m.set(r.id, r);
    return m;
  }, [runtimes]);

  const grouped = useMemo(() => {
    const map = new Map<string, LocalServiceConfig[]>();
    for (const svc of displayServices) {
      const g = svc.group?.trim() || "默认分组";
      const arr = map.get(g) ?? [];
      arr.push(svc);
      map.set(g, arr);
    }
    return Array.from(map.entries());
  }, [displayServices]);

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
    if (!logServiceId) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setLogServiceId(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [logServiceId]);

  useEffect(() => {
    if (logServiceId && autoScroll) {
      logEndRef.current?.scrollIntoView({ behavior: "auto" });
    }
  }, [activeLines.length, logServiceId, autoScroll]);

  const handleDragStart = (event: DragStartEvent) => {
    setActiveDragId(String(event.active.id));
    setDraftServices([...services]);
  };

  const handleDragOver = (event: DragOverEvent) => {
    const { active, over } = event;
    if (!over || active.id === over.id) return;
    const activeStr = String(active.id);
    const overStr = String(over.id);

    setDraftServices((prev) => {
      const list = prev ?? [...services];
      if (activeStr.startsWith("group:") && overStr.startsWith("group:")) {
        const fromGroup = activeStr.slice("group:".length);
        const toGroup = overStr.slice("group:".length);
        if (fromGroup === toGroup) return list;
        const map = new Map<string, LocalServiceConfig[]>();
        for (const s of list) {
          const g = s.group?.trim() || "默认分组";
          const arr = map.get(g) ?? [];
          arr.push(s);
          map.set(g, arr);
        }
        const names = Array.from(map.keys());
        const fi = names.indexOf(fromGroup);
        const ti = names.indexOf(toGroup);
        if (fi < 0 || ti < 0) return list;
        const nextNames = arrayMove(names, fi, ti);
        return nextNames.flatMap((g) => map.get(g) ?? []);
      }

      if (activeStr.startsWith("card:")) {
        const fromId = activeStr.slice("card:".length);
        const fromIdx = list.findIndex((s) => s.id === fromId);
        if (fromIdx < 0) return list;

        if (overStr.startsWith("card:")) {
          const toId = overStr.slice("card:".length);
          const toIdx = list.findIndex((s) => s.id === toId);
          if (toIdx < 0 || fromIdx === toIdx) return list;
          const next = [...list];
          const [moved] = next.splice(fromIdx, 1);
          const targetGroup = list[toIdx].group;
          next.splice(toIdx, 0, { ...moved, group: targetGroup });
          return next;
        }

        if (overStr.startsWith("group:")) {
          const targetGroup = overStr.slice("group:".length);
          if ((list[fromIdx].group?.trim() || "默认分组") === targetGroup) return list;
          const next = [...list];
          const [moved] = next.splice(fromIdx, 1);
          next.push({ ...moved, group: targetGroup });
          return next;
        }
      }
      return list;
    });
  };

  const handleDragEnd = () => {
    const finalOrder = draftRef.current;
    setActiveDragId(null);
    setDraftServices(null);
    if (finalOrder) {
      const changed =
        finalOrder.length === services.length &&
        finalOrder.some(
          (s, i) => s.id !== services[i]?.id || s.group !== services[i]?.group
        );
      if (changed) {
        onReorderServices(finalOrder);
      }
    }
  };

  const activeCardOverlay = useMemo(() => {
    if (!activeDragId?.startsWith("card:")) return null;
    const id = activeDragId.slice("card:".length);
    return displayServices.find((s) => s.id === id) ?? null;
  }, [activeDragId, displayServices]);

  const activeGroupOverlay = useMemo(() => {
    if (!activeDragId?.startsWith("group:")) return null;
    const g = activeDragId.slice("group:".length);
    return grouped.find(([name]) => name === g) ?? null;
  }, [activeDragId, grouped]);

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
          <h1 className="text-[19px] font-semibold tracking-tight">
            {t("本地服务托管", "Local Services")}
          </h1>
          <span className="font-mono text-[11.5px] px-2 py-0.5 rounded-full bg-[var(--subtle)] text-[var(--text-secondary)]">
            {runningCount} / {services.length} {t("运行中", "running")}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <button
            onClick={() => openCreateModal()}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 transition cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            {t("新增服务", "Add Service")}
          </button>
          {runningCount > 0 && (
            <button
              onClick={onStopAll}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
            >
              <Power className="w-3.5 h-3.5" />
              {t("停止全部", "Stop All")}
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
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragStart={handleDragStart}
          onDragOver={handleDragOver}
          onDragEnd={handleDragEnd}
          onDragCancel={() => {
            setActiveDragId(null);
            setDraftServices(null);
          }}
        >
          <SortableContext
            items={grouped.map(([g]) => `group:${g}`)}
            strategy={verticalListSortingStrategy}
          >
            <div className="space-y-4">
              {grouped.map(([groupName, items]) => (
                <SortableServiceGroup
                  key={groupName}
                  groupName={groupName}
                  items={items}
                  runtimeMap={runtimeMap}
                  onStartGroup={() => onStartGroup(groupName)}
                  onStopGroup={() => onStopGroup(groupName)}
                  onStartService={onStartService}
                  onStopService={onStopService}
                  onRestartService={onRestartService}
                  onOpenLogs={openLogs}
                  onEditService={openEditModal}
                  onDeleteService={onDeleteService}
                />
              ))}
            </div>
          </SortableContext>

          <DragOverlay
            dropAnimation={{
              sideEffects: defaultDropAnimationSideEffects({
                styles: { active: { opacity: "0.3" } },
              }),
            }}
          >
            {activeCardOverlay ? (
              <div className="rounded-2xl bg-white dark:bg-[#1a1f2b] border border-[var(--accent)]/50 shadow-2xl p-4 scale-[1.02] space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <GripVertical className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                    <span className="text-[14px] font-semibold truncate">
                      {activeCardOverlay.name}
                    </span>
                    {activeCardOverlay.port && (
                      <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-secondary)]">
                        :{activeCardOverlay.port}
                      </span>
                    )}
                  </div>
                  {renderStatusPill(runtimeMap.get(activeCardOverlay.id), t)}
                </div>
                <div className="font-mono text-[11.5px] text-[var(--text-secondary)] truncate">
                  {activeCardOverlay.command}
                </div>
              </div>
            ) : activeGroupOverlay ? (
              <div className="rounded-2xl bg-white dark:bg-[#1a1f2b] border border-[var(--accent)]/50 shadow-2xl px-4 py-3 flex items-center justify-between scale-[1.01]">
                <div className="flex items-center gap-2 text-[13.5px] font-semibold">
                  <GripVertical className="w-3.5 h-3.5 text-[var(--accent)]" />
                  <span>{activeGroupOverlay[0]}</span>
                  <span className="font-mono text-[11px] px-2 py-0.5 rounded-full bg-[var(--subtle)] text-[var(--text-secondary)]">
                    {activeGroupOverlay[1].length} 个服务
                  </span>
                </div>
                <span className="text-[11px] text-[var(--text-muted)]">松手放置小组</span>
              </div>
            ) : null}
          </DragOverlay>
        </DndContext>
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
                    onClick={() => {
                      const selected = window.getSelection()?.toString().trim() ?? "";
                      const excerpt = selected
                        ? selected
                        : activeLines
                            .slice(-40)
                            .map((r) => stripAnsi(r))
                            .join("\n");
                      const trimmed = excerpt.slice(0, 3500).trim();
                      const lineCount = trimmed ? trimmed.split(/\r?\n/).length : 0;
                      setLogServiceId(null);
                      onQuoteToAgent({
                        source: activeLogService.name,
                        content: trimmed,
                        lineCount,
                      });
                    }}
                    title={t("引用选中日志（或最新日志）到 Agent 输入框", "Quote selected or recent logs to Agent")}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 transition cursor-pointer"
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    {t("问 Agent", "Ask Agent")}
                  </button>
                  <button
                    onClick={() => onClearLogs(activeLogService.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
                  >
                    <Eraser className="w-3.5 h-3.5" />
                    {t("清空", "Clear")}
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

              <div
                ref={logBodyRef}
                onContextMenu={(e) => {
                  e.preventDefault();
                  const sel = window.getSelection()?.toString().trim() ?? "";
                  const x = Math.min(e.clientX, window.innerWidth - 210);
                  const y = Math.min(e.clientY, window.innerHeight - 110);
                  setLogCtxMenu({ x, y, selected: sel });
                }}
                className="flex-1 overflow-y-auto p-3 font-mono text-[11.5px] leading-[1.65] select-text bg-[#f8fafc] dark:bg-[#0e1117]"
              >
                {activeLines.length === 0 ? (
                  <div className="py-12 text-center text-[var(--text-muted)] font-sans text-[12.5px]">
                    {t("暂无输出日志（启动服务后 stdout / stderr 会实时流式显示）", "No logs yet")}
                  </div>
                ) : (
                  activeLines.map((rawLine, i) => {
                    const line = stripAnsi(rawLine);
                    const color = classifyLogColor(line);
                    return (
                      <div
                        key={i}
                        className="flex gap-3 px-2 py-0.5 rounded hover:bg-black/[0.03] dark:hover:bg-white/[0.04]"
                      >
                        <span className="w-8 text-right text-zinc-400 dark:text-zinc-600 select-none shrink-0 tabular-nums">
                          {i + 1}
                        </span>
                        <span className={`${color} whitespace-pre-wrap break-all`}>
                          {line}
                        </span>
                      </div>
                    );
                  })
                )}
                <div ref={logEndRef} />
              </div>

              <SelectionPopover
                containerRef={logBodyRef}
                actionLabel={t("问 Agent", "Ask Agent")}
                onAction={(selectedText) => {
                  const trimmed = selectedText.slice(0, 3500).trim();
                  if (!trimmed) return;
                  const lineCount = trimmed.split(/\r?\n/).length;
                  setLogCtxMenu(null);
                  setLogServiceId(null);
                  onQuoteToAgent({
                    source: activeLogService.name,
                    content: trimmed,
                    lineCount,
                  });
                }}
              />

              {logCtxMenu && (
                <div
                  style={{ left: logCtxMenu.x, top: logCtxMenu.y }}
                  onClick={(e) => e.stopPropagation()}
                  className="fixed z-[70] w-48 rounded-xl bg-white dark:bg-[#1a1f2b] border border-[var(--border-strong)] shadow-2xl p-1 text-[12px]"
                >
                  <button
                    onClick={() => {
                      const excerpt = logCtxMenu.selected
                        ? logCtxMenu.selected
                        : activeLines
                            .slice(-40)
                            .map((r) => stripAnsi(r))
                            .join("\n");
                      const trimmed = excerpt.slice(0, 3500).trim();
                      const lineCount = trimmed ? trimmed.split(/\r?\n/).length : 0;
                      setLogCtxMenu(null);
                      setLogServiceId(null);
                      onQuoteToAgent({
                        source: activeLogService.name,
                        content: trimmed,
                        lineCount,
                      });
                    }}
                    className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-left text-[var(--accent)] font-medium hover:bg-[var(--accent)]/10 transition cursor-pointer"
                  >
                    <Sparkles className="w-3.5 h-3.5 shrink-0" />
                    <span>
                      {logCtxMenu.selected
                        ? t("问 Agent（选中日志）", "Ask Agent (Selection)")
                        : t("问 Agent（最近日志）", "Ask Agent (Recent)")}
                    </span>
                  </button>
                  {logCtxMenu.selected && (
                    <button
                      onClick={() => {
                        navigator.clipboard.writeText(logCtxMenu.selected);
                        setLogCtxMenu(null);
                      }}
                      className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-left text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
                    >
                      <FileText className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
                      <span>{t("复制选中文本", "Copy Selection")}</span>
                    </button>
                  )}
                </div>
              )}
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
