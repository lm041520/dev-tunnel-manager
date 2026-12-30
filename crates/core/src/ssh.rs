use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use dtm_common::config::{AuthMethod, ServerProfile, MAX_JUMP_HOST_HOPS};
use dtm_common::models::ConnectionTestResult;
use russh::client::{self, Config, Handle, Handler, Msg};
use russh::keys::ssh_key::HashAlg;
use russh::keys::{load_secret_key, PrivateKeyWithHashAlg, PublicKey};
use russh::{Channel, ChannelMsg};
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use crate::secrets::SecretStore;

#[derive(Debug, Clone)]
pub struct HostKeyPromptInfo {
    pub profile_id: String,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint_sha256: String,
    pub fingerprint_changed: bool,
}

pub type HostKeyConfirmFn =
    Arc<dyn Fn(HostKeyPromptInfo) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// Result of executing a remote command over an SSH `exec` channel.
#[derive(Debug, Clone)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<u32>,
}

/// Maps remote listening port -> local `(host, port)` for `-R` remote port forwarding.
pub type RemoteForwardMap = Arc<RwLock<HashMap<u32, (String, u16)>>>;

/// Manages persisted host key fingerprints in `AppPaths::known_hosts_file`.
#[derive(Debug, Clone)]
pub struct KnownHostsStore {
    path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyCheck {
    Trusted,
    Unknown,
    Changed { expected: String },
}

impl KnownHostsStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn key_id(host: &str, port: u16) -> String {
        format!("[{host}]:{port}")
    }

    pub fn check(&self, host: &str, port: u16, fingerprint_sha256: &str) -> HostKeyCheck {
        let Ok(content) = std::fs::read_to_string(&self.path) else {
            return HostKeyCheck::Unknown;
        };
        let target = Self::key_id(host, port);
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            if let (Some(entry_host), Some(_algo), Some(fp)) =
                (parts.next(), parts.next(), parts.next())
            {
                if entry_host == target {
                    if fp == fingerprint_sha256 {
                        return HostKeyCheck::Trusted;
                    }
                    return HostKeyCheck::Changed {
                        expected: fp.to_string(),
                    };
                }
            }
        }
        HostKeyCheck::Unknown
    }

    pub fn trust(&self, host: &str, port: u16, algorithm: &str, fingerprint_sha256: &str) -> Result<()> {
        let target = Self::key_id(host, port);
        let mut lines: Vec<String> = if self.path.exists() {
            std::fs::read_to_string(&self.path)?
                .lines()
                .filter(|line| {
                    let first = line.split_whitespace().next().unwrap_or("");
                    first != target
                })
                .map(|s| s.to_string())
                .collect()
        } else {
            Vec::new()
        };

        lines.push(format!("{target} {algorithm} {fingerprint_sha256}"));
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, lines.join("\n") + "\n")?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

pub struct DtmSshHandler {
    profile_id: String,
    host: String,
    port: u16,
    known_hosts: KnownHostsStore,
    confirm_host_key: HostKeyConfirmFn,
    remote_forwards: RemoteForwardMap,
}

