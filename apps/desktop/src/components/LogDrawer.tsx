import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  X,
  Search,
  Copy,
  RefreshCw,
  WrapText,
  RotateCw,
  Terminal,
  Sparkles,
} from "lucide-react";
import { useI18n } from "../lib/i18n";
import { SelectionPopover } from "./SelectionPopover";

export interface LogQuotePayload {
  source: string;
  content: string;
  lineCount: number;
}

interface LogDrawerProps {
  open: boolean;
  containerName: string;
  logs: string;
  tail: number;
  onChangeTail: (tail: number) => void;
  onRefresh: () => void;
  onRestart: () => void;
  onQuoteToAgent: (quote: LogQuotePayload) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}

type LevelFilter = "all" | "warn" | "error";

export const LogDrawer: React.FC<LogDrawerProps> = ({
  open,
  containerName,
  logs,
  tail,
  onChangeTail,
  onRefresh,
  onRestart,
  onQuoteToAgent,
  onClose,
  onToast,
}) => {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  const [level, setLevel] = useState<LevelFilter>("all");
  const [wrap, setWrap] = useState(true);
  const [autoScroll, setAutoScroll] = useState(true);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; selected: string } | null>(null);
  const logBodyRef = useRef<HTMLDivElement>(null);
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!ctxMenu) return;
    const close = () => setCtxMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [ctxMenu]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  const lines = useMemo(() => {
    const raw = logs ? logs.split(/\r?\n/) : [];
    return raw
      .map((text, i) => {
        const upper = text.toUpperCase();
        const isError =
          upper.includes("ERROR") || upper.includes("FATAL") || upper.includes("PANIC");
        const isWarn = !isError && upper.includes("WARN");
        return { num: i + 1, text, isError, isWarn };
      })
      .filter((line) => {
        if (level === "error" && !line.isError) return false;
        if (level === "warn" && !line.isWarn && !line.isError) return false;
        if (query.trim() && !line.text.toLowerCase().includes(query.toLowerCase())) {
          return false;
        }
        return true;
      });
  }, [logs, level, query]);

  // Auto-scroll to the latest log lines whenever the drawer opens or logs refresh
  useEffect(() => {
    if (!open || !autoScroll) return;
    const raf = requestAnimationFrame(() => {
      endRef.current?.scrollIntoView({ behavior: "auto" });
    });
    return () => cancelAnimationFrame(raf);
  }, [open, containerName, logs, lines.length, autoScroll]);

  const handleAskAgent = (overrideSelected?: string) => {
    const selected =
      overrideSelected !== undefined
        ? overrideSelected
        : (window.getSelection()?.toString().trim() ?? "");
    const excerpt = selected
      ? selected
      : (() => {
          const errorLines = lines.filter((l) => l.isError);
          const src = errorLines.length > 0 ? errorLines.slice(-30) : lines.slice(-40);
          return src.map((l) => l.text).join("\n");
        })();
    const trimmed = excerpt.slice(0, 3500).trim();
    const lineCount = trimmed ? trimmed.split(/\r?\n/).length : 0;
    setCtxMenu(null);
    onClose();
    onQuoteToAgent({
      source: containerName,
      content: trimmed,
      lineCount,
    });
  };

  return (
    <AnimatePresence>
      {open && (
        <>
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={onClose}
            className="fixed inset-0 bg-black/25 backdrop-blur-[2px] z-40"
          />
          <motion.aside
            initial={{ x: "100%" }}
            animate={{ x: 0 }}
            exit={{ x: "100%" }}
            transition={{ type: "spring", stiffness: 380, damping: 36 }}
            className="fixed top-0 right-0 bottom-0 z-50 w-[640px] max-w-[90vw] bg-white dark:bg-[#14171f] border-l border-[var(--border-strong)] shadow-2xl flex flex-col text-[var(--text-primary)]"
          >
            {/* Drawer Header */}
            <div className="px-4 py-3 border-b border-[var(--border)] bg-white dark:bg-[#14171f] flex items-center justify-between gap-2 shrink-0">
              <div className="flex items-center gap-2 min-w-0">
                <div className="w-7 h-7 rounded-lg bg-[var(--accent)]/12 text-[var(--accent)] flex items-center justify-center shrink-0">
                  <Terminal className="w-4 h-4" />
                </div>
                <div className="min-w-0">
                  <div className="text-[14px] font-semibold truncate">{containerName}</div>
                  <div className="text-[11px] text-[var(--text-muted)] font-mono">
                    {t(`显示 ${lines.length} 行 · 选中日志可精准问 Agent`, `${lines.length} lines · Select text to ask Agent`)}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-1 shrink-0">
                <button
                  onClick={() => handleAskAgent()}
                  title={t("带选中日志（或最新报错）直接向 Agent 提问", "Send selected or recent logs to Ops Agent")}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 transition cursor-pointer mr-1"
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  {t("问 Agent", "Ask Agent")}
                </button>
                <button
                  onClick={onRefresh}
                  title={t("刷新日志", "Refresh")}
                  className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
                >
                  <RefreshCw className="w-3.5 h-3.5" />
                </button>
                <button
                  onClick={() => {
                    navigator.clipboard.writeText(lines.map((l) => l.text).join("\n"));
                    onToast(t("已复制当前过滤后的日志", "Copied filtered logs"));
                  }}
                  title={t("复制日志", "Copy")}
                  className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
                <button
                  onClick={() => setWrap(!wrap)}
                  title={wrap ? t("关闭自动换行", "Disable wrap") : t("开启自动换行", "Enable wrap")}
                  className={`p-1.5 rounded-lg transition cursor-pointer ${
                    wrap
                      ? "bg-[var(--accent)]/12 text-[var(--accent)]"
                      : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                  }`}
                >
                  <WrapText className="w-3.5 h-3.5" />
                </button>
                <button
                  onClick={onRestart}
                  title={t("重启此容器", "Restart container")}
                  className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11.5px] text-amber-600 dark:text-amber-400 hover:bg-amber-500/12 transition cursor-pointer"
                >
                  <RotateCw className="w-3 h-3" />
                  {t("重启", "Restart")}
                </button>
                <button
                  onClick={onClose}
                  title={t("关闭 (Esc)", "Close (Esc)")}
                  className="p-1.5 rounded-lg text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>

            {/* Filter Toolbar */}
            <div className="px-4 py-2 border-b border-[var(--border)] bg-zinc-50 dark:bg-[#1a1e28] flex flex-wrap items-center justify-between gap-2 shrink-0 text-[12px]">
              <div className="relative flex-1 min-w-[160px]">
                <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
                <input
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={t("搜索日志关键字...", "Filter logs...")}
                  className="w-full pl-8 pr-3 py-1 rounded-lg bg-white dark:bg-[#11141c] border border-[var(--border)] outline-none focus:border-[var(--accent)]/60"
                />
              </div>

              <div className="flex items-center gap-1.5">
                {(
                  [
                    ["all", t("全部", "All")],
                    ["warn", "WARN+"],
                    ["error", "ERROR"],
                  ] as const
                ).map(([k, label]) => (
                  <button
                    key={k}
                    onClick={() => setLevel(k)}
                    className={`px-2 py-1 rounded-md text-[11px] font-medium transition cursor-pointer ${
                      level === k
                        ? k === "error"
                          ? "bg-rose-500/15 text-rose-600 dark:text-rose-300"
                          : k === "warn"
                            ? "bg-amber-500/15 text-amber-700 dark:text-amber-300"
                            : "bg-[var(--accent)]/15 text-[var(--accent)]"
                        : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
                    }`}
                  >
                    {label}
                  </button>
                ))}

                <select
                  value={tail}
                  onChange={(e) => onChangeTail(Number(e.target.value))}
                  className="px-2 py-1 rounded-md bg-white dark:bg-[#11141c] border border-[var(--border)] text-[11px] font-mono text-[var(--text-secondary)] outline-none cursor-pointer"
                >
                  <option value={50}>{t("50 行", "50 lines")}</option>
                  <option value={120}>{t("120 行", "120 lines")}</option>
                  <option value={300}>{t("300 行", "300 lines")}</option>
                </select>

                <label className="inline-flex items-center gap-1 text-[11px] text-[var(--text-secondary)] cursor-pointer ml-0.5 shrink-0">
                  <input
                    type="checkbox"
                    checked={autoScroll}
                    onChange={(e) => setAutoScroll(e.target.checked)}
                  />
                  {t("滚底", "Tail")}
                </label>
              </div>
            </div>

            {/* Log Stream Body (supports floating selection popover & right-click -> Ask Agent) */}
            <div
              ref={logBodyRef}
              onContextMenu={(e) => {
                e.preventDefault();
                const sel = window.getSelection()?.toString().trim() ?? "";
                const x = Math.min(e.clientX, window.innerWidth - 210);
                const y = Math.min(e.clientY, window.innerHeight - 110);
                setCtxMenu({ x, y, selected: sel });
              }}
              className="flex-1 min-h-0 overflow-auto p-3 font-mono text-[11.5px] leading-[1.65] select-text bg-[#f8fafc] dark:bg-[#0e1117]"
            >
              {lines.length === 0 ? (
                <div className="py-12 text-center text-[var(--text-muted)] font-sans text-[12.5px]">
                  {t("没有匹配的日志行", "No matching log lines")}
                </div>
              ) : (
                lines.map((l) => (
                  <div
                    key={l.num}
                    className={`flex gap-3 px-2 py-0.5 rounded hover:bg-black/[0.03] dark:hover:bg-white/[0.04] ${
                      l.isError
                        ? "bg-rose-500/10 text-rose-700 dark:text-rose-300"
                        : l.isWarn
                          ? "bg-amber-500/10 text-amber-700 dark:text-amber-200"
                          : "text-slate-700 dark:text-zinc-300"
                    }`}
                  >
                    <span className="w-8 text-right text-zinc-400 dark:text-zinc-600 select-none shrink-0 tabular-nums">
                      {l.num}
                    </span>
                    <span className={wrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"}>
                      {l.text}
                    </span>
                  </div>
                ))
              )}
              <div ref={endRef} />
            </div>

            <SelectionPopover
              containerRef={logBodyRef}
              actionLabel={t("问 Agent", "Ask Agent")}
              onAction={(selectedText) => handleAskAgent(selectedText)}
              onCopy={() => onToast(t("已复制选中日志", "Copied selection"))}
            />

            {/* Right-Click Context Menu */}
            {ctxMenu && (
              <div
                style={{ left: ctxMenu.x, top: ctxMenu.y }}
                onClick={(e) => e.stopPropagation()}
                className="fixed z-[70] w-48 rounded-xl bg-white dark:bg-[#1a1f2b] border border-[var(--border-strong)] shadow-2xl p-1 text-[12px]"
              >
                <button
                  onClick={() => handleAskAgent(ctxMenu.selected)}
                  className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-left text-[var(--accent)] font-medium hover:bg-[var(--accent)]/10 transition cursor-pointer"
                >
                  <Sparkles className="w-3.5 h-3.5 shrink-0" />
                  <span>
                    {ctxMenu.selected
                      ? t("问 Agent（选中日志）", "Ask Agent (Selection)")
                      : t("问 Agent（最近日志）", "Ask Agent (Recent)")}
                  </span>
                </button>
                {ctxMenu.selected && (
                  <button
                    onClick={() => {
                      navigator.clipboard.writeText(ctxMenu.selected);
                      onToast(t("已复制选中日志", "Copied selection"));
                      setCtxMenu(null);
                    }}
                    className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-left text-[var(--text-primary)] hover:bg-[var(--hover)] transition cursor-pointer"
                  >
                    <Copy className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
                    <span>{t("复制选中文本", "Copy Selection")}</span>
                  </button>
                )}
              </div>
            )}
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  );
};
