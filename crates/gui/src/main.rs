mod app;
mod fonts;
mod ipc_client;

use anyhow::Result;
use dtm_common::APP_NAME;
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 680.0])
            .with_min_inner_size([760.0, 480.0])
            .with_title(APP_NAME),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            fonts::install_system_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(app::DtmGuiApp::new(cc.egui_ctx.clone())))
        }),
    )
    .map_err(|err| anyhow::anyhow!("eframe error: {err}"))?;

    Ok(())
}
