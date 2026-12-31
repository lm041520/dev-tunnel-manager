use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TunnelState {
    Stopped,
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortConflict {
    pub port: u16,
    pub pid: u32,
    pub process_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelRuntimeStatus {
    pub profile_id: String,
    pub tunnel_id: String,
    pub state: TunnelState,
    pub active_connections: u32,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
    /// Instantaneous upload throughput in bytes/sec.
    pub tx_rate_bps: u64,
    /// Instantaneous download throughput in bytes/sec.
    pub rx_rate_bps: u64,
    /// Timestamp when the current continuous session became connected (for Uptime).
    pub connected_since: Option<DateTime<Utc>>,
    /// Number of automatic reconnections since the tunnel was started.
    pub reconnect_count: u32,
    pub rtt_ms: Option<u32>,
    pub rtt_jitter_ms: Option<u32>,
    pub service_healthy: Option<bool>,
    pub last_error: Option<String>,
}

/// Compact sample stored in the in-memory ring buffer for GUI sparklines.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct MetricsTrendPoint {
    pub cpu_percent: f32,
    pub mem_percent: f32,
    pub swap_percent: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerMetrics {
    pub profile_id: String,
    pub cpu_percent: f32,
    pub mem_used_mb: u64,
    pub mem_total_mb: u64,
    pub swap_used_mb: u64,
    pub swap_total_mb: u64,
    pub disk_used_gb: f32,
    pub disk_total_gb: f32,
    /// Rolling in-memory trend points (e.g. last 10–15 minutes) for sparkline rendering.
    #[serde(default)]
    pub trend: Vec<MetricsTrendPoint>,
    pub sampled_at: Option<DateTime<Utc>>,
}

impl ServerMetrics {
    pub fn mem_usage_percent(&self) -> f32 {
        if self.mem_total_mb == 0 {
            0.0
        } else {
            (self.mem_used_mb as f32 / self.mem_total_mb as f32) * 100.0
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerInfo {
    #[serde(default)]
    pub profile_id: String,
    pub id: String,
    pub name: String,
    pub image: String,
    pub status: String,
    pub state: String,
    pub oom_killed: bool,
    /// Populated on-demand only while the GUI Monitor tab is active.
    pub cpu_percent: Option<f32>,
    /// Populated on-demand only while the GUI Monitor tab is active.
    pub mem_used_mb: Option<u64>,
    pub mem_limit_mb: Option<u64>,
    pub restart_policy: Option<String>,
    #[serde(default)]
    pub mounts_summary: Vec<String>,
    #[serde(default)]
    pub ports_summary: Vec<String>,
    /// Docker Compose project label (`com.docker.compose.project`) or inferred prefix group.
    #[serde(default)]
    pub project: Option<String>,
}

/// Output of on-demand `docker system df`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DockerDiskUsage {
    pub profile_id: String,
    pub images_size: String,
    pub images_reclaimable: String,
    pub containers_size: String,
    pub build_cache_size: String,
    pub build_cache_reclaimable: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection {
    Pull,
    Push,
    BackupOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStage {
    Idle,
    PreCheck,
    LocalSnapshot,
    PrepareTarget,
    Transfer,
    Restore,
    Cleanup,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProgress {
    pub profile_id: String,
    pub direction: SyncDirection,
    pub stage: SyncStage,
    pub percent: f32,
    pub message: String,
    pub is_running: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSnapshotInfo {
    pub id: String,
    pub profile_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    pub created_at: DateTime<Utc>,
    pub size_bytes: u64,
    pub databases: Vec<String>,
    pub path: String,
}

/// Summary of local `snapshots/` directory usage (rolling max 5 snapshots).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocalSnapshotStats {
    pub snapshot_count: usize,
    pub max_retained: usize,
    pub total_bytes: u64,
    #[serde(default)]
    pub items: Vec<LocalSnapshotInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightCheckItem {
    pub step: String,
    pub ok: bool,
    pub detail: String,
    pub fix_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub profile_id: String,
    pub all_passed: bool,
    pub items: Vec<PreflightCheckItem>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticLevel {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticLogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: DiagnosticLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub profile_id: String,
    pub ok: bool,
    pub rtt_ms: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromptKind {
    HostKeyVerify {
        profile_id: String,
        host: String,
        port: u16,
        algorithm: String,
        fingerprint_sha256: String,
        fingerprint_changed: bool,
    },
    L3Approval {
        action: String,
        target: String,
        summary: String,
    },
}

/// Interactive confirmation item persisted in daemon memory so ephemeral GUIs never miss prompts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPrompt {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub detail: PromptKind,
}

/// Tabular or key-value result returned by the lightweight database query service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub elapsed_ms: u32,
    pub truncated: bool,
    pub notice: Option<String>,
}

impl DbQueryResult {
    /// Formats the query result into RFC 4180 CSV text.
    pub fn to_csv(&self) -> String {
        fn escape_csv(cell: &str) -> String {
            if cell.contains(',') || cell.contains('"') || cell.contains('\n') || cell.contains('\r')
            {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell.to_string()
            }
        }

        let mut out = String::new();
        if !self.columns.is_empty() {
            let hdr: Vec<String> = self.columns.iter().map(|c| escape_csv(c)).collect();
            out.push_str(&hdr.join(","));
            out.push('\n');
        }
        for row in &self.rows {
            let cells: Vec<String> = row.iter().map(|c| escape_csv(c)).collect();
            out.push_str(&cells.join(","));
            out.push('\n');
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvKeyDiff {
    pub key: String,
    pub current_value: Option<String>,
    pub expected_cloud: Option<String>,
    pub matches_tunnel: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvInspectionReport {
    pub profile_id: String,
    pub env_path: String,
    pub exists: bool,
    pub diffs: Vec<EnvKeyDiff>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentChatMessage {
    pub id: String,
    pub role: AgentRole,
    pub content: String,
    pub tool_name: Option<String>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSessionSummary {
    pub id: String,
    pub title: String,
    pub profile_id: Option<String>,
    pub updated_at: DateTime<Utc>,
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryHistoryEntry {
    pub id: i64,
    pub profile_id: String,
    pub db_kind: crate::config::DbKind,
    pub query: String,
    pub elapsed_ms: u32,
    pub row_count: usize,
    pub ok: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LocalServiceState {
    Stopped,
    Starting,
    Running,
    Exited { code: Option<i32> },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalServiceRuntimeStatus {
    pub id: String,
    pub state: LocalServiceState,
    pub pid: Option<u32>,
    pub port_ready: Option<bool>,
    pub started_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub log_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudCheckpointInfo {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub created_at: DateTime<Utc>,
    pub pg_container: Option<String>,
    pub pg_database: Option<String>,
    pub pg_size_bytes: u64,
    pub neo4j_container: Option<String>,
    pub neo4j_size_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudCheckpointProgress {
    pub profile_id: String,
    pub action: String,
    pub message: String,
    pub percent: f32,
    pub is_running: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocalHostMetrics {
    pub cpu_percent: f32,
    pub mem_used_mb: u64,
    pub mem_total_mb: u64,
    pub mem_percent: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentTokenUsage {
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub requests: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FullSnapshot {
    pub config: AppConfig,
    pub tunnels: Vec<TunnelRuntimeStatus>,
    pub metrics: Vec<ServerMetrics>,
    pub containers: Vec<ContainerInfo>,
    pub snapshot_stats: LocalSnapshotStats,
    pub sync_progress: Option<SyncProgress>,
    pub pending_prompts: Vec<PendingPrompt>,
    pub recent_logs: Vec<DiagnosticLogEntry>,
    #[serde(default)]
    pub agent_sessions: Vec<AgentSessionSummary>,
    #[serde(default)]
    pub active_agent_session_id: Option<String>,
    #[serde(default)]
    pub agent_messages: Vec<AgentChatMessage>,
    #[serde(default)]
    pub agent_busy: bool,
    #[serde(default)]
    pub agent_usage: AgentTokenUsage,
    #[serde(default)]
    pub local_host_metrics: Option<LocalHostMetrics>,
    #[serde(default)]
    pub query_history: Vec<QueryHistoryEntry>,
    /// Custom user-created container groups keyed by `profile_id`.
    #[serde(default)]
    pub custom_container_groups: std::collections::HashMap<String, Vec<String>>,
    /// Manual container -> group overrides keyed by `profile_id -> (container_name -> group_name)`.
    #[serde(default)]
    pub container_group_overrides:
        std::collections::HashMap<String, std::collections::HashMap<String, String>>,
    /// Runtime status of daemon-managed local development processes.
    #[serde(default)]
    pub local_services_runtime: Vec<LocalServiceRuntimeStatus>,
    /// Remote server-side experiment checkpoints keyed by `profile_id`.
    #[serde(default)]
    pub cloud_checkpoints: std::collections::HashMap<String, Vec<CloudCheckpointInfo>>,
    #[serde(default)]
    pub cloud_checkpoint_progress: Option<CloudCheckpointProgress>,
    pub daemon_started_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub actor: String,
    pub level: String,
    pub action: String,
    pub target: String,
    pub success: bool,
    pub detail: Option<String>,
}
