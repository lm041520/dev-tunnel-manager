import React, { useEffect, useId, useMemo, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Check,
  Code2,
  Copy,
  Maximize2,
  Network,
  Play,
  Table2,
  X,
} from "lucide-react";
import type { DbKind } from "../types";
import { useI18n } from "../lib/i18n";

interface AgentMarkdownProps {
  content: string;
  onOpenInDbConsole?: (dbKind: DbKind, query: string) => void;
}

function mapLangToDbKind(lang: string): DbKind | null {
  const l = lang.toLowerCase();
  if (l === "sql" || l === "postgres" || l === "postgresql" || l === "pgsql") {
    return "postgres";
  }
  if (l === "cypher" || l === "neo4j" || l === "cql") {
    return "neo4j";
  }
  if (l === "redis") {
    return "redis";
  }
  return null;
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function highlightCode(code: string, lang: string): string {
  const l = lang.toLowerCase();
  const escaped = escapeHtml(code);

  if (l === "json") {
    return escaped.replace(
      /(&quot;|")(\\.|[^"\\])*(&quot;|")\s*:|(&quot;|")(\\.|[^"\\])*(&quot;|")|\b(true|false|null)\b|\b(-?\d+(?:\.\d+)?)\b/g,
      (m) => {
        if (m.endsWith(":")) {
          return `<span class="text-sky-300">${m.slice(0, -1)}</span>:`;
        }
        if (m.startsWith('"') || m.startsWith("&quot;")) {
          return `<span class="text-emerald-300">${m}</span>`;
        }
        if (/^(true|false|null)$/.test(m)) {
          return `<span class="text-amber-300">${m}</span>`;
        }
        return `<span class="text-violet-300">${m}</span>`;
      }
    );
  }

  if (l === "sql" || l === "postgres" || l === "postgresql" || l === "pgsql") {
    return escaped.replace(
      /(--[^\n]*)|('(?:''|[^'])*')|\b(SELECT|FROM|WHERE|JOIN|LEFT|RIGHT|INNER|OUTER|ON|GROUP|BY|ORDER|ASC|DESC|LIMIT|OFFSET|AS|AND|OR|NOT|IN|IS|NULL|COUNT|SUM|AVG|MIN|MAX|DISTINCT|HAVING|UNION|ALL|CASE|WHEN|THEN|ELSE|END|WITH|EXPLAIN|ANALYZE|SHOW|TABLE|SCHEMA|INDEX|TRUE|FALSE)\b|\b(\d+(?:\.\d+)?)\b/gi,
      (m, comment, str, kw, num) => {
        if (comment) return `<span class="text-zinc-500 italic">${comment}</span>`;
        if (str) return `<span class="text-emerald-300">${str}</span>`;
        if (kw) return `<span class="text-indigo-300 font-semibold">${kw}</span>`;
        if (num) return `<span class="text-amber-300">${num}</span>`;
        return m;
      }
    );
  }

  if (l === "cypher" || l === "neo4j" || l === "cql") {
    return escaped.replace(
      /(\/\/[^\n]*)|('(?:\\'|[^'])*')|("(?:\\"|[^"])*")|\b(MATCH|OPTIONAL|WHERE|RETURN|WITH|ORDER|BY|ASC|DESC|LIMIT|SKIP|COUNT|COLLECT|DISTINCT|AS|AND|OR|NOT|IN|IS|NULL|LABELS|TYPE|KEYS|PROPERTIES|NODES|RELATIONSHIPS|UNWIND|CASE|WHEN|THEN|ELSE|END|CALL|YIELD|EXPLAIN|PROFILE)\b|\b(\d+(?:\.\d+)?)\b/gi,
      (m, comment, s1, s2, kw, num) => {
        if (comment) return `<span class="text-zinc-500 italic">${comment}</span>`;
        if (s1 || s2) return `<span class="text-emerald-300">${s1 || s2}</span>`;
        if (kw) return `<span class="text-cyan-300 font-semibold">${kw}</span>`;
        if (num) return `<span class="text-amber-300">${num}</span>`;
        return m;
      }
    );
  }

  if (l === "redis") {
    return escaped.replace(
      /^(\s*)(GET|MGET|SET|HGET|HGETALL|HLEN|LLEN|LRANGE|SMEMBERS|SCARD|ZCARD|ZRANGE|KEYS|SCAN|TTL|PTTL|TYPE|EXISTS|DBSIZE|INFO|CLIENT|CONFIG|PING|MEMORY)\b/gim,
      (_, sp, cmd) => `${sp}<span class="text-rose-300 font-semibold">${cmd}</span>`
    );
  }

  return escaped;
}

const MermaidDiagram: React.FC<{ code: string }> = ({ code }) => {
  const { t } = useI18n();
  const rawId = useId().replace(/[^a-zA-Z0-9]/g, "");
  const [svg, setSvg] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [showSource, setShowSource] = useState(false);
  const [zoomOpen, setZoomOpen] = useState(false);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setFailed(false);

    (async () => {
      try {
        const mod = await import("mermaid");
        const mermaid = mod.default;
        const isDark = document.documentElement.classList.contains("dark");
        mermaid.initialize({
          startOnLoad: false,
          securityLevel: "strict",
          theme: isDark ? "dark" : "default",
          fontFamily: "system-ui, -apple-system, 'Segoe UI', sans-serif",
          flowchart: { curve: "basis" },
        });
        const renderId = `dtm_mmd_${rawId}_${Date.now()}`;
        const { svg: rendered } = await mermaid.render(renderId, code.trim());
        if (!cancelled) {
          setSvg(rendered);
        }
      } catch {
        if (!cancelled) {
          setFailed(true);
          setSvg(null);
        }
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [code, rawId]);

  const handleCopy = () => {
    navigator.clipboard.writeText(code);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  return (
    <div className="my-2.5 rounded-xl border border-[var(--border-strong)] bg-[var(--card-solid)] overflow-hidden">
      <div className="flex items-center justify-between gap-2 px-3 py-1.5 bg-[var(--subtle)] border-b border-[var(--border)] text-[11px] text-[var(--text-secondary)]">
        <span className="inline-flex items-center gap-1.5 font-medium">
          <Network className="w-3.5 h-3.5 text-[var(--accent)]" />
          {t("关系图谱 (Mermaid)", "Diagram (Mermaid)")}
        </span>
        <div className="flex items-center gap-1">
          {svg && !failed && (
            <>
              <button
                type="button"
                onClick={() => setShowSource((v) => !v)}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Code2 className="w-3 h-3" />
                {showSource ? t("图表", "Diagram") : t("源码", "Source")}
              </button>
              <button
                type="button"
                onClick={() => setZoomOpen(true)}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md hover:bg-[var(--hover)] transition cursor-pointer"
              >
                <Maximize2 className="w-3 h-3" />
                {t("放大", "Zoom")}
              </button>
            </>
          )}
          <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md hover:bg-[var(--hover)] transition cursor-pointer"
          >
            {copied ? (
              <Check className="w-3 h-3 text-emerald-500" />
            ) : (
              <Copy className="w-3 h-3" />
            )}
            {copied ? t("已复制", "Copied") : t("复制", "Copy")}
          </button>
        </div>
      </div>

      {failed || showSource ? (
        <pre className="!m-0 !rounded-none !border-0 text-[11.5px] overflow-x-auto">
          <code>{code}</code>
        </pre>
      ) : svg ? (
        <div
          className="p-3.5 overflow-x-auto flex justify-center bg-white/70 dark:bg-[#111520] [&_svg]:max-w-full [&_svg]:h-auto"
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      ) : (
        <div className="py-6 text-center text-[12px] text-[var(--text-muted)]">
          {t("正在渲染图谱...", "Rendering diagram...")}
        </div>
      )}

      {zoomOpen && svg && (
        <div
          onClick={() => setZoomOpen(false)}
          className="fixed inset-0 z-[90] bg-black/55 backdrop-blur-sm flex items-center justify-center p-6"
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="relative max-w-[92vw] max-h-[88vh] w-full bg-white dark:bg-[#141822] border border-[var(--border-strong)] rounded-2xl shadow-2xl flex flex-col overflow-hidden"
          >
            <div className="flex items-center justify-between px-4 py-2.5 border-b border-[var(--border)] bg-[var(--subtle)] text-[12.5px] font-medium">
              <span className="inline-flex items-center gap-1.5">
                <Network className="w-4 h-4 text-[var(--accent)]" />
                {t("图谱放大预览", "Diagram Preview")}
              </span>
              <button
                type="button"
                onClick={() => setZoomOpen(false)}
                className="p-1 rounded-lg hover:bg-[var(--hover)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <div
              className="flex-1 overflow-auto p-6 flex items-center justify-center [&_svg]:max-w-none"
              dangerouslySetInnerHTML={{ __html: svg }}
            />
          </div>
        </div>
      )}
    </div>
  );
};

const EnhancedTable: React.FC<{ children?: React.ReactNode }> = ({ children }) => {
  const { t } = useI18n();
  const tableRef = useRef<HTMLTableElement>(null);
  const [copied, setCopied] = useState(false);

  const handleCopyCsv = () => {
    const tbl = tableRef.current;
    if (!tbl) return;
    const rows = Array.from(tbl.querySelectorAll("tr")).map((tr) =>
      Array.from(tr.querySelectorAll("th, td"))
        .map((cell) => {
          const val = (cell.textContent ?? "").trim();
          return /[",\n]/.test(val) ? `"${val.replace(/"/g, '""')}"` : val;
        })
        .join(",")
    );
    navigator.clipboard.writeText(rows.join("\n"));
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1200);
  };

  return (
    <div className="my-2.5 rounded-xl border border-[var(--border-strong)] bg-[var(--card-solid)] overflow-hidden">
      <div className="flex items-center justify-between px-3 py-1 bg-[var(--subtle)] border-b border-[var(--border)] text-[11px] text-[var(--text-muted)]">
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--text-secondary)]">
          <Table2 className="w-3.5 h-3.5 text-[var(--accent)]" />
          {t("数据表格", "Data Table")}
        </span>
        <button
          type="button"
          onClick={handleCopyCsv}
          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md hover:bg-[var(--hover)] text-[var(--text-secondary)] transition cursor-pointer"
        >
          {copied ? (
            <Check className="w-3 h-3 text-emerald-500" />
          ) : (
            <Copy className="w-3 h-3" />
          )}
          {copied ? t("已复制 CSV", "Copied CSV") : t("复制 CSV", "Copy CSV")}
        </button>
      </div>
      <div className="overflow-x-auto max-h-[360px]">
        <table
          ref={tableRef}
          className="w-full border-collapse text-[12px] !my-0 [&_thead]:sticky [&_thead]:top-0 [&_thead]:z-10 [&_th]:bg-[var(--subtle)] [&_th]:font-semibold [&_th]:text-[var(--text-secondary)] [&_th]:px-3 [&_th]:py-1.5 [&_th]:border-0 [&_th]:border-b [&_th]:border-[var(--border-strong)] [&_th]:whitespace-nowrap [&_td]:px-3 [&_td]:py-1.5 [&_td]:border-0 [&_td]:border-b [&_td]:border-[var(--border)] [&_tbody_tr:nth-child(even)]:bg-[var(--subtle)]/40 [&_tbody_tr:hover]:bg-[var(--hover)]/70"
        >
          {children}
        </table>
      </div>
    </div>
  );
};

const EnhancedCodeBlock: React.FC<{
  lang: string;
  code: string;
  onOpenInDbConsole?: (dbKind: DbKind, query: string) => void;
}> = ({ lang, code, onOpenInDbConsole }) => {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const dbKind = useMemo(() => mapLangToDbKind(lang), [lang]);
  const highlighted = useMemo(() => highlightCode(code, lang), [code, lang]);

  return (
    <div className="my-2.5 rounded-xl overflow-hidden border border-white/10 bg-[#161822] text-[#e4e6f0]">
      <div className="flex items-center justify-between gap-2 px-3 py-1.5 bg-white/[0.04] border-b border-white/[0.07] text-[11px] text-zinc-400">
        <span className="font-mono uppercase tracking-wide text-[10.5px] text-zinc-300">
          {lang || "code"}
        </span>
        <div className="flex items-center gap-1.5">
          {dbKind && onOpenInDbConsole && (
            <button
              type="button"
              onClick={() => onOpenInDbConsole(dbKind, code.trim())}
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md bg-indigo-500/20 text-indigo-300 hover:bg-indigo-500/30 font-medium transition cursor-pointer"
            >
              <Play className="w-3 h-3" />
              {t("在查库台打开", "Open in DB Console")}
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              navigator.clipboard.writeText(code);
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1200);
            }}
            className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md hover:bg-white/10 text-zinc-300 transition cursor-pointer"
          >
            {copied ? (
              <Check className="w-3 h-3 text-emerald-400" />
            ) : (
              <Copy className="w-3 h-3" />
            )}
            {copied ? t("已复制", "Copied") : t("复制", "Copy")}
          </button>
        </div>
      </div>
      <pre className="!m-0 !p-3 !bg-transparent !border-0 overflow-x-auto font-mono text-[12px] leading-[1.6]">
        <code
          className="!p-0 !bg-transparent !border-0 !text-inherit"
          dangerouslySetInnerHTML={{ __html: highlighted }}
        />
      </pre>
    </div>
  );
};

export const AgentMarkdown: React.FC<AgentMarkdownProps> = ({
  content,
  onOpenInDbConsole,
}) => {
  return (
    <ReactMarkdown
      remarkPlugins={[remarkGfm]}
      components={{
        table: ({ children }) => <EnhancedTable>{children}</EnhancedTable>,
        pre: ({ children }) => <>{children}</>,
        code: ({ className, children, ...props }) => {
          const raw = String(children ?? "").replace(/\n$/, "");
          const match = /language-([\w-]+)/.exec(className || "");
          const isBlock = Boolean(match) || raw.includes("\n");
          if (!isBlock) {
            return (
              <code className={className} {...props}>
                {children}
              </code>
            );
          }
          const lang = match?.[1] ?? "";
          if (lang.toLowerCase() === "mermaid") {
            return <MermaidDiagram code={raw} />;
          }
          return (
            <EnhancedCodeBlock
              lang={lang}
              code={raw}
              onOpenInDbConsole={onOpenInDbConsole}
            />
          );
        },
      }}
    >
      {content}
    </ReactMarkdown>
  );
};
