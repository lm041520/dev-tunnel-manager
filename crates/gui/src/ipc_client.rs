use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcEvent, IpcRequest, IpcResponse, WireMessage};
use dtm_common::IPC_PROTOCOL_VERSION;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use tokio::sync::mpsc;
use tracing::{debug, warn};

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
                let mut reader = &stream;
                let mut writer = &stream;

                // Perform protocol version handshake before subscribing.
                let hello = WireMessage::Request {
                    id: next_id.fetch_add(1, Ordering::Relaxed),
                    payload: IpcRequest::Hello {
                        protocol_version: IPC_PROTOCOL_VERSION,
                        client_kind: ClientKind::Gui,
                    },
                };
                if let Err(err) = write_frame(&mut writer, &hello).await {
                    let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                    ctx.request_repaint();
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }

                let _ = upd_tx.send(DaemonUpdate::Connected);
                ctx.request_repaint();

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
