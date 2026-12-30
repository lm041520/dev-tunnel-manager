use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chrono::Utc;
use dtm_common::config::{AlertConfig, ForwardMode, ServerProfile};
use dtm_common::ipc::{DockerOp, IpcEvent};
use dtm_common::models::{
    ContainerInfo, DockerDiskUsage, MetricsTrendPoint, PreflightCheckItem, PreflightReport,
    ServerMetrics,
};
use tokio::sync::{broadcast, RwLock};
use tracing::warn;

use crate::secrets::SecretStore;
use crate::ssh::SshSessionPool;
use crate::tunnel::TunnelManager;

#[derive(Debug, Clone, Copy, Default)]
struct CpuSample {
    total: u64,
    idle: u64,
}

struct ProfileMonitorState {
    prev_cpu: Option<CpuSample>,
    trend: VecDeque<MetricsTrendPoint>,
    last_mem_alert: Option<Instant>,
    last_oom_alert: HashMap<String, Instant>,
    latest_metrics: ServerMetrics,
    latest_containers: Vec<ContainerInfo>,
}

impl ProfileMonitorState {
    fn new(profile_id: String, capacity: usize) -> Self {
        Self {
            prev_cpu: None,
            trend: VecDeque::with_capacity(capacity),
            last_mem_alert: None,
            last_oom_alert: HashMap::new(),
            latest_metrics: ServerMetrics {
                profile_id,
                ..Default::default()
            },
            latest_containers: Vec::new(),
        }
    }
}

/// Remote server resource collector, Docker controller, and Preflight Doctor.
pub struct MonitorService {
    states: RwLock<HashMap<String, ProfileMonitorState>>,
}

impl MonitorService {
    pub fn new() -> Self {
        Self {
            states: RwLock::new(HashMap::new()),
        }
    }

    pub async fn snapshot_metrics(&self) -> Vec<ServerMetrics> {
        self.states
            .read()
            .await
            .values()
            .map(|s| s.latest_metrics.clone())
            .collect()
    }

    pub async fn snapshot_containers(&self) -> Vec<ContainerInfo> {
        self.states
            .read()
            .await
            .values()
            .flat_map(|s| s.latest_containers.clone())
            .collect()
    }

    pub async fn snapshot_containers_for(&self, profile_id: &str) -> Vec<ContainerInfo> {
        self.states
            .read()
            .await
            .get(profile_id)
            .map(|s| s.latest_containers.clone())
            .unwrap_or_default()
    }

