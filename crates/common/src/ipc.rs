use serde::{Deserialize, Serialize};

use crate::config::{
    AgentConfig, DbConnectionConfig, DbKind, ExternalToolsConfig, LocalServiceConfig, QuerySnippet,
    ServerProfile, TunnelPreset, TunnelRule, UiConfig,
};
use crate::models::{
    AgentChatMessage, AgentTokenUsage, CloudCheckpointInfo, CloudCheckpointProgress,
    ConnectionTestResult, ContainerInfo, DbQueryResult, DiagnosticLogEntry, DockerDiskUsage,
    EnvInspectionReport, FullSnapshot, LocalHostMetrics, LocalServiceRuntimeStatus, PendingPrompt,
    PortConflict, PreflightReport, ServerMetrics, SyncDirection, SyncProgress, TunnelRuntimeStatus,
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
    /// Stops active tunnels for a profile and optionally pauses linked remote containers & local services.
    StopAllWithContainers {
        profile_id: String,
        pause_containers: bool,
        #[serde(default)]
        stop_local_services: bool,
    },
    /// Force-terminates a local process by PID (used for one-click port conflict resolution).
    KillProcess {
        pid: u32,
    },
    /// Starts all tunnels defined in a named scene preset (auto-waking linked containers).
    StartPreset {
        profile_id: String,
        preset_id: String,
    },
    UpsertPreset {
        profile_id: String,
        preset: TunnelPreset,
    },
    DeletePreset {
        profile_id: String,
        preset_id: String,
    },
    UpsertLocalService {
        service: LocalServiceConfig,
    },
    DeleteLocalService {
        service_id: String,
    },
    ReorderLocalServices {
        services: Vec<LocalServiceConfig>,
    },
    StartLocalService {
        service_id: String,
    },
    StopLocalService {
        service_id: String,
    },
    RestartLocalService {
        service_id: String,
    },
    StartLocalGroup {
        group: String,
    },
    StopLocalGroup {
        group: String,
    },
    StopAllLocalServices,
    GetLocalServiceLogs {
        service_id: String,
        tail: usize,
    },
    ClearLocalServiceLogs {
        service_id: String,
    },
    ListCloudCheckpoints {
        profile_id: String,
    },
    CreateCloudCheckpoint {
        profile_id: String,
        name: String,
        note: String,
        include_postgres: bool,
        include_neo4j: bool,
    },
    RestoreCloudCheckpoint {
        profile_id: String,
        checkpoint_id: String,
    },
    DeleteCloudCheckpoint {
        profile_id: String,
        checkpoint_id: String,
    },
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
    /// Inspects a local `.env` file against the active profile's configured tunnel ports.
    InspectEnvFile {
        profile_id: String,
        env_path: Option<String>,
    },
    /// Reverse-imports DB connection metadata and tunnel ports from a local `.env` file.
    ImportFromEnvFile {
        profile_id: String,
        env_path: String,
    },
    /// Executes a lightweight database query (read-only enforced unless `allow_write` is true).
    RunDbQuery {
        profile_id: String,
        db_kind: DbKind,
        query: String,
        allow_write: bool,
    },
    /// Updates database connection metadata and stores optional passwords securely in OS `keyring`.
    SaveDbConnection {
        profile_id: String,
        db: DbConnectionConfig,
        pg_password: Option<String>,
        redis_password: Option<String>,
        neo4j_password: Option<String>,
    },
    UpsertSnippet {
        snippet: QuerySnippet,
    },
    DeleteSnippet {
        snippet_id: String,
    },
    UpdateExternalTools {
        tools: ExternalToolsConfig,
    },
    /// Foolproof external client launcher: ensures tunnel (and linked container) is online first.
    LaunchExternalClient {
        profile_id: String,
        db_kind: DbKind,
    },
    /// Starts a Git-style manual Pull/Push/BackupOnly data sync over a dedicated SSH session.
    StartSync {
        profile_id: String,
        direction: SyncDirection,
        include_postgres: bool,
        include_neo4j: bool,
        include_redis: bool,
    },
    /// Cancels an active data sync job and triggers guaranteed cleanup.
    CancelSync,
    /// Restores a previously saved local snapshot back into local Docker containers.
    RollbackSnapshot {
        profile_id: String,
        snapshot_id: String,
    },
    /// Updates the display label of a local snapshot.
    RenameLocalSnapshot {
        snapshot_id: String,
        label: String,
    },
    /// Deletes a local snapshot directory from disk.
    DeleteLocalSnapshot {
        snapshot_id: String,
    },
    /// Saves OpenAI-compatible Ops Agent config (API key stored exclusively in OS `keyring`).
    SaveAgentConfig {
        config: AgentConfig,
        api_key: Option<String>,
    },
    /// Tests connectivity and credentials for an OpenAI-compatible LLM endpoint.
    TestAgentConnection {
        base_url: String,
        model: String,
        api_key_override: Option<String>,
    },
    /// Sends a natural-language ops query (with optional base64 data-URL screenshots) to the built-in Ops Agent.
    AgentSendMessage {
        profile_id: Option<String>,
        message: String,
        #[serde(default)]
        images: Vec<String>,
    },
    /// Aborts the currently running Ops Agent turn immediately.
    AgentCancel,
    /// Clears messages in the active Ops Agent session.
    AgentClearHistory,
    /// Creates a new Ops Agent conversation session and makes it active.
    AgentNewSession {
        profile_id: Option<String>,
    },
    /// Switches the active Ops Agent session to a persisted historical session.
    AgentSelectSession {
        session_id: String,
    },
    /// Deletes a persisted Ops Agent session and its messages.
    AgentDeleteSession {
        session_id: String,
    },
    /// Reads a local Markdown memory file (`"global"`, `"server:<profile_id>"`, or `"project:<project_id>"`).
    GetMemory {
        scope: String,
    },
    /// Manually saves edited Markdown memory content (redacted before writing).
    SaveMemoryContent {
        scope: String,
        content: String,
    },
    /// Uses the configured LLM to deduplicate, prune outdated entries, and compact a memory file.
    ConsolidateMemory {
        scope: String,
    },
    /// Lists all saved project experience memory IDs under `memory/projects/`.
    ListMemoryProjects,
    /// Deletes a project experience memory file from `memory/projects/`.
    DeleteMemoryProject {
        project_id: String,
    },
    /// Sets or clears the active project memory injected into Ops Agent prompts.
    SetActiveMemoryProject {
        project_id: Option<String>,
    },
    /// Clears persisted lightweight DB query history.
    ClearQueryHistory,
    /// Creates a custom container group for a server profile (persisted in SQLite).
    CreateContainerGroup {
        profile_id: String,
        group_name: String,
    },
    /// Deletes a custom container group (containers inside revert to auto-grouping).
    DeleteContainerGroup {
        profile_id: String,
        group_name: String,
    },
    /// Manually assigns a container to a group (`None` reverts to auto-grouping).
    AssignContainerGroup {
        profile_id: String,
        container_name: String,
        group_name: Option<String>,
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
    /// Opens an embedded interactive SSH PTY shell channel over the multiplexed russh session.
    OpenTerminal {
        profile_id: String,
        cols: u16,
        rows: u16,
    },
    TerminalInput {
        session_id: String,
        data_b64: String,
    },
    TerminalResize {
        session_id: String,
        cols: u16,
        rows: u16,
    },
    CloseTerminal {
        session_id: String,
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
    DbQuery(DbQueryResult),
    EnvInspection(EnvInspectionReport),
    ContainerLogs {
        container_name: String,
        logs: String,
    },
    TerminalOpened {
        session_id: String,
    },
    MemoryContent {
        scope: String,
        path: String,
        content: String,
    },
    MemoryProjects {
        items: Vec<String>,
    },
    LocalServiceLogs {
        service_id: String,
        lines: Vec<String>,
    },
    CloudCheckpoints {
        profile_id: String,
        items: Vec<CloudCheckpointInfo>,
    },
    CloudCheckpointCreated {
        item: CloudCheckpointInfo,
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
    SyncProgressUpdated(SyncProgress),
    PromptAdded(PendingPrompt),
    PromptResolved {
        prompt_id: String,
    },
    AgentMessageAdded(AgentChatMessage),
    AgentBusyChanged {
        busy: bool,
    },
    AgentUsageUpdated(AgentTokenUsage),
    LocalHostMetricsUpdated(LocalHostMetrics),
    TerminalOutput {
        session_id: String,
        data_b64: String,
    },
    TerminalClosed {
        session_id: String,
        reason: String,
    },
    LocalServiceStatusChanged(LocalServiceRuntimeStatus),
    LocalServiceLogLine {
        service_id: String,
        line: String,
    },
    CloudCheckpointProgressUpdated(CloudCheckpointProgress),
    CloudCheckpointsUpdated {
        profile_id: String,
        items: Vec<CloudCheckpointInfo>,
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
