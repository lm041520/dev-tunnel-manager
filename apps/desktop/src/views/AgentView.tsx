import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import {
  Sparkles,
  SlidersHorizontal,
  Trash2,
  Send,
  Zap,
  Loader2,
  Plus,
  History,
  MessageSquare,
  BookOpen,
  ImagePlus,
  X,
  AtSign,
  Box,
  Cpu,
  Plug,
  ChevronRight,
  FolderGit2,
  Quote,
  ArrowDown,
  Square,
} from "lucide-react";
import type {
  AgentChatMessage,
  AgentConfig,
  AgentSessionSummary,
  AgentTokenUsage,
  ContainerInfo,
  DbKind,
  LocalServiceConfig,
  TunnelRule,
} from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";
import { AgentToolGroup } from "../components/AgentToolCard";
import { AgentMarkdown } from "../components/AgentMarkdown";
import { SelectionPopover } from "../components/SelectionPopover";
import { useI18n } from "../lib/i18n";

export interface AgentQuotedLog {
  id: string;
  source: string;
  content: string;
  lineCount: number;
}

interface AgentViewProps {
  agentConfig: AgentConfig;
  sessions: AgentSessionSummary[];
  activeSessionId?: string | null;
  messages: AgentChatMessage[];
  busy: boolean;
  usage?: AgentTokenUsage;
  activeProfileId?: string;
  containers: ContainerInfo[];
  containerGroupOverrides?: Record<string, string>;
  localServices: LocalServiceConfig[];
  tunnels: TunnelRule[];
  quotedLogs: AgentQuotedLog[];
  onAddQuote: (quote: { source: string; content: string; lineCount: number }) => void;
  onRemoveQuote: (id: string) => void;
  onClearQuotes: () => void;
  onSend: (profileId: string | undefined, message: string, images?: string[]) => void;
  onCancel: () => void;
  onNewSession: (profileId: string | undefined) => void;
  onSelectSession: (sessionId: string) => void;
  onDeleteSession: (sessionId: string) => void;
  onOpenMemory: (tab?: "global" | "server" | "project") => void;
  onOpenInDbConsole?: (dbKind: DbKind, query: string) => void;
  onClear: () => void;
  onSaveConfig: (config: AgentConfig, apiKey?: string) => void;
  onTestConnection: (baseUrl: string, model: string, apiKeyOverride?: string) => void;
}

interface MentionItem {
  kind: "container" | "service" | "tunnel";
  label: string;
  sub: string;
  insertText: string;
}

async function compressImageFile(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("read failed"));
    reader.onload = () => {
      const dataUrl = String(reader.result ?? "");
      const img = new Image();
      img.onerror = () => resolve(dataUrl);
      img.onload = () => {
        const maxDim = 1400;
        let { width, height } = img;
        if (width > maxDim || height > maxDim) {
          const scale = maxDim / Math.max(width, height);
          width = Math.round(width * scale);
          height = Math.round(height * scale);
        }
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext("2d");
        if (!ctx) return resolve(dataUrl);
        ctx.drawImage(img, 0, 0, width, height);
        resolve(canvas.toDataURL("image/jpeg", 0.82));
      };
      img.src = dataUrl;
    };
    reader.readAsDataURL(file);
  });
}

const QUICK_PROMPTS_ZH = [
  "检查云端服务器内存水位和 Docker 容器健康状况",
  "列出当前所有 SSH 隧道状态，检查是否有异常或未就绪服务",
  "检查远端 Docker 磁盘占用，看看有哪些缓存可以安全清理",
  "运行一次开发环境一键自检并告诉我需要修复什么",
];

const QUICK_PROMPTS_EN = [
  "Check cloud server memory usage and Docker container health",
  "List all SSH tunnel statuses and flag any unhealthy services",
  "Inspect remote Docker disk usage and show safe-to-prune caches",
  "Run a preflight doctor check and tell me what needs fixing",
];

