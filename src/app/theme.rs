//! Look and feel: dark, rounded, one violet accent. Plus small shared widgets.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Rect, Response, RichText, Sense,
    Stroke, TextStyle, Vec2,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(14, 15, 20);
pub const PANEL: Color32 = Color32::from_rgb(22, 23, 30);
pub const SURFACE: Color32 = Color32::from_rgb(31, 33, 42);
pub const SURFACE2: Color32 = Color32::from_rgb(42, 44, 56);
pub const BORDER: Color32 = Color32::from_rgb(48, 50, 64);
pub const TEXT: Color32 = Color32::from_rgb(234, 235, 240);
pub const MUTED: Color32 = Color32::from_rgb(140, 144, 162);
pub const ACCENT: Color32 = Color32::from_rgb(124, 92, 255);
pub const ACCENT_HI: Color32 = Color32::from_rgb(146, 120, 255);
pub const RED: Color32 = Color32::from_rgb(239, 68, 68);
pub const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
pub const YELLOW: Color32 = Color32::from_rgb(234, 179, 8);

pub fn apply(ctx: &egui::Context, title_font: Option<Vec<u8>>) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(sf) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
        fonts.font_data.insert("sf".into(), Arc::new(egui::FontData::from_owned(sf)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "sf".into());
    }
    match title_font {
        Some(bytes) => {
            fonts.font_data.insert("title".into(), Arc::new(egui::FontData::from_owned(bytes)));
            fonts.families.insert(FontFamily::Name("title".into()), vec!["title".into()]);
        }
        None => {
            let fallback = fonts.families[&FontFamily::Proportional].clone();
            fonts.families.insert(FontFamily::Name("title".into()), fallback);
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(11.5)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, FontId::proportional(22.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.combo_width = 220.0;
    style.spacing.slider_width = 150.0;
    style.spacing.window_margin = Margin::same(16);

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT_HI;
    v.slider_trailing_fill = true;
    let r = CornerRadius::same(8);
    for (w, fill, stroke) in [
        (&mut v.widgets.noninteractive, PANEL, BORDER),
        (&mut v.widgets.inactive, SURFACE, SURFACE),
        (&mut v.widgets.hovered, SURFACE2, BORDER),
        (&mut v.widgets.active, SURFACE2, ACCENT),
        (&mut v.widgets.open, SURFACE2, BORDER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = r;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    ctx.set_style(style);
}

/// Solid accent button.
pub fn primary(ui: &mut egui::Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .corner_radius(10)
            .min_size(Vec2::new(0.0, 34.0)),
    )
}

/// Quiet button with an outline.
pub fn ghost(ui: &mut egui::Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(10)
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

/// Row of pills, one selected. Returns true when the value changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(BG)
        .corner_radius(12)
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.horizontal(|ui| {
                for (v, label) in options {
                    let on = *value == *v;
                    let b = egui::Button::new(RichText::new(*label).color(if on { Color32::WHITE } else { MUTED }))
                        .fill(if on { SURFACE2 } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(9)
                        .min_size(Vec2::new(0.0, 30.0));
                    if ui.add(b).clicked() && !on {
                        *value = *v;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Section label in side panels.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).color(MUTED).strong());
}

/// Rounded card.
pub fn card() -> egui::Frame {
    egui::Frame::new().fill(SURFACE).corner_radius(12).inner_margin(Margin::same(12))
}

/// Horizontal level meter, `level` 0..1.
pub fn meter(ui: &mut egui::Ui, level: f32, width: f32, active: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4, BG);
    if !active {
        return;
    }
    // Perceptual: -60 dB .. 0 dB.
    let db = 20.0 * level.max(1e-6).log10();
    let x = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let fill = Rect::from_min_size(r.min, Vec2::new(r.width() * x, r.height()));
    let c = if x > 0.92 {
        RED
    } else if x > 0.75 {
        YELLOW
    } else {
        GREEN
    };
    p.rect_filled(fill, 4, c);
}

/// Round icon button (Zoom style), red or neutral, with a caption under it.
pub fn round_button(ui: &mut egui::Ui, icon: &str, caption: &str, on: bool, danger: bool) -> Response {
    let size = Vec2::new(64.0, 58.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let c = rect.center_top() + Vec2::new(0.0, 19.0);
    let bg = if danger {
        RED
    } else if resp.hovered() {
        SURFACE2
    } else {
        SURFACE
    };
    p.circle_filled(c, 18.0, bg);
    let fg = if on || danger { Color32::WHITE } else { RED };
    p.text(c, Align2::CENTER_CENTER, icon, FontId::proportional(16.0), fg);
    if !on && !danger {
        p.line_segment([c + Vec2::new(-10.0, -10.0), c + Vec2::new(10.0, 10.0)], Stroke::new(2.0_f32, RED));
    }
    p.text(rect.center_bottom(), Align2::CENTER_BOTTOM, caption, FontId::proportional(11.0), MUTED);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Is `p` on one of the corners of `r` (where the resize handles are)?
pub fn on_corner(r: egui::Rect, p: egui::Pos2) -> bool {
    [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()]
        .iter()
        .any(|c| c.distance(p) < 14.0)
}

/// Small squares on the corners of a box that can be resized.
pub fn corner_handles(p: &egui::Painter, r: egui::Rect) {
    for c in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
        let h = egui::Rect::from_center_size(c, egui::Vec2::splat(9.0));
        p.rect_filled(h, 2, egui::Color32::WHITE);
        p.rect_stroke(h, 2, egui::Stroke::new(1.0_f32, ACCENT), egui::StrokeKind::Inside);
    }
}

/// Mouse wheel / trackpad scroll over a box grows or shrinks it.
pub fn scroll_scale(ui: &egui::Ui, scale: &mut f32) -> bool {
    let dy = ui.input(|i| i.smooth_scroll_delta.y);
    if dy == 0.0 {
        return false;
    }
    *scale = (*scale * (1.0 + dy * 0.004)).clamp(MIN_SCALE, MAX_SCALE);
    true
}

/// Box width (fraction of the frame) from dragging a corner: the box stays centered.
pub fn corner_scale(frame: egui::Rect, center: egui::Pos2, pointer: egui::Pos2) -> f32 {
    (2.0 * (pointer.x - center.x).abs() / frame.width()).clamp(MIN_SCALE, MAX_SCALE)
}

pub const MIN_SCALE: f32 = 0.08;
pub const MAX_SCALE: f32 = 0.9;
