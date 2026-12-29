use chrono::{DateTime, Utc};
use egui::{Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use crate::theme::Palette;

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
}

pub fn subtle_card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
}

/// Renders a refined translucent pill badge with a colored status dot.
pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28);
    let border = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 72);
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.0, color);
                ui.label(RichText::new(text).size(11.5).color(color).strong());
            });
        });
}

/// Renders a subtle monospace tag (e.g. `-L`, `PG`, port numbers).
pub fn mono_tag(ui: &mut Ui, text: &str, p: &Palette) {
    Frame::new()
        .fill(p.bg_subtle)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .monospace()
                    .size(11.5)
                    .color(p.text_secondary),
            );
        });
}

/// Renders a sleek rounded progress bar (6px tall).
pub fn slim_progress_bar(ui: &mut Ui, ratio: f32, fill: Color32, p: &Palette) {
    let clamped = ratio.clamp(0.0, 1.0);
    let desired = Vec2::new(ui.available_width().max(40.0), 6.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), p.bg_subtle);
    if clamped > 0.0 {
        let fill_rect = Rect::from_min_size(
            rect.min,
            Vec2::new((rect.width() * clamped).max(4.0), rect.height()),
        );
        painter.rect_filled(fill_rect, CornerRadius::same(3), fill);
    }
}

/// Draws a lightweight anti-aliased sparkline with a soft translucent area fill.
pub fn sparkline(ui: &mut Ui, values: &[f32], max_val: f32, color: Color32, height: f32, p: &Palette) {
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();

    // Subtle baseline grid
    let grid_stroke = Stroke::new(0.5_f32, p.border);
    painter.line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        grid_stroke,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        grid_stroke,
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
            let y = rect.bottom() - norm * (rect.height() - 4.0) - 2.0;
            Pos2::new(x, y)
        })
        .collect();

    // Soft translucent fill under curve (rendered as vertical thin strips for crispness in glow)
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

    painter.add(egui::Shape::line(pts, Stroke::new(1.75_f32, color)));
}

pub fn accent_button(ui: &mut Ui, label: &str, p: &Palette) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE).size(12.5).strong())
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6)),
    )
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
