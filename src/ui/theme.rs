//! Colours of engines and statuses.

use egui::Color32;

use crate::docker::status::EngineStatus;
use crate::engines::EngineId;

/// Brand-inspired accent colour of an engine.
pub fn engine_color(id: EngineId) -> Color32 {
    match id {
        EngineId::Postgres => Color32::from_rgb(0x33, 0x67, 0x91),
        EngineId::MariaDb => Color32::from_rgb(0xC0, 0x76, 0x5A),
        EngineId::MySql => Color32::from_rgb(0x00, 0x75, 0x8F),
        EngineId::MsSql => Color32::from_rgb(0xCC, 0x29, 0x27),
        EngineId::Firebird => Color32::from_rgb(0xF2, 0x6B, 0x1D),
        EngineId::InterBase => Color32::from_rgb(0x8E, 0x44, 0xAD),
        EngineId::Sqlite => Color32::from_rgb(0x0F, 0x80, 0xCC),
        EngineId::MongoDb => Color32::from_rgb(0x00, 0xA3, 0x5C),
        EngineId::Redis => Color32::from_rgb(0xDC, 0x38, 0x2C),
    }
}

/// Draws the badge of an engine in `rect`: a rounded tile with a gradient
/// from a lighter to a darker shade of the engine colour, a soft shadow, a
/// light edge on top, a small database cylinder and the monogram. Drawn
/// shapes only, so it is the same on every system and needs no image files
/// or third-party logos.
pub fn paint_engine_badge(painter: &egui::Painter, rect: egui::Rect, id: EngineId) {
    use egui::{vec2, CornerRadius, Pos2, Rect, Shape, Stroke};

    let size = rect.height();
    let radius = CornerRadius::same((size * 0.24).round() as u8);
    let base = engine_color(id);
    let top = lerp_color(base, Color32::WHITE, 0.22);
    let bottom = lerp_color(base, Color32::BLACK, 0.22);

    // Shadow under the tile.
    painter.rect_filled(
        rect.translate(vec2(0.0, size * 0.04)),
        radius,
        Color32::from_black_alpha(70),
    );
    // Gradient: the whole rounded tile, clipped to one row at a time, so
    // the corners stay round.
    let rows = size.ceil() as usize;
    for row in 0..rows {
        let y0 = rect.top() + row as f32;
        let band = Rect::from_min_max(
            Pos2::new(rect.left(), y0),
            Pos2::new(rect.right(), (y0 + 1.0).min(rect.bottom())),
        );
        let t = row as f32 / (rows.max(2) - 1) as f32;
        painter
            .with_clip_rect(band.intersect(painter.clip_rect()))
            .rect_filled(rect, radius, lerp_color(top, bottom, t));
    }
    // Light edge along the top half.
    let upper = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.center().y));
    painter
        .with_clip_rect(upper.intersect(painter.clip_rect()))
        .rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0, Color32::from_white_alpha(60)),
            egui::StrokeKind::Inside,
        );

    // Small cylinder in the lower right corner.
    let faint = Color32::from_white_alpha(70);
    let w = size * 0.10;
    let h = size * 0.12;
    let c = Pos2::new(rect.right() - size * 0.17, rect.bottom() - size * 0.2);
    let rim = vec2(w, w * 0.38);
    painter.add(Shape::ellipse_filled(c + vec2(0.0, h * 0.5), rim, faint));
    painter.rect_filled(
        Rect::from_center_size(c, vec2(w * 2.0, h)),
        CornerRadius::ZERO,
        faint,
    );
    painter.add(Shape::ellipse_filled(
        c - vec2(0.0, h * 0.5),
        rim,
        lerp_color(faint, Color32::WHITE, 0.4),
    ));

    // Monogram, a bit up and left to leave room for the cylinder.
    painter.text(
        rect.center() - vec2(size * 0.07, size * 0.08),
        egui::Align2::CENTER_CENTER,
        engine_monogram(id),
        egui::FontId::proportional(size * 0.37),
        Color32::WHITE,
    );
}

/// Mix of `a` and `b`: `t` = 0 gives `a`, 1 gives `b`.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Short monogram drawn in the engine badge.
pub fn engine_monogram(id: EngineId) -> &'static str {
    match id {
        EngineId::Postgres => "PG",
        EngineId::MariaDb => "Ma",
        EngineId::MySql => "My",
        EngineId::MsSql => "MS",
        EngineId::Firebird => "FB",
        EngineId::InterBase => "IB",
        EngineId::Sqlite => "SL",
        EngineId::MongoDb => "Mo",
        EngineId::Redis => "Re",
    }
}

pub fn status_color(status: EngineStatus, dark: bool) -> Color32 {
    match (status, dark) {
        (EngineStatus::NotCreated, _) => Color32::from_rgb(0x8A, 0x8F, 0x98),
        (EngineStatus::Stopped, true) => Color32::from_rgb(0x9A, 0xA5, 0xB8),
        (EngineStatus::Stopped, false) => Color32::from_rgb(0x5A, 0x65, 0x78),
        (EngineStatus::Starting, true) => Color32::from_rgb(0xF5, 0xB7, 0x31),
        (EngineStatus::Starting, false) => Color32::from_rgb(0xB0, 0x76, 0x00),
        (EngineStatus::Healthy, true) => Color32::from_rgb(0x4C, 0xC9, 0x6A),
        (EngineStatus::Healthy, false) => Color32::from_rgb(0x1E, 0x8E, 0x3E),
        (EngineStatus::Running, true) => Color32::from_rgb(0x4F, 0xC3, 0xC9),
        (EngineStatus::Running, false) => Color32::from_rgb(0x0B, 0x7A, 0x80),
        (EngineStatus::Error, true) => Color32::from_rgb(0xF0, 0x5D, 0x5D),
        (EngineStatus::Error, false) => Color32::from_rgb(0xC6, 0x28, 0x28),
        (EngineStatus::LicenseRequired, true) => Color32::from_rgb(0xF2, 0x8C, 0x38),
        (EngineStatus::LicenseRequired, false) => Color32::from_rgb(0xB3, 0x50, 0x00),
    }
}

pub const OK_COLOR: Color32 = Color32::from_rgb(0x3D, 0xB8, 0x5C);
pub const ERROR_COLOR: Color32 = Color32::from_rgb(0xE0, 0x4F, 0x4F);
pub const WARNING_COLOR: Color32 = Color32::from_rgb(0xE6, 0xA2, 0x17);
/// Colour of the main action outside the cards ("Add database").
pub const ACCENT_COLOR: Color32 = Color32::from_rgb(0x1F, 0x6F, 0xC5);

/// Spacing and shapes shared by the light and dark themes.
pub fn apply_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.window_margin = egui::Margin::same(14);
        style.visuals.window_corner_radius = egui::CornerRadius::same(10);
        style.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
        style.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
        style.visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
    });
}
