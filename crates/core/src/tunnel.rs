use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::Utc;
use dtm_common::config::{ForwardMode, ServerProfile, TunnelRule};
use dtm_common::ipc::IpcEvent;
use dtm_common::models::{PortConflict, TunnelRuntimeStatus, TunnelState};
use tokio::io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::secrets::SecretStore;
use crate::ssh::SshSessionPool;

struct TunnelCounters {
    active_connections: AtomicU32,
    bytes_tx: AtomicU64,
    bytes_rx: AtomicU64,
    tx_rate_bps: AtomicU64,
    rx_rate_bps: AtomicU64,
    reconnect_count: AtomicU32,
    idle_secs: AtomicU64,
    idle_reminded: std::sync::atomic::AtomicBool,
}

impl TunnelCounters {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            active_connections: AtomicU32::new(0),
            bytes_tx: AtomicU64::new(0),
            bytes_rx: AtomicU64::new(0),
            tx_rate_bps: AtomicU64::new(0),
            rx_rate_bps: AtomicU64::new(0),
            reconnect_count: AtomicU32::new(0),
            idle_secs: AtomicU64::new(0),
            idle_reminded: std::sync::atomic::AtomicBool::new(false),
        })
    }
}

struct ActiveTunnel {
    status: Arc<RwLock<TunnelRuntimeStatus>>,
    counters: Arc<TunnelCounters>,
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

    pub async fn start_tunnel(
        &self,
        profile: ServerProfile,
        all_profiles: Vec<ServerProfile>,
        rule: TunnelRule,
        ssh_pool: Arc<SshSessionPool>,
        secrets: Arc<SecretStore>,
        events_tx: broadcast::Sender<IpcEvent>,
    ) -> Result<()> {
        let key = (profile.id.clone(), rule.id.clone());
        if self.active.read().await.contains_key(&key) {
            return Ok(());
        }

        let counters = TunnelCounters::new();
        let initial_status = TunnelRuntimeStatus {
            profile_id: profile.id.clone(),
            tunnel_id: rule.id.clone(),
            state: TunnelState::Connecting,
            active_connections: 0,
            bytes_tx: 0,
            bytes_rx: 0,
            tx_rate_bps: 0,
            rx_rate_bps: 0,
            connected_since: None,
            reconnect_count: 0,
            rtt_ms: None,
            rtt_jitter_ms: None,
            service_healthy: None,
            last_error: None,
        };
        let status = Arc::new(RwLock::new(initial_status.clone()));
        let cancel = CancellationToken::new();

        self.active.write().await.insert(
            key,
            ActiveTunnel {
                status: status.clone(),
                counters: counters.clone(),
                cancel: cancel.clone(),
            },
        );
        let _ = events_tx.send(IpcEvent::TunnelStatusChanged(initial_status));

        // Spawn lightweight 1s throughput rate & two-layer health probe sampler while the tunnel is active.
        spawn_rate_sampler(
            counters.clone(),
            status.clone(),
            rule.clone(),
            events_tx.clone(),
            cancel.clone(),
        );

        match rule.mode {
            ForwardMode::Local | ForwardMode::DynamicSocks5 => {
                let listener = TcpListener::bind((rule.local_host.as_str(), rule.local_port))
                    .await
                    .with_context(|| {
                        format!(
                            "Failed to bind local listener on {}:{}",
                            rule.local_host, rule.local_port
                        )
                    })?;

                tokio::spawn(run_local_or_socks5_loop(
                    listener,
                    profile,
                    all_profiles,
                    rule,
                    ssh_pool,
                    secrets,
                    counters,
                    status,
                    events_tx,
                    cancel,
                ));
            }
            ForwardMode::Remote => {
                tokio::spawn(run_remote_forward_loop(
                    profile,
                    all_profiles,
                    rule,
                    ssh_pool,
                    secrets,
                    counters,
                    status,
                    events_tx,
                    cancel,
                ));
            }
        }

        Ok(())
    }

