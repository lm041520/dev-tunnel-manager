use dtm_common::config::ThemeMode;
use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_subtle: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub is_dark: bool,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(17, 19, 24),
            bg_sidebar: Color32::from_rgb(21, 24, 31),
            bg_card: Color32::from_rgb(27, 31, 40),
            bg_card_hover: Color32::from_rgb(33, 38, 49),
            bg_subtle: Color32::from_rgb(35, 40, 52),
            border: Color32::from_rgb(43, 49, 63),
            border_strong: Color32::from_rgb(62, 70, 89),
            text_primary: Color32::from_rgb(237, 240, 246),
            text_secondary: Color32::from_rgb(163, 172, 191),
            text_muted: Color32::from_rgb(112, 121, 140),
            accent: Color32::from_rgb(99, 132, 248),
            accent_soft: Color32::from_rgba_unmultiplied(99, 132, 248, 32),
            success: Color32::from_rgb(52, 211, 153),
            warning: Color32::from_rgb(251, 191, 36),
            danger: Color32::from_rgb(248, 113, 113),
            is_dark: true,
        }
    }

    pub fn light() -> Self {
        Self {
            bg_canvas: Color32::from_rgb(246, 247, 250),
            bg_sidebar: Color32::from_rgb(251, 252, 254),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_card_hover: Color32::from_rgb(249, 250, 253),
            bg_subtle: Color32::from_rgb(239, 242, 248),
            border: Color32::from_rgb(226, 230, 238),
            border_strong: Color32::from_rgb(198, 205, 218),
            text_primary: Color32::from_rgb(17, 24, 39),
            text_secondary: Color32::from_rgb(75, 85, 99),
            text_muted: Color32::from_rgb(138, 148, 166),
            accent: Color32::from_rgb(79, 70, 229),
            accent_soft: Color32::from_rgba_unmultiplied(79, 70, 229, 22),
            success: Color32::from_rgb(16, 185, 129),
            warning: Color32::from_rgb(217, 119, 6),
            danger: Color32::from_rgb(225, 29, 72),
            is_dark: false,
        }
    }

    pub fn for_mode(mode: ThemeMode, ctx: &egui::Context) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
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

    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);

    v.widgets.noninteractive.bg_fill = p.bg_card;
    v.widgets.noninteractive.weak_bg_fill = p.bg_subtle;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_secondary);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    v.widgets.inactive.bg_fill = p.bg_subtle;
    v.widgets.inactive.weak_bg_fill = p.bg_subtle;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(6);

    v.widgets.hovered.bg_fill = p.bg_card_hover;
    v.widgets.hovered.weak_bg_fill = p.bg_card_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.hovered.corner_radius = CornerRadius::same(6);

    v.widgets.active.bg_fill = p.accent_soft;
    v.widgets.active.weak_bg_fill = p.accent_soft;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.active.corner_radius = CornerRadius::same(6);

    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 90 } else { 24 }),
    };

    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.indent = 16.0;

    ctx.set_style(style);
}
