import React, { useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Archive,
  SlidersHorizontal,
  StopCircle,
  RotateCcw,
  RefreshCw,
  Package,
} from "lucide-react";
import type {
  LocalSnapshotStats,
  ServerProfile,
  SyncDirection,
  SyncProgress,
} from "../types";
import { Modal } from "../components/Modal";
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
        <div className="nordic-card rounded-2xl p-4 space-y-4">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12.5px] font-semibold mr-1">同步方向</span>
            {(
              [
                ["pull", "Pull 云端 → 本地", ArrowDown],
                ["push", "Push 本地 → 云端", ArrowUp],
                ["backup_only", "仅只读备份", Archive],
              ] as const
            ).map(([dir, label, Icon]) => (
              <button
                key={dir}
                onClick={() => setDirection(dir)}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-[12.5px] font-medium transition cursor-pointer ${
                  direction === dir
                    ? "bg-[var(--primary-bg)] text-[var(--primary-fg)]"
                    : "nordic-subtle text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {label}
              </button>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12.5px] font-semibold mr-1">同步对象</span>
            {[
              ["PostgreSQL", pg, setPg],
              ["Neo4j", neo4j, setNeo4j],
              ["Redis", redis, setRedis],
            ].map(([label, active, setter]) => (
              <button
                key={label as string}
                onClick={() => (setter as (v: boolean) => void)(!(active as boolean))}
                className={`px-3 py-1 rounded-lg text-[12px] font-medium transition cursor-pointer ${
                  active
                    ? "bg-[var(--accent)]/15 text-[var(--accent)] border border-[var(--accent)]/30"
                    : "nordic-subtle text-[var(--text-secondary)]"
                }`}
              >
                {label as string}
              </button>
            ))}
          </div>

          <div className="nordic-subtle rounded-xl p-3 space-y-1 text-[12px]">
            <div className="flex items-center gap-2 flex-wrap">
              <span
                className={`px-2 py-0.5 rounded-full font-medium text-[11px] ${
                  direction === "push"
                    ? "bg-rose-500/15 text-rose-600"
                    : direction === "backup_only"
                      ? "bg-emerald-500/15 text-emerald-600"
                      : "bg-blue-500/15 text-blue-600"
                }`}
              >
                {direction === "push"
                  ? "L3 高危 · 推送覆盖云端"
                  : direction === "backup_only"
                    ? "安全只读归档 · 不覆盖任何库"
                    : "拉取覆盖本地 · 覆盖前自动快照"}
              </span>
              <span className="font-mono text-[11.5px] text-[var(--text-secondary)]">
                {direction === "push"
                  ? `本地 (${profile.sync.local_pg_container}) ──→ 云端 ${profile.name} (${profile.sync.remote_pg_container})`
                  : direction === "backup_only"
                    ? `云端 ${profile.name} (${profile.sync.remote_pg_container}) ──→ 本地 snapshots/`
                    : `云端 ${profile.name} (${profile.sync.remote_pg_container}) ──→ 本地 (${profile.sync.local_pg_container})`}
              </span>
            </div>
            <p className="text-[11.5px] text-[var(--text-muted)]">
              传输通道：独立 SSH 专用会话（不阻塞业务隧道）· 容器原生 pg_dump / neo4j-admin 流式管道
            </p>
          </div>

          <div className="flex items-center justify-between">
            {isRunning ? (
              <button
                onClick={onCancelSync}
                className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-[12.5px] font-medium bg-rose-600 text-white hover:bg-rose-700 transition cursor-pointer"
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
                className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 transition cursor-pointer"
              >
                {direction === "pull"
                  ? "开始 Pull 拉取"
                  : direction === "push"
                    ? "开始 Push 推送"
                    : "立即只读备份"}
              </button>
            )}
            <span className="font-mono text-[11px] px-2 py-1 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
              每日自动只读备份：{profile.sync.daily_readonly_backup ? "已开启" : "未开启"}
            </span>
          </div>
        </div>
      )}

      {progress && (
        <div className="nordic-card rounded-2xl p-4 space-y-2.5">
          <div className="flex items-center justify-between text-[12.5px]">
            <div className="flex items-center gap-2">
              <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-[var(--accent)]/15 text-[var(--accent)]">
                {progress.stage}
              </span>
              <span className="font-semibold tabular-nums">
                {Math.round(progress.percent * 100)}%
              </span>
              <span className="text-[var(--text-secondary)]">{progress.message}</span>
            </div>
            <span className="font-mono text-[11px] text-[var(--text-muted)]">
              {formatTime(progress.updated_at)}
            </span>
          </div>
          <div className="h-2 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
            <div
              className="h-full rounded-full bg-[var(--accent)] transition-all duration-300"
              style={{ width: `${Math.min(100, Math.max(0, progress.percent * 100))}%` }}
            />
          </div>
        </div>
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
