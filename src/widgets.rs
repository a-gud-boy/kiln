use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{Palette, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold};
use crate::types::ThemeMode;

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Chat,
    Models,
    Server,
    Backend,
    Sidebar,
    Sliders,
    Plus,
    Search,
    Attach,
    Send,
    Stop,
    Copy,
    Check,
    Refresh,
    Trash,
    Edit,
    Close,
    Sun,
    Moon,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Spark,
    ArrowRight,
    Folder,
    Download,
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.105).clamp(1.25, 1.85), color);
    let thin = Stroke::new((s * 0.09).clamp(1.15, 1.55), color);
    let p = |nx: f32, ny: f32| Pos2::new(c.x + nx * s * 0.5, c.y + ny * s * 0.5);

    match icon {
        Icon::Chat => {
            let box_r = Rect::from_min_max(p(-0.78, -0.68), p(0.78, 0.48));
            painter.rect_stroke(box_r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            // Tail
            painter.line_segment([p(-0.42, 0.44), p(-0.52, 0.80)], stroke);
            painter.line_segment([p(-0.52, 0.80), p(-0.08, 0.44)], stroke);
            // Two subtle text lines inside
            painter.line_segment([p(-0.40, -0.22), p(0.40, -0.22)], thin);
            painter.line_segment([p(-0.40, 0.08), p(0.14, 0.08)], thin);
        }
        Icon::Models => {
            // Isometric cube
            let top = p(0.0, -0.82);
            let tr = p(0.72, -0.40);
            let br = p(0.72, 0.40);
            let bot = p(0.0, 0.82);
            let bl = p(-0.72, 0.40);
            let tl = p(-0.72, -0.40);
            let mid = p(0.0, 0.02);
            painter.add(Shape::closed_line(vec![top, tr, br, bot, bl, tl], stroke));
            painter.line_segment([tl, mid], thin);
            painter.line_segment([tr, mid], thin);
            painter.line_segment([mid, bot], thin);
        }
        Icon::Server => {
            let top_box = Rect::from_min_max(p(-0.78, -0.72), p(0.78, -0.08));
            let bot_box = Rect::from_min_max(p(-0.78, 0.08), p(0.78, 0.72));
            painter.rect_stroke(top_box, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.rect_stroke(bot_box, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.circle_filled(p(-0.46, -0.40), s * 0.075, color);
            painter.circle_filled(p(-0.46, 0.40), s * 0.075, color);
            painter.line_segment([p(-0.14, -0.40), p(0.48, -0.40)], thin);
            painter.line_segment([p(-0.14, 0.40), p(0.48, 0.40)], thin);
        }
        Icon::Backend => {
            // Precision node/plug matrix (3 connected hubs)
            painter.circle_stroke(p(0.0, -0.52), s * 0.16, stroke);
            painter.circle_stroke(p(-0.56, 0.46), s * 0.16, stroke);
            painter.circle_stroke(p(0.56, 0.46), s * 0.16, stroke);
            painter.line_segment([p(-0.14, -0.26), p(-0.44, 0.22)], thin);
            painter.line_segment([p(0.14, -0.26), p(0.44, 0.22)], thin);
            painter.line_segment([p(-0.28, 0.46), p(0.28, 0.46)], thin);
        }
        Icon::Sidebar => {
            let outer = Rect::from_min_max(p(-0.78, -0.66), p(0.78, 0.66));
            painter.rect_stroke(outer, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.line_segment([p(-0.22, -0.62), p(-0.22, 0.62)], stroke);
        }
        Icon::Sliders => {
            for (y, knob_x) in [(-0.34, -0.22), (0.34, 0.24)] {
                painter.line_segment([p(-0.74, y), p(knob_x - 0.20, y)], thin);
                painter.line_segment([p(knob_x + 0.20, y), p(0.74, y)], thin);
                painter.circle_filled(p(knob_x, y), s * 0.13, color);
            }
        }
        Icon::Plus => {
            painter.line_segment([p(0.0, -0.58), p(0.0, 0.58)], stroke);
            painter.line_segment([p(-0.58, 0.0), p(0.58, 0.0)], stroke);
        }
        Icon::Search => {
            painter.circle_stroke(p(-0.14, -0.14), s * 0.27, stroke);
            painter.line_segment([p(0.24, 0.24), p(0.68, 0.68)], stroke);
        }
        Icon::Attach => {
            // Minimal geometric clip
            let pts = vec![
                p(0.42, -0.26),
                p(-0.22, 0.38),
                p(-0.48, 0.12),
                p(0.16, -0.52),
                p(0.52, -0.52),
                p(0.64, -0.14),
                p(-0.08, 0.58),
                p(-0.54, 0.58),
            ];
            painter.add(Shape::line(pts, thin));
        }
        Icon::Send => {
            // Upward arrow
            painter.line_segment([p(0.0, 0.54), p(0.0, -0.50)], stroke);
            painter.line_segment([p(-0.44, -0.06), p(0.0, -0.52)], stroke);
            painter.line_segment([p(0.44, -0.06), p(0.0, -0.52)], stroke);
        }
        Icon::Stop => {
            let sq = Rect::from_min_max(p(-0.46, -0.46), p(0.46, 0.46));
            painter.rect_filled(sq, CornerRadius::same(2), color);
        }
        Icon::Copy => {
            let front = Rect::from_min_max(p(-0.24, -0.24), p(0.68, 0.68));
            painter.rect_stroke(front, CornerRadius::same(2), thin, StrokeKind::Inside);
            painter.line_segment([p(-0.68, 0.24), p(-0.68, -0.68)], thin);
            painter.line_segment([p(-0.68, -0.68), p(0.24, -0.68)], thin);
            painter.line_segment([p(0.24, -0.68), p(0.24, -0.42)], thin);
            painter.line_segment([p(-0.68, 0.24), p(-0.42, 0.24)], thin);
        }
        Icon::Check => {
            painter.line_segment([p(-0.56, 0.04), p(-0.14, 0.46)], stroke);
            painter.line_segment([p(-0.14, 0.46), p(0.60, -0.42)], stroke);
        }
        Icon::Refresh => {
            let segs = 14;
            let r = s * 0.34;
            let mut pts = Vec::with_capacity(segs + 1);
            for i in 0..=segs {
                let a = -0.35 + (i as f32 / segs as f32) * 5.1;
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(Shape::line(pts, thin));
            // Arrow head near top-right
            let tip = Pos2::new(c.x + (-0.35_f32).cos() * r, c.y + (-0.35_f32).sin() * r);
            painter.line_segment([tip, Pos2::new(tip.x - s * 0.22, tip.y - s * 0.06)], thin);
            painter.line_segment([tip, Pos2::new(tip.x + s * 0.04, tip.y - s * 0.24)], thin);
        }
        Icon::Trash => {
            painter.line_segment([p(-0.64, -0.44), p(0.64, -0.44)], thin);
            painter.line_segment([p(-0.24, -0.68), p(0.24, -0.68)], thin);
            painter.line_segment([p(-0.24, -0.68), p(-0.24, -0.44)], thin);
            painter.line_segment([p(0.24, -0.68), p(0.24, -0.44)], thin);
            let body = Rect::from_min_max(p(-0.48, -0.44), p(0.48, 0.68));
            painter.rect_stroke(body, CornerRadius::same(2), thin, StrokeKind::Inside);
            painter.line_segment([p(-0.16, -0.14), p(-0.16, 0.40)], thin);
            painter.line_segment([p(0.16, -0.14), p(0.16, 0.40)], thin);
        }
        Icon::Edit => {
            painter.line_segment([p(-0.54, 0.54), p(0.32, -0.56)], thin);
            painter.line_segment([p(-0.20, 0.56), p(0.56, -0.28)], thin);
            painter.line_segment([p(0.32, -0.56), p(0.56, -0.28)], thin);
            painter.line_segment([p(-0.54, 0.54), p(-0.64, 0.66)], thin);
            painter.line_segment([p(-0.20, 0.56), p(-0.64, 0.66)], thin);
        }
        Icon::Close => {
            painter.line_segment([p(-0.46, -0.46), p(0.46, 0.46)], stroke);
            painter.line_segment([p(0.46, -0.46), p(-0.46, 0.46)], stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.21, stroke);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let r1 = s * 0.32;
                let r2 = s * 0.44;
                painter.line_segment(
                    [
                        Pos2::new(c.x + a.cos() * r1, c.y + a.sin() * r1),
                        Pos2::new(c.x + a.cos() * r2, c.y + a.sin() * r2),
                    ],
                    thin,
                );
            }
        }
        Icon::Moon => {
            // Crisp crescent using outer arc + inner arc
            let segs = 16;
            let r_out = s * 0.36;
            let mut pts = Vec::with_capacity(segs * 2);
            for i in 0..=segs {
                let a = 0.55 + (i as f32 / segs as f32) * 4.5;
                pts.push(Pos2::new(c.x + a.cos() * r_out, c.y + a.sin() * r_out));
            }
            let c2 = Pos2::new(c.x + s * 0.16, c.y - s * 0.10);
            let r_in = s * 0.27;
            for i in (0..=segs).rev() {
                let a = 0.85 + (i as f32 / segs as f32) * 3.8;
                pts.push(Pos2::new(c2.x + a.cos() * r_in, c2.y + a.sin() * r_in));
            }
            painter.add(Shape::closed_line(pts, thin));
        }
        Icon::ChevronDown => {
            painter.line_segment([p(-0.44, -0.18), p(0.0, 0.28)], stroke);
            painter.line_segment([p(0.0, 0.28), p(0.44, -0.18)], stroke);
        }
        Icon::ChevronUp => {
            painter.line_segment([p(-0.44, 0.20), p(0.0, -0.26)], stroke);
            painter.line_segment([p(0.0, -0.26), p(0.44, 0.20)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([p(-0.18, -0.44), p(0.28, 0.0)], stroke);
            painter.line_segment([p(0.28, 0.0), p(-0.18, 0.44)], stroke);
        }
        Icon::Spark => {
            // Precision 4-point diamond spark
            let pts = vec![
                p(0.0, -0.72),
                p(0.20, -0.20),
                p(0.72, 0.0),
                p(0.20, 0.20),
                p(0.0, 0.72),
                p(-0.20, 0.20),
                p(-0.72, 0.0),
                p(-0.20, -0.20),
            ];
            painter.add(Shape::closed_line(pts, thin));
            painter.circle_filled(c, s * 0.07, color);
        }
        Icon::ArrowRight => {
            painter.line_segment([p(-0.54, 0.0), p(0.48, 0.0)], stroke);
            painter.line_segment([p(0.06, -0.42), p(0.50, 0.0)], stroke);
            painter.line_segment([p(0.06, 0.42), p(0.50, 0.0)], stroke);
        }
        Icon::Folder => {
            let pts = vec![
                p(-0.74, -0.52),
                p(-0.16, -0.52),
                p(0.04, -0.30),
                p(0.74, -0.30),
                p(0.74, 0.56),
                p(-0.74, 0.56),
            ];
            painter.add(Shape::closed_line(pts, thin));
        }
        Icon::Download => {
            painter.line_segment([p(0.0, -0.56), p(0.0, 0.28)], stroke);
            painter.line_segment([p(-0.34, -0.06), p(0.0, 0.30)], stroke);
            painter.line_segment([p(0.34, -0.06), p(0.0, 0.30)], stroke);
            painter.line_segment([p(-0.62, 0.32), p(-0.62, 0.62)], thin);
            painter.line_segment([p(-0.62, 0.62), p(0.62, 0.62)], thin);
            painter.line_segment([p(0.62, 0.62), p(0.62, 0.32)], thin);
        }
    }
}

/// Sculpted Kiln emblem tile matching the Stoneware & Pyrometer instrument identity.
pub fn draw_kiln_glyph(ui: &mut Ui, size: f32, p: Palette, _theme: ThemeMode) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();

    let fill = if resp.hovered() {
        p.bg_subtle
    } else {
        p.bg_surface
    };
    let border = if resp.hovered() {
        p.accent_border
    } else {
        p.border_strong
    };

    painter.rect(
        rect,
        CornerRadius::same((size * 0.24).round() as u8),
        fill,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let sx = rect.width() / 32.0;
    let sy = rect.height() / 32.0;
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + x * sx, rect.top() + y * sy);

    let fg = p.accent;
    painter.rect_filled(Rect::from_min_max(pt(8.8, 8.2), pt(12.2, 23.8)), 0.0, fg);

    let arm_top = [pt(17.8, 8.2), pt(21.8, 8.2), pt(15.0, 16.0), pt(12.0, 16.0)];
    painter.add(Shape::convex_polygon(arm_top.to_vec(), fg, Stroke::NONE));

    let arm_bot = [
        pt(12.0, 15.6),
        pt(15.2, 15.6),
        pt(22.2, 23.8),
        pt(18.1, 23.8),
    ];
    painter.add(Shape::convex_polygon(arm_bot.to_vec(), fg, Stroke::NONE));

    painter.rect_filled(
        Rect::from_min_max(pt(22.4, 20.6), pt(25.4, 23.8)),
        CornerRadius::same(1),
        p.text_primary,
    );

    resp
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    active: bool,
    color: Color32,
    p: Palette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();

    let bg = if active {
        p.accent_tint
    } else if resp.is_pointer_button_down_on() {
        p.bg_hover
    } else if resp.hovered() {
        p.bg_subtle
    } else {
        Color32::TRANSPARENT
    };

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(7), bg);
    }
    if active {
        painter.rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(1.0_f32, p.accent_border),
            StrokeKind::Inside,
        );
    }

    let icon_col = if active {
        p.accent
    } else if resp.hovered() {
        p.text_primary
    } else {
        color
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.56));
    paint_icon(painter, icon_rect, icon, icon_col);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!("{icon:?}"),
        )
    });
    resp
}