    pub async fn list_statuses(&self) -> Vec<TunnelRuntimeStatus> {
        let map = self.active.read().await;
        let mut out = Vec::with_capacity(map.len());
        for entry in map.values() {
            let mut st = entry.status.read().await.clone();
            st.active_connections = entry.counters.active_connections.load(Ordering::Relaxed);
            st.bytes_tx = entry.counters.bytes_tx.load(Ordering::Relaxed);
            st.bytes_rx = entry.counters.bytes_rx.load(Ordering::Relaxed);
            st.tx_rate_bps = entry.counters.tx_rate_bps.load(Ordering::Relaxed);
            st.rx_rate_bps = entry.counters.rx_rate_bps.load(Ordering::Relaxed);
            st.reconnect_count = entry.counters.reconnect_count.load(Ordering::Relaxed);
            out.push(st);
        }
        out
    }

    pub async fn stop_tunnel(
        &self,
        profile_id: &str,
        tunnel_id: &str,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) {
        let entry = {
            let mut map = self.active.write().await;
            map.remove(&(profile_id.to_string(), tunnel_id.to_string()))
        };
        if let Some(entry) = entry {
            entry.cancel.cancel();
            let snapshot = {
                let mut st = entry.status.write().await;
                st.state = TunnelState::Stopped;
                st.connected_since = None;
                st.active_connections = 0;
                st.tx_rate_bps = 0;
                st.rx_rate_bps = 0;
                st.clone()
            };
            let _ = events_tx.send(IpcEvent::TunnelStatusChanged(snapshot));
        }
    }

    pub async fn stop_all(&self, events_tx: &broadcast::Sender<IpcEvent>) {
        let entries: Vec<ActiveTunnel> = {
            let mut map = self.active.write().await;
            map.drain().map(|(_, entry)| entry).collect()
        };
        for entry in entries {
            entry.cancel.cancel();
            let snapshot = {
                let mut st = entry.status.write().await;
                st.state = TunnelState::Stopped;
                st.connected_since = None;
                st.active_connections = 0;
                st.tx_rate_bps = 0;
                st.rx_rate_bps = 0;
                st.clone()
            };
            let _ = events_tx.send(IpcEvent::TunnelStatusChanged(snapshot));
        }
    }
}

