use std::sync::Arc;

use anyhow::{Context, Result};
use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcEvent, IpcRequest, WireMessage};
use dtm_common::paths::ipc_socket_name;
use dtm_core::CoreFacade;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName};
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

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
    let mut subscribe_events = true;

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            event_res = events_rx.recv(), if subscribe_events => {
                match event_res {
                    Ok(event) => {
                        let msg = WireMessage::Event { payload: event };
                        write_frame(&mut writer, &msg).await?;
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        warn!(skipped, "IPC client lagged behind broadcast buffer; requesting resync");
                        let msg = WireMessage::Event {
                            payload: IpcEvent::ResyncRequired,
                        };
                        write_frame(&mut writer, &msg).await?;
                    }
                    Err(RecvError::Closed) => break,
                }
            }
            frame_res = read_frame(&mut reader) => {
                let Some(msg) = frame_res? else {
                    break;
                };
                if let WireMessage::Request { id, payload } = msg {
                    if let IpcRequest::Hello { client_kind, .. } = &payload {
                        subscribe_events = matches!(client_kind, ClientKind::Gui);
                    }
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
