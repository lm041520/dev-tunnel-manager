import React, { useState } from "react";
import { motion } from "motion/react";
import {
  ShieldCheck,
  Zap,
  Terminal,
  Power,
  Plus,
  Download,
  Trash2,
  Plug,
  Play,
  Layers,
  ChevronDown,
  ChevronRight,
  MoonStar,
  Pencil,
  FolderGit2,
  Box,
} from "lucide-react";
import type {
  ContainerInfo,
  ForwardMode,
  ServerMetrics,
  ServerProfile,
  ServiceKind,
  TunnelPreset,
  TunnelRule,
  TunnelRuntimeStatus,
} from "../types";
import { Sparkline } from "../components/Sparkline";
import { SpotlightCard } from "../components/SpotlightCard";
import { useI18n } from "../lib/i18n";
import { Modal } from "../components/Modal";
import { formatRate, formatUptime } from "../lib/format";

interface OverviewViewProps {
  profile?: ServerProfile;
  metrics?: ServerMetrics;
  tunnels: TunnelRuntimeStatus[];
  containers: ContainerInfo[];
  containerGroupOverrides: Record<string, string>;
  remoteContainerGroups: string[];
  localServiceGroups: string[];
  onStartTunnel: (profileId: string, tunnelId: string) => void;
  onStopTunnel: (profileId: string, tunnelId: string) => void;
  onStopAll: (pauseContainers: boolean) => void;
  onStartPreset: (profileId: string, presetId: string) => void;
  onUpsertPreset: (profileId: string, preset: TunnelPreset) => void;
  onDeletePreset: (profileId: string, presetId: string) => void;
  onPreflight: (profileId: string) => void;
  onTestConn: (profileId: string) => void;
  onOpenTerminal: (profileId: string) => void;
  onImportSsh: () => void;
  onUpsertTunnel: (profileId: string, rule: TunnelRule) => void;
  onDeleteTunnel: (profileId: string, tunnelId: string) => void;
}

function serviceBadgeMeta(svc: ServiceKind): { label: string; bg: string } {
  switch (svc) {
    case "postgres":
      return { label: "PG", bg: "bg-blue-600" };
    case "redis":
      return { label: "RD", bg: "bg-rose-600" };
    case "neo4j_bolt":
      return { label: "N4", bg: "bg-emerald-600" };
    case "neo4j_http":
      return { label: "UI", bg: "bg-indigo-600" };
    default:
      return { label: "FW", bg: "bg-zinc-600" };
  }
}

