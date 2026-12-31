use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use dtm_common::config::{AppConfig, DbKind, ServiceKind};
use dtm_common::ipc::{IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    DiagnosticLevel, DiagnosticLogEntry, FullSnapshot, LocalHostMetrics, PendingPrompt, PromptKind,
};
use dtm_common::paths::AppPaths;
use dtm_common::IPC_PROTOCOL_VERSION;
use tokio::sync::{broadcast, oneshot, RwLock};
use tracing::{info, warn};

use crate::agent::OpsAgentService;
use crate::checkpoint::CloudCheckpointManager;
use crate::db::DbQueryService;
use crate::env::{import_from_env_file, inspect_env_file, switch_env_mode};
use crate::memory::MemoryStore;
use crate::monitor::MonitorService;
use crate::runner::{validate_local_service, LocalRunnerManager};
use crate::secrets::SecretStore;
use crate::ssh::{
    import_ssh_config, open_system_ssh_terminal, HostKeyConfirmFn, HostKeyPromptInfo,
    SshSessionPool,
};
use crate::storage::StateStore;
use crate::sync::{SyncOptions, SyncService};
use crate::terminal::TerminalManager;
use crate::tunnel::TunnelManager;

const MAX_DIAGNOSTIC_LOGS: usize = 200;
const HOST_KEY_PROMPT_TIMEOUT_SECS: u64 = 60;

struct PendingPromptEntry {
    prompt: PendingPrompt,
    responder: oneshot::Sender<bool>,
}

/// Unified business facade shared by the daemon IPC server, CLI, and built-in Ops Agent.
pub struct CoreFacade {
    paths: AppPaths,
    ipc_auth_token: String,
    config: RwLock<AppConfig>,
    ssh_pool: Arc<SshSessionPool>,
    tunnels: TunnelManager,
    monitor: MonitorService,
    db_service: DbQueryService,
    sync: Arc<SyncService>,
    agent: Arc<OpsAgentService>,
    terminals: TerminalManager,
    runner: LocalRunnerManager,
    checkpoints: CloudCheckpointManager,
    store: Arc<StateStore>,
    memory: Arc<MemoryStore>,
    secrets: Arc<SecretStore>,
    monitor_view_active: AtomicBool,
    local_host_metrics: RwLock<Option<LocalHostMetrics>>,
    pending_prompts: Arc<RwLock<HashMap<String, PendingPromptEntry>>>,
    recent_logs: RwLock<VecDeque<DiagnosticLogEntry>>,
    events_tx: broadcast::Sender<IpcEvent>,
    started_at: DateTime<Utc>,
}

impl CoreFacade {
    pub fn new(paths: AppPaths) -> Result<Arc<Self>> {
        paths.ensure_dirs()?;
        let config = Self::load_or_init_config(&paths)?;
        let ipc_auth_token = Self::generate_and_write_ipc_token(&paths)?;
        let (events_tx, _) = broadcast::channel(256);
        let pending_prompts: Arc<RwLock<HashMap<String, PendingPromptEntry>>> =
            Arc::new(RwLock::new(HashMap::new()));

        let prompt_counter = Arc::new(AtomicU64::new(1));
        let confirm_prompts = pending_prompts.clone();
        let confirm_events_tx = events_tx.clone();
        let confirm_host_key: HostKeyConfirmFn = Arc::new(move |info: HostKeyPromptInfo| {
            let prompts = confirm_prompts.clone();
            let ev_tx = confirm_events_tx.clone();
            let counter = prompt_counter.clone();
            Box::pin(async move {
                let id = format!(
                    "hostkey-{}-{}",
                    info.profile_id,
                    counter.fetch_add(1, Ordering::Relaxed)
                );
                let (tx, rx) = oneshot::channel();
                let prompt = PendingPrompt {
                    id: id.clone(),
                    created_at: Utc::now(),
                    detail: PromptKind::HostKeyVerify {
                        profile_id: info.profile_id,
                        host: info.host.clone(),
                        port: info.port,
                        algorithm: info.algorithm,
                        fingerprint_sha256: info.fingerprint_sha256,
                        fingerprint_changed: info.fingerprint_changed,
                    },
                };
                prompts.write().await.insert(
                    id.clone(),
                    PendingPromptEntry {
                        prompt: prompt.clone(),
                        responder: tx,
                    },
                );
                let _ = ev_tx.send(IpcEvent::PromptAdded(prompt));
                let _ = ev_tx.send(IpcEvent::Alert {
                    title: if info.fingerprint_changed {
                        "SSH Host Key Changed".to_string()
                    } else {
                        "SSH Host Key Verification Required".to_string()
                    },
                    body: format!(
                        "Open DevTunnelManager to verify fingerprint for {}:{}",
                        info.host, info.port
                    ),
                });

                match tokio::time::timeout(Duration::from_secs(HOST_KEY_PROMPT_TIMEOUT_SECS), rx)
                    .await
                {
                    Ok(Ok(approved)) => approved,
                    _ => {
                        prompts.write().await.remove(&id);
                        let _ = ev_tx.send(IpcEvent::PromptResolved { prompt_id: id });
                        false
                    }
                }
            })
        });

        let ssh_pool = Arc::new(SshSessionPool::new(
            paths.known_hosts_file.clone(),
            confirm_host_key,
        ));
        let sync = Arc::new(SyncService::new(paths.clone()));
        let store = Arc::new(StateStore::open(&paths.state_db_file)?);
        let memory = Arc::new(MemoryStore::new(paths.memory_dir.clone()));
        let agent = Arc::new(OpsAgentService::new(store.clone()));

        Ok(Arc::new(Self {
            paths,
            ipc_auth_token,
            config: RwLock::new(config),
            ssh_pool,
            tunnels: TunnelManager::new(),
            monitor: MonitorService::new(),
            db_service: DbQueryService::new(),
            sync,
            agent,
            terminals: TerminalManager::new(),
            runner: LocalRunnerManager::new(),
            checkpoints: CloudCheckpointManager::new(),
            store,
            memory,
            secrets: Arc::new(SecretStore::new()),
            monitor_view_active: AtomicBool::new(false),
            local_host_metrics: RwLock::new(sample_local_host_metrics(&mut None)),
            pending_prompts,
            recent_logs: RwLock::new(VecDeque::with_capacity(MAX_DIAGNOSTIC_LOGS)),
            events_tx,
            started_at: Utc::now(),
        }))
    }

    fn load_or_init_config(paths: &AppPaths) -> Result<AppConfig> {
        if paths.config_file.exists() {
            let content = std::fs::read_to_string(&paths.config_file)?;
            let cfg: AppConfig = toml::from_str(&content)?;
            if let Err(msg) = cfg.validate_jump_hosts() {
                warn!(error = %msg, "Invalid ProxyJump configuration detected on startup");
            }
            Ok(cfg)
        } else {
            let cfg = AppConfig::default();
            Self::write_config_atomic(&paths.config_file, &cfg)?;
            info!(path = %paths.config_file.display(), "Initialized default config.toml");
            Ok(cfg)
        }
    }

    fn write_config_atomic(config_path: &std::path::Path, cfg: &AppConfig) -> Result<()> {
        let serialized = toml::to_string_pretty(cfg)?;
        let tmp_path = config_path.with_extension("toml.tmp");
        std::fs::write(&tmp_path, serialized)?;
        std::fs::rename(&tmp_path, config_path)?;
        Ok(())
    }