    /// Collects CPU, memory, swap, and root disk usage in a single lightweight SSH exec call.
    pub async fn collect_server_metrics(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        alerts: &AlertConfig,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<ServerMetrics> {
        const CMD: &str = concat!(
            "awk '/^cpu /{print \"CPU:\" $2,$3,$4,$5,$6,$7,$8}' /proc/stat; ",
            "awk '/^(MemTotal|MemAvailable|SwapTotal|SwapFree):/{print $1,$2}' /proc/meminfo; ",
            "df -B1 / | awk 'NR==2{print \"DISK:\" $2,$3}'"
        );

        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, CMD)
            .await?;

        let parsed = parse_host_metrics(&out.stdout);
        let mut states = self.states.write().await;
        let capacity = alerts.sparkline_history_points.max(10);
        let st = states
            .entry(profile.id.clone())
            .or_insert_with(|| ProfileMonitorState::new(profile.id.clone(), capacity));

        let cpu_percent = match (st.prev_cpu, parsed.cpu) {
            (Some(prev), Some(curr)) => {
                let d_total = curr.total.saturating_sub(prev.total);
                let d_idle = curr.idle.saturating_sub(prev.idle);
                if d_total == 0 {
                    0.0
                } else {
                    (((d_total.saturating_sub(d_idle)) as f32 / d_total as f32) * 100.0)
                        .clamp(0.0, 100.0)
                }
            }
            _ => 0.0,
        };
        st.prev_cpu = parsed.cpu;

        let mem_total_mb = parsed.mem_total_kb / 1024;
        let mem_avail_mb = parsed.mem_available_kb / 1024;
        let mem_used_mb = mem_total_mb.saturating_sub(mem_avail_mb);

        let swap_total_mb = parsed.swap_total_kb / 1024;
        let swap_free_mb = parsed.swap_free_kb / 1024;
        let swap_used_mb = swap_total_mb.saturating_sub(swap_free_mb);

        let mem_percent = if mem_total_mb > 0 {
            (mem_used_mb as f32 / mem_total_mb as f32) * 100.0
        } else {
            0.0
        };
        let swap_percent = if swap_total_mb > 0 {
            (swap_used_mb as f32 / swap_total_mb as f32) * 100.0
        } else {
            0.0
        };

        if st.trend.len() >= capacity {
            st.trend.pop_front();
        }
        st.trend.push_back(MetricsTrendPoint {
            cpu_percent,
            mem_percent,
            swap_percent,
        });

        let metrics = ServerMetrics {
            profile_id: profile.id.clone(),
            cpu_percent,
            mem_used_mb,
            mem_total_mb,
            swap_used_mb,
            swap_total_mb,
            disk_used_gb: parsed.disk_used_bytes as f32 / (1024.0 * 1024.0 * 1024.0),
            disk_total_gb: parsed.disk_total_bytes as f32 / (1024.0 * 1024.0 * 1024.0),
            trend: st.trend.iter().copied().collect(),
            sampled_at: Some(Utc::now()),
        };

        // Memory threshold alert with cooldown.
        if mem_percent >= alerts.memory_warn_percent {
            let cooldown = Duration::from_secs(alerts.cooldown_secs);
            let should_alert = st
                .last_mem_alert
                .map(|last| last.elapsed() >= cooldown)
                .unwrap_or(true);
            if should_alert {
                st.last_mem_alert = Some(Instant::now());
                let _ = events_tx.send(IpcEvent::Alert {
                    title: format!("High Memory Usage on {}", profile.name),
                    body: format!(
                        "Memory reached {:.1}% ({} MB / {} MB)",
                        mem_percent, mem_used_mb, mem_total_mb
                    ),
                });
            }
        }

        st.latest_metrics = metrics.clone();
        let _ = events_tx.send(IpcEvent::MetricsUpdated(metrics.clone()));
        Ok(metrics)
    }

    /// Lists remote Docker containers, optionally fetching per-container CPU/memory stats
    /// on demand (only when the GUI Monitor view is visible).
    pub async fn collect_containers(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        include_stats: bool,
        alerts: &AlertConfig,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<Vec<ContainerInfo>> {
        const PS_CMD: &str =
            "docker ps -a --format '{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.State}}\t{{.Ports}}'";
        let ps_out = ssh_pool
            .exec_command(profile, all_profiles, secrets, PS_CMD)
            .await?;

        let mut containers = parse_docker_ps(&ps_out.stdout);
        for c in &mut containers {
            c.profile_id = profile.id.clone();
        }

        if !containers.is_empty() {
            // Fetch OOMKilled, restart policy, memory limit, and Compose project label in one inspect call.
            const INSPECT_CMD: &str = "docker inspect --format '{{.Name}}\t{{.State.OOMKilled}}\t{{.HostConfig.RestartPolicy.Name}}\t{{.HostConfig.Memory}}\t{{index .Config.Labels \"com.docker.compose.project\"}}' $(docker ps -aq) 2>/dev/null";
            if let Ok(inspect_out) = ssh_pool
                .exec_command(profile, all_profiles, secrets, INSPECT_CMD)
                .await
            {
                apply_docker_inspect(&mut containers, &inspect_out.stdout);
            }
        }

        if include_stats && containers.iter().any(|c| c.state == "running") {
            const STATS_CMD: &str =
                "docker stats --no-stream --format '{{.Name}}\t{{.CPUPerc}}\t{{.MemUsage}}'";
            if let Ok(stats_out) = ssh_pool
                .exec_command(profile, all_profiles, secrets, STATS_CMD)
                .await
            {
                apply_docker_stats(&mut containers, &stats_out.stdout);
            }
        }

        let mut states = self.states.write().await;
        let st = states
            .entry(profile.id.clone())
            .or_insert_with(|| ProfileMonitorState::new(profile.id.clone(), 120));

        // Only emit OOM alert on a *new* OOMKill transition (never spam for stale already-stopped containers).
        let is_initial_poll = st.latest_containers.is_empty();
        if !is_initial_poll {
            let cooldown = Duration::from_secs(alerts.cooldown_secs);
            for c in &containers {
                if !c.oom_killed {
                    st.last_oom_alert.remove(&c.name);
                    continue;
                }
                let was_already_oom = st
                    .latest_containers
                    .iter()
                    .find(|prev| prev.name == c.name)
                    .map(|prev| prev.oom_killed && prev.state != "running")
                    .unwrap_or(false);
                if was_already_oom {
                    continue;
                }
                let should_alert = st
                    .last_oom_alert
                    .get(&c.name)
                    .map(|last| last.elapsed() >= cooldown)
                    .unwrap_or(true);
                if should_alert {
                    st.last_oom_alert.insert(c.name.clone(), Instant::now());
                    let _ = events_tx.send(IpcEvent::Alert {
                        title: format!("Container OOMKilled on {}", profile.name),
                        body: format!("Container '{}' was killed due to out-of-memory", c.name),
                    });
                }
            }
        }

        st.latest_containers = containers.clone();
        let _ = events_tx.send(IpcEvent::ContainersUpdated {
            profile_id: profile.id.clone(),
            containers: containers.clone(),
        });
        Ok(containers)
    }

    pub async fn docker_action(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        container_name: &str,
        op: DockerOp,
    ) -> Result<String> {
        validate_container_name(container_name)?;
        let subcmd = match op {
            DockerOp::Start => "start",
            DockerOp::Stop => "stop",
            DockerOp::Restart => "restart",
        };
        let cmd = format!("docker {subcmd} {container_name}");
        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, &cmd)
            .await?;
        if out.exit_code.unwrap_or(0) != 0 {
            bail!(
                "docker {subcmd} {container_name} failed: {}",
                out.stderr.trim()
            );
        }
        Ok(out.stdout.trim().to_string())
    }

