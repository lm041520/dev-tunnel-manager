use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use dtm_common::ipc::{IpcEvent, IpcRequest, IpcResponse, WireMessage};
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tracing::{debug, warn};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum DaemonUpdate {
    Connected,
    Disconnected(String),
    Response(IpcResponse),
    Event(IpcEvent),
}

pub struct IpcClientHandle {
    req_tx: mpsc::UnboundedSender<IpcRequest>,
    pub updates_rx: Receiver<DaemonUpdate>,
}

impl IpcClientHandle {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::unbounded_channel();
        let (upd_tx, updates_rx) = crossbeam_channel::unbounded();

        std::thread::Builder::new()
            .name("dtm-gui-ipc".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("failed to build GUI IPC runtime");
                rt.block_on(ipc_loop(ctx, req_rx, upd_tx));
            })
            .expect("failed to spawn GUI IPC thread");

        Self { req_tx, updates_rx }
    }

    pub fn send(&self, req: IpcRequest) {
        let _ = self.req_tx.send(req);
    }
}

async fn ipc_loop(
    ctx: egui::Context,
    mut req_rx: mpsc::UnboundedReceiver<IpcRequest>,
    upd_tx: Sender<DaemonUpdate>,
) {
    let next_id = AtomicU64::new(1);

    loop {
        match connect_stream().await {
            Ok(stream) => {
                let _ = upd_tx.send(DaemonUpdate::Connected);
                ctx.request_repaint();

                let mut reader = &stream;
                let mut writer = &stream;

                // Request an initial full snapshot right after connecting.
                let init_msg = WireMessage::Request {
                    id: next_id.fetch_add(1, Ordering::Relaxed),
                    payload: IpcRequest::GetSnapshot,
                };
                if let Err(err) = write_frame(&mut writer, &init_msg).await {
                    let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                    ctx.request_repaint();
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }

                loop {
                    tokio::select! {
                        Some(req) = req_rx.recv() => {
                            let msg = WireMessage::Request {
                                id: next_id.fetch_add(1, Ordering::Relaxed),
                                payload: req,
                            };
                            if let Err(err) = write_frame(&mut writer, &msg).await {
                                warn!(error = %err, "Failed to write IPC request");
                                let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                                ctx.request_repaint();
                                break;
                            }
                        }
                        frame = read_frame(&mut reader) => {
                            match frame {
                                Ok(Some(WireMessage::Response { payload, .. })) => {
                                    let _ = upd_tx.send(DaemonUpdate::Response(payload));
                                    ctx.request_repaint();
                                }
                                Ok(Some(WireMessage::Event { payload })) => {
                                    let _ = upd_tx.send(DaemonUpdate::Event(payload));
                                    ctx.request_repaint();
                                }
                                Ok(Some(WireMessage::Request { .. })) => {}
                                Ok(None) => {
                                    let _ = upd_tx.send(DaemonUpdate::Disconnected("Daemon closed connection".into()));
                                    ctx.request_repaint();
                                    break;
                                }
                                Err(err) => {
                                    debug!(error = %err, "IPC read error");
                                    let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                                    ctx.request_repaint();
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(err) => {
                let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                ctx.request_repaint();
            }
        }

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

async fn connect_stream() -> Result<interprocess::local_socket::tokio::Stream> {
    let name = dtm_common::IPC_PIPE_NAME
        .to_ns_name::<GenericNamespaced>()
        .context("Invalid IPC pipe name")?;
    let stream = interprocess::local_socket::tokio::Stream::connect(name).await?;
    Ok(stream)
}

async fn read_frame<R: AsyncReadExt + Unpin>(reader: &mut R) -> Result<Option<WireMessage>> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(err.into()),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FRAME_BYTES {
        anyhow::bail!("IPC frame too large: {len} bytes");
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    let msg: WireMessage = serde_json::from_slice(&body)?;
    Ok(Some(msg))
}

async fn write_frame<W: AsyncWriteExt + Unpin>(writer: &mut W, msg: &WireMessage) -> Result<()> {
    let body = serde_json::to_vec(msg)?;
    let len = (body.len() as u32).to_be_bytes();
    writer.write_all(&len).await?;
    writer.write_all(&body).await?;
    writer.flush().await?;
    Ok(())
}
