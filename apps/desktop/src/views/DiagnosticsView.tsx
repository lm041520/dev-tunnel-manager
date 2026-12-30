import React, { useState } from "react";
import { Search } from "lucide-react";
import type { DiagnosticLogEntry } from "../types";
import { formatTime } from "../lib/format";
import { useI18n } from "../lib/i18n";

interface DiagnosticsViewProps {
  logs: DiagnosticLogEntry[];
}

export const DiagnosticsView: React.FC<DiagnosticsViewProps> = ({ logs }) => {
  const { t } = useI18n();
  const [filter, setFilter] = useState("");
  const filtered = [...logs]
    .reverse()
    .filter(
      (l) =>
        !filter.trim() ||
        l.message.toLowerCase().includes(filter.toLowerCase()) ||
        l.source.toLowerCase().includes(filter.toLowerCase())
    );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h1 className="text-[19px] font-semibold tracking-tight">
            {t("实时诊断日志", "Live Diagnostics")}
          </h1>
          <p className="text-[12.5px] text-[var(--text-secondary)] mt-0.5">
            {t(
              "记录 SSH 建链、端口冲突、容器唤醒、数据同步与守护进程事件",
              "SSH sessions, port conflicts, container wake-ups, sync jobs, and daemon events"
            )}
          </p>
        </div>
        <div className="relative w-60">
          <Search className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
          <input
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={t("过滤日志关键词...", "Filter logs...")}
            className="w-full pl-8 pr-3 py-1.5 rounded-lg nordic-card text-[12.5px] outline-none"
          />
        </div>
      </div>

      <div className="nordic-card rounded-2xl p-3 font-mono text-[12px] space-y-1.5 max-h-[520px] overflow-y-auto select-text">
        {filtered.length === 0 ? (
          <div className="py-10 text-center text-[var(--text-muted)] font-sans">
            {t("暂无匹配的诊断日志", "No matching diagnostic logs")}
          </div>
        ) : (
          filtered.map((entry, idx) => {
            const levelStyle =
              entry.level === "error"
                ? "text-rose-600 bg-rose-500/12"
                : entry.level === "warn"
                  ? "text-amber-600 bg-amber-500/12"
                  : "text-blue-600 bg-blue-500/12";
            return (
              <div
                key={`${entry.timestamp}-${idx}`}
                className="flex items-start gap-2.5 px-2.5 py-1.5 rounded-lg hover:bg-[var(--hover)]/60"
              >
                <span className="text-[var(--text-muted)] shrink-0">
                  {formatTime(entry.timestamp)}
                </span>
                <span
                  className={`px-1.5 py-0.2 rounded text-[10.5px] uppercase font-semibold shrink-0 ${levelStyle}`}
                >
                  {entry.level}
                </span>
                <span className="px-1.5 py-0.2 rounded bg-[var(--subtle)] text-[var(--text-secondary)] text-[11px] shrink-0">
                  {entry.source}
                </span>
                <span className="text-[var(--text-primary)] break-all">{entry.message}</span>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