    pub async fn container_logs(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        container_name: &str,
        tail: u32,
    ) -> Result<String> {
        validate_container_name(container_name)?;
        let safe_tail = tail.clamp(1, 500);
        let cmd = format!("docker logs --tail {safe_tail} {container_name} 2>&1");
        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, &cmd)
            .await?;
        Ok(out.stdout)
    }

    /// On-demand `docker system df` query (never polled automatically).
    pub async fn query_docker_disk_usage(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
    ) -> Result<DockerDiskUsage> {
        const CMD: &str = "docker system df --format '{{.Type}}\t{{.Size}}\t{{.Reclaimable}}'";
        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, CMD)
            .await?;
        Ok(parse_docker_df(&profile.id, &out.stdout))
    }

    /// Safely prunes dangling images and build cache; strictly never touches volumes.
    pub async fn prune_docker_safe(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
    ) -> Result<String> {
        const CMD: &str = "docker image prune -f && docker builder prune -f";
        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, CMD)
            .await?;
        if out.exit_code.unwrap_or(0) != 0 {
            bail!("Docker safe prune failed: {}", out.stderr.trim());
        }
        Ok(out.stdout)
    }

    /// Runs the 5-step Preflight Doctor check for a server profile.
    pub async fn run_preflight(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        tunnels: &TunnelManager,
        secrets: &SecretStore,
        alerts: &AlertConfig,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> PreflightReport {
        let mut items = Vec::new();

        // 1. SSH connectivity
        let ssh_res = ssh_pool
            .test_connection(profile, all_profiles, secrets)
            .await;
        items.push(PreflightCheckItem {
            step: "SSH 连通性".to_string(),
            ok: ssh_res.ok,
            detail: ssh_res.message.clone(),
            fix_hint: if ssh_res.ok {
                None
            } else {
                Some("检查网络、服务器防火墙 22 端口或 SSH 认证配置".to_string())
            },
        });

        // 2. Local port conflicts for configured Local/SOCKS5 tunnels
        let mut conflicts = Vec::new();
        for rule in &profile.tunnels {
            if matches!(rule.mode, ForwardMode::Local | ForwardMode::DynamicSocks5) {
                if let Some(c) = tunnels.check_port_conflict(rule.local_port) {
                    conflicts.push(format!(
                        "{}({}) 被 {} (PID {}) 占用",
                        rule.name, c.port, c.process_name, c.pid
                    ));
                }
            }
        }
        items.push(PreflightCheckItem {
            step: "本地端口冲突".to_string(),
            ok: conflicts.is_empty(),
            detail: if conflicts.is_empty() {
                "所有已配置本地端口均可用".to_string()
            } else {
                conflicts.join("; ")
            },
            fix_hint: if conflicts.is_empty() {
                None
            } else {
                Some("停止占用端口的本地进程（如本地 Docker 容器）或调整转发端口".to_string())
            },
        });

        // 3. Remote linked Docker containers
        if ssh_res.ok {
            match self
                .collect_containers(
                    profile,
                    all_profiles,
                    ssh_pool,
                    secrets,
                    false,
                    alerts,
                    events_tx,
                )
                .await
            {
                Ok(containers) => {
                    let mut stopped_linked = Vec::new();
                    for rule in &profile.tunnels {
                        if let Some(cname) = &rule.linked_container {
                            let found = containers.iter().find(|c| &c.name == cname);
                            match found {
                                Some(c) if c.state == "running" && !c.oom_killed => {}
                                Some(c) => {
                                    stopped_linked.push(format!("{cname} ({})", c.state));
                                }
                                None => {
                                    stopped_linked.push(format!("{cname} (未找到)"));
                                }
                            }
                        }
                    }
                    items.push(PreflightCheckItem {
                        step: "远端关联容器".to_string(),
                        ok: stopped_linked.is_empty(),
                        detail: if stopped_linked.is_empty() {
                            format!("已检测到 {} 个远端容器，关联服务状态正常", containers.len())
                        } else {
                            format!("以下关联容器未运行: {}", stopped_linked.join(", "))
                        },
                        fix_hint: if stopped_linked.is_empty() {
                            None
                        } else {
                            Some("在容器面板一键启动对应容器，或开启隧道按需唤醒".to_string())
                        },
                    });
                }
                Err(err) => {
                    warn!(error = %err, "Preflight container check failed");
                    items.push(PreflightCheckItem {
                        step: "远端关联容器".to_string(),
                        ok: false,
                        detail: format!("获取 Docker 容器失败: {err:#}"),
                        fix_hint: Some("确认远端用户已加入 docker 用户组".to_string()),
                    });
                }
            }
        }

        // 4. Local .env file verification (if configured)
        if let Some(env_path) = &profile.env_file_path {
            let exists = Path::new(env_path).exists();
            items.push(PreflightCheckItem {
                step: "本地 .env 校验".to_string(),
                ok: exists,
                detail: if exists {
                    format!("已找到 {env_path}")
                } else {
                    format!("未找到文件: {env_path}")
                },
                fix_hint: if exists {
                    None
                } else {
                    Some("在 Profile 设置中修正本地项目 .env 路径".to_string())
                },
            });
        }

        let all_passed = items.iter().all(|i| i.ok);
        PreflightReport {
            profile_id: profile.id.clone(),
            all_passed,
            items,
            checked_at: Utc::now(),
        }
    }
}

