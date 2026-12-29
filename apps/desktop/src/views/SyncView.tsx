import React, { useState } from "react";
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
} from "lucide-react";
import type {
  LocalSnapshotStats,
  ServerProfile,
  SyncDirection,
  SyncProgress,
} from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";
import { SpringSegmented } from "../components/SpringSegmented";
import { formatBytes, formatTime } from "../lib/format";

interface SyncViewProps {
  profile?: ServerProfile;
  progress?: SyncProgress | null;
  snapshotStats: LocalSnapshotStats;
  onStartSync: (
    profileId: string,
    direction: SyncDirection,
    pg: boolean,
    neo4j: boolean,
    redis: boolean
  ) => void;
  onCancelSync: () => void;
  onRollback: (profileId: string, snapshotId: string) => void;
  onSaveSyncConfig: (profile: ServerProfile) => void;
  onRefresh: () => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export const SyncView: React.FC<SyncViewProps> = ({
  profile,
  progress,
  snapshotStats,
  onStartSync,
  onCancelSync,
  onRollback,
  onSaveSyncConfig,
  onRefresh,
  onToast,
}) => {
  const [direction, setDirection] = useState<SyncDirection>("pull");
  const [pg, setPg] = useState(true);
  const [neo4j, setNeo4j] = useState(false);
  const [redis, setRedis] = useState(false);

  const [confirmSync, setConfirmSync] = useState(false);
  const [rollbackId, setRollbackId] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [localPg, setLocalPg] = useState("");
  const [remotePg, setRemotePg] = useState("");
  const [localNeo, setLocalNeo] = useState("");
  const [remoteNeo, setRemoteNeo] = useState("");
  const [dailyBackup, setDailyBackup] = useState(false);

  const isRunning = progress?.is_running ?? false;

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
        <div>
          <h1 className="text-[19px] font-semibold tracking-tight">Git 式手动数据同步</h1>
          <p className="text-[12.5px] text-[var(--text-secondary)] mt-0.5">
            显式方向拉取或推送，覆盖前自动生成本地可回滚快照，异常或取消自动善后清理
          </p>
        </div>
        {profile && (
          <button
            onClick={openSettings}
            className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
          >
            <SlidersHorizontal className="w-3.5 h-3.5" />
            容器映射配置
          </button>
        )}
      </div>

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
                  {profile.sync.remote_pg_container}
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
                    : profile.sync.local_pg_container}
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
            <h2 className="text-[14px] font-semibold">本地自动快照与回滚</h2>
            <span className="font-mono text-[11px] px-2 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
              {snapshotStats.snapshot_count}/{snapshotStats.max_retained} 份 ·{" "}
              {formatBytes(snapshotStats.total_bytes)}
            </span>
          </div>
          <button
            onClick={onRefresh}
            className="inline-flex items-center gap-1 text-[12px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            刷新
          </button>
        </div>

        <div className="nordic-card rounded-2xl overflow-hidden divide-y divide-[var(--border)]">
          {snapshotStats.items.length === 0 ? (
            <div className="p-8 text-center text-[12.5px] text-[var(--text-muted)]">
              暂无本地快照。执行 Pull 或只读备份时会自动保留最近 5 份可回滚快照。
            </div>
          ) : (
            snapshotStats.items.map((snap) => (
              <div
                key={snap.id}
                className="px-4 py-3 flex items-center justify-between gap-3 hover:bg-[var(--hover)]/60"
              >
                <div className="flex items-center gap-3 min-w-0">
                  <Package className="w-4 h-4 text-[var(--accent)] shrink-0" />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 flex-wrap">
                      <span className="font-mono text-[12.5px] font-medium">{snap.id}</span>
                      <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
                        {snap.profile_id}
                      </span>
                      {snap.databases.map((d) => (
                        <span
                          key={d}
                          className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-blue-500/12 text-blue-600"
                        >
                          {d}
                        </span>
                      ))}
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] mt-0.5">
                      {new Date(snap.created_at).toLocaleString("zh-CN")} ·{" "}
                      {formatBytes(snap.size_bytes)}
                    </div>
                  </div>
                </div>
                {profile && (
                  <button
                    onClick={() => setRollbackId(snap.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[12px] text-amber-600 hover:bg-amber-500/10 transition cursor-pointer shrink-0"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    回滚至本地
                  </button>
                )}
              </div>
            ))
          )}
        </div>
      </div>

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