impl Handler for DtmSshHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKey,
    ) -> Result<bool, Self::Error> {
        let algorithm = server_public_key.algorithm().to_string();
        let fingerprint = server_public_key.fingerprint(HashAlg::Sha256).to_string();

        match self.known_hosts.check(&self.host, self.port, &fingerprint) {
            HostKeyCheck::Trusted => Ok(true),
            HostKeyCheck::Unknown => {
                let info = HostKeyPromptInfo {
                    profile_id: self.profile_id.clone(),
                    host: self.host.clone(),
                    port: self.port,
                    algorithm: algorithm.clone(),
                    fingerprint_sha256: fingerprint.clone(),
                    fingerprint_changed: false,
                };
                let approved = (self.confirm_host_key)(info).await;
                if approved {
                    if let Err(err) =
                        self.known_hosts
                            .trust(&self.host, self.port, &algorithm, &fingerprint)
                    {
                        warn!(error = %err, "Failed to persist trusted host key");
                    }
                }
                Ok(approved)
            }
            HostKeyCheck::Changed { expected } => {
                warn!(
                    host = %self.host,
                    port = self.port,
                    expected = %expected,
                    actual = %fingerprint,
                    "Remote SSH host key fingerprint changed!"
                );
                let info = HostKeyPromptInfo {
                    profile_id: self.profile_id.clone(),
                    host: self.host.clone(),
                    port: self.port,
                    algorithm: algorithm.clone(),
                    fingerprint_sha256: fingerprint.clone(),
                    fingerprint_changed: true,
                };
                let approved = (self.confirm_host_key)(info).await;
                if approved {
                    if let Err(err) =
                        self.known_hosts
                            .trust(&self.host, self.port, &algorithm, &fingerprint)
                    {
                        warn!(error = %err, "Failed to update trusted host key");
                    }
                }
                Ok(approved)
            }
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _connected_address: &str,
        connected_port: u32,
        originator_address: &str,
        originator_port: u32,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = {
            let map = self.remote_forwards.read().await;
            map.get(&connected_port).cloned()
        };

        let Some((local_host, local_port)) = target else {
            warn!(
                connected_port,
                originator = %format!("{originator_address}:{originator_port}"),
                "Received forwarded-tcpip for unregistered remote port"
            );
            return Ok(());
        };

        tokio::spawn(async move {
            match TcpStream::connect((local_host.as_str(), local_port)).await {
                Ok(mut local_stream) => {
                    let mut ssh_stream = channel.into_stream();
                    if let Err(err) = copy_bidirectional(&mut local_stream, &mut ssh_stream).await {
                        debug!(error = %err, "Remote forward stream closed");
                    }
                }
                Err(err) => {
                    warn!(
                        target = %format!("{local_host}:{local_port}"),
                        error = %err,
                        "Failed to connect to local service for remote forward"
                    );
                }
            }
        });

        Ok(())
    }
}

pub struct PooledSession {
    pub handle: Arc<RwLock<Handle<DtmSshHandler>>>,
    pub remote_forwards: RemoteForwardMap,
}

/// Shared SSH session pool multiplexing port forwarding and monitoring commands per host profile.
pub struct SshSessionPool {
    sessions: RwLock<HashMap<String, Arc<PooledSession>>>,
    known_hosts: KnownHostsStore,
    confirm_host_key: HostKeyConfirmFn,
}

