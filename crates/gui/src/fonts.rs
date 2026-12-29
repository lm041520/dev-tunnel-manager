use std::path::Path;

use egui::{FontData, FontDefinitions, FontFamily};
use tracing::{info, warn};

/// Dynamically loads an OS-provided CJK font at runtime (never embeds large fonts via `include_bytes!`).
pub fn install_system_cjk_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ]
    };

    for path_str in candidates {
        let path = Path::new(path_str);
        if path.exists() {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let mut fonts = FontDefinitions::default();
                    fonts.font_data.insert(
                        "system_cjk".to_owned(),
                        FontData::from_owned(bytes).into(),
                    );
                    fonts
                        .families
                        .entry(FontFamily::Proportional)
                        .or_default()
                        .insert(0, "system_cjk".to_owned());
                    fonts
                        .families
                        .entry(FontFamily::Monospace)
                        .or_default()
                        .push("system_cjk".to_owned());
                    ctx.set_fonts(fonts);
                    info!(font = path_str, "Loaded system CJK font dynamically");
                    return;
                }
                Err(err) => {
                    warn!(font = path_str, error = %err, "Failed to read system CJK font");
                }
            }
        }
    }

    warn!("No system CJK font found; falling back to egui default fonts");
}
