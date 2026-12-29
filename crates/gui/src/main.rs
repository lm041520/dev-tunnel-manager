mod agent_view;
mod app;
mod data_view;
mod fonts;
mod i18n;
mod ipc_client;
mod sync_view;
mod theme;
mod widgets;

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
            .with_decorations(false)
            .with_transparent(true)
            .with_inner_size([1060.0, 680.0])
            .with_min_inner_size([800.0, 500.0])
            .with_title(APP_NAME),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            fonts::install_fonts(&cc.egui_ctx);
            let initial_palette = theme::Palette::light();
            theme::apply_theme(&cc.egui_ctx, &initial_palette);
            Ok(Box::new(app::DtmGuiApp::new(cc.egui_ctx.clone())))
        }),
    )
    .map_err(|err| anyhow::anyhow!("eframe error: {err}"))?;

    Ok(())
}
