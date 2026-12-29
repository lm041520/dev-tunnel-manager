use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use dtm_common::config::ServerProfile;
use dtm_common::ipc::IpcEvent;
use russh::ChannelMsg;
use tokio::sync::{broadcast, mpsc, RwLock};
use tracing::{debug, info};

use crate::secrets::SecretStore;
use crate::ssh::SshSessionPool;

enum TerminalCmd {
    Input(Vec<u8>),
    Resize(u16, u16),
    Close,
}

/// Manages embedded interactive SSH PTY shell sessions multiplexed over `SshSessionPool`.
pub struct TerminalManager {
    sessions: Arc<RwLock<HashMap<String, mpsc::UnboundedSender<TerminalCmd>>>>,
    counter: AtomicU64,
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            counter: AtomicU64::new(1),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn open_session(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        cols: u16,
        rows: u16,
        events_tx: broadcast::Sender<IpcEvent>,
    ) -> Result<String> {
        let pooled = ssh_pool
            .get_or_connect(profile, all_profiles, secrets)
            .await
            .with_context(|| format!("建立 SSH 会话失败 ({})", profile.host))?;

        let mut channel = pooled
            .handle
            .read()
            .await
            .channel_open_session()
            .await
            .context("打开 SSH 终端通道失败")?;

        let cols_u32 = cols.clamp(20, 400) as u32;
        let rows_u32 = rows.clamp(5, 200) as u32;

        channel
            .request_pty(false, "xterm-256color", cols_u32, rows_u32, 0, 0, &[])
            .await
            .context("请求远端 PTY 失败")?;

        channel
            .request_shell(false)
            .await
            .context("启动远端交互式 Shell 失败")?;

        let session_id = format!(
            "term-{}-{}",
            profile.id,
            self.counter.fetch_add(1, Ordering::Relaxed)
        );

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<TerminalCmd>();
        self.sessions
            .write()
            .await
            .insert(session_id.clone(), cmd_tx);

        let sessions_map = self.sessions.clone();
        let sid_clone = session_id.clone();

        tokio::spawn(async move {
            let mut close_reason = "会话已结束".to_string();
            loop {
                tokio::select! {
                    maybe_cmd = cmd_rx.recv() => {
                        match maybe_cmd {
                            Some(TerminalCmd::Input(bytes)) => {
                                if !bytes.is_empty() && channel.data(&bytes[..]).await.is_err() {
                                    close_reason = "写入终端失败，连接已断开".to_string();
                                    break;
                                }
                            }
                            Some(TerminalCmd::Resize(c, r)) => {
                                let _ = channel
                                    .window_change(
                                        c.clamp(20, 400) as u32,
                                        r.clamp(5, 200) as u32,
                                        0,
                                        0,
                                    )
                                    .await;
                            }
                            Some(TerminalCmd::Close) | None => {
                                let _ = channel.eof().await;
                                let _ = channel.close().await;
                                close_reason = "用户关闭终端".to_string();
                                break;
                            }
                        }
                    }
                    maybe_msg = channel.wait() => {
                        let Some(msg) = maybe_msg else {
                            break;
                        };
                        match msg {
                            ChannelMsg::Data { data } => {
                                let _ = events_tx.send(IpcEvent::TerminalOutput {
                                    session_id: sid_clone.clone(),
                                    data_b64: b64_encode(&data),
                                });
                            }
                            ChannelMsg::ExtendedData { data, .. } => {
                                let _ = events_tx.send(IpcEvent::TerminalOutput {
                                    session_id: sid_clone.clone(),
                                    data_b64: b64_encode(&data),
                                });
                            }
                            ChannelMsg::ExitStatus { exit_status } => {
                                close_reason = format!("Shell 已退出 (exit {exit_status})");
                            }
                            ChannelMsg::Eof | ChannelMsg::Close => {
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }

            sessions_map.write().await.remove(&sid_clone);
            let _ = events_tx.send(IpcEvent::TerminalClosed {
                session_id: sid_clone.clone(),
                reason: close_reason,
            });
            debug!(session_id = %sid_clone, "Embedded SSH terminal session closed");
        });

        info!(session_id = %session_id, host = %profile.host, "Opened embedded SSH PTY terminal");
        Ok(session_id)
    }

    pub async fn send_input(&self, session_id: &str, data_b64: &str) -> Result<()> {
        let bytes = b64_decode(data_b64)?;
        let guard = self.sessions.read().await;
        let Some(tx) = guard.get(session_id) else {
            bail!("终端会话不存在或已关闭: {session_id}");
        };
        tx.send(TerminalCmd::Input(bytes))
            .map_err(|_| anyhow::anyhow!("终端通道已关闭"))?;
        Ok(())
    }

    pub async fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<()> {
        let guard = self.sessions.read().await;
        if let Some(tx) = guard.get(session_id) {
            let _ = tx.send(TerminalCmd::Resize(cols, rows));
        }
        Ok(())
    }

    pub async fn close_session(&self, session_id: &str) {
        if let Some(tx) = self.sessions.write().await.remove(session_id) {
            let _ = tx.send(TerminalCmd::Close);
        }
    }

    pub async fn close_all(&self) {
        let mut guard = self.sessions.write().await;
        for (_, tx) in guard.drain() {
            let _ = tx.send(TerminalCmd::Close);
        }
    }
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 63) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn b64_decode(input: &str) -> Result<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        bail!("Invalid base64 length");
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks(4) {
        let v0 = val(chunk[0]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
        let v1 = val(chunk[1]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { val(chunk[2]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))? };
        let v3 = if pad3 { 0 } else { val(chunk[3]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))? };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        if !pad2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if !pad3 {
            out.push((n & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip_handles_utf8_and_ansi() {
        let samples: &[&[u8]] = &[
            b"",
            b"a",
            b"ab",
            b"abc",
            b"\x1b[32mubuntu@server:~$\x1b[0m ls -la\r\n",
            "你好 DevTunnelManager 🚀".as_bytes(),
        ];
        for s in samples {
            let enc = b64_encode(s);
            let dec = b64_decode(&enc).unwrap();
            assert_eq!(&dec[..], *s);
        }
    }
}
