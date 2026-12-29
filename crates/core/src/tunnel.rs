use std::collections::HashMap;

use dtm_common::models::{PortConflict, TunnelRuntimeStatus, TunnelState};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

struct ActiveTunnel {
    status: TunnelRuntimeStatus,
    cancel: CancellationToken,
}

pub struct TunnelManager {
    active: RwLock<HashMap<(String, String), ActiveTunnel>>,
}

impl TunnelManager {
    pub fn new() -> Self {
        Self {
            active: RwLock::new(HashMap::new()),
        }
    }

    /// Checks whether a local TCP port is already bound by another process.
    pub fn check_port_conflict(&self, port: u16) -> Option<PortConflict> {
        let list = listeners::get_all().ok()?;
        list.into_iter().find_map(|l| {
            if l.socket.port() == port {
                Some(PortConflict {
                    port,
                    pid: l.process.pid,
                    process_name: l.process.name,
                })
            } else {
                None
            }
        })
    }

    pub async fn list_statuses(&self) -> Vec<TunnelRuntimeStatus> {
        let map = self.active.read().await;
        map.values().map(|t| t.status.clone()).collect()
    }

    pub async fn stop_tunnel(&self, profile_id: &str, tunnel_id: &str) {
        let mut map = self.active.write().await;
        if let Some(mut entry) = map.remove(&(profile_id.to_string(), tunnel_id.to_string())) {
            entry.cancel.cancel();
            entry.status.state = TunnelState::Stopped;
        }
    }

    pub async fn stop_all(&self) {
        let mut map = self.active.write().await;
        for (_, entry) in map.drain() {
            entry.cancel.cancel();
        }
    }
}

impl Default for TunnelManager {
    fn default() -> Self {
        Self::new()
    }
}
