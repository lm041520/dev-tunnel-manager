import React, { useEffect, useMemo, useState } from "react";
import NumberFlow from "@number-flow/react";
import {
  Lock,
  LockOpen,
  Play,
  Copy,
  ExternalLink,
  SlidersHorizontal,
  Download,
  Bookmark,
  Plus,
  Cloud,
  Laptop,
  FileSearch,
  TerminalSquare,
  History,
  Trash2,
  Pin,
  PinOff,
  Variable,
  X,
} from "lucide-react";
import type {
  DbKind,
  DbQueryResult,
  EnvInspectionReport,
  ExternalToolsConfig,
  QueryHistoryEntry,
  QuerySnippet,
  ServerProfile,
} from "../types";
import { Modal } from "../components/Modal";
import { SpringSegmented } from "../components/SpringSegmented";
import { SqlHighlightEditor } from "../components/SqlHighlightEditor";
import { toCsv } from "../lib/format";
import { useI18n } from "../lib/i18n";

function formatEnvOverrides(map?: Record<string, string>): string {
  if (!map) return "";
  return Object.entries(map)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}

function parseEnvOverrides(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const eq = line.indexOf("=");
    if (eq <= 0) continue;
    const key = line.slice(0, eq).trim();
    const val = line.slice(eq + 1).trim();
    if (key) out[key] = val;
  }
  return out;
}

interface DataQueryViewProps {
  profile?: ServerProfile;
  snippets: QuerySnippet[];
  queryHistory: QueryHistoryEntry[];
  tools: ExternalToolsConfig;
  queryResult: DbQueryResult | null;
  envReport: EnvInspectionReport | null;
  isLoading: boolean;
  pendingQueryDraft?: { dbKind: DbKind; query: string } | null;
  onConsumeQueryDraft?: () => void;
  onRunQuery: (profileId: string, dbKind: DbKind, query: string, allowWrite: boolean) => void;
  onClearHistory: () => void;
  onLaunchClient: (profileId: string, dbKind: DbKind) => void;
  onSaveDbSettings: (
    profileId: string,
    profile: ServerProfile,
    envPath: string,
    pgPass: string,
    redisPass: string,
    neo4jPass: string,
    tools: ExternalToolsConfig
  ) => void;
  onImportEnv: (profileId: string, envPath: string) => void;
  onInspectEnv: (profileId: string) => void;
  onSwitchEnv: (profileId: string, toCloud: boolean) => void;
  onSaveSnippet: (snippet: QuerySnippet) => void;
  onDeleteSnippet: (snippetId: string) => void;
  onToast: (msg: string, isError?: boolean) => void;
}

const DEFAULT_QUERIES: Record<DbKind, string> = {
  postgres:
    "SELECT table_schema, table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY table_schema, table_name LIMIT 50;",
  redis: "DBSIZE",
  neo4j: "MATCH (n) RETURN labels(n) AS label, count(n) AS total ORDER BY total DESC LIMIT 25",
};

