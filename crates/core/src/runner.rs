use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use dtm_common::config::LocalServiceConfig;
use dtm_common::ipc::IpcEvent;
use dtm_common::models::{LocalServiceRuntimeStatus, LocalServiceState};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const MAX_LOG_LINES: usize = 600;

struct ManagedService {
    status: Arc<RwLock<LocalServiceRuntimeStatus>>,
    logs: Arc<RwLock<VecDeque<String>>>,
    cancel: CancellationToken,
    pid: Option<u32>,
}

/// Manages local development processes (API servers, workers, frontend dev servers) inside `dtm-daemon`.
/// Processes stay alive even after the ephemeral GUI closes, and their stdout/stderr are buffered in memory.
pub struct LocalRunnerManager {
    services: RwLock<HashMap<String, ManagedService>>,
}

impl LocalRunnerManager {
    pub fn new() -> Self {
        Self {
            services: RwLock::new(HashMap::new()),
        }
    }

    pub async fn snapshot_statuses(&self) -> Vec<LocalServiceRuntimeStatus> {
        let map = self.services.read().await;
        let mut out = Vec::with_capacity(map.len());
        for svc in map.values() {
            let mut st = svc.status.read().await.clone();
            st.log_count = svc.logs.read().await.len();
            out.push(st);
        }
        out
    }

    pub async fn get_logs(&self, service_id: &str, tail: usize) -> Vec<String> {
        let map = self.services.read().await;
        let Some(svc) = map.get(service_id) else {
            return Vec::new();
        };
        let logs = svc.logs.read().await;
        let take = tail.clamp(1, MAX_LOG_LINES);
        let skip = logs.len().saturating_sub(take);
        logs.iter().skip(skip).cloned().collect()
    }

    pub async fn clear_logs(&self, service_id: &str) {
        let map = self.services.read().await;
        if let Some(svc) = map.get(service_id) {
            svc.logs.write().await.clear();
            let mut st = svc.status.write().await;
            st.log_count = 0;
        }
    }

