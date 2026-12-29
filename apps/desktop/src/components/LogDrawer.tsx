import React, { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  X,
  Search,
  Copy,
  RefreshCw,
  WrapText,
  RotateCw,
  Terminal,
} from "lucide-react";

interface LogDrawerProps {
  open: boolean;
  containerName: string;
  logs: string;
  tail: number;
  onChangeTail: (tail: number) => void;
  onRefresh: () => void;
  onRestart: () => void;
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
  onClose,
  onToast,
}) => {
  const [query, setQuery] = useState("");
  const [level, setLevel] = useState<LevelFilter>("all");
  const [wrap, setWrap] = useState(true);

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

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          initial={{ x: "100%", opacity: 0.6 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: "100%", opacity: 0.6 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
          className="fixed top-12 right-0 bottom-0 z-40 w-[640px] max-w-[76vw] bg-[#14161c]/96 backdrop-blur-2xl border-l border-white/10 shadow-2xl flex flex-col text-zinc-200"
        >
          {/* Drawer Header */}
          <div className="px-4 py-3 border-b border-white/10 flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <div className="w-7 h-7 rounded-lg bg-indigo-500/20 text-indigo-400 flex items-center justify-center shrink-0">
                <Terminal className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="text-[13.5px] font-semibold text-zinc-100 truncate">
                  {containerName}
                </div>
                <div className="text-[11px] text-zinc-400 font-mono">
                  显示 {lines.length} 行 · 支持搜索 / 级别过滤 / 直接切换容器
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1">
              <button
                onClick={onRefresh}
                title="刷新日志"
                className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                <RefreshCw className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => {
                  navigator.clipboard.writeText(lines.map((l) => l.text).join("\n"));
                  onToast("已复制当前过滤后的日志");
                }}
                title="复制日志"
                className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/10 transition cursor-pointer"
              >
                <Copy className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => setWrap(!wrap)}
                title={wrap ? "关闭自动换行" : "开启自动换行"}
                className={`p-1.5 rounded-lg transition cursor-pointer ${
                  wrap
                    ? "bg-indigo-500/20 text-indigo-300"
                    : "text-zinc-400 hover:text-zinc-100 hover:bg-white/10"
                }`}
              >
                <WrapText className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={onRestart}
                title="重启此容器"
                className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[11.5px] text-amber-300 hover:bg-amber-500/15 transition cursor-pointer ml-1"
              >
                <RotateCw className="w-3 h-3" />
                重启
              </button>
              <button
                onClick={onClose}
                title="关闭 (Esc)"
                className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-white/10 transition cursor-pointer ml-1"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
          </div>

          {/* Filter Toolbar */}
          <div className="px-4 py-2.5 border-b border-white/8 bg-white/[0.02] flex flex-wrap items-center justify-between gap-2 shrink-0 text-[12px]">
            <div className="relative flex-1 min-w-[180px]">
              <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2 text-zinc-500" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="搜索日志关键字..."
                className="w-full pl-8 pr-3 py-1 rounded-lg bg-white/6 border border-white/10 text-zinc-100 placeholder:text-zinc-500 outline-none focus:border-indigo-400/60"
              />
            </div>

            <div className="flex items-center gap-1">
              {(
                [
                  ["all", "全部"],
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
                        ? "bg-rose-500/25 text-rose-300"
                        : k === "warn"
                          ? "bg-amber-500/25 text-amber-300"
                          : "bg-indigo-500/25 text-indigo-300"
                      : "text-zinc-400 hover:bg-white/8"
                  }`}
                >
                  {label}
                </button>
              ))}

              <select
                value={tail}
                onChange={(e) => onChangeTail(Number(e.target.value))}
                className="ml-1 px-2 py-1 rounded-md bg-white/6 border border-white/10 text-[11px] font-mono text-zinc-300 outline-none cursor-pointer"
              >
                <option value={50} className="bg-zinc-900">
                  50 行
                </option>
                <option value={120} className="bg-zinc-900">
                  120 行
                </option>
                <option value={300} className="bg-zinc-900">
                  300 行
                </option>
              </select>
            </div>
          </div>

          {/* Log Stream Body */}
          <div className="flex-1 min-h-0 overflow-auto p-3 font-mono text-[11.5px] leading-[1.65] select-text">
            {lines.length === 0 ? (
              <div className="py-12 text-center text-zinc-500 font-sans text-[12.5px]">
                没有匹配的日志行
              </div>
            ) : (
              lines.map((l) => (
                <div
                  key={l.num}
                  className={`flex gap-3 px-2 py-0.5 rounded hover:bg-white/[0.04] ${
                    l.isError
                      ? "bg-rose-500/10 text-rose-300"
                      : l.isWarn
                        ? "bg-amber-500/8 text-amber-200"
                        : "text-zinc-300"
                  }`}
                >
                  <span className="w-8 text-right text-zinc-600 select-none shrink-0 tabular-nums">
                    {l.num}
                  </span>
                  <span className={wrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"}>
                    {l.text}
                  </span>
                </div>
              ))
            )}
          </div>
        </motion.aside>
      )}
    </AnimatePresence>
  );
};