export const DataQueryView: React.FC<DataQueryViewProps> = ({
  profile,
  snippets,
  queryHistory,
  tools,
  queryResult,
  envReport,
  isLoading,
  pendingQueryDraft,
  onConsumeQueryDraft,
  onRunQuery,
  onClearHistory,
  onLaunchClient,
  onSaveDbSettings,
  onImportEnv,
  onInspectEnv,
  onSwitchEnv,
  onSaveSnippet,
  onDeleteSnippet,
  onToast,
}) => {
  const { t } = useI18n();
  const [dbKind, setDbKind] = useState<DbKind>("postgres");
  const [query, setQuery] = useState(DEFAULT_QUERIES.postgres);

  useEffect(() => {
    if (!pendingQueryDraft) return;
    setDbKind(pendingQueryDraft.dbKind);
    setQuery(pendingQueryDraft.query);
    onConsumeQueryDraft?.();
  }, [pendingQueryDraft, onConsumeQueryDraft]);
  const [readOnlyLock, setReadOnlyLock] = useState(true);
  const [showHistory, setShowHistory] = useState(false);
  const [snippetModalOpen, setSnippetModalOpen] = useState(false);
  const [snippetName, setSnippetName] = useState("");

  // Parameterized template values (auto-extracted from {{param}} tokens)
  const [paramValues, setParamValues] = useState<Record<string, string>>({
    limit: "25",
  });
  // Pinned baseline result for before/after numeric delta comparison
  const [baseline, setBaseline] = useState<{
    dbKind: DbKind;
    result: DbQueryResult;
    capturedAt: string;
  } | null>(null);

  const detectedParams = useMemo(() => {
    const found: string[] = [];
    const re = /\{\{\s*([A-Za-z0-9_.-]+)\s*\}\}/g;
    let m: RegExpExecArray | null;
    while ((m = re.exec(query)) !== null) {
      if (!found.includes(m[1])) found.push(m[1]);
    }
    return found;
  }, [query]);

  const executeWithParams = () => {
    if (!profile || isLoading) return;
    const missing = detectedParams.filter((k) => !(paramValues[k] ?? "").trim());
    if (missing.length > 0) {
      onToast(`请先填写模板参数：${missing.join(", ")}`, true);
      return;
    }
    const rendered = query.replace(/\{\{\s*([A-Za-z0-9_.-]+)\s*\}\}/g, (_, k: string) =>
      (paramValues[k] ?? "").trim()
    );
    onRunQuery(profile.id, dbKind, rendered, !readOnlyLock);
  };

  // Build lookup map from baseline first-column key -> row for numeric cell delta display
  const baselineRowMap = useMemo(() => {
    if (!baseline || baseline.dbKind !== dbKind || !queryResult) return null;
    if (baseline.result.columns.join("|") !== queryResult.columns.join("|")) return null;
    const map = new Map<string, string[]>();
    for (const row of baseline.result.rows) {
      if (row.length > 0) map.set(row[0], row);
    }
    return map;
  }, [baseline, dbKind, queryResult]);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [envPath, setEnvPath] = useState("");
  const [pgUser, setPgUser] = useState("postgres");
  const [pgDb, setPgDb] = useState("postgres");
  const [pgPass, setPgPass] = useState("");
  const [redisPass, setRedisPass] = useState("");
  const [neo4jUser, setNeo4jUser] = useState("neo4j");
  const [neo4jPass, setNeo4jPass] = useState("");
  const [pgExe, setPgExe] = useState("");
  const [redisExe, setRedisExe] = useState("");
  const [cloudOverridesText, setCloudOverridesText] = useState("");
  const [localOverridesText, setLocalOverridesText] = useState("");

  const openSettings = () => {
    if (!profile) return;
    setEnvPath(profile.env_file_path ?? "");
    setPgUser(profile.db.pg_user);
    setPgDb(profile.db.pg_database);
    setPgPass("");
    setRedisPass("");
    setNeo4jUser(profile.db.neo4j_user);
    setNeo4jPass("");
    setPgExe(tools.postgres_client_path ?? "");
    setRedisExe(tools.redis_client_path ?? "");
    setCloudOverridesText(formatEnvOverrides(profile.env_cloud_overrides));
    setLocalOverridesText(formatEnvOverrides(profile.env_local_overrides));
    setSettingsOpen(true);
  };

  const switchKind = (next: DbKind) => {
    setDbKind(next);
    setQuery(DEFAULT_QUERIES[next]);
  };

  const copyConnUrl = () => {
    if (!profile) return;
    const url =
      dbKind === "postgres"
        ? `postgresql://${profile.db.pg_user}:***@127.0.0.1:${profile.db.pg_local_port}/${profile.db.pg_database}`
        : dbKind === "redis"
          ? `redis://127.0.0.1:${profile.db.redis_local_port}/${profile.db.redis_db}`
          : `http://127.0.0.1:${profile.db.neo4j_http_local_port}`;
    navigator.clipboard.writeText(url);
    onToast(`已复制脱敏连接串：${url}`);
  };

  const exportCsv = () => {
    if (!queryResult) return;
    const csv = toCsv(queryResult.columns, queryResult.rows);
    const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `dtm_${dbKind}_${Date.now()}.csv`;
    a.click();
    URL.revokeObjectURL(url);
    onToast("已导出 CSV 文件");
  };

  const filteredSnippets = snippets.filter((s) => s.db_kind === dbKind);
  const filteredHistory = queryHistory.filter((h) => h.db_kind === dbKind);

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-[19px] font-semibold tracking-tight">
          {t("轻量查库", "DB Console")}
        </h1>

        <button
          onClick={() => setReadOnlyLock(!readOnlyLock)}
          className={`inline-flex items-center gap-1.5 px-3 py-1.5 rounded-full text-[12px] font-medium border transition cursor-pointer ${
            readOnlyLock
              ? "bg-emerald-500/10 text-emerald-600 border-emerald-500/30"
              : "bg-amber-500/10 text-amber-600 border-amber-500/30"
          }`}
        >
          {readOnlyLock ? <Lock className="w-3.5 h-3.5" /> : <LockOpen className="w-3.5 h-3.5" />}
          {readOnlyLock ? t("只读锁：开启", "Read-Only: ON") : t("只读锁：已解锁", "Read-Only: OFF")}
        </button>
      </div>

      {/* Liquid Glass DB Switcher & External Tools Bar */}
      <div className="liquid-glass rounded-2xl p-2.5 flex flex-wrap items-center justify-between gap-3">
        <SpringSegmented
          id="db-kind"
          value={dbKind}
          onChange={switchKind}
          options={[
            { value: "postgres", label: "PostgreSQL" },
            { value: "redis", label: "Redis" },
            { value: "neo4j", label: "Neo4j" },
          ]}
        />

        {profile && (
          <div className="flex items-center gap-1.5">
            <button
              onClick={copyConnUrl}
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] text-[var(--text-secondary)] hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <Copy className="w-3.5 h-3.5" />
              {t("复制连接串", "Copy URI")}
            </button>
            <button
              onClick={() => onLaunchClient(profile.id, dbKind)}
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] text-[var(--accent)] hover:bg-[var(--accent)]/10 transition cursor-pointer font-medium"
            >
              <ExternalLink className="w-3.5 h-3.5" />
              {dbKind === "neo4j"
                ? t("打开 Neo4j Browser", "Open Neo4j Browser")
                : dbKind === "postgres"
                  ? t("唤起 PG 客户端", "Launch PG Client")
                  : t("唤起 Redis 客户端", "Launch Redis Client")}
            </button>
            <button
              onClick={openSettings}
              className="nordic-subtle inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-[12px] font-medium hover:bg-[var(--hover)] transition cursor-pointer"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              {t("连接与 .env 设置", "Connection & .env")}
            </button>
          </div>
        )}
      </div>

      {/* Snippets Bar */}
      <div className="flex items-center gap-2 flex-wrap text-[12px]">
        <span className="inline-flex items-center gap-1 text-[var(--text-muted)]">
          <Bookmark className="w-3.5 h-3.5" />
          快捷收藏：
        </span>
        {filteredSnippets.map((s) => (
          <div
            key={s.id}
            className="group/snip inline-flex items-center rounded-full liquid-glass hover:border-[var(--border-strong)] transition"
          >
            <button
              onClick={() => setQuery(s.query)}
              className="pl-3 pr-2 py-1 text-[var(--text-primary)] cursor-pointer"
            >
              {s.name}
            </button>
            <button
              onClick={() => {
                onDeleteSnippet(s.id);
                onToast(`已删除收藏「${s.name}」`);
              }}
              title="删除此收藏"
              className="pr-2 pl-0.5 py-1 text-[var(--text-muted)] hover:text-rose-500 opacity-0 group-hover/snip:opacity-100 transition cursor-pointer"
            >
              <X className="w-3 h-3" />
            </button>
          </div>
        ))}
        <button
          onClick={() => {
            if (!query.trim()) return;
            setSnippetName("");
            setSnippetModalOpen(true);
          }}
          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[var(--accent)] hover:bg-[var(--accent)]/10 transition cursor-pointer font-medium"
        >
          <Plus className="w-3.5 h-3.5" />
          {t("收藏", "Save")}
        </button>
        <button
          onClick={() => setShowHistory(!showHistory)}
          className={`ml-auto inline-flex items-center gap-1 px-2.5 py-1 rounded-full transition cursor-pointer ${
            showHistory
              ? "bg-[var(--accent)]/15 text-[var(--accent)] font-medium"
              : "text-[var(--text-secondary)] hover:bg-[var(--hover)]"
          }`}
        >
          <History className="w-3.5 h-3.5" />
          {t("历史", "History")} ({filteredHistory.length})
        </button>
      </div>

      {/* Collapsible SQLite Query History Panel */}
      {showHistory && (
        <div className="liquid-glass rounded-2xl p-3 space-y-2 max-h-[180px] overflow-y-auto">
          <div className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)] px-1">
            <span>最近查询记录（点击回填）</span>
            {filteredHistory.length > 0 && (
              <button
                onClick={onClearHistory}
                className="inline-flex items-center gap-1 text-rose-500 hover:underline cursor-pointer"
              >
                <Trash2 className="w-3 h-3" />
                清空历史
              </button>
            )}
          </div>
          {filteredHistory.length === 0 ? (
            <div className="py-4 text-center text-[12px] text-[var(--text-muted)]">
              暂无历史查询记录
            </div>
          ) : (
            <div className="space-y-1">
              {filteredHistory.slice(0, 20).map((item) => (
                <button
                  key={item.id}
                  onClick={() => {
                    setQuery(item.query);
                    setShowHistory(false);
                  }}
                  className="w-full text-left px-2.5 py-1.5 rounded-lg hover:bg-[var(--hover)] flex items-center justify-between gap-3 transition cursor-pointer"
                >
                  <span className="font-mono text-[11.5px] truncate text-[var(--text-primary)]">
                    {item.query}
                  </span>
                  <span
                    className={`font-mono text-[10.5px] shrink-0 ${
                      item.ok ? "text-emerald-600" : "text-rose-500"
                    }`}
                  >
                    {item.ok ? `${item.row_count}行 · ${item.elapsed_ms}ms` : "失败"}
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Theme-Harmonious Query Editor Card */}
      <div className="editor-surface rounded-2xl overflow-hidden">
        <div className="px-4 py-2 border-b border-[var(--border)] bg-[var(--subtle)] flex items-center justify-between text-[11.5px] text-[var(--text-secondary)]">
          <div className="flex items-center gap-2">
            <TerminalSquare className="w-3.5 h-3.5 text-[var(--accent)]" />
            <span className="font-mono font-medium text-[var(--text-primary)]">
              {dbKind === "postgres"
                ? "PostgreSQL · SQL"
                : dbKind === "redis"
                  ? "Redis"
                  : "Neo4j · Cypher"}
            </span>
          </div>
          <span className="font-mono text-[11px] text-[var(--text-muted)]">Ctrl + Enter</span>
        </div>

        <SqlHighlightEditor
          value={query}
          onChange={setQuery}
          dbKind={dbKind}
          onExecute={executeWithParams}
          placeholder={t(
            "输入 SQL / Cypher / Redis 命令，支持 {{参数名}} 模板占位符...",
            "Enter SQL / Cypher / Redis query, supports {{param}} placeholders..."
          )}
        />

        {detectedParams.length > 0 && (
          <div className="px-4 py-2 border-t border-[var(--border)] bg-[var(--accent)]/[0.04] flex flex-wrap items-center gap-2.5 text-[12px]">
            <span className="inline-flex items-center gap-1 text-[var(--accent)] font-medium shrink-0">
              <Variable className="w-3.5 h-3.5" />
              模板参数：
            </span>
            {detectedParams.map((key) => (
              <label key={key} className="inline-flex items-center gap-1.5">
                <span className="font-mono text-[11px] text-[var(--text-secondary)]">
                  {key}
                </span>
                <input
                  value={paramValues[key] ?? ""}
                  onChange={(e) =>
                    setParamValues((prev) => ({ ...prev, [key]: e.target.value }))
                  }
                  placeholder={`输入 ${key}`}
                  className="w-36 px-2 py-1 rounded-md bg-[var(--card)] border border-[var(--border)] font-mono text-[11.5px] outline-none focus:border-[var(--accent)]"
                />
              </label>
            ))}
          </div>
        )}

        <div className="px-4 py-2.5 border-t border-[var(--border)] bg-[var(--subtle)] flex items-center justify-between">
          <span className="text-[11.5px] text-[var(--text-muted)]">
            {readOnlyLock ? t("只读保护中", "Read-only guard active") : t("已解锁写操作", "Write operations unlocked")}
          </span>
          <button
            disabled={!profile || isLoading}
            onClick={executeWithParams}
            className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-lg text-[12.5px] font-medium bg-[var(--primary-bg)] text-[var(--primary-fg)] hover:opacity-90 disabled:opacity-50 transition cursor-pointer shadow-sm"
          >
            <Play className="w-3.5 h-3.5" />
            {isLoading ? t("查询中...", "Running...") : t("执行查询", "Run Query")}
          </button>
        </div>
      </div>

      {/* Results Table */}
      {queryResult && (
        <div className="nordic-card rounded-2xl p-4 space-y-3">
          <div className="flex items-center justify-between text-[12px]">
            <div className="flex items-center gap-2">
              <span className="font-semibold">查询结果</span>
              <span className="font-mono px-2 py-0.5 rounded bg-[var(--subtle)] text-[var(--text-muted)]">
                <NumberFlow value={queryResult.rows.length} /> 行 ·{" "}
                <NumberFlow value={queryResult.elapsed_ms} suffix=" ms" />
              </span>
              {queryResult.truncated && (
                <span className="px-2 py-0.5 rounded-full bg-amber-500/12 text-amber-600">
                  已截断至前 500 行
                </span>
              )}
              {queryResult.notice && (
                <span className="px-2 py-0.5 rounded-full bg-emerald-500/12 text-emerald-600">
                  {queryResult.notice}
                </span>
              )}
              {baseline && baseline.dbKind === dbKind && (
                <span className="px-2 py-0.5 rounded-full bg-[var(--accent)]/12 text-[var(--accent)] font-mono text-[11px]">
                  基线 {baseline.capturedAt} · 行数Δ{" "}
                  {queryResult.rows.length - baseline.result.rows.length >= 0 ? "+" : ""}
                  {queryResult.rows.length - baseline.result.rows.length}
                </span>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => {
                  if (baseline && baseline.dbKind === dbKind) {
                    setBaseline(null);
                    onToast("已取消基线对比");
                  } else {
                    setBaseline({
                      dbKind,
                      result: queryResult,
                      capturedAt: new Date().toLocaleTimeString(),
                    });
                    onToast("已钉住当前结果为实验基线，再次查询将自动高亮数值变化");
                  }
                }}
                className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-lg cursor-pointer transition ${
                  baseline && baseline.dbKind === dbKind
                    ? "bg-[var(--accent)]/15 text-[var(--accent)] font-medium"
                    : "nordic-subtle hover:bg-[var(--hover)]"
                }`}
              >
                {baseline && baseline.dbKind === dbKind ? (
                  <>
                    <PinOff className="w-3.5 h-3.5" />
                    清除基线
                  </>
                ) : (
                  <>
                    <Pin className="w-3.5 h-3.5" />
                    钉住基线
                  </>
                )}
              </button>
              {queryResult.rows.length > 0 && (
                <button
                  onClick={exportCsv}
                  className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
                >
                  <Download className="w-3.5 h-3.5" />
                  导出 CSV
                </button>
              )}
            </div>
          </div>

          {queryResult.rows.length === 0 ? (
            <div className="py-6 text-center text-[12.5px] text-[var(--text-muted)]">
              执行成功，无返回行。
            </div>
          ) : (
            <div className="overflow-auto max-h-[300px] rounded-xl border border-[var(--border)] select-text bg-white dark:bg-[#12151e]">
              <table className="w-full text-left border-collapse font-mono text-[12px]">
                <thead className="sticky top-0 z-10 bg-[#f3f4f6] dark:bg-[#1c212c] border-b border-[var(--border)] shadow-[0_1px_0_var(--border)]">
                  <tr>
                    {queryResult.columns.map((c, idx) => (
                      <th key={idx} className="px-3 py-2 font-semibold text-[var(--text-primary)] whitespace-nowrap bg-[#f3f4f6] dark:bg-[#1c212c]">
                        {c}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-[var(--border)]">
                  {queryResult.rows.map((row, rIdx) => {
                    const baseRow = baselineRowMap?.get(row[0] ?? "");
                    return (
                      <tr key={rIdx} className="hover:bg-[var(--hover)]/60">
                        {row.map((cell, cIdx) => {
                          let deltaBadge: React.ReactNode = null;
                          if (baseRow && cIdx > 0) {
                            const curNum = Number(cell);
                            const prevNum = Number(baseRow[cIdx]);
                            if (
                              cell.trim() !== "" &&
                              baseRow[cIdx]?.trim() !== "" &&
                              !Number.isNaN(curNum) &&
                              !Number.isNaN(prevNum)
                            ) {
                              const diff = curNum - prevNum;
                              if (diff !== 0) {
                                deltaBadge = (
                                  <span
                                    className={`ml-1.5 px-1.5 py-0.5 rounded text-[10.5px] font-semibold ${
                                      diff > 0
                                        ? "bg-emerald-500/15 text-emerald-600"
                                        : "bg-rose-500/15 text-rose-600"
                                    }`}
                                  >
                                    {diff > 0 ? `+${diff}` : diff}
                                  </span>
                                );
                              }
                            }
                          }
                          return (
                            <td
                              key={cIdx}
                              className={`px-3 py-1.5 whitespace-nowrap ${
                                cell === "NULL"
                                  ? "text-[var(--text-muted)]"
                                  : "text-[var(--text-secondary)]"
                              }`}
                            >
                              {cell}
                              {deltaBadge}
                            </td>
                          );
                        })}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* Compact .env Mode Bar (placed cleanly below results so editor -> results stay contiguous) */}
      {profile?.env_file_path && (
        <div className="nordic-card rounded-2xl px-4 py-2.5 flex items-center justify-between gap-3 text-[12px]">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-medium text-[var(--text-secondary)] shrink-0">.env</span>
            <span
              title={profile.env_file_path}
              className="font-mono text-[11px] text-[var(--text-muted)] truncate"
            >
              {profile.env_file_path}
            </span>
            {envReport && (
              <span className="px-2 py-0.5 rounded-full bg-emerald-500/12 text-emerald-600 text-[11px] shrink-0">
                {envReport.summary}
              </span>
            )}
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              onClick={() => onInspectEnv(profile.id)}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              <FileSearch className="w-3.5 h-3.5" />
              {t("预检", "Inspect")}
            </button>
            <button
              onClick={() => {
                if (Object.keys(profile.env_cloud_overrides ?? {}).length === 0) {
                  openSettings();
                  onToast(
                    t(
                      "尚未配置云端覆盖键值；如云端与本地端口/密码一致则无需改 .env",
                      "No cloud .env overrides configured; skip if local & cloud share identical ports/passwords"
                    )
                  );
                  return;
                }
                onSwitchEnv(profile.id, true);
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg bg-[var(--accent)]/12 text-[var(--accent)] font-medium cursor-pointer"
            >
              <Cloud className="w-3.5 h-3.5" />
              {t("云端", "Cloud")}
            </button>
            <button
              onClick={() => {
                if (Object.keys(profile.env_local_overrides ?? {}).length === 0) {
                  openSettings();
                  onToast(
                    t(
                      "尚未配置本地覆盖键值；如云端与本地端口/密码一致则无需改 .env",
                      "No local .env overrides configured; skip if local & cloud share identical ports/passwords"
                    )
                  );
                  return;
                }
                onSwitchEnv(profile.id, false);
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg nordic-subtle hover:bg-[var(--hover)] cursor-pointer"
            >
              <Laptop className="w-3.5 h-3.5" />
              {t("本地", "Local")}
            </button>
          </div>
        </div>
      )}

      {/* Save Snippet Modal */}
      <Modal
        open={snippetModalOpen}
        onClose={() => setSnippetModalOpen(false)}
        title="保存快捷收藏"
        subtitle="支持在语句中使用 {{参数名}} 占位符自动生成参数输入框"
        widthClass="max-w-[420px]"
      >
        <div className="space-y-3 text-[12.5px]">
          <div>
            <label className="block text-[var(--text-secondary)] mb-1">收藏名称</label>
            <input
              autoFocus
              value={snippetName}
              onChange={(e) => setSnippetName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && snippetName.trim()) {
                  onSaveSnippet({
                    id: `snip-${Date.now()}`,
                    name: snippetName.trim(),
                    db_kind: dbKind,
                    query: query.trim(),
                  });
                  setSnippetModalOpen(false);
                  onToast("已收藏当前查询语句");
                }
              }}
              placeholder="例如：查看最近 20 条记录"
              className="w-full px-3 py-2 rounded-lg nordic-subtle outline-none focus:ring-2 focus:ring-[var(--accent)]/30"
            />
          </div>
          <div className="flex justify-end gap-2 pt-2 border-t border-[var(--border)]">
            <button
              onClick={() => setSnippetModalOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              取消
            </button>
            <button
              disabled={!snippetName.trim()}
              onClick={() => {
                onSaveSnippet({
                  id: `snip-${Date.now()}`,
                  name: snippetName.trim(),
                  db_kind: dbKind,
                  query: query.trim(),
                });
                setSnippetModalOpen(false);
                onToast("已收藏当前查询语句");
              }}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium disabled:opacity-50 cursor-pointer"
            >
              保存收藏
            </button>
          </div>
        </div>
      </Modal>

      {/* DB / .env / External Client Settings Modal */}
      <Modal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        title="数据库连接、外联工具与 .env 配置"
        subtitle="密码仅存于系统密钥链（Windows 凭据管理器），绝不明文写入 config.toml"
        widthClass="max-w-[540px]"
      >
        <div className="space-y-3.5 text-[12.5px]">
          <div className="nordic-subtle rounded-xl p-3 space-y-2">
            <div className="flex items-center justify-between">
              <span className="font-medium">本地项目 .env 路径</span>
              {profile && envPath.trim() && (
                <button
                  onClick={() => {
                    onImportEnv(profile.id, envPath.trim());
                    setSettingsOpen(false);
                  }}
                  className="text-[12px] text-[var(--accent)] hover:underline cursor-pointer"
                >
                  从 .env 反向导入
                </button>
              )}
            </div>
            <input
              value={envPath}
              onChange={(e) => setEnvPath(e.target.value)}
              placeholder="E:/Projects/my-app/.env"
              className="w-full px-3 py-1.5 rounded-lg bg-[var(--card)] border border-[var(--border)] font-mono outline-none"
            />
          </div>

          <div className="grid grid-cols-3 gap-2.5">
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">PG 用户名</label>
              <input
                value={pgUser}
                onChange={(e) => setPgUser(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">PG 数据库名</label>
              <input
                value={pgDb}
                onChange={(e) => setPgDb(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">PG 密码 (keyring)</label>
              <input
                type="password"
                value={pgPass}
                onChange={(e) => setPgPass(e.target.value)}
                placeholder={profile?.db.pg_password_secret_ref ? "已配置，留空不变" : "请输入密码"}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>

          <div className="grid grid-cols-3 gap-2.5">
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Redis 密码</label>
              <input
                type="password"
                value={redisPass}
                onChange={(e) => setRedisPass(e.target.value)}
                placeholder="无密码可留空"
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Neo4j 用户名</label>
              <input
                value={neo4jUser}
                onChange={(e) => setNeo4jUser(e.target.value)}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">Neo4j 密码</label>
              <input
                type="password"
                value={neo4jPass}
                onChange={(e) => setNeo4jPass(e.target.value)}
                placeholder="留空不修改"
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                本地 PG 客户端路径 (Navicat/DBeaver)
              </label>
              <input
                value={pgExe}
                onChange={(e) => setPgExe(e.target.value)}
                placeholder="C:/Program Files/.../navicat.exe"
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                本地 Redis 客户端路径
              </label>
              <input
                value={redisExe}
                onChange={(e) => setRedisExe(e.target.value)}
                placeholder="C:/Program Files/.../RedisInsight.exe"
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono outline-none"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                {t("云端模式 .env 覆盖键值（可选，每行 KEY=VALUE）", "Cloud Mode .env Overrides (KEY=VALUE)")}
              </label>
              <textarea
                rows={3}
                value={cloudOverridesText}
                onChange={(e) => setCloudOverridesText(e.target.value)}
                placeholder={"DB_HOST=127.0.0.1\nDB_PORT=5432"}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono text-[11.5px] outline-none resize-y"
              />
            </div>
            <div>
              <label className="block text-[11.5px] text-[var(--text-secondary)] mb-1">
                {t("本地 Docker 模式 .env 覆盖键值（可选，每行 KEY=VALUE）", "Local Docker .env Overrides (KEY=VALUE)")}
              </label>
              <textarea
                rows={3}
                value={localOverridesText}
                onChange={(e) => setLocalOverridesText(e.target.value)}
                placeholder={"DB_HOST=127.0.0.1\nDB_PORT=15432"}
                className="w-full px-2.5 py-1.5 rounded-lg nordic-subtle font-mono text-[11.5px] outline-none resize-y"
              />
            </div>
          </div>

          <div className="flex justify-end gap-2 pt-3 border-t border-[var(--border)]">
            <button
              onClick={() => setSettingsOpen(false)}
              className="px-3.5 py-1.5 rounded-lg nordic-subtle cursor-pointer"
            >
              {t("取消", "Cancel")}
            </button>
            <button
              onClick={() => {
                if (!profile) return;
                const nextProfile: ServerProfile = {
                  ...profile,
                  env_cloud_overrides: parseEnvOverrides(cloudOverridesText),
                  env_local_overrides: parseEnvOverrides(localOverridesText),
                  db: {
                    ...profile.db,
                    pg_user: pgUser.trim() || "postgres",
                    pg_database: pgDb.trim() || "postgres",
                    neo4j_user: neo4jUser.trim() || "neo4j",
                  },
                };
                onSaveDbSettings(
                  profile.id,
                  nextProfile,
                  envPath.trim(),
                  pgPass,
                  redisPass,
                  neo4jPass,
                  {
                    postgres_client_path: pgExe.trim() || null,
                    redis_client_path: redisExe.trim() || null,
                  }
                );
                setSettingsOpen(false);
              }}
              className="px-4 py-1.5 rounded-lg bg-[var(--primary-bg)] text-[var(--primary-fg)] font-medium cursor-pointer"
            >
              {t("保存设置", "Save Settings")}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
};
