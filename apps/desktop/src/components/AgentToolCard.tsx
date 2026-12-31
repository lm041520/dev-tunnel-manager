import React, { useMemo, useState } from "react";
import { motion } from "motion/react";
import {
  Activity,
  BookOpen,
  Box,
  Check,
  CheckCircle2,
  ChevronRight,
  Copy,
  Cpu,
  Database,
  FileCode2,
  FileText,
  GitCompare,
  HardDrive,
  History,
  Play,
  Plug,
  Power,
  RotateCw,
  Search,
  ShieldCheck,
  Square,
  Trash2,
  Wifi,
  Wrench,
  XCircle,
  Zap,
} from "lucide-react";
import type { AgentChatMessage } from "../types";
import { useI18n } from "../lib/i18n";

interface ToolMeta {
  zh: string;
  en: string;
  icon: React.ComponentType<{ className?: string }>;
  tone: string;
}

const TOOL_META: Record<string, ToolMeta> = {
  list_profiles_and_tunnels: {
    zh: "查看服务器与隧道",
    en: "List Profiles & Tunnels",
    icon: Plug,
    tone: "text-indigo-500",
  },
  get_server_metrics: {
    zh: "查看服务器监控",
    en: "Server Metrics",
    icon: Activity,
    tone: "text-emerald-500",
  },
  list_docker_containers: {
    zh: "查看远端容器",
    en: "List Containers",
    icon: Box,
    tone: "text-sky-500",
  },
  get_container_logs: {
    zh: "读取容器日志",
    en: "Container Logs",
    icon: FileText,
    tone: "text-sky-500",
  },
  list_local_services: {
    zh: "查看本地服务",
    en: "List Local Services",
    icon: Cpu,
    tone: "text-violet-500",
  },
  get_local_service_logs: {
    zh: "读取本地服务日志",
    en: "Local Service Logs",
    icon: FileText,
    tone: "text-violet-500",
  },
  query_docker_disk_usage: {
    zh: "检查 Docker 磁盘占用",
    en: "Docker Disk Usage",
    icon: HardDrive,
    tone: "text-amber-500",
  },
  run_preflight: {
    zh: "运行环境自检",
    en: "Preflight Check",
    icon: ShieldCheck,
    tone: "text-emerald-500",
  },
  run_readonly_db_query: {
    zh: "执行只读查库",
    en: "Read-Only DB Query",
    icon: Database,
    tone: "text-indigo-500",
  },
  list_cloud_checkpoints: {
    zh: "查看云端快照",
    en: "List Checkpoints",
    icon: History,
    tone: "text-cyan-500",
  },
  inspect_env: {
    zh: "检查 .env 配置",
    en: "Inspect .env",
    icon: FileCode2,
    tone: "text-amber-500",
  },
  test_ssh_connection: {
    zh: "测试 SSH 连通性",
    en: "Test SSH Latency",
    icon: Wifi,
    tone: "text-emerald-500",
  },
  read_memory: {
    zh: "读取运维记忆本",
    en: "Read Memory",
    icon: BookOpen,
    tone: "text-indigo-500",
  },
  search_memory: {
    zh: "搜索运维记忆",
    en: "Search Memory",
    icon: Search,
    tone: "text-indigo-500",
  },
  save_memory: {
    zh: "写入运维记忆",
    en: "Save Memory",
    icon: BookOpen,
    tone: "text-emerald-500",
  },
  start_tunnel: {
    zh: "开启 SSH 隧道",
    en: "Start Tunnel",
    icon: Play,
    tone: "text-emerald-500",
  },
  stop_tunnel: {
    zh: "停止 SSH 隧道",
    en: "Stop Tunnel",
    icon: Square,
    tone: "text-amber-500",
  },
  start_preset: {
    zh: "启动隧道场景",
    en: "Start Preset",
    icon: Zap,
    tone: "text-indigo-500",
  },
  docker_start_container: {
    zh: "启动远端容器",
    en: "Start Container",
    icon: Play,
    tone: "text-emerald-500",
  },
  docker_restart_container: {
    zh: "重启远端容器",
    en: "Restart Container",
    icon: RotateCw,
    tone: "text-amber-500",
  },
  docker_stop_container: {
    zh: "停止远端容器",
    en: "Stop Container",
    icon: Square,
    tone: "text-rose-500",
  },
  prune_docker_safe: {
    zh: "清理 Docker 缓存",
    en: "Prune Docker Cache",
    icon: Trash2,
    tone: "text-rose-500",
  },
  create_cloud_checkpoint: {
    zh: "创建云端快照",
    en: "Create Checkpoint",
    icon: History,
    tone: "text-cyan-500",
  },
  restore_cloud_checkpoint: {
    zh: "回滚云端快照",
    en: "Restore Checkpoint",
    icon: RotateCw,
    tone: "text-rose-500",
  },
  backup_cloud_to_local: {
    zh: "云端备份到本地",
    en: "Backup to Local",
    icon: HardDrive,
    tone: "text-cyan-500",
  },
  sync_databases: {
    zh: "执行数据库同步",
    en: "Sync Databases",
    icon: GitCompare,
    tone: "text-indigo-500",
  },
  switch_env_mode: {
    zh: "切换 .env 模式",
    en: "Switch .env Mode",
    icon: FileCode2,
    tone: "text-amber-500",
  },
  start_local_service: {
    zh: "启动本地服务",
    en: "Start Local Service",
    icon: Play,
    tone: "text-emerald-500",
  },
  stop_local_service: {
    zh: "停止本地服务",
    en: "Stop Local Service",
    icon: Square,
    tone: "text-amber-500",
  },
  restart_local_service: {
    zh: "重启本地服务",
    en: "Restart Local Service",
    icon: RotateCw,
    tone: "text-amber-500",
  },
  stop_all_shutdown: {
    zh: "一键收工断开",
    en: "Shutdown All",
    icon: Power,
    tone: "text-rose-500",
  },
  kill_process_by_pid: {
    zh: "终止占用进程",
    en: "Kill Process",
    icon: Power,
    tone: "text-rose-500",
  },
};

