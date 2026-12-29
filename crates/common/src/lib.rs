pub mod config;
pub mod ipc;
pub mod models;
pub mod paths;

#[cfg(feature = "tokio-codec")]
pub mod codec;

pub const APP_NAME: &str = "DevTunnelManager";
pub const IPC_PIPE_NAME: &str = "dev-tunnel-manager";
pub const SINGLE_INSTANCE_ID: &str = "dev-tunnel-manager-daemon-lock";
pub const IPC_PROTOCOL_VERSION: u32 = 1;
