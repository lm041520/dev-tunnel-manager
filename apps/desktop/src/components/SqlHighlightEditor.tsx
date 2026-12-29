import React, { useMemo, useRef } from "react";
import type { DbKind } from "../types";

interface SqlHighlightEditorProps {
  value: string;
  onChange: (next: string) => void;
  dbKind: DbKind;
  onExecute: () => void;
  placeholder?: string;
}

const SQL_KEYWORDS = new Set([
  "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "IS", "NULL", "AS",
  "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON", "GROUP", "BY", "ORDER",
  "ASC", "DESC", "LIMIT", "OFFSET", "HAVING", "DISTINCT", "UNION", "ALL",
  "CASE", "WHEN", "THEN", "ELSE", "END", "EXISTS", "BETWEEN", "LIKE", "ILIKE",
  "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE",
  "ALTER", "DROP", "INDEX", "WITH", "COUNT", "SUM", "AVG", "MIN", "MAX",
  "TRUE", "FALSE",
]);

const CYPHER_KEYWORDS = new Set([
  "MATCH", "OPTIONAL", "WHERE", "RETURN", "ORDER", "BY", "LIMIT", "SKIP",
  "WITH", "AS", "AND", "OR", "NOT", "IN", "IS", "NULL", "ASC", "DESC",
  "DISTINCT", "CREATE", "MERGE", "DELETE", "DETACH", "SET", "REMOVE",
  "UNWIND", "CALL", "YIELD", "UNION", "CASE", "WHEN", "THEN", "ELSE", "END",
  "COUNT", "COLLECT", "LABELS", "TYPE", "ID", "KEYS", "SIZE", "TRUE", "FALSE",
  "CONTAINS", "STARTS", "ENDS",
]);

const REDIS_COMMANDS = new Set([
  "GET", "SET", "DEL", "EXISTS", "EXPIRE", "TTL", "PTTL", "TYPE", "KEYS",
  "SCAN", "DBSIZE", "INFO", "PING", "SELECT", "LLEN", "LRANGE", "LPUSH",
  "RPUSH", "LPOP", "RPOP", "HGET", "HGETALL", "HSET", "HDEL", "HLEN",
  "SMEMBERS", "SCARD", "SADD", "SREM", "ZRANGE", "ZCARD", "ZSCORE", "XLEN",
  "XRANGE", "XINFO", "CONFIG", "CLIENT", "MEMORY", "SLOWLOG",
]);

type TokenKind = "plain" | "keyword" | "string" | "number" | "comment" | "param" | "label" | "punct";

interface Token {
  kind: TokenKind;
  text: string;
}

function tokenize(code: string, dbKind: DbKind): Token[] {
  const tokens: Token[] = [];
  // Combined tokenizer covering: template {{param}}, comments, quoted strings, Neo4j :Label, numbers, words
  const regex =
    /(\{\{\s*[A-Za-z0-9_.-]+\s*\}\}|--[^\n]*|\/\/[^\n]*|'[^']*'|"[^"]*"|:[A-Za-z_][A-Za-z0-9_]*|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][A-Za-z0-9_]*\b|[(),.;=<>!+-/*]+|\s+|.)/g;

  let m: RegExpExecArray | null;
  let wordIndex = 0;

  while ((m = regex.exec(code)) !== null) {
    const text = m[0];
    if (text.startsWith("{{") && text.endsWith("}}")) {
      tokens.push({ kind: "param", text });
    } else if (text.startsWith("--") || text.startsWith("//")) {
      tokens.push({ kind: "comment", text });
    } else if (
      (text.startsWith("'") && text.endsWith("'")) ||
      (text.startsWith('"') && text.endsWith('"'))
    ) {
      tokens.push({ kind: "string", text });
    } else if (dbKind === "neo4j" && text.startsWith(":") && text.length > 1) {
      tokens.push({ kind: "label", text });
    } else if (/^\d+(?:\.\d+)?$/.test(text)) {
      tokens.push({ kind: "number", text });
    } else if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(text)) {
      const upper = text.toUpperCase();
      const isKw =
        dbKind === "postgres"
          ? SQL_KEYWORDS.has(upper)
          : dbKind === "neo4j"
            ? CYPHER_KEYWORDS.has(upper)
            : wordIndex === 0 || REDIS_COMMANDS.has(upper);
      wordIndex += 1;
      tokens.push({ kind: isKw ? "keyword" : "plain", text });
    } else if (/^[(),.;=<>!+-/*]+$/.test(text)) {
      tokens.push({ kind: "punct", text });
    } else {
      tokens.push({ kind: "plain", text });
    }
  }
  return tokens;
}

function tokenClass(kind: TokenKind): string {
  switch (kind) {
    case "keyword":
      return "text-indigo-600 dark:text-indigo-400 font-semibold";
    case "string":
      return "text-emerald-600 dark:text-emerald-400";
    case "number":
      return "text-amber-600 dark:text-amber-400";
    case "comment":
      return "text-zinc-400 dark:text-zinc-500 italic";
    case "label":
      return "text-rose-600 dark:text-rose-400 font-medium";
    case "param":
      return "text-violet-600 dark:text-violet-300 bg-violet-500/15 rounded px-0.5 font-semibold";
    case "punct":
      return "text-zinc-500 dark:text-zinc-400";
    default:
      return "text-[var(--text-primary)]";
  }
}

export const SqlHighlightEditor: React.FC<SqlHighlightEditorProps> = ({
  value,
  onChange,
  dbKind,
  onExecute,
  placeholder,
}) => {
  const preRef = useRef<HTMLPreElement>(null);
  const taRef = useRef<HTMLTextAreaElement>(null);

  const tokens = useMemo(() => tokenize(value, dbKind), [value, dbKind]);

  const syncScroll = () => {
    if (preRef.current && taRef.current) {
      preRef.current.scrollTop = taRef.current.scrollTop;
      preRef.current.scrollLeft = taRef.current.scrollLeft;
    }
  };

  return (
    <div className="relative min-h-[128px] max-h-[280px] overflow-hidden">
      {/* Synchronized Highlight Backdrop */}
      <pre
        ref={preRef}
        aria-hidden="true"
        className="pointer-events-none m-0 p-4 font-mono text-[13px] leading-relaxed whitespace-pre-wrap break-words overflow-hidden min-h-[128px] max-h-[280px]"
      >
        {value.length === 0 ? (
          <span className="text-[var(--text-muted)]">{placeholder ?? ""}</span>
        ) : (
          tokens.map((t, idx) => (
            <span key={idx} className={tokenClass(t.kind)}>
              {t.text}
            </span>
          ))
        )}
        {/* Trailing space keeps final newline height identical to textarea */}
        {" "}
      </pre>

      {/* Transparent Interactive Textarea Overlay */}
      <textarea
        ref={taRef}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onScroll={syncScroll}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
            e.preventDefault();
            onExecute();
          }
        }}
        spellCheck={false}
        className="absolute inset-0 w-full h-full m-0 p-4 bg-transparent font-mono text-[13px] leading-relaxed whitespace-pre-wrap break-words text-transparent caret-[var(--text-primary)] selection:bg-indigo-500/25 outline-none resize-none overflow-auto select-text"
      />
    </div>
  );
};
