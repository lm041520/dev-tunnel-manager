use serde::{Deserialize, Serialize};

use crate::config::{ServerProfile, TunnelRule, UiConfig};
use crate::models::{
    ConnectionTestResult, ContainerInfo, DiagnosticLogEntry, DockerDiskUsage, FullSnapshot,
    PendingPrompt, PortConflict, PreflightReport, ServerMetrics, TunnelRuntimeStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Gui,
    Cli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockerOp {
    Start,
    Stop,
    Restart,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    /// Initial handshake verifying protocol compatibility, local auth token, and client role.
    Hello {
        protocol_version: u32,
        client_kind: ClientKind,
        auth_token: String,
    },
    Ping,
    GetSnapshot,
    /// Resolves a pending host-key verification or L3 approval prompt.
    ResolvePrompt {
        prompt_id: String,
        approved: bool,
    },
    StartTunnel {
        profile_id: String,
        tunnel_id: String,
    },
    StopTunnel {
        profile_id: String,
        tunnel_id: String,
    },
    StopAllTunnels,
    TestConnection {
        profile_id: String,
    },
    /// Runs the 5-step Preflight Doctor check for a profile.
    RunPreflight {
        profile_id: String,
    },
    /// Notifies daemon whether the GUI Monitor tab is visible (controls on-demand `docker stats`).
    SetMonitorViewActive {
        active: bool,
    },
    /// On-demand `docker system df` query (not polled in background).
    QueryDockerDiskUsage {
        profile_id: String,
    },
    /// L3-confirmed safe prune of dangling images and build cache (never touches volumes).
    PruneDockerSafe {
        profile_id: String,
    },
    /// Switches local `.env` between Cloud Base and Local Docker overrides (backs up `.env.bak`).
    SwitchEnvMode {
        profile_id: String,
        to_cloud: bool,
    },
    ImportSshConfig {
        /// Optional custom path; defaults to `~/.ssh/config`.
        path: Option<String>,
    },
    ExportSanitizedConfig,
    ImportConfig {
        toml_content: String,
    },
    OpenSystemTerminal {
        profile_id: String,
    },
    UpdateUiConfig {
        ui: UiConfig,
    },
    UpsertProfile {
        profile: ServerProfile,
    },
    DeleteProfile {
        profile_id: String,
    },
    UpsertTunnel {
        profile_id: String,
        rule: TunnelRule,
    },
    DeleteTunnel {
        profile_id: String,
        tunnel_id: String,
    },
    DockerAction {
        profile_id: String,
        container_name: String,
        op: DockerOp,
    },
    GetContainerLogs {
        profile_id: String,
        container_name: String,
        tail: u32,
    },
    ShutdownDaemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Welcome {
        protocol_version: u32,
        daemon_version: String,
    },
    Pong,
    Snapshot(FullSnapshot),
    Ok,
    ConnectionTest(ConnectionTestResult),
    Preflight(PreflightReport),
    DockerDisk(DockerDiskUsage),
    ContainerLogs {
        container_name: String,
        logs: String,
    },
    ExportedConfig { toml_content: String },
    ImportedProfiles { count: usize },
    PortConflict(PortConflict),
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcEvent {
    TunnelStatusChanged(TunnelRuntimeStatus),
    MetricsUpdated(ServerMetrics),
    ContainersUpdated {
        profile_id: String,
        containers: Vec<ContainerInfo>,
    },
    IdleContainerReminder {
        profile_id: String,
        tunnel_id: String,
        container_name: String,
        idle_mins: u32,
    },
    DiagnosticLog(DiagnosticLogEntry),
    PromptAdded(PendingPrompt),
    PromptResolved {
        prompt_id: String,
    },
    /// Emitted when a slow subscriber lagged behind the broadcast buffer and must resync.
    ResyncRequired,
    Alert {
        title: String,
        body: String,
    },
}

/// Wire envelope exchanged over the local IPC channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireMessage {
    Request { id: u64, payload: IpcRequest },
    Response { id: u64, payload: IpcResponse },
    Event { payload: IpcEvent },
}
