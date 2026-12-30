import React, { useEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Sparkles,
  SlidersHorizontal,
  Trash2,
  Send,
  Wrench,
  Zap,
  Loader2,
  Plus,
  History,
  MessageSquare,
  BookOpen,
} from "lucide-react";
import type { AgentChatMessage, AgentConfig, AgentSessionSummary } from "../types";
import { Modal } from "../components/Modal";
import { SpotlightCard } from "../components/SpotlightCard";
import { useI18n } from "../lib/i18n";

interface AgentViewProps {
  agentConfig: AgentConfig;
  sessions: AgentSessionSummary[];
  activeSessionId?: string | null;
  messages: AgentChatMessage[];
  busy: boolean;
  activeProfileId?: string;
  onSend: (profileId: string | undefined, message: string) => void;
  onNewSession: (profileId: string | undefined) => void;
  onSelectSession: (sessionId: string) => void;
  onDeleteSession: (sessionId: string) => void;
  onOpenMemory: () => void;
  onClear: () => void;
  onSaveConfig: (config: AgentConfig, apiKey?: string) => void;
  onTestConnection: (baseUrl: string, model: string, apiKeyOverride?: string) => void;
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
  activeProfileId,
  onSend,
  onNewSession,
  onSelectSession,
  onDeleteSession,
  onOpenMemory,
  onClear,
  onSaveConfig,
  onTestConnection,
}) => {
  const { isEn, t } = useI18n();
  const quickPrompts = isEn ? QUICK_PROMPTS_EN : QUICK_PROMPTS_ZH;
  const [draft, setDraft] = useState("");
  const [historyOpen, setHistoryOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [baseUrl, setBaseUrl] = useState(agentConfig.base_url);
  const [model, setModel] = useState(agentConfig.model);
  const [apiKey, setApiKey] = useState("");
  const [maxSteps, setMaxSteps] = useState(String(agentConfig.max_tool_steps));
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [messages.length, busy]);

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

  const handleSend = () => {
    const trimmed = draft.trim();
    if (!trimmed || busy) return;
    setDraft("");
    onSend(activeProfileId, trimmed);
  };

  return (
    <div className="flex flex-col h-full gap-3.5">
      {/* Minimal Header with SQLite Session Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-2">
          <h1 className="text-[19px] font-semibold tracking-tight">
            {t("运维 Agent", "Ops Agent")}
          </h1>
          <span className="font-mono text-[11px] px-2 py-0.5 rounded-md bg-[var(--subtle)] text-[var(--text-secondary)]">
            {agentConfig.model}
          </span>
          <span
            className={`text-[11px] px-2 py-0.5 rounded-full font-medium ${
              isReady
                ? "bg-emerald-500/12 text-emerald-600"
                : "bg-amber-500/12 text-amber-600"
            }`}
          >
            ● {isReady ? t("已就绪", "Ready") : t("待配置", "Setup Required")}
          </span>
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
      <div
        ref={scrollRef}
        className="nordic-card rounded-2xl p-4 flex-1 min-h-0 overflow-y-auto space-y-3 select-text"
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
          <>
            {messages.map((msg) => {
              if (msg.role === "user") {
                return (
                  <motion.div
                    key={msg.id}
                    initial={{ opacity: 0, y: 8 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ type: "spring", stiffness: 420, damping: 32 }}
                    className="flex justify-end"
                  >
                    <div className="max-w-[75%] px-4 py-2.5 rounded-2xl rounded-br-md bg-[var(--primary-bg)] text-[var(--primary-fg)] text-[13.5px] leading-relaxed shadow-sm">
                      {msg.content}
                    </div>
                  </motion.div>
                );
              }
              if (msg.role === "tool") {
                return (
                  <motion.details
                    key={msg.id}
                    initial={{ opacity: 0, y: 6 }}
                    animate={{ opacity: 1, y: 0 }}
                    className="max-w-[85%] nordic-subtle rounded-xl px-3.5 py-2 text-[12px]"
                  >
                    <summary className="flex items-center gap-1.5 font-mono text-[var(--text-primary)] cursor-pointer select-none">
                      <Wrench className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                      <span className="font-medium">{msg.tool_name || "tool"}</span>
                      <span className="text-[var(--text-muted)] truncate ml-1">
                        — {t("点击查看工具返回详情", "Click to inspect tool output")}
                      </span>
                    </summary>
                    <pre className="mt-2 font-mono text-[11.5px] text-[var(--text-secondary)] whitespace-pre-wrap break-all overflow-x-auto">
                      {msg.content}
                    </pre>
                  </motion.details>
                );
              }
              return (
                <motion.div
                  key={msg.id}
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ type: "spring", stiffness: 420, damping: 32 }}
                  className="flex justify-start min-w-0"
                >
                  <div className="max-w-[86%] min-w-0 overflow-hidden px-4 py-3 rounded-2xl rounded-bl-md liquid-glass agent-md">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>{msg.content}</ReactMarkdown>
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
          </>
        )}
      </div>

      {/* Bottom Input */}
      <div className="nordic-card rounded-2xl p-2.5 flex items-center gap-2 shrink-0">
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              handleSend();
            }
          }}
          placeholder={t("输入运维指令，Enter 发送...", "Type an ops command, press Enter to send...")}
          className="flex-1 bg-transparent px-2.5 py-1.5 text-[13px] outline-none select-text"
        />
        <button
          disabled={busy || !draft.trim()}
          onClick={handleSend}
          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-45 transition cursor-pointer"
        >
          <Send className="w-3.5 h-3.5" />
          {busy ? t("处理中", "Running") : t("发送", "Send")}
        </button>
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
                      max_tool_steps: Math.max(1, Math.min(10, parseInt(maxSteps, 10) || 6)),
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