impl Default for MonitorService {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_container_name(name: &str) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        bail!("Invalid Docker container name: '{name}'");
    }
    Ok(())
}

#[derive(Default)]
struct RawHostMetrics {
    cpu: Option<CpuSample>,
    mem_total_kb: u64,
    mem_available_kb: u64,
    swap_total_kb: u64,
    swap_free_kb: u64,
    disk_total_bytes: u64,
    disk_used_bytes: u64,
}

fn parse_host_metrics(stdout: &str) -> RawHostMetrics {
    let mut out = RawHostMetrics::default();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("CPU:") {
            let nums: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|s| s.parse::<u64>().ok())
                .collect();
            if nums.len() >= 4 {
                let total: u64 = nums.iter().sum();
                let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
                out.cpu = Some(CpuSample { total, idle });
            }
        } else if let Some(rest) = trimmed.strip_prefix("DISK:") {
            let mut parts = rest.split_whitespace();
            if let (Some(total), Some(used)) = (parts.next(), parts.next()) {
                out.disk_total_bytes = total.parse().unwrap_or(0);
                out.disk_used_bytes = used.parse().unwrap_or(0);
            }
        } else {
            let mut parts = trimmed.split_whitespace();
            if let (Some(key), Some(val)) = (parts.next(), parts.next()) {
                let kb = val.parse::<u64>().unwrap_or(0);
                match key {
                    "MemTotal:" => out.mem_total_kb = kb,
                    "MemAvailable:" => out.mem_available_kb = kb,
                    "SwapTotal:" => out.swap_total_kb = kb,
                    "SwapFree:" => out.swap_free_kb = kb,
                    _ => {}
                }
            }
        }
    }
    out
}

