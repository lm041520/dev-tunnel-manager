import React, { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  BookOpen,
  Sparkles,
  Save,
  X,
  Loader2,
  RefreshCw,
  FolderKanban,
  Plus,
  Trash2,
  Check,
} from "lucide-react";
import { SpringSegmented } from "./SpringSegmented";
import { ipcCall } from "../lib/ipc";
import { useI18n } from "../lib/i18n";

export type MemoryDrawerTab = "global" | "server" | "project";

interface MemoryDrawerProps {
  open: boolean;
  initialTab?: MemoryDrawerTab;
  activeProfileId?: string;
  activeProfileName?: string;
  activeProject?: string | null;
  onActiveProjectChanged?: () => void;
  onClose: () => void;
  onToast: (msg: string, isError?: boolean) => void;
}

export const MemoryDrawer: React.FC<MemoryDrawerProps> = ({
  open,
  initialTab,
  activeProfileId,
  activeProfileName,
  activeProject,
  onActiveProjectChanged,
  onClose,
  onToast,
}) => {
  const { t } = useI18n();
  const [tab, setTab] = useState<MemoryDrawerTab>("global");
  const [projects, setProjects] = useState<string[]>([]);
  const [selectedProject, setSelectedProject] = useState<string>("");
  const [creatingProject, setCreatingProject] = useState(false);
  const [newProjectName, setNewProjectName] = useState("");
  const [content, setContent] = useState("");
  const [filePath, setFilePath] = useState("");
  const [loading, setLoading] = useState(false);
  const [consolidating, setConsolidating] = useState(false);
  const [saving, setSaving] = useState(false);

  const loadProjects = async (preferred?: string) => {
    try {
      const resp = await ipcCall({ type: "list_memory_projects" });
      if (resp?.type === "memory_projects") {
        const list: string[] = resp.items ?? [];
        setProjects(list);
        const pick =
          preferred && list.includes(preferred)
            ? preferred
            : activeProject && list.includes(activeProject)
              ? activeProject
              : list[0] ?? "";
        setSelectedProject((prev) =>
          preferred ? pick : prev && list.includes(prev) ? prev : pick
        );
      }
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    if (!open) return;
    if (initialTab) setTab(initialTab);
    loadProjects();
  }, [open, initialTab]);

  const scope =
    tab === "server" && activeProfileId
      ? `server:${activeProfileId}`
      : tab === "project" && selectedProject
        ? `project:${selectedProject}`
        : tab === "project"
          ? ""
          : "global";

  const loadScope = async (targetScope: string) => {
    if (!targetScope) {
      setContent("");
      setFilePath("memory/projects/<project>.md");
      return;
    }
    setLoading(true);
    try {
      const resp = await ipcCall({ type: "get_memory", scope: targetScope });
      if (resp?.type === "memory_content") {
        setContent(resp.content);
        setFilePath(resp.path);
      } else if (resp?.type === "error") {
        onToast(resp.message, true);
      }
    } catch (e: unknown) {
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
    if (!scope) return;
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
        onToast(t("记忆已保存（已自动脱敏保护）", "Memory saved (auto-redacted)"));
        loadScope(scope);
      }
    } catch (e: unknown) {
      onToast(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const handleConsolidate = async () => {
    if (!scope) return;
    setConsolidating(true);
    try {
      const resp = await ipcCall({ type: "consolidate_memory", scope });
      if (resp?.type === "memory_content") {
        setContent(resp.content);
        setFilePath(resp.path);
        onToast(t("智能整理完成：已合并重复并压缩过时条目", "Memory consolidated"));
      } else if (resp?.type === "error") {
        onToast(resp.message, true);
      }
    } catch (e: unknown) {
      onToast(String(e), true);
    } finally {
      setConsolidating(false);
    }
  };

  const handleCreateProject = async () => {
    const clean = newProjectName.trim();
    if (!clean) return;
    try {
      const templateResp = await ipcCall({
        type: "get_memory",
        scope: `project:${clean}`,
      });
      if (templateResp?.type === "error") {
        onToast(templateResp.message, true);
        return;
      }
      const initialContent =
        templateResp?.type === "memory_content" ? templateResp.content : "";
      const saveResp = await ipcCall({
        type: "save_memory_content",
        scope: `project:${clean}`,
        content: initialContent,
      });
      if (saveResp?.type === "error") {
        onToast(saveResp.message, true);
        return;
      }
      await ipcCall({ type: "set_active_memory_project", project_id: clean });
      setNewProjectName("");
      setCreatingProject(false);
      await loadProjects(clean);
      setSelectedProject(clean);
      onActiveProjectChanged?.();
      onToast(t(`已创建并激活项目经验「${clean}」`, `Created & activated project "${clean}"`));
    } catch (e: unknown) {
      onToast(String(e), true);
    }
  };

  const handleSetActiveProject = async (proj: string | null) => {
    try {
      const resp = await ipcCall({
        type: "set_active_memory_project",
        project_id: proj,
      });
      if (resp?.type === "error") {
        onToast(resp.message, true);
      } else {
        onActiveProjectChanged?.();
        onToast(
          proj
            ? t(`已将「${proj}」设为当前活跃项目记忆`, `Active project set to "${proj}"`)
            : t("已取消激活项目记忆", "Cleared active project memory")
        );
      }
    } catch (e: unknown) {
      onToast(String(e), true);
    }
  };

  const handleDeleteProject = async (proj: string) => {
    try {
      const resp = await ipcCall({
        type: "delete_memory_project",
        project_id: proj,
      });
      if (resp?.type === "error") {
        onToast(resp.message, true);
      } else {
        onToast(t(`已删除项目记忆「${proj}」`, `Deleted project memory "${proj}"`));
        onActiveProjectChanged?.();
        await loadProjects();
      }
    } catch (e: unknown) {
      onToast(String(e), true);
    }
  };

  const byteLen = new TextEncoder().encode(content).length;
  const overBudget = byteLen > 24576;
  const isSelectedActive = !!selectedProject && activeProject === selectedProject;

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          initial={{ x: "100%", opacity: 0.7 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: "100%", opacity: 0.7 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
          className="fixed top-12 right-0 bottom-0 z-40 w-[560px] max-w-[82vw] bg-[var(--card-solid)] border-l border-[var(--border-strong)] shadow-[-16px_0_48px_rgba(0,0,0,0.14)] flex flex-col"
        >
          {/* Header */}
          <div className="px-4 py-3 border-b border-[var(--border)] flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2 min-w-0">
              <div className="w-7 h-7 rounded-lg bg-[var(--accent)]/15 text-[var(--accent)] flex items-center justify-center shrink-0">
                <BookOpen className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="text-[14px] font-semibold">
                  {t("Agent 记忆本", "Agent Memory")}
                </div>
                <div className="text-[11px] font-mono text-[var(--text-muted)] truncate max-w-[360px]">
                  {filePath || "memory/MEMORY.md"}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1 shrink-0">
              <button
                onClick={() => loadScope(scope)}
                title={t("重新读取磁盘文件", "Reload from disk")}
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
                { value: "global", label: t("全局偏好", "Global") },
                ...(activeProfileId
                  ? [
                      {
                        value: "server" as const,
                        label: activeProfileName || activeProfileId,
                      },
                    ]
                  : []),
                { value: "project", label: t("项目经验", "Projects") },
              ]}
            />
            <span
              className={`font-mono text-[11px] px-2 py-0.5 rounded-full shrink-0 ${
                overBudget
                  ? "bg-amber-500/15 text-amber-600"
                  : "nordic-subtle text-[var(--text-muted)]"
              }`}
            >
              {(byteLen / 1024).toFixed(1)} / 24 KB
            </span>
          </div>

          {/* Project Experience Selector Bar */}
          {tab === "project" && (
            <div className="px-4 py-2.5 border-b border-[var(--border)] bg-[var(--subtle)]/50 space-y-2 shrink-0">
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-1.5 flex-wrap min-w-0">
                  {projects.length === 0 ? (
                    <span className="text-[12px] text-[var(--text-muted)]">
                      {t("尚未创建项目经验记忆", "No project memories yet")}
                    </span>
                  ) : (
                    projects.map((p) => {
                      const isSel = p === selectedProject;
                      const isAct = p === activeProject;
                      return (
                        <button
                          key={p}
                          type="button"
                          onClick={() => setSelectedProject(p)}
                          className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[12px] transition cursor-pointer ${
                            isSel
                              ? "bg-[var(--accent)]/15 text-[var(--accent)] font-medium border border-[var(--accent)]/30"
                              : "bg-[var(--card-solid)] text-[var(--text-secondary)] border border-[var(--border)] hover:bg-[var(--hover)]"
                          }`}
                        >
                          <FolderKanban className="w-3 h-3 shrink-0" />
                          <span>{p}</span>
                          {isAct && (
                            <span className="w-1.5 h-1.5 rounded-full bg-emerald-500 shrink-0" title={t("当前已激活注入", "Active in Agent")} />
                          )}
                        </button>
                      );
                    })
                  )}
                </div>

                <button
                  type="button"
                  onClick={() => setCreatingProject((v) => !v)}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11.5px] font-medium bg-[var(--card-solid)] border border-[var(--border-strong)] hover:bg-[var(--hover)] transition cursor-pointer shrink-0"
                >
                  <Plus className="w-3 h-3" />
                  {t("新建项目", "New Project")}
                </button>
              </div>

              {creatingProject && (
                <div className="flex items-center gap-2">
                  <input
                    autoFocus
                    value={newProjectName}
                    onChange={(e) => setNewProjectName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleCreateProject();
                      if (e.key === "Escape") setCreatingProject(false);
                    }}
                    placeholder={t("输入项目名（如 my-app 或 电商后端）", "Project name (e.g. my-app)")}
                    className="flex-1 px-2.5 py-1.5 rounded-lg bg-[var(--card-solid)] border border-[var(--border-strong)] text-[12px] outline-none focus:border-[var(--accent)]"
                  />
                  <button
                    type="button"
                    onClick={handleCreateProject}
                    className="px-3 py-1.5 rounded-lg text-[12px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] cursor-pointer"
                  >
                    {t("创建", "Create")}
                  </button>
                </div>
              )}

              {selectedProject && (
                <div className="flex items-center justify-between gap-2 pt-0.5 text-[11.5px]">
                  <button
                    type="button"
                    onClick={() =>
                      handleSetActiveProject(isSelectedActive ? null : selectedProject)
                    }
                    className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg font-medium transition cursor-pointer ${
                      isSelectedActive
                        ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400"
                        : "bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20"
                    }`}
                  >
                    <Check className="w-3.5 h-3.5" />
                    {isSelectedActive
                      ? t("当前已激活注入 Agent（点击取消）", "Active in Agent (click to unset)")
                      : t("设为当前活跃项目（自动注入 Agent）", "Set as Active Project for Agent")}
                  </button>

                  <button
                    type="button"
                    onClick={() => handleDeleteProject(selectedProject)}
                    className="inline-flex items-center gap-1 px-2 py-1 rounded-lg text-[var(--text-muted)] hover:text-rose-600 hover:bg-rose-500/10 transition cursor-pointer"
                  >
                    <Trash2 className="w-3 h-3" />
                    {t("删除项目", "Delete")}
                  </button>
                </div>
              )}
            </div>
          )}

          {/* Editable Markdown Body */}
          <div className="flex-1 min-h-0 p-4 flex flex-col">
            {tab === "project" && !selectedProject ? (
              <div className="flex-1 flex flex-col items-center justify-center text-center gap-3 text-[var(--text-muted)]">
                <FolderKanban className="w-8 h-8 opacity-40" />
                <div className="text-[13px]">
                  {t(
                    "点击右上角「新建项目」，沉淀你的业务表结构、高频查法与排障套路",
                    'Click "New Project" above to record project schemas, query playbooks & lessons'
                  )}
                </div>
              </div>
            ) : (
              <textarea
                value={content}
                onChange={(e) => setContent(e.target.value)}
                spellCheck={false}
                className="flex-1 w-full p-3.5 rounded-xl editor-surface font-mono text-[12.5px] leading-relaxed outline-none resize-none select-text"
                placeholder={
                  tab === "project"
                    ? "## 项目概览与服务架构\n- ...\n\n## 数据模型与字段约定\n- ...\n\n## 高频查询与核对套路\n- ..."
                    : "## 用户偏好\n- [2026-12-31] ..."
                }
              />
            )}
          </div>

          {/* Footer Actions */}
          <div className="px-4 py-3 border-t border-[var(--border)] flex items-center justify-between gap-2 shrink-0">
            <button
              disabled={consolidating || loading || !scope}
              onClick={handleConsolidate}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 disabled:opacity-50 transition cursor-pointer"
            >
              {consolidating ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Sparkles className="w-3.5 h-3.5" />
              )}
              {consolidating
                ? t("智能整理中...", "Consolidating...")
                : t("智能整理去重", "Consolidate")}
            </button>

            <button
              disabled={saving || loading || !scope}
              onClick={handleSave}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-50 transition cursor-pointer"
            >
              <Save className="w-3.5 h-3.5" />
              {saving ? t("保存中...", "Saving...") : t("保存记忆", "Save")}
            </button>
          </div>
        </motion.aside>
      )}
    </AnimatePresence>
  );
};
