use std::path::Path;

use egui::{FontData, FontDefinitions, FontFamily};
use tracing::{info, warn};

/// Custom font family name for genuine bold typography (since `egui`'s `.strong()` only tints color).
pub const BOLD_FAMILY: &str = "bold";

pub fn bold_family() -> FontFamily {
    FontFamily::Name(BOLD_FAMILY.into())
}

/// Installs native OS Regular, Bold, and Monospace fonts dynamically alongside Phosphor icons.
/// Never embeds large fonts via `include_bytes!`.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Register Phosphor Regular icon font into Proportional fallback.
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    // 1. Load crisp native Latin + CJK Regular fonts
    let latin_regular = load_first_existing(if cfg!(windows) {
        &[r"C:\Windows\Fonts\segoeui.ttf"]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/SFNS.ttf"]
    } else {
        &["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
    });

    let cjk_regular = load_first_existing(if cfg!(windows) {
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
    });

    // 2. Load real Bold Latin + CJK fonts for genuine editorial weight contrast
    let latin_bold = load_first_existing(if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\seguisb.ttf",
            r"C:\Windows\Fonts\segoeuib.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/SFNS.ttf"]
    } else {
        &["/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"]
    });

    let cjk_bold = load_first_existing(if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msyhbd.ttc",
            r"C:\Windows\Fonts\msyhbd.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/PingFang.ttc"]
    } else {
        &["/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"]
    });

    // 3. Load crisp native Monospace font (Consolas / Cascadia Mono on Windows)
    let mono_regular = load_first_existing(if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\consola.ttf",
            r"C:\Windows\Fonts\CascadiaMono.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/Menlo.ttc"]
    } else {
        &["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]
    });

    let mut prop_chain: Vec<String> = Vec::new();
    let mut bold_chain: Vec<String> = Vec::new();
    let mut mono_chain: Vec<String> = Vec::new();

    if let Some((path, bytes)) = latin_regular {
        info!(font = path, "Loaded native Latin regular font");
        fonts
            .font_data
            .insert("sys_latin_reg".into(), FontData::from_owned(bytes).into());
        prop_chain.push("sys_latin_reg".into());
    }
    if let Some((path, bytes)) = cjk_regular {
        info!(font = path, "Loaded native CJK regular font");
        fonts
            .font_data
            .insert("sys_cjk_reg".into(), FontData::from_owned(bytes).into());
        prop_chain.push("sys_cjk_reg".into());
    } else {
        warn!("No system CJK regular font found");
    }

    if let Some((path, bytes)) = latin_bold {
        info!(font = path, "Loaded native Latin bold font");
        fonts
            .font_data
            .insert("sys_latin_bold".into(), FontData::from_owned(bytes).into());
        bold_chain.push("sys_latin_bold".into());
    }
    if let Some((path, bytes)) = cjk_bold {
        info!(font = path, "Loaded native CJK bold font");
        fonts
            .font_data
            .insert("sys_cjk_bold".into(), FontData::from_owned(bytes).into());
        bold_chain.push("sys_cjk_bold".into());
    }

    if let Some((path, bytes)) = mono_regular {
        info!(font = path, "Loaded native monospace font");
        fonts
            .font_data
            .insert("sys_mono".into(), FontData::from_owned(bytes).into());
        mono_chain.push("sys_mono".into());
    }

    // Optional native emoji fallback (prevents tofu boxes in LLM replies)
    if let Some((path, bytes)) = load_first_existing(if cfg!(windows) {
        &[r"C:\Windows\Fonts\seguiemj.ttf", r"C:\Windows\Fonts\seguisym.ttf"]
    } else {
        &[]
    }) {
        info!(font = path, "Loaded native emoji fallback font");
        fonts
            .font_data
            .insert("sys_emoji".into(), FontData::from_owned(bytes).into());
        prop_chain.push("sys_emoji".into());
    }

    // Preserve Phosphor icons and default fallbacks at the end of each chain.
    let existing_prop = fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .clone();
    prop_chain.extend(existing_prop.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Proportional, prop_chain.clone());

    bold_chain.extend(prop_chain);
    fonts.families.insert(bold_family(), bold_chain);

    let existing_mono = fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .clone();
    mono_chain.extend(existing_mono);
    if fonts.font_data.contains_key("sys_cjk_reg") {
        mono_chain.push("sys_cjk_reg".into());
    }
    fonts.families.insert(FontFamily::Monospace, mono_chain);

    ctx.set_fonts(fonts);
}

fn load_first_existing(candidates: &[&'static str]) -> Option<(&'static str, Vec<u8>)> {
    for &path_str in candidates {
        let path = Path::new(path_str);
        if path.exists() {
            if let Ok(bytes) = std::fs::read(path) {
                return Some((path_str, bytes));
            }
        }
    }
    None
}
