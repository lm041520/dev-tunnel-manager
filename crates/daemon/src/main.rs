mod ipc_server;
mod tray;

use anyhow::Result;
use dtm_common::ipc::{IpcEvent, IpcRequest};
use dtm_common::models::TunnelState;
use dtm_common::paths::AppPaths;
use dtm_common::SINGLE_INSTANCE_ID;
use dtm_core::CoreFacade;
use single_instance::SingleInstance;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::tray::TrayAction;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let instance = SingleInstance::new(SINGLE_INSTANCE_ID)?;
    if !instance.is_single() {
        warn!("Another dtm-daemon instance is already running; exiting.");
        return Ok(());
    }

    let paths = AppPaths::resolve();
    let facade = CoreFacade::new(paths)?;
    let shutdown_token = CancellationToken::new();

    let (tooltip_tx, tooltip_rx) = crossbeam_channel::unbounded::<String>();
    let (tray_action_tx, mut tray_action_rx) = tokio::sync::mpsc::unbounded_channel::<TrayAction>();

    // Run Tokio on a dedicated background thread (2 workers) so the main thread can own
    // the OS system tray event loop without blocking async I/O.
    let bg_facade = facade.clone();
    let bg_shutdown = shutdown_token.clone();
    let bg_thread = std::thread::Builder::new()
        .name("dtm-daemon-rt".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("failed to build Tokio runtime");

            rt.block_on(async move {
                let server_token = bg_shutdown.clone();
                let server_facade = bg_facade.clone();
                let ipc_task = tokio::spawn(async move {
                    if let Err(err) = ipc_server::run_ipc_server(server_facade, server_token).await
                    {
                        error!(error = %err, "IPC server terminated with error");
                    }
                });

                let monitor_task = bg_facade.spawn_monitor_loop(bg_shutdown.clone());

                // Desktop notification & tray tooltip updater task.
                let mut ev_rx = bg_facade.subscribe_events();
                let ev_facade = bg_facade.clone();
                let ev_shutdown = bg_shutdown.clone();
                let notify_task = tokio::spawn(async move {
                    loop {
                        tokio::select! {
                            _ = ev_shutdown.cancelled() => break,
                            Ok(event) = ev_rx.recv() => {
                                match event {
                                    IpcEvent::Alert { title, body } => {
                                        let _ = notify_rust::Notification::new()
                                            .summary(&title)
                                            .body(&body)
                                            .show();
                                    }
                                    IpcEvent::TunnelStatusChanged(_) | IpcEvent::MetricsUpdated(_) => {
                                        let snap = ev_facade.snapshot().await;
                                        let online = snap
                                            .tunnels
                                            .iter()
                                            .filter(|t| matches!(t.state, TunnelState::Connected))
                                            .count();
                                        let total: usize = snap
                                            .config
                                            .profiles
                                            .iter()
                                            .map(|p| p.tunnels.len())
                                            .sum();
                                        let mem_text = snap
                                            .metrics
                                            .first()
                                            .map(|m| format!("MEM {:.0}%", m.mem_usage_percent()))
                                            .unwrap_or_else(|| "MEM --".to_string());
                                        let _ = tooltip_tx.send(format!(
                                            "DevTunnelManager | 隧道 {online}/{total} | {mem_text}"
                                        ));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                });

                info!("dtm-daemon background runtime started");

                loop {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {
                            info!("Received Ctrl+C, shutting down daemon...");
                            bg_shutdown.cancel();
                            break;
                        }
                        _ = bg_shutdown.cancelled() => {
                            break;
                        }
                        Some(action) = tray_action_rx.recv() => {
                            match action {
                                TrayAction::StopAllTunnels => {
                                    let _ = bg_facade.handle_request(IpcRequest::StopAllTunnels).await;
                                }
                                TrayAction::SystemWake => {
                                    let wake_facade = bg_facade.clone();
                                    tokio::spawn(async move {
                                        wake_facade.trigger_fast_reconnect().await;
                                    });
                                }
                                TrayAction::Shutdown => {
                                    bg_shutdown.cancel();
                                    break;
                                }
                            }
                        }
                    }
                }

                let _ = ipc_task.await;
                let _ = monitor_task.await;
                let _ = notify_task.await;
                bg_facade.shutdown().await;
            });
        })?;

    if let Err(err) = tray::run_tray_loop(shutdown_token.clone(), tooltip_rx, tray_action_tx) {
        error!(error = %err, "Tray loop exited with error");
        shutdown_token.cancel();
    }

    let _ = bg_thread.join();
    Ok(())
}
