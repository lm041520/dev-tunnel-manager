use dtm_common::config::ThemeMode;
use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Style, Visuals};

/// Curated Nordic Studio (Light) and Obsidian Bento (Dark) semantic palettes.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_hover: Color32,
    pub bg_subtle: Color32,
    pub bg_nav_active: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub primary_bg: Color32,
    pub primary_fg: Color32,
    pub accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub card_shadow: Shadow,
    pub is_dark: bool,
}

impl Palette {
    /// Nordic Studio Light — warm alabaster canvas, frosted warm-stone sidebar,
    /// pure white elevated cards with soft diffused shadows.
    pub fn light() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(245, 244, 240),   // #F5F4F0 warm alabaster
            bg_sidebar: Color32::from_rgb(235, 234, 229),  // #EBEAE5 warm stone
            bg_card: Color32::from_rgb(255, 255, 255),     // pure crisp white
            bg_hover: Color32::from_rgb(242, 241, 236),
            bg_subtle: Color32::from_rgb(240, 239, 234),   // #F0EFEA
            bg_nav_active: Color32::from_rgb(255, 255, 255),
            border: Color32::from_rgba_unmultiplied(24, 24, 27, 18),
            border_strong: Color32::from_rgba_unmultiplied(24, 24, 27, 38),
            text_primary: Color32::from_rgb(24, 24, 27),   // #18181B
            text_secondary: Color32::from_rgb(87, 87, 95), // #57575F
            text_muted: Color32::from_rgb(148, 148, 158),  // #94949E
            primary_bg: Color32::from_rgb(24, 24, 27),     // obsidian CTA
            primary_fg: Color32::from_rgb(250, 250, 249),
            accent: Color32::from_rgb(79, 108, 245),
            success: Color32::from_rgb(16, 185, 129),
            warning: Color32::from_rgb(217, 119, 6),
            danger: Color32::from_rgb(225, 29, 72),
            card_shadow: Shadow {
                offset: [0, 3],
                blur: 14,
                spread: 0,
                color: Color32::from_black_alpha(13),
            },
            is_dark: false,
        }
    }

    /// Obsidian Bento Dark — deep obsidian canvas with crisp dark elevated cards.
    pub fn dark() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(10, 12, 18),
            bg_sidebar: Color32::from_rgb(13, 15, 22),
            bg_card: Color32::from_rgb(20, 23, 33),
            bg_hover: Color32::from_rgb(28, 32, 45),
            bg_subtle: Color32::from_rgb(26, 30, 42),
            bg_nav_active: Color32::from_rgba_unmultiplied(99, 132, 248, 34),
            border: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            text_primary: Color32::from_rgb(244, 246, 251),
            text_secondary: Color32::from_rgb(154, 164, 184),
            text_muted: Color32::from_rgb(95, 105, 126),
            primary_bg: Color32::from_rgb(99, 132, 248),
            primary_fg: Color32::from_rgb(255, 255, 255),
            accent: Color32::from_rgb(99, 132, 248),
            success: Color32::from_rgb(16, 185, 129),
            warning: Color32::from_rgb(245, 158, 11),
            danger: Color32::from_rgb(244, 63, 94),
            card_shadow: Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(70),
            },
            is_dark: true,
        }
    }

    pub fn for_mode(mode: ThemeMode, ctx: &egui::Context) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::System => {
                if ctx.style().visuals.dark_mode {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, p: &Palette) {
    let mut style = Style::default();
    let mut v = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    v.panel_fill = p.bg_canvas;
    v.window_fill = p.bg_card;
    v.faint_bg_color = p.bg_subtle;
    v.extreme_bg_color = p.bg_sidebar;
    v.override_text_color = Some(p.text_primary);
    v.hyperlink_color = p.accent;

    v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 32);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);

    v.widgets.noninteractive.bg_fill = p.bg_card;
    v.widgets.noninteractive.weak_bg_fill = p.bg_subtle;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_secondary);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    v.widgets.inactive.bg_fill = p.bg_subtle;
    v.widgets.inactive.weak_bg_fill = p.bg_subtle;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = p.bg_hover;
    v.widgets.hovered.weak_bg_fill = p.bg_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);

    v.widgets.active.bg_fill = p.bg_hover;
    v.widgets.active.weak_bg_fill = p.bg_hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.active.corner_radius = CornerRadius::same(8);

    v.window_corner_radius = CornerRadius::same(14);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_shadow = Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 130 } else { 26 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 90 } else { 18 }),
    };

    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(11.0, 6.0);
    style.spacing.window_margin = Margin::same(18);
    style.spacing.indent = 16.0;

    ctx.set_style(style);
}
