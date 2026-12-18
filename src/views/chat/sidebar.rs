use chrono::{DateTime, Local};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Key, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::app::{CMD_KEY_PREFIX, KilnApp};
use crate::theme::{Palette, TEXT_LG, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold};
use crate::types::AppView;
use crate::widgets::{
    Icon, ghost_button, icon_button, meter_bar_colored, paint_icon, primary_button,
};

fn short_gpu_label(full: &str) -> String {
    let cleaned = full
        .replace("NVIDIA GeForce ", "")
        .replace("NVIDIA ", "")
        .replace(" Laptop GPU", "")
        .replace(" GPU", "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "GPU".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn bucket_for_timestamp(updated_at_ms: i64, today: chrono::NaiveDate) -> usize {
    let Some(dt_utc) = DateTime::from_timestamp_millis(updated_at_ms) else {
        return 2;
    };
    let date = dt_utc.with_timezone(&Local).date_naive();
    let days = (today - date).num_days();
    if days <= 0 {
        0
    } else if days == 1 {
        1
    } else {
        2
    }
}

pub fn render_sidebar(ui: &mut Ui, app: &mut KilnApp, p: Palette) {
    // Aligned 48px sidebar header
    egui::TopBottomPanel::top("sidebar_header")
        .exact_height(48.0)
        .frame(
            Frame::new()
                .fill(p.bg_sidebar)
                .inner_margin(Margin::symmetric(14, 0)),
        )
        .show_separator_line(true)
        .show_inside(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("Conversations")
                        .font(font_semibold(TEXT_LG))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "+ New", true, p)
                        .on_hover_text(format!("New conversation ({CMD_KEY_PREFIX}N)"))
                        .clicked()
                    {
                        app.create_conversation(None);
                    }
                });
            });
        });

    // Pinned bottom GPU memory footer
    egui::TopBottomPanel::bottom("sidebar_gpu_footer")
        .frame(
            Frame::new()
                .fill(p.bg_rail)
                .inner_margin(Margin::symmetric(14, 11)),
        )
        .show_separator_line(true)
        .show_inside(ui, |ui| {
            ui.set_width(ui.available_width());
            let used = app.displayed_vram_gb();
            let total = app.state.hardware.vram_gb.max(1.0);
            let gpu_short = short_gpu_label(&app.state.hardware.gpu_name);
            let resp = ui
                .vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&gpu_short)
                                .font(font_mono(TEXT_XS))
                                .color(p.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{used:.1} / {total:.1} GB"))
                                    .font(font_mono(TEXT_XS))
                                    .color(p.text_muted),
                            );
                        });
                    });
                    ui.add_space(6.0);
                    meter_bar_colored(ui, used / total, None, 4.0, p);
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open model library");

            if resp.clicked() {
                app.view = AppView::Models;
            }
        });

    // Search + scrollable conversation list
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(p.bg_sidebar)
                .inner_margin(Margin::same(0)),
        )
        .show_inside(ui, |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 12,
                    right: 12,
                    top: 10,
                    bottom: 6,
                })
                .show(ui, |ui| {
                    Frame::new()
                        .fill(p.bg_canvas)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(9, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ic_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_icon(ui.painter(), ic_rect, Icon::Search, p.text_muted);
                                ui.add_space(2.0);
                                let has_q = !app.chat_search.is_empty();
                                let clear_reserve = if has_q { 22.0 } else { 0.0 };
                                ui.add_sized(
                                    Vec2::new(
                                        (ui.available_width() - clear_reserve).max(60.0),
                                        20.0,
                                    ),
                                    TextEdit::singleline(&mut app.chat_search)
                                        .hint_text("Search chats & messages...")
                                        .font(font_sans(TEXT_SM))
                                        .frame(false),
                                );
                                if has_q
                                    && icon_button(ui, Icon::Close, 18.0, false, p.text_muted, p)
                                        .on_hover_text("Clear search")
                                        .clicked()
                                {
                                    app.chat_search.clear();
                                }
                            });
                        });
                });

            ScrollArea::vertical()
                .id_salt("sidebar_conv_list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            let q = app.chat_search.trim().to_lowercase();
                            let today = Local::now().date_naive();

                            let mut groups: [(&str, Vec<usize>); 3] = [
                                ("Today", Vec::new()),
                                ("Yesterday", Vec::new()),
                                ("Earlier", Vec::new()),
                            ];

                            for (idx, conv) in app.state.conversations.iter().enumerate() {
                                if !q.is_empty() {
                                    let title_hit = conv.title.to_lowercase().contains(&q);
                                    let msg_hit = !title_hit
                                        && conv
                                            .messages
                                            .iter()
                                            .any(|m| m.content.to_lowercase().contains(&q));
                                    if !title_hit && !msg_hit {
                                        continue;
                                    }
                                }
                                let bucket = bucket_for_timestamp(conv.updated_at_ms, today);
                                groups[bucket].1.push(idx);
                            }

                            let mut select_id: Option<String> = None;
                            let mut ask_delete_id: Option<String> = None;
                            let mut confirm_delete_id: Option<String> = None;
                            let mut cancel_delete = false;
                            let mut start_rename: Option<(String, String)> = None;
                            let mut commit_rename: Option<(String, String)> = None;
                            let mut cancel_rename = false;

                            let pointer_pos = ui.input(|i| i.pointer.hover_pos());

                            for (label, indices) in groups {
                                if indices.is_empty() {
                                    continue;
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(label)
                                            .font(font_semibold(TEXT_XS))
                                            .color(p.text_muted),
                                    );
                                });
                                ui.add_space(4.0);

                                for idx in indices {
                                    let conv = &app.state.conversations[idx];
                                    let is_active = conv.id == app.state.active_conversation_id;
                                    let is_renaming =
                                        app.renaming_conv_id.as_deref() == Some(conv.id.as_str());
                                    let is_confirming_del = app.confirm_delete_conv_id.as_deref()
                                        == Some(conv.id.as_str());

                                    if is_renaming {
                                        let resp = ui.add_sized(
                                            Vec2::new(ui.available_width(), 32.0),
                                            TextEdit::singleline(&mut app.rename_buffer)
                                                .font(font_sans(TEXT_SM)),
                                        );
                                        if app.rename_needs_focus {
                                            resp.request_focus();
                                            app.rename_needs_focus = false;
                                        }
                                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                                            cancel_rename = true;
                                        } else if resp.lost_focus()
                                            || ui.input(|i| i.key_pressed(Key::Enter))
                                        {
                                            commit_rename =
                                                Some((conv.id.clone(), app.rename_buffer.clone()));
                                        }
                                        continue;
                                    }

                                    if is_confirming_del {
                                        if ui.input(|i| i.key_pressed(Key::Escape)) {
                                            cancel_delete = true;
                                        }
                                        Frame::new()
                                            .fill(p.status_err_tint)
                                            .stroke(Stroke::new(1.0_f32, p.status_err))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(10, 7))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new("Delete chat?")
                                                            .font(font_semibold(TEXT_XS))
                                                            .color(p.status_err),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ghost_button(
                                                                ui,
                                                                "Cancel",
                                                                p.text_secondary,
                                                                p,
                                                            )
                                                            .clicked()
                                                            {
                                                                cancel_delete = true;
                                                            }
                                                            if ghost_button(
                                                                ui,
                                                                "Delete",
                                                                p.status_err,
                                                                p,
                                                            )
                                                            .clicked()
                                                            {
                                                                confirm_delete_id =
                                                                    Some(conv.id.clone());
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(2.0);
                                        continue;
                                    }

                                    let model_name = app
                                        .state
                                        .models
                                        .iter()
                                        .find(|m| m.id == conv.model_id)
                                        .map(|m| m.name.as_str())
                                        .unwrap_or(conv.model_id.as_str());

                                    let row_w = ui.available_width();
                                    let row_rect_id =
                                        ui.make_persistent_id(("conv_row_r", &conv.id));
                                    let prev_rect = ui
                                        .ctx()
                                        .data(|d| d.get_temp::<Rect>(row_rect_id))
                                        .unwrap_or(Rect::NOTHING);
                                    let row_hovered =
                                        pointer_pos.is_some_and(|pos| prev_rect.contains(pos));
                                    let show_actions = row_hovered || is_active;

                                    let row_bg = if is_active {
                                        p.bg_surface
                                    } else if row_hovered {
                                        p.bg_surface.gamma_multiply(0.55)
                                    } else {
                                        Color32::TRANSPARENT
                                    };

                                    let frame_resp = Frame::new()
                                        .fill(row_bg)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin {
                                            left: 11,
                                            right: 6,
                                            top: 7,
                                            bottom: 7,
                                        })
                                        .show(ui, |ui| {
                                            ui.set_width((row_w - 17.0).max(80.0));
                                            ui.horizontal(|ui| {
                                                let actions_reserve =
                                                    if show_actions { 54.0 } else { 0.0 };
                                                let text_w = (ui.available_width()
                                                    - actions_reserve)
                                                    .max(80.0);

                                                let click_resp = ui
                                                    .allocate_ui_with_layout(
                                                        Vec2::new(text_w, 34.0),
                                                        Layout::top_down(Align::LEFT),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.y = 2.0;
                                                            let title_col = if is_active {
                                                                p.text_primary
                                                            } else {
                                                                p.text_secondary
                                                            };
                                                            let title_font = if is_active {
                                                                font_semibold(TEXT_SM)
                                                            } else {
                                                                font_sans(TEXT_SM)
                                                            };
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&conv.title)
                                                                        .font(title_font)
                                                                        .color(title_col),
                                                                )
                                                                .truncate(),
                                                            );
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(model_name)
                                                                        .font(font_mono(TEXT_XS))
                                                                        .color(p.text_muted),
                                                                )
                                                                .truncate(),
                                                            );
                                                        },
                                                    )
                                                    .response
                                                    .interact(Sense::click())
                                                    .on_hover_cursor(
                                                        egui::CursorIcon::PointingHand,
                                                    );

                                                if click_resp.clicked() {
                                                    select_id = Some(conv.id.clone());
                                                }

                                                if show_actions {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 2.0;
                                                            if icon_button(
                                                                ui,
                                                                Icon::Trash,
                                                                24.0,
                                                                false,
                                                                p.text_muted,
                                                                p,
                                                            )
                                                            .on_hover_text("Delete conversation")
                                                            .clicked()
                                                            {
                                                                ask_delete_id =
                                                                    Some(conv.id.clone());
                                                            }
                                                            if icon_button(
                                                                ui,
                                                                Icon::Edit,
                                                                24.0,
                                                                false,
                                                                p.text_muted,
                                                                p,
                                                            )
                                                            .on_hover_text("Rename conversation")
                                                            .clicked()
                                                            {
                                                                start_rename = Some((
                                                                    conv.id.clone(),
                                                                    conv.title.clone(),
                                                                ));
                                                            }
                                                        },
                                                    );
                                                }
                                            });
                                        })
                                        .response;

                                    ui.ctx()
                                        .data_mut(|d| d.insert_temp(row_rect_id, frame_resp.rect));

                                    if is_active {
                                        let r = frame_resp.rect;
                                        let bar = Rect::from_min_max(
                                            Pos2::new(r.left() + 1.0, r.top() + 8.0),
                                            Pos2::new(r.left() + 3.5, r.bottom() - 8.0),
                                        );
                                        ui.painter().rect_filled(
                                            bar,
                                            CornerRadius::same(2),
                                            p.accent,
                                        );
                                    }

                                    ui.add_space(2.0);
                                }
                            }

                            if cancel_rename {
                                app.renaming_conv_id = None;
                            } else if let Some((id, title)) = commit_rename {
                                app.rename_conversation(&id, &title);
                                app.renaming_conv_id = None;
                            }
                            if let Some((id, title)) = start_rename {
                                app.renaming_conv_id = Some(id);
                                app.rename_buffer = title;
                                app.rename_needs_focus = true;
                                app.confirm_delete_conv_id = None;
                            }
                            if cancel_delete {
                                app.confirm_delete_conv_id = None;
                            }
                            if let Some(id) = ask_delete_id {
                                app.confirm_delete_conv_id = Some(id);
                                app.renaming_conv_id = None;
                            }
                            if let Some(id) = confirm_delete_id {
                                app.delete_conversation(&id);
                            }
                            if let Some(id) = select_id {
                                app.state.active_conversation_id = id;
                                app.editing_msg_id = None;
                                app.confirm_delete_conv_id = None;
                                app.scroll_to_bottom_once = true;
                                app.mark_dirty();
                            }
                        });
                });
        });
}
