export type ThemeMode = "system" | "dark" | "light";
export type UiLanguage = "zh_cn" | "en_us";
export type DbKind = "postgres" | "redis" | "neo4j";
export type ForwardMode = "local" | "remote" | "dynamic_socks5";
export type ServiceKind = "postgres" | "redis" | "neo4j_bolt" | "neo4j_http" | "custom";
export type DockerOp = "start" | "stop" | "restart";
export type SyncDirection = "pull" | "push" | "backup_only";
export type SyncStage =
  | "idle"
  | "pre_check"
  | "local_snapshot"
  | "prepare_target"
  | "transfer"
  | "restore"
  | "cleanup"
  | "completed"
  | "failed"
  | "cancelled";

export type AuthMethod =
  | { type: "private_key"; path: string; passphrase_secret_ref?: string | null }
  | { type: "ssh_agent" }
  | { type: "password"; secret_ref: string };

export interface TunnelRule {
  id: string;
  name: string;
  mode: ForwardMode;
  service: ServiceKind;
  local_host: string;
  local_port: number;
  remote_host: string;
  remote_port: number;
  auto_start: boolean;
  linked_container?: string | null;
  auto_wake_container: boolean;
}

export interface DbConnectionConfig {
  pg_user: string;
  pg_database: string;
  pg_local_port: number;
  pg_password_secret_ref?: string | null;
  redis_local_port: number;
  redis_db: number;
  redis_password_secret_ref?: string | null;
  neo4j_http_local_port: number;
  neo4j_user: string;
  neo4j_database: string;
  neo4j_password_secret_ref?: string | null;
}

export interface SyncProfileConfig {
  local_pg_container: string;
  remote_pg_container: string;
  local_neo4j_container: string;
  remote_neo4j_container: string;
  daily_readonly_backup: boolean;
}

export interface TunnelPreset {
  id: string;
  name: string;
  description: string;
  tunnel_ids: string[];
  remote_container_groups?: string[];
  local_service_groups?: string[];
}

export interface LocalServiceConfig {
  id: string;
  name: string;
  group: string;
  command: string;
  cwd: string;
  port?: number | null;
  env: Record<string, string>;
}

export type LocalServiceState =
  | { state: "stopped" }
  | { state: "starting" }
  | { state: "running" }
  | { state: "exited"; code?: number | null }
  | { state: "error"; message: string };

export interface LocalServiceRuntimeStatus {
  id: string;
  state: LocalServiceState;
  pid?: number | null;
  port_ready?: boolean | null;
  started_at?: string | null;
  last_error?: string | null;
  log_count: number;
}

export interface CloudCheckpointInfo {
  id: string;
  profile_id: string;
  name: string;
  note: string;
  created_at: string;
  pg_container?: string | null;
  pg_database?: string | null;
  pg_size_bytes: number;
  neo4j_container?: string | null;
  neo4j_size_bytes: number;
  total_bytes: number;
}

export interface CloudCheckpointProgress {
  profile_id: string;
  action: string;
  message: string;
  percent: number;
  is_running: boolean;
  updated_at: string;
}

export interface ServerProfile {
  id: string;
  name: string;
  host: string;
  ssh_port: number;
  username: string;
  auth: AuthMethod;
  jump_host_profile_id?: string | null;
  tunnels: TunnelRule[];
  env_file_path?: string | null;
  env_cloud_overrides: Record<string, string>;
  env_local_overrides: Record<string, string>;
  db: DbConnectionConfig;
  sync: SyncProfileConfig;
  presets: TunnelPreset[];
}

export interface QuerySnippet {
  id: string;
  name: string;
  db_kind: DbKind;
  query: string;
}

export interface ExternalToolsConfig {
  postgres_client_path?: string | null;
  redis_client_path?: string | null;
}

export interface AgentConfig {
  base_url: string;
  model: string;
  api_key_secret_ref?: string | null;
  max_tool_steps: number;
  active_project?: string | null;
}

export interface UiConfig {
  theme: ThemeMode;
  language: UiLanguage;
  auto_launch: boolean;
}

export interface AppConfig {
  profiles: ServerProfile[];
  ui: UiConfig;
  snippets: QuerySnippet[];
  external_tools: ExternalToolsConfig;
  agent: AgentConfig;
  local_services: LocalServiceConfig[];
}

export type TunnelState =
  | { state: "stopped" }
  | { state: "connecting" }
  | { state: "connected" }
  | { state: "reconnecting"; attempt: number }
  | { state: "error"; message: string };

export interface TunnelRuntimeStatus {
  profile_id: string;
  tunnel_id: string;
  state: TunnelState;
  active_connections: number;
  bytes_tx: number;
  bytes_rx: number;
  tx_rate_bps: number;
  rx_rate_bps: number;
  connected_since?: string | null;
  reconnect_count: number;
  service_healthy?: boolean | null;
}

export interface MetricPoint {
  timestamp: string;
  cpu_percent: number;
  mem_percent: number;
}

export interface ServerMetrics {
  profile_id: string;
  cpu_percent: number;
  mem_used_mb: number;
  mem_total_mb: number;
  swap_used_mb: number;
  swap_total_mb: number;
  disk_used_gb: number;
  disk_total_gb: number;
  collected_at: string;
  trend: MetricPoint[];
}