pub fn status_dot(ui: &mut Ui, color: Color32, halo: bool) {
    let size = if halo { 12.0 } else { 8.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    if halo {
        painter.circle_filled(rect.center(), 5.5, color.gamma_multiply(0.22));
    }
    painter.circle_filled(rect.center(), 3.2, color);
}

pub fn pill_badge(
    ui: &mut Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Option<Color32>,
    mono: bool,
) {
    let stroke = border
        .map(|c| Stroke::new(1.0_f32, c))
        .unwrap_or(Stroke::NONE);
    Frame::new()
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            let font = if mono {
                font_mono(TEXT_XS)
            } else {
                font_semibold(TEXT_XS)
            };
            ui.label(RichText::new(text).font(font).color(fg));
        });
}

pub fn surface_frame(p: Palette) -> Frame {
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(18))
}

pub fn h_divider(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool, p: Palette) -> Response {
    primary_button_sized(ui, label, enabled, Vec2::new(0.0, 32.0), p)
}

pub fn primary_button_wide(ui: &mut Ui, label: &str, enabled: bool, p: Palette) -> Response {
    let w = ui.available_width().max(80.0);
    primary_button_sized(ui, label, enabled, Vec2::new(w, 34.0), p)
}

pub fn primary_pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    enabled: bool,
    p: Palette,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let fg = if enabled {
            p.accent_contrast
        } else {
            p.text_secondary.gamma_multiply(0.75)
        };
        let font = font_semibold(TEXT_SM);
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
        let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
        let w = (galley.size().x + icon_w + 26.0).max(74.0);
        let h = 32.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        let resp = if enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        };
        let fill = if !enabled {
            p.bg_subtle
        } else if resp.is_pointer_button_down_on() || resp.hovered() {
            p.accent_hover
        } else {
            p.accent
        };
        if enabled {
            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
        } else {
            ui.painter().rect(
                rect,
                CornerRadius::same(16),
                fill,
                Stroke::new(1.0_f32, p.border_strong),
                StrokeKind::Inside,
            );
        }

        let content_w = galley.size().x + icon_w;
        let start_x = rect.center().x - content_w * 0.5;
        let text_pos = Pos2::new(start_x, rect.center().y - galley.size().y * 0.5);
        let text_w = galley.size().x;
        ui.painter().galley(text_pos, galley, fg);

        if let Some(ic) = icon {
            let ic_center = Pos2::new(start_x + text_w + 12.0, rect.center().y);
            let ic_rect = Rect::from_center_size(ic_center, Vec2::splat(13.0));
            paint_icon(ui.painter(), ic_rect, ic, fg);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        resp
    })
    .inner
}

