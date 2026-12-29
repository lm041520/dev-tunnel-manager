use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};
use dtm_common::config::AppConfig;
use dtm_common::ipc::{IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    ConnectionTestResult, DiagnosticLevel, DiagnosticLogEntry, DockerDiskUsage, FullSnapshot,
    LocalSnapshotStats, PreflightReport,
};
use dtm_common::paths::AppPaths;
use dtm_common::IPC_PROTOCOL_VERSION;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use crate::secrets::SecretStore;
use crate::tunnel::TunnelManager;

const MAX_DIAGNOSTIC_LOGS: usize = 200;
const MAX_RETAINED_SNAPSHOTS: usize = 5;

/// Unified business facade shared by the daemon IPC server, CLI, and built-in Ops Agent.
pub struct CoreFacade {
    paths: AppPaths,
    config: RwLock<AppConfig>,
    tunnels: TunnelManager,
    secrets: SecretStore,
    monitor_view_active: AtomicBool,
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
            monitor_view_active: AtomicBool::new(false),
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

    fn compute_snapshot_stats(&self) -> LocalSnapshotStats {
        let mut count = 0usize;
        let mut total_bytes = 0u64;
        if let Ok(entries) = std::fs::read_dir(&self.paths.snapshots_dir) {
            for entry in entries.flatten() {
                if let Ok(meta) = entry.metadata() {
                    count += 1;
                    if meta.is_file() {
                        total_bytes += meta.len();
                    }
                }
            }
        }
        LocalSnapshotStats {
            snapshot_count: count,
            max_retained: MAX_RETAINED_SNAPSHOTS,
            total_bytes,
        }
    }

    pub fn is_monitor_view_active(&self) -> bool {
        self.monitor_view_active.load(Ordering::Relaxed)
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
            snapshot_stats: self.compute_snapshot_stats(),
            recent_logs,
            daemon_started_at: Some(self.started_at),
        }
    }

    pub async fn handle_request(&self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Hello {
                protocol_version, ..
            } => {
                if protocol_version != IPC_PROTOCOL_VERSION {
                    return IpcResponse::Error {
                        message: format!(
                            "IPC protocol mismatch: client v{protocol_version}, daemon v{IPC_PROTOCOL_VERSION}"
                        ),
                    };
                }
                IpcResponse::Welcome {
                    protocol_version: IPC_PROTOCOL_VERSION,
                    daemon_version: env!("CARGO_PKG_VERSION").to_string(),
                }
            }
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
                    "SSH tunnel forwarding backend is not yet connected"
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
                    message: "SSH session pool is not yet initialized".to_string(),
                })
            }
            IpcRequest::RunPreflight { profile_id } => IpcResponse::Preflight(PreflightReport {
                profile_id,
                all_passed: false,
                items: Vec::new(),
                checked_at: Utc::now(),
            }),
            IpcRequest::SetMonitorViewActive { active } => {
                self.monitor_view_active.store(active, Ordering::Relaxed);
                IpcResponse::Ok
            }
            IpcRequest::QueryDockerDiskUsage { profile_id } => {
                IpcResponse::DockerDisk(DockerDiskUsage {
                    profile_id,
                    ..Default::default()
                })
            }
            IpcRequest::PruneDockerSafe { profile_id } => {
                warn!(profile_id = %profile_id, "Safe Docker prune handler is pending SSH exec integration");
                IpcResponse::Ok
            }
            IpcRequest::SwitchEnvMode {
                profile_id,
                to_cloud,
            } => {
                warn!(
                    profile_id = %profile_id,
                    to_cloud,
                    "Local .env mode switch handler is pending implementation"
                );
                IpcResponse::Ok
            }
            IpcRequest::ImportSshConfig { path } => {
                warn!(?path, "SSH config import handler is pending implementation");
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
            IpcRequest::ImportConfig { toml_content } => {
                match toml::from_str::<AppConfig>(&toml_content) {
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
                }
            }
            IpcRequest::OpenSystemTerminal { profile_id } => {
                warn!(profile_id = %profile_id, "System terminal launcher is pending implementation");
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
                    "Docker container action is pending SSH exec integration"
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