fn parse_docker_ps(stdout: &str) -> Vec<ContainerInfo> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let parts: Vec<&str> = trimmed.split('\t').collect();
            if parts.len() < 5 {
                return None;
            }
            let ports_summary = parts
                .get(5)
                .map(|p| {
                    p.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            Some(ContainerInfo {
                profile_id: String::new(),
                id: parts[0].to_string(),
                name: parts[1].to_string(),
                image: parts[2].to_string(),
                status: parts[3].to_string(),
                state: parts[4].to_string(),
                oom_killed: false,
                cpu_percent: None,
                mem_used_mb: None,
                mem_limit_mb: None,
                restart_policy: None,
                mounts_summary: Vec::new(),
                ports_summary,
                project: infer_project_from_name(parts[1]),
            })
        })
        .collect()
}

fn infer_project_from_name(name: &str) -> Option<String> {
    if let Some((prefix, _rest)) = name.split_once('-') {
        if !prefix.is_empty() {
            return Some(prefix.to_string());
        }
    }
    if let Some((prefix, _rest)) = name.split_once('_') {
        if !prefix.is_empty() {
            return Some(prefix.to_string());
        }
    }
    None
}

fn apply_docker_inspect(containers: &mut [ContainerInfo], stdout: &str) {
    for line in stdout.lines() {
        let parts: Vec<&str> = line.trim().split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        let name = parts[0].trim_start_matches('/');
        if let Some(c) = containers.iter_mut().find(|c| c.name == name) {
            c.oom_killed = parts[1].eq_ignore_ascii_case("true");
            if !parts[2].is_empty() && parts[2] != "no" {
                c.restart_policy = Some(parts[2].to_string());
            }
            if let Ok(mem_bytes) = parts[3].parse::<u64>() {
                if mem_bytes > 0 {
                    c.mem_limit_mb = Some(mem_bytes / (1024 * 1024));
                }
            }
            if let Some(label_proj) = parts.get(4) {
                let trimmed = label_proj.trim();
                if !trimmed.is_empty() && trimmed != "<no value>" {
                    c.project = Some(trimmed.to_string());
                }
            }
        }
    }
}

fn apply_docker_stats(containers: &mut [ContainerInfo], stdout: &str) {
    for line in stdout.lines() {
        let parts: Vec<&str> = line.trim().split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0];
        if let Some(c) = containers.iter_mut().find(|c| c.name == name) {
            c.cpu_percent = parts[1].trim_end_matches('%').parse::<f32>().ok();
            let mut mem_parts = parts[2].split('/');
            if let Some(used_str) = mem_parts.next() {
                c.mem_used_mb = parse_docker_size_mb(used_str.trim());
            }
            if let Some(limit_str) = mem_parts.next() {
                if c.mem_limit_mb.is_none() {
                    c.mem_limit_mb = parse_docker_size_mb(limit_str.trim());
                }
            }
        }
    }
}

fn parse_docker_size_mb(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(num) = s.strip_suffix("GiB").or_else(|| s.strip_suffix("GB")) {
        return num.trim().parse::<f64>().ok().map(|v| (v * 1024.0) as u64);
    }
    if let Some(num) = s.strip_suffix("MiB").or_else(|| s.strip_suffix("MB")) {
        return num.trim().parse::<f64>().ok().map(|v| v as u64);
    }
    if let Some(num) = s.strip_suffix("KiB").or_else(|| s.strip_suffix("kB")) {
        return num.trim().parse::<f64>().ok().map(|v| (v / 1024.0) as u64);
    }
    None
}