fn primary_button_sized(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    min_size: Vec2,
    p: Palette,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        ui.scope(|ui| {
            let fill = if enabled { p.accent } else { p.bg_subtle };
            let fg = if enabled {
                p.accent_contrast
            } else {
                p.text_muted
            };
            let v = &mut ui.visuals_mut().widgets;
            v.inactive.weak_bg_fill = fill;
            v.inactive.bg_fill = fill;
            v.inactive.bg_stroke = Stroke::NONE;
            v.hovered.weak_bg_fill = p.accent_hover;
            v.hovered.bg_fill = p.accent_hover;
            v.hovered.bg_stroke = Stroke::NONE;
            v.active.weak_bg_fill = p.accent_hover;
            v.active.bg_fill = p.accent_hover;
            v.active.bg_stroke = Stroke::NONE;

            let btn =
                egui::Button::new(RichText::new(label).font(font_semibold(TEXT_SM)).color(fg))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(min_size);
            ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner
    })
    .inner
}

pub fn secondary_button(ui: &mut Ui, label: &str, enabled: bool, p: Palette) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let btn = egui::Button::new(RichText::new(label).font(font_sans(TEXT_SM)).color(
            if enabled {
                p.text_primary
            } else {
                p.text_muted
            },
        ))
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0_f32, p.border_strong))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
        ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

