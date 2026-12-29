import React, { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { BookOpen, Sparkles, Save, X, Loader2, RefreshCw } from "lucide-react";
import { SpringSegmented } from "./SpringSegmented";
import { ipcCall } from "../lib/ipc";

interface MemoryDrawerProps {
  open: boolean;
  activeProfileId?: string;
  activeProfileName?: string;
  onClose: () => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export const MemoryDrawer: React.FC<MemoryDrawerProps> = ({
  open,
  activeProfileId,
  activeProfileName,
  onClose,
  onToast,
}) => {
  const [tab, setTab] = useState<"global" | "server">("global");
  const [content, setContent] = useState("");
  const [filePath, setFilePath] = useState("");
  const [loading, setLoading] = useState(false);
  const [consolidating, setConsolidating] = useState(false);
  const [saving, setSaving] = useState(false);

  const scope =
    tab === "server" && activeProfileId ? `server:${activeProfileId}` : "global";

  const loadScope = async (targetScope: string) => {
    setLoading(true);
    try {
      const resp = await ipcCall({ type: "get_memory", scope: targetScope });
      if (resp?.type === "memory_content") {
        setContent(resp.content);
        setFilePath(resp.path);
      } else if (resp?.type === "error") {
        onToast(resp.message, true);
      }
    } catch (e: any) {
      onToast(String(e), true);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (!open) return;
    loadScope(scope);
  }, [open, scope]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  const handleSave = async () => {
    setSaving(true);
    try {
      const resp = await ipcCall({
        type: "save_memory_content",
        scope,
        content,
      });
      if (resp?.type === "error") {
        onToast(resp.message, true);
      } else {
        onToast("记忆已保存（已自动脱敏保护）");
        loadScope(scope);
      }
    } catch (e: any) {
      onToast(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const handleConsolidate = async () => {
    setConsolidating(true);
    try {
      const resp = await ipcCall({ type: "consolidate_memory", scope });
      if (resp?.type === "memory_content") {
        setContent(resp.content);
        setFilePath(resp.path);
        onToast("智能整理完成：已合并重复并压缩过时条目");
      } else if (resp?.type === "error") {
        onToast(resp.message, true);
      }
    } catch (e: any) {
      onToast(String(e), true);
    } finally {
      setConsolidating(false);
    }
  };

  const byteLen = new TextEncoder().encode(content).length;
  const overBudget = byteLen > 1536;

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          initial={{ x: "100%", opacity: 0.7 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: "100%", opacity: 0.7 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
          className="fixed top-12 right-0 bottom-0 z-40 w-[520px] max-w-[75vw] bg-[var(--card-solid)] border-l border-[var(--border-strong)] shadow-[-16px_0_48px_rgba(0,0,0,0.14)] flex flex-col"
        >
          {/* Header */}
          <div className="px-4 py-3 border-b border-[var(--border)] flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2">
              <div className="w-7 h-7 rounded-lg bg-[var(--accent)]/15 text-[var(--accent)] flex items-center justify-center">
                <BookOpen className="w-4 h-4" />
              </div>
              <div>
                <div className="text-[14px] font-semibold">Agent 记忆本</div>
                <div className="text-[11px] font-mono text-[var(--text-muted)] truncate max-w-[320px]">
                  {filePath || "memory/MEMORY.md"}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1">
              <button
                onClick={() => loadScope(scope)}
                title="重新读取磁盘文件"
                className="p-1.5 rounded-lg text-[var(--text-muted)] hover:bg-[var(--hover)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
              </button>
              <button
                onClick={onClose}
                className="p-1.5 rounded-lg text-[var(--text-muted)] hover:bg-[var(--hover)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
          </div>

          {/* Scope Switcher + Budget */}
          <div className="px-4 py-2.5 border-b border-[var(--border)] flex items-center justify-between gap-2 shrink-0">
            <SpringSegmented
              id="memory-scope"
              value={tab}
              onChange={(v) => setTab(v)}
              options={[
                { value: "global", label: "全局 MEMORY.md" },
                ...(activeProfileId
                  ? [
                      {
                        value: "server" as const,
                        label: activeProfileName || activeProfileId,
                      },
                    ]
                  : []),
              ]}
            />
            <span
              className={`font-mono text-[11px] px-2 py-0.5 rounded-full ${
                overBudget
                  ? "bg-amber-500/15 text-amber-600"
                  : "nordic-subtle text-[var(--text-muted)]"
              }`}
            >
              {byteLen} / 1536 B
            </span>
          </div>

          {/* Editable Markdown Body */}
          <div className="flex-1 min-h-0 p-4 flex flex-col">
            <textarea
              value={content}
              onChange={(e) => setContent(e.target.value)}
              spellCheck={false}
              className="flex-1 w-full p-3.5 rounded-xl editor-surface font-mono text-[12.5px] leading-relaxed outline-none resize-none select-text"
              placeholder="## 用户偏好&#10;- [2026-12-29] ..."
            />
          </div>

          {/* Footer Actions */}
          <div className="px-4 py-3 border-t border-[var(--border)] flex items-center justify-between gap-2 shrink-0">
            <button
              disabled={consolidating || loading}
              onClick={handleConsolidate}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 disabled:opacity-50 transition cursor-pointer"
            >
              {consolidating ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Sparkles className="w-3.5 h-3.5" />
              )}
              {consolidating ? "智能整理中..." : "智能整理去重"}
            </button>

            <button
              disabled={saving || loading}
              onClick={handleSave}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-50 transition cursor-pointer"
            >
              <Save className="w-3.5 h-3.5" />
              {saving ? "保存中..." : "保存记忆"}
            </button>
          </div>
        </motion.aside>
      )}
    </AnimatePresence>
  );
};
