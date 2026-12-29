use std::sync::Arc;

use anyhow::{Context, Result};
use dtm_common::codec::{read_frame, write_frame};
use dtm_common::ipc::{ClientKind, IpcEvent, IpcRequest, IpcResponse, WireMessage};
use dtm_common::paths::ipc_socket_name;
use dtm_core::CoreFacade;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, ToNsName};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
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
    let stream = Arc::new(stream);

    // 1. Enforce authenticated Hello handshake as the very first frame.
    let first_msg = {
        let mut reader = &*stream;
        tokio::select! {
            _ = shutdown.cancelled() => return Ok(()),
            res = read_frame(&mut reader) => res?,
        }
    };

    let (hello_id, client_kind, hello_payload) = match first_msg {
        Some(WireMessage::Request {
            id,
            payload:
                payload @ IpcRequest::Hello {
                    client_kind, ..
                },
        }) => (id, client_kind, payload),
        Some(WireMessage::Request { id, .. }) => {
            let mut writer = &*stream;
            let _ = write_frame(
                &mut writer,
                &WireMessage::Response {
                    id,
                    payload: IpcResponse::Error {
                        message: "First IPC message must be an authenticated Hello handshake"
                            .to_string(),
                    },
                },
            )
            .await;
            return Ok(());
        }
        _ => return Ok(()),
    };

    let hello_resp = facade.handle_request(hello_payload).await;
    let handshake_ok = matches!(hello_resp, IpcResponse::Welcome { .. });
    {
        let mut writer = &*stream;
        write_frame(
            &mut writer,
            &WireMessage::Response {
                id: hello_id,
                payload: hello_resp,
            },
        )
        .await?;
    }
    if !handshake_ok {
        return Ok(());
    }

    // 2. Split into dedicated writer task + optional event forwarder + dedicated reader loop.
    //    This guarantees `read_frame` is never cancelled mid-frame by outbound writes and
    //    prevents slow requests from head-of-line blocking other requests or events.
    let (out_tx, mut out_rx) = mpsc::channel::<WireMessage>(128);
    let client_cancel = CancellationToken::new();

    let writer_stream = stream.clone();
    let writer_cancel = client_cancel.clone();
    let writer_task = tokio::spawn(async move {
        let mut writer = &*writer_stream;
        while let Some(msg) = out_rx.recv().await {
            if write_frame(&mut writer, &msg).await.is_err() {
                writer_cancel.cancel();
                break;
            }
        }
    });

    let event_task = if matches!(client_kind, ClientKind::Gui) {
        let mut events_rx = facade.subscribe_events();
        let ev_tx = out_tx.clone();
        let ev_cancel = client_cancel.clone();
        let ev_shutdown = shutdown.clone();
        Some(tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = ev_cancel.cancelled() => break,
                    _ = ev_shutdown.cancelled() => break,
                    res = events_rx.recv() => {
                        match res {
                            Ok(event) => {
                                if ev_tx.send(WireMessage::Event { payload: event }).await.is_err() {
                                    break;
                                }
                            }
                            Err(RecvError::Lagged(skipped)) => {
                                warn!(skipped, "IPC client lagged behind broadcast buffer; requesting resync");
                                if ev_tx.send(WireMessage::Event { payload: IpcEvent::ResyncRequired }).await.is_err() {
                                    break;
                                }
                            }
                            Err(RecvError::Closed) => break,
                        }
                    }
                }
            }
        }))
    } else {
        None
    };

    let mut reader = &*stream;
    loop {
        let frame_res = tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = client_cancel.cancelled() => break,
            res = read_frame(&mut reader) => res,
        };

        let Some(msg) = frame_res? else {
            break;
        };

        if let WireMessage::Request { id, payload } = msg {
            let should_shutdown = matches!(payload, IpcRequest::ShutdownDaemon);
            let req_facade = facade.clone();
            let req_tx = out_tx.clone();
            let req_shutdown = shutdown.clone();
            tokio::spawn(async move {
                let resp = req_facade.handle_request(payload).await;
                let _ = req_tx
                    .send(WireMessage::Response { id, payload: resp })
                    .await;
                if should_shutdown {
                    req_shutdown.cancel();
                }
            });
        }
    }

    client_cancel.cancel();
    drop(out_tx);
    if let Some(t) = event_task {
        t.abort();
    }
    let _ = writer_task.await;
    Ok(())
}