export const OverviewView: React.FC<OverviewViewProps> = ({
  profile,
  metrics,
  tunnels,
  containers,
  containerGroupOverrides,
  remoteContainerGroups,
  localServiceGroups,
  onStartTunnel,
  onStopTunnel,
  onStopAll,
  onStartPreset,
  onUpsertPreset,
  onDeletePreset,
  onPreflight,
  onTestConn,
  onOpenTerminal,
  onImportSsh,
  onUpsertTunnel,
  onDeleteTunnel,
}) => {
  const { t } = useI18n();
  const [ruleModalOpen, setRuleModalOpen] = useState(false);
  const [editingRuleId, setEditingRuleId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [service, setService] = useState<ServiceKind>("postgres");
  const [mode, setMode] = useState<ForwardMode>("local");
  const [localPort, setLocalPort] = useState("5432");
  const [remotePort, setRemotePort] = useState("5432");
  const [selectedContainerGroup, setSelectedContainerGroup] = useState("");
  const [hoveredContainerGroup, setHoveredContainerGroup] = useState("");
  const [containerTreeOpen, setContainerTreeOpen] = useState(false);
  const [linkedContainer, setLinkedContainer] = useState("");
  const [autoWake, setAutoWake] = useState(true);

  const groupedContainers = React.useMemo(() => {
    const map = new Map<string, ContainerInfo[]>();
    for (const c of containers) {
      const grp = containerGroupOverrides[c.name] || c.project?.trim() || "独立容器";
      const list = map.get(grp) ?? [];
      list.push(c);
      map.set(grp, list);
    }
    return map;
  }, [containers, containerGroupOverrides]);

  const containerGroupNames = React.useMemo(
    () => Array.from(groupedContainers.keys()),
    [groupedContainers]
  );

  const openAddRuleModal = () => {
    setEditingRuleId(null);
    setName("");
    setService("postgres");
    setMode("local");
    setLocalPort("5432");
    setRemotePort("5432");
    setSelectedContainerGroup("");
    setHoveredContainerGroup("");
    setContainerTreeOpen(false);
    setLinkedContainer("");
    setAutoWake(true);
    setRuleModalOpen(true);
  };

  const openEditRuleModal = (rule: TunnelRule) => {
    setEditingRuleId(rule.id);
    setName(rule.name);
    setService(rule.service);
    setMode(rule.mode);
    setLocalPort(String(rule.local_port));
    setRemotePort(String(rule.remote_port));
    const lc = rule.linked_container ?? "";
    setLinkedContainer(lc);
    if (lc) {
      const found = containers.find((c) => c.name === lc);
      const grp = found
        ? containerGroupOverrides[found.name] || found.project?.trim() || "独立容器"
        : "";
      setSelectedContainerGroup(grp);
      setHoveredContainerGroup(grp);
    } else {
      setSelectedContainerGroup("");
      setHoveredContainerGroup("");
    }
    setContainerTreeOpen(false);
    setAutoWake(rule.auto_wake_container);
    setRuleModalOpen(true);
  };

  const [stopMenuOpen, setStopMenuOpen] = useState(false);
  const [presetModalOpen, setPresetModalOpen] = useState(false);
  const [presetName, setPresetName] = useState("");
  const [presetDesc, setPresetDesc] = useState("");
  const [presetTunnelIds, setPresetTunnelIds] = useState<string[]>([]);
  const [presetRemoteGroups, setPresetRemoteGroups] = useState<string[]>([]);
  const [presetLocalGroups, setPresetLocalGroups] = useState<string[]>([]);

  const submitPreset = () => {
    if (
      !profile ||
      !presetName.trim() ||
      (presetTunnelIds.length === 0 &&
        presetRemoteGroups.length === 0 &&
        presetLocalGroups.length === 0)
    ) {
      return;
    }
    onUpsertPreset(profile.id, {
      id: `preset-${Date.now()}`,
      name: presetName.trim(),
      description: presetDesc.trim(),
      tunnel_ids: presetTunnelIds,
      remote_container_groups: presetRemoteGroups,
      local_service_groups: presetLocalGroups,
    });
    setPresetModalOpen(false);
    setPresetName("");
    setPresetDesc("");
    setPresetTunnelIds([]);
    setPresetRemoteGroups([]);
    setPresetLocalGroups([]);
  };

  const cpu = metrics?.cpu_percent ?? 0;
  const cpuPts = metrics?.trend.map((t) => t.cpu_percent) ?? [];
  const memPct =
    metrics && metrics.mem_total_mb > 0
      ? (metrics.mem_used_mb / metrics.mem_total_mb) * 100
      : 0;
  const memPts = metrics?.trend.map((t) => t.mem_percent) ?? [];
  const memColor =
    memPct >= 85 ? "#e11d48" : memPct >= 70 ? "#d97706" : "#10b981";
  const diskPct =
    metrics && metrics.disk_total_gb > 0
      ? (metrics.disk_used_gb / metrics.disk_total_gb) * 100
      : 0;

  const submitRule = () => {
    if (!profile) return;
    const lp = parseInt(localPort, 10) || 5432;
    const rp = parseInt(remotePort, 10) || lp;
    const existing = editingRuleId
      ? profile.tunnels.find((r) => r.id === editingRuleId)
      : undefined;
    const rule: TunnelRule = {
      id: editingRuleId ?? `rule-${Date.now()}`,
      name: name.trim() || `${service.toUpperCase()} :${lp}`,
      mode,
      service,
      local_host: existing?.local_host ?? "127.0.0.1",
      local_port: lp,
      remote_host: existing?.remote_host ?? "127.0.0.1",
      remote_port: rp,
      auto_start: existing?.auto_start ?? false,
      linked_container: linkedContainer.trim() || null,
      auto_wake_container: autoWake,
    };
    onUpsertTunnel(profile.id, rule);
    setRuleModalOpen(false);
    setEditingRuleId(null);
    setName("");
  };

  return (
    <div className="space-y-5">
      {/* Page Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-[19px] font-semibold tracking-tight">
          {t("总览与 SSH 隧道", "Overview & SSH Tunnels")}
        </h1>
        <div className="flex items-center gap-2">
          {profile && (
            <>
              <button
                onClick={() => onPreflight(profile.id)}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 transition cursor-pointer"
              >
                <ShieldCheck className="w-3.5 h-3.5" />
                {t("一键自检", "Preflight")}
              </button>
              <button
                onClick={() => onTestConn(profile.id)}
                className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Zap className="w-3.5 h-3.5 text-amber-500" />
                {t("测速", "Ping")}
              </button>
              <button
                onClick={() => onOpenTerminal(profile.id)}
                className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Terminal className="w-3.5 h-3.5" />
                {t("终端 SSH", "SSH Terminal")}
              </button>
            </>
          )}
          <div className="relative">
            <button
              onClick={() => setStopMenuOpen((v) => !v)}
              className="nordic-card inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
            >
              <Power className="w-3.5 h-3.5" />
              {t("收工 / 断开", "Shutdown")}
              <ChevronDown className="w-3.5 h-3.5 opacity-70" />
            </button>
            {stopMenuOpen && (
              <>
                <div
                  className="fixed inset-0 z-20"
                  onClick={() => setStopMenuOpen(false)}
                />
                <div className="absolute right-0 mt-1.5 w-60 rounded-xl bg-[var(--card)] border border-[var(--border-strong)] shadow-xl p-1.5 z-30 space-y-0.5">
                  <button
                    onClick={() => {
                      setStopMenuOpen(false);
                      onStopAll(false);
                    }}
                    className="w-full text-left px-3 py-2 rounded-lg text-[12.5px] hover:bg-[var(--hover)] flex items-center gap-2 transition cursor-pointer"
                  >
                    <Power className="w-3.5 h-3.5 text-rose-500 shrink-0" />
                    <div>
                      <div className="font-medium text-[var(--text-primary)]">
                        {t("仅断开全部隧道", "Disconnect Tunnels Only")}
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)]">
                        {t("保留云端容器运行", "Keep cloud containers running")}
                      </div>
                    </div>
                  </button>
                  <button
                    onClick={() => {
                      setStopMenuOpen(false);
                      onStopAll(true);
                    }}
                    className="w-full text-left px-3 py-2 rounded-lg text-[12.5px] hover:bg-rose-500/10 flex items-center gap-2 transition cursor-pointer"
                  >
                    <MoonStar className="w-3.5 h-3.5 text-rose-600 shrink-0" />
                    <div>
                      <div className="font-medium text-rose-600">
                        {t("一键收工（停容器 + 停本地服务）", "Full Shutdown (Containers + Local)")}
                      </div>
                      <div className="text-[11px] text-[var(--text-muted)]">
                        {t("停本地服务、断隧道并暂停云端容器", "Stop local services, tunnels & cloud containers")}
                      </div>
                    </div>
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      </div>

      {/* Top 3 Liquid Glass Spotlight Bento Telemetry Cards */}
      <div className="grid grid-cols-3 gap-4">
        <SpotlightCard
          className="p-4"
          spotlightColor="rgba(79, 108, 245, 0.12)"
          hoverLift
        >
          <div className="flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
            <span className="font-medium">{t("CPU 负载", "CPU Load")}</span>
            <span className="inline-flex items-center gap-1 font-mono text-[10.5px] px-2 py-0.5 rounded-full bg-[var(--accent)]/10 text-[var(--accent)]">
              <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent)] animate-pulse" />
              {t("实时", "Live")}
            </span>
          </div>
          <div className="text-[28px] font-semibold tracking-tight mt-1 tabular-nums">
            {cpu.toFixed(1)}%
          </div>
          <div className="mt-2">
            <Sparkline points={cpuPts} color="#4f6cf5" height={38} />
          </div>
        </SpotlightCard>

        <SpotlightCard
          className="p-4"
          spotlightColor="rgba(16, 185, 129, 0.12)"
          hoverLift
        >
          <div className="flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
            <span className="font-medium">{t("内存水位", "Memory Usage")}</span>
            <span className="font-mono text-[11px] text-[var(--text-muted)]">
              {metrics ? `${metrics.mem_used_mb} / ${metrics.mem_total_mb} MB` : "--"}
            </span>
          </div>
          <div
            className="text-[28px] font-semibold tracking-tight mt-1 tabular-nums"
            style={{ color: memColor }}
          >
            {memPct.toFixed(1)}%
          </div>
          <div className="mt-2">
            <Sparkline points={memPts} color={memColor} height={38} />
          </div>
        </SpotlightCard>

        <SpotlightCard
          className="p-4"
          spotlightColor="rgba(245, 158, 11, 0.11)"
          hoverLift
        >
          <div className="h-full flex flex-col justify-between">
            <div>
              <div className="flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
                <span className="font-medium">{t("系统盘 & Swap", "Disk & Swap")}</span>
                <span className="font-mono text-[11px] text-[var(--text-muted)]">
                  {metrics
                    ? `${metrics.disk_used_gb.toFixed(1)} / ${metrics.disk_total_gb.toFixed(1)} GB`
                    : "--"}
                </span>
              </div>
              <div className="text-[28px] font-semibold tracking-tight mt-1 tabular-nums">
                {diskPct.toFixed(1)}%
              </div>
            </div>
            <div className="space-y-2 mt-2">
              <div className="h-1.5 w-full rounded-full bg-[var(--subtle)] overflow-hidden">
                <motion.div
                  className="h-full rounded-full bg-gradient-to-r from-[var(--accent)] to-indigo-400"
                  animate={{ width: `${Math.min(100, diskPct)}%` }}
                  transition={{ type: "spring", stiffness: 200, damping: 28 }}
                />
              </div>
              <div className="font-mono text-[11px] text-[var(--text-muted)]">
                Swap {metrics ? `${metrics.swap_used_mb} / ${metrics.swap_total_mb} MB` : "--"}
              </div>
            </div>
          </div>
        </SpotlightCard>
      </div>

      {/* Port Forwarding Section */}
      {!profile ? (
        <div className="nordic-card rounded-2xl p-10 text-center space-y-3">
          <Plug className="w-8 h-8 mx-auto text-[var(--text-muted)]" />
          <p className="text-[14px] font-medium">
            {t("尚未配置服务器 Profile", "No server profile configured")}
          </p>
          <button
            onClick={onImportSsh}
            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" />
            {t("导入 ~/.ssh/config", "Import ~/.ssh/config")}
          </button>
        </div>
      ) : (
        <div className="space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <h2 className="text-[14px] font-semibold">
                {t("端口转发服务", "Port Forwarding Rules")}
              </h2>
              <span className="text-[12px] text-[var(--text-muted)]">
                · {profile.tunnels.length} {t("条规则", "rules")}
              </span>
            </div>
            <div className="flex items-center gap-2">
              <button
                onClick={onImportSsh}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                {t("导入 ~/.ssh/config", "Import ~/.ssh/config")}
              </button>
              <button
                onClick={openAddRuleModal}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                {t("新增转发", "Add Rule")}
              </button>
            </div>
          </div>

          {/* Scene Presets Quick Launch Bar */}
          <div className="flex items-center gap-2 flex-wrap text-[12px]">
            <span className="inline-flex items-center gap-1 text-[var(--text-muted)]">
              <Layers className="w-3.5 h-3.5" />
              {t("场景快启：", "Presets:")}
            </span>
            {(profile.presets ?? []).map((pr) => (
              <div
                key={pr.id}
                className="group/pr inline-flex items-center rounded-full liquid-glass hover:border-[var(--border-strong)] transition"
              >
                <button
                  onClick={() => onStartPreset(profile.id, pr.id)}
                  title={pr.description || t(`一键开启 ${pr.tunnel_ids.length} 条隧道并唤醒关联容器`, `Start ${pr.tunnel_ids.length} tunnels & wake containers`)}
                  className="inline-flex items-center gap-1.5 pl-3 pr-2.5 py-1 text-[var(--text-primary)] font-medium cursor-pointer"
                >
                  <Play className="w-3 h-3 text-emerald-500 fill-emerald-500" />
                  <span>{pr.name}</span>
                  <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                    (
                    {[
                      pr.remote_container_groups?.length
                        ? `${pr.remote_container_groups.length}C`
                        : null,
                      pr.tunnel_ids.length ? `${pr.tunnel_ids.length}T` : null,
                      pr.local_service_groups?.length
                        ? `${pr.local_service_groups.length}L`
                        : null,
                    ]
                      .filter(Boolean)
                      .join("·") || "0"}
                    )
                  </span>
                </button>
                <button
                  onClick={() => onDeletePreset(profile.id, pr.id)}
                  title={t("删除场景", "Delete preset")}
                  className="pr-2 pl-0.5 py-1 text-[var(--text-muted)] hover:text-rose-500 opacity-0 group-hover/pr:opacity-100 transition cursor-pointer"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>
            ))}
            <button
              onClick={() => {
                setPresetTunnelIds(profile.tunnels.map((t) => t.id));
                setPresetRemoteGroups([]);
                setPresetLocalGroups([]);
                setPresetModalOpen(true);
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[var(--accent)] hover:bg-[var(--accent)]/10 transition cursor-pointer font-medium"
            >
              <Plus className="w-3.5 h-3.5" />
              {t("新建场景", "New Preset")}
            </button>
          </div>

          <div className="grid grid-cols-2 gap-3.5">
            {profile.tunnels.map((rule) => {
              const rt = tunnels.find(
                (t) => t.profile_id === profile.id && t.tunnel_id === rule.id
              );
              const badge = serviceBadgeMeta(rule.service);
              const modeTag =
                rule.mode === "local" ? "-L" : rule.mode === "remote" ? "-R" : "-D";
              const st = rt?.state.state ?? "stopped";
              const isOn =
                st === "connected" || st === "connecting" || st === "reconnecting";

              const linkedRunning = Boolean(
                rule.linked_container &&
                  containers.some(
                    (c) => c.name === rule.linked_container && c.state === "running"
                  )
              );

              let footerText = linkedRunning
                ? t("● 云端容器运行中 · 点击右侧开启隧道", "● Container running · Toggle to connect")
                : rule.auto_wake_container
                  ? t("空闲 · 自动唤醒容器已开启", "Idle · Auto-wake container enabled")
                  : t("空闲 · 点击右侧开关启动", "Idle · Toggle to start");
              let footerColor = linkedRunning
                ? "text-sky-600 dark:text-sky-400"
                : "text-[var(--text-muted)]";

              if (st === "connected" && rt) {
                const health =
                  rt.service_healthy === true
                    ? t(" · 服务活", " · Healthy")
                    : rt.service_healthy === false
                      ? t(" · 服务未就绪", " · Not Ready")
                      : "";
                footerText = `● ↑ ${formatRate(rt.tx_rate_bps)} · ↓ ${formatRate(
                  rt.rx_rate_bps
                )}${health}`;
                footerColor =
                  rt.service_healthy === false ? "text-amber-600" : "text-emerald-600";
              } else if (st === "connecting") {
                footerText = t("● 正在建立 SSH 通道...", "● Connecting SSH tunnel...");
                footerColor = "text-amber-600";
              } else if (st === "reconnecting" && rt?.state.state === "reconnecting") {
                footerText = t(`● 自动重连中 (#${rt.state.attempt})`, `● Reconnecting (#${rt.state.attempt})`);
                footerColor = "text-amber-600";
              } else if (st === "error" && rt?.state.state === "error") {
                footerText = `● ${rt.state.message}`;
                footerColor = "text-rose-600";
              }

              return (
                <SpotlightCard
                  key={rule.id}
                  hoverLift
                  spotlightColor={
                    isOn ? "rgba(16, 185, 129, 0.13)" : "rgba(79, 108, 245, 0.09)"
                  }
                  className="p-4 group"
                >
                  <div className="flex flex-col justify-between gap-3 h-full">
                    <div className="flex items-center justify-between gap-3">
                      <div className="flex items-center gap-3 min-w-0">
                        <div
                          className={`${badge.bg} w-10 h-10 rounded-xl text-white font-semibold text-[13px] flex items-center justify-center shrink-0 shadow-sm`}
                        >
                          {badge.label}
                        </div>
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span className="text-[14px] font-semibold truncate">
                              {rule.name}
                            </span>
                            <span className="font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
                              {modeTag}
                            </span>
                          </div>
                          <div className="font-mono text-[11.5px] text-[var(--text-secondary)] truncate mt-0.5">
                            {rule.mode === "dynamic_socks5"
                              ? `SOCKS5 ${rule.local_host}:${rule.local_port}`
                              : `${rule.local_host}:${rule.local_port} → ${rule.remote_port}`}
                          </div>
                        </div>
                      </div>

                      {/* Spring physics Apple-style toggle switch (refined dark mode off-state) */}
                      <button
                        onClick={() =>
                          isOn
                            ? onStopTunnel(profile.id, rule.id)
                            : onStartTunnel(profile.id, rule.id)
                        }
                        className={`relative w-11 h-6 rounded-full p-0.5 flex items-center transition-all duration-200 shrink-0 cursor-pointer border ${
                          isOn
                            ? "bg-emerald-500 border-emerald-400/40 shadow-[0_0_12px_rgba(16,185,129,0.35)] justify-end"
                            : "bg-zinc-200/90 dark:bg-white/[0.07] border-black/[0.06] dark:border-white/[0.12] justify-start"
                        }`}
                      >
                        <motion.span
                          layout
                          transition={{ type: "spring", stiffness: 520, damping: 32 }}
                          className={`w-[18px] h-[18px] rounded-full shadow-sm transition-colors ${
                            isOn
                              ? "bg-white"
                              : "bg-white dark:bg-zinc-400"
                          }`}
                        />
                      </button>
                    </div>

                    <div className="pt-2.5 border-t border-[var(--border)] flex items-center justify-between text-[11.5px]">
                      <span className={`${footerColor} truncate`}>{footerText}</span>
                      <div className="flex items-center gap-2 shrink-0">
                        <span className="font-mono text-[11px] text-[var(--text-muted)]">
                          {st === "connected" ? formatUptime(rt?.connected_since) : t("已停止", "Stopped")}
                        </span>
                        <button
                          onClick={() => openEditRuleModal(rule)}
                          title={t("编辑规则", "Edit rule")}
                          className="opacity-0 group-hover:opacity-100 p-1 rounded text-[var(--text-muted)] hover:text-[var(--text-primary)] transition cursor-pointer"
                        >
                          <Pencil className="w-3.5 h-3.5" />
                        </button>
                        <button
                          onClick={() => onDeleteTunnel(profile.id, rule.id)}
                          title={t("删除规则", "Delete rule")}
                          className="opacity-0 group-hover:opacity-100 p-1 rounded text-[var(--text-muted)] hover:text-rose-600 transition cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                </SpotlightCard>
              );
            })}
          </div>
        </div>
      )}

      {/* Add / Edit Tunnel Rule Modal */}
      <Modal
        open={ruleModalOpen}
        onClose={() => setRuleModalOpen(false)}
        title={editingRuleId ? t("编辑端口转发规则", "Edit Port Forwarding Rule") : t("新增端口转发规则", "Add Port Forwarding Rule")}
        subtitle={t(
          "支持本地转发 (-L)、反向转发 (-R) 与 SOCKS5 动态代理 (-D)",
          "Supports Local (-L), Remote (-R), and Dynamic SOCKS5 (-D) forwarding"
        )}
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">
              {t("规则名称", "Rule Name")}
            </label>
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t("例如：PostgreSQL 主库", "e.g., PostgreSQL Main")}
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("服务类型", "Service Type")}
              </label>
              <select
                value={service}
                onChange={(e) => setService(e.target.value as ServiceKind)}
                className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
              >
                <option value="postgres">PostgreSQL</option>
                <option value="redis">Redis</option>
                <option value="neo4j_bolt">Neo4j Bolt</option>
                <option value="neo4j_http">Neo4j Browser</option>
                <option value="custom">{t("自定义服务", "Custom")}</option>
              </select>
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("转发模式", "Forward Mode")}
              </label>
              <select
                value={mode}
                onChange={(e) => setMode(e.target.value as ForwardMode)}
                className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
              >
                <option value="local">{t("-L 本地转发", "-L Local")}</option>
                <option value="remote">{t("-R 远程转发", "-R Remote")}</option>
                <option value="dynamic_socks5">-D SOCKS5</option>
              </select>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("本地端口", "Local Port")}
              </label>
              <input
                value={localPort}
                onChange={(e) => setLocalPort(e.target.value)}
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">
                {t("远端端口", "Remote Port")}
              </label>
              <input
                value={remotePort}
                onChange={(e) => setRemotePort(e.target.value)}
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>

          {/* Single Unified Tree Dropdown (Group -> Containers) */}
          <div className="space-y-1.5 relative">
            <label className="block text-[var(--text-secondary)]">
              {t("关联远端容器（可选，树形选择小组 → 容器）", "Linked Remote Container (optional tree picker)")}
            </label>
            {containerGroupNames.length > 0 ? (
              <div className="relative">
                <button
                  type="button"
                  onClick={() => setContainerTreeOpen((v) => !v)}
                  className="w-full px-3 py-2 rounded-lg nordic-subtle flex items-center justify-between gap-2 text-left cursor-pointer hover:bg-[var(--hover)] transition"
                >
                  <span className="flex items-center gap-2 min-w-0 truncate">
                    {linkedContainer ? (
                      <>
                        <Box className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                        <span className="text-[var(--text-muted)] text-[11.5px] shrink-0">
                          {selectedContainerGroup ? `${selectedContainerGroup} /` : ""}
                        </span>
                        <span className="font-mono font-medium truncate">
                          {linkedContainer}
                        </span>
                      </>
                    ) : (
                      <span className="text-[var(--text-muted)]">
                        {t("不绑定容器", "None (unbound)")}
                      </span>
                    )}
                  </span>
                  <ChevronDown
                    className={`w-3.5 h-3.5 text-[var(--text-muted)] shrink-0 transition-transform ${
                      containerTreeOpen ? "rotate-180" : ""
                    }`}
                  />
                </button>

                {containerTreeOpen && (
                  <>
                    <div
                      className="fixed inset-0 z-40"
                      onClick={() => setContainerTreeOpen(false)}
                    />
                    <div className="absolute left-0 right-0 bottom-full mb-1.5 z-50 rounded-xl bg-white dark:bg-[#181c26] border border-[var(--border-strong)] shadow-2xl overflow-hidden grid grid-cols-[1fr_1.25fr] h-[204px]">
                      {/* Left Column: Container Groups (hover to preview right column without mutating selected label) */}
                      <div className="border-r border-[var(--border)] p-1.5 overflow-y-auto space-y-0.5 bg-zinc-50/80 dark:bg-white/[0.02]">
                        <button
                          type="button"
                          onMouseEnter={() => setHoveredContainerGroup("")}
                          onClick={() => {
                            setLinkedContainer("");
                            setSelectedContainerGroup("");
                            setHoveredContainerGroup("");
                            setContainerTreeOpen(false);
                          }}
                          className={`w-full text-left px-2.5 py-1.5 rounded-lg text-[12px] transition cursor-pointer ${
                            !linkedContainer
                              ? "bg-[var(--accent)]/12 text-[var(--accent)] font-medium"
                              : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                          }`}
                        >
                          {t("不绑定容器", "None (unbound)")}
                        </button>

                        {containerGroupNames.map((g) => {
                          const list = groupedContainers.get(g) ?? [];
                          const previewGrp =
                            hoveredContainerGroup ||
                            selectedContainerGroup ||
                            containerGroupNames[0];
                          const active = previewGrp === g;
                          return (
                            <button
                              key={g}
                              type="button"
                              onMouseEnter={() => setHoveredContainerGroup(g)}
                              onClick={() => setHoveredContainerGroup(g)}
                              className={`w-full flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] transition cursor-pointer ${
                                active
                                  ? "bg-[var(--accent)]/12 text-[var(--accent)] font-medium"
                                  : "text-[var(--text-primary)] hover:bg-[var(--hover)]"
                              }`}
                            >
                              <span className="flex items-center gap-1.5 truncate">
                                <FolderGit2 className="w-3.5 h-3.5 shrink-0" />
                                <span className="truncate">{g}</span>
                              </span>
                              <span className="flex items-center gap-0.5 shrink-0 text-[10.5px] opacity-70">
                                <span className="font-mono">{list.length}</span>
                                <ChevronRight className="w-3 h-3" />
                              </span>
                            </button>
                          );
                        })}
                      </div>

                      {/* Right Column: Containers in Hovered Group */}
                      <div className="p-1.5 overflow-y-auto space-y-0.5">
                        {(() => {
                          const activeGrp =
                            hoveredContainerGroup ||
                            selectedContainerGroup ||
                            containerGroupNames[0] ||
                            "";
                          const list = groupedContainers.get(activeGrp) ?? [];
                          if (list.length === 0) {
                            return (
                              <div className="h-full flex items-center justify-center text-[11.5px] text-[var(--text-muted)] px-3 text-center">
                                {t("悬停左侧小组选择容器", "Hover a group on the left")}
                              </div>
                            );
                          }
                          return list.map((c) => {
                            const isSel = linkedContainer === c.name;
                            return (
                              <button
                                key={c.id}
                                type="button"
                                onClick={() => {
                                  setSelectedContainerGroup(activeGrp);
                                  setHoveredContainerGroup(activeGrp);
                                  setLinkedContainer(c.name);
                                  setContainerTreeOpen(false);
                                }}
                                className={`w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg font-mono text-[11.5px] transition cursor-pointer ${
                                  isSel
                                    ? "bg-[var(--accent)]/12 text-[var(--accent)] font-semibold"
                                    : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                                }`}
                              >
                                <span className="flex items-center gap-1.5 truncate">
                                  <span
                                    className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                                      c.state === "running"
                                        ? "bg-emerald-500"
                                        : "bg-zinc-400"
                                    }`}
                                  />
                                  <span className="truncate">{c.name}</span>
                                </span>
                                <span className="text-[10px] text-[var(--text-muted)] shrink-0 ml-2">
                                  {c.state === "running"
                                    ? t("运行中", "up")
                                    : t("已停止", "off")}
                                </span>
                              </button>
                            );
                          });
                        })()}
                      </div>
                    </div>
                  </>
                )}
              </div>
            ) : (
              <input
                value={linkedContainer}
                onChange={(e) => setLinkedContainer(e.target.value)}
                placeholder={t("例如：app-postgres", "e.g., app-postgres")}
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            )}
          </div>

          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={autoWake}
              onChange={(e) => setAutoWake(e.target.checked)}
              className="rounded"
            />
            <span>{t("启动隧道时自动唤醒已停止的关联容器", "Auto-wake stopped linked container on start")}</span>
          </label>
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setRuleModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              {t("取消", "Cancel")}
            </button>
            <button
              onClick={submitRule}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
            >
              {t("保存规则", "Save Rule")}
            </button>
          </div>
        </div>
      </Modal>
      {/* Add Scene Preset Modal */}
      <Modal
        open={presetModalOpen}
        onClose={() => setPresetModalOpen(false)}
        title={t("新建一键开工场景", "New Startup Preset")}
        subtitle={t(
          "自由组合云端容器组、SSH 隧道与本地服务组（多项目 / 多库互不干扰）",
          "Combine remote container groups, SSH tunnels, and local service groups"
        )}
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">
              {t("场景名称", "Preset Name")}
            </label>
            <input
              value={presetName}
              onChange={(e) => setPresetName(e.target.value)}
              placeholder={t("例如：库1开发 / 库2开发 / Comet 全量", "e.g., Project A / Dataset 2")}
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
          </div>
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">
              {t("备注说明（可选）", "Description (optional)")}
            </label>
            <input
              value={presetDesc}
              onChange={(e) => setPresetDesc(e.target.value)}
              placeholder={t("例如：唤醒指定容器组 + 开启核心隧道", "e.g., Wake target container group + core tunnels")}
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none"
            />
          </div>
          {remoteContainerGroups.length > 0 && (
            <div className="space-y-1.5">
              <label className="block text-[var(--text-secondary)]">
                {t(
                  "联动唤醒的云端容器组（可选，勾选后将跳过隧道默认绑定容器防撞端口）",
                  "Wake Remote Container Groups (optional; overrides per-tunnel auto-wake)"
                )}
              </label>
              <div className="flex flex-wrap gap-1.5">
                {remoteContainerGroups.map((grp) => {
                  const checked = presetRemoteGroups.includes(grp);
                  return (
                    <button
                      key={grp}
                      type="button"
                      onClick={() =>
                        setPresetRemoteGroups((prev) =>
                          checked ? prev.filter((g) => g !== grp) : [...prev, grp]
                        )
                      }
                      className={`px-2.5 py-1 rounded-full text-[11.5px] border transition cursor-pointer ${
                        checked
                          ? "bg-[var(--accent)]/12 border-[var(--accent)]/40 text-[var(--accent)] font-medium"
                          : "nordic-subtle border-transparent text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                      }`}
                    >
                      {checked ? "✓ " : "+ "}
                      {grp}
                    </button>
                  );
                })}
              </div>
            </div>
          )}
          <div className="space-y-1.5">
            <label className="block text-[var(--text-secondary)]">
              {t("包含的隧道规则（可选）", "SSH Tunnel Rules (optional)")}
            </label>
            <div className="space-y-1.5 max-h-[200px] overflow-y-auto">
              {(profile?.tunnels ?? []).map((rule) => {
                const checked = presetTunnelIds.includes(rule.id);
                return (
                  <label
                    key={rule.id}
                    className={`flex items-center justify-between px-3 py-2 rounded-lg border cursor-pointer transition ${
                      checked
                        ? "bg-[var(--accent)]/10 border-[var(--accent)]/35"
                        : "nordic-subtle border-transparent"
                    }`}
                  >
                    <div className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() =>
                          setPresetTunnelIds((prev) =>
                            checked
                              ? prev.filter((id) => id !== rule.id)
                              : [...prev, rule.id]
                          )
                        }
                      />
                      <span className="font-medium">{rule.name}</span>
                    </div>
                    <span className="font-mono text-[11px] text-[var(--text-muted)]">
                      :{rule.local_port}
                      {rule.linked_container ? ` · ${rule.linked_container}` : ""}
                    </span>
                  </label>
                );
              })}
            </div>
          </div>
          {localServiceGroups.length > 0 && (
            <div className="space-y-1.5">
              <label className="block text-[var(--text-secondary)]">
                {t("联动启动的本地服务组（可选）", "Also Start Local Service Groups (Optional)")}
              </label>
              <div className="flex flex-wrap gap-1.5">
                {localServiceGroups.map((grp) => {
                  const checked = presetLocalGroups.includes(grp);
                  return (
                    <button
                      key={grp}
                      type="button"
                      onClick={() =>
                        setPresetLocalGroups((prev) =>
                          checked ? prev.filter((g) => g !== grp) : [...prev, grp]
                        )
                      }
                      className={`px-2.5 py-1 rounded-full text-[11.5px] border transition cursor-pointer ${
                        checked
                          ? "bg-emerald-500/12 border-emerald-500/40 text-emerald-600 font-medium"
                          : "nordic-subtle border-transparent text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                      }`}
                    >
                      {checked ? "✓ " : "+ "}
                      {grp}
                    </button>
                  );
                })}
              </div>
            </div>
          )}
          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setPresetModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              取消
            </button>
            <button
              disabled={
                !presetName.trim() ||
                (presetTunnelIds.length === 0 &&
                  presetRemoteGroups.length === 0 &&
                  presetLocalGroups.length === 0)
              }
              onClick={submitPreset}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium disabled:opacity-50 cursor-pointer"
            >
              {t("保存场景", "Save Preset")}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