interface DbTableData {
  columns: string[];
  rows: string[][];
  elapsed_ms?: number;
  truncated?: boolean;
  notice?: string | null;
}

function tryParseJson(raw: string): unknown | null {
  const trimmed = raw.trim();
  if (!trimmed || (trimmed[0] !== "{" && trimmed[0] !== "[")) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return null;
  }
}

function isDbTableData(val: unknown): val is DbTableData {
  if (!val || typeof val !== "object" || Array.isArray(val)) return false;
  const obj = val as Record<string, unknown>;
  return Array.isArray(obj.columns) && Array.isArray(obj.rows);
}

export const AgentToolCard: React.FC<{ msg: AgentChatMessage }> = ({ msg }) => {
  const { isEn, t } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const [showRawJson, setShowRawJson] = useState(false);
  const [copied, setCopied] = useState(false);

  const toolName = msg.tool_name || "tool";
  const meta = TOOL_META[toolName] ?? {
    zh: toolName,
    en: toolName,
    icon: Wrench,
    tone: "text-[var(--accent)]",
  };
  const Icon = meta.icon;

  const parsed = useMemo(() => tryParseJson(msg.content), [msg.content]);
  const dbTable = useMemo(() => (isDbTableData(parsed) ? parsed : null), [parsed]);

  const isError = useMemo(() => {
    const trimmed = msg.content.trim();
    if (/^(ERROR|Error|Failed|执行失败)/i.test(trimmed)) return true;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const rec = parsed as Record<string, unknown>;
      if (rec.ok === false) return true;
    }
    return false;
  }, [msg.content, parsed]);

  const summary = useMemo(() => {
    if (dbTable) {
      const rowPart = t(`返回 ${dbTable.rows.length} 行`, `${dbTable.rows.length} rows`);
      const msPart =
        typeof dbTable.elapsed_ms === "number" ? ` · ${dbTable.elapsed_ms} ms` : "";
      return `${rowPart}${msPart}`;
    }
    if (Array.isArray(parsed)) {
      if (toolName === "list_profiles_and_tunnels") {
        const tunnelsCount = parsed.reduce((acc, item) => {
          const tList = (item as { tunnels?: unknown[] })?.tunnels;
          return acc + (Array.isArray(tList) ? tList.length : 0);
        }, 0);
        return t(
          `${parsed.length} 台服务器 · ${tunnelsCount} 条隧道`,
          `${parsed.length} servers · ${tunnelsCount} tunnels`
        );
      }
      return t(`共 ${parsed.length} 项`, `${parsed.length} items`);
    }
    if (parsed && typeof parsed === "object") {
      const rec = parsed as Record<string, unknown>;
      if (typeof rec.message === "string" && rec.message.trim()) {
        return rec.message.trim().slice(0, 72);
      }
      if (typeof rec.summary === "string" && rec.summary.trim()) {
        return rec.summary.trim().slice(0, 72);
      }
      if (typeof rec.latency_ms === "number") {
        return `${rec.latency_ms} ms`;
      }
      if (typeof rec.mem_used_mb === "number" && typeof rec.mem_total_mb === "number") {
        return `RAM ${rec.mem_used_mb}/${rec.mem_total_mb} MB`;
      }
    }
    // Single-line concise plain text (e.g., "Docker Start succeeded for 'xxx'" or "Tunnel 'pg-main' started")
    const firstLine = msg.content.trim().split(/\r?\n/)[0] ?? "";
    const dockerMatch = firstLine.match(/^Docker\s+\w+\s+succeeded\s+for\s+'([^']+)'/i);
    if (dockerMatch) return dockerMatch[1];
    const tunnelMatch = firstLine.match(/^Tunnel\s+'([^']+)'\s+(\w+)/i);
    if (tunnelMatch) return tunnelMatch[1];
    if (firstLine.length <= 68 && !firstLine.startsWith("{") && !firstLine.startsWith("[")) {
      return firstLine;
    }
    return isError ? t("执行失败", "Failed") : t("已完成", "Done");
  }, [dbTable, parsed, toolName, msg.content, isError, t]);

  const formattedBody = useMemo(() => {
    if (parsed !== null) {
      try {
        return JSON.stringify(parsed, null, 2);
      } catch {
        return msg.content;
      }
    }
    return msg.content;
  }, [parsed, msg.content]);

  const handleCopy = (e: React.MouseEvent) => {
    e.stopPropagation();
    navigator.clipboard.writeText(formattedBody);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  return (
    <motion.div
      initial={{ opacity: 0, y: 4 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.16 }}
      className="max-w-[86%]"
    >
      <div
        className={`rounded-xl border transition-colors ${
          expanded
            ? "bg-[var(--card)] border-[var(--border-strong)] shadow-sm"
            : "bg-[var(--subtle)]/75 hover:bg-[var(--subtle)] border-[var(--border)]"
        }`}
      >
        {/* Compact 1-Line Header Pill */}
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="w-full flex items-center justify-between gap-2 px-3 py-1.5 text-left cursor-pointer select-none"
        >
          <div className="flex items-center gap-2 min-w-0">
            <ChevronRight
              className={`w-3.5 h-3.5 text-[var(--text-muted)] shrink-0 transition-transform duration-150 ${
                expanded ? "rotate-90" : ""
              }`}
            />
            <Icon className={`w-3.5 h-3.5 shrink-0 ${meta.tone}`} />
            <span className="text-[12px] font-medium text-[var(--text-primary)] shrink-0">
              {isEn ? meta.en : meta.zh}
            </span>
            {summary && (
              <span className="text-[11.5px] text-[var(--text-muted)] truncate font-mono">
                · {summary}
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            {isError ? (
              <XCircle className="w-3.5 h-3.5 text-rose-500" />
            ) : (
              <CheckCircle2 className="w-3.5 h-3.5 text-emerald-500" />
            )}
          </div>
        </button>

        {/* Expanded Details */}
        {expanded && (
          <div className="border-t border-[var(--border)] px-3 py-2.5 space-y-2">
            <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
              <span className="font-mono opacity-80">{toolName}</span>
              <div className="flex items-center gap-1.5">
                {dbTable && (
                  <button
                    type="button"
                    onClick={() => setShowRawJson((v) => !v)}
                    className="px-1.5 py-0.5 rounded bg-[var(--subtle)] hover:bg-[var(--hover)] text-[var(--text-secondary)] font-mono transition cursor-pointer"
                  >
                    {showRawJson ? t("表格视图", "Table") : "JSON"}
                  </button>
                )}
                <button
                  type="button"
                  onClick={handleCopy}
                  className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[var(--subtle)] hover:bg-[var(--hover)] text-[var(--text-secondary)] transition cursor-pointer"
                >
                  {copied ? (
                    <Check className="w-3 h-3 text-emerald-500" />
                  ) : (
                    <Copy className="w-3 h-3" />
                  )}
                  <span>{copied ? t("已复制", "Copied") : t("复制", "Copy")}</span>
                </button>
              </div>
            </div>

            {dbTable && !showRawJson ? (
              <div className="space-y-1.5">
                {dbTable.columns.length > 0 && dbTable.rows.length > 0 ? (
                  <div className="max-h-[240px] overflow-auto rounded-lg border border-[var(--border)] bg-white dark:bg-[#111520]">
                    <table className="w-full text-left border-collapse font-mono text-[11px]">
                      <thead className="sticky top-0 z-10 bg-[#f1f5f9] dark:bg-[#1b202d] text-[var(--text-secondary)] shadow-[inset_0_-1px_0_var(--border-strong)]">
                        <tr>
                          {dbTable.columns.map((col, idx) => (
                            <th key={idx} className="px-2.5 py-1.5 font-semibold whitespace-nowrap bg-[#f1f5f9] dark:bg-[#1b202d]">
                              {col}
                            </th>
                          ))}
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-[var(--border)]">
                        {dbTable.rows.slice(0, 25).map((row, rIdx) => (
                          <tr
                            key={rIdx}
                            className="hover:bg-[var(--hover)]/60 text-[var(--text-primary)]"
                          >
                            {row.map((cell, cIdx) => (
                              <td
                                key={cIdx}
                                className="px-2.5 py-1 whitespace-nowrap max-w-[320px] truncate"
                                title={String(cell ?? "")}
                              >
                                {String(cell ?? "")}
                              </td>
                            ))}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                ) : (
                  <div className="text-[11.5px] text-[var(--text-muted)] font-mono">
                    {dbTable.notice || t("查询无返回行", "Empty result set")}
                  </div>
                )}
                {dbTable.rows.length > 25 && (
                  <div className="text-[11px] text-[var(--text-muted)]">
                    {t(
                      `仅预览前 25 行（共 ${dbTable.rows.length} 行）`,
                      `Showing first 25 of ${dbTable.rows.length} rows`
                    )}
                  </div>
                )}
              </div>
            ) : (
              <pre className="max-h-[260px] overflow-auto rounded-lg bg-[var(--bg)]/60 border border-[var(--border)] p-2.5 font-mono text-[11px] leading-[1.55] text-[var(--text-secondary)] whitespace-pre-wrap break-all select-text">
                {formattedBody}
              </pre>
            )}
          </div>
        )}
      </div>
    </motion.div>
  );
};

export const AgentToolGroup: React.FC<{
  items: AgentChatMessage[];
  isRunning?: boolean;
}> = ({ items, isRunning = false }) => {
  const { isEn, t } = useI18n();
  const [open, setOpen] = useState(false);

  if (items.length === 1) {
    return <AgentToolCard msg={items[0]} />;
  }

  const errorCount = items.filter((m) => {
    const trimmed = m.content.trim();
    if (/^(ERROR|Error|Failed|执行失败)/i.test(trimmed)) return true;
    const p = tryParseJson(trimmed);
    return !!(p && typeof p === "object" && !Array.isArray(p) && (p as Record<string, unknown>).ok === false);
  }).length;

  const lastTool = items[items.length - 1];
  const lastMeta = TOOL_META[lastTool?.tool_name || "tool"];
  const lastLabel = lastMeta ? (isEn ? lastMeta.en : lastMeta.zh) : (lastTool?.tool_name || "tool");

  return (
    <motion.div
      initial={{ opacity: 0, y: 4 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.16 }}
      className="max-w-[86%]"
    >
      <div
        className={`rounded-xl border transition-colors ${
          open
            ? "bg-[var(--card)]/70 border-[var(--border-strong)]"
            : "bg-[var(--subtle)]/75 hover:bg-[var(--subtle)] border-[var(--border)]"
        }`}
      >
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="w-full flex items-center justify-between gap-2 px-3 py-1.5 text-left cursor-pointer select-none"
        >
          <div className="flex items-center gap-2 min-w-0">
            <ChevronRight
              className={`w-3.5 h-3.5 text-[var(--text-muted)] shrink-0 transition-transform duration-150 ${
                open ? "rotate-90" : ""
              }`}
            />
            <Wrench className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
            <span className="text-[12px] font-medium text-[var(--text-primary)] shrink-0">
              {isRunning
                ? t(`正在执行 · 已完成 ${items.length} 步`, `Running · ${items.length} steps done`)
                : t(`已执行 ${items.length} 个工具步骤`, `Ran ${items.length} tool steps`)}
            </span>
            <span className="text-[11.5px] text-[var(--text-muted)] truncate">
              · {t("最近", "Latest")}: {lastLabel}
            </span>
          </div>

          <div className="flex items-center gap-1.5 shrink-0 text-[11px]">
            {errorCount > 0 ? (
              <span className="inline-flex items-center gap-1 text-rose-500 font-medium">
                <XCircle className="w-3.5 h-3.5" />
                {errorCount}
              </span>
            ) : (
              <CheckCircle2 className="w-3.5 h-3.5 text-emerald-500" />
            )}
          </div>
        </button>

        {open && (
          <div className="border-t border-[var(--border)] p-2 space-y-1.5">
            {items.map((item) => (
              <AgentToolCard key={item.id} msg={item} />
            ))}
          </div>
        )}
      </div>
    </motion.div>
  );
};
