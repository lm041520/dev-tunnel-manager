import React, { useMemo, useState } from "react";
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  closestCenter,
  defaultDropAnimationSideEffects,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  arrayMove,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import {
  HardDrive,
  Sparkles,
  Play,
  Square,
  RotateCw,
  FileText,
  Box,
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  FolderGit2,
  FolderPlus,
  Trash2,
  GripVertical,
} from "lucide-react";
import type { ContainerInfo, DockerDiskUsage, DockerOp } from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";

interface DockerViewProps {
  profileId?: string;
  containers: ContainerInfo[];
  customGroups: string[];
  groupOverrides: Record<string, string>;
  dockerDisk?: DockerDiskUsage | null;
  onQueryDisk: (profileId: string) => void;
  onPruneSafe: (profileId: string) => void;
  onDockerAction: (profileId: string, name: string, op: DockerOp) => void;
  onViewLogs: (profileId: string, name: string) => void;
  onCreateGroup: (profileId: string, groupName: string) => void;
  onDeleteGroup: (profileId: string, groupName: string) => void;
  onAssignGroup: (profileId: string, containerName: string, groupName: string | null) => void;
}

interface SortableDockerGroupProps {
  groupName: string;
  items: ContainerInfo[];
  isCollapsed: boolean;
  profileId?: string;
  isCustomGroup: boolean;
  allGroupNames: string[];
  groupOverrides: Record<string, string>;
  onToggle: () => void;
  onDockerAction: (profileId: string, name: string, op: DockerOp) => void;
  onViewLogs: (profileId: string, name: string) => void;
  onDeleteGroup: (profileId: string, groupName: string) => void;
  onAssignGroup: (profileId: string, containerName: string, groupName: string | null) => void;
}

function formatShortImage(image: string): string {
  const parts = image.split("/");
  return parts.length > 1 ? parts[parts.length - 1] : image;
}

