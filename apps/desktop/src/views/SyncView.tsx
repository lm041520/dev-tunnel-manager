import React, { useEffect, useMemo, useState } from "react";
import { motion } from "motion/react";
import NumberFlow from "@number-flow/react";
import {
  ArrowDown,
  ArrowUp,
  Archive,
  SlidersHorizontal,
  StopCircle,
  RotateCcw,
  RefreshCw,
  Package,
  Cloud,
  Laptop,
  ArrowRight,
  ArrowLeft,
  ShieldCheck,
  BookmarkCheck,
  Plus,
  Trash2,
  Database,
  Pencil,
  X,
  Zap,
} from "lucide-react";
import type {
  CloudCheckpointInfo,
  CloudCheckpointProgress,
  ContainerInfo,
  LocalSnapshotStats,
  ServerProfile,
  SyncDirection,
  SyncProgress,
} from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";
import { formatBytes, formatTime } from "../lib/format";
import { useI18n } from "../lib/i18n";

interface SyncViewProps {
  profile?: ServerProfile;
  containers: ContainerInfo[];
  progress?: SyncProgress | null;
  snapshotStats: LocalSnapshotStats;
  cloudCheckpoints: CloudCheckpointInfo[];
  cloudProgress?: CloudCheckpointProgress | null;
  onStartSync: (
    profileId: string,
    direction: SyncDirection,
    pg: boolean,
    neo4j: boolean,
    redis: boolean
  ) => void;
  onCancelSync: () => void;
  onRollback: (profileId: string, snapshotId: string) => void;
  onRenameSnapshot: (snapshotId: string, label: string) => void;
  onDeleteSnapshot: (snapshotId: string) => void;
  onSaveSyncConfig: (profile: ServerProfile) => void;
  onRefresh: () => void;
  onListCheckpoints: (profileId: string) => void;
  onCreateCheckpoint: (
    profileId: string,
    name: string,
    note: string,
    includePg: boolean,
    includeNeo4j: boolean
  ) => void;
  onRestoreCheckpoint: (profileId: string, checkpointId: string) => void;
  onDeleteCheckpoint: (profileId: string, checkpointId: string) => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export const SyncView: React.FC<SyncViewProps> = ({
  profile,
  containers,
  progress,
  snapshotStats,
  cloudCheckpoints,
  cloudProgress,
  onStartSync,
  onCancelSync,
  onRollback,
  onRenameSnapshot,
  onDeleteSnapshot,
  onSaveSyncConfig,
  onRefresh,
  onListCheckpoints,
  onCreateCheckpoint,
  onRestoreCheckpoint,
  onDeleteCheckpoint,
  onToast,
}) => {
  const { t } = useI18n();
  const [subTab, setSubTab] = useState<"sync" | "checkpoints">("sync");
  const [direction, setDirection] = useState<SyncDirection>("pull");
  const [pg, setPg] = useState(true);
  const [neo4j, setNeo4j] = useState(false);
  const [redis, setRedis] = useState(false);

  // Cloud checkpoint state
  const [ckptModalOpen, setCkptModalOpen] = useState(false);
  const [ckptName, setCkptName] = useState("");
  const [ckptNote, setCkptNote] = useState("");
  const [ckptPg, setCkptPg] = useState(true);
  const [ckptNeo4j, setCkptNeo4j] = useState(true);
  const [restoreCkpt, setRestoreCkpt] = useState<CloudCheckpointInfo | null>(null);

  const [confirmSync, setConfirmSync] = useState(false);
  const [rollbackId, setRollbackId] = useState<string | null>(null);
  const [renameSnap, setRenameSnap] = useState<{ id: string; label: string } | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [dismissedSyncAt, setDismissedSyncAt] = useState<string | null>(null);
  const [dismissedCkptAt, setDismissedCkptAt] = useState<string | null>(null);

  const profileSnapshots = profile
    ? snapshotStats.items.filter((s) => s.profile_id === profile.id)
    : snapshotStats.items;
  const profileSnapshotsBytes = profileSnapshots.reduce((sum, s) => sum + s.size_bytes, 0);
  const [localPg, setLocalPg] = useState("");
  const [remotePg, setRemotePg] = useState("");
  const [localNeo, setLocalNeo] = useState("");
  const [remoteNeo, setRemoteNeo] = useState("");
  const [dailyBackup, setDailyBackup] = useState(false);

  const isRunning = progress?.is_running ?? false;
  const isCkptRunning = cloudProgress?.is_running ?? false;

  const pgContainerOptions = useMemo(() => {
    const score = (c: ContainerInfo) => {
      const hay = `${c.name} ${c.image}`.toLowerCase();
      const isPg = hay.includes("postgres") || hay.includes("pg");
      const isUp = c.state === "running";
      return (isPg ? 2 : 0) + (isUp ? 1 : 0);
    };
    return [...containers].sort((a, b) => score(b) - score(a) || a.name.localeCompare(b.name));
  }, [containers]);

  const neoContainerOptions = useMemo(() => {
    const score = (c: ContainerInfo) => {
      const hay = `${c.name} ${c.image}`.toLowerCase();
      const isNeo = hay.includes("neo4j");
      const isUp = c.state === "running";
      return (isNeo ? 2 : 0) + (isUp ? 1 : 0);
    };
    return [...containers].sort((a, b) => score(b) - score(a) || a.name.localeCompare(b.name));
  }, [containers]);

  const autoMatchRunningContainers = () => {
    const runPg = containers.find(
      (c) =>
        c.state === "running" &&
        (`${c.name} ${c.image}`.toLowerCase().includes("postgres") ||
          `${c.name} ${c.image}`.toLowerCase().includes("pg"))
    );
    const runNeo = containers.find(
      (c) =>
        c.state === "running" && `${c.name} ${c.image}`.toLowerCase().includes("neo4j")
    );
    if (runPg) setRemotePg(runPg.name);
    if (runNeo) setRemoteNeo(runNeo.name);
    if (!runPg && !runNeo) {
      onToast(t("未检测到正在运行的远端 PG 或 Neo4j 容器", "No running remote PG/Neo4j container found"), true);
    } else {
      onToast(
        t(
          `已匹配运行中容器：${[runPg?.name, runNeo?.name].filter(Boolean).join(" / ")}`,
          `Matched running: ${[runPg?.name, runNeo?.name].filter(Boolean).join(" / ")}`
        )
      );
    }
  };

  useEffect(() => {
    if (profile?.id && subTab === "checkpoints") {
      onListCheckpoints(profile.id);
    }
  }, [profile?.id, subTab]);

  const openSettings = () => {
    if (!profile) return;
    setLocalPg(profile.sync.local_pg_container);
    setRemotePg(profile.sync.remote_pg_container);
    setLocalNeo(profile.sync.local_neo4j_container);
    setRemoteNeo(profile.sync.remote_neo4j_container);
    setDailyBackup(profile.sync.daily_readonly_backup);
    setSettingsOpen(true);
  };

  return (
    <div className="space-y-5">
      {/* Header with Clean Underline Sub-Tabs */}
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[var(--border)] pb-2.5">
        <div className="flex items-center gap-6">
          <h1 className="text-[19px] font-semibold tracking-tight">
            {t("数据同步", "Data Sync")}
          </h1>
          <div className="flex items-center gap-1">
            {(
              [
                ["sync", t("本地 / 云端同步", "Local ↔ Cloud"), ArrowDown],
                ["checkpoints", t("云端实验快照", "Cloud Checkpoints"), BookmarkCheck],
              ] as const
            ).map(([id, label, Icon]) => {
              const active = subTab === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => setSubTab(id)}
                  className={`relative inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium transition cursor-pointer ${
                    active
                      ? "text-[var(--accent)]"
                      : "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)]"
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  <span>{label}</span>
                  {active && (
                    <motion.span
                      layoutId="sync-tab-underline"
                      transition={{ type: "spring", stiffness: 420, damping: 34 }}
                      className="absolute left-2 right-2 -bottom-[11px] h-[2px] rounded-full bg-[var(--accent)]"
                    />
                  )}
                </button>
              );
            })}
          </div>
        </div>
        {profile && (
          <div className="flex items-center gap-2">
            {subTab === "checkpoints" && (
              <button
                disabled={isCkptRunning}
                onClick={() => {
                  setCkptName("");
                  setCkptNote("");
                  setCkptModalOpen(true);
                }}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl text-[12.5px] font-medium bg-gradient-to-br from-[#4f6cf5] to-[#6366f1] text-white shadow-[0_4px_12px_rgba(99,102,241,0.25)] hover:opacity-95 disabled:opacity-50 transition cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                {t("新建实验快照", "New Checkpoint")}
              </button>
            )}
            <button
              onClick={openSettings}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-[12px] font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              {t("容器映射", "Mapping")}
            </button>
          </div>
        )}
      </div>

      {/* Sub-tab 1: Cloud Server-Side Experiment Checkpoints */}
      {subTab === "checkpoints" && (
        <div className="space-y-4">
          {cloudProgress &&
            (cloudProgress.is_running || dismissedCkptAt !== cloudProgress.updated_at) && (
            <SpotlightCard className="p-4">
              <div className="space-y-2.5">
                <div className="flex items-center justify-between gap-2 text-[12.5px]">
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className={`px-2 py-0.5 rounded-full text-[11px] font-medium shrink-0 whitespace-nowrap ${
                        cloudProgress.message.includes("失败")
                          ? "bg-rose-500/15 text-rose-600"
                          : !cloudProgress.is_running
                            ? "bg-emerald-500/15 text-emerald-600"
                            : "bg-[var(--accent)]/15 text-[var(--accent)]"
                      }`}
                    >
                      {cloudProgress.message.includes("失败")
                        ? t("失败", "Failed")
                        : !cloudProgress.is_running
                          ? t("已完成", "Done")
                          : cloudProgress.action === "restore"
                            ? t("回滚中", "Restoring")
                            : t("快照中", "Saving")}
                    </span>
                    <span className="font-semibold tabular-nums shrink-0">
                      {Math.round(cloudProgress.percent)}%
                    </span>
                    <span className="text-[var(--text-secondary)] truncate">
                      {cloudProgress.message}
                    </span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <span className="font-mono text-[11px] text-[var(--text-muted)]">
                      {formatTime(cloudProgress.updated_at)}
                    </span>
                    {!cloudProgress.is_running && (
                      <button
                        type="button"
                        onClick={() => setDismissedCkptAt(cloudProgress.updated_at)}
                        className="p-0.5 rounded-md text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1.5 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
                  <motion.div
                    className="h-full rounded-full bg-gradient-to-r from-[#4f6cf5] to-emerald-500"
                    animate={{ width: `${Math.min(100, Math.max(0, cloudProgress.percent))}%` }}
                    transition={{ type: "spring", stiffness: 200, damping: 28 }}
                  />
                </div>
              </div>
            </SpotlightCard>
          )}

          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[12px] text-[var(--text-muted)]">
              <Database className="w-3.5 h-3.5 text-[var(--accent)]" />
              <span>
                {t(
                  "直接存储于云端本机磁盘，不走公网下载，实验前打点、失败后秒级回滚",
                  "Stored directly on the remote server disk — zero bandwidth transfer, instant rollback"
                )}
              </span>
            </div>
            {profile && (
              <button
                onClick={() => onListCheckpoints(profile.id)}
                className="inline-flex items-center gap-1 text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                {t("刷新", "Refresh")}
              </button>
            )}
          </div>

          <div className="nordic-card rounded-2xl overflow-hidden divide-y divide-[var(--border)]">
            {cloudCheckpoints.length === 0 ? (
              <div className="p-10 text-center space-y-2.5">
                <BookmarkCheck className="w-8 h-8 mx-auto text-[var(--text-muted)]" />
                <div className="text-[13.5px] font-medium">
                  {t("暂无云端实验快照", "No cloud checkpoints yet")}
                </div>
                <div className="text-[12px] text-[var(--text-muted)]">
                  {t(
                    "点击右上角「新建实验快照」，可在跑算法/迁移/写入实验前一键保存 PG 与 Neo4j 状态。",
                    'Click "New Checkpoint" to snapshot PostgreSQL & Neo4j before running experiments.'
                  )}
                </div>
              </div>
            ) : (
              cloudCheckpoints.map((ckpt) => {
                const dbCount = (ckpt.pg_container ? 1 : 0) + (ckpt.neo4j_container ? 1 : 0);
                return (
                  <div
                    key={ckpt.id}
                    className="group px-4 py-3.5 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60 transition"
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <div className="w-9 h-9 rounded-xl bg-indigo-500/10 text-indigo-600 dark:text-indigo-400 flex items-center justify-center shrink-0">
                        <BookmarkCheck className="w-4 h-4" />
                      </div>
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex items-center gap-1.5 flex-wrap">
                          <span className="text-[13.5px] font-semibold text-[var(--text-primary)] truncate">
                            {ckpt.name}
                          </span>
                          {ckpt.pg_container && (
                            <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded-md bg-blue-500/10 text-blue-600 dark:text-blue-400">
                              PG{dbCount > 1 ? ` ${formatBytes(ckpt.pg_size_bytes)}` : ""}
                            </span>
                          )}
                          {ckpt.neo4j_container && (
                            <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded-md bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
                              Neo4j{dbCount > 1 ? ` ${formatBytes(ckpt.neo4j_size_bytes)}` : ""}
                            </span>
                          )}
                        </div>
                        <div
                          title={ckpt.id}
                          className="text-[11.5px] text-[var(--text-muted)] flex items-center gap-1.5 flex-wrap"
                        >
                          <span className="tabular-nums">
                            {new Date(ckpt.created_at).toLocaleString("zh-CN", {
                              month: "2-digit",
                              day: "2-digit",
                              hour: "2-digit",
                              minute: "2-digit",
                            })}
                          </span>
                          <span>·</span>
                          <span className="font-mono">{formatBytes(ckpt.total_bytes)}</span>
                          {ckpt.note && (
                            <>
                              <span>·</span>
                              <span className="text-[var(--text-secondary)] truncate max-w-[260px]">
                                {ckpt.note}
                              </span>
                            </>
                          )}
                        </div>
                      </div>
                    </div>
                    {profile && (
                      <div className="flex items-center gap-1.5 shrink-0">
                        <button
                          disabled={isCkptRunning}
                          onClick={() => setRestoreCkpt(ckpt)}
                          className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[12px] font-medium bg-amber-500/10 text-amber-600 dark:text-amber-400 hover:bg-amber-500/18 border border-amber-500/20 disabled:opacity-50 transition cursor-pointer"
                        >
                          <RotateCcw className="w-3.5 h-3.5" />
                          {t("回滚", "Restore")}
                        </button>
                        <button
                          disabled={isCkptRunning}
                          onClick={() => onDeleteCheckpoint(profile.id, ckpt.id)}
                          title={t("删除快照释放云端磁盘", "Delete checkpoint")}
                          className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}

      {/* Sub-tab 2: Local <-> Cloud Git-style Sync */}
      {subTab === "sync" && (
        <div className="space-y-5">
      {profile && (
        <SpotlightCard
          className="p-5"
          spotlightColor={
            direction === "push"
              ? "rgba(225, 29, 72, 0.10)"
              : direction === "backup_only"
                ? "rgba(16, 185, 129, 0.10)"
                : "rgba(79, 108, 245, 0.11)"
          }
        >
          <div className="space-y-4">
          {/* Row 1: Soft Direction Selector + Compact DB Scope Toggles */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="inline-flex items-center gap-1 p-1 rounded-xl bg-[var(--subtle)] border border-[var(--border)]">
              {(
                [
                  {
                    value: "pull" as SyncDirection,
                    label: t("Pull 拉取到本地", "Pull to Local"),
                    icon: ArrowDown,
                    activeCls:
                      "bg-white dark:bg-[#1e2433] text-[var(--accent)] shadow-xs",
                  },
                  {
                    value: "push" as SyncDirection,
                    label: t("Push 推送到云端", "Push to Cloud"),
                    icon: ArrowUp,
                    activeCls:
                      "bg-white dark:bg-[#1e2433] text-rose-600 dark:text-rose-400 shadow-xs",
                  },
                  {
                    value: "backup_only" as SyncDirection,
                    label: t("仅只读备份", "Backup Only"),
                    icon: Archive,
                    activeCls:
                      "bg-white dark:bg-[#1e2433] text-emerald-600 dark:text-emerald-400 shadow-xs",
                  },
                ]
              ).map((opt) => {
                const Icon = opt.icon;
                const active = direction === opt.value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => setDirection(opt.value)}
                    className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12px] font-medium transition cursor-pointer ${
                      active
                        ? opt.activeCls
                        : "text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <Icon className="w-3.5 h-3.5" />
                    <span>{opt.label}</span>
                  </button>
                );
              })}
            </div>

            <div className="flex items-center gap-1.5">
              {(
                [
                  ["PostgreSQL", pg, setPg],
                  ["Neo4j", neo4j, setNeo4j],
                  ["Redis", redis, setRedis],
                ] as const
              ).map(([label, active, setter]) => (
                <button
                  key={label}
                  type="button"
                  onClick={() => setter(!active)}
                  className={`px-2.5 py-1 rounded-lg text-[12px] font-medium transition cursor-pointer border ${
                    active
                      ? "bg-[var(--accent)]/10 text-[var(--accent)] border-[var(--accent)]/30"
                      : "bg-transparent text-[var(--text-muted)] border-[var(--border)] hover:text-[var(--text-primary)] hover:border-[var(--border-strong)]"
                  }`}
                >
                  {active ? "✓ " : ""}
                  {label}
                </button>
              ))}
            </div>
          </div>

          {/* Row 2: De-boxed Clean Cloud <-> Local Mapping Preview */}
          <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-4">
            {/* Cloud Node */}
            <div className="rounded-xl px-4 py-3 bg-[var(--subtle)]/70 border border-[var(--border)] flex items-center gap-3 min-w-0">
              <div className="w-9 h-9 rounded-xl bg-blue-500/12 text-blue-600 dark:text-blue-400 flex items-center justify-center shrink-0">
                <Cloud className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-muted)]">
                  {t("云端", "Cloud")} · {profile.name}
                </div>
                <div className="font-mono text-[12.5px] font-semibold truncate mt-0.5 text-[var(--text-primary)]">
                  {[
                    pg ? profile.sync.remote_pg_container : null,
                    neo4j ? profile.sync.remote_neo4j_container : null,
                    redis ? "redis" : null,
                  ]
                    .filter(Boolean)
                    .join(" · ") || t("未选择数据库", "No database selected")}
                </div>
              </div>
            </div>

            {/* Clean Directional Indicator */}
            <div className="flex flex-col items-center gap-1 px-1 min-w-[76px]">
              <div
                className={`w-8 h-8 rounded-full flex items-center justify-center border ${
                  direction === "push"
                    ? "bg-rose-500/10 text-rose-600 border-rose-500/20"
                    : direction === "backup_only"
                      ? "bg-emerald-500/10 text-emerald-600 border-emerald-500/20"
                      : "bg-[var(--accent)]/10 text-[var(--accent)] border-[var(--accent)]/20"
                }`}
              >
                {direction === "push" ? (
                  <ArrowLeft className="w-4 h-4" />
                ) : (
                  <ArrowRight className="w-4 h-4" />
                )}
              </div>
              {isRunning && (
                <div
                  className={`h-[2px] w-14 rounded-full ${
                    direction === "push" ? "sync-beam-reverse" : "sync-beam"
                  }`}
                />
              )}
            </div>

            {/* Local Node */}
            <div className="rounded-xl px-4 py-3 bg-[var(--subtle)]/70 border border-[var(--border)] flex items-center gap-3 min-w-0">
              <div className="w-9 h-9 rounded-xl bg-emerald-500/12 text-emerald-600 dark:text-emerald-400 flex items-center justify-center shrink-0">
                {direction === "backup_only" ? (
                  <Archive className="w-4 h-4" />
                ) : (
                  <Laptop className="w-4 h-4" />
                )}
              </div>
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-muted)]">
                  {direction === "backup_only"
                    ? t("本地归档目录", "Local Archive")
                    : t("本地 Docker", "Local Docker")}
                </div>
                <div className="font-mono text-[12.5px] font-semibold truncate mt-0.5 text-[var(--text-primary)]">
                  {direction === "backup_only"
                    ? "snapshots/"
                    : [
                        pg ? profile.sync.local_pg_container : null,
                        neo4j ? profile.sync.local_neo4j_container : null,
                        redis ? "redis" : null,
                      ]
                        .filter(Boolean)
                        .join(" · ") || t("未选择数据库", "No database selected")}
                </div>
              </div>
            </div>
          </div>

          {/* Row 3: Clean Action Footer (Single Primary CTA on the Right) */}
          <div className="flex flex-wrap items-center justify-between gap-3 pt-4 border-t border-[var(--border)]/70">
            <span className="inline-flex items-center gap-1.5 text-[11.5px] text-[var(--text-muted)]">
              <ShieldCheck className="w-3.5 h-3.5 text-emerald-600 shrink-0" />
              {t(
                "独立 SSH 专用管道 · 覆盖前自动保留本地快照 · 异常自动清理",
                "Isolated SSH stream · Auto pre-overwrite snapshot · Guaranteed cleanup"
              )}
            </span>

            {isRunning ? (
              <button
                onClick={onCancelSync}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium bg-rose-600 text-white hover:bg-rose-700 transition cursor-pointer shadow-sm"
              >
                <StopCircle className="w-4 h-4" />
                {t("取消同步并善后", "Cancel & Cleanup")}
              </button>
            ) : (
              <button
                onClick={() => {
                  if (!pg && !neo4j && !redis) {
                    onToast(t("请至少选择一个数据库", "Select at least one database"), true);
                    return;
                  }
                  if (direction === "backup_only") {
                    onStartSync(profile.id, direction, pg, neo4j, redis);
                  } else {
                    setConfirmSync(true);
                  }
                }}
                className={`inline-flex items-center gap-1.5 px-5 py-2 rounded-xl text-[12.5px] font-medium text-white transition cursor-pointer ${
                  direction === "push"
                    ? "bg-rose-600 hover:bg-rose-700 shadow-[0_4px_14px_rgba(225,29,72,0.28)]"
                    : "bg-gradient-to-br from-[#4f6cf5] to-[#6366f1] hover:opacity-95 shadow-[0_4px_14px_rgba(99,102,241,0.28)]"
                }`}
              >
                {direction === "pull"
                  ? t("开始 Pull 拉取", "Start Pull")
                  : direction === "push"
                    ? t("开始 Push 推送", "Start Push")
                    : t("立即只读备份", "Start Backup")}
              </button>
            )}
          </div>
          </div>
        </SpotlightCard>
      )}

      {progress && (progress.is_running || dismissedSyncAt !== progress.updated_at) && (() => {
        const stageLower = progress.stage.toLowerCase();
        const isDone = !progress.is_running && (stageLower === "completed" || stageLower === "done");
        const isFail = !progress.is_running && (stageLower === "failed" || stageLower === "error" || stageLower === "cancelled");
        const stageLabel = isDone
          ? t("已完成", "Done")
          : isFail
            ? stageLower === "cancelled"
              ? t("已取消", "Cancelled")
              : t("失败", "Failed")
            : t("同步中", "Syncing");
        return (
          <SpotlightCard className="p-4">
            <div className="space-y-2.5">
              <div className="flex items-center justify-between gap-2 text-[12.5px]">
                <div className="flex items-center gap-2 min-w-0">
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] font-medium shrink-0 ${
                      isFail
                        ? "bg-rose-500/15 text-rose-600"
                        : isDone
                          ? "bg-emerald-500/15 text-emerald-600"
                          : "bg-[var(--accent)]/15 text-[var(--accent)]"
                    }`}
                  >
                    {stageLabel}
                  </span>
                  <span className="font-semibold tabular-nums shrink-0">
                    <NumberFlow value={Math.round(progress.percent * 100)} suffix="%" />
                  </span>
                  <span className="text-[var(--text-secondary)] truncate">
                    {progress.message.replace("BackupOnly", t("只读备份", "Backup"))}
                  </span>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <span className="font-mono text-[11px] text-[var(--text-muted)]">
                    {formatTime(progress.updated_at)}
                  </span>
                  {!progress.is_running && (
                    <button
                      type="button"
                      onClick={() => setDismissedSyncAt(progress.updated_at)}
                      className="p-0.5 rounded-md text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
                    >
                      <X className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
              <div className="h-1.5 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
                <motion.div
                  className="h-full rounded-full bg-gradient-to-r from-[#4f6cf5] to-emerald-500"
                  animate={{ width: `${Math.min(100, Math.max(0, progress.percent * 100))}%` }}
                  transition={{ type: "spring", stiffness: 200, damping: 28 }}
                />
              </div>
            </div>
          </SpotlightCard>
        );
      })()}

      {/* Local Snapshots */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <h2 className="text-[14px] font-semibold">
              {t("本地自动快照与回滚", "Local Snapshots & Rollback")}
            </h2>
            <span className="font-mono text-[11px] px-2 py-0.5 rounded-md bg-[var(--subtle)] text-[var(--text-muted)]">
              {profileSnapshots.length}/{snapshotStats.max_retained} {t("份", "saved")} ·{" "}
              {formatBytes(profileSnapshotsBytes)}
            </span>
          </div>
          <button
            onClick={onRefresh}
            className="inline-flex items-center gap-1 text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            {t("刷新", "Refresh")}
          </button>
        </div>

        <div className="nordic-card rounded-2xl overflow-hidden divide-y divide-[var(--border)]">
          {profileSnapshots.length === 0 ? (
            <div className="p-8 text-center text-[12.5px] text-[var(--text-muted)]">
              {t(
                "当前服务器暂无本地快照。执行 Pull 或只读备份时会自动保留最近 5 份可回滚快照。",
                "No local snapshots for this server yet. Pull or Backup Only automatically saves up to 5 rolling snapshots."
              )}
            </div>
          ) : (
            profileSnapshots.map((snap) => {
              const dt = new Date(snap.created_at);
              const shortTime = dt.toLocaleString("zh-CN", {
                month: "2-digit",
                day: "2-digit",
                hour: "2-digit",
                minute: "2-digit",
              });
              const displayTitle =
                snap.label ||
                (snap.source
                  ? `${snap.source} · ${dt.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" })}`
                  : `${t("本地快照", "Local Snapshot")} · ${shortTime}`);
              return (
                <div
                  key={snap.id}
                  className="group px-4 py-3.5 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60 transition"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <div className="w-9 h-9 rounded-xl bg-emerald-500/10 text-emerald-600 dark:text-emerald-400 flex items-center justify-center shrink-0">
                      <Package className="w-4 h-4" />
                    </div>
                    <div className="min-w-0 space-y-0.5">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-[13.5px] font-semibold text-[var(--text-primary)] truncate">
                          {displayTitle}
                        </span>
                        {snap.databases.map((d) => (
                          <span
                            key={d}
                            className="font-mono text-[10.5px] px-1.5 py-0.5 rounded-md bg-blue-500/10 text-blue-600 dark:text-blue-400 uppercase"
                          >
                            {d === "postgres" ? "PG" : d}
                          </span>
                        ))}
                      </div>
                      <div
                        title={snap.id}
                        className="text-[11.5px] text-[var(--text-muted)] flex items-center gap-1.5"
                      >
                        <span className="tabular-nums">{shortTime}</span>
                        <span>·</span>
                        <span className="font-mono">{formatBytes(snap.size_bytes)}</span>
                        {snap.label && snap.source && (
                          <>
                            <span>·</span>
                            <span>{snap.source}</span>
                          </>
                        )}
                      </div>
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {profile && (
                      <button
                        onClick={() => setRollbackId(snap.id)}
                        className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[12px] font-medium bg-amber-500/10 text-amber-600 dark:text-amber-400 hover:bg-amber-500/18 border border-amber-500/20 transition cursor-pointer shrink-0"
                      >
                        <RotateCcw className="w-3.5 h-3.5" />
                        {t("回滚", "Restore")}
                      </button>
                    )}
                    <button
                      onClick={() =>
                        setRenameSnap({ id: snap.id, label: snap.label ?? "" })
                      }
                      title={t("重命名快照", "Rename snapshot")}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
                    >
                      <Pencil className="w-3.5 h-3.5" />
                    </button>
                    <button
                      onClick={() => onDeleteSnapshot(snap.id)}
                      title={t("删除本地快照", "Delete snapshot")}
                      className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>

      {/* Rename Local Snapshot Modal */}
      <Modal
        open={!!renameSnap}
        onClose={() => setRenameSnap(null)}
        title={t("重命名本地快照", "Rename Local Snapshot")}
        widthClass="max-w-[400px]"
      >
        {renameSnap && (
          <div className="space-y-3 text-[12.5px]">
            <input
              autoFocus
              value={renameSnap.label}
              onChange={(e) =>
                setRenameSnap({ ...renameSnap, label: e.target.value })
              }
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  onRenameSnapshot(renameSnap.id, renameSnap.label);
                  setRenameSnap(null);
                }
              }}
              placeholder={t("例如：迁移前本地原库 / 反思实验备份", "e.g., Pre-migration baseline")}
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setRenameSnap(null)}
                className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
              >
                {t("取消", "Cancel")}
              </button>
              <button
                onClick={() => {
                  onRenameSnapshot(renameSnap.id, renameSnap.label);
                  setRenameSnap(null);
                }}
                className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
              >
                {t("保存名称", "Save")}
              </button>
            </div>
          </div>
        )}
      </Modal>
        </div>
      )}

      {/* Create Cloud Checkpoint Modal */}
      <Modal
        open={ckptModalOpen}
        onClose={() => setCkptModalOpen(false)}
        title="新建云端实验快照"
        subtitle="在云端本机磁盘生成 PG / Neo4j 检查点（Neo4j 导出期间会短暂优雅停机并自动恢复）"
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">快照名称</label>
            <input
              value={ckptName}
              onChange={(e) => setCkptName(e.target.value)}
              placeholder="例如：before-dedup-v2 / 初始干净基线"
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
          </div>
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">备注说明（可选）</label>
            <input
              value={ckptNote}
              onChange={(e) => setCkptNote(e.target.value)}
              placeholder="记录本次实验目的或对应分支"
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
            />
          </div>
          <div className="space-y-2 pt-1">
            <label className="flex items-center justify-between px-3 py-2 rounded-lg nordic-subtle cursor-pointer">
              <div className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={ckptPg}
                  onChange={(e) => setCkptPg(e.target.checked)}
                />
                <span className="font-medium">PostgreSQL</span>
              </div>
              <span className="font-mono text-[11px] text-[var(--text-muted)]">
                {profile?.sync.remote_pg_container} / {profile?.db.pg_database}
              </span>
            </label>
            <label className="flex items-center justify-between px-3 py-2 rounded-lg nordic-subtle cursor-pointer">
              <div className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={ckptNeo4j}
                  onChange={(e) => setCkptNeo4j(e.target.checked)}
                />
                <span className="font-medium">Neo4j 图库</span>
              </div>
              <span className="font-mono text-[11px] text-[var(--text-muted)]">
                {profile?.sync.remote_neo4j_container} / {profile?.db.neo4j_database}
              </span>
            </label>
          </div>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setCkptModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              取消
            </button>
            <button
              disabled={!ckptName.trim() || (!ckptPg && !ckptNeo4j)}
              onClick={() => {
                if (!profile) return;
                onCreateCheckpoint(profile.id, ckptName.trim(), ckptNote.trim(), ckptPg, ckptNeo4j);
                setCkptModalOpen(false);
              }}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium disabled:opacity-50 cursor-pointer"
            >
              立即创建快照
            </button>
          </div>
        </div>
      </Modal>

      {/* Restore Cloud Checkpoint Confirm Modal */}
      <Modal
        open={!!restoreCkpt}
        onClose={() => setRestoreCkpt(null)}
        title="确认回滚云端实验快照"
        widthClass="max-w-[440px]"
      >
        <p className="text-[13px] text-[var(--text-secondary)] leading-relaxed">
          确认将云端数据库回滚到快照{" "}
          <span className="font-semibold text-[var(--text-primary)]">{restoreCkpt?.name}</span>？
          回滚会覆盖当前云端实验数据，并在完成后自动重新拉起容器。
        </p>
        <div className="flex justify-end gap-2 mt-5">
          <button
            onClick={() => setRestoreCkpt(null)}
            className="px-3.5 py-1.5 rounded-lg nordic-subtle text-[12.5px] cursor-pointer"
          >
            取消
          </button>
          <button
            onClick={() => {
              if (profile && restoreCkpt) {
                onRestoreCheckpoint(profile.id, restoreCkpt.id);
              }
              setRestoreCkpt(null);
            }}
            className="px-4 py-1.5 rounded-lg bg-amber-600 text-white text-[12.5px] font-medium cursor-pointer"
          >
            确认回滚云端
          </button>
        </div>
      </Modal>

      {/* L3 Sync Confirm Modal */}
      <Modal
        open={confirmSync}
        onClose={() => setConfirmSync(false)}
        title={direction === "push" ? "L3 高危确认 · 推送覆盖云端" : "L3 确认 · 拉取覆盖本地"}
        widthClass="max-w-[440px]"
      >
        <p className="text-[13px] text-[var(--text-secondary)] leading-relaxed">
          {direction === "push"
            ? "确认将本地容器数据推送并覆盖云端数据库？操作将写入 audit.jsonl 审计日志。"
            : "确认拉取云端数据覆盖本地容器？覆盖前会自动生成本地可回滚快照（滚动保留最近 5 份）。"}
        </p>
        <div className="flex justify-end gap-2 mt-5">
          <button
            onClick={() => setConfirmSync(false)}
            className="px-3.5 py-1.5 rounded-lg nordic-subtle text-[12.5px] cursor-pointer"
          >
            取消
          </button>
          <button
            onClick={() => {
              if (profile) onStartSync(profile.id, direction, pg, neo4j, redis);
              setConfirmSync(false);
            }}
            className={`px-4 py-1.5 rounded-lg text-[12.5px] font-medium text-white cursor-pointer ${
              direction === "push" ? "bg-rose-600" : "bg-[var(--primary-bg)] !text-[var(--primary-fg)]"
            }`}
          >
            确认执行
          </button>
        </div>
      </Modal>

      {/* L3 Rollback Confirm Modal */}
      <Modal
        open={!!rollbackId}
        onClose={() => setRollbackId(null)}
        title="L3 确认 · 回滚本地快照"
        widthClass="max-w-[420px]"
      >
        <p className="text-[13px] text-[var(--text-secondary)]">
          将使用快照 <span className="font-mono font-semibold">{rollbackId}</span> 恢复本地容器{" "}
          <span className="font-mono">{profile?.sync.local_pg_container}</span>。
        </p>
        <div className="flex justify-end gap-2 mt-5">
          <button
            onClick={() => setRollbackId(null)}
            className="px-3.5 py-1.5 rounded-lg nordic-subtle text-[12.5px] cursor-pointer"
          >
            取消
          </button>
          <button
            onClick={() => {
              if (profile && rollbackId) onRollback(profile.id, rollbackId);
              setRollbackId(null);
            }}
            className="px-4 py-1.5 rounded-lg bg-amber-600 text-white text-[12.5px] font-medium cursor-pointer"
          >
            确认回滚
          </button>
        </div>
      </Modal>

      {/* Container Mapping Modal */}
      <Modal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        title={t("同步容器映射配置", "Sync Container Mapping")}
      >
        <div className="space-y-3.5 text-[12.5px]">
          {containers.length > 0 && (
            <div className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-[var(--subtle)] border border-[var(--border)]">
              <span className="text-[11.5px] text-[var(--text-secondary)]">
                {t("切换不同环境库时，可一键匹配当前运行中的远端容器", "Quickly bind currently running remote DB containers")}
              </span>
              <button
                type="button"
                onClick={autoMatchRunningContainers}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 transition cursor-pointer shrink-0"
              >
                <Zap className="w-3 h-3" />
                {t("自动匹配运行中", "Auto-Match Running")}
              </button>
            </div>
          )}

          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("本地 PG 容器名", "Local PG Container")}
              </label>
              <input
                value={localPg}
                onChange={(e) => setLocalPg(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("云端 PG 容器名", "Remote PG Container")}
              </label>
              {pgContainerOptions.length > 0 ? (
                <select
                  value={remotePg}
                  onChange={(e) => setRemotePg(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-[var(--card-solid)] border border-[var(--border-strong)] font-mono text-[12px] outline-none focus:border-[var(--accent)] cursor-pointer"
                >
                  {remotePg && !pgContainerOptions.some((c) => c.name === remotePg) && (
                    <option value={remotePg}>{remotePg}</option>
                  )}
                  {pgContainerOptions.map((c) => (
                    <option key={c.id} value={c.name}>
                      {c.state === "running" ? "● " : "○ "}
                      {c.name}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  value={remotePg}
                  onChange={(e) => setRemotePg(e.target.value)}
                  className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
                />
              )}
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("本地 Neo4j 容器名", "Local Neo4j Container")}
              </label>
              <input
                value={localNeo}
                onChange={(e) => setLocalNeo(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("云端 Neo4j 容器名", "Remote Neo4j Container")}
              </label>
              {neoContainerOptions.length > 0 ? (
                <select
                  value={remoteNeo}
                  onChange={(e) => setRemoteNeo(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg bg-[var(--card-solid)] border border-[var(--border-strong)] font-mono text-[12px] outline-none focus:border-[var(--accent)] cursor-pointer"
                >
                  {remoteNeo && !neoContainerOptions.some((c) => c.name === remoteNeo) && (
                    <option value={remoteNeo}>{remoteNeo}</option>
                  )}
                  {neoContainerOptions.map((c) => (
                    <option key={c.id} value={c.name}>
                      {c.state === "running" ? "● " : "○ "}
                      {c.name}
                    </option>
                  ))}
                </select>
              ) : (
                <input
                  value={remoteNeo}
                  onChange={(e) => setRemoteNeo(e.target.value)}
                  className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
                />
              )}
            </div>
          </div>
          <label className="flex items-center gap-2 cursor-pointer pt-1">
            <input
              type="checkbox"
              checked={dailyBackup}
              onChange={(e) => setDailyBackup(e.target.checked)}
            />
            <span>{t("开启每日自动只读备份", "Enable daily automatic read-only backup")}</span>
          </label>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setSettingsOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              {t("取消", "Cancel")}
            </button>
            <button
              onClick={() => {
                if (!profile) return;
                onSaveSyncConfig({
                  ...profile,
                  sync: {
                    local_pg_container: localPg.trim(),
                    remote_pg_container: remotePg.trim(),
                    local_neo4j_container: localNeo.trim(),
                    remote_neo4j_container: remoteNeo.trim(),
                    daily_readonly_backup: dailyBackup,
                  },
                });
                setSettingsOpen(false);
              }}
              className="px-4 py-1.5 rounded-lg bg-gradient-to-br from-[#4f6cf5] to-[#6366f1] text-white font-medium cursor-pointer"
            >
              {t("保存配置", "Save")}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