    fn generate_and_write_ipc_token(paths: &AppPaths) -> Result<String> {
        let mut raw = [0u8; 32];
        getrandom::getrandom(&mut raw)
            .map_err(|err| anyhow::anyhow!("Failed to generate IPC auth token: {err}"))?;
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();

        let tmp_path = paths.ipc_token_file.with_extension("token.tmp");
        std::fs::write(&tmp_path, &token)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp_path, &paths.ipc_token_file)?;
        Ok(token)
    }

    pub fn verify_ipc_token(&self, candidate: &str) -> bool {
        constant_time_eq(self.ipc_auth_token.as_bytes(), candidate.as_bytes())
    }

    async fn save_config(&self, cfg: &AppConfig) -> Result<()> {
        Self::write_config_atomic(&self.paths.config_file, cfg)
    }

    pub fn is_monitor_view_active(&self) -> bool {
        self.monitor_view_active.load(Ordering::Relaxed)
    }

    pub fn ssh_pool(&self) -> &Arc<SshSessionPool> {
        &self.ssh_pool
    }

    /// Probes cached SSH sessions with a short timeout after OS sleep/wake and invalidates
    /// any stale session immediately so active tunnels reconnect within 1–2 seconds.
    pub async fn trigger_fast_reconnect(&self) {
        let profiles = self.config.read().await.profiles.clone();
        for profile in &profiles {
            let probe = tokio::time::timeout(
                Duration::from_secs(2),
                self.ssh_pool
                    .exec_command(profile, &profiles, &self.secrets, "echo wake"),
            )
            .await;
            if !matches!(probe, Ok(Ok(_))) {
                self.ssh_pool.invalidate(&profile.id).await;
                self.push_diagnostic(
                    DiagnosticLevel::Info,
                    "ssh",
                    format!(
                        "System wake detected: invalidated stale session for '{}', triggering fast reconnect",
                        profile.id
                    ),
                )
                .await;
            }
        }
    }

    /// Spawns the background lightweight resource & container monitor loop.
    /// Per-container `docker stats` is only collected when `is_monitor_view_active()` is true.
    pub fn spawn_monitor_loop(
        self: &Arc<Self>,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        // Lightweight native local-host CPU & RAM sampler (3s interval, zero subprocesses).
        {
            let local_facade = self.clone();
            let local_shutdown = shutdown.clone();
            tokio::spawn(async move {
                let mut prev_cpu: Option<(u64, u64)> = None;
                let _ = sample_local_host_metrics(&mut prev_cpu);
                loop {
                    tokio::select! {
                        _ = local_shutdown.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_secs(3)) => {
                            if let Some(m) = sample_local_host_metrics(&mut prev_cpu) {
                                *local_facade.local_host_metrics.write().await = Some(m.clone());
                                local_facade.emit_event(IpcEvent::LocalHostMetricsUpdated(m));
                            }
                        }
                    }
                }
            });
        }

        let facade = self.clone();
        tokio::spawn(async move {
            loop {
                let (profiles, alerts) = {
                    let cfg = facade.config.read().await;
                    (cfg.profiles.clone(), cfg.alerts.clone())
                };
                let interval_secs = alerts.monitor_interval_secs.max(3);
                let include_stats = facade.is_monitor_view_active();

                for profile in &profiles {
                    if shutdown.is_cancelled() {
                        return;
                    }
                    // Skip monitoring bare SSH aliases (e.g. git hosts imported from ~/.ssh/config)
                    // that have no tunnels configured, avoiding unsolicited host-key prompts.
                    if profile.tunnels.is_empty() {
                        continue;
                    }
                    let _ = facade
                        .monitor
                        .collect_server_metrics(
                            profile,
                            &profiles,
                            &facade.ssh_pool,
                            &facade.secrets,
                            &alerts,
                            &facade.events_tx,
                        )
                        .await;
                    let _ = facade
                        .monitor
                        .collect_containers(
                            profile,
                            &profiles,
                            &facade.ssh_pool,
                            &facade.secrets,
                            include_stats,
                            &alerts,
                            &facade.events_tx,
                        )
                        .await;
                }

                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(interval_secs)) => {}
                }
            }
        })
    }

    /// Enqueues an interactive prompt (host key verification or L3 approval) that survives GUI restarts.
    pub async fn enqueue_prompt(&self, id: String, detail: PromptKind) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        let prompt = PendingPrompt {
            id: id.clone(),
            created_at: Utc::now(),
            detail,
        };
        self.pending_prompts.write().await.insert(
            id,
            PendingPromptEntry {
                prompt: prompt.clone(),
                responder: tx,
            },
        );
        let _ = self.events_tx.send(IpcEvent::PromptAdded(prompt));
        rx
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

    pub fn emit_event(&self, event: IpcEvent) {
        let _ = self.events_tx.send(event);
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn secrets(&self) -> &Arc<SecretStore> {
        &self.secrets
    }

    pub fn memory(&self) -> &Arc<MemoryStore> {
        &self.memory
    }

    /// Collects all known secret values from OS keyring so memory & LLM outputs can be scrubbed.
    pub async fn collect_known_secrets(&self) -> Vec<String> {
        let cfg = self.config.read().await;
        let mut out = Vec::new();
        if let Some(sref) = cfg.agent.api_key_secret_ref.as_deref() {
            if let Ok(v) = self.secrets.get(sref) {
                if !v.is_empty() {
                    out.push(v);
                }
            }
        }
        for p in &cfg.profiles {
            for sref in [
                p.db.pg_password_secret_ref.as_deref(),
                p.db.redis_password_secret_ref.as_deref(),
                p.db.neo4j_password_secret_ref.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if let Ok(v) = self.secrets.get(sref) {
                    if !v.is_empty() {
                        out.push(v);
                    }
                }
            }
        }
        out
    }

    pub async fn snapshot(&self) -> FullSnapshot {
        let config = self.config.read().await.clone();
        let tunnels = self.tunnels.list_statuses().await;
        let recent_logs = self.recent_logs.read().await.iter().cloned().collect();
        let pending_prompts = self
            .pending_prompts
            .read()
            .await
            .values()
            .map(|e| e.prompt.clone())
            .collect();
        FullSnapshot {
            config,
            tunnels,
            metrics: self.monitor.snapshot_metrics().await,
            containers: self.monitor.snapshot_containers().await,
            snapshot_stats: self.sync.snapshot_stats(),
            sync_progress: self.sync.current_progress().await,
            pending_prompts,
            recent_logs,
            agent_sessions: self.agent.list_sessions(),
            active_agent_session_id: self.agent.active_session_id().await,
            agent_messages: self.agent.history().await,
            agent_busy: self.agent.is_busy(),
            agent_usage: self.agent.session_usage().await,
            local_host_metrics: self.local_host_metrics.read().await.clone(),
            query_history: self.store.list_query_history(80).unwrap_or_default(),
            custom_container_groups: self.store.list_container_groups().unwrap_or_default(),
            container_group_overrides: self
                .store
                .list_container_group_overrides()
                .unwrap_or_default(),
            local_services_runtime: self.runner.snapshot_statuses().await,
            cloud_checkpoints: self.checkpoints.cached_all().await,
            cloud_checkpoint_progress: self.checkpoints.current_progress().await,
            daemon_started_at: Some(self.started_at),
        }
    }

    /// Type-erased `Send` wrapper around `handle_request` used by `OpsAgentService`
    /// to avoid recursive async `Send` auto-trait cycles.
    pub fn handle_request_boxed<'a>(
        self: &'a Arc<Self>,
        req: IpcRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = IpcResponse> + Send + 'a>> {
        Box::pin(self.handle_request(req))
    }

    pub async fn handle_request(self: &Arc<Self>, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Hello {
                protocol_version,
                auth_token,
                ..
            } => {
                if !self.verify_ipc_token(&auth_token) {
                    return IpcResponse::Error {
                        message: "IPC authentication failed: invalid local token".to_string(),
                    };
                }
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
            IpcRequest::ResolvePrompt {
                prompt_id,
                approved,
            } => {
                let entry = self.pending_prompts.write().await.remove(&prompt_id);
                if let Some(entry) = entry {
                    let _ = entry.responder.send(approved);
                    let _ = self
                        .events_tx
                        .send(IpcEvent::PromptResolved { prompt_id });
                    IpcResponse::Ok
                } else {
                    IpcResponse::Error {
                        message: format!("Pending prompt not found: {prompt_id}"),
                    }
                }
            }
            IpcRequest::StartTunnel {
                profile_id,
                tunnel_id,
            } => {
                let (profile, all_profiles, rule) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    let Some(rule) = profile.tunnels.iter().find(|t| t.id == tunnel_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Tunnel rule not found: {tunnel_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone(), rule)
                };

                if matches!(
                    rule.mode,
                    dtm_common::config::ForwardMode::Local
                        | dtm_common::config::ForwardMode::DynamicSocks5
                ) {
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
                }

                // Auto-wake linked remote Docker container if configured and currently stopped.
                if rule.auto_wake_container {
                    if let Some(cname) = &rule.linked_container {
                        let already_running = self
                            .monitor
                            .snapshot_containers_for(&profile_id)
                            .await
                            .iter()
                            .any(|c| &c.name == cname && c.state == "running");
                        if !already_running {
                            self.push_diagnostic(
                                DiagnosticLevel::Info,
                                "docker",
                                format!("Auto-waking linked container '{cname}' before starting tunnel '{}'", rule.name),
                            )
                            .await;
                            match self
                                .monitor
                                .docker_action(
                                    &profile,
                                    &all_profiles,
                                    &self.ssh_pool,
                                    &self.secrets,
                                    cname,
                                    dtm_common::ipc::DockerOp::Start,
                                )
                                .await
                            {
                                Ok(_) => {
                                    let _ = self.events_tx.send(IpcEvent::Alert {
                                        title: format!("已自动唤醒容器 {cname}"),
                                        body: format!("正在建立 {} 隧道连接", rule.name),
                                    });
                                }
                                Err(err) => {
                                    self.push_diagnostic(
                                        DiagnosticLevel::Warn,
                                        "docker",
                                        format!("Auto-wake failed for '{cname}': {err:#}"),
                                    )
                                    .await;
                                }
                            }
                        }
                    }
                }

                match self
                    .tunnels
                    .start_tunnel(
                        profile,
                        all_profiles,
                        rule,
                        self.ssh_pool.clone(),
                        self.secrets.clone(),
                        self.events_tx.clone(),
                    )
                    .await
                {
                    Ok(()) => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "tunnel",
                            format!("Started tunnel '{tunnel_id}' on profile '{profile_id}'"),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => {
                        let msg = format!("{err:#}");
                        self.push_diagnostic(DiagnosticLevel::Error, "tunnel", &msg)
                            .await;
                        IpcResponse::Error { message: msg }
                    }
                }
            }
            IpcRequest::StopTunnel {
                profile_id,
                tunnel_id,
            } => {
                self.tunnels
                    .stop_tunnel(&profile_id, &tunnel_id, &self.events_tx)
                    .await;
                self.push_diagnostic(
                    DiagnosticLevel::Info,
                    "tunnel",
                    format!("Stopped tunnel '{tunnel_id}' on profile '{profile_id}'"),
                )
                .await;
                IpcResponse::Ok
            }
            IpcRequest::StopAllTunnels => {
                self.tunnels.stop_all(&self.events_tx).await;
                self.push_diagnostic(DiagnosticLevel::Info, "tunnel", "Stopped all active tunnels")
                    .await;
                IpcResponse::Ok
            }
            IpcRequest::StopAllWithContainers {
                profile_id,
                pause_containers,
                stop_local_services,
            } => {
                self.tunnels.stop_all(&self.events_tx).await;
                if stop_local_services {
                    self.runner.stop_all(&self.events_tx).await;
                }
                if pause_containers {
                    let (profile, all_profiles, alerts) = {
                        let cfg = self.config.read().await;
                        let Some(p) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                        else {
                            return IpcResponse::Error {
                                message: format!("Profile not found: {profile_id}"),
                            };
                        };
                        (p, cfg.profiles.clone(), cfg.alerts.clone())
                    };
                    let running_now: Vec<String> = self
                        .monitor
                        .snapshot_containers_for(&profile_id)
                        .await
                        .into_iter()
                        .filter(|c| c.state == "running")
                        .map(|c| c.name)
                        .collect();
                    let containers: Vec<String> = if !running_now.is_empty() {
                        running_now
                    } else {
                        let mut seen = std::collections::HashSet::new();
                        profile
                            .tunnels
                            .iter()
                            .filter_map(|t| t.linked_container.clone())
                            .filter(|c| !c.trim().is_empty() && seen.insert(c.clone()))
                            .collect()
                    };

                    let mut stopped_count = 0usize;
                    let mut errors = Vec::new();
                    for cname in containers {
                        match self
                            .monitor
                            .docker_action(
                                &profile,
                                &all_profiles,
                                &self.ssh_pool,
                                &self.secrets,
                                &cname,
                                dtm_common::ipc::DockerOp::Stop,
                            )
                            .await
                        {
                            Ok(_) => stopped_count += 1,
                            Err(e) => errors.push(format!("{cname}: {e:#}")),
                        }
                    }
                    if stopped_count > 0 {
                        let _ = self
                            .monitor
                            .collect_containers(
                                &profile,
                                &all_profiles,
                                &self.ssh_pool,
                                &self.secrets,
                                false,
                                &alerts,
                                &self.events_tx,
                            )
                            .await;
                    }
                    self.push_diagnostic(
                        if errors.is_empty() {
                            DiagnosticLevel::Info
                        } else {
                            DiagnosticLevel::Warn
                        },
                        "tunnel",
                        format!(
                            "收工完成：已断开全部隧道，暂停 {stopped_count} 个远端容器{}",
                            if errors.is_empty() {
                                String::new()
                            } else {
                                format!("（部分异常: {}）", errors.join("; "))
                            }
                        ),
                    )
                    .await;
                    if !errors.is_empty() && stopped_count == 0 {
                        return IpcResponse::Error {
                            message: format!("暂停容器失败: {}", errors.join("; ")),
                        };
                    }
                } else {
                    self.push_diagnostic(
                        DiagnosticLevel::Info,
                        "tunnel",
                        "Stopped all active tunnels",
                    )
                    .await;
                }
                IpcResponse::Ok
            }
            IpcRequest::KillProcess { pid } => {
                if pid == 0 || pid == std::process::id() {
                    return IpcResponse::Error {
                        message: format!("拒绝结束无效或自身进程 PID {pid}"),
                    };
                }
                let res = {
                    #[cfg(windows)]
                    {
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        let mut cmd = tokio::process::Command::new("taskkill");
                        cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
                            .creation_flags(CREATE_NO_WINDOW);
                        cmd.output().await
                    }
                    #[cfg(not(windows))]
                    {
                        tokio::process::Command::new("kill")
                            .args(["-9", &pid.to_string()])
                            .output()
                            .await
                    }
                };
                match res {
                    Ok(out) if out.status.success() => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "port",
                            format!("已结束占用端口的进程 PID {pid}"),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Ok(out) => {
                        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        IpcResponse::Error {
                            message: format!(
                                "结束进程 PID {pid} 失败: {}",
                                if !stderr.is_empty() { stderr } else { stdout }
                            ),
                        }
                    }
                    Err(e) => IpcResponse::Error {
                        message: format!("执行结束进程失败: {e}"),
                    },
                }
            }
            IpcRequest::StartPreset {
                profile_id,
                preset_id,
            } => {
                let (profile, all_profiles, alerts, tunnel_ids, remote_groups, linked_local_services) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned() else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    let Some(preset) = profile.presets.iter().find(|pr| pr.id == preset_id) else {
                        return IpcResponse::Error {
                            message: format!("场景预设不存在: {preset_id}"),
                        };
                    };
                    let groups: std::collections::HashSet<&str> = preset
                        .local_service_groups
                        .iter()
                        .map(|s| s.as_str())
                        .collect();
                    let svcs: Vec<_> = if groups.is_empty() {
                        Vec::new()
                    } else {
                        cfg.local_services
                            .iter()
                            .filter(|s| {
                                let g = if s.group.trim().is_empty() {
                                    "默认分组"
                                } else {
                                    s.group.trim()
                                };
                                groups.contains(g)
                            })
                            .cloned()
                            .collect()
                    };
                    let tunnel_ids = preset.tunnel_ids.clone();
                    let remote_groups = preset.remote_container_groups.clone();
                    (
                        profile,
                        cfg.profiles.clone(),
                        cfg.alerts.clone(),
                        tunnel_ids,
                        remote_groups,
                        svcs,
                    )
                };

                let mut failed = Vec::new();
                let has_explicit_remote_groups = !remote_groups.is_empty();

                // 1. Wake explicitly selected remote Docker container groups first
                if has_explicit_remote_groups {
                    let target_groups: std::collections::HashSet<&str> =
                        remote_groups.iter().map(|s| s.as_str()).collect();
                    let all_overrides = self
                        .store
                        .list_container_group_overrides()
                        .unwrap_or_default();
                    let overrides = all_overrides.get(&profile_id);

                    let mut current_containers = self
                        .monitor
                        .snapshot_containers_for(&profile_id)
                        .await;
                    if current_containers.is_empty() {
                        if let Ok(list) = self
                            .monitor
                            .collect_containers(
                                &profile,
                                &all_profiles,
                                &self.ssh_pool,
                                &self.secrets,
                                false,
                                &alerts,
                                &self.events_tx,
                            )
                            .await
                        {
                            current_containers = list;
                        }
                    }

                    let mut started_any = false;
                    for c in current_containers {
                        let grp = overrides
                            .and_then(|m| m.get(&c.name))
                            .map(|s| s.as_str())
                            .or_else(|| {
                                c.project
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                            })
                            .unwrap_or("独立容器");
                        if target_groups.contains(grp) && c.state != "running" {
                            match self
                                .monitor
                                .docker_action(
                                    &profile,
                                    &all_profiles,
                                    &self.ssh_pool,
                                    &self.secrets,
                                    &c.name,
                                    dtm_common::ipc::DockerOp::Start,
                                )
                                .await
                            {
                                Ok(_) => started_any = true,
                                Err(err) => failed.push(format!("容器 {}: {err:#}", c.name)),
                            }
                        }
                    }
                    if started_any {
                        let _ = self
                            .monitor
                            .collect_containers(
                                &profile,
                                &all_profiles,
                                &self.ssh_pool,
                                &self.secrets,
                                false,
                                &alerts,
                                &self.events_tx,
                            )
                            .await;
                    }
                }

                // 2. Start selected SSH tunnels. When remote_container_groups is explicitly set,
                // bypass per-tunnel auto_wake_container so we never wake a conflicting project's container.
                for tid in tunnel_ids {
                    if has_explicit_remote_groups {
                        let Some(rule) = profile.tunnels.iter().find(|t| t.id == tid).cloned() else {
                            failed.push(format!("{tid}: 隧道规则不存在"));
                            continue;
                        };
                        if matches!(
                            rule.mode,
                            dtm_common::config::ForwardMode::Local
                                | dtm_common::config::ForwardMode::DynamicSocks5
                        ) {
                            if let Some(conflict) =
                                self.tunnels.check_port_conflict(rule.local_port)
                            {
                                failed.push(format!(
                                    "{tid}: 端口 {} 被 {} (PID {}) 占用",
                                    conflict.port, conflict.process_name, conflict.pid
                                ));
                                continue;
                            }
                        }
                        if let Err(err) = self
                            .tunnels
                            .start_tunnel(
                                profile.clone(),
                                all_profiles.clone(),
                                rule,
                                self.ssh_pool.clone(),
                                self.secrets.clone(),
                                self.events_tx.clone(),
                            )
                            .await
                        {
                            failed.push(format!("{tid}: {err:#}"));
                        }
                    } else {
                        match self
                            .handle_request_boxed(IpcRequest::StartTunnel {
                                profile_id: profile_id.clone(),
                                tunnel_id: tid.clone(),
                            })
                            .await
                        {
                            IpcResponse::Ok => {}
                            IpcResponse::PortConflict(c) => {
                                failed.push(format!(
                                    "{tid}: 端口 {} 被 {} (PID {}) 占用",
                                    c.port, c.process_name, c.pid
                                ));
                            }
                            IpcResponse::Error { message } => {
                                failed.push(format!("{tid}: {message}"));
                            }
                            _ => {}
                        }
                    }
                }

                // 3. Start selected local service groups
                for svc in linked_local_services {
                    if let Err(err) = self.runner.start_service(&svc, &self.events_tx).await {
                        failed.push(format!("本地服务 {}: {err:#}", svc.name));
                    }
                }
                if failed.is_empty() {
                    self.push_diagnostic(
                        DiagnosticLevel::Info,
                        "tunnel",
                        format!("场景预设 '{preset_id}' 启动完成"),
                    )
                    .await;
                    IpcResponse::Ok
                } else {
                    IpcResponse::Error {
                        message: format!("部分隧道启动失败: {}", failed.join(" | ")),
                    }
                }
            }
            IpcRequest::UpsertPreset { profile_id, preset } => {
                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                if let Some(existing) = profile.presets.iter_mut().find(|pr| pr.id == preset.id) {
                    *existing = preset;
                } else {
                    profile.presets.push(preset);
                }
                if let Err(err) = Self::write_config_atomic(&self.paths.config_file, &cfg) {
                    return IpcResponse::Error {
                        message: format!("保存场景预设失败: {err:#}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DeletePreset {
                profile_id,
                preset_id,
            } => {
                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                profile.presets.retain(|pr| pr.id != preset_id);
                if let Err(err) = Self::write_config_atomic(&self.paths.config_file, &cfg) {
                    return IpcResponse::Error {
                        message: format!("保存配置失败: {err:#}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::UpsertLocalService { service } => {
                if let Err(err) = validate_local_service(&service) {
                    return IpcResponse::Error {
                        message: format!("{err:#}"),
                    };
                }
                let mut cfg = self.config.write().await;
                if let Some(existing) = cfg
                    .local_services
                    .iter_mut()
                    .find(|s| s.id == service.id)
                {
                    *existing = service;
                } else {
                    cfg.local_services.push(service);
                }
                if let Err(err) = Self::write_config_atomic(&self.paths.config_file, &cfg) {
                    return IpcResponse::Error {
                        message: format!("保存本地服务失败: {err:#}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DeleteLocalService { service_id } => {
                self.runner.remove_service(&service_id, &self.events_tx).await;
                let mut cfg = self.config.write().await;
                cfg.local_services.retain(|s| s.id != service_id);
                if let Err(err) = Self::write_config_atomic(&self.paths.config_file, &cfg) {
                    return IpcResponse::Error {
                        message: format!("保存配置失败: {err:#}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::ReorderLocalServices { services } => {
                for svc in &services {
                    if let Err(err) = validate_local_service(svc) {
                        return IpcResponse::Error {
                            message: format!("{err:#}"),
                        };
                    }
                }
                let mut cfg = self.config.write().await;
                cfg.local_services = services;
                if let Err(err) = Self::write_config_atomic(&self.paths.config_file, &cfg) {
                    return IpcResponse::Error {
                        message: format!("保存排序失败: {err:#}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::StartLocalService { service_id } => {
                let svc = {
                    let cfg = self.config.read().await;
                    cfg.local_services
                        .iter()
                        .find(|s| s.id == service_id)
                        .cloned()
                };
                let Some(svc) = svc else {
                    return IpcResponse::Error {
                        message: format!("本地服务不存在: {service_id}"),
                    };
                };
                match self.runner.start_service(&svc, &self.events_tx).await {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::StopLocalService { service_id } => {
                match self.runner.stop_service(&service_id, &self.events_tx).await {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::RestartLocalService { service_id } => {
                let svc = {
                    let cfg = self.config.read().await;
                    cfg.local_services
                        .iter()
                        .find(|s| s.id == service_id)
                        .cloned()
                };
                let Some(svc) = svc else {
                    return IpcResponse::Error {
                        message: format!("本地服务不存在: {service_id}"),
                    };
                };
                match self.runner.restart_service(&svc, &self.events_tx).await {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::StartLocalGroup { group } => {
                let services: Vec<_> = {
                    let cfg = self.config.read().await;
                    cfg.local_services
                        .iter()
                        .filter(|s| s.group == group)
                        .cloned()
                        .collect()
                };
                let mut errors = Vec::new();
                for svc in services {
                    if let Err(err) = self.runner.start_service(&svc, &self.events_tx).await {
                        errors.push(format!("{}: {err:#}", svc.name));
                    }
                }
                if errors.is_empty() {
                    IpcResponse::Ok
                } else {
                    IpcResponse::Error {
                        message: errors.join(" | "),
                    }
                }
            }
            IpcRequest::StopLocalGroup { group } => {
                let ids: Vec<String> = {
                    let cfg = self.config.read().await;
                    cfg.local_services
                        .iter()
                        .filter(|s| s.group == group)
                        .map(|s| s.id.clone())
                        .collect()
                };
                for id in ids {
                    let _ = self.runner.stop_service(&id, &self.events_tx).await;
                }
                IpcResponse::Ok
            }
            IpcRequest::StopAllLocalServices => {
                self.runner.stop_all(&self.events_tx).await;
                IpcResponse::Ok
            }
            IpcRequest::GetLocalServiceLogs { service_id, tail } => {
                let lines = self.runner.get_logs(&service_id, tail).await;
                IpcResponse::LocalServiceLogs { service_id, lines }
            }
            IpcRequest::ClearLocalServiceLogs { service_id } => {
                self.runner.clear_logs(&service_id).await;
                IpcResponse::Ok
            }
            IpcRequest::ListCloudCheckpoints { profile_id } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(p) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned() else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (p, cfg.profiles.clone())
                };
                match self
                    .checkpoints
                    .list_checkpoints(
                        &profile,
                        &all_profiles,
                        &self.secrets,
                        &self.ssh_pool,
                        &self.events_tx,
                    )
                    .await
                {
                    Ok(items) => IpcResponse::CloudCheckpoints { profile_id, items },
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::CreateCloudCheckpoint {
                profile_id,
                name,
                note,
                include_postgres,
                include_neo4j,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(p) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned() else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (p, cfg.profiles.clone())
                };
                match self
                    .checkpoints
                    .create_checkpoint(
                        &profile,
                        &all_profiles,
                        &self.secrets,
                        &self.ssh_pool,
                        &self.events_tx,
                        &name,
                        &note,
                        include_postgres,
                        include_neo4j,
                    )
                    .await
                {
                    Ok(item) => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "checkpoint",
                            format!("已创建云端实验快照 '{}' ({})", item.name, item.id),
                        )
                        .await;
                        IpcResponse::CloudCheckpointCreated { item }
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::RestoreCloudCheckpoint {
                profile_id,
                checkpoint_id,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(p) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned() else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (p, cfg.profiles.clone())
                };
                match self
                    .checkpoints
                    .restore_checkpoint(
                        &profile,
                        &all_profiles,
                        &self.secrets,
                        &self.ssh_pool,
                        &self.events_tx,
                        &checkpoint_id,
                    )
                    .await
                {
                    Ok(item) => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "checkpoint",
                            format!("已回滚云端数据库到实验快照 '{}'", item.name),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::DeleteCloudCheckpoint {
                profile_id,
                checkpoint_id,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(p) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned() else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (p, cfg.profiles.clone())
                };
                match self
                    .checkpoints
                    .delete_checkpoint(
                        &profile,
                        &all_profiles,
                        &self.secrets,
                        &self.ssh_pool,
                        &self.events_tx,
                        &checkpoint_id,
                    )
                    .await
                {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::TestConnection { profile_id } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };

                self.push_diagnostic(
                    DiagnosticLevel::Info,
                    "ssh",
                    format!("Testing SSH connection to '{}'", profile.host),
                )
                .await;

                let res = self
                    .ssh_pool
                    .test_connection(&profile, &all_profiles, &self.secrets)
                    .await;
                self.push_diagnostic(
                    if res.ok {
                        DiagnosticLevel::Info
                    } else {
                        DiagnosticLevel::Error
                    },
                    "ssh",
                    format!("Connection test [{}]: {}", profile_id, res.message),
                )
                .await;
                IpcResponse::ConnectionTest(res)
            }
            IpcRequest::RunPreflight { profile_id } => {
                let (profile, all_profiles, alerts) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone(), cfg.alerts.clone())
                };
                let report = self
                    .monitor
                    .run_preflight(
                        &profile,
                        &all_profiles,
                        &self.ssh_pool,
                        &self.tunnels,
                        &self.secrets,
                        &alerts,
                        &self.events_tx,
                    )
                    .await;
                IpcResponse::Preflight(report)
            }
            IpcRequest::SetMonitorViewActive { active } => {
                self.monitor_view_active.store(active, Ordering::Relaxed);
                IpcResponse::Ok
            }
            IpcRequest::QueryDockerDiskUsage { profile_id } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };
                match self
                    .monitor
                    .query_docker_disk_usage(&profile, &all_profiles, &self.ssh_pool, &self.secrets)
                    .await
                {
                    Ok(disk) => IpcResponse::DockerDisk(disk),
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::PruneDockerSafe { profile_id } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };
                match self
                    .monitor
                    .prune_docker_safe(&profile, &all_profiles, &self.ssh_pool, &self.secrets)
                    .await
                {
                    Ok(_) => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "docker",
                            format!("Completed safe Docker prune on '{profile_id}'"),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::SwitchEnvMode {
                profile_id,
                to_cloud,
            } => {
                let profile = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    profile
                };
                match switch_env_mode(&profile, to_cloud) {
                    Ok(keys_count) => {
                        if !to_cloud {
                            self.tunnels.stop_all(&self.events_tx).await;
                        }
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "env",
                            format!(
                                "Switched .env to {} mode ({} keys updated, .env.bak saved)",
                                if to_cloud { "Cloud Base" } else { "Local Docker" },
                                keys_count
                            ),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::InspectEnvFile {
                profile_id,
                env_path,
            } => {
                let cfg = self.config.read().await;
                let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                IpcResponse::EnvInspection(inspect_env_file(profile, env_path.as_deref()))
            }
            IpcRequest::ImportFromEnvFile {
                profile_id,
                env_path,
            } => {
                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                match import_from_env_file(profile, &env_path, &self.secrets) {
                    Ok(count) => {
                        if let Err(err) = self.save_config(&cfg).await {
                            return IpcResponse::Error {
                                message: format!("Failed to persist imported .env config: {err}"),
                            };
                        }
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "env",
                            format!("Imported {count} service configs from {env_path}"),
                        )
                        .await;
                        IpcResponse::ImportedProfiles { count }
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::RunDbQuery {
                profile_id,
                db_kind,
                query,
                allow_write,
            } => {
                let db_cfg = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id) else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    let mut db = profile.db.clone();
                    // Sync local port from matching tunnel rule if present.
                    if let Some(t) = profile
                        .tunnels
                        .iter()
                        .find(|t| t.service == ServiceKind::Postgres)
                    {
                        db.pg_local_port = t.local_port;
                    }
                    if let Some(t) = profile
                        .tunnels
                        .iter()
                        .find(|t| t.service == ServiceKind::Redis)
                    {
                        db.redis_local_port = t.local_port;
                    }
                    if let Some(t) = profile
                        .tunnels
                        .iter()
                        .find(|t| t.service == ServiceKind::Neo4jHttp)
                    {
                        db.neo4j_http_local_port = t.local_port;
                    }
                    db
                };

                match self
                    .db_service
                    .execute(&db_cfg, &self.secrets, db_kind, &query, allow_write)
                    .await
                {
                    Ok(res) => {
                        let _ = self.store.record_query_history(
                            &profile_id,
                            db_kind,
                            &query,
                            res.elapsed_ms,
                            res.rows.len(),
                            true,
                        );
                        IpcResponse::DbQuery(res)
                    }
                    Err(err) => {
                        let _ = self
                            .store
                            .record_query_history(&profile_id, db_kind, &query, 0, 0, false);
                        IpcResponse::Error {
                            message: format!("{err:#}"),
                        }
                    }
                }
            }
            IpcRequest::SaveDbConnection {
                profile_id,
                mut db,
                pg_password,
                redis_password,
                neo4j_password,
            } => {
                if let Some(pw) = pg_password.filter(|s| !s.is_empty()) {
                    let sref = format!("{profile_id}-pg-pass");
                    if let Err(err) = self.secrets.set(&sref, &pw) {
                        return IpcResponse::Error {
                            message: format!("Failed to store PG password in keyring: {err}"),
                        };
                    }
                    db.pg_password_secret_ref = Some(sref);
                }
                if let Some(pw) = redis_password.filter(|s| !s.is_empty()) {
                    let sref = format!("{profile_id}-redis-pass");
                    if let Err(err) = self.secrets.set(&sref, &pw) {
                        return IpcResponse::Error {
                            message: format!("Failed to store Redis password in keyring: {err}"),
                        };
                    }
                    db.redis_password_secret_ref = Some(sref);
                }
                if let Some(pw) = neo4j_password.filter(|s| !s.is_empty()) {
                    let sref = format!("{profile_id}-neo4j-pass");
                    if let Err(err) = self.secrets.set(&sref, &pw) {
                        return IpcResponse::Error {
                            message: format!("Failed to store Neo4j password in keyring: {err}"),
                        };
                    }
                    db.neo4j_password_secret_ref = Some(sref);
                }

                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                profile.db = db;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save DB settings: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::UpsertSnippet { snippet } => {
                let mut cfg = self.config.write().await;
                if let Some(existing) = cfg.snippets.iter_mut().find(|s| s.id == snippet.id) {
                    *existing = snippet;
                } else {
                    cfg.snippets.push(snippet);
                }
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save snippet: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DeleteSnippet { snippet_id } => {
                let mut cfg = self.config.write().await;
                cfg.snippets.retain(|s| s.id != snippet_id);
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to delete snippet: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::UpdateExternalTools { tools } => {
                let mut cfg = self.config.write().await;
                cfg.external_tools = tools;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save external tool paths: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::LaunchExternalClient {
                profile_id,
                db_kind,
            } => {
                self.launch_external_client_with_preflight(&profile_id, db_kind)
                    .await
            }
            IpcRequest::StartSync {
                profile_id,
                direction,
                include_postgres,
                include_neo4j,
                include_redis,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };
                match self
                    .sync
                    .start_sync(
                        profile,
                        all_profiles,
                        SyncOptions {
                            direction,
                            include_postgres,
                            include_neo4j,
                            include_redis,
                        },
                        self.ssh_pool.clone(),
                        self.secrets.clone(),
                        self.events_tx.clone(),
                    )
                    .await
                {
                    Ok(()) => {
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "sync",
                            format!("Started {:?} sync for profile '{profile_id}'", direction),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::CancelSync => {
                if self.sync.cancel_active().await {
                    self.push_diagnostic(
                        DiagnosticLevel::Warn,
                        "sync",
                        "Cancellation requested for active sync job",
                    )
                    .await;
                }
                IpcResponse::Ok
            }
            IpcRequest::RollbackSnapshot {
                profile_id,
                snapshot_id,
            } => {
                let profile = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    profile
                };
                match self.sync.rollback_snapshot(&profile, &snapshot_id).await {
                    Ok(msg) => {
                        self.push_diagnostic(DiagnosticLevel::Info, "sync", msg)
                            .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::RenameLocalSnapshot { snapshot_id, label } => {
                match self.sync.rename_snapshot(&snapshot_id, &label) {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::DeleteLocalSnapshot { snapshot_id } => {
                match self.sync.delete_snapshot(&snapshot_id) {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::SaveAgentConfig {
                mut config,
                api_key,
            } => {
                if let Some(key) = api_key.filter(|s| !s.trim().is_empty()) {
                    let sref = "agent-llm-api-key".to_string();
                    if let Err(err) = self.secrets.set(&sref, key.trim()) {
                        return IpcResponse::Error {
                            message: format!("Failed to store LLM API key in keyring: {err}"),
                        };
                    }
                    config.api_key_secret_ref = Some(sref);
                }
                let mut cfg = self.config.write().await;
                cfg.agent = config;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save Agent config: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::TestAgentConnection {
                base_url,
                model,
                api_key_override,
            } => {
                let res = self
                    .agent
                    .test_connection(self, &base_url, &model, api_key_override.as_deref())
                    .await;
                IpcResponse::ConnectionTest(res)
            }
            IpcRequest::AgentSendMessage {
                profile_id,
                message,
                images,
            } => {
                match Box::pin(self.agent.send_message(self.clone(), profile_id, message, images)).await {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::AgentCancel => {
                self.agent.cancel(self).await;
                IpcResponse::Ok
            }
            IpcRequest::AgentClearHistory => {
                self.agent.clear_history().await;
                IpcResponse::Ok
            }
            IpcRequest::AgentNewSession { profile_id } => {
                self.agent.new_session(profile_id.as_deref()).await;
                IpcResponse::Ok
            }
            IpcRequest::AgentSelectSession { session_id } => {
                match self.agent.select_session(&session_id).await {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::AgentDeleteSession { session_id } => {
                match self.agent.delete_session(&session_id).await {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::GetMemory { scope } => match self.memory.read_scope(&scope) {
                Ok((path, content)) => IpcResponse::MemoryContent {
                    scope,
                    path: path.display().to_string(),
                    content,
                },
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::SaveMemoryContent { scope, content } => {
                let secrets_vec = self.collect_known_secrets().await;
                let secret_refs: Vec<&str> = secrets_vec.iter().map(String::as_str).collect();
                match self
                    .memory
                    .write_scope_sanitized(&scope, &content, &secret_refs)
                {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::ConsolidateMemory { scope } => {
                match self.agent.consolidate_memory(self, &scope).await {
                    Ok((path, content)) => IpcResponse::MemoryContent {
                        scope,
                        path: path.display().to_string(),
                        content,
                    },
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::ListMemoryProjects => IpcResponse::MemoryProjects {
                items: self.memory.list_projects(),
            },
            IpcRequest::DeleteMemoryProject { project_id } => {
                match self.memory.delete_project(&project_id) {
                    Ok(()) => {
                        let mut cfg = self.config.write().await;
                        if cfg.agent.active_project.as_deref() == Some(project_id.as_str()) {
                            cfg.agent.active_project = None;
                            let _ = self.save_config(&cfg).await;
                        }
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::SetActiveMemoryProject { project_id } => {
                let normalized = project_id
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(ref pid) = normalized {
                    if let Err(err) = self.memory.resolve_scope_path(&format!("project:{pid}")) {
                        return IpcResponse::Error {
                            message: format!("{err:#}"),
                        };
                    }
                }
                let mut cfg = self.config.write().await;
                cfg.agent.active_project = normalized;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("保存活跃项目记忆失败: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::ClearQueryHistory => {
                let _ = self.store.clear_query_history();
                IpcResponse::Ok
            }
            IpcRequest::CreateContainerGroup {
                profile_id,
                group_name,
            } => match self.store.create_container_group(&profile_id, &group_name) {
                Ok(()) => IpcResponse::Ok,
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::DeleteContainerGroup {
                profile_id,
                group_name,
            } => match self.store.delete_container_group(&profile_id, &group_name) {
                Ok(()) => IpcResponse::Ok,
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::AssignContainerGroup {
                profile_id,
                container_name,
                group_name,
            } => match self.store.assign_container_group(
                &profile_id,
                &container_name,
                group_name.as_deref(),
            ) {
                Ok(()) => IpcResponse::Ok,
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::ImportSshConfig { path } => match import_ssh_config(path.as_deref()) {
                Ok(imported) => {
                    let mut cfg = self.config.write().await;
                    let mut added = 0usize;
                    for p in imported {
                        if !cfg.profiles.iter().any(|existing| existing.id == p.id) {
                            cfg.profiles.push(p);
                            added += 1;
                        }
                    }
                    if let Err(err) = self.save_config(&cfg).await {
                        return IpcResponse::Error {
                            message: format!("Failed to save imported SSH profiles: {err}"),
                        };
                    }
                    IpcResponse::ImportedProfiles { count: added }
                }
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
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
                        if let Err(msg) = new_cfg.validate_jump_hosts() {
                            return IpcResponse::Error { message: msg };
                        }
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
                let cfg = self.config.read().await;
                let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                match open_system_ssh_terminal(profile) {
                    Ok(()) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::OpenTerminal {
                profile_id,
                cols,
                rows,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };
                match self
                    .terminals
                    .open_session(
                        &profile,
                        &all_profiles,
                        &self.ssh_pool,
                        &self.secrets,
                        cols,
                        rows,
                        self.events_tx.clone(),
                    )
                    .await
                {
                    Ok(session_id) => IpcResponse::TerminalOpened { session_id },
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::TerminalInput {
                session_id,
                data_b64,
            } => match self.terminals.send_input(&session_id, &data_b64).await {
                Ok(()) => IpcResponse::Ok,
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::TerminalResize {
                session_id,
                cols,
                rows,
            } => match self.terminals.resize(&session_id, cols, rows).await {
                Ok(()) => IpcResponse::Ok,
                Err(err) => IpcResponse::Error {
                    message: format!("{err:#}"),
                },
            },
            IpcRequest::CloseTerminal { session_id } => {
                self.terminals.close_session(&session_id).await;
                IpcResponse::Ok
            }
            IpcRequest::UpdateUiConfig { ui } => {
                let auto_launch = ui.auto_launch;
                let mut cfg = self.config.write().await;
                cfg.ui = ui;
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save UI config: {err}"),
                    };
                }
                if let Err(err) = sync_os_auto_launch(auto_launch) {
                    warn!(error = %err, "Failed to update OS auto-launch registration");
                }
                IpcResponse::Ok
            }
            IpcRequest::UpsertProfile { profile } => {
                let mut cfg = self.config.write().await;
                let mut next = cfg.clone();
                if let Some(existing) = next.profiles.iter_mut().find(|p| p.id == profile.id) {
                    *existing = profile;
                } else {
                    next.profiles.push(profile);
                }
                if let Err(msg) = next.validate_jump_hosts() {
                    return IpcResponse::Error { message: msg };
                }
                if let Err(err) = self.save_config(&next).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save profile: {err}"),
                    };
                }
                *cfg = next;
                IpcResponse::Ok
            }
            IpcRequest::DeleteProfile { profile_id } => {
                let mut cfg = self.config.write().await;
                let before = cfg.profiles.len();
                cfg.profiles.retain(|p| p.id != profile_id);
                if cfg.profiles.len() == before {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                }
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to delete profile: {err}"),
                    };
                }
                self.ssh_pool.invalidate(&profile_id).await;
                IpcResponse::Ok
            }
            IpcRequest::UpsertTunnel { profile_id, rule } => {
                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                if let Some(existing) = profile.tunnels.iter_mut().find(|t| t.id == rule.id) {
                    *existing = rule;
                } else {
                    profile.tunnels.push(rule);
                }
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to save tunnel rule: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DeleteTunnel {
                profile_id,
                tunnel_id,
            } => {
                self.tunnels
                    .stop_tunnel(&profile_id, &tunnel_id, &self.events_tx)
                    .await;
                let mut cfg = self.config.write().await;
                let Some(profile) = cfg.profiles.iter_mut().find(|p| p.id == profile_id) else {
                    return IpcResponse::Error {
                        message: format!("Profile not found: {profile_id}"),
                    };
                };
                profile.tunnels.retain(|t| t.id != tunnel_id);
                if let Err(err) = self.save_config(&cfg).await {
                    return IpcResponse::Error {
                        message: format!("Failed to delete tunnel rule: {err}"),
                    };
                }
                IpcResponse::Ok
            }
            IpcRequest::DockerAction {
                profile_id,
                container_name,
                op,
            } => {
                let (profile, all_profiles, alerts) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone(), cfg.alerts.clone())
                };
                match self
                    .monitor
                    .docker_action(
                        &profile,
                        &all_profiles,
                        &self.ssh_pool,
                        &self.secrets,
                        &container_name,
                        op,
                    )
                    .await
                {
                    Ok(_) => {
                        let _ = self
                            .monitor
                            .collect_containers(
                                &profile,
                                &all_profiles,
                                &self.ssh_pool,
                                &self.secrets,
                                false,
                                &alerts,
                                &self.events_tx,
                            )
                            .await;
                        self.push_diagnostic(
                            DiagnosticLevel::Info,
                            "docker",
                            format!("Docker {op:?} succeeded for '{container_name}' on '{profile_id}'"),
                        )
                        .await;
                        IpcResponse::Ok
                    }
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::GetContainerLogs {
                profile_id,
                container_name,
                tail,
            } => {
                let (profile, all_profiles) = {
                    let cfg = self.config.read().await;
                    let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id).cloned()
                    else {
                        return IpcResponse::Error {
                            message: format!("Profile not found: {profile_id}"),
                        };
                    };
                    (profile, cfg.profiles.clone())
                };
                match self
                    .monitor
                    .container_logs(
                        &profile,
                        &all_profiles,
                        &self.ssh_pool,
                        &self.secrets,
                        &container_name,
                        tail,
                    )
                    .await
                {
                    Ok(logs) => IpcResponse::ContainerLogs {
                        container_name,
                        logs,
                    },
                    Err(err) => IpcResponse::Error {
                        message: format!("{err:#}"),
                    },
                }
            }
            IpcRequest::ShutdownDaemon => IpcResponse::Ok,
        }
    }

    pub async fn shutdown(&self) {
        self.runner.stop_all(&self.events_tx).await;
        self.terminals.close_all().await;
        self.sync.cancel_active().await;
        self.tunnels.stop_all(&self.events_tx).await;
        self.ssh_pool.close_all().await;
        let _ = std::fs::remove_file(&self.paths.ipc_token_file);
        info!("CoreFacade shut down cleanly");
    }

    async fn launch_external_client_with_preflight(
        self: &Arc<Self>,
        profile_id: &str,
        db_kind: DbKind,
    ) -> IpcResponse {
        let target_svc = match db_kind {
            DbKind::Postgres => ServiceKind::Postgres,
            DbKind::Redis => ServiceKind::Redis,
            DbKind::Neo4j => ServiceKind::Neo4jHttp,
        };

        let (rule_opt, tools, neo4j_port) = {
            let cfg = self.config.read().await;
            let Some(profile) = cfg.profiles.iter().find(|p| p.id == profile_id) else {
                return IpcResponse::Error {
                    message: format!("Profile not found: {profile_id}"),
                };
            };
            let rule = profile
                .tunnels
                .iter()
                .find(|t| t.service == target_svc)
                .cloned();
            let port = rule
                .as_ref()
                .map(|r| r.local_port)
                .unwrap_or(profile.db.neo4j_http_local_port);
            (rule, cfg.external_tools.clone(), port)
        };

        // 1. Foolproof preflight: ensure the corresponding tunnel is online before launching!
        if let Some(rule) = &rule_opt {
            let is_online = self.tunnels.list_statuses().await.iter().any(|s| {
                s.profile_id == profile_id
                    && s.tunnel_id == rule.id
                    && matches!(s.state, dtm_common::models::TunnelState::Connected)
            });

            if !is_online {
                let start_resp = Box::pin(self.handle_request(IpcRequest::StartTunnel {
                    profile_id: profile_id.to_string(),
                    tunnel_id: rule.id.clone(),
                }))
                .await;
                if matches!(
                    start_resp,
                    IpcResponse::Error { .. } | IpcResponse::PortConflict(_)
                ) {
                    return start_resp;
                }

                // Wait up to 5s for tunnel connection to settle.
                for _ in 0..20 {
                    let ready = self.tunnels.list_statuses().await.iter().any(|s| {
                        s.profile_id == profile_id
                            && s.tunnel_id == rule.id
                            && matches!(s.state, dtm_common::models::TunnelState::Connected)
                    });
                    if ready {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }

        // 2. Launch external client or browser.
        match db_kind {
            DbKind::Neo4j => {
                let url = format!("http://127.0.0.1:{neo4j_port}");
                if let Err(err) = open::that(&url) {
                    return IpcResponse::Error {
                        message: format!("无法打开浏览器 ({url}): {err}"),
                    };
                }
                IpcResponse::Ok
            }
            DbKind::Postgres => {
                let Some(path) = tools.postgres_client_path.filter(|s| !s.trim().is_empty()) else {
                    return IpcResponse::Error {
                        message: "尚未配置本地 PostgreSQL 客户端（如 Navicat / DBeaver）路径，请先在查库页“外联配置”中指定可执行文件".to_string(),
                    };
                };
                match std::process::Command::new(&path).spawn() {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("启动 PostgreSQL 客户端失败 ({path}): {err}"),
                    },
                }
            }
            DbKind::Redis => {
                let Some(path) = tools.redis_client_path.filter(|s| !s.trim().is_empty()) else {
                    return IpcResponse::Error {
                        message: "尚未配置本地 Redis 客户端路径，请先在查库页“外联配置”中指定可执行文件".to_string(),
                    };
                };
                match std::process::Command::new(&path).spawn() {
                    Ok(_) => IpcResponse::Ok,
                    Err(err) => IpcResponse::Error {
                        message: format!("启动 Redis 客户端失败 ({path}): {err}"),
                    },
                }
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Registers or removes `dtm-daemon` from OS login startup (Windows HKCU Run key).
fn sync_os_auto_launch(enable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        const VALUE_NAME: &str = "DevTunnelManager";
        if enable {
            let exe = std::env::current_exe()?;
            let exe_str = format!("\"{}\"", exe.display());
            let status = std::process::Command::new("reg")
                .args(["add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &exe_str, "/f"])
                .status()?;
            if !status.success() {
                anyhow::bail!("reg add failed with status {status}");
            }
        } else {
            let _ = std::process::Command::new("reg")
                .args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])
                .status();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Ok(())
    }
}

/// Samples local workstation CPU & RAM usage via zero-overhead native OS APIs (no subprocesses).
fn sample_local_host_metrics(prev_cpu: &mut Option<(u64, u64)>) -> Option<LocalHostMetrics> {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }

        #[repr(C)]
        #[derive(Clone, Copy)]
        struct FileTime {
            low: u32,
            high: u32,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
            fn GetSystemTimes(
                idle_time: *mut FileTime,
                kernel_time: *mut FileTime,
                user_time: *mut FileTime,
            ) -> i32;
        }

        let mut mem = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        let ok_mem = unsafe { GlobalMemoryStatusEx(&mut mem) != 0 };
        if !ok_mem || mem.ull_total_phys == 0 {
            return None;
        }
        let total_mb = mem.ull_total_phys / (1024 * 1024);
        let used_mb = mem.ull_total_phys.saturating_sub(mem.ull_avail_phys) / (1024 * 1024);
        let mem_pct = (used_mb as f32 / total_mb.max(1) as f32) * 100.0;

        let mut idle_ft = FileTime { low: 0, high: 0 };
        let mut kernel_ft = FileTime { low: 0, high: 0 };
        let mut user_ft = FileTime { low: 0, high: 0 };
        let mut cpu_pct = 0.0f32;
        if unsafe { GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft) != 0 } {
            let to_u64 = |f: FileTime| ((f.high as u64) << 32) | (f.low as u64);
            let idle = to_u64(idle_ft);
            let total = to_u64(kernel_ft).saturating_add(to_u64(user_ft));
            if let Some((prev_idle, prev_total)) = *prev_cpu {
                let d_idle = idle.saturating_sub(prev_idle);
                let d_total = total.saturating_sub(prev_total);
                if d_total > 0 {
                    cpu_pct = ((d_total.saturating_sub(d_idle)) as f32 / d_total as f32) * 100.0;
                }
            }
            *prev_cpu = Some((idle, total));
        }

        Some(LocalHostMetrics {
            cpu_percent: cpu_pct.clamp(0.0, 100.0),
            mem_used_mb: used_mb,
            mem_total_mb: total_mb,
            mem_percent: mem_pct.clamp(0.0, 100.0),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = prev_cpu;
        None
    }
}