impl Default for TunnelManager {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn_rate_sampler(
    counters: Arc<TunnelCounters>,
    status: Arc<RwLock<TunnelRuntimeStatus>>,
    rule: TunnelRule,
    events_tx: broadcast::Sender<IpcEvent>,
    cancel: CancellationToken,
) {
    tokio::spawn(async move {
        let mut prev_tx = 0u64;
        let mut prev_rx = 0u64;
        let mut tick_count = 0u64;
        let mut interval = tokio::time::interval(Duration::from_secs(1));

        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    tick_count = tick_count.wrapping_add(1);
                    let cur_tx = counters.bytes_tx.load(Ordering::Relaxed);
                    let cur_rx = counters.bytes_rx.load(Ordering::Relaxed);
                    let tx_rate = cur_tx.saturating_sub(prev_tx);
                    let rx_rate = cur_rx.saturating_sub(prev_rx);
                    prev_tx = cur_tx;
                    prev_rx = cur_rx;

                    counters.tx_rate_bps.store(tx_rate, Ordering::Relaxed);
                    counters.rx_rate_bps.store(rx_rate, Ordering::Relaxed);

                    let active_conns = counters.active_connections.load(Ordering::Relaxed);
                    let is_connected = matches!(status.read().await.state, TunnelState::Connected);

                    if tx_rate > 0 || rx_rate > 0 || active_conns > 0 {
                        counters.idle_secs.store(0, Ordering::Relaxed);
                        counters.idle_reminded.store(false, Ordering::Relaxed);
                    } else if let (Some(cname), Some(mins)) = (&rule.linked_container, rule.idle_remind_mins) {
                        if is_connected {
                            let st_guard = status.read().await;
                            let idle = counters.idle_secs.fetch_add(1, Ordering::Relaxed) + 1;
                            if idle >= (mins as u64) * 60
                                && !counters.idle_reminded.swap(true, Ordering::Relaxed)
                            {
                                let _ = events_tx.send(IpcEvent::IdleContainerReminder {
                                    profile_id: st_guard.profile_id.clone(),
                                    tunnel_id: st_guard.tunnel_id.clone(),
                                    container_name: cname.clone(),
                                    idle_mins: mins,
                                });
                            }
                        }
                    }

                    // Run two-layer application health probe every 15s (and on tick 2 after startup).
                    let mut probe_changed = false;
                    if is_connected
                        && matches!(rule.mode, ForwardMode::Local)
                        && (tick_count == 2 || tick_count % 15 == 0)
                    {
                        if let Some((healthy, rtt_ms)) =
                            crate::db::probe_local_service(rule.service, &rule.local_host, rule.local_port).await
                        {
                            let mut st = status.write().await;
                            if let Some(prev_rtt) = st.rtt_ms {
                                st.rtt_jitter_ms = Some(prev_rtt.abs_diff(rtt_ms));
                            }
                            st.rtt_ms = Some(rtt_ms);
                            if st.service_healthy != Some(healthy) {
                                probe_changed = true;
                            }
                            st.service_healthy = Some(healthy);
                        }
                    }

                    if tx_rate > 0 || rx_rate > 0 || probe_changed {
                        let mut st = status.read().await.clone();
                        st.active_connections = active_conns;
                        st.bytes_tx = cur_tx;
                        st.bytes_rx = cur_rx;
                        st.tx_rate_bps = tx_rate;
                        st.rx_rate_bps = rx_rate;
                        st.reconnect_count = counters.reconnect_count.load(Ordering::Relaxed);
                        let _ = events_tx.send(IpcEvent::TunnelStatusChanged(st));
                    }
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
async fn run_local_or_socks5_loop(
    listener: TcpListener,
    profile: ServerProfile,
    all_profiles: Vec<ServerProfile>,
    rule: TunnelRule,
    ssh_pool: Arc<SshSessionPool>,
    secrets: Arc<SecretStore>,
    counters: Arc<TunnelCounters>,
    status: Arc<RwLock<TunnelRuntimeStatus>>,
    events_tx: broadcast::Sender<IpcEvent>,
    cancel: CancellationToken,
) {
    let mut backoff_secs = 1u64;
    let mut attempt = 0u32;

    loop {
        if cancel.is_cancelled() {
            break;
        }

        let session = match ssh_pool.get_or_connect(&profile, &all_profiles, &secrets).await {
            Ok(s) => {
                backoff_secs = 1;
                if attempt > 0 {
                    counters.reconnect_count.fetch_add(1, Ordering::Relaxed);
                }
                attempt = 0;
                update_state(&status, &counters, &events_tx, TunnelState::Connected, None).await;
                info!(
                    profile_id = %profile.id,
                    tunnel_id = %rule.id,
                    mode = ?rule.mode,
                    local = %format!("{}:{}", rule.local_host, rule.local_port),
                    "Tunnel active"
                );
                s
            }
            Err(err) => {
                attempt = attempt.saturating_add(1);
                let msg = format!("{err:#}");
                warn!(
                    profile_id = %profile.id,
                    tunnel_id = %rule.id,
                    attempt,
                    error = %msg,
                    "SSH session failed; scheduling reconnect"
                );
                update_state(
                    &status,
                    &counters,
                    &events_tx,
                    TunnelState::Reconnecting { attempt },
                    Some(msg),
                )
                .await;

                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                }
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        // Accept local TCP connections while the underlying SSH session remains alive.
        let mut health_tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = health_tick.tick() => {
                    if session.handle.read().await.is_closed() {
                        warn!(profile_id = %profile.id, tunnel_id = %rule.id, "SSH session closed; triggering reconnect");
                        ssh_pool.invalidate(&profile.id).await;
                        break;
                    }
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((local_stream, peer_addr)) => {
                            let handle = session.handle.clone();
                            let rule_clone = rule.clone();
                            let counters_clone = counters.clone();
                            tokio::spawn(async move {
                                counters_clone.active_connections.fetch_add(1, Ordering::Relaxed);
                                let res = match rule_clone.mode {
                                    ForwardMode::Local => {
                                        proxy_local_connection(local_stream, peer_addr.ip().to_string(), peer_addr.port(), handle, &rule_clone, &counters_clone).await
                                    }
                                    ForwardMode::DynamicSocks5 => {
                                        proxy_socks5_connection(local_stream, peer_addr.ip().to_string(), peer_addr.port(), handle, &counters_clone).await
                                    }
                                    ForwardMode::Remote => Ok(()),
                                };
                                counters_clone.active_connections.fetch_sub(1, Ordering::Relaxed);
                                if let Err(err) = res {
                                    debug!(error = %err, "Forwarded connection ended");
                                }
                            });
                        }
                        Err(err) => {
                            warn!(error = %err, "Local TCP accept error");
                        }
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_remote_forward_loop(
    profile: ServerProfile,
    all_profiles: Vec<ServerProfile>,
    rule: TunnelRule,
    ssh_pool: Arc<SshSessionPool>,
    secrets: Arc<SecretStore>,
    counters: Arc<TunnelCounters>,
    status: Arc<RwLock<TunnelRuntimeStatus>>,
    events_tx: broadcast::Sender<IpcEvent>,
    cancel: CancellationToken,
) {
    let mut backoff_secs = 1u64;
    let mut attempt = 0u32;

    loop {
        if cancel.is_cancelled() {
            break;
        }

        let session = match ssh_pool.get_or_connect(&profile, &all_profiles, &secrets).await {
            Ok(s) => s,
            Err(err) => {
                attempt = attempt.saturating_add(1);
                update_state(
                    &status,
                    &counters,
                    &events_tx,
                    TunnelState::Reconnecting { attempt },
                    Some(format!("{err:#}")),
                )
                .await;
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                }
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };

        session
            .remote_forwards
            .write()
            .await
            .insert(rule.remote_port as u32, (rule.local_host.clone(), rule.local_port));

        let bind_res = session
            .handle
            .write()
            .await
            .tcpip_forward(rule.remote_host.clone(), rule.remote_port as u32)
            .await;

        if let Err(err) = bind_res {
            session
                .remote_forwards
                .write()
                .await
                .remove(&(rule.remote_port as u32));
            attempt = attempt.saturating_add(1);
            update_state(
                &status,
                &counters,
                &events_tx,
                TunnelState::Error {
                    message: format!("Remote tcpip_forward failed: {err}"),
                },
                Some(err.to_string()),
            )
            .await;
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
            }
            backoff_secs = (backoff_secs * 2).min(30);
            continue;
        }

        backoff_secs = 1;
        if attempt > 0 {
            counters.reconnect_count.fetch_add(1, Ordering::Relaxed);
        }
        attempt = 0;
        update_state(&status, &counters, &events_tx, TunnelState::Connected, None).await;

        let mut health_tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = session
                        .handle
                        .read()
                        .await
                        .cancel_tcpip_forward(rule.remote_host.clone(), rule.remote_port as u32)
                        .await;
                    session
                        .remote_forwards
                        .write()
                        .await
                        .remove(&(rule.remote_port as u32));
                    return;
                }
                _ = health_tick.tick() => {
                    if session.handle.read().await.is_closed() {
                        ssh_pool.invalidate(&profile.id).await;
                        break;
                    }
                }
            }
        }
    }
}

async fn proxy_local_connection(
    mut local_stream: TcpStream,
    orig_host: String,
    orig_port: u16,
    handle: Arc<RwLock<russh::client::Handle<crate::ssh::DtmSshHandler>>>,
    rule: &TunnelRule,
    counters: &TunnelCounters,
) -> Result<()> {
    let channel = handle
        .read()
        .await
        .channel_open_direct_tcpip(
            rule.remote_host.clone(),
            rule.remote_port as u32,
            orig_host,
            orig_port as u32,
        )
        .await
        .context("Failed to open SSH direct-tcpip channel")?;

    let mut ssh_stream = channel.into_stream();
    let (tx, rx) = copy_bidirectional(&mut local_stream, &mut ssh_stream).await?;
    counters.bytes_tx.fetch_add(tx, Ordering::Relaxed);
    counters.bytes_rx.fetch_add(rx, Ordering::Relaxed);
    Ok(())
}

/// Minimal RFC 1928 SOCKS5 CONNECT handler for `-D` dynamic forwarding.
async fn proxy_socks5_connection(
    mut client: TcpStream,
    orig_host: String,
    orig_port: u16,
    handle: Arc<RwLock<russh::client::Handle<crate::ssh::DtmSshHandler>>>,
    counters: &TunnelCounters,
) -> Result<()> {
    let mut header = [0u8; 2];
    client.read_exact(&mut header).await?;
    if header[0] != 0x05 {
        bail!("Unsupported SOCKS version: {}", header[0]);
    }
    let nmethods = header[1] as usize;
    let mut methods = vec![0u8; nmethods];
    client.read_exact(&mut methods).await?;
    // Respond: SOCKS5, no authentication required (0x00).
    client.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    if req[0] != 0x05 || req[1] != 0x01 {
        // Only CONNECT (0x01) is supported.
        let _ = client
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        bail!("Unsupported SOCKS5 command: {}", req[1]);
    }

    let target_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            client.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            client.read_exact(&mut len).await?;
            let mut domain = vec![0u8; len[0] as usize];
            client.read_exact(&mut domain).await?;
            String::from_utf8(domain).context("Invalid UTF-8 domain in SOCKS5 request")?
        }
        0x04 => {
            let mut ip = [0u8; 16];
            client.read_exact(&mut ip).await?;
            Ipv6Addr::from(ip).to_string()
        }
        atyp => bail!("Unsupported SOCKS5 address type: {atyp}"),
    };

    let mut port_buf = [0u8; 2];
    client.read_exact(&mut port_buf).await?;
    let target_port = u16::from_be_bytes(port_buf);

    let channel = match handle
        .read()
        .await
        .channel_open_direct_tcpip(
            target_host.clone(),
            target_port as u32,
            orig_host,
            orig_port as u32,
        )
        .await
    {
        Ok(ch) => ch,
        Err(err) => {
            let _ = client
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(err.into());
        }
    };

    // Reply success.
    client
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;

    let mut ssh_stream = channel.into_stream();
    let (tx, rx) = copy_bidirectional(&mut client, &mut ssh_stream).await?;
    counters.bytes_tx.fetch_add(tx, Ordering::Relaxed);
    counters.bytes_rx.fetch_add(rx, Ordering::Relaxed);
    Ok(())
}

async fn update_state(
    status: &Arc<RwLock<TunnelRuntimeStatus>>,
    counters: &TunnelCounters,
    events_tx: &broadcast::Sender<IpcEvent>,
    new_state: TunnelState,
    error: Option<String>,
) {
    let snapshot = {
        let mut st = status.write().await;
        if matches!(new_state, TunnelState::Connected) && st.connected_since.is_none() {
            st.connected_since = Some(Utc::now());
        } else if !matches!(new_state, TunnelState::Connected) {
            st.connected_since = None;
        }
        st.state = new_state;
        st.last_error = error;
        st.active_connections = counters.active_connections.load(Ordering::Relaxed);
        st.bytes_tx = counters.bytes_tx.load(Ordering::Relaxed);
        st.bytes_rx = counters.bytes_rx.load(Ordering::Relaxed);
        st.tx_rate_bps = counters.tx_rate_bps.load(Ordering::Relaxed);
        st.rx_rate_bps = counters.rx_rate_bps.load(Ordering::Relaxed);
        st.reconnect_count = counters.reconnect_count.load(Ordering::Relaxed);
        st.clone()
    };
    let _ = events_tx.send(IpcEvent::TunnelStatusChanged(snapshot));
}