impl SshSessionPool {
    pub fn new(known_hosts_path: PathBuf, confirm_host_key: HostKeyConfirmFn) -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            known_hosts: KnownHostsStore::new(known_hosts_path),
            confirm_host_key,
        }
    }

    pub async fn get_or_connect(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
    ) -> Result<Arc<PooledSession>> {
        if let Some(existing) = self.sessions.read().await.get(&profile.id).cloned() {
            if !existing.handle.read().await.is_closed() {
                return Ok(existing);
            }
        }

        let session = self
            .connect_fresh(profile, all_profiles, secrets, 0)
            .await?;
        let arc_session = Arc::new(session);
        self.sessions
            .write()
            .await
            .insert(profile.id.clone(), arc_session.clone());
        Ok(arc_session)
    }

    /// Establishes a dedicated (non-pooled) SSH session, used for heavy data sync streams
    /// so bulk transfers cannot starve or disrupt primary tunnel keepalives.
    pub async fn connect_dedicated(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
    ) -> Result<PooledSession> {
        self.connect_fresh(profile, all_profiles, secrets, 0).await
    }

    fn connect_fresh<'a>(
        &'a self,
        profile: &'a ServerProfile,
        all_profiles: &'a [ServerProfile],
        secrets: &'a SecretStore,
        depth: usize,
    ) -> Pin<Box<dyn Future<Output = Result<PooledSession>> + Send + 'a>> {
        Box::pin(async move {
            if depth > MAX_JUMP_HOST_HOPS {
                bail!(
                    "ProxyJump depth exceeded limit ({MAX_JUMP_HOST_HOPS}) while connecting to '{}'",
                    profile.id
                );
            }

            let config = Arc::new(Config {
                keepalive_interval: Some(Duration::from_secs(15)),
                keepalive_max: 3,
                inactivity_timeout: None,
                ..Default::default()
            });

            let remote_forwards: RemoteForwardMap = Arc::new(RwLock::new(HashMap::new()));
            let handler = DtmSshHandler {
                profile_id: profile.id.clone(),
                host: profile.host.clone(),
                port: profile.ssh_port,
                known_hosts: self.known_hosts.clone(),
                confirm_host_key: self.confirm_host_key.clone(),
                remote_forwards: remote_forwards.clone(),
            };

            let mut handle = if let Some(jump_id) = &profile.jump_host_profile_id {
                let jump_profile = all_profiles
                    .iter()
                    .find(|p| &p.id == jump_id)
                    .ok_or_else(|| anyhow!("Jump host profile not found: {jump_id}"))?;
                let jump_session = self
                    .connect_fresh(jump_profile, all_profiles, secrets, depth + 1)
                    .await
                    .with_context(|| format!("Failed to connect to jump host '{jump_id}'"))?;
                let jump_channel = jump_session
                    .handle
                    .read()
                    .await
                    .channel_open_direct_tcpip(
                        profile.host.clone(),
                        profile.ssh_port as u32,
                        "127.0.0.1",
                        0,
                    )
                    .await
                    .with_context(|| {
                        format!(
                            "Jump host '{jump_id}' failed to open direct-tcpip to {}:{}",
                            profile.host, profile.ssh_port
                        )
                    })?;
                client::connect_stream(config, jump_channel.into_stream(), handler)
                    .await
                    .with_context(|| {
                        format!(
                            "SSH handshake failed via jump host '{jump_id}' to {}:{}",
                            profile.host, profile.ssh_port
                        )
                    })?
            } else {
                tokio::time::timeout(
                    Duration::from_secs(12),
                    client::connect(config, (profile.host.as_str(), profile.ssh_port), handler),
                )
                .await
                .map_err(|_| {
                    anyhow!(
                        "SSH connection timed out to {}:{}",
                        profile.host,
                        profile.ssh_port
                    )
                })?
                .with_context(|| {
                    format!(
                        "Failed to establish SSH connection to {}:{}",
                        profile.host, profile.ssh_port
                    )
                })?
            };

            authenticate_handle(&mut handle, profile, secrets).await?;
            info!(
                profile_id = %profile.id,
                host = %profile.host,
                port = profile.ssh_port,
                "SSH session authenticated"
            );

            Ok(PooledSession {
                handle: Arc::new(RwLock::new(handle)),
                remote_forwards,
            })
        })
    }

    pub async fn invalidate(&self, profile_id: &str) {
        self.sessions.write().await.remove(profile_id);
    }

    pub async fn close_all(&self) {
        self.sessions.write().await.clear();
    }

    pub async fn exec_command(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
        command: &str,
    ) -> Result<ExecOutput> {
        let session = self.get_or_connect(profile, all_profiles, secrets).await?;
        let mut channel = session
            .handle
            .read()
            .await
            .channel_open_session()
            .await
            .context("Failed to open SSH exec session channel")?;
        channel
            .exec(true, command)
            .await
            .context("Failed to send SSH exec command")?;

        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut exit_code = None;

        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                ChannelMsg::ExtendedData { data, ext } if ext == 1 => {
                    stderr.extend_from_slice(&data);
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    exit_code = Some(exit_status);
                }
                ChannelMsg::Eof => {}
                ChannelMsg::Close => break,
                _ => {}
            }
        }

        Ok(ExecOutput {
            stdout: String::from_utf8_lossy(&stdout).to_string(),
            stderr: String::from_utf8_lossy(&stderr).to_string(),
            exit_code,
        })
    }

    pub async fn test_connection(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
    ) -> ConnectionTestResult {
        let start = Instant::now();
        match self
            .exec_command(profile, all_profiles, secrets, "echo dtm_ok")
            .await
        {
            Ok(out) => {
                let rtt_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let ok = out.stdout.trim() == "dtm_ok";
                ConnectionTestResult {
                    profile_id: profile.id.clone(),
                    ok,
                    rtt_ms: Some(rtt_ms),
                    message: if ok {
                        format!("Connected in {rtt_ms} ms")
                    } else {
                        format!("Unexpected response: {}", out.stdout.trim())
                    },
                }
            }
            Err(err) => {
                self.invalidate(&profile.id).await;
                ConnectionTestResult {
                    profile_id: profile.id.clone(),
                    ok: false,
                    rtt_ms: None,
                    message: format!("{err:#}"),
                }
            }
        }
    }
}

