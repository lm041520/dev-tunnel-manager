use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub profiles: Vec<ServerProfile>,
    #[serde(default)]
    pub alerts: AlertConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default = "default_query_snippets")]
    pub snippets: Vec<QuerySnippet>,
    #[serde(default)]
    pub external_tools: ExternalToolsConfig,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub local_services: Vec<LocalServiceConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            alerts: AlertConfig::default(),
            ui: UiConfig::default(),
            snippets: default_query_snippets(),
            external_tools: ExternalToolsConfig::default(),
            agent: AgentConfig::default(),
            local_services: Vec::new(),
        }
    }
}

/// Local development process managed by `dtm-daemon` (e.g. API server, worker, frontend dev server).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalServiceConfig {
    pub id: String,
    pub name: String,
    #[serde(default = "default_local_service_group")]
    pub group: String,
    pub command: String,
    pub cwd: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

fn default_local_service_group() -> String {
    "默认分组".to_string()
}

/// Named scene preset that starts a specific subset of tunnels (and wakes their linked containers).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tunnel_ids: Vec<String>,
    /// Optional remote Docker container groups to wake automatically (bypasses per-tunnel linked_container).
    #[serde(default)]
    pub remote_container_groups: Vec<String>,
    /// Optional local service group names to start automatically alongside this tunnel preset.
    #[serde(default)]
    pub local_service_groups: Vec<String>,
}

/// Configuration for the built-in OpenAI-compatible Ops Agent.
/// The API key itself is stored exclusively in OS `keyring` under `api_key_secret_ref`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    #[serde(default = "default_agent_base_url")]
    pub base_url: String,
    #[serde(default = "default_agent_model")]
    pub model: String,
    pub api_key_secret_ref: Option<String>,
    #[serde(default = "default_agent_max_steps")]
    pub max_tool_steps: usize,
    /// Optional active project memory slug (`memory/projects/<active_project>.md`).
    #[serde(default)]
    pub active_project: Option<String>,
}