fn parse_docker_df(profile_id: &str, stdout: &str) -> DockerDiskUsage {
    let mut usage = DockerDiskUsage {
        profile_id: profile_id.to_string(),
        ..Default::default()
    };
    for line in stdout.lines() {
        let parts: Vec<&str> = line.trim().split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        match parts[0] {
            "Images" => {
                usage.images_size = parts[1].to_string();
                usage.images_reclaimable = parts[2].to_string();
            }
            "Containers" => {
                usage.containers_size = parts[1].to_string();
            }
            "Build Cache" => {
                usage.build_cache_size = parts[1].to_string();
                usage.build_cache_reclaimable = parts[2].to_string();
            }
            _ => {}
        }
    }
    usage
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ssh::HostKeyConfirmFn;
    use dtm_common::config::AuthMethod;

    #[test]
    fn parse_host_metrics_sample() {
        let sample = "\
CPU:100 10 50 840 0 0 0
MemTotal: 4096000
MemAvailable: 2048000
SwapTotal: 4096000
SwapFree: 3072000
DISK:74088185856 25769803776
";
        let m = parse_host_metrics(sample);
        assert_eq!(m.mem_total_kb, 4096000);
        assert_eq!(m.mem_available_kb, 2048000);
        assert_eq!(m.swap_total_kb, 4096000);
        assert_eq!(m.swap_free_kb, 3072000);
        assert!(m.cpu.is_some());
        assert_eq!(m.disk_used_bytes, 25769803776);
    }

    #[test]
    fn parse_docker_df_sample() {
        let sample = "\
Images\t6.127GB\t5.237GB (85%)
Containers\t260.3MB\t260.3MB (100%)
Local Volumes\t698.4MB\t0B (0%)
Build Cache\t2.577GB\t2.577GB
";
        let df = parse_docker_df("dev", sample);
        assert_eq!(df.images_size, "6.127GB");
        assert_eq!(df.images_reclaimable, "5.237GB (85%)");
        assert_eq!(df.build_cache_size, "2.577GB");
    }

    #[test]
    fn reject_shell_injection_in_container_name() {
        assert!(validate_container_name("app-postgres").is_ok());
        assert!(validate_container_name("pg; rm -rf /").is_err());
        assert!(validate_container_name("").is_err());
    }

    #[tokio::test]
    #[ignore = "requires live SSH target via DTM_TEST_* env vars"]
    async fn live_monitor_and_docker_smoke_test() {
        let host = std::env::var("DTM_TEST_HOST").expect("DTM_TEST_HOST not set");
        let user = std::env::var("DTM_TEST_USER").expect("DTM_TEST_USER not set");
        let key_path = std::env::var("DTM_TEST_KEY").expect("DTM_TEST_KEY not set");

        let kh_path = std::env::temp_dir().join("dtm_live_monitor_known_hosts");
        let _ = std::fs::remove_file(&kh_path);

        let confirm: HostKeyConfirmFn = Arc::new(|_| Box::pin(async { true }));
        let ssh_pool = SshSessionPool::new(kh_path.clone(), confirm);
        let monitor = MonitorService::new();
        let tunnels = TunnelManager::new();
        let secrets = SecretStore::new();
        let alerts = AlertConfig::default();
        let (ev_tx, _) = broadcast::channel(32);

        let profile = ServerProfile {
            id: "live-mon".to_string(),
            name: "Live Monitor".to_string(),
            host,
            ssh_port: 22,
            username: user,
            auth: AuthMethod::PrivateKey {
                path: key_path,
                passphrase_secret_ref: None,
            },
            jump_host_profile_id: None,
            tunnels: Vec::new(),
            env_file_path: None,
            env_cloud_overrides: HashMap::new(),
            env_local_overrides: HashMap::new(),
            db: Default::default(),
            sync: Default::default(),
            presets: Vec::new(),
        };

        let metrics = monitor
            .collect_server_metrics(&profile, std::slice::from_ref(&profile), &ssh_pool, &secrets, &alerts, &ev_tx)
            .await
            .expect("collect_server_metrics failed");
        println!(
            "Metrics: MEM {}/{} MB ({:.1}%), DISK {:.1}/{:.1} GB",
            metrics.mem_used_mb,
            metrics.mem_total_mb,
            metrics.mem_usage_percent(),
            metrics.disk_used_gb,
            metrics.disk_total_gb
        );
        assert!(metrics.mem_total_mb > 1000);

        let containers = monitor
            .collect_containers(&profile, std::slice::from_ref(&profile), &ssh_pool, &secrets, false, &alerts, &ev_tx)
            .await
            .expect("collect_containers failed");
        println!("Containers found: {}", containers.len());
        assert!(!containers.is_empty());

        let df = monitor
            .query_docker_disk_usage(&profile, std::slice::from_ref(&profile), &ssh_pool, &secrets)
            .await
            .expect("query_docker_disk_usage failed");
        println!("Docker DF: images={} ({}), build_cache={}", df.images_size, df.images_reclaimable, df.build_cache_size);
        assert!(!df.images_size.is_empty());

        let preflight = monitor
            .run_preflight(&profile, std::slice::from_ref(&profile), &ssh_pool, &tunnels, &secrets, &alerts, &ev_tx)
            .await;
        println!("Preflight all_passed={}, steps={}", preflight.all_passed, preflight.items.len());
        assert!(preflight.all_passed);

        let _ = std::fs::remove_file(&kh_path);
    }
}
