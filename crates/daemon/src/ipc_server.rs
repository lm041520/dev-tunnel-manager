use std::sync::Arc;

use anyhow::{Context, Result};
use dtm_common::ipc::{IpcRequest, WireMessage};
use dtm_common::paths::ipc_socket_name;
use dtm_core::CoreFacade;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

pub async fn run_ipc_server(facade: Arc<CoreFacade>, shutdown: CancellationToken) -> Result<()> {
    let raw_name = dtm_common::IPC_PIPE_NAME;
    let name = raw_name
        .to_ns_name::<GenericNamespaced>()
        .context("Invalid IPC socket name")?;

    let listener = ListenerOptions::new()
        .name(name)
        .create_tokio()
        .with_context(|| format!("Failed to bind IPC endpoint ({})", ipc_socket_name()))?;

    info!(endpoint = %ipc_socket_name(), "IPC server listening");

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                info!("IPC server stopping");
                break;
            }
            accept_res = listener.accept() => {
                match accept_res {
                    Ok(stream) => {
                        let client_facade = facade.clone();
                        let client_shutdown = shutdown.clone();
                        tokio::spawn(async move {
                            if let Err(err) = handle_client(stream, client_facade, client_shutdown).await {
                                debug!(error = %err, "IPC client disconnected");
                            }
                        });
                    }
                    Err(err) => {
                        warn!(error = %err, "Failed to accept IPC connection");
                    }
                }
            }
        }
    }

    Ok(())
}

async fn handle_client(
    stream: interprocess::local_socket::tokio::Stream,
    facade: Arc<CoreFacade>,
    shutdown: CancellationToken,
) -> Result<()> {
    let mut reader = &stream;
    let mut writer = &stream;
    let mut events_rx = facade.subscribe_events();

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            event_res = events_rx.recv() => {
                if let Ok(event) = event_res {
                    let msg = WireMessage::Event { payload: event };
                    write_frame(&mut writer, &msg).await?;
                }
            }
            frame_res = read_frame(&mut reader) => {
                let Some(msg) = frame_res? else {
                    break;
                };
                if let WireMessage::Request { id, payload } = msg {
                    let should_shutdown = matches!(payload, IpcRequest::ShutdownDaemon);
                    let resp = facade.handle_request(payload).await;
                    let reply = WireMessage::Response { id, payload: resp };
                    write_frame(&mut writer, &reply).await?;
                    if should_shutdown {
                        shutdown.cancel();
                        break;
                    }
                }
            }
        }
    }

    Ok(())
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
