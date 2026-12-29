import React, { useState } from "react";
import {
  HardDrive,
  Sparkles,
  Play,
  Square,
  RotateCw,
  FileText,
  Box,
  AlertTriangle,
} from "lucide-react";
import type { ContainerInfo, DockerDiskUsage, DockerOp } from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";

interface DockerViewProps {
  profileId?: string;
  containers: ContainerInfo[];
  dockerDisk?: DockerDiskUsage | null;
  onQueryDisk: (profileId: string) => void;
  onPruneSafe: (profileId: string) => void;
  onDockerAction: (profileId: string, name: string, op: DockerOp) => void;
  onViewLogs: (profileId: string, name: string) => void;
}

export const DockerView: React.FC<DockerViewProps> = ({
  profileId,
  containers,
  dockerDisk,
  onQueryDisk,
  onPruneSafe,
  onDockerAction,
  onViewLogs,
}) => {
  const [confirmPrune, setConfirmPrune] = useState(false);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-[19px] font-semibold tracking-tight">Docker 容器与磁盘看护</h1>
          <p className="text-[12.5px] text-[var(--text-secondary)] mt-0.5">
            仅在打开本页时按需采集容器级资源占用，关闭即停省算力
          </p>
        </div>
        {profileId && (
          <div className="flex items-center gap-2">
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
              安全清理绝不触碰 Volumes
            </div>
          </SpotlightCard>
        </div>
      )}

      <div className="nordic-card rounded-2xl overflow-hidden divide-y divide-[var(--border)]">
        {containers.length === 0 ? (
          <div className="p-10 text-center text-[13px] text-[var(--text-muted)]">
            暂无容器数据（请确认服务器 SSH 已连通且已安装 Docker）
          </div>
        ) : (
          containers.map((c) => {
            const running = c.state === "running";
            return (
              <div
                key={c.id}
                className="px-4 py-3 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60 transition"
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

      <Modal
        open={confirmPrune}
        onClose={() => setConfirmPrune(false)}
        title="确认安全清理 Docker 缓存"
        widthClass="max-w-[430px]"
      >
        <p className="text-[13px] text-[var(--text-secondary)] leading-relaxed">
          将执行{" "}
          <code className="font-mono text-[12px] px-1.5 py-0.5 rounded bg-[var(--subtle)]">
            docker image prune -f && docker builder prune -f
          </code>{" "}
          清理悬空镜像与构建缓存。
        </p>
        <p className="text-[12.5px] text-emerald-600 mt-2">
          安全保证：绝不会清理任何数据卷（Volumes）或运行中容器。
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
