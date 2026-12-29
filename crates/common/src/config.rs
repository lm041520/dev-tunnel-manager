use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub profiles: Vec<ServerProfile>,
    #[serde(default)]
    pub alerts: AlertConfig,
    #[serde(default)]
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            alerts: AlertConfig::default(),
            ui: UiConfig::default(),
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