async fn authenticate_handle(
    handle: &mut Handle<DtmSshHandler>,
    profile: &ServerProfile,
    secrets: &SecretStore,
) -> Result<()> {
    match &profile.auth {
        AuthMethod::Password {
            password_secret_ref,
        } => {
            let password = secrets.get(password_secret_ref).with_context(|| {
                format!("Missing password secret '{password_secret_ref}' in OS keyring")
            })?;
            let res = handle
                .authenticate_password(&profile.username, password)
                .await
                .context("SSH password authentication error")?;
            if !res.success() {
                bail!("SSH password authentication rejected for '{}'", profile.username);
            }
            Ok(())
        }
        AuthMethod::PrivateKey {
            path,
            passphrase_secret_ref,
        } => {
            let expanded = expand_tilde(path);
            let passphrase = match passphrase_secret_ref {
                Some(secret_ref) => Some(secrets.get(secret_ref).with_context(|| {
                    format!("Missing key passphrase '{secret_ref}' in OS keyring")
                })?),
                None => None,
            };
            let key_pair = load_secret_key(&expanded, passphrase.as_deref()).with_context(|| {
                format!("Failed to load SSH private key from '{}'", expanded.display())
            })?;
            let hash_alg = handle
                .best_supported_rsa_hash()
                .await
                .ok()
                .flatten()
                .flatten();
            let key_with_alg = PrivateKeyWithHashAlg::new(Arc::new(key_pair), hash_alg);
            let res = handle
                .authenticate_publickey(&profile.username, key_with_alg)
                .await
                .context("SSH public key authentication error")?;
            if !res.success() {
                bail!(
                    "SSH public key authentication rejected for '{}' using '{}'",
                    profile.username,
                    expanded.display()
                );
            }
            Ok(())
        }
        AuthMethod::SshAgent => authenticate_via_agent(handle, &profile.username).await,
    }
}

async fn authenticate_via_agent(
    handle: &mut Handle<DtmSshHandler>,
    username: &str,
) -> Result<()> {
    let hash_alg = handle
        .best_supported_rsa_hash()
        .await
        .ok()
        .flatten()
        .flatten();

    #[cfg(windows)]
    {
        let pipe_path = std::env::var("SSH_AUTH_SOCK")
            .unwrap_or_else(|_| r"\\.\pipe\openssh-ssh-agent".to_string());
        if let Ok(mut agent) =
            russh::keys::agent::client::AgentClient::connect_named_pipe(&pipe_path).await
        {
            if let Ok(keys) = agent.request_identities().await {
                for key in keys {
                    if let Ok(res) = handle
                        .authenticate_publickey_with(username, key, hash_alg, &mut agent)
                        .await
                    {
                        if res.success() {
                            return Ok(());
                        }
                    }
                }
            }
        }

        // Fallback to Pageant on Windows if OpenSSH agent is unavailable or had no matching key.
        let mut pageant = russh::keys::agent::client::AgentClient::connect_pageant().await;
        if let Ok(keys) = pageant.request_identities().await {
            for key in keys {
                if let Ok(res) = handle
                    .authenticate_publickey_with(username, key, hash_alg, &mut pageant)
                    .await
                {
                    if res.success() {
                        return Ok(());
                    }
                }
            }
        }

        bail!("SSH agent authentication failed: no accepted identity found in OpenSSH Agent or Pageant");
    }

    #[cfg(unix)]
    {
        let mut agent = russh::keys::agent::client::AgentClient::connect_env()
            .await
            .context("Failed to connect to SSH_AUTH_SOCK agent")?;
        let keys = agent
            .request_identities()
            .await
            .context("Failed to list SSH agent identities")?;
        for key in keys {
            if let Ok(res) = handle
                .authenticate_publickey_with(username, key, hash_alg, &mut agent)
                .await
            {
                if res.success() {
                    return Ok(());
                }
            }
        }
        bail!("SSH agent authentication failed: no accepted identity found");
    }
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(stripped) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        if let Some(home) = home_dir() {
            return home.join(stripped);
        }
    }
    PathBuf::from(path)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Parses an OpenSSH `~/.ssh/config` file into `ServerProfile` templates.
pub fn import_ssh_config(custom_path: Option<&str>) -> Result<Vec<ServerProfile>> {
    let path = match custom_path {
        Some(p) => expand_tilde(p),
        None => home_dir()
            .ok_or_else(|| anyhow!("Could not determine user home directory"))?
            .join(".ssh")
            .join("config"),
    };

    if !path.exists() {
        bail!("SSH config file not found: {}", path.display());
    }

    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    Ok(parse_ssh_config_str(&content))
}