fn default_agent_base_url() -> String {
    "https://api.openai.com/v1".to_string()
}
fn default_agent_model() -> String {
    "gpt-4o-mini".to_string()
}
fn default_agent_max_steps() -> usize {
    30
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            base_url: default_agent_base_url(),
            model: default_agent_model(),
            api_key_secret_ref: None,
            max_tool_steps: default_agent_max_steps(),
            active_project: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DbKind {
    #[default]
    Postgres,
    Redis,
    Neo4j,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuerySnippet {
    pub id: String,
    pub name: String,
    pub db_kind: DbKind,
    pub query: String,
}

fn default_query_snippets() -> Vec<QuerySnippet> {
    vec![
        QuerySnippet {
            id: "pg-tables".to_string(),
            name: "查看所有业务表".to_string(),
            db_kind: DbKind::Postgres,
            query: "SELECT table_schema, table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY table_schema, table_name LIMIT 100;".to_string(),
        },
        QuerySnippet {
            id: "pg-conns".to_string(),
            name: "活跃连接统计".to_string(),
            db_kind: DbKind::Postgres,
            query: "SELECT datname, state, count(*) AS connections FROM pg_stat_activity GROUP BY datname, state ORDER BY connections DESC;".to_string(),
        },
        QuerySnippet {
            id: "redis-overview".to_string(),
            name: "键总数 DBSIZE".to_string(),
            db_kind: DbKind::Redis,
            query: "DBSIZE".to_string(),
        },
        QuerySnippet {
            id: "redis-celery".to_string(),
            name: "Celery 默认队列长度".to_string(),
            db_kind: DbKind::Redis,
            query: "LLEN celery".to_string(),
        },
        QuerySnippet {
            id: "neo4j-counts".to_string(),
            name: "节点总数统计".to_string(),
            db_kind: DbKind::Neo4j,
            query: "MATCH (n) RETURN labels(n) AS label, count(n) AS total ORDER BY total DESC LIMIT 25".to_string(),
        },
    ]
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExternalToolsConfig {
    /// Local executable path for PostgreSQL GUI client (e.g. Navicat / DBeaver).
    pub postgres_client_path: Option<String>,
    /// Local executable path for Redis GUI client (e.g. Another Redis Desktop Manager / RedisInsight).
    pub redis_client_path: Option<String>,
}

/// Non-secret database connection metadata stored per profile; passwords live exclusively in OS `keyring`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbConnectionConfig {
    #[serde(default = "default_pg_user")]
    pub pg_user: String,
    #[serde(default = "default_pg_db")]
    pub pg_database: String,
    #[serde(default = "default_pg_port")]
    pub pg_local_port: u16,
    pub pg_password_secret_ref: Option<String>,

    #[serde(default = "default_redis_port")]
    pub redis_local_port: u16,
    #[serde(default)]
    pub redis_db: u8,
    pub redis_password_secret_ref: Option<String>,

    #[serde(default = "default_neo4j_http_port")]
    pub neo4j_http_local_port: u16,
    #[serde(default = "default_neo4j_user")]
    pub neo4j_user: String,
    #[serde(default = "default_neo4j_db")]
    pub neo4j_database: String,
    pub neo4j_password_secret_ref: Option<String>,
}

fn default_pg_user() -> String {
    "postgres".to_string()
}
fn default_pg_db() -> String {
    "postgres".to_string()
}
fn default_pg_port() -> u16 {
    5432
}
fn default_redis_port() -> u16 {
    6379
}
fn default_neo4j_http_port() -> u16 {
    7474
}
fn default_neo4j_user() -> String {
    "neo4j".to_string()
}
fn default_neo4j_db() -> String {
    "neo4j".to_string()
}

impl Default for DbConnectionConfig {
    fn default() -> Self {
        Self {
            pg_user: default_pg_user(),
            pg_database: default_pg_db(),
            pg_local_port: default_pg_port(),
            pg_password_secret_ref: None,
            redis_local_port: default_redis_port(),
            redis_db: 0,
            redis_password_secret_ref: None,
            neo4j_http_local_port: default_neo4j_http_port(),
            neo4j_user: default_neo4j_user(),
            neo4j_database: default_neo4j_db(),
            neo4j_password_secret_ref: None,
        }
    }
}

pub const MAX_JUMP_HOST_HOPS: usize = 4;

impl AppConfig {
    /// Validates ProxyJump chains across all profiles to prevent cycles and excessive hop depth.
    pub fn validate_jump_hosts(&self) -> Result<(), String> {
        let by_id: HashMap<&str, &ServerProfile> =
            self.profiles.iter().map(|p| (p.id.as_str(), p)).collect();

        for profile in &self.profiles {
            let mut visited = vec![profile.id.as_str()];
            let mut current = profile.jump_host_profile_id.as_deref();
            let mut hops = 0usize;

            while let Some(jump_id) = current {
                hops += 1;
                if hops > MAX_JUMP_HOST_HOPS {
                    return Err(format!(
                        "Profile '{}' exceeds maximum ProxyJump depth ({MAX_JUMP_HOST_HOPS})",
                        profile.id
                    ));
                }
                if visited.contains(&jump_id) {
                    return Err(format!(
                        "ProxyJump cycle detected involving profile '{}' -> '{jump_id}'",
                        profile.id
                    ));
                }
                let Some(next_profile) = by_id.get(jump_id) else {
                    return Err(format!(
                        "Profile '{}' references unknown jump host profile '{jump_id}'",
                        profile.id
                    ));
                };
                visited.push(jump_id);
                current = next_profile.jump_host_profile_id.as_deref();
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    ZhCn,
    EnUs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub language: UiLanguage,
    /// Launch `dtm-daemon` automatically on OS login.
    #[serde(default)]
    pub auto_launch: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            language: UiLanguage::ZhCn,
            auto_launch: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertConfig {
    /// Trigger desktop notification when remote memory usage exceeds this percentage.
    pub memory_warn_percent: f32,
    /// Cooldown in seconds between repeated notifications for the same alert.
    pub cooldown_secs: u64,
    /// Interval in seconds for remote resource polling.
    pub monitor_interval_secs: u64,
    /// Number of historical metric points retained in memory for sparkline trends.
    #[serde(default = "default_history_points")]
    pub sparkline_history_points: usize,
}

fn default_history_points() -> usize {
    120
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            memory_warn_percent: 85.0,
            cooldown_secs: 300,
            monitor_interval_secs: 5,
            sparkline_history_points: default_history_points(),
        }
    }
}

/// Sync settings stored per profile (container names for container-native dump/restore).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProfileConfig {
    #[serde(default = "default_local_pg_container")]
    pub local_pg_container: String,
    #[serde(default = "default_remote_pg_container")]
    pub remote_pg_container: String,
    #[serde(default = "default_local_neo4j_container")]
    pub local_neo4j_container: String,
    #[serde(default = "default_remote_neo4j_container")]
    pub remote_neo4j_container: String,
    /// Optional daily read-only backup of remote data into local `snapshots/`.
    #[serde(default)]
    pub daily_readonly_backup: bool,
}

fn default_local_pg_container() -> String {
    "postgres".to_string()
}
fn default_remote_pg_container() -> String {
    "app-postgres".to_string()
}
fn default_local_neo4j_container() -> String {
    "neo4j".to_string()
}
fn default_remote_neo4j_container() -> String {
    "app-neo4j".to_string()
}

impl Default for SyncProfileConfig {
    fn default() -> Self {
        Self {
            local_pg_container: default_local_pg_container(),
            remote_pg_container: default_remote_pg_container(),
            local_neo4j_container: default_local_neo4j_container(),
            remote_neo4j_container: default_remote_neo4j_container(),
            daily_readonly_backup: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerProfile {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub ssh_port: u16,
    pub username: String,
    pub auth: AuthMethod,
    /// Optional ProxyJump (`-J`) bastion profile ID.
    #[serde(default)]
    pub jump_host_profile_id: Option<String>,
    #[serde(default)]
    pub tunnels: Vec<TunnelRule>,
    /// Optional local project `.env` file path for preflight checks and mode switching.
    pub env_file_path: Option<String>,
    /// Non-secret `.env` key overrides applied when switching to Cloud Base mode.
    #[serde(default)]
    pub env_cloud_overrides: HashMap<String, String>,
    /// Non-secret `.env` key overrides applied when switching back to Local Docker mode.
    #[serde(default)]
    pub env_local_overrides: HashMap<String, String>,
    /// Database connection metadata for lightweight queries (passwords stored in OS keyring).
    #[serde(default)]
    pub db: DbConnectionConfig,
    /// Container mapping and backup preferences for Git-style data synchronization.
    #[serde(default)]
    pub sync: SyncProfileConfig,
    /// Named scene presets for one-click multi-tunnel startup.
    #[serde(default)]
    pub presets: Vec<TunnelPreset>,
}

fn default_ssh_port() -> u16 {
    22
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthMethod {
    SshAgent,
    PrivateKey {
        path: String,
        /// Logical key name in OS keyring if the private key has a passphrase.
        passphrase_secret_ref: Option<String>,
    },
    Password {
        /// Logical key name in OS keyring (never store plaintext password here).
        password_secret_ref: String,
    },
}

/// SSH forwarding direction: Local (`-L`), Remote (`-R`), or Dynamic SOCKS5 (`-D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ForwardMode {
    #[default]
    Local,
    Remote,
    DynamicSocks5,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TunnelRule {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mode: ForwardMode,
    pub service: ServiceKind,
    #[serde(default = "default_bind_host")]
    pub local_host: String,
    pub local_port: u16,
    #[serde(default = "default_bind_host")]
    pub remote_host: String,
    /// Unused for `ForwardMode::DynamicSocks5`.
    #[serde(default)]
    pub remote_port: u16,
    #[serde(default)]
    pub auto_start: bool,
    /// Optional remote Docker container bound to this tunnel for on-demand wake / idle hints.
    #[serde(default)]
    pub linked_container: Option<String>,
    /// Automatically start `linked_container` if stopped when starting this tunnel.
    #[serde(default)]
    pub auto_wake_container: bool,
    /// Optional idle duration (in minutes of zero traffic) before reminding to stop `linked_container`.
    #[serde(default)]
    pub idle_remind_mins: Option<u32>,
}

fn default_bind_host() -> String {
    "127.0.0.1".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    Postgres,
    Redis,
    Neo4jBolt,
    Neo4jHttp,
    Socks5,
    #[default]
    Custom,
}