export const AgentView: React.FC<AgentViewProps> = ({
  agentConfig,
  sessions,
  activeSessionId,
  messages,
  busy,
  usage,
  activeProfileId,
  containers,
  containerGroupOverrides = {},
  localServices,
  tunnels,
  quotedLogs,
  onAddQuote,
  onRemoveQuote,
  onClearQuotes,
  onSend,
  onCancel,
  onNewSession,
  onSelectSession,
  onDeleteSession,
  onOpenMemory,
  onOpenInDbConsole,
  onClear,
  onSaveConfig,
  onTestConnection,
}) => {
  const { isEn, t } = useI18n();
  const quickPrompts = isEn ? QUICK_PROMPTS_EN : QUICK_PROMPTS_ZH;
  const [draft, setDraft] = useState("");
  const [attachedImages, setAttachedImages] = useState<string[]>([]);
  const [mentionIdx, setMentionIdx] = useState(0);
  const [cascaderPane, setCascaderPane] = useState<"left" | "right">("left");
  const [cascaderLeftIdx, setCascaderLeftIdx] = useState(0);
  const [cascaderRightIdx, setCascaderRightIdx] = useState(0);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [baseUrl, setBaseUrl] = useState(agentConfig.base_url);
  const [model, setModel] = useState(agentConfig.model);
  const [apiKey, setApiKey] = useState("");
  const [maxSteps, setMaxSteps] = useState(String(agentConfig.max_tool_steps));
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const pinnedToBottomRef = useRef(true);
  const [showScrollBottom, setShowScrollBottom] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  const scrollToBottom = (smooth = false) => {
    const el = scrollRef.current;
    if (!el) return;
    pinnedToBottomRef.current = true;
    setShowScrollBottom(false);
    if (smooth) {
      el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
    } else {
      el.scrollTop = el.scrollHeight;
    }
  };

  const mentionCategories = useMemo(() => {
    const cats: { key: string; label: string; kind: "container" | "service" | "tunnel"; items: MentionItem[] }[] = [];
    const byGroup = new Map<string, MentionItem[]>();
    for (const c of containers) {
      const grp = containerGroupOverrides[c.name] || c.project?.trim() || t("独立容器", "Standalone");
      const arr = byGroup.get(grp) ?? [];
      arr.push({
        kind: "container",
        label: c.name,
        sub: c.state === "running" ? t("运行中", "running") : t("已停止", "stopped"),
        insertText: `@${c.name} `,
      });
      byGroup.set(grp, arr);
    }
    for (const [grp, items] of byGroup.entries()) {
      cats.push({
        key: `docker:${grp}`,
        label: `${t("容器", "Docker")} · ${grp}`,
        kind: "container",
        items,
      });
    }
    if (localServices.length > 0) {
      cats.push({
        key: "local",
        label: t("本地服务", "Local Services"),
        kind: "service",
        items: localServices.map((s) => ({
          kind: "service",
          label: s.name,
          sub: s.port ? `:${s.port}` : s.group || t("本地", "local"),
          insertText: `@${s.name} `,
        })),
      });
    }
    if (tunnels.length > 0) {
      cats.push({
        key: "tunnels",
        label: t("SSH 隧道", "SSH Tunnels"),
        kind: "tunnel",
        items: tunnels.map((r) => ({
          kind: "tunnel",
          label: r.name,
          sub: `:${r.local_port}`,
          insertText: `@${r.name} `,
        })),
      });
    }
    return cats;
  }, [containers, containerGroupOverrides, localServices, tunnels, t]);

  const allMentions = useMemo<MentionItem[]>(
    () => mentionCategories.flatMap((c) => c.items),
    [mentionCategories]
  );

  // Detect active @mention query at the end of draft
  const activeMentionMatch = useMemo(() => {
    const m = draft.match(/(?:^|\s)@([^\s@]*)$/);
    return m ? { query: m[1], full: m[0] } : null;
  }, [draft]);

  const filteredMentions = useMemo(() => {
    if (!activeMentionMatch) return [];
    const q = activeMentionMatch.query.toLowerCase();
    return allMentions
      .filter((item) => !q || item.label.toLowerCase().includes(q))
      .slice(0, 8);
  }, [activeMentionMatch, allMentions]);

  useEffect(() => {
    setMentionIdx(0);
    setCascaderPane("left");
    setCascaderLeftIdx(0);
    setCascaderRightIdx(0);
  }, [activeMentionMatch?.query]);

  const selectMention = (item: MentionItem) => {
    if (!activeMentionMatch) return;
    const prefixLen = draft.length - activeMentionMatch.full.length;
    const leadingSpace = activeMentionMatch.full.startsWith(" ") ? " " : "";
    setDraft(draft.slice(0, prefixLen) + leadingSpace + item.insertText);
    inputRef.current?.focus();
  };

  const addImageFiles = async (files: Iterable<Blob>) => {
    const next: string[] = [];
    for (const f of files) {
      if (attachedImages.length + next.length >= 4) break;
      try {
        next.push(await compressImageFile(f));
      } catch {
        // ignore invalid image
      }
    }
    if (next.length > 0) {
      setAttachedImages((prev) => [...prev, ...next].slice(0, 4));
    }
  };

  const handlePaste = async (e: React.ClipboardEvent) => {
    const items = Array.from(e.clipboardData?.items ?? []);
    const imgFiles: Blob[] = [];
    for (const it of items) {
      if (it.type.startsWith("image/")) {
        const f = it.getAsFile();
        if (f) imgFiles.push(f);
      }
    }
    if (imgFiles.length > 0) {
      e.preventDefault();
      await addImageFiles(imgFiles);
    }
  };

  useEffect(() => {
    if (!pinnedToBottomRef.current) return;
    const raf = requestAnimationFrame(() => {
      if (scrollRef.current) {
        scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [messages.length, busy, activeSessionId]);

  useEffect(() => {
    const content = contentRef.current;
    if (!content) return;
    const ro = new ResizeObserver(() => {
      if (pinnedToBottomRef.current && scrollRef.current) {
        scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      }
    });
    ro.observe(content);
    return () => ro.disconnect();
  }, [messages.length === 0]);

  const groupedTranscript = useMemo(() => {
    const out: (
      | { kind: "message"; msg: AgentChatMessage }
      | { kind: "tools"; id: string; items: AgentChatMessage[] }
    )[] = [];
    for (const msg of messages) {
      if (msg.role === "tool") {
        const last = out[out.length - 1];
        if (last && last.kind === "tools") {
          last.items.push(msg);
        } else {
          out.push({ kind: "tools", id: `tools-${msg.id}`, items: [msg] });
        }
      } else {
        out.push({ kind: "message", msg });
      }
    }
    return out;
  }, [messages]);

  const openSettings = () => {
    setBaseUrl(agentConfig.base_url);
    setModel(agentConfig.model);
    setApiKey("");
    setMaxSteps(String(agentConfig.max_tool_steps));
    setSettingsOpen(true);
  };

  const isReady =
    !!agentConfig.api_key_secret_ref ||
    agentConfig.base_url.includes("localhost") ||
    agentConfig.base_url.includes("127.0.0.1");

  useEffect(() => {
    if (quotedLogs.length > 0) {
      inputRef.current?.focus();
    }
  }, [quotedLogs.length]);

  const handleSend = () => {
    const trimmed = draft.trim();
    if ((!trimmed && attachedImages.length === 0 && quotedLogs.length === 0) || busy) return;
    const imgs = attachedImages;
    const quotesBlock = quotedLogs
      .map((q) => `[引用 · ${q.source} (${q.lineCount} 行)]\n\`\`\`\n${q.content}\n\`\`\``)
      .join("\n\n");
    const finalMessage = [trimmed, quotesBlock].filter(Boolean).join("\n\n");
    setDraft("");
    setAttachedImages([]);
    if (quotedLogs.length > 0) onClearQuotes();
    pinnedToBottomRef.current = true;
    setShowScrollBottom(false);
    onSend(activeProfileId, finalMessage, imgs);
  };

  return (
    <div className="flex flex-col h-full gap-3.5">
      {/* Minimal Header with Status, Project Badge, Token Usage & Session Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-2 flex-wrap">
          <span
            title={`${t("当前模型", "Model")}: ${agentConfig.model}`}
            className={`text-[11px] px-2.5 py-0.5 rounded-full font-medium ${
              isReady
                ? "bg-emerald-500/12 text-emerald-600"
                : "bg-amber-500/12 text-amber-600"
            }`}
          >
            ● {isReady ? t("已就绪", "Ready") : t("待配置", "Setup Required")}
          </span>
          {agentConfig.active_project && (
            <button
              type="button"
              onClick={() => onOpenMemory("project")}
              title={t("点击切换或编辑当前活跃项目经验记忆", "Switch or edit active project memory")}
              className="inline-flex items-center gap-1 text-[11px] px-2.5 py-0.5 rounded-full bg-[var(--accent)]/12 text-[var(--accent)] hover:bg-[var(--accent)]/20 font-medium transition cursor-pointer"
            >
              <FolderGit2 className="w-3 h-3" />
              <span>{agentConfig.active_project}</span>
            </button>
          )}
          {usage && usage.total_tokens > 0 && (() => {
            const fmtTok = (n: number) =>
              n >= 1000 ? `${(n / 1000).toFixed(1)}k` : String(n);
            const hitPct =
              usage.prompt_tokens > 0
                ? Math.round((usage.cached_tokens / usage.prompt_tokens) * 100)
                : 0;
            return (
              <span
                title={t(
                  `本会话累计 (${usage.requests} 次请求)\n输入: ${usage.prompt_tokens.toLocaleString()} | 缓存命中: ${usage.cached_tokens.toLocaleString()} (${hitPct}%) | 输出: ${usage.completion_tokens.toLocaleString()}`,
                  `Session total (${usage.requests} calls)\nPrompt: ${usage.prompt_tokens.toLocaleString()} | Cached: ${usage.cached_tokens.toLocaleString()} (${hitPct}%) | Completion: ${usage.completion_tokens.toLocaleString()}`
                )}
                className="inline-flex items-center gap-1 font-mono text-[11px] px-2.5 py-0.5 rounded-full bg-[var(--subtle)] text-[var(--text-secondary)] border border-[var(--border)]"
              >
                <Zap className="w-3 h-3 text-amber-500" />
                <span>{fmtTok(usage.total_tokens)} tok</span>
                {usage.cached_tokens > 0 && (
                  <span className="text-emerald-600 dark:text-emerald-400">
                    · {t("命中", "hit")} {hitPct}%
                  </span>
                )}
              </span>
            );
          })()}
        </div>

        <div className="flex items-center gap-1.5 relative">
          <button
            onClick={() => {
              onNewSession(activeProfileId);
              setHistoryOpen(false);
            }}
            className="nordic-card inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
          >
            <Plus className="w-3.5 h-3.5" />
            {t("新对话", "New Chat")}
          </button>

          <button
            onClick={() => setHistoryOpen(!historyOpen)}
            className={`nordic-card inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] transition cursor-pointer ${
              historyOpen ? "text-[var(--accent)] border-[var(--accent)]/40" : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
            }`}
          >
            <History className="w-3.5 h-3.5" />
            {t("历史", "History")} ({sessions.length})
          </button>

          <button
            onClick={() => {
              setHistoryOpen(false);
              onOpenMemory();
            }}
            className="nordic-card inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] font-medium text-[var(--accent)] hover:bg-[var(--accent)]/10 transition cursor-pointer"
          >
            <BookOpen className="w-3.5 h-3.5" />
            {t("记忆本", "Memory")}
          </button>

          {messages.length > 0 && (
            <button
              onClick={onClear}
              className="nordic-card inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
              {t("清空", "Clear")}
            </button>
          )}
          <button
            onClick={openSettings}
            className="nordic-card inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
          >
            <SlidersHorizontal className="w-3.5 h-3.5" />
            {t("API 配置", "API Settings")}
          </button>

          {/* Historical Sessions Popover */}
          {historyOpen && (
            <div className="absolute right-0 top-10 z-30 w-72 bg-[var(--card-solid)] border border-[var(--border-strong)] rounded-2xl p-2 shadow-2xl space-y-1 max-h-[320px] overflow-y-auto">
              <div className="px-2.5 py-1 text-[11px] font-medium text-[var(--text-muted)]">
                本地会话历史 (SQLite)
              </div>
              {sessions.length === 0 ? (
                <div className="py-5 text-center text-[12px] text-[var(--text-muted)]">
                  暂无历史会话
                </div>
              ) : (
                sessions.map((s) => {
                  const active = s.id === activeSessionId;
                  return (
                    <div
                      key={s.id}
                      className={`group flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-[12px] transition ${
                        active ? "bg-[var(--accent)]/12 text-[var(--accent)] font-medium" : "hover:bg-[var(--hover)]"
                      }`}
                    >
                      <button
                        onClick={() => {
                          onSelectSession(s.id);
                          setHistoryOpen(false);
                        }}
                        className="flex-1 flex items-center gap-2 min-w-0 text-left cursor-pointer"
                      >
                        <MessageSquare className="w-3.5 h-3.5 shrink-0 opacity-70" />
                        <span className="truncate">{s.title}</span>
                      </button>
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          onDeleteSession(s.id);
                        }}
                        title="删除会话"
                        className="opacity-0 group-hover:opacity-100 p-1 rounded text-[var(--text-muted)] hover:text-rose-500 cursor-pointer"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </div>
      </div>

      {/* Chat Transcript */}
      <div className="relative flex-1 min-h-0 flex flex-col">
        <div
          ref={scrollRef}
          onScroll={() => {
            const el = scrollRef.current;
            if (!el) return;
            const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
            const nearBottom = dist < 72;
            pinnedToBottomRef.current = nearBottom;
            setShowScrollBottom(!nearBottom && el.scrollHeight > el.clientHeight + 120);
          }}
          className="nordic-card rounded-2xl p-4 flex-1 min-h-0 overflow-y-auto select-text"
        >
        {messages.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center py-8 space-y-4">
            <div className="w-12 h-12 rounded-2xl bg-[var(--accent)]/12 text-[var(--accent)] flex items-center justify-center">
              <Sparkles className="w-6 h-6" />
            </div>
            <div>
              <h2 className="text-[15px] font-semibold">
                {t("有什么可以帮你诊断或操作的？", "How can I help diagnose or operate?")}
              </h2>
              <p className="text-[12.5px] text-[var(--text-muted)] mt-1">
                {t("点击下方快捷指令，或直接输入自然语言问题", "Pick a quick prompt below or type a natural-language request")}
              </p>
            </div>
            <div className="grid grid-cols-2 gap-3 max-w-[620px] w-full pt-2">
              {quickPrompts.map((prompt) => (
                <SpotlightCard key={prompt} hoverLift className="p-0">
                  <button
                    onClick={() => onSend(activeProfileId, prompt)}
                    className="w-full h-full text-left px-4 py-3 text-[12.5px] text-[var(--text-primary)] cursor-pointer leading-relaxed"
                  >
                    {prompt}
                  </button>
                </SpotlightCard>
              ))}
            </div>
          </div>
        ) : (
          <div ref={contentRef} className="space-y-3">
            {groupedTranscript.map((entry, idx) => {
              if (entry.kind === "tools") {
                const isLast = idx === groupedTranscript.length - 1;
                return (
                  <AgentToolGroup
                    key={entry.id}
                    items={entry.items}
                    isRunning={busy && isLast}
                  />
                );
              }
              const msg = entry.msg;
              if (msg.role === "user") {
                const quoteMatch = msg.content.match(/\[(?:引用日志|引用) · ([^\]]+)\]/);
                const quoteSplit = quoteMatch?.index ?? -1;
                const mainText =
                  quoteSplit >= 0 ? msg.content.slice(0, quoteSplit).trim() : msg.content;
                const quotePart = quoteSplit >= 0 ? msg.content.slice(quoteSplit).trim() : "";
                const quoteHeader = quoteMatch?.[1];
                const quoteCode = quotePart
                  .replace(/^\[(?:引用日志|引用) · [^\]]+\]\s*```[^\n]*\n?/, "")
                  .replace(/```\s*$/, "");
                return (
                  <motion.div
                    key={msg.id}
                    initial={{ opacity: 0, y: 8 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ type: "spring", stiffness: 420, damping: 32 }}
                    className="flex justify-end"
                  >
                    <div className="max-w-[75%] space-y-2 flex flex-col items-end">
                      {quoteHeader && (
                        <details className="w-full rounded-xl bg-[var(--subtle)] border border-[var(--border)] px-3 py-1.5 text-[11.5px] text-[var(--text-secondary)]">
                          <summary className="flex items-center gap-1.5 cursor-pointer select-none font-medium text-[var(--accent)]">
                            <Quote className="w-3 h-3 shrink-0" />
                            <span className="truncate">{quoteHeader}</span>
                          </summary>
                          <pre className="mt-1.5 font-mono text-[11px] text-[var(--text-secondary)] whitespace-pre-wrap break-all max-h-[180px] overflow-auto">
                            {quoteCode}
                          </pre>
                        </details>
                      )}
                      {mainText && (
                        <div className="px-4 py-2.5 rounded-2xl rounded-br-md bg-gradient-to-br from-[#4f6cf5] to-[#6366f1] text-white text-[13.5px] leading-relaxed shadow-[0_4px_14px_rgba(99,102,241,0.28)] whitespace-pre-wrap break-words">
                          {mainText}
                        </div>
                      )}
                    </div>
                  </motion.div>
                );
              }
              return (
                <motion.div
                  key={msg.id}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ type: "spring", stiffness: 420, damping: 32 }}
                  className="flex justify-start min-w-0"
                >
                  <div className="max-w-[94%] min-w-0 overflow-hidden px-1 py-1 agent-md">
                    <AgentMarkdown
                      content={msg.content}
                      onOpenInDbConsole={onOpenInDbConsole}
                    />
                  </div>
                </motion.div>
              );
            })}
            {busy && (
              <div className="flex items-center gap-2 text-[12.5px] text-[var(--text-muted)] px-1">
                <Loader2 className="w-4 h-4 animate-spin text-[var(--accent)]" />
                <span>{t("Agent 正在调用白名单工具分析中...", "Agent is running whitelisted diagnostic tools...")}</span>
              </div>
            )}
          </div>
        )}
        </div>

        {showScrollBottom && (
          <button
            type="button"
            onClick={() => scrollToBottom(true)}
            className="absolute bottom-3 right-4 z-20 inline-flex items-center gap-1 px-3 py-1.5 rounded-full bg-white/95 dark:bg-[#1d2230]/95 border border-[var(--border-strong)] shadow-lg text-[11.5px] font-medium text-[var(--text-primary)] hover:text-[var(--accent)] transition cursor-pointer"
          >
            <ArrowDown className="w-3.5 h-3.5" />
            {t("回到底部", "Latest")}
          </button>
        )}
      </div>

      <SelectionPopover
        containerRef={scrollRef}
        actionLabel={t("引用", "Quote")}
        shortcutHint="Ctrl+L"
        enableCtrlL
        onAction={(selectedText) => {
          const trimmed = selectedText.slice(0, 3500).trim();
          if (!trimmed) return;
          const lineCount = trimmed.split(/\r?\n/).length;
          onAddQuote({
            source: t("Agent 回复", "Agent Reply"),
            content: trimmed,
            lineCount,
          });
          inputRef.current?.focus();
        }}
      />

      {/* Bottom Input with @ Mention Popover & Clipboard Screenshot Support */}
      <div className="relative shrink-0">
        {activeMentionMatch &&
          (activeMentionMatch.query.length === 0 ? (
            mentionCategories.length > 0 && (
              <div className="absolute left-0 right-0 bottom-full mb-2 z-30 bg-white dark:bg-[#181c26] border border-[var(--border-strong)] rounded-2xl shadow-2xl overflow-hidden grid grid-cols-[210px_1fr] h-[236px]">
                {/* Left Column: Categories (fixed height prevents jitter; supports ↑↓→ + hover) */}
                <div className="border-r border-[var(--border)] p-1.5 overflow-y-auto space-y-0.5 bg-zinc-50/80 dark:bg-white/[0.02]">
                  <div className="px-2 py-1 text-[10.5px] font-medium text-[var(--text-muted)]">
                    {t("↑↓←→ 选择 · 打字搜索", "↑↓←→ navigate · type to filter")}
                  </div>
                  {mentionCategories.map((cat, idx) => {
                    const safeLeft = Math.min(cascaderLeftIdx, mentionCategories.length - 1);
                    const isActive = safeLeft === idx;
                    return (
                      <button
                        key={cat.key}
                        type="button"
                        onMouseEnter={() => {
                          setCascaderLeftIdx(idx);
                          setCascaderPane("left");
                          setCascaderRightIdx(0);
                        }}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          setCascaderLeftIdx(idx);
                          setCascaderPane("right");
                          setCascaderRightIdx(0);
                        }}
                        className={`w-full flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-xl text-[12px] transition cursor-pointer ${
                          isActive
                            ? cascaderPane === "left"
                              ? "bg-[var(--accent)]/15 text-[var(--accent)] font-semibold"
                              : "bg-[var(--accent)]/8 text-[var(--accent)] font-medium"
                            : "text-[var(--text-primary)] hover:bg-[var(--hover)]"
                        }`}
                      >
                        <span className="flex items-center gap-1.5 truncate">
                          {cat.kind === "container" ? (
                            <FolderGit2 className="w-3.5 h-3.5 shrink-0 text-emerald-500" />
                          ) : cat.kind === "service" ? (
                            <Cpu className="w-3.5 h-3.5 shrink-0 text-indigo-500" />
                          ) : (
                            <Plug className="w-3.5 h-3.5 shrink-0 text-amber-500" />
                          )}
                          <span className="truncate">{cat.label}</span>
                        </span>
                        <span className="flex items-center gap-0.5 shrink-0 text-[10.5px] opacity-70">
                          <span className="font-mono">{cat.items.length}</span>
                          <ChevronRight className="w-3 h-3" />
                        </span>
                      </button>
                    );
                  })}
                </div>

                {/* Right Column: Items in Active Category (supports ↑↓← + Enter + click) */}
                <div className="p-1.5 overflow-y-auto space-y-0.5">
                  {(() => {
                    const safeLeft = Math.min(cascaderLeftIdx, mentionCategories.length - 1);
                    const activeCat = mentionCategories[safeLeft] ?? mentionCategories[0];
                    const items = activeCat?.items ?? [];
                    return items.map((item, idx) => {
                      const isRightActive =
                        cascaderPane === "right" &&
                        Math.min(cascaderRightIdx, Math.max(0, items.length - 1)) === idx;
                      return (
                        <button
                          key={`${item.kind}-${item.label}`}
                          type="button"
                          onMouseEnter={() => {
                            setCascaderPane("right");
                            setCascaderRightIdx(idx);
                          }}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            selectMention(item);
                          }}
                          className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl text-[12px] transition cursor-pointer ${
                            isRightActive
                              ? "bg-[var(--accent)]/15 text-[var(--accent)] font-medium"
                              : "text-[var(--text-primary)] hover:bg-[var(--hover)]"
                          }`}
                        >
                          <span className="flex items-center gap-2 min-w-0">
                            {item.kind === "container" ? (
                              <Box className="w-3.5 h-3.5 shrink-0 text-emerald-500" />
                            ) : item.kind === "service" ? (
                              <Cpu className="w-3.5 h-3.5 shrink-0 text-indigo-500" />
                            ) : (
                              <Plug className="w-3.5 h-3.5 shrink-0 text-amber-500" />
                            )}
                            <span className="truncate font-mono">{item.label}</span>
                          </span>
                          <span className="font-mono text-[10.5px] text-[var(--text-muted)] shrink-0">
                            {item.sub}
                          </span>
                        </button>
                      );
                    });
                  })()}
                </div>
              </div>
            )
          ) : (
            filteredMentions.length > 0 && (
              <div className="absolute left-0 right-0 bottom-full mb-2 z-30 bg-white dark:bg-[#181c26] border border-[var(--border-strong)] rounded-2xl shadow-2xl p-1.5 max-h-[240px] overflow-y-auto">
                <div className="px-2.5 py-1 text-[10.5px] font-medium text-[var(--text-muted)]">
                  {t("匹配结果（↑↓ 选择，Enter 插入）", "Matches (↑↓ select, Enter insert)")}
                </div>
                {filteredMentions.map((item, idx) => (
                  <button
                    key={`${item.kind}-${item.label}`}
                    type="button"
                    onMouseDown={(e) => {
                      e.preventDefault();
                      selectMention(item);
                    }}
                    className={`w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl text-[12px] transition cursor-pointer ${
                      idx === mentionIdx
                        ? "bg-[var(--accent)]/12 text-[var(--accent)] font-medium"
                        : "hover:bg-[var(--hover)] text-[var(--text-primary)]"
                    }`}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      {item.kind === "container" ? (
                        <Box className="w-3.5 h-3.5 shrink-0 text-emerald-500" />
                      ) : item.kind === "service" ? (
                        <Cpu className="w-3.5 h-3.5 shrink-0 text-indigo-500" />
                      ) : (
                        <Plug className="w-3.5 h-3.5 shrink-0 text-amber-500" />
                      )}
                      <span className="truncate font-mono">{item.label}</span>
                    </span>
                    <span className="font-mono text-[10.5px] text-[var(--text-muted)] shrink-0">
                      {item.sub}
                    </span>
                  </button>
                ))}
              </div>
            )
          ))}

        <div className="nordic-card rounded-2xl p-2.5 space-y-2">
          {(quotedLogs.length > 0 || attachedImages.length > 0) && (
            <div className="flex items-center gap-2 flex-wrap px-1.5 pt-0.5">
              {quotedLogs.map((q) => {
                const firstLine = q.content.split(/\r?\n/).find((l) => l.trim()) ?? "";
                return (
                  <div
                    key={q.id}
                    title={q.content}
                    className="inline-flex items-center gap-1.5 max-w-[360px] px-2.5 py-1 rounded-xl bg-[var(--accent)]/10 border border-[var(--accent)]/25 text-[11.5px] text-[var(--accent)]"
                  >
                    <Quote className="w-3 h-3 shrink-0" />
                    <span className="font-semibold shrink-0">{q.source}</span>
                    <span className="font-mono text-[10.5px] opacity-75 shrink-0">
                      ({q.lineCount}{t("行", "L")})
                    </span>
                    {firstLine && (
                      <span className="font-mono text-[11px] text-[var(--text-secondary)] truncate">
                        {firstLine}
                      </span>
                    )}
                    <button
                      type="button"
                      onClick={() => onRemoveQuote(q.id)}
                      className="p-0.5 rounded-full hover:bg-[var(--accent)]/20 transition cursor-pointer shrink-0"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                );
              })}
              {attachedImages.map((src, idx) => (
                <div
                  key={idx}
                  className="relative group w-14 h-14 rounded-xl overflow-hidden border border-[var(--border-strong)] bg-[var(--subtle)]"
                >
                  <img src={src} alt="screenshot" className="w-full h-full object-cover" />
                  <button
                    type="button"
                    onClick={() =>
                      setAttachedImages((prev) => prev.filter((_, i) => i !== idx))
                    }
                    className="absolute top-0.5 right-0.5 w-4 h-4 rounded-full bg-black/70 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition cursor-pointer"
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                </div>
              ))}
            </div>
          )}

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              title={t("输入 @ 提及容器或服务", "Mention container or service (@)")}
              onClick={() => {
                setDraft((prev) => (prev && !prev.endsWith(" ") ? `${prev} @` : `${prev}@`));
                inputRef.current?.focus();
              }}
              className="p-2 rounded-xl text-[var(--text-secondary)] hover:bg-[var(--hover)] hover:text-[var(--accent)] transition cursor-pointer shrink-0"
            >
              <AtSign className="w-4 h-4" />
            </button>
            <button
              type="button"
              title={t("添加截图（也支持直接 Ctrl+V 粘贴）", "Attach screenshot (or paste with Ctrl+V)")}
              onClick={() => fileInputRef.current?.click()}
              className="p-2 rounded-xl text-[var(--text-secondary)] hover:bg-[var(--hover)] hover:text-[var(--accent)] transition cursor-pointer shrink-0"
            >
              <ImagePlus className="w-4 h-4" />
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/*"
              multiple
              className="hidden"
              onChange={(e) => {
                if (e.target.files) addImageFiles(Array.from(e.target.files));
                e.target.value = "";
              }}
            />
            <input
              ref={inputRef}
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onPaste={handlePaste}
              onKeyDown={(e) => {
                if (activeMentionMatch && activeMentionMatch.query.length === 0 && mentionCategories.length > 0) {
                  const safeLeft = Math.min(cascaderLeftIdx, mentionCategories.length - 1);
                  const rightItems = mentionCategories[safeLeft]?.items ?? [];
                  if (e.key === "ArrowDown") {
                    e.preventDefault();
                    if (cascaderPane === "left") {
                      setCascaderLeftIdx((safeLeft + 1) % mentionCategories.length);
                      setCascaderRightIdx(0);
                    } else if (rightItems.length > 0) {
                      setCascaderRightIdx((cascaderRightIdx + 1) % rightItems.length);
                    }
                    return;
                  }
                  if (e.key === "ArrowUp") {
                    e.preventDefault();
                    if (cascaderPane === "left") {
                      setCascaderLeftIdx((safeLeft - 1 + mentionCategories.length) % mentionCategories.length);
                      setCascaderRightIdx(0);
                    } else if (rightItems.length > 0) {
                      setCascaderRightIdx((cascaderRightIdx - 1 + rightItems.length) % rightItems.length);
                    }
                    return;
                  }
                  if (e.key === "ArrowRight") {
                    if (cascaderPane === "left" && rightItems.length > 0) {
                      e.preventDefault();
                      setCascaderPane("right");
                      setCascaderRightIdx(0);
                    }
                    return;
                  }
                  if (e.key === "ArrowLeft") {
                    if (cascaderPane === "right") {
                      e.preventDefault();
                      setCascaderPane("left");
                    }
                    return;
                  }
                  if (e.key === "Enter" || e.key === "Tab") {
                    e.preventDefault();
                    if (cascaderPane === "left" && rightItems.length > 0) {
                      setCascaderPane("right");
                      setCascaderRightIdx(0);
                    } else if (rightItems.length > 0) {
                      const target = rightItems[Math.min(cascaderRightIdx, rightItems.length - 1)];
                      if (target) selectMention(target);
                    }
                    return;
                  }
                  if (e.key === "Escape") {
                    e.preventDefault();
                    setDraft((d) => d.replace(/@[^\s@]*$/, ""));
                    return;
                  }
                }
                if (activeMentionMatch && activeMentionMatch.query.length > 0 && filteredMentions.length > 0) {
                  if (e.key === "ArrowDown") {
                    e.preventDefault();
                    setMentionIdx((i) => (i + 1) % filteredMentions.length);
                    return;
                  }
                  if (e.key === "ArrowUp") {
                    e.preventDefault();
                    setMentionIdx((i) => (i - 1 + filteredMentions.length) % filteredMentions.length);
                    return;
                  }
                  if (e.key === "Enter" || e.key === "Tab") {
                    e.preventDefault();
                    selectMention(filteredMentions[mentionIdx] ?? filteredMentions[0]);
                    return;
                  }
                  if (e.key === "Escape") {
                    e.preventDefault();
                    setDraft((d) => d.replace(/@[^\s@]*$/, ""));
                    return;
                  }
                }
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  handleSend();
                }
              }}
              placeholder={t(
                "输入运维指令，支持 @ 提及容器/服务 或 Ctrl+V 粘贴截图...",
                "Type an ops command, @ mention container/service, or Ctrl+V screenshot..."
              )}
              className="flex-1 bg-transparent px-1.5 py-1.5 text-[13px] outline-none select-text"
            />
            {busy ? (
              <button
                type="button"
                onClick={onCancel}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium bg-rose-500/12 text-rose-600 dark:text-rose-400 hover:bg-rose-500/20 border border-rose-500/25 transition cursor-pointer shrink-0"
              >
                <Square className="w-3 h-3 fill-current" />
                {t("停止", "Stop")}
              </button>
            ) : (
              <button
                disabled={!draft.trim() && attachedImages.length === 0 && quotedLogs.length === 0}
                onClick={handleSend}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-45 transition cursor-pointer shrink-0"
              >
                <Send className="w-3.5 h-3.5" />
                {t("发送", "Send")}
              </button>
            )}
          </div>
        </div>
      </div>

      {/* API Settings Modal */}
      <Modal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        title="运维 Agent · OpenAI 兼容接口配置"
        subtitle="支持 OpenAI / DeepSeek / 本地 Ollama 等标准接口，密钥仅存系统钥匙串"
        widthClass="max-w-[500px]"
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div className="flex items-center gap-2">
            <span className="text-[12px] text-[var(--text-muted)]">快捷预设：</span>
            <button
              onClick={() => {
                setBaseUrl("https://api.openai.com/v1");
                setModel("gpt-4o-mini");
              }}
              className="px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              OpenAI
            </button>
            <button
              onClick={() => {
                setBaseUrl("https://api.deepseek.com");
                setModel("deepseek-flash");
              }}
              className="px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              DeepSeek
            </button>
            <button
              onClick={() => {
                setBaseUrl("http://127.0.0.1:11434/v1");
                setModel("qwen2.5:7b");
              }}
              className="px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              Ollama 本地
            </button>
          </div>

          <div>
            <label className="block text-[var(--text-secondary)] mb-1">Base URL</label>
            <input
              value={baseUrl}
              onChange={(e) => setBaseUrl(e.target.value)}
              placeholder="https://api.deepseek.com"
              className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
            />
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div className="col-span-2">
              <label className="block text-[var(--text-secondary)] mb-1">模型名称</label>
              <input
                value={model}
                onChange={(e) => setModel(e.target.value)}
                placeholder="deepseek-flash"
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[var(--text-secondary)] mb-1">最大工具步数</label>
              <input
                value={maxSteps}
                onChange={(e) => setMaxSteps(e.target.value)}
                className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>

          <div>
            <label className="block text-[var(--text-secondary)] mb-1">API Key</label>
            <input
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              placeholder={
                agentConfig.api_key_secret_ref
                  ? "已安全托管在系统钥匙串（留空保持不变）"
                  : "sk-...（将写入系统钥匙串，不落明文）"
              }
              className="w-full px-3 py-2 rounded-lg nordic-subtle font-mono outline-none"
            />
          </div>

          <div className="flex items-center justify-between pt-3 border-t border-[var(--border)]">
            <button
              onClick={() =>
                onTestConnection(baseUrl.trim(), model.trim(), apiKey.trim() || undefined)
              }
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--accent)]/12 text-[var(--accent)] font-medium hover:bg-[var(--accent)]/20 transition cursor-pointer"
            >
              <Zap className="w-3.5 h-3.5" />
              测试连接
            </button>
            <div className="flex items-center gap-2">
              <button
                onClick={() => setSettingsOpen(false)}
                className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
              >
                取消
              </button>
              <button
                onClick={() => {
                  onSaveConfig(
                    {
                      ...agentConfig,
                      base_url: baseUrl.trim(),
                      model: model.trim(),
                      max_tool_steps: Math.max(1, Math.min(50, parseInt(maxSteps, 10) || 30)),
                    },
                    apiKey.trim() || undefined
                  );
                  setSettingsOpen(false);
                }}
                className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
              >
                保存配置
              </button>
            </div>
          </div>
        </div>
      </Modal>
    </div>
  );
};