pub fn ghost_button(ui: &mut Ui, label: &str, color: Color32, p: Palette) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
        let v = &mut ui.visuals_mut().widgets;
        v.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.inactive.bg_fill = Color32::TRANSPARENT;
        v.inactive.bg_stroke = Stroke::NONE;
        v.hovered.weak_bg_fill = p.bg_subtle;
        v.hovered.bg_fill = p.bg_subtle;
        v.hovered.bg_stroke = Stroke::NONE;
        v.active.weak_bg_fill = p.bg_hover;
        v.active.bg_fill = p.bg_hover;
        v.active.bg_stroke = Stroke::NONE;

        let btn = egui::Button::new(RichText::new(label).font(font_sans(TEXT_SM)).color(color))
            .corner_radius(CornerRadius::same(6))
            .min_size(Vec2::new(0.0, 26.0));
        ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

pub fn ghost_icon_label_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    color: Color32,
    p: Palette,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_sans(TEXT_XS), Color32::WHITE);
    let w = galley.size().x + 28.0;
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.bg_subtle);
    }
    let col = if resp.hovered() {
        p.text_primary
    } else {
        color
    };
    let ic_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        Vec2::splat(12.0),
    );
    paint_icon(ui.painter(), ic_rect, icon, col);
    ui.painter().galley(
        Pos2::new(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        col,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    resp
}

/// Precision instrument slider with thin track, Pyrometer Gold active fill, and solid thumb.
pub fn kiln_slider_f32(
    ui: &mut Ui,
    val: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    p: Palette,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);

    let desired = Vec2::new(ui.available_width().max(80.0), 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let thumb_r = 5.8;
    let track_left = rect.left() + thumb_r;
    let track_right = (rect.right() - thumb_r).max(track_left + 1.0);
    let track_w = track_right - track_left;

    let mut changed = false;
    if response.clicked() || response.dragged() {
        response.request_focus();
    }
    if (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
        let raw = min + t * span;
        let snapped = if step > 0.0 {
            ((raw - min) / step).round() * step + min
        } else {
            raw
        }
        .clamp(min, max);
        if (snapped - *val).abs() > 1e-5 {
            *val = snapped;
            changed = true;
            response.mark_changed();
        }
    }

    // Keyboard arrow support when focused
    if response.has_focus() {
        let delta_step = if step > 0.0 { step } else { span * 0.05 };
        let left = ui
            .input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown));
        let right =
            ui.input(|i| i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp));
        if left || right {
            let dir = if right { 1.0 } else { -1.0 };
            let next = (*val + dir * delta_step).clamp(min, max);
            if (next - *val).abs() > 1e-5 {
                *val = next;
                changed = true;
                response.mark_changed();
            }
        }
    }

    let t = ((*val - min) / span).clamp(0.0, 1.0);
    let cy = rect.center().y;
    let knob_x = track_left + t * track_w;

    let painter = ui.painter();
    let rail = Rect::from_min_max(
        Pos2::new(track_left, cy - 1.5),
        Pos2::new(track_right, cy + 1.5),
    );
    painter.rect_filled(rail, CornerRadius::same(2), p.border_strong);

    let active = Rect::from_min_max(Pos2::new(track_left, cy - 1.5), Pos2::new(knob_x, cy + 1.5));
    painter.rect_filled(active, CornerRadius::same(2), p.accent);

    if response.hovered() || response.dragged() || response.has_focus() {
        painter.circle_filled(
            Pos2::new(knob_x, cy),
            thumb_r + 3.0,
            p.accent.gamma_multiply(0.24),
        );
    }
    let knob_col = if response.hovered() || response.dragged() || response.has_focus() {
        p.accent_hover
    } else {
        p.accent
    };
    painter.circle(
        Pos2::new(knob_x, cy),
        thumb_r,
        knob_col,
        Stroke::new(1.5_f32, p.bg_sidebar),
    );
    response.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*val), ""));
    changed
}