fn parse_ssh_config_str(content: &str) -> Vec<ServerProfile> {
    #[derive(Default)]
    struct RawHost {
        alias: String,
        hostname: Option<String>,
        user: Option<String>,
        port: Option<u16>,
        identity_file: Option<String>,
        proxy_jump: Option<String>,
    }

    let mut hosts: Vec<RawHost> = Vec::new();
    let mut current: Option<RawHost> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace() || c == '=');
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next().map(|v| v.trim().trim_matches('"')) else {
            continue;
        };

        match key.to_ascii_lowercase().as_str() {
            "host" => {
                if let Some(prev) = current.take() {
                    hosts.push(prev);
                }
                let first_alias = val.split_whitespace().next().unwrap_or("");
                if !first_alias.is_empty() && !first_alias.contains('*') && !first_alias.contains('?') {
                    current = Some(RawHost {
                        alias: first_alias.to_string(),
                        ..Default::default()
                    });
                }
            }
            "hostname" => {
                if let Some(ref mut h) = current {
                    h.hostname = Some(val.to_string());
                }
            }
            "user" => {
                if let Some(ref mut h) = current {
                    h.user = Some(val.to_string());
                }
            }
            "port" => {
                if let Some(ref mut h) = current {
                    h.port = val.parse::<u16>().ok();
                }
            }
            "identityfile" => {
                if let Some(ref mut h) = current {
                    h.identity_file = Some(val.to_string());
                }
            }
            "proxyjump" => {
                if let Some(ref mut h) = current {
                    h.proxy_jump = Some(val.to_string());
                }
            }
            _ => {}
        }
    }
    if let Some(prev) = current {
        hosts.push(prev);
    }

    hosts
        .into_iter()
        .filter_map(|h| {
            let host = h.hostname.unwrap_or_else(|| h.alias.clone());
            let looks_like_host =
                host.contains('.') || host.contains(':') || host.eq_ignore_ascii_case("localhost");
            if host.is_empty()
                || !looks_like_host
                || is_git_hosting_entry(&h.alias, &host, h.user.as_deref())
            {
                return None;
            }
            let auth = match h.identity_file {
                Some(path) => AuthMethod::PrivateKey {
                    path,
                    passphrase_secret_ref: None,
                },
                None => AuthMethod::SshAgent,
            };
            Some(ServerProfile {
                id: h.alias.clone(),
                name: h.alias,
                host,
                ssh_port: h.port.unwrap_or(22),
                username: h.user.unwrap_or_else(|| "root".to_string()),
                auth,
                jump_host_profile_id: h.proxy_jump,
                tunnels: Vec::new(),
                env_file_path: None,
                env_cloud_overrides: HashMap::new(),
                env_local_overrides: HashMap::new(),
                db: Default::default(),
                sync: Default::default(),
                presets: Vec::new(),
            })
        })
        .collect()
}

/// Filters out Git hosting SSH entries (e.g. `github.com`, `ssh.github.com`, `User git`)
/// when importing `~/.ssh/config` so they do not clutter the server profile list.
fn is_git_hosting_entry(alias: &str, host: &str, user: Option<&str>) -> bool {
    if user.is_some_and(|u| u.eq_ignore_ascii_case("git")) {
        return true;
    }
    let a = alias.to_ascii_lowercase();
    let h = host.to_ascii_lowercase();
    const GIT_DOMAINS: &[&str] = &[
        "github.com",
        "gitlab.com",
        "gitee.com",
        "bitbucket.org",
        "codeberg.org",
    ];
    GIT_DOMAINS
        .iter()
        .any(|d| a == *d || a.ends_with(&format!(".{d}")) || h == *d || h.ends_with(&format!(".{d}")))
}

