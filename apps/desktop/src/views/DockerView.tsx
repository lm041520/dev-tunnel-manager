import React, { useMemo, useState } from "react";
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
    return Array.from(map.entries()).sort((a, b) => a[0].localeCompare(b[0]));
  }, [containers, customGroups, groupOverrides]);

  const allGroupNames = useMemo(() => groups.map(([g]) => g), [groups]);

  const toggleGroup = (g: string) =>
    setCollapsed((prev) => ({ ...prev, [g]: !prev[g] }));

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
        <div className="space-y-3.5">
          {groups.map(([groupName, items]) => {
            const isCollapsed = !!collapsed[groupName];
            const runningCount = items.filter((c) => c.state === "running").length;

            return (
              <div
                key={groupName}
                className="liquid-glass rounded-2xl overflow-hidden"
              >
                {/* Project Group Header */}
                <div className="px-4 py-2.5 bg-[var(--subtle)] border-b border-[var(--border)] flex items-center justify-between gap-2">
                  <button
                    onClick={() => toggleGroup(groupName)}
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
                      {customGroupSet.has(groupName) && (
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
                              <div className="flex items-center gap-2 flex-wrap">
                                <span className="text-[13.5px] font-semibold">{c.name}</span>
                                <span
                                  className={`text-[11px] px-2 py-0.5 rounded-full font-medium ${
                                    running
                                      ? "bg-emerald-500/12 text-emerald-600"
                                      : "bg-[var(--subtle)] text-[var(--text-muted)]"
                                  }`}
                                >
                                  ● {running ? "运行中" : "已停止"}
                                </span>
                                <span className="font-mono text-[11px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
                                  {c.image}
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
                                    e.target.value ? e.target.value : null
                                  )
                                }
                                title="移动容器到指定分组"
                                className="px-2 py-1 rounded-lg nordic-subtle text-[11px] text-[var(--text-secondary)] outline-none cursor-pointer max-w-[110px]"
                              >
                                <option value="">自动分组</option>
                                {allGroupNames
                                  .filter((g) => g !== "独立容器")
                                  .map((g) => (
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
                                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--subtle)] transition cursor-pointer"
                                  >
                                    <RotateCw className="w-3 h-3" />
                                    重启
                                  </button>
                                </>
                              ) : (
                                <button
                                  onClick={() => onDockerAction(profileId, c.name, "start")}
                                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-emerald-600 hover:bg-emerald-500/10 transition cursor-pointer"
                                >
                                  <Play className="w-3 h-3" />
                                  启动
                                </button>
                              )}
                              <button
                                onClick={() => onViewLogs(profileId, c.name)}
                                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--subtle)] transition cursor-pointer"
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
          })}
        </div>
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