pub fn kiln_slider_u32(
    ui: &mut Ui,
    val: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    step: u32,
    p: Palette,
) -> bool {
    let mut f = *val as f32;
    let changed = kiln_slider_f32(
        ui,
        &mut f,
        (*range.start() as f32)..=(*range.end() as f32),
        step as f32,
        p,
    );
    if changed {
        let next = (f.round() as u32).clamp(*range.start(), *range.end());
        if next != *val {
            *val = next;
            return true;
        }
    }
    false
}

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    options: &[(T, &str)],
    selected: &mut T,
    full_width: bool,
    mono: bool,
    p: Palette,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(p.bg_code)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            let count = options.len().max(1) as f32;
            let each_w = if full_width {
                ((ui.available_width() - 2.0 * (count - 1.0)) / count).max(48.0)
            } else {
                0.0
            };
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for &(val, label) in options {
                    let is_sel = *selected == val;
                    let font = if mono {
                        font_mono(TEXT_XS)
                    } else if is_sel {
                        font_semibold(TEXT_SM)
                    } else {
                        font_sans(TEXT_SM)
                    };
                    let text_col = if is_sel { p.accent } else { p.text_secondary };
                    let fill = if is_sel {
                        p.bg_subtle
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if is_sel {
                        Stroke::new(1.0_f32, p.border_strong)
                    } else {
                        Stroke::NONE
                    };
                    let btn = egui::Button::new(RichText::new(label).font(font).color(text_col))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(each_w, 26.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !is_sel
                    {
                        *selected = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn toggle_switch(ui: &mut Ui, on: &mut bool, p: Palette) -> Response {
    let desired = Vec2::new(36.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
    let bg = if *on { p.accent } else { p.bg_subtle };
    let stroke_col = if *on { p.accent } else { p.border_strong };
    let radius = (rect.height() * 0.5) as u8;
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        bg,
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    let thumb_x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), how_on);
    let center = Pos2::new(thumb_x, rect.center().y);
    let thumb_col = if *on {
        p.accent_contrast
    } else {
        p.text_primary
    };
    ui.painter().circle_filled(center, 7.0, thumb_col);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, "")
    });
    response
}