export interface ContainerInfo {
  profile_id?: string;
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  mem_usage_mb?: number | null;
  mem_limit_mb?: number | null;
  cpu_percent?: number | null;
  oom_killed: boolean;
  project?: string | null;
}

export interface DockerDiskUsage {
  profile_id: string;
  images_size: string;
  images_reclaimable: string;
  containers_size: string;
  build_cache_size: string;
  build_cache_reclaimable: string;
}

export interface SyncProgress {
  profile_id: string;
  direction: SyncDirection;
  stage: SyncStage;
  percent: number;
  message: string;
  is_running: boolean;
  updated_at: string;
}

export interface LocalSnapshotInfo {
  id: string;
  profile_id: string;
  label?: string | null;
  source?: string | null;
  created_at: string;
  size_bytes: number;
  databases: string[];
  path: string;
}

export interface LocalSnapshotStats {
  snapshot_count: number;
  max_retained: number;
  total_bytes: number;
  items: LocalSnapshotInfo[];
}

export interface PreflightCheckItem {
  step: string;
  ok: boolean;
  detail: string;
  fix_hint?: string | null;
}

export interface PreflightReport {
  profile_id: string;
  all_passed: boolean;
  items: PreflightCheckItem[];
  checked_at: string;
}

export interface DiagnosticLogEntry {
  timestamp: string;
  level: "info" | "warn" | "error";
  source: string;
  message: string;
}

export type PromptKind =
  | {
      kind: "host_key_verify";
      profile_id: string;
      host: string;
      port: number;
      algorithm: string;
      fingerprint_sha256: string;
      fingerprint_changed: boolean;
    }
  | {
      kind: "l3_approval";
      action: string;
      target: string;
      summary: string;
    };

export interface PendingPrompt {
  id: string;
  created_at: string;
  detail: PromptKind;
}

export interface DbQueryResult {
  columns: string[];
  rows: string[][];
  elapsed_ms: number;
  truncated: boolean;
  notice?: string | null;
}

export interface EnvKeyDiff {
  key: string;
  current_value?: string | null;
  expected_cloud?: string | null;
  matches_tunnel: boolean;
}

export interface EnvInspectionReport {
  profile_id: string;
  env_path: string;
  exists: boolean;
  diffs: EnvKeyDiff[];
  summary: string;
}

export interface AgentChatMessage {
  id: string;
  role: "user" | "assistant" | "tool";
  content: string;
  tool_name?: string | null;
  timestamp: string;
}

export interface AgentSessionSummary {
  id: string;
  title: string;
  profile_id?: string | null;
  updated_at: string;
  message_count: number;
}

export interface QueryHistoryEntry {
  id: number;
  profile_id: string;
  db_kind: DbKind;
  query: string;
  elapsed_ms: number;
  row_count: number;
  ok: boolean;
  created_at: string;
}

export interface LocalHostMetrics {
  cpu_percent: number;
  mem_used_mb: number;
  mem_total_mb: number;
  mem_percent: number;
}

export interface AgentTokenUsage {
  prompt_tokens: number;
  cached_tokens: number;
  completion_tokens: number;
  total_tokens: number;
  requests: number;
}

export interface FullSnapshot {
  config: AppConfig;
  tunnels: TunnelRuntimeStatus[];
  metrics: ServerMetrics[];
  containers: ContainerInfo[];
  snapshot_stats: LocalSnapshotStats;
  sync_progress?: SyncProgress | null;
  pending_prompts: PendingPrompt[];
  recent_logs: DiagnosticLogEntry[];
  agent_sessions: AgentSessionSummary[];
  active_agent_session_id?: string | null;
  agent_messages: AgentChatMessage[];
  agent_busy: boolean;
  agent_usage?: AgentTokenUsage;
  local_host_metrics?: LocalHostMetrics | null;
  query_history: QueryHistoryEntry[];
  custom_container_groups: Record<string, string[]>;
  container_group_overrides: Record<string, Record<string, string>>;
  local_services_runtime: LocalServiceRuntimeStatus[];
  cloud_checkpoints: Record<string, CloudCheckpointInfo[]>;
  cloud_checkpoint_progress?: CloudCheckpointProgress | null;
  daemon_started_at?: string | null;
}

export interface ConnectionTestResult {
  profile_id: string;
  ok: boolean;
  rtt_ms?: number | null;
  message: string;
}

export interface DaemonStatusPayload {
  connected: boolean;
  daemon_version?: string | null;
  error?: string | null;
}

export type IpcResponse =
  | { type: "welcome"; protocol_version: number; daemon_version: string }
  | { type: "pong" }
  | { type: "snapshot" } & FullSnapshot
  | { type: "ok" }
  | { type: "connection_test" } & ConnectionTestResult
  | { type: "preflight" } & PreflightReport
  | { type: "docker_disk" } & DockerDiskUsage
  | { type: "db_query" } & DbQueryResult
  | { type: "env_inspection" } & EnvInspectionReport
  | { type: "container_logs"; container_name: string; logs: string }
  | { type: "local_service_logs"; service_id: string; lines: string[] }
  | { type: "cloud_checkpoints"; profile_id: string; items: CloudCheckpointInfo[] }
  | { type: "cloud_checkpoint_created"; item: CloudCheckpointInfo }
  | { type: "exported_config"; toml_content: string }
  | { type: "imported_profiles"; count: number }
  | { type: "port_conflict"; port: number; pid: number; process_name: string }
  | { type: "error"; message: string };
