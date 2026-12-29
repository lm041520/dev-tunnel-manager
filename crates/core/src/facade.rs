use std::collections::VecDeque;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use dtm_common::config::AppConfig;
use dtm_common::ipc::{IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    ConnectionTestResult, DiagnosticLevel, DiagnosticLogEntry, FullSnapshot,
};
use dtm_common::paths::AppPaths;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use crate::secrets::SecretStore;
use crate::tunnel::TunnelManager;

const MAX_DIAGNOSTIC_LOGS: usize = 200;

/// Unified business facade shared by the daemon IPC layer, CLI, and (in Phase 3) the built-in Agent.
pub struct CoreFacade {
    paths: AppPaths,
    config: RwLock<AppConfig>,
    tunnels: TunnelManager,
    secrets: SecretStore,
    recent_logs: RwLock<VecDeque<DiagnosticLogEntry>>,
    events_tx: broadcast::Sender<IpcEvent>,
    started_at: DateTime<Utc>,
}

impl CoreFacade {
    pub fn new(paths: AppPaths) -> Result<Arc<Self>> {
        paths.ensure_dirs()?;
        let config = Self::load_or_init_config(&paths)?;
        let (events_tx, _) = broadcast::channel(256);

        Ok(Arc::new(Self {
            paths,
            config: RwLock::new(config),
            tunnels: TunnelManager::new(),
            secrets: SecretStore::new(),
            recent_logs: RwLock::new(VecDeque::with_capacity(MAX_DIAGNOSTIC_LOGS)),
            events_tx,
            started_at: Utc::now(),
        }))
    }

    fn load_or_init_config(paths: &AppPaths) -> Result<AppConfig> {
        if paths.config_file.exists() {
            let content = std::fs::read_to_string(&paths.config_file)?;
            let cfg: AppConfig = toml::from_str(&content)?;
            Ok(cfg)
        } else {
            let cfg = AppConfig::default();
            let serialized = toml::to_string_pretty(&cfg)?;
            std::fs::write(&paths.config_file, serialized)?;
            info!(path = %paths.config_file.display(), "Initialized default config.toml");
            Ok(cfg)
        }
    }

    async fn save_config(&self, cfg: &AppConfig) -> Result<()> {
        let serialized = toml::to_string_pretty(cfg)?;
        std::fs::write(&self.paths.config_file, serialized)?;
        Ok(())
    }

    pub async fn push_diagnostic(
        &self,
        level: DiagnosticLevel,
        source: impl Into<String>,
        message: impl Into<String>,
    ) {
        let entry = DiagnosticLogEntry {
            timestamp: Utc::now(),
            level,
            source: source.into(),
            message: message.into(),
        };
        {
            let mut logs = self.recent_logs.write().await;
            if logs.len() >= MAX_DIAGNOSTIC_LOGS {
                logs.pop_front();
            }
            logs.push_back(entry.clone());
        }
        let _ = self.events_tx.send(IpcEvent::DiagnosticLog(entry));
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<IpcEvent> {
        self.events_tx.subscribe()
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn secrets(&self) -> &SecretStore {
        &self.secrets
    }

    pub async fn snapshot(&self) -> FullSnapshot {
        let config = self.config.read().await.clone();
        let tunnels = self.tunnels.list_statuses().await;
        let recent_logs = self.recent_logs.read().await.iter().cloned().collect();
        FullSnapshot {
            config,
            tunnels,
            metrics: Vec::new(),
            containers: Vec::new(),
            recent_logs,
            daemon_started_at: Some(self.started_at),
        }
    }

    pub async fn handle_request(&self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Ping => IpcResponse::Pong,
            IpcRequest::GetSnapshot => IpcResponse::Snapshot(self.snapshot().await),
            IpcRequest::StartTunnel {
                profile_id,
                tunnel_id,
            } => {
                let cfg = self.config.read().await;
                let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                let Some(rule) = profile.tunnels.iter().find(|t| t.id == tunnel_id) else {
                    return IpcResponse::Error {
                        message: format!("Tunnel rule not found: {tunnel_id}"),
                    };
                };

                if let Some(conflict) = self.tunnels.check_port_conflict(rule.local_port) {
                    self.push_diagnostic(
                        DiagnosticLevel::Warn,
                        "tunnel",
                        format!(
                            "Port {} is already occupied by {} (PID {})",
                            conflict.port, conflict.process_name, conflict.pid
                        ),
                    )
                    .await;
                    return IpcResponse::PortConflict(conflict);
                }

                warn!(
                    profile_id = %profile_id,
                    tunnel_id = %tunnel_id,
                    "SSH tunnel startup not yet wired (Phase 1 next step)"
                );
                IpcResponse::Ok
            }
            IpcRequest::StopTunnel {
                profile_id,
                tunnel_id,
            } => {
                self.tunnels.stop_tunnel(&profile_id, &tunnel_id).await;
                IpcResponse::Ok
            }
            IpcRequest::StopAllTunnels => {
                self.tunnels.stop_all().await;
                IpcResponse::Ok
            }
            IpcRequest::TestConnection { profile_id } => {
                self.push_diagnostic(
                    DiagnosticLevel::Info,
                    "ssh",
                    format!("Connection test requested for profile '{profile_id}'"),
                )
                .await;
                IpcResponse::ConnectionTest(ConnectionTestResult {
                    profile_id,
                    ok: false,
                    rtt_ms: None,
                    message: "SSH session pool not yet wired (Phase 1 next step)".to_string(),
                })
            }
            IpcRequest::ImportSshConfig { path } => {
                warn!(?path, "~/.ssh/config import not yet wired (Phase 1 next step)");
                IpcResponse::ImportedProfiles { count: 0 }
            }
            IpcRequest::ExportSanitizedConfig => {
                let cfg = self.config.read().await;
                match toml::to_string_pretty(&*cfg) {
                    Ok(toml_content) => IpcResponse::ExportedConfig { toml_content },
                    Err(err) => IpcResponse::Error {
                        message: format!("Failed to serialize config: {err}"),
                    },
                }
            }
            IpcRequest::ImportConfig { toml_content } => match toml::from_str::<AppConfig>(&toml_content) {
                Ok(new_cfg) => {
                    let count = new_cfg.profiles.len();
                    if let Err(err) = self.save_config(&new_cfg).await {
                        return IpcResponse::Error {
                            message: format!("Failed to persist imported config: {err}"),
                        };
                    }
                    *self.config.write().await = new_cfg;
                    IpcResponse::ImportedProfiles { count }
                }
                Err(err) => IpcResponse::Error {
                    message: format!("Invalid TOML config: {err}"),
                },
            },
            IpcRequest::OpenSystemTerminal { profile_id } => {
                warn!(profile_id = %profile_id, "Open system terminal not yet wired (Phase 1 next step)");
                IpcResponse::Ok
            }
            IpcRequest::UpdateUiConfig { ui } => {
                let mut cfg = self.config.write().await;
                cfg.ui = ui;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save UI config: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DockerAction {
                profile_id,
                container_name,
                op,
            } => {
                warn!(
                    profile_id = %profile_id,
                    container = %container_name,
                    ?op,
                    "Docker action not yet wired (Phase 1 next step)"
                );
                IpcResponse::Ok
            }
            IpcRequest::ShutdownDaemon => IpcResponse::Ok,
        }
    }

    pub async fn shutdown(&self) {
        self.tunnels.stop_all().await;
        info!("CoreFacade shut down cleanly");
    }
}