/// Opens the platform's native terminal running `ssh <user>@<host> -p <port>`.
pub fn open_system_ssh_terminal(profile: &ServerProfile) -> Result<()> {
    let target = format!("{}@{}", profile.username, profile.host);
    let port_str = profile.ssh_port.to_string();

    #[cfg(windows)]
    {
        let mut ssh_cmd = format!("ssh -p {port_str}");
        if let AuthMethod::PrivateKey { path, .. } = &profile.auth {
            let expanded = expand_tilde(path);
            ssh_cmd.push_str(&format!(" -i \"{}\"", expanded.display()));
        }
        ssh_cmd.push_str(&format!(" {target}"));

        // Prefer Windows Terminal (`wt`) when installed; fall back to `cmd /K`.
        if std::process::Command::new("wt")
            .args(["new-tab", "cmd", "/K", &ssh_cmd])
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        std::process::Command::new("cmd")
            .args(["/C", "start", "cmd", "/K", &ssh_cmd])
            .spawn()
            .context("Failed to launch Windows terminal for SSH")?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!("tell application \"Terminal\" to do script \"ssh -p {port_str} {target}\"");
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .spawn()
            .context("Failed to launch macOS Terminal for SSH")?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let ssh_cmd = format!("ssh -p {port_str} {target}");
        for (bin, args) in [
            ("x-terminal-emulator", vec!["-e", &ssh_cmd]),
            ("gnome-terminal", vec!["--", "sh", "-c", &ssh_cmd]),
            ("xterm", vec!["-e", &ssh_cmd]),
        ] {
            if std::path::Path::new("/usr/bin").join(bin).exists()
                && std::process::Command::new(bin).args(args).spawn().is_ok()
            {
                return Ok(());
            }
        }
        bail!("No supported terminal emulator found");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_config_example_toml() {
        let example_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config.example.toml");
        let content = std::fs::read_to_string(&example_path)
            .expect("config.example.toml must exist at workspace root");
        let cfg: dtm_common::config::AppConfig =
            toml::from_str(&content).expect("config.example.toml must deserialize cleanly");
        assert!(cfg.validate_jump_hosts().is_ok());
        assert_eq!(cfg.profiles.len(), 1);
        assert_eq!(cfg.profiles[0].tunnels.len(), 3);
    }

    #[test]
    fn parse_openssh_config_entries() {
        let sample = r#"
# Comment
Host dev-box
    HostName 198.51.100.20
    User ubuntu
    Port 2222
    IdentityFile ~/.ssh/id_ed25519

Host *
    ServerAliveInterval 30
"#;
        let profiles = parse_ssh_config_str(sample);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, "dev-box");
        assert_eq!(profiles[0].host, "198.51.100.20");
        assert_eq!(profiles[0].username, "ubuntu");
        assert_eq!(profiles[0].ssh_port, 2222);
    }

    #[test]
    fn known_hosts_roundtrip_and_change_detection() {
        let tmp = std::env::temp_dir().join("dtm_test_known_hosts");
        let _ = std::fs::remove_file(&tmp);
        let store = KnownHostsStore::new(tmp.clone());

        assert_eq!(store.check("example.com", 22, "SHA256:abc"), HostKeyCheck::Unknown);
        store
            .trust("example.com", 22, "ssh-ed25519", "SHA256:abc")
            .unwrap();
        assert_eq!(store.check("example.com", 22, "SHA256:abc"), HostKeyCheck::Trusted);
        assert_eq!(
            store.check("example.com", 22, "SHA256:xyz"),
            HostKeyCheck::Changed {
                expected: "SHA256:abc".to_string()
            }
        );
        let _ = std::fs::remove_file(&tmp);
    }

    /// Optional live SSH smoke test configured via env vars:
    /// `DTM_TEST_HOST`, `DTM_TEST_USER`, `DTM_TEST_KEY` (and optional `DTM_TEST_PORT`).
    #[tokio::test]
    #[ignore = "requires live SSH target via DTM_TEST_* env vars"]
    async fn live_ssh_session_smoke_test() {
        let host = std::env::var("DTM_TEST_HOST").expect("DTM_TEST_HOST not set");
        let user = std::env::var("DTM_TEST_USER").expect("DTM_TEST_USER not set");
        let key_path = std::env::var("DTM_TEST_KEY").expect("DTM_TEST_KEY not set");
        let port: u16 = std::env::var("DTM_TEST_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(22);

        let kh_path = std::env::temp_dir().join("dtm_live_test_known_hosts");
        let _ = std::fs::remove_file(&kh_path);

        let confirm: HostKeyConfirmFn = Arc::new(|info| {
            Box::pin(async move {
                println!(
                    "Auto-trusting host key in smoke test: {}:{} ({} {})",
                    info.host, info.port, info.algorithm, info.fingerprint_sha256
                );
                true
            })
        });

        let pool = SshSessionPool::new(kh_path.clone(), confirm);
        let profile = ServerProfile {
            id: "live-test".to_string(),
            name: "Live Test".to_string(),
            host,
            ssh_port: port,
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

        let secrets = SecretStore::new();
        let res = pool
            .test_connection(&profile, std::slice::from_ref(&profile), &secrets)
            .await;
        println!("Connection test result: {res:?}");
        assert!(res.ok, "Connection test failed: {}", res.message);

        let out = pool
            .exec_command(&profile, std::slice::from_ref(&profile), &secrets, "whoami")
            .await
            .expect("exec whoami failed");
        println!("Remote whoami: {}", out.stdout.trim());
        assert_eq!(out.stdout.trim(), profile.username);

        let _ = std::fs::remove_file(&kh_path);
    }
}