#[allow(dead_code)]
pub fn meter_bar(ui: &mut Ui, ratio: f32, p: Palette) {
    meter_bar_colored(ui, ratio, None, 4.0, p);
}

pub fn meter_bar_colored(
    ui: &mut Ui,
    ratio: f32,
    override_color: Option<Color32>,
    height: f32,
    p: Palette,
) {
    let clamped = ratio.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(24.0), height),
        Sense::hover(),
    );
    let rad = (height * 0.5).ceil() as u8;
    ui.painter()
        .rect_filled(rect, CornerRadius::same(rad), p.bg_subtle);
    if clamped > 0.0 {
        let fill_col = override_color.unwrap_or(if clamped > 0.92 {
            p.status_err
        } else if clamped > 0.78 {
            p.accent
        } else {
            p.status_ok
        });
        let fill_rect = Rect::from_min_size(
            rect.min,
            Vec2::new((rect.width() * clamped).max(height), rect.height()),
        );
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(rad), fill_col);
    }
}

/// Vertical thermal VRAM fuel gauge for the 56px Kiln navigation rail.
pub fn vertical_vram_gauge(ui: &mut Ui, ratio: f32, p: Palette) -> Response {
    let clamped = ratio.clamp(0.0, 1.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(18.0, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let track = Rect::from_center_size(rect.center(), Vec2::new(5.0, 32.0));
    ui.painter()
        .rect_filled(track, CornerRadius::same(3), p.bg_subtle);

    if clamped > 0.0 {
        let fill_col = if clamped > 0.92 {
            p.status_err
        } else if clamped > 0.72 {
            p.accent
        } else {
            p.status_ok
        };
        let fill_h = (track.height() * clamped).max(4.0);
        let fill_rect =
            Rect::from_min_max(Pos2::new(track.left(), track.bottom() - fill_h), track.max);
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(3), fill_col);
    }
    resp
}

pub fn sparkline(
    ui: &mut Ui,
    points: &[(f32, &str)],
    max_hint: f32,
    line_color: Color32,
    p: Palette,
) {
    let height = 112.0;
    let width = ui.available_width().max(180.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();

    let pad_x = 6.0;
    let pad_y = 12.0;
    let left = rect.left() + pad_x;
    let right = rect.right() - pad_x;
    let top = rect.top() + pad_y;
    let bottom = rect.bottom() - pad_y;
    let mid_y = (top + bottom) * 0.5;

    // Baseline + subtle dashed mid-line
    painter.line_segment(
        [Pos2::new(left, bottom), Pos2::new(right, bottom)],
        Stroke::new(1.0_f32, p.border),
    );
    let mut x = left;
    while x < right {
        let x2 = (x + 3.0).min(right);
        painter.line_segment(
            [Pos2::new(x, mid_y), Pos2::new(x2, mid_y)],
            Stroke::new(1.0_f32, p.border),
        );
        x += 8.0;
    }

    if !points.is_empty() {
        let max_val = points
            .iter()
            .map(|(v, _)| *v)
            .fold(max_hint.max(1.0), f32::max)
            * 1.12;

        let mut pts = Vec::with_capacity(points.len());
        for (i, &(v, _)) in points.iter().enumerate() {
            let t = if points.len() == 1 {
                0.5
            } else {
                i as f32 / (points.len() - 1) as f32
            };
            let px = egui::lerp(left..=right, t);
            let py = bottom - ((v.max(0.0) / max_val).clamp(0.0, 1.0) * (bottom - top));
            pts.push(Pos2::new(px, py));
        }

        let area_fill =
            Color32::from_rgba_unmultiplied(line_color.r(), line_color.g(), line_color.b(), 28);

        if pts.len() >= 2 {
            for w in pts.windows(2) {
                let poly = vec![
                    Pos2::new(w[0].x, bottom),
                    w[0],
                    w[1],
                    Pos2::new(w[1].x, bottom),
                ];
                painter.add(Shape::convex_polygon(poly, area_fill, Stroke::NONE));
            }
            let last = *pts.last().expect("non-empty");
            painter.add(Shape::line(pts, Stroke::new(2.0_f32, line_color)));
            painter.circle_filled(last, 6.5, line_color.gamma_multiply(0.22));
            painter.circle_filled(last, 3.4, line_color);
        } else if let Some(&only) = pts.first() {
            painter.circle_filled(only, 6.5, line_color.gamma_multiply(0.22));
            painter.circle_filled(only, 3.4, line_color);
        }
    }

    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(points.first().map(|(_, l)| *l).unwrap_or(""))
                .font(font_mono(TEXT_XS))
                .color(p.text_muted),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(points.last().map(|(_, l)| *l).unwrap_or(""))
                    .font(font_mono(TEXT_XS))
                    .color(p.text_muted),
            );
        });
    });
}
