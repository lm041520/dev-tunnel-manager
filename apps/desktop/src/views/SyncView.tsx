import React, { useEffect, useState } from "react";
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
} from "lucide-react";
import type {
  CloudCheckpointInfo,
  CloudCheckpointProgress,
  LocalSnapshotStats,
  ServerProfile,
  SyncDirection,
  SyncProgress,
} from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";
import { SpringSegmented } from "../components/SpringSegmented";
import { formatBytes, formatTime } from "../lib/format";
import { useI18n } from "../lib/i18n";

interface SyncViewProps {
  profile?: ServerProfile;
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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-[19px] font-semibold tracking-tight">
            {t("数据同步与实验快照", "Data Sync & Checkpoints")}
          </h1>
          <SpringSegmented
            id="sync-subtab"
            value={subTab}
            onChange={setSubTab}
            options={[
              {
                value: "sync",
                label: t("本地 / 云端同步", "Local ↔ Cloud Sync"),
                icon: <ArrowDown className="w-3.5 h-3.5" />,
              },
              {
                value: "checkpoints",
                label: t("云端实验快照", "Cloud Checkpoints"),
                icon: <BookmarkCheck className="w-3.5 h-3.5" />,
              },
            ]}
          />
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
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-50 transition cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                {t("新建实验快照", "New Checkpoint")}
              </button>
            )}
            <button
              onClick={openSettings}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              {t("容器映射配置", "Container Mapping")}
            </button>
          </div>
        )}
      </div>

      {/* Sub-tab 1: Cloud Server-Side Experiment Checkpoints */}
      {subTab === "checkpoints" && (
        <div className="space-y-4">
          {cloudProgress && (
            <SpotlightCard className="p-4 space-y-2">
              <div className="flex items-center justify-between text-[12.5px]">
                <div className="flex items-center gap-2">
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
                      ? "失败"
                      : !cloudProgress.is_running
                        ? "已完成"
                        : cloudProgress.action === "restore"
                          ? "回滚中"
                          : "快照中"}
                  </span>
                  <span className="font-semibold tabular-nums">
                    {Math.round(cloudProgress.percent)}%
                  </span>
                  <span className="text-[var(--text-secondary)]">{cloudProgress.message}</span>
                </div>
                <span className="font-mono text-[11px] text-[var(--text-muted)]">
                  {formatTime(cloudProgress.updated_at)}
                </span>
              </div>
              <div className="h-1.5 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
                <motion.div
                  className="h-full rounded-full bg-gradient-to-r from-[var(--accent)] to-emerald-500"
                  animate={{ width: `${Math.min(100, Math.max(0, cloudProgress.percent))}%` }}
                  transition={{ type: "spring", stiffness: 200, damping: 28 }}
                />
              </div>
            </SpotlightCard>
          )}

          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[12.5px] text-[var(--text-secondary)]">
              <Database className="w-3.5 h-3.5 text-[var(--accent)]" />
              <span>
                直接存储于云端本机磁盘，不走公网下载，实验前打点、失败后秒级回滚
              </span>
            </div>
            {profile && (
              <button
                onClick={() => onListCheckpoints(profile.id)}
                className="inline-flex items-center gap-1 text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                刷新列表
              </button>
            )}
          </div>

          <div className="nordic-card rounded-2xl overflow-hidden divide-y divide-[var(--border)]">
            {cloudCheckpoints.length === 0 ? (
              <div className="p-10 text-center space-y-2.5">
                <BookmarkCheck className="w-8 h-8 mx-auto text-[var(--text-muted)]" />
                <div className="text-[13.5px] font-medium">暂无云端实验快照</div>
                <div className="text-[12px] text-[var(--text-muted)]">
                  点击右上角「新建实验快照」，可在跑算法/迁移/写入实验前一键保存 PG 与 Neo4j 状态。
                </div>
              </div>
            ) : (
              cloudCheckpoints.map((ckpt) => (
                <div
                  key={ckpt.id}
                  className="px-4 py-3.5 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60 transition"
                >
                  <div className="min-w-0 space-y-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-[13.5px] font-semibold">{ckpt.name}</span>
                      {ckpt.pg_container && (
                        <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-blue-500/12 text-blue-600">
                          PG · {formatBytes(ckpt.pg_size_bytes)}
                        </span>
                      )}
                      {ckpt.neo4j_container && (
                        <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-emerald-500/12 text-emerald-600">
                          Neo4j · {formatBytes(ckpt.neo4j_size_bytes)}
                        </span>
                      )}
                      <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                        合计 {formatBytes(ckpt.total_bytes)}
                      </span>
                    </div>
                    <div className="text-[11.5px] text-[var(--text-muted)] flex items-center gap-2 flex-wrap">
                      <span className="font-mono">{ckpt.id}</span>
                      <span>·</span>
                      <span>{new Date(ckpt.created_at).toLocaleString("zh-CN")}</span>
                      {ckpt.note && (
                        <>
                          <span>·</span>
                          <span className="text-[var(--text-secondary)]">{ckpt.note}</span>
                        </>
                      )}
                    </div>
                  </div>
                  {profile && (
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        disabled={isCkptRunning}
                        onClick={() => setRestoreCkpt(ckpt)}
                        className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[12px] font-medium bg-amber-500/12 text-amber-600 hover:bg-amber-500/20 disabled:opacity-50 transition cursor-pointer"
                      >
                        <RotateCcw className="w-3.5 h-3.5" />
                        一键回滚
                      </button>
                      <button
                        disabled={isCkptRunning}
                        onClick={() => onDeleteCheckpoint(profile.id, ckpt.id)}
                        title="删除快照释放云端磁盘"
                        className="p-1.5 rounded-lg text-[var(--text-muted)] hover:text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  )}
                </div>
              ))
            )}
          </div>
        </div>
      )}

      {/* Sub-tab 2: Local <-> Cloud Git-style Sync */}
      {subTab === "sync" && (
        <div className="space-y-5">
      {profile && (
        <SpotlightCard
          className="p-5 space-y-5"
          spotlightColor={
            direction === "push"
              ? "rgba(225, 29, 72, 0.10)"
              : direction === "backup_only"
                ? "rgba(16, 185, 129, 0.10)"
                : "rgba(79, 108, 245, 0.11)"
          }
        >
          {/* Top Row: Spring Segmented Direction + DB Chips */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <SpringSegmented
              id="sync-direction"
              value={direction}
              onChange={setDirection}
              options={[
                {
                  value: "pull",
                  label: "Pull 云端 → 本地",
                  icon: <ArrowDown className="w-3.5 h-3.5" />,
                },
                {
                  value: "push",
                  label: "Push 本地 → 云端",
                  icon: <ArrowUp className="w-3.5 h-3.5" />,
                },
                {
                  value: "backup_only",
                  label: "仅只读备份",
                  icon: <Archive className="w-3.5 h-3.5" />,
                },
              ]}
            />

            <div className="flex items-center gap-1.5">
              {[
                ["PostgreSQL", pg, setPg],
                ["Neo4j", neo4j, setNeo4j],
                ["Redis", redis, setRedis],
              ].map(([label, active, setter]) => (
                <button
                  key={label as string}
                  onClick={() => (setter as (v: boolean) => void)(!(active as boolean))}
                  className={`px-3 py-1.5 rounded-xl text-[12px] font-medium transition-all cursor-pointer border ${
                    active
                      ? "bg-[var(--accent)]/12 text-[var(--accent)] border-[var(--accent)]/35 shadow-xs"
                      : "nordic-subtle text-[var(--text-secondary)] border-transparent hover:border-[var(--border-strong)]"
                  }`}
                >
                  {active ? "✓ " : ""}
                  {label as string}
                </button>
              ))}
            </div>
          </div>

          {/* Visual Cloud <-> Local Topology Flow Diagram */}
          <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-4 p-4 rounded-2xl nordic-subtle">
            {/* Cloud Node */}
            <div className="liquid-glass rounded-xl p-3.5 flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-blue-500/12 text-blue-600 flex items-center justify-center shrink-0">
                <Cloud className="w-5 h-5" />
              </div>
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-muted)] font-medium">
                  云端底座 · {profile.name}
                </div>
                <div className="font-mono text-[12.5px] font-semibold truncate mt-0.5">
                  {[
                    pg ? profile.sync.remote_pg_container : null,
                    neo4j ? profile.sync.remote_neo4j_container : null,
                    redis ? "redis" : null,
                  ]
                    .filter(Boolean)
                    .join(" · ") || "未选择数据库"}
                </div>
              </div>
            </div>

            {/* Animated Flow Conduit */}
            <div className="flex flex-col items-center gap-1.5 px-2 min-w-[130px]">
              <span
                className={`inline-flex items-center gap-1 text-[11px] font-semibold px-2.5 py-0.5 rounded-full ${
                  direction === "push"
                    ? "bg-rose-500/12 text-rose-600"
                    : direction === "backup_only"
                      ? "bg-emerald-500/12 text-emerald-600"
                      : "bg-[var(--accent)]/12 text-[var(--accent)]"
                }`}
              >
                {direction === "push" ? (
                  <>
                    <ArrowLeft className="w-3 h-3" /> Push 覆盖云端
                  </>
                ) : direction === "backup_only" ? (
                  <>
                    <ArrowRight className="w-3 h-3" /> 只读流式归档
                  </>
                ) : (
                  <>
                    <ArrowRight className="w-3 h-3" /> Pull 同步本地
                  </>
                )}
              </span>
              <div
                className={`h-[3px] w-full rounded-full ${
                  direction === "push" ? "sync-beam-reverse" : "sync-beam"
                }`}
              />
              <span className="text-[10.5px] text-[var(--text-muted)]">
                独立 SSH 专用管道
              </span>
            </div>

            {/* Local Node */}
            <div className="liquid-glass rounded-xl p-3.5 flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-emerald-500/12 text-emerald-600 flex items-center justify-center shrink-0">
                {direction === "backup_only" ? (
                  <Archive className="w-5 h-5" />
                ) : (
                  <Laptop className="w-5 h-5" />
                )}
              </div>
              <div className="min-w-0">
                <div className="text-[11px] text-[var(--text-muted)] font-medium">
                  {direction === "backup_only" ? "本地归档目录" : "本地 Docker 容器"}
                </div>
                <div className="font-mono text-[12.5px] font-semibold truncate mt-0.5">
                  {direction === "backup_only"
                    ? "snapshots/"
                    : [
                        pg ? profile.sync.local_pg_container : null,
                        neo4j ? profile.sync.local_neo4j_container : null,
                        redis ? "redis" : null,
                      ]
                        .filter(Boolean)
                        .join(" · ") || "未选择数据库"}
                </div>
              </div>
            </div>
          </div>

          {/* Action Bar */}
          <div className="flex items-center justify-between pt-1">
            <div className="flex items-center gap-3">
              {isRunning ? (
                <button
                  onClick={onCancelSync}
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium bg-rose-600 text-white hover:bg-rose-700 transition cursor-pointer shadow-sm"
                >
                  <StopCircle className="w-4 h-4" />
                  取消同步并善后
                </button>
              ) : (
                <button
                  onClick={() => {
                    if (!pg && !neo4j && !redis) {
                      onToast("请至少选择一个数据库", true);
                      return;
                    }
                    if (direction === "backup_only") {
                      onStartSync(profile.id, direction, pg, neo4j, redis);
                    } else {
                      setConfirmSync(true);
                    }
                  }}
                  className={`inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium transition cursor-pointer shadow-sm ${
                    direction === "push"
                      ? "bg-rose-600 text-white hover:bg-rose-700"
                      : "bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90"
                  }`}
                >
                  {direction === "pull"
                    ? "开始 Pull 拉取"
                    : direction === "push"
                      ? "开始 Push 推送"
                      : "立即只读备份"}
                </button>
              )}
              <span className="inline-flex items-center gap-1 text-[11.5px] text-[var(--text-muted)]">
                <ShieldCheck className="w-3.5 h-3.5 text-emerald-600" />
                覆盖前自动快照 · 异常自动清理
              </span>
            </div>

            <span className="font-mono text-[11px] px-2.5 py-1 rounded-lg nordic-subtle text-[var(--text-muted)]">
              每日只读备份：{profile.sync.daily_readonly_backup ? "已开启" : "未开启"}
            </span>
          </div>
        </SpotlightCard>
      )}

      {progress && (
        <SpotlightCard className="p-4 space-y-2.5">
          <div className="flex items-center justify-between text-[12.5px]">
            <div className="flex items-center gap-2">
              <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-[var(--accent)]/15 text-[var(--accent)]">
                {progress.stage}
              </span>
              <span className="font-semibold tabular-nums">
                <NumberFlow value={Math.round(progress.percent * 100)} suffix="%" />
              </span>
              <span className="text-[var(--text-secondary)]">{progress.message}</span>
            </div>
            <span className="font-mono text-[11px] text-[var(--text-muted)]">
              {formatTime(progress.updated_at)}
            </span>
          </div>
          <div className="h-2 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
            <motion.div
              className="h-full rounded-full bg-gradient-to-r from-[var(--accent)] to-emerald-500"
              animate={{ width: `${Math.min(100, Math.max(0, progress.percent * 100))}%` }}
              transition={{ type: "spring", stiffness: 200, damping: 28 }}
            />
          </div>
        </SpotlightCard>
      )}

      {/* Local Snapshots */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <h2 className="text-[14px] font-semibold">
              {t("本地自动快照与回滚", "Local Snapshots & Rollback")}
            </h2>
            <span className="font-mono text-[11px] px-2 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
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
            profileSnapshots.map((snap) => (
              <div
                key={snap.id}
                className="px-4 py-3 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <Package className="w-4 h-4 text-[var(--accent)] shrink-0" />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span className="text-[13px] font-semibold truncate">
                        {snap.label || snap.id}
                      </span>
                      {snap.source && (
                        <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-emerald-500/12 text-emerald-600 font-medium">
                          {snap.source}
                        </span>
                      )}
                      {snap.databases.map((d) => (
                        <span
                          key={d}
                          className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-blue-500/12 text-blue-600"
                        >
                          {d}
                        </span>
                      ))}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] mt-0.5 font-mono">
                      {new Date(snap.created_at).toLocaleString("zh-CN")} ·{" "}
                      {formatBytes(snap.size_bytes)}
                      {snap.label ? ` · ${snap.id}` : ""}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-1 shrink-0">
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
                  {profile && (
                    <button
                      onClick={() => setRollbackId(snap.id)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-amber-600 hover:bg-amber-500/10 transition cursor-pointer shrink-0"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      {t("回滚至本地", "Restore Local")}
                    </button>
                  )}
                </div>
              </div>
            ))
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
        title="同步容器映射配置"
      >
        <div className="space-y-3 text-[12.5px]">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">本地 PG 容器名</label>
              <input
                value={localPg}
                onChange={(e) => setLocalPg(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">云端 PG 容器名</label>
              <input
                value={remotePg}
                onChange={(e) => setRemotePg(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">本地 Neo4j 容器名</label>
              <input
                value={localNeo}
                onChange={(e) => setLocalNeo(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">云端 Neo4j 容器名</label>
              <input
                value={remoteNeo}
                onChange={(e) => setRemoteNeo(e.target.value)}
                className="w-full px-3 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>
          <label className="flex items-center gap-2 cursor-pointer pt-1">
            <input
              type="checkbox"
              checked={dailyBackup}
              onChange={(e) => setDailyBackup(e.target.checked)}
            />
            <span>开启每日自动只读备份</span>
          </label>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setSettingsOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              取消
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
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
            >
              保存配置
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
