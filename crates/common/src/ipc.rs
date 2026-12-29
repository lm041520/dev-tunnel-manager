use serde::{Deserialize, Serialize};

use crate::config::UiConfig;
use crate::models::{
    ConnectionTestResult, ContainerInfo, DiagnosticLogEntry, FullSnapshot, PortConflict,
    ServerMetrics, TunnelRuntimeStatus,
};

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
    Ping,
    GetSnapshot,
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
    DockerAction {
        profile_id: String,
        container_name: String,
        op: DockerOp,
    },
    ShutdownDaemon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong,
    Snapshot(FullSnapshot),
    Ok,
    ConnectionTest(ConnectionTestResult),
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
    DiagnosticLog(DiagnosticLogEntry),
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