    pub async fn start_service(
        &self,
        cfg: &LocalServiceConfig,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<()> {
        if cfg.command.trim().is_empty() {
            bail!("服务 '{}' 的启动命令不能为空", cfg.name);
        }
        if !cfg.cwd.trim().is_empty() && !std::path::Path::new(&cfg.cwd).exists() {
            bail!("工作目录不存在: {}", cfg.cwd);
        }

        // If already running, do not spawn a duplicate.
        {
            let map = self.services.read().await;
            if let Some(existing) = map.get(&cfg.id) {
                let st = existing.status.read().await;
                if matches!(
                    st.state,
                    LocalServiceState::Starting | LocalServiceState::Running
                ) {
                    return Ok(());
                }
            }
        }

        let mut cmd = build_shell_command(&cfg.command);
        if !cfg.cwd.trim().is_empty() {
            cmd.current_dir(&cfg.cwd);
        }
        for (k, v) in &cfg.env {
            cmd.env(k, v);
        }
        // Force UTF-8 output and disable ANSI terminal color codes for clean log viewing.
        cmd.env("PYTHONUTF8", "1");
        cmd.env("PYTHONIOENCODING", "utf-8");
        cmd.env("NO_COLOR", "1");
        cmd.env("FORCE_COLOR", "0");
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .with_context(|| format!("启动本地服务 '{}' 失败", cfg.name))?;
        let pid = child.id();

        let initial_state = if cfg.port.is_some() {
            LocalServiceState::Starting
        } else {
            LocalServiceState::Running
        };
        let initial_status = LocalServiceRuntimeStatus {
            id: cfg.id.clone(),
            state: initial_state,
            pid,
            port_ready: cfg.port.map(|_| false),
            started_at: Some(Utc::now()),
            last_error: None,
            log_count: 0,
        };

        let status = Arc::new(RwLock::new(initial_status.clone()));
        let logs = {
            let map = self.services.read().await;
            if let Some(prev) = map.get(&cfg.id) {
                prev.logs.clone()
            } else {
                Arc::new(RwLock::new(VecDeque::with_capacity(MAX_LOG_LINES)))
            }
        };
        {
            let mut l = logs.write().await;
            push_log_line(
                &mut l,
                format!(
                    "[DTM] 启动 '{}' (PID: {}) => {}",
                    cfg.name,
                    pid.map(|p| p.to_string()).unwrap_or_else(|| "?".into()),
                    cfg.command
                ),
            );
        }

        let cancel = CancellationToken::new();
        {
            let mut map = self.services.write().await;
            if let Some(old) = map.insert(
                cfg.id.clone(),
                ManagedService {
                    status: status.clone(),
                    logs: logs.clone(),
                    cancel: cancel.clone(),
                    pid,
                },
            ) {
                old.cancel.cancel();
            }
        }

        let _ = events_tx.send(IpcEvent::LocalServiceStatusChanged(initial_status));
        info!(service_id = %cfg.id, pid = ?pid, "Local service started");

        // Pipe stdout & stderr concurrently.
        if let Some(stdout) = child.stdout.take() {
            spawn_log_reader(
                cfg.id.clone(),
                BufReader::new(stdout),
                logs.clone(),
                events_tx.clone(),
            );
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_reader(
                cfg.id.clone(),
                BufReader::new(stderr),
                logs.clone(),
                events_tx.clone(),
            );
        }

        // Optional lightweight TCP port readiness probe.
        if let Some(port) = cfg.port {
            let probe_status = status.clone();
            let probe_cancel = cancel.clone();
            let probe_tx = events_tx.clone();
            tokio::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(2));
                loop {
                    tokio::select! {
                        _ = probe_cancel.cancelled() => break,
                        _ = interval.tick() => {
                            let ready = tokio::time::timeout(
                                Duration::from_millis(400),
                                TcpStream::connect(("127.0.0.1", port)),
                            )
                            .await
                            .map(|r| r.is_ok())
                            .unwrap_or(false);

                            let mut changed = None;
                            {
                                let mut st = probe_status.write().await;
                                if matches!(st.state, LocalServiceState::Stopped | LocalServiceState::Exited { .. } | LocalServiceState::Error { .. }) {
                                    break;
                                }
                                let prev_ready = st.port_ready;
                                st.port_ready = Some(ready);
                                if ready && matches!(st.state, LocalServiceState::Starting) {
                                    st.state = LocalServiceState::Running;
                                    changed = Some(st.clone());
                                } else if prev_ready != Some(ready) {
                                    changed = Some(st.clone());
                                }
                            }
                            if let Some(snap) = changed {
                                let _ = probe_tx.send(IpcEvent::LocalServiceStatusChanged(snap));
                            }
                        }
                    }
                }
            });
        }

        // Process lifecycle monitor task.
        let mon_id = cfg.id.clone();
        let mon_status = status.clone();
        let mon_logs = logs.clone();
        let mon_cancel = cancel.clone();
        let mon_tx = events_tx.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = mon_cancel.cancelled() => {
                    if let Some(p) = pid {
                        terminate_process_tree(p).await;
                    }
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
                res = child.wait() => {
                    mon_cancel.cancel();
                    let snapshot = {
                        let mut st = mon_status.write().await;
                        // If already explicitly marked stopped, keep Stopped.
                        if !matches!(st.state, LocalServiceState::Stopped) {
                            match res {
                                Ok(exit) => {
                                    let code = exit.code();
                                    st.state = LocalServiceState::Exited { code };
                                    st.port_ready = st.port_ready.map(|_| false);
                                    st.pid = None;
                                    let msg = format!("[DTM] 进程已退出 (code: {:?})", code);
                                    let mut l = mon_logs.write().await;
                                    push_log_line(&mut l, msg.clone());
                                    st.log_count = l.len();
                                    let _ = mon_tx.send(IpcEvent::LocalServiceLogLine {
                                        service_id: mon_id.clone(),
                                        line: msg,
                                    });
                                }
                                Err(e) => {
                                    st.state = LocalServiceState::Error { message: e.to_string() };
                                    st.last_error = Some(e.to_string());
                                    st.port_ready = st.port_ready.map(|_| false);
                                    st.pid = None;
                                }
                            }
                        }
                        st.clone()
                    };
                    let _ = mon_tx.send(IpcEvent::LocalServiceStatusChanged(snapshot));
                }
            }
        });

        Ok(())
    }

    pub async fn stop_service(
        &self,
        service_id: &str,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<()> {
        let (cancel, pid, status, logs) = {
            let map = self.services.read().await;
            let Some(svc) = map.get(service_id) else {
                return Ok(());
            };
            (
                svc.cancel.clone(),
                svc.pid,
                svc.status.clone(),
                svc.logs.clone(),
            )
        };

        // Mark stopped before cancelling so the wait task preserves `Stopped` instead of `Exited`.
        let snapshot = {
            let mut st = status.write().await;
            st.state = LocalServiceState::Stopped;
            st.pid = None;
            st.port_ready = st.port_ready.map(|_| false);
            st.started_at = None;
            let mut l = logs.write().await;
            push_log_line(&mut l, "[DTM] 已手动停止服务".to_string());
            st.log_count = l.len();
            st.clone()
        };

        cancel.cancel();
        if let Some(p) = pid {
            terminate_process_tree(p).await;
        }
        let _ = events_tx.send(IpcEvent::LocalServiceLogLine {
            service_id: service_id.to_string(),
            line: "[DTM] 已手动停止服务".to_string(),
        });
        let _ = events_tx.send(IpcEvent::LocalServiceStatusChanged(snapshot));
        info!(service_id = %service_id, "Local service stopped");
        Ok(())
    }

    pub async fn restart_service(
        &self,
        cfg: &LocalServiceConfig,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<()> {
        self.stop_service(&cfg.id, events_tx).await?;
        tokio::time::sleep(Duration::from_millis(350)).await;
        self.start_service(cfg, events_tx).await
    }

    pub async fn stop_all(&self, events_tx: &broadcast::Sender<IpcEvent>) {
        let ids: Vec<String> = self.services.read().await.keys().cloned().collect();
        for id in ids {
            if let Err(e) = self.stop_service(&id, events_tx).await {
                warn!(service_id = %id, error = %e, "Failed stopping local service");
            }
        }
    }

    pub async fn remove_service(
        &self,
        service_id: &str,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) {
        let _ = self.stop_service(service_id, events_tx).await;
        self.services.write().await.remove(service_id);
    }
}

impl Default for LocalRunnerManager {
    fn default() -> Self {
        Self::new()
    }
}

fn push_log_line(buf: &mut VecDeque<String>, line: String) {
    if buf.len() >= MAX_LOG_LINES {
        buf.pop_front();
    }
    buf.push_back(line);
}

fn spawn_log_reader<R>(
    service_id: String,
    reader: BufReader<R>,
    logs: Arc<RwLock<VecDeque<String>>>,
    events_tx: broadcast::Sender<IpcEvent>,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = strip_ansi_codes(line.trim_end_matches('\r'));
            {
                let mut l = logs.write().await;
                push_log_line(&mut l, trimmed.clone());
            }
            let _ = events_tx.send(IpcEvent::LocalServiceLogLine {
                service_id: service_id.clone(),
                line: trimmed,
            });
        }
    });
}

