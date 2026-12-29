mod ipc_server;

use anyhow::Result;
use dtm_common::paths::AppPaths;
use dtm_common::SINGLE_INSTANCE_ID;
use dtm_core::CoreFacade;
use single_instance::SingleInstance;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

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

    // Keep Tokio worker count small to minimize idle resident memory.
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    rt.block_on(async move {
        let server_token = shutdown_token.clone();
        let server_facade = facade.clone();
        let ipc_task = tokio::spawn(async move {
            if let Err(err) = ipc_server::run_ipc_server(server_facade, server_token).await {
                error!(error = %err, "IPC server terminated with error");
            }
        });
        let monitor_task = facade.spawn_monitor_loop(shutdown_token.clone());

        info!("dtm-daemon started; press Ctrl+C to exit");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("Received Ctrl+C, shutting down daemon...");
                shutdown_token.cancel();
            }
            _ = shutdown_token.cancelled() => {
                info!("Shutdown requested via IPC");
            }
        }

        let _ = ipc_task.await;
        let _ = monitor_task.await;
        facade.shutdown().await;
    });

    Ok(())
}