const SortableDockerGroup: React.FC<SortableDockerGroupProps> = ({
  groupName,
  items,
  isCollapsed,
  profileId,
  isCustomGroup,
  allGroupNames,
  groupOverrides,
  onToggle,
  onDockerAction,
  onViewLogs,
  onDeleteGroup,
  onAssignGroup,
}) => {
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({ id: groupName });

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    transition: transition ?? "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)",
    zIndex: isDragging ? 30 : undefined,
  };

  const runningCount = items.filter((c) => c.state === "running").length;

  return (
    <div
      ref={setNodeRef}
      style={style}
      className={`liquid-glass rounded-2xl overflow-hidden ${
        isDragging ? "opacity-35 ring-2 ring-[var(--accent)]/50 border-dashed" : ""
      }`}
    >
      {/* Project Group Header */}
      <div className="px-4 py-2.5 bg-[var(--subtle)] border-b border-[var(--border)] flex items-center justify-between gap-2 select-none">
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            {...attributes}
            {...listeners}
            title="按住拖动调整分组顺序"
            className="cursor-grab active:cursor-grabbing text-[var(--text-muted)] hover:text-[var(--text-primary)] p-1 -ml-1 rounded hover:bg-[var(--hover)] touch-none"
          >
            <GripVertical className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={onToggle}
            className="flex items-center gap-2 text-[13px] font-semibold cursor-pointer"
          >
            {isCollapsed ? (
              <ChevronRight className="w-4 h-4 text-[var(--text-muted)]" />
            ) : (
              <ChevronDown className="w-4 h-4 text-[var(--text-muted)]" />
            )}
            <FolderGit2 className="w-4 h-4 text-[var(--accent)]" />
            <span>{groupName}</span>
            <span className="font-mono text-[11px] font-medium px-2 py-0.5 rounded-full bg-[var(--card-solid)] text-[var(--text-secondary)] border border-[var(--border)]">
              {runningCount}/{items.length} 运行中
            </span>
          </button>
        </div>

        {profileId && (
          <div className="flex items-center gap-1.5 text-[11.5px]">
            {runningCount < items.length && (
              <button
                onClick={() => {
                  items
                    .filter((c) => c.state !== "running")
                    .forEach((c) => onDockerAction(profileId, c.name, "start"));
                }}
                className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-emerald-600 hover:bg-emerald-500/10 transition cursor-pointer"
              >
                <Play className="w-3 h-3" />
                启动整组
              </button>
            )}
            {runningCount > 0 && (
              <button
                onClick={() => {
                  items
                    .filter((c) => c.state === "running")
                    .forEach((c) => onDockerAction(profileId, c.name, "stop"));
                }}
                className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
              >
                <Square className="w-3 h-3" />
                停止整组
              </button>
            )}
            {isCustomGroup && (
              <button
                onClick={() => onDeleteGroup(profileId, groupName)}
                title="删除自定义分组（不影响容器本身）"
                className="p-1 rounded-lg text-[var(--text-muted)] hover:text-rose-500 hover:bg-rose-500/10 transition cursor-pointer"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        )}
      </div>

      {/* Container Rows */}
      {!isCollapsed && (
        <div className="divide-y divide-[var(--border)]">
          {items.length === 0 ? (
            <div className="px-4 py-4 text-[12px] text-[var(--text-muted)]">
              空分组 · 可在任意容器右侧下拉菜单将其移入本组
            </div>
          ) : (
            items.map((c) => {
              const running = c.state === "running";
              const assigned = groupOverrides[c.name] ?? "";
              return (
                <div
                  key={c.id}
                  className="px-4 py-2.5 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60 transition"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <Box
                      className={`w-4 h-4 shrink-0 ${
                        running ? "text-emerald-500" : "text-[var(--text-muted)]"
                      }`}
                    />
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 min-w-0">
                        <span className="text-[13.5px] font-semibold shrink-0">{c.name}</span>
                        <span
                          className={`text-[11px] px-2 py-0.5 rounded-full font-medium shrink-0 ${
                            running
                              ? "bg-emerald-500/12 text-emerald-600"
                              : "bg-[var(--subtle)] text-[var(--text-muted)]"
                          }`}
                        >
                          ● {running ? "运行中" : "已停止"}
                        </span>
                        <span
                          title={c.image}
                          className="font-mono text-[11px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)] truncate max-w-[200px]"
                        >
                          {formatShortImage(c.image)}
                        </span>
                        {c.oom_killed && (
                          <span className="inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-full bg-rose-500/15 text-rose-600 font-medium">
                            <AlertTriangle className="w-3 h-3" />
                            OOMKilled
                          </span>
                        )}
                      </div>
                      {running && c.mem_usage_mb != null && (
                        <div className="font-mono text-[11px] text-[var(--text-muted)] mt-0.5">
                          CPU {(c.cpu_percent ?? 0).toFixed(1)}% · 内存{" "}
                          {c.mem_usage_mb.toFixed(0)} / {(c.mem_limit_mb ?? 0).toFixed(0)} MB
                        </div>
                      )}
                    </div>
                  </div>

                  {profileId && (
                    <div className="flex items-center gap-1.5 shrink-0">
                      <select
                        value={assigned}
                        onChange={(e) =>
                          onAssignGroup(
                            profileId,
                            c.name,
                            e.target.value === "" ? null : e.target.value
                          )
                        }
                        title="调整容器所属分组"
                        className="px-2 py-1 rounded-lg text-[11.5px] nordic-subtle border border-[var(--border)] text-[var(--text-secondary)] outline-none cursor-pointer"
                      >
                        <option value="">自动分组</option>
                        {allGroupNames.map((g) => (
                          <option key={g} value={g}>
                            {g}
                          </option>
                        ))}
                      </select>

                      {running ? (
                        <>
                          <button
                            onClick={() => onDockerAction(profileId, c.name, "stop")}
                            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                          >
                            <Square className="w-3 h-3" />
                            停止
                          </button>
                          <button
                            onClick={() => onDockerAction(profileId, c.name, "restart")}
                            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
                          >
                            <RotateCw className="w-3 h-3" />
                            重启
                          </button>
                        </>
                      ) : (
                        <button
                          onClick={() => onDockerAction(profileId, c.name, "start")}
                          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-emerald-600 hover:bg-emerald-500/10 transition cursor-pointer font-medium"
                        >
                          <Play className="w-3 h-3" />
                          启动
                        </button>
                      )}
                      <button
                        onClick={() => onViewLogs(profileId, c.name)}
                        className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
                      >
                        <FileText className="w-3 h-3" />
                        日志
                      </button>
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      )}
    </div>
  );
};

export const DockerView: React.FC<DockerViewProps> = ({
  profileId,
  containers,
  customGroups,
  groupOverrides,
  dockerDisk,
  onQueryDisk,
  onPruneSafe,
  onDockerAction,
  onViewLogs,
  onCreateGroup,
  onDeleteGroup,
  onAssignGroup,
}) => {
  const [confirmPrune, setConfirmPrune] = useState(false);
  const [newGroupOpen, setNewGroupOpen] = useState(false);
  const [newGroupName, setNewGroupName] = useState("");
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [activeGroupId, setActiveGroupId] = useState<string | null>(null);

  const storageKey = `dtm_docker_group_order_${profileId ?? "default"}`;
  const [groupOrder, setGroupOrder] = useState<string[]>(() => {
    try {
      const raw = localStorage.getItem(storageKey);
      return raw ? JSON.parse(raw) : [];
    } catch {
      return [];
    }
  });

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } })
  );

  const customGroupSet = useMemo(() => new Set(customGroups), [customGroups]);

  const groups = useMemo(() => {
    const map = new Map<string, ContainerInfo[]>();
    for (const g of customGroups) {
      map.set(g, []);
    }
    for (const c of containers) {
      const manual = groupOverrides[c.name];
      const key = manual || c.project?.trim() || "独立容器";
      const list = map.get(key) ?? [];
      list.push(c);
      map.set(key, list);
    }
    const orderIdx = new Map(groupOrder.map((g, i) => [g, i]));
    return Array.from(map.entries()).sort((a, b) => {
      const ia = orderIdx.get(a[0]);
      const ib = orderIdx.get(b[0]);
      if (ia !== undefined && ib !== undefined) return ia - ib;
      if (ia !== undefined) return -1;
      if (ib !== undefined) return 1;
      const ra = a[1].filter((c) => c.state === "running").length;
      const rb = b[1].filter((c) => c.state === "running").length;
      if (ra !== rb) return rb - ra;
      return a[0].localeCompare(b[0]);
    });
  }, [containers, customGroups, groupOverrides, groupOrder]);

  const allGroupNames = useMemo(() => groups.map(([g]) => g), [groups]);
  const activeGroupEntry = useMemo(
    () => (activeGroupId ? groups.find(([g]) => g === activeGroupId) ?? null : null),
    [activeGroupId, groups]
  );

  const toggleGroup = (g: string) =>
    setCollapsed((prev) => ({ ...prev, [g]: !prev[g] }));

  const handleDragStart = (event: DragStartEvent) => {
    setActiveGroupId(String(event.active.id));
  };

  const handleDragEnd = (event: DragEndEvent) => {
    const { active, over } = event;
    setActiveGroupId(null);
    if (!over || active.id === over.id) return;
    const oldIdx = allGroupNames.indexOf(String(active.id));
    const newIdx = allGroupNames.indexOf(String(over.id));
    if (oldIdx < 0 || newIdx < 0) return;
    const next = arrayMove(allGroupNames, oldIdx, newIdx);
    setGroupOrder(next);
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
    } catch {
      // Ignore storage quota errors
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <h1 className="text-[19px] font-semibold tracking-tight">容器与磁盘</h1>
          <span className="font-mono text-[11.5px] px-2 py-0.5 rounded-full nordic-subtle text-[var(--text-muted)]">
            {groups.length} 组 · {containers.length} 容器
          </span>
        </div>
        {profileId && (
          <div className="flex items-center gap-2">
            <button
              onClick={() => {
                setNewGroupName("");
                setNewGroupOpen(true);
              }}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <FolderPlus className="w-3.5 h-3.5 text-[var(--accent)]" />
              新建分组
            </button>
            <button
              onClick={() => onQueryDisk(profileId)}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <HardDrive className="w-3.5 h-3.5" />
              检查磁盘
            </button>
            <button
              onClick={() => setConfirmPrune(true)}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium text-amber-600 hover:bg-amber-500/10 transition cursor-pointer"
            >
              <Sparkles className="w-3.5 h-3.5" />
              安全清理
            </button>
          </div>
        )}
      </div>

      {dockerDisk && (
        <div className="grid grid-cols-3 gap-4">
          <SpotlightCard className="p-4" spotlightColor="rgba(79, 108, 245, 0.11)" hoverLift>
            <div className="text-[12px] text-[var(--text-secondary)] font-medium">镜像占用</div>
            <div className="text-[20px] font-semibold mt-1 font-mono">
              {dockerDisk.images_size}
            </div>
            <div className="text-[11.5px] text-amber-600 mt-1">
              可回收：{dockerDisk.images_reclaimable}
            </div>
          </SpotlightCard>
          <SpotlightCard className="p-4" spotlightColor="rgba(245, 158, 11, 0.11)" hoverLift>
            <div className="text-[12px] text-[var(--text-secondary)] font-medium">构建缓存</div>
            <div className="text-[20px] font-semibold mt-1 font-mono">
              {dockerDisk.build_cache_size}
            </div>
            <div className="text-[11.5px] text-amber-600 mt-1">
              可回收：{dockerDisk.build_cache_reclaimable}
            </div>
          </SpotlightCard>
          <SpotlightCard className="p-4" spotlightColor="rgba(16, 185, 129, 0.11)" hoverLift>
            <div className="text-[12px] text-[var(--text-secondary)] font-medium">容器读写层</div>
            <div className="text-[20px] font-semibold mt-1 font-mono">
              {dockerDisk.containers_size}
            </div>
            <div className="text-[11.5px] text-emerald-600 mt-1">
              Volumes 受保护
            </div>
          </SpotlightCard>
        </div>
      )}

      {groups.length === 0 ? (
        <div className="nordic-card rounded-2xl p-10 text-center text-[13px] text-[var(--text-muted)]">
          暂无容器数据
        </div>
      ) : (
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragStart={handleDragStart}
          onDragEnd={handleDragEnd}
        >
          <SortableContext items={allGroupNames} strategy={verticalListSortingStrategy}>
            <div className="space-y-3.5">
              {groups.map(([groupName, items]) => (
                <SortableDockerGroup
                  key={groupName}
                  groupName={groupName}
                  items={items}
                  isCollapsed={!!collapsed[groupName]}
                  profileId={profileId}
                  isCustomGroup={customGroupSet.has(groupName)}
                  allGroupNames={allGroupNames}
                  groupOverrides={groupOverrides}
                  onToggle={() => toggleGroup(groupName)}
                  onDockerAction={onDockerAction}
                  onViewLogs={onViewLogs}
                  onDeleteGroup={onDeleteGroup}
                  onAssignGroup={onAssignGroup}
                />
              ))}
            </div>
          </SortableContext>

          <DragOverlay
            dropAnimation={{
              sideEffects: defaultDropAnimationSideEffects({
                styles: { active: { opacity: "0.35" } },
              }),
            }}
          >
            {activeGroupEntry ? (
              <div className="rounded-2xl bg-white dark:bg-[#1a1f2b] border border-[var(--accent)]/50 shadow-2xl px-4 py-3 flex items-center justify-between scale-[1.01]">
                <div className="flex items-center gap-2 text-[13px] font-semibold">
                  <GripVertical className="w-3.5 h-3.5 text-[var(--accent)]" />
                  <FolderGit2 className="w-4 h-4 text-[var(--accent)]" />
                  <span>{activeGroupEntry[0]}</span>
                  <span className="font-mono text-[11px] font-medium px-2 py-0.5 rounded-full bg-[var(--subtle)] text-[var(--text-secondary)]">
                    {activeGroupEntry[1].filter((c) => c.state === "running").length}/
                    {activeGroupEntry[1].length} 运行中
                  </span>
                </div>
                <span className="text-[11px] text-[var(--text-muted)]">松手放置分组</span>
              </div>
            ) : null}
          </DragOverlay>
        </DndContext>
      )}

      {/* Create Custom Group Modal */}
      <Modal
        open={newGroupOpen}
        onClose={() => setNewGroupOpen(false)}
        title="新建容器分组"
        widthClass="max-w-[400px]"
      >
        <div className="space-y-4 text-[13px]">
          <input
            autoFocus
            value={newGroupName}
            onChange={(e) => setNewGroupName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && profileId && newGroupName.trim()) {
                onCreateGroup(profileId, newGroupName.trim());
                setNewGroupOpen(false);
              }
            }}
            placeholder="输入项目或分组名（如：记忆熊核心 / 监控组件）"
            className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
          />
          <div className="flex justify-end gap-2">
            <button
              onClick={() => setNewGroupOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle text-[12.5px] cursor-pointer"
            >
              取消
            </button>
            <button
              disabled={!newGroupName.trim()}
              onClick={() => {
                if (profileId && newGroupName.trim()) {
                  onCreateGroup(profileId, newGroupName.trim());
                  setNewGroupOpen(false);
                }
              }}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] text-[12.5px] font-medium disabled:opacity-45 cursor-pointer"
            >
              创建分组
            </button>
          </div>
        </div>
      </Modal>

      <Modal
        open={confirmPrune}
        onClose={() => setConfirmPrune(false)}
        title="确认安全清理 Docker 缓存"
        widthClass="max-w-[430px]"
      >
        <p className="text-[13px] text-[var(--text-secondary)] leading-relaxed">
          将清理悬空镜像与构建缓存，绝不会触碰任何数据卷（Volumes）或运行中容器。
        </p>
        <div className="flex justify-end gap-2 mt-5">
          <button
            onClick={() => setConfirmPrune(false)}
            className="px-3.5 py-1.5 rounded-lg nordic-subtle text-[12.5px] cursor-pointer"
          >
            取消
          </button>
          <button
            onClick={() => {
              if (profileId) onPruneSafe(profileId);
              setConfirmPrune(false);
            }}
            className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] text-[12.5px] font-medium cursor-pointer"
          >
            确认清理
          </button>
        </div>
      </Modal>
    </div>
  );
};