fn build_shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        cmd
    }
}

async fn terminate_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::null());
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = tokio::time::timeout(Duration::from_secs(5), cmd.status()).await;
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("kill");
        cmd.args(["-TERM", &pid.to_string()]);
        let _ = tokio::time::timeout(Duration::from_secs(3), cmd.status()).await;
    }
}

/// Strips ANSI terminal escape sequences (CSI / OSC) so CLI logs render cleanly in plain text.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence: parameter bytes 0x30..=0x3F, intermediate 0x20..=0x2F, final 0x40..=0x7E
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence terminated by BEL (\x07) or ST (\x1b\\)
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' {
                            break;
                        }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn validate_local_service(cfg: &LocalServiceConfig) -> Result<()> {
    if cfg.id.trim().is_empty() {
        return Err(anyhow!("服务 ID 不能为空"));
    }
    if cfg.name.trim().is_empty() {
        return Err(anyhow!("服务名称不能为空"));
    }
    if cfg.command.trim().is_empty() {
        return Err(anyhow!("启动命令不能为空"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn start_captures_logs_and_stops_cleanly() {
        let mgr = LocalRunnerManager::new();
        let (tx, _rx) = broadcast::channel(32);
        let cfg = LocalServiceConfig {
            id: "echo-test".to_string(),
            name: "Echo Test".to_string(),
            group: "Test".to_string(),
            command: "echo hello-dtm-runner".to_string(),
            cwd: std::env::temp_dir().display().to_string(),
            port: None,
            env: BTreeMap::new(),
        };

        mgr.start_service(&cfg, &tx).await.expect("start service");
        tokio::time::sleep(Duration::from_millis(400)).await;
        let logs = mgr.get_logs("echo-test", 20).await;
        assert!(
            logs.iter().any(|l| l.contains("hello-dtm-runner")),
            "expected echoed line in logs: {logs:?}"
        );

        mgr.stop_service("echo-test", &tx)
            .await
            .expect("stop service");
        let statuses = mgr.snapshot_statuses().await;
        let st = statuses.iter().find(|s| s.id == "echo-test").unwrap();
        assert_eq!(st.state, LocalServiceState::Stopped);
    }

    #[test]
    fn strip_ansi_removes_vite_color_codes() {
        let raw = "\x1b[32m\x1b[1mROLLDOWN-VITE\x1b[22m v7.1.14\x1b[39m  \x1b[2mready in \x1b[0m\x1b[1m29844\x1b[22m ms";
        assert_eq!(strip_ansi_codes(raw), "ROLLDOWN-VITE v7.1.14  ready in 29844 ms");
    }
}
