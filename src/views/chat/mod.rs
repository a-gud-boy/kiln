mod inspector;
mod sidebar;
mod stage;

use eframe::egui::{self, CornerRadius, Frame, Margin, Pos2, Rect, Stroke, Vec2};

use crate::app::KilnApp;
use crate::theme::{Palette, TEXT_LG, TEXT_XS, font_sans, font_semibold};
use crate::widgets::{Icon, paint_icon};

pub fn render_chat_view(ctx: &egui::Context, app: &mut KilnApp, p: Palette) {
    let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
    if !dropped_files.is_empty() {
        app.attach_dropped_files(dropped_files, ctx);
    }
    let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

    let win_w = ctx.screen_rect().width();
    let narrow = win_w < 1080.0;
    let show_sidebar = app.sidebar_open;
    let show_inspector = app.inspector_open && (!show_sidebar || !narrow);

    if show_sidebar {
        egui::SidePanel::left("chat_sidebar")
            .exact_width(258.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::same(0)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                sidebar::render_sidebar(ui, app, p);
            });
    }

    if show_inspector {
        egui::SidePanel::right("chat_inspector")
            .exact_width(304.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::same(0)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                inspector::render_inspector(ui, app, p);
            });
    }

    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            stage::render_stage(ui, app, p, show_inspector, narrow);
        });

    if hovering_files {
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("kiln_drop_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .constrain(false)
            .interactable(false)
            .show(ctx, |ui| {
                let painter = ui.painter_at(screen);
                painter.rect_filled(screen, 0.0, p.bg_rail.gamma_multiply(0.76));
                let card = Rect::from_center_size(screen.center(), Vec2::new(360.0, 118.0));
                painter.rect(
                    card,
                    CornerRadius::same(14),
                    p.bg_surface,
                    Stroke::new(1.5_f32, p.accent),
                    egui::StrokeKind::Inside,
                );
                let ic_rect = Rect::from_center_size(
                    Pos2::new(card.center().x, card.center().y - 18.0),
                    Vec2::splat(24.0),
                );
                paint_icon(&painter, ic_rect, Icon::Attach, p.accent);
                painter.text(
                    Pos2::new(card.center().x, card.center().y + 14.0),
                    egui::Align2::CENTER_CENTER,
                    "Drop files to attach",
                    font_semibold(TEXT_LG),
                    p.text_primary,
                );
                painter.text(
                    Pos2::new(card.center().x, card.center().y + 34.0),
                    egui::Align2::CENTER_CENTER,
                    "Text, code, PDF, and image files supported",
                    font_sans(TEXT_XS),
                    p.text_secondary,
                );
            });
    }
}

pub fn format_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
