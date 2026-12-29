use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, Sender};
use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcEvent, IpcRequest, IpcResponse, WireMessage};
use dtm_common::paths::AppPaths;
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
    let next_id = Arc::new(AtomicU64::new(1));
    let paths = AppPaths::resolve();

    loop {
        let auth_token = match std::fs::read_to_string(&paths.ipc_token_file) {
            Ok(t) => t.trim().to_string(),
            Err(err) => {
                let _ = upd_tx.send(DaemonUpdate::Disconnected(format!(
                    "waiting for daemon token ({err})"
                )));
                ctx.request_repaint();
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                continue;
            }
        };

        match connect_stream().await {
            Ok(stream) => {
                let stream = Arc::new(stream);

                // 1. Perform authenticated Hello handshake and await Welcome before proceeding.
                let handshake_ok = {
                    let mut writer = &*stream;
                    let mut reader = &*stream;
                    let hello = WireMessage::Request {
                        id: next_id.fetch_add(1, Ordering::Relaxed),
                        payload: IpcRequest::Hello {
                            protocol_version: IPC_PROTOCOL_VERSION,
                            client_kind: ClientKind::Gui,
                            auth_token,
                        },
                    };
                    if let Err(err) = write_frame(&mut writer, &hello).await {
                        let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                        ctx.request_repaint();
                        false
                    } else {
                        match read_frame(&mut reader).await {
                            Ok(Some(WireMessage::Response {
                                payload: resp @ IpcResponse::Welcome { .. },
                                ..
                            })) => {
                                let _ = upd_tx.send(DaemonUpdate::Connected);
                                let _ = upd_tx.send(DaemonUpdate::Response(resp));
                                ctx.request_repaint();
                                true
                            }
                            Ok(Some(WireMessage::Response {
                                payload: IpcResponse::Error { message },
                                ..
                            })) => {
                                let _ = upd_tx.send(DaemonUpdate::Disconnected(message));
                                ctx.request_repaint();
                                false
                            }
                            Ok(_) => {
                                let _ = upd_tx.send(DaemonUpdate::Disconnected(
                                    "Unexpected handshake response".into(),
                                ));
                                ctx.request_repaint();
                                false
                            }
                            Err(err) => {
                                let _ = upd_tx.send(DaemonUpdate::Disconnected(err.to_string()));
                                ctx.request_repaint();
                                false
                            }
                        }
                    }
                };

                if !handshake_ok {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    continue;
                }

                // 2. Request initial full snapshot.
                {
                    let mut writer = &*stream;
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
                }

                // 3. Dedicated reader task (never cancelled mid-frame by outbound writes).
                let reader_stream = stream.clone();
                let reader_upd_tx = upd_tx.clone();
                let reader_ctx = ctx.clone();
                let (conn_closed_tx, mut conn_closed_rx) = tokio::sync::oneshot::channel::<()>();

                let reader_task = tokio::spawn(async move {
                    let mut reader = &*reader_stream;
                    loop {
                        match read_frame(&mut reader).await {
                            Ok(Some(WireMessage::Response { payload, .. })) => {
                                let _ = reader_upd_tx.send(DaemonUpdate::Response(payload));
                                reader_ctx.request_repaint();
                            }
                            Ok(Some(WireMessage::Event { payload })) => {
                                let _ = reader_upd_tx.send(DaemonUpdate::Event(payload));
                                reader_ctx.request_repaint();
                            }
                            Ok(Some(WireMessage::Request { .. })) => {}
                            Ok(None) => {
                                let _ = reader_upd_tx.send(DaemonUpdate::Disconnected(
                                    "Daemon closed connection".into(),
                                ));
                                reader_ctx.request_repaint();
                                break;
                            }
                            Err(err) => {
                                debug!(error = %err, "IPC read error");
                                let _ = reader_upd_tx
                                    .send(DaemonUpdate::Disconnected(err.to_string()));
                                reader_ctx.request_repaint();
                                break;
                            }
                        }
                    }
                    let _ = conn_closed_tx.send(());
                });

                // 4. Dedicated writer loop on the current task.
                let mut writer = &*stream;
                loop {
                    tokio::select! {
                        _ = &mut conn_closed_rx => break,
                        maybe_req = req_rx.recv() => {
                            let Some(req) = maybe_req else {
                                reader_task.abort();
                                return;
                            };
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
                    }
                }

                reader_task.abort();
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
