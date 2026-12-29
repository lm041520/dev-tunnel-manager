use chrono::{DateTime, Utc};
use dtm_common::config::ServiceKind;
use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2,
};

use crate::fonts::bold_family;
use crate::theme::Palette;

/// Helper to create real Bold `RichText` using our loaded native Bold font family.
pub fn bold_text(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .family(bold_family())
        .size(size)
        .color(color)
}

/// Elevated Nordic Bento card with diffused soft shadow and barely-there hairline border.
pub fn bento_card(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(
            1.0_f32,
            if p.is_dark {
                p.border
            } else {
                Color32::from_rgba_unmultiplied(24, 24, 27, 11)
            },
        ))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .shadow(p.card_shadow)
}

/// Elevated container for grouped lists (rows draw their own inner padding and hairlines).
pub fn grouped_list_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(0))
        .shadow(p.card_shadow)
}

pub fn subtle_card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
}

/// Draws a 1px hairline horizontal divider.
pub fn hairline_divider(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, p.border),
    );
}

/// Renders a vivid rounded-square colored service badge (Apple / Nordic Studio signature).
pub fn service_badge(ui: &mut Ui, service: ServiceKind) {
    let (bg, code) = match service {
        ServiceKind::Postgres => (Color32::from_rgb(37, 99, 235), "PG"),     // Royal Blue
        ServiceKind::Redis => (Color32::from_rgb(225, 29, 72), "RD"),        // Coral Red
        ServiceKind::Neo4jBolt => (Color32::from_rgb(13, 148, 136), "N4"),   // Teal
        ServiceKind::Neo4jHttp => (Color32::from_rgb(99, 102, 241), "UI"),   // Indigo
        ServiceKind::Socks5 => (Color32::from_rgb(14, 165, 233), "S5"),      // Sky
        ServiceKind::Custom => (Color32::from_rgb(71, 85, 105), "SV"),       // Slate
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(11), bg);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        code,
        egui::FontId::new(12.5, bold_family()),
        Color32::WHITE,
    );
}

/// Renders an animated Apple-style capsule toggle switch (38x21px).
pub fn toggle_switch(ui: &mut Ui, on: bool, p: &Palette) -> Response {
    let desired_size = Vec2::new(38.0, 21.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, Sense::click());
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, on);
        let radius = rect.height() * 0.5;

        let track_color = if on {
            p.success
        } else if response.hovered() {
            Color32::from_rgb(198, 198, 204)
        } else if p.is_dark {
            Color32::from_rgb(52, 56, 68)
        } else {
            Color32::from_rgb(216, 215, 210)
        };

        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius as u8), track_color);

        let knob_radius = radius - 2.5;
        let cx = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = Pos2::new(cx, rect.center().y);
        ui.painter().circle_filled(
            Pos2::new(center.x, center.y + 0.8),
            knob_radius,
            Color32::from_black_alpha(25),
        );
        ui.painter()
            .circle_filled(center, knob_radius, Color32::WHITE);
    }
    response
}

/// Primary obsidian/accent button.
pub fn primary_button(ui: &mut Ui, icon: &str, label: &str, p: &Palette) -> Response {
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon}  {label}")
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(p.primary_fg).size(12.5).strong())
            .fill(p.primary_bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8)),
    )
}

/// Soft secondary button on warm stone surface.
pub fn soft_button(ui: &mut Ui, icon: &str, label: &str, color: Color32, p: &Palette) -> Response {
    let text = if icon.is_empty() {
        label.to_string()
    } else {
        format!("{icon}  {label}")
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(color).size(12.5))
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8)),
    )
}

/// Ghost button without border until hovered.
pub fn ghost_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(color).size(12.5))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(7)),
    )
}

/// Refined translucent pill badge with colored dot.
pub fn status_pill(ui: &mut Ui, text: &str, color: Color32, p: &Palette) {
    let bg = if color == p.text_muted {
        p.bg_subtle
    } else {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), if p.is_dark { 30 } else { 22 })
    };
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 2.8, color);
                ui.label(RichText::new(text).size(11.0).color(color).strong());
            });
        });
}

/// Subtle monospace tag.
pub fn mono_tag(ui: &mut Ui, text: &str, p: &Palette) {
    Frame::new()
        .fill(p.bg_subtle)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .monospace()
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });
}

/// Refined Nordic/shadcn-style full-width text input with crisp border and comfortable padding.
pub fn styled_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    monospace: bool,
    p: &Palette,
) -> Response {
    let mut edit = egui::TextEdit::singleline(value)
        .hint_text(RichText::new(hint).color(p.text_muted).size(12.0))
        .margin(Margin::symmetric(10, 7))
        .desired_width(ui.available_width())
        .frame(false);
    if monospace {
        edit = edit.font(egui::TextStyle::Monospace);
    }

    let mut inner_resp = None;
    Frame::new()
        .fill(if p.is_dark { p.bg_subtle } else { p.bg_canvas })
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(8))
        .show(ui, |ui| {
            inner_resp = Some(ui.add(edit));
        });
    inner_resp.unwrap()
}

/// Sleek segmented option pill for form selectors (replaces raw ComboBox / checkboxes).
pub fn segment_pill(ui: &mut Ui, label: &str, selected: bool, p: &Palette) -> Response {
    let (fill, fg, stroke) = if selected {
        (p.primary_bg, p.primary_fg, Stroke::NONE)
    } else {
        (p.bg_subtle, p.text_secondary, Stroke::new(1.0_f32, p.border))
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(fg))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(7)),
    )
}

/// Sleek 6px pill progress bar.
pub fn slim_progress_bar(ui: &mut Ui, ratio: f32, fill: Color32, p: &Palette) {
    let clamped = ratio.clamp(0.0, 1.0);
    let desired = Vec2::new(ui.available_width().max(40.0), 6.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), p.bg_subtle);
    if clamped > 0.0 {
        let fill_rect = Rect::from_min_size(
            rect.min,
            Vec2::new((rect.width() * clamped).max(5.0), rect.height()),
        );
        painter.rect_filled(fill_rect, CornerRadius::same(3), fill);
    }
}

/// Smooth anti-aliased sparkline with soft pastel area fill.
pub fn sparkline(
    ui: &mut Ui,
    values: &[f32],
    max_val: f32,
    color: Color32,
    height: f32,
    p: &Palette,
) {
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();

    painter.line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(0.6_f32, p.border),
    );

    if values.len() < 2 {
        return;
    }

    let denom = max_val.max(1.0);
    let step_x = rect.width() / (values.len() - 1) as f32;
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, &val)| {
            let x = rect.left() + i as f32 * step_x;
            let norm = (val / denom).clamp(0.0, 1.0);
            let y = rect.bottom() - norm * (rect.height() - 6.0) - 3.0;
            Pos2::new(x, y)
        })
        .collect();

    let fill_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    for w in pts.windows(2) {
        let poly = vec![
            w[0],
            w[1],
            Pos2::new(w[1].x, rect.bottom()),
            Pos2::new(w[0].x, rect.bottom()),
        ];
        painter.add(egui::Shape::convex_polygon(poly, fill_color, Stroke::NONE));
    }

    painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, color)));
}

pub fn format_rate(bps: u64) -> String {
    if bps >= 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{:.1} KB/s", bps as f64 / 1024.0)
    } else {
        format!("{bps} B/s")
    }
}

pub fn format_uptime(since: Option<DateTime<Utc>>) -> String {
    let Some(start) = since else {
        return "--".to_string();
    };
    let secs = (Utc::now() - start).num_seconds().max(0);
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
