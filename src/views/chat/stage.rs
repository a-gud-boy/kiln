use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::app::{CMD_KEY_PREFIX, KilnApp};
use crate::backend::ServerLifecycleState;
use crate::markdown::render_markdown;
use crate::theme::{
    Palette, TEXT_BASE, TEXT_HERO, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold,
};
use crate::types::{AppView, MessageRole, ModelStatus};
use crate::widgets::{
    Icon, draw_kiln_glyph, ghost_button, h_divider, icon_button, meter_bar_colored, paint_icon,
    pill_badge, primary_button, primary_pill_button, secondary_button, status_dot,
};

use super::format_int;

pub fn render_stage(
    ui: &mut Ui,
    app: &mut KilnApp,
    p: Palette,
    show_inspector: bool,
    narrow: bool,
) {
    // 1. Sleek 48px Stage Header aligned across the workspace
    egui::TopBottomPanel::top("chat_stage_top_bar")
        .exact_height(48.0)
        .frame(
            Frame::new()
                .fill(p.bg_canvas)
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show_separator_line(true)
        .show_inside(ui, |ui| {
            let bar_w = ui.available_width();
            ui.horizontal_centered(|ui| {
                if icon_button(
                    ui,
                    Icon::Sidebar,
                    30.0,
                    app.sidebar_open,
                    p.text_secondary,
                    p,
                )
                .on_hover_text(format!("Toggle conversations ({CMD_KEY_PREFIX}B)"))
                .clicked()
                {
                    app.sidebar_open = !app.sidebar_open;
                    if app.sidebar_open && narrow {
                        app.inspector_open = false;
                    }
                }

                ui.add_space(4.0);

                // Custom sculpted model selector pill with popup dropdown
                let active_model_info = app.active_model().map(|m| {
                    (
                        m.id.clone(),
                        m.name.clone(),
                        m.quantization.clone(),
                        m.status,
                        m.supports_vision(),
                    )
                });
                let active_id = active_model_info.as_ref().map(|x| x.0.clone());
                let popup_id = ui.make_persistent_id("kiln_model_picker_popup");
                let popup_open = ui.memory(|mem| mem.is_popup_open(popup_id));

                let pill_border = if popup_open {
                    p.accent_border
                } else {
                    p.border_strong
                };
                let pill_resp = Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pill_border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let (dot_col, name_str, quant_str, vision) = match &active_model_info {
                                Some((_, name, quant, st, vis)) => {
                                    let col = match st {
                                        ModelStatus::Loaded => p.status_ok,
                                        ModelStatus::Loading => p.status_warn,
                                        ModelStatus::Idle | ModelStatus::Unknown => p.text_muted,
                                    };
                                    (col, name.as_str(), quant.as_str(), *vis)
                                }
                                None => (p.text_muted, "No model installed", "", false),
                            };
                            status_dot(ui, dot_col, false);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(name_str)
                                        .font(font_semibold(TEXT_SM))
                                        .color(p.text_primary),
                                )
                                .truncate(),
                            )
                            .on_hover_text(name_str);
                            if !quant_str.is_empty() {
                                pill_badge(
                                    ui,
                                    quant_str,
                                    p.text_secondary,
                                    p.bg_subtle,
                                    None,
                                    true,
                                );
                            }
                            if vision {
                                pill_badge(
                                    ui,
                                    "Vision",
                                    p.accent,
                                    p.accent_tint,
                                    Some(p.accent_border),
                                    false,
                                );
                            }
                            let (chev_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                            paint_icon(
                                ui.painter(),
                                chev_rect,
                                if popup_open {
                                    Icon::ChevronUp
                                } else {
                                    Icon::ChevronDown
                                },
                                p.text_muted,
                            );
                        });
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);

                if pill_resp.clicked() {
                    ui.memory_mut(|mem| mem.toggle_popup(popup_id));
                }

                let mut chosen_model: Option<String> = None;
                egui::popup_below_widget(
                    ui,
                    popup_id,
                    &pill_resp,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(310.0);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        if app.state.models.is_empty() {
                            ui.label(
                                RichText::new("No local GGUF models found in ~/models.")
                                    .font(font_sans(TEXT_SM))
                                    .color(p.text_muted),
                            );
                        }
                        for m in &app.state.models {
                            let is_sel = active_id.as_deref() == Some(m.id.as_str());
                            let dot_col = match m.status {
                                ModelStatus::Loaded => p.status_ok,
                                ModelStatus::Loading => p.status_warn,
                                ModelStatus::Idle | ModelStatus::Unknown => p.text_muted,
                            };
                            let row_fill = if is_sel {
                                p.accent_tint
                            } else {
                                Color32::TRANSPARENT
                            };
                            let item_resp = Frame::new()
                                .fill(row_fill)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        status_dot(ui, dot_col, false);
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            ui.label(
                                                RichText::new(&m.name)
                                                    .font(if is_sel {
                                                        font_semibold(TEXT_SM)
                                                    } else {
                                                        font_sans(TEXT_SM)
                                                    })
                                                    .color(if is_sel {
                                                        p.accent
                                                    } else {
                                                        p.text_primary
                                                    }),
                                            );
                                            let mut sub = if m.size_gb > 0.05 {
                                                format!("{}   {:.1} GB", m.quantization, m.size_gb)
                                            } else {
                                                m.quantization.clone()
                                            };
                                            if m.supports_vision() {
                                                sub.push_str("   Vision");
                                            }
                                            ui.label(
                                                RichText::new(sub)
                                                    .font(font_mono(TEXT_XS))
                                                    .color(p.text_muted),
                                            );
                                        });
                                        if m.status == ModelStatus::Loaded {
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    pill_badge(
                                                        ui,
                                                        "Loaded",
                                                        p.status_ok,
                                                        p.status_ok_tint,
                                                        None,
                                                        false,
                                                    );
                                                },
                                            );
                                        }
                                    });
                                })
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);

                            if item_resp.hovered() && !is_sel {
                                ui.painter().rect_filled(
                                    item_resp.rect,
                                    CornerRadius::same(6),
                                    p.bg_subtle.gamma_multiply(0.5),
                                );
                            }
                            if item_resp.clicked() {
                                chosen_model = Some(m.id.clone());
                            }
                        }
                    },
                );

                if let Some(id) = chosen_model {
                    app.select_conversation_model(&id);
                }

                if bar_w >= 710.0 {
                    let live_vram = app.displayed_vram_gb();
                    if live_vram > 0.05 {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{live_vram:.1} / {:.0} GB VRAM",
                                app.state.hardware.vram_gb
                            ))
                            .font(font_mono(TEXT_XS))
                            .color(p.text_muted),
                        );
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn_fill = if show_inspector {
                        p.accent_tint
                    } else {
                        p.bg_surface
                    };
                    let btn_stroke = if show_inspector {
                        p.accent_border
                    } else {
                        p.border_strong
                    };
                    let btn_txt = if show_inspector {
                        p.accent
                    } else {
                        p.text_secondary
                    };
                    let galley = ui.painter().layout_no_wrap(
                        "Parameters".to_owned(),
                        font_sans(TEXT_SM),
                        btn_txt,
                    );
                    let pill_w = galley.size().x + 40.0;
                    let (pill_rect, params_resp) =
                        ui.allocate_exact_size(Vec2::new(pill_w, 30.0), Sense::click());
                    let params_resp = params_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("Toggle inference parameters ({CMD_KEY_PREFIX}I)"));
                    let final_fill = if params_resp.hovered() && !show_inspector {
                        p.bg_subtle
                    } else {
                        btn_fill
                    };
                    ui.painter().rect(
                        pill_rect,
                        CornerRadius::same(8),
                        final_fill,
                        Stroke::new(1.0_f32, btn_stroke),
                        egui::StrokeKind::Inside,
                    );
                    let ic_rect = Rect::from_center_size(
                        Pos2::new(pill_rect.left() + 17.0, pill_rect.center().y),
                        Vec2::splat(14.0),
                    );
                    paint_icon(ui.painter(), ic_rect, Icon::Sliders, btn_txt);
                    ui.painter().galley(
                        Pos2::new(
                            pill_rect.left() + 29.0,
                            pill_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        btn_txt,
                    );

                    if params_resp.clicked() {
                        if show_inspector {
                            app.inspector_open = false;
                        } else {
                            app.inspector_open = true;
                            if narrow {
                                app.sidebar_open = false;
                            }
                        }
                    }

                    ui.add_space(6.0);
                    let has_msgs = app
                        .active_conversation()
                        .is_some_and(|c| !c.messages.is_empty());
                    if has_msgs
                        && icon_button(ui, Icon::Download, 30.0, false, p.text_secondary, p)
                            .on_hover_text("Export conversation as Markdown")
                            .clicked()
                    {
                        app.export_active_conversation_async(ui.ctx());
                    }
                });
            });
        });

    // 2. Sculpted Floating Composer Dock
    egui::TopBottomPanel::bottom("chat_composer_dock")
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin {
            left: 20,
            right: 20,
            top: 6,
            bottom: 16,
        }))
        .show_separator_line(false)
        .show_inside(ui, |ui| {
            let avail = ui.available_width();
            let col_w = avail.min(720.0);
            let pad = ((avail - col_w) * 0.5).max(0.0);

            let composer_id = egui::Id::new("chat_composer_input");
            let is_focused = ui.ctx().memory(|m| m.focused() == Some(composer_id));
            let composer_border = if is_focused {
                p.accent_border
            } else {
                p.border_strong
            };

            ui.horizontal(|ui| {
                ui.add_space(pad);
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, composer_border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin {
                        left: 16,
                        right: 14,
                        top: 12,
                        bottom: 10,
                    })
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width((col_w - 30.0).max(200.0));

                            let bundled_starting = app.state.backend_config.is_bundled()
                                && app.backend_server.state.is_starting();
                            let has_model = app.active_model().is_some();
                            let mut start_server_clicked = false;
                            let mut load_mismatch_id: Option<String> = None;

                            if app.state.backend_config.is_bundled() {
                                match &app.backend_server.state {
                                    ServerLifecycleState::Starting { model_name, .. } => {
                                        ui.horizontal(|ui| {
                                            status_dot(ui, p.status_warn, true);
                                            ui.label(
                                                RichText::new(format!(
                                                    "Loading {model_name} on bundled llama-server..."
                                                ))
                                                .font(font_mono(TEXT_XS))
                                                .color(p.status_warn),
                                            );
                                        });
                                        ui.add_space(6.0);
                                    }
                                    ServerLifecycleState::Failed(err) => {
                                        ui.horizontal_wrapped(|ui| {
                                            status_dot(ui, p.status_err, false);
                                            ui.label(
                                                RichText::new(format!("Server error: {err}"))
                                                    .font(font_sans(TEXT_XS))
                                                    .color(p.status_err),
                                            );
                                            if ghost_button(ui, "Start server", p.accent, p)
                                                .clicked()
                                            {
                                                start_server_clicked = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                    ServerLifecycleState::Stopped => {
                                        ui.horizontal(|ui| {
                                            status_dot(ui, p.text_muted, false);
                                            ui.label(
                                                RichText::new("Bundled server is stopped")
                                                    .font(font_sans(TEXT_XS))
                                                    .color(p.text_muted),
                                            );
                                            if ghost_button(ui, "Start server", p.accent, p)
                                                .clicked()
                                            {
                                                start_server_clicked = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                    ServerLifecycleState::Running { .. } => {
                                        if let Some((want_id, want_name, loaded_name)) =
                                            app.bundled_model_mismatch()
                                        {
                                            ui.horizontal_wrapped(|ui| {
                                                status_dot(ui, p.status_warn, false);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Server is running {loaded_name} (this chat uses {want_name})."
                                                    ))
                                                    .font(font_sans(TEXT_XS))
                                                    .color(p.text_secondary),
                                                );
                                                if ghost_button(
                                                    ui,
                                                    &format!("Load {want_name}"),
                                                    p.accent,
                                                    p,
                                                )
                                                .clicked()
                                                {
                                                    load_mismatch_id = Some(want_id);
                                                }
                                            });
                                            ui.add_space(6.0);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if start_server_clicked {
                                app.start_bundled_server(None);
                            } else if let Some(mid) = load_mismatch_id {
                                app.start_bundled_server(Some(&mid));
                            }

                            if let Some((notice, _)) = &app.attachment_notice {
                                Frame::new()
                                    .fill(p.status_err_tint)
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        p.status_err.gamma_multiply(0.45),
                                    ))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(notice)
                                                .font(font_sans(TEXT_XS))
                                                .color(p.status_err),
                                        );
                                    });
                                ui.add_space(6.0);
                            }

                            if !app.pending_attachments.is_empty() {
                                let mut remove_idx: Option<usize> = None;
                                ui.horizontal_wrapped(|ui| {
                                    for (idx, att) in app.pending_attachments.iter().enumerate() {
                                        Frame::new()
                                            .fill(if att.is_image() {
                                                p.accent_tint
                                            } else {
                                                p.bg_subtle
                                            })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if att.is_image() {
                                                    p.accent_border
                                                } else {
                                                    p.border_strong
                                                },
                                            ))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(8, 3))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 5.0;
                                                    let kb = (att.size_bytes / 1024).max(1);
                                                    let tag = if att.is_image() {
                                                        format!("IMG · {} · {} KB", att.name, kb)
                                                    } else {
                                                        format!("{} · {} KB", att.name, kb)
                                                    };
                                                    ui.label(
                                                        RichText::new(tag)
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.text_primary),
                                                    );
                                                    if icon_button(
                                                        ui,
                                                        Icon::Close,
                                                        16.0,
                                                        false,
                                                        p.text_muted,
                                                        p,
                                                    )
                                                    .clicked()
                                                    {
                                                        remove_idx = Some(idx);
                                                    }
                                                });
                                            });
                                    }
                                });
                                if let Some(idx) = remove_idx {
                                    app.pending_attachments.remove(idx);
                                }
                                ui.add_space(6.0);
                            }

                            let mut trigger_send = false;
                            if is_focused
                                && !app.is_generating
                                && !bundled_starting
                                && has_model
                                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                            {
                                trigger_send = true;
                            }

                            let composer_hint = format!(
                                "Message {}...  (Shift+Enter for newline)",
                                app.active_model()
                                    .map(|m| m.name.as_str())
                                    .unwrap_or("local model")
                            );

                            ScrollArea::vertical()
                                .id_salt("composer_text_scroll")
                                .max_height(96.0)
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        Vec2::new(ui.available_width(), 44.0),
                                        TextEdit::multiline(&mut app.chat_draft)
                                            .id(composer_id)
                                            .hint_text(&composer_hint)
                                            .font(font_sans(TEXT_BASE))
                                            .frame(false)
                                            .desired_rows(2),
                                    );
                                });

                            ui.add_space(8.0);

                            // Bottom composer instrument strip
                            ui.horizontal(|ui| {
                                let picking = app.picking_attachments();
                                if icon_button(ui, Icon::Attach, 28.0, picking, p.text_secondary, p)
                                    .on_hover_text(
                                        "Attach text, code, PDF, or image files (or drag & drop)",
                                    )
                                    .clicked()
                                {
                                    app.pick_attachments_async(ui.ctx());
                                }

                                ui.add_space(4.0);

                                let est_tokens = app.estimated_context_tokens();
                                let max_ctx = app.state.params.context_length.max(1) as usize;
                                let ctx_ratio = (est_tokens as f32 / max_ctx as f32).clamp(0.0, 1.0);
                                ui.allocate_ui(Vec2::new(46.0, 16.0), |ui| {
                                    ui.centered_and_justified(|ui| {
                                        meter_bar_colored(
                                            ui,
                                            ctx_ratio,
                                            if ctx_ratio > 0.85 {
                                                Some(p.status_err)
                                            } else {
                                                Some(p.accent)
                                            },
                                            3.0,
                                            p,
                                        );
                                    });
                                });
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {} ctx",
                                        format_int(est_tokens),
                                        format_int(max_ctx)
                                    ))
                                    .font(font_mono(TEXT_XS))
                                    .color(p.text_muted),
                                );

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if app.is_generating {
                                        if secondary_button(ui, "Stop", true, p)
                                            .on_hover_text("Stop generation (Esc)")
                                            .clicked()
                                        {
                                            app.stop_generation(true);
                                        }
                                    } else {
                                        let can_send = has_model
                                            && !bundled_starting
                                            && (!app.chat_draft.trim().is_empty()
                                                || !app.pending_attachments.is_empty());
                                        let send_lbl = if bundled_starting {
                                            "Loading"
                                        } else {
                                            "Send"
                                        };
                                        if primary_pill_button(
                                            ui,
                                            send_lbl,
                                            (!bundled_starting).then_some(Icon::Send),
                                            can_send,
                                            p,
                                        )
                                        .on_hover_text(if has_model {
                                            "Send message (Enter)"
                                        } else {
                                            "Install or connect a model first"
                                        })
                                        .clicked()
                                        {
                                            trigger_send = true;
                                        }
                                    }
                                });
                            });

                            if trigger_send {
                                app.submit_chat_composer(ui.ctx());
                            }
                        });
                    });
            });
        });

    // 3. Open Reading Stage
    let mut open_models_view = false;
    let mut open_inspector = false;
    let mut regenerate_id: Option<String> = None;
    let mut raise_and_retry: Option<(String, u32)> = None;
    let mut delete_msg_id: Option<String> = None;
    let mut start_edit_msg: Option<(String, String)> = None;
    let mut commit_edit_msg: Option<(String, String)> = None;
    let mut cancel_edit_msg = false;
    let mut toggle_reasoning: Option<(String, bool)> = None;
    let mut copy_action: Option<(String, String)> = None;
    let current_max_tokens = app.state.params.max_tokens;
    let force_scroll_bottom = app.scroll_to_bottom_once;

    let live_summary = if app.is_generating {
        Some(app.live_stream_summary())
    } else {
        None
    };

    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(0)))
        .show_inside(ui, |ui| {
            let stick_bottom = app.is_generating || force_scroll_bottom;
            let pointer_pos = ui.input(|i| i.pointer.hover_pos());

            ScrollArea::vertical()
                .id_salt(("chat_thread_scroll", app.state.active_conversation_id.as_str()))
                .stick_to_bottom(stick_bottom)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let col_w = (avail - 48.0).clamp(320.0, 720.0);
                    let side_pad = ((avail - col_w) * 0.5).max(16.0);

                    ui.add_space(24.0);
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.vertical(|ui| {
                            ui.set_width(col_w);

                            let conv_idx = app.active_conversation_idx();
                            let is_empty = conv_idx
                                .map(|i| app.state.conversations[i].messages.is_empty())
                                .unwrap_or(true);

                            if is_empty {
                                let active_model = app.active_model().cloned();

                                ui.add_space(56.0);
                                let _ = draw_kiln_glyph(ui, 40.0, p, app.state.theme);
                                ui.add_space(16.0);

                                if let Some(m) = active_model {
                                    ui.label(
                                        RichText::new(&m.name)
                                            .font(font_semibold(TEXT_HERO))
                                            .color(p.text_primary),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "Running locally on your machine. Type a prompt below to begin.",
                                        )
                                        .font(font_sans(TEXT_BASE))
                                        .color(p.text_secondary),
                                    );
                                    ui.add_space(14.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        pill_badge(
                                            ui,
                                            &m.quantization,
                                            p.accent,
                                            p.accent_tint,
                                            Some(p.accent_border),
                                            true,
                                        );
                                        if m.size_gb > 0.05 {
                                            pill_badge(
                                                ui,
                                                &format!("{:.1} GB on disk", m.size_gb),
                                                p.text_secondary,
                                                p.bg_surface,
                                                Some(p.border),
                                                true,
                                            );
                                        }
                                        pill_badge(
                                            ui,
                                            &format!(
                                                "{}K context",
                                                app.state.params.context_length / 1024
                                            ),
                                            p.text_secondary,
                                            p.bg_surface,
                                            Some(p.border),
                                            true,
                                        );
                                        if m.supports_vision() {
                                            pill_badge(
                                                ui,
                                                "Vision ready",
                                                p.status_ok,
                                                p.status_ok_tint,
                                                None,
                                                false,
                                            );
                                        }
                                    });
                                } else {
                                    ui.label(
                                        RichText::new("No local models found")
                                            .font(font_semibold(TEXT_HERO))
                                            .color(p.text_primary),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "Place a .gguf file in ~/models or register one from disk in the Model library.",
                                        )
                                        .font(font_sans(TEXT_BASE))
                                        .color(p.text_secondary),
                                    );
                                    ui.add_space(16.0);
                                    if primary_button(ui, "Open model library", true, p).clicked() {
                                        open_models_view = true;
                                    }
                                }
                            } else if let Some(cidx) = conv_idx {
                                let is_gen = app.is_generating;
                                let editing_id = app.editing_msg_id.clone();
                                let messages = &app.state.conversations[cidx].messages;
                                let expanded = &app.expanded_reasoning;
                                let md_cache = &mut app.markdown_cache;
                                let copied_key = &mut app.copied_key;

                                for msg in messages {
                                    let msg_copy_key = format!("msg:{}", msg.id);
                                    let msg_copied = copied_key.as_ref().is_some_and(|(k, t)| {
                                        k == &msg_copy_key
                                            && t.elapsed() < std::time::Duration::from_millis(1500)
                                    });

                                    match msg.role {
                                        MessageRole::User => {
                                            let is_editing =
                                                editing_id.as_deref() == Some(msg.id.as_str());
                                            if is_editing {
                                                if ui.input(|i| i.key_pressed(Key::Escape)) {
                                                    cancel_edit_msg = true;
                                                }
                                                Frame::new()
                                                    .fill(p.bg_surface)
                                                    .stroke(Stroke::new(1.0_f32, p.accent_border))
                                                    .corner_radius(CornerRadius::same(12))
                                                    .inner_margin(Margin::same(12))
                                                    .show(ui, |ui| {
                                                        ui.set_width((col_w - 24.0).max(200.0));
                                                        ui.add_sized(
                                                            Vec2::new(ui.available_width(), 64.0),
                                                            TextEdit::multiline(
                                                                &mut app.edit_msg_buffer,
                                                            )
                                                            .font(font_sans(TEXT_BASE))
                                                            .frame(false)
                                                            .desired_rows(3),
                                                        );
                                                        ui.add_space(8.0);
                                                        ui.horizontal(|ui| {
                                                            ui.with_layout(
                                                                Layout::right_to_left(
                                                                    Align::Center,
                                                                ),
                                                                |ui| {
                                                                    if primary_button(
                                                                        ui,
                                                                        "Save & resend",
                                                                        !app.edit_msg_buffer
                                                                            .trim()
                                                                            .is_empty(),
                                                                        p,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        commit_edit_msg = Some((
                                                                            msg.id.clone(),
                                                                            app.edit_msg_buffer
                                                                                .clone(),
                                                                        ));
                                                                    }
                                                                    if secondary_button(
                                                                        ui, "Cancel", true, p,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        cancel_edit_msg = true;
                                                                    }
                                                                },
                                                            );
                                                        });
                                                    });
                                                ui.add_space(18.0);
                                                continue;
                                            }

                                            let bubble_max_w = (col_w * 0.78).max(240.0);
                                            let msg_top = ui.cursor().top();
                                            let mut bubble_rect = Rect::NOTHING;

                                            let is_simple_user = !msg.content.contains("```")
                                                && !msg.content.contains('\n');
                                            let target_inner_w = if is_simple_user {
                                                let approx_w =
                                                    msg.content.len() as f32 * 8.2 + 24.0;
                                                let mut w = approx_w;
                                                if !msg.attachments.is_empty() {
                                                    let att_w: f32 = msg
                                                        .attachments
                                                        .iter()
                                                        .map(|a| a.name.len() as f32 * 7.5 + 78.0)
                                                        .sum::<f32>();
                                                    w = w.max(att_w);
                                                }
                                                w.min(bubble_max_w - 32.0).max(48.0)
                                            } else {
                                                bubble_max_w - 32.0
                                            };

                                            ui.with_layout(Layout::top_down(Align::RIGHT), |ui| {
                                                let resp = Frame::new()
                                                    .fill(p.bg_surface)
                                                    .stroke(Stroke::new(1.0_f32, p.border))
                                                    .corner_radius(CornerRadius::same(12))
                                                    .inner_margin(Margin::symmetric(15, 10))
                                                    .show(ui, |ui| {
                                                        ui.set_max_width(target_inner_w);
                                                        ui.with_layout(
                                                            Layout::top_down(Align::LEFT),
                                                            |ui| {
                                                                if !msg.attachments.is_empty() {
                                                                    ui.horizontal_wrapped(|ui| {
                                                                        for att in &msg.attachments
                                                                        {
                                                                            let tip = if att.is_image() {
                                                                                format!(
                                                                                    "{} — Vision image ({} KB)",
                                                                                    att.name,
                                                                                    (att.size_bytes / 1024).max(1)
                                                                                )
                                                                            } else {
                                                                                format!(
                                                                                    "{} — {} chars extracted",
                                                                                    att.name,
                                                                                    format_int(att.display_char_count())
                                                                                )
                                                                            };
                                                                            ui.scope(|ui| {
                                                                                pill_badge(
                                                                                    ui,
                                                                                    &format!(
                                                                                        "{}{} ({} KB)",
                                                                                        if att.is_image() { "IMG · " } else { "" },
                                                                                        att.name,
                                                                                        (att.size_bytes / 1024).max(1)
                                                                                    ),
                                                                                    if att.is_image() { p.accent } else { p.text_secondary },
                                                                                    if att.is_image() { p.accent_tint } else { p.bg_subtle },
                                                                                    None,
                                                                                    true,
                                                                                );
                                                                            })
                                                                            .response
                                                                            .on_hover_text(tip);
                                                                        }
                                                                    });
                                                                    ui.add_space(6.0);
                                                                }
                                                                render_markdown(
                                                                    ui,
                                                                    &msg.id,
                                                                    &msg.content,
                                                                    p,
                                                                    md_cache,
                                                                    copied_key,
                                                                );
                                                            },
                                                        );
                                                    })
                                                    .response;
                                                bubble_rect = resp.rect;
                                            });

                                            let hover_zone = Rect::from_min_max(
                                                Pos2::new(ui.min_rect().left(), msg_top),
                                                Pos2::new(
                                                    ui.min_rect().right(),
                                                    bubble_rect.bottom() + 28.0,
                                                ),
                                            );
                                            let show_user_actions = msg_copied
                                                || pointer_pos
                                                    .is_some_and(|pos| hover_zone.contains(pos));

                                            ui.add_space(2.0);
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(col_w, 22.0),
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if show_user_actions {
                                                        ui.spacing_mut().item_spacing.x = 2.0;
                                                        if !is_gen
                                                            && icon_button(
                                                                ui,
                                                                Icon::Trash,
                                                                22.0,
                                                                false,
                                                                p.text_muted,
                                                                p,
                                                            )
                                                            .on_hover_text("Delete message")
                                                            .clicked()
                                                        {
                                                            delete_msg_id = Some(msg.id.clone());
                                                        }
                                                        if !is_gen
                                                            && icon_button(
                                                                ui,
                                                                Icon::Edit,
                                                                22.0,
                                                                false,
                                                                p.text_muted,
                                                                p,
                                                            )
                                                            .on_hover_text("Edit & resend")
                                                            .clicked()
                                                        {
                                                            start_edit_msg = Some((
                                                                msg.id.clone(),
                                                                msg.content.clone(),
                                                            ));
                                                        }
                                                        let (c_ic, c_col) = if msg_copied {
                                                            (Icon::Check, p.status_ok)
                                                        } else {
                                                            (Icon::Copy, p.text_muted)
                                                        };
                                                        if icon_button(ui, c_ic, 22.0, false, c_col, p)
                                                            .on_hover_text("Copy message")
                                                            .clicked()
                                                        {
                                                            copy_action = Some((
                                                                msg_copy_key.clone(),
                                                                msg.content.clone(),
                                                            ));
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                        MessageRole::Assistant | MessageRole::System => {
                                            let turn_top = ui.cursor().top();
                                            let turn_id =
                                                ui.make_persistent_id(("asst_turn_h", &msg.id));
                                            let prev_bottom = ui
                                                .ctx()
                                                .data(|d| d.get_temp::<f32>(turn_id))
                                                .unwrap_or(turn_top + 120.0);
                                            let turn_zone = Rect::from_min_max(
                                                Pos2::new(
                                                    ui.cursor().left() - 12.0,
                                                    turn_top - 4.0,
                                                ),
                                                Pos2::new(
                                                    ui.cursor().left() + col_w + 12.0,
                                                    prev_bottom + 8.0,
                                                ),
                                            );
                                            let show_asst_actions = msg_copied
                                                || pointer_pos
                                                    .is_some_and(|pos| turn_zone.contains(pos));

                                            let has_reasoning = msg
                                                .reasoning
                                                .as_deref()
                                                .is_some_and(|r| !r.is_empty());
                                            let hit_length_limit = msg
                                                .stats
                                                .as_ref()
                                                .and_then(|s| s.finish_reason.as_deref())
                                                == Some("length");
                                            let empty_after_reasoning = !msg.is_streaming
                                                && msg.error.is_none()
                                                && msg.content.trim().is_empty()
                                                && has_reasoning;
                                            let is_truncated =
                                                hit_length_limit || empty_after_reasoning;

                                            ui.vertical(|ui| {
                                                // Model identity header + hover actions
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 7.0;
                                                    let dot_col = if msg.error.is_some() {
                                                        p.status_err
                                                    } else if msg.is_streaming {
                                                        p.accent
                                                    } else if is_truncated {
                                                        p.status_warn
                                                    } else {
                                                        p.status_ok
                                                    };
                                                    status_dot(ui, dot_col, msg.is_streaming);

                                                    let author = msg
                                                        .model_name
                                                        .as_deref()
                                                        .unwrap_or("Local model");
                                                    ui.label(
                                                        RichText::new(author)
                                                            .font(font_semibold(TEXT_SM))
                                                            .color(p.text_primary),
                                                    );
                                                    if msg.is_streaming
                                                        && let Some(summary) = &live_summary
                                                    {
                                                        ui.add_space(4.0);
                                                        ui.label(
                                                            RichText::new(summary)
                                                                .font(font_mono(TEXT_XS))
                                                                .color(p.accent),
                                                        );
                                                    }

                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if show_asst_actions {
                                                                ui.spacing_mut().item_spacing.x =
                                                                    2.0;
                                                                if !is_gen {
                                                                    if icon_button(
                                                                        ui,
                                                                        Icon::Trash,
                                                                        24.0,
                                                                        false,
                                                                        p.text_muted,
                                                                        p,
                                                                    )
                                                                    .on_hover_text("Delete response")
                                                                    .clicked()
                                                                    {
                                                                        delete_msg_id =
                                                                            Some(msg.id.clone());
                                                                    }
                                                                    if icon_button(
                                                                        ui,
                                                                        Icon::Refresh,
                                                                        24.0,
                                                                        false,
                                                                        p.text_muted,
                                                                        p,
                                                                    )
                                                                    .on_hover_text("Regenerate")
                                                                    .clicked()
                                                                    {
                                                                        regenerate_id =
                                                                            Some(msg.id.clone());
                                                                    }
                                                                }
                                                                let (c_ic, c_col) = if msg_copied {
                                                                    (Icon::Check, p.status_ok)
                                                                } else {
                                                                    (Icon::Copy, p.text_muted)
                                                                };
                                                                let copy_text =
                                                                    if !msg.content.is_empty() {
                                                                        msg.content.clone()
                                                                    } else {
                                                                        msg.reasoning
                                                                            .clone()
                                                                            .unwrap_or_default()
                                                                    };
                                                                if icon_button(
                                                                    ui, c_ic, 24.0, false, c_col, p,
                                                                )
                                                                .on_hover_text(
                                                                    if msg.content.is_empty() {
                                                                        "Copy reasoning trace"
                                                                    } else {
                                                                        "Copy response"
                                                                    },
                                                                )
                                                                .clicked()
                                                                {
                                                                    copy_action = Some((
                                                                        msg_copy_key.clone(),
                                                                        copy_text,
                                                                    ));
                                                                }
                                                            }
                                                        },
                                                    );
                                                });

                                                // Reasoning trace capsule (uses cached reasoning_words)
                                                if let Some(reasoning) = &msg.reasoning
                                                    && !reasoning.is_empty()
                                                {
                                                    let default_open =
                                                        msg.content.trim().is_empty();
                                                    let is_open = expanded
                                                        .get(&msg.id)
                                                        .copied()
                                                        .unwrap_or(default_open);
                                                    let word_count = msg.reasoning_words;
                                                    let (meta_lbl, meta_col) = if msg.is_streaming
                                                        && msg.content.is_empty()
                                                    {
                                                        ("Thinking...".to_owned(), p.accent)
                                                    } else if empty_after_reasoning {
                                                        (
                                                            format!(
                                                                "Truncated at limit · ~{} words",
                                                                format_int(word_count)
                                                            ),
                                                            p.status_warn,
                                                        )
                                                    } else {
                                                        (
                                                            format!(
                                                                "~{} words",
                                                                format_int(word_count)
                                                            ),
                                                            p.text_muted,
                                                        )
                                                    };

                                                    ui.add_space(8.0);
                                                    Frame::new()
                                                        .fill(p.bg_surface)
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            if empty_after_reasoning {
                                                                p.status_warn.gamma_multiply(0.55)
                                                            } else {
                                                                p.border
                                                            },
                                                        ))
                                                        .corner_radius(CornerRadius::same(10))
                                                        .inner_margin(Margin::same(0))
                                                        .show(ui, |ui| {
                                                            ui.set_width(col_w);
                                                            let hdr_resp = Frame::new()
                                                                .inner_margin(Margin::symmetric(
                                                                    13, 8,
                                                                ))
                                                                .show(ui, |ui| {
                                                                    ui.set_width(
                                                                        ui.available_width(),
                                                                    );
                                                                    ui.horizontal(|ui| {
                                                                        ui.spacing_mut()
                                                                            .item_spacing
                                                                            .x = 7.0;
                                                                        let (sp_r, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::splat(14.0),
                                                                                Sense::hover(),
                                                                            );
                                                                        paint_icon(
                                                                            ui.painter(),
                                                                            sp_r,
                                                                            Icon::Spark,
                                                                            p.accent,
                                                                        );
                                                                        ui.label(
                                                                            RichText::new(
                                                                                "Reasoning trace",
                                                                            )
                                                                            .font(font_semibold(
                                                                                TEXT_SM,
                                                                            ))
                                                                            .color(
                                                                                p.text_secondary,
                                                                            ),
                                                                        );
                                                                        ui.with_layout(
                                                                            Layout::right_to_left(
                                                                                Align::Center,
                                                                            ),
                                                                            |ui| {
                                                                                let (ch_r, _) = ui
                                                                                    .allocate_exact_size(
                                                                                        Vec2::splat(13.0),
                                                                                        Sense::hover(),
                                                                                    );
                                                                                paint_icon(
                                                                                    ui.painter(),
                                                                                    ch_r,
                                                                                    if is_open {
                                                                                        Icon::ChevronUp
                                                                                    } else {
                                                                                        Icon::ChevronDown
                                                                                    },
                                                                                    p.text_muted,
                                                                                );
                                                                                ui.add_space(6.0);
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        meta_lbl,
                                                                                    )
                                                                                    .font(font_mono(
                                                                                        TEXT_XS,
                                                                                    ))
                                                                                    .color(
                                                                                        meta_col,
                                                                                    ),
                                                                                );
                                                                            },
                                                                        );
                                                                    });
                                                                })
                                                                .response
                                                                .interact(Sense::click())
                                                                .on_hover_cursor(
                                                                    egui::CursorIcon::PointingHand,
                                                                );

                                                            if hdr_resp.clicked() {
                                                                toggle_reasoning = Some((
                                                                    msg.id.clone(),
                                                                    !is_open,
                                                                ));
                                                            }

                                                            if is_open {
                                                                h_divider(ui, p.border);
                                                                Frame::new()
                                                                    .inner_margin(
                                                                        Margin::symmetric(14, 10),
                                                                    )
                                                                    .show(ui, |ui| {
                                                                        let body_top =
                                                                            ui.cursor().top();
                                                                        let body_left =
                                                                            ui.cursor().left();
                                                                        ui.horizontal(|ui| {
                                                                            ui.add_space(10.0);
                                                                            ScrollArea::vertical()
                                                                                .id_salt((
                                                                                    "reasoning_scroll",
                                                                                    &msg.id,
                                                                                ))
                                                                                .max_height(320.0)
                                                                                .stick_to_bottom(
                                                                                    msg.is_streaming
                                                                                        && msg
                                                                                            .content
                                                                                            .is_empty(),
                                                                                )
                                                                                .show(ui, |ui| {
                                                                                    ui.set_max_width(
                                                                                        (col_w - 48.0)
                                                                                            .max(180.0),
                                                                                    );
                                                                                    ui.add(
                                                                                        egui::Label::new(
                                                                                            RichText::new(
                                                                                                reasoning,
                                                                                            )
                                                                                            .font(font_sans(
                                                                                                TEXT_SM,
                                                                                            ))
                                                                                            .color(
                                                                                                p.text_secondary,
                                                                                            ),
                                                                                        )
                                                                                        .wrap()
                                                                                        .selectable(true),
                                                                                    );
                                                                                });
                                                                        });
                                                                        let body_bot =
                                                                            ui.min_rect().bottom();
                                                                        let bar = Rect::from_min_max(
                                                                            Pos2::new(
                                                                                body_left,
                                                                                body_top + 1.0,
                                                                            ),
                                                                            Pos2::new(
                                                                                body_left + 2.0,
                                                                                body_bot - 1.0,
                                                                            ),
                                                                        );
                                                                        ui.painter().rect_filled(
                                                                            bar,
                                                                            CornerRadius::same(1),
                                                                            p.accent,
                                                                        );
                                                                    });
                                                            }
                                                        });
                                                }

                                                if let Some(err) = &msg.error {
                                                    ui.add_space(8.0);
                                                    Frame::new()
                                                        .fill(p.status_err_tint)
                                                        .stroke(Stroke::new(1.0_f32, p.status_err))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(14, 10))
                                                        .show(ui, |ui| {
                                                            ui.set_width((col_w - 28.0).max(160.0));
                                                            ui.label(
                                                                RichText::new(err)
                                                                    .font(font_sans(TEXT_SM))
                                                                    .color(p.status_err),
                                                            );
                                                        });
                                                }

                                                if !msg.content.is_empty() {
                                                    ui.add_space(10.0);
                                                    render_markdown(
                                                        ui,
                                                        &msg.id,
                                                        &msg.content,
                                                        p,
                                                        md_cache,
                                                        copied_key,
                                                    );
                                                }

                                                if is_truncated && msg.error.is_none() {
                                                    let used_tokens = msg
                                                        .stats
                                                        .as_ref()
                                                        .map(|s| s.completion_tokens)
                                                        .unwrap_or(current_max_tokens);
                                                    let suggested_max = (current_max_tokens
                                                        .max(used_tokens)
                                                        .saturating_mul(2))
                                                    .clamp(8192, 32_768);
                                                    let notice_text = if empty_after_reasoning {
                                                        format!(
                                                            "Reached the {} max-token limit while still reasoning, so no final answer was produced.",
                                                            format_int(used_tokens as usize)
                                                        )
                                                    } else {
                                                        format!(
                                                            "Output reached the {} max-token limit and was truncated.",
                                                            format_int(used_tokens as usize)
                                                        )
                                                    };

                                                    ui.add_space(10.0);
                                                    Frame::new()
                                                        .fill(p.accent_tint)
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            p.accent_border,
                                                        ))
                                                        .corner_radius(CornerRadius::same(9))
                                                        .inner_margin(Margin::symmetric(14, 10))
                                                        .show(ui, |ui| {
                                                            ui.set_width((col_w - 28.0).max(160.0));
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(notice_text)
                                                                        .font(font_sans(TEXT_SM))
                                                                        .color(p.text_primary),
                                                                )
                                                                .wrap(),
                                                            );
                                                            if !is_gen {
                                                                ui.add_space(6.0);
                                                                ui.horizontal_wrapped(|ui| {
                                                                    if suggested_max
                                                                        > current_max_tokens
                                                                    {
                                                                        let retry_lbl = format!(
                                                                            "Set max tokens to {} & retry",
                                                                            format_int(
                                                                                suggested_max
                                                                                    as usize
                                                                            )
                                                                        );
                                                                        if primary_button(
                                                                            ui,
                                                                            &retry_lbl,
                                                                            true,
                                                                            p,
                                                                        )
                                                                        .clicked()
                                                                        {
                                                                            raise_and_retry = Some((
                                                                                msg.id.clone(),
                                                                                suggested_max,
                                                                            ));
                                                                        }
                                                                    }
                                                                    if ghost_button(
                                                                        ui,
                                                                        "Open Parameters",
                                                                        p.accent,
                                                                        p,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        open_inspector = true;
                                                                    }
                                                                });
                                                            }
                                                        });
                                                }

                                                if let Some(stats) = &msg.stats {
                                                    ui.add_space(12.0);
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 16.0;
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:.1} tok/s",
                                                                stats.tokens_per_sec
                                                            ))
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.status_ok),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{} tokens",
                                                                stats.completion_tokens
                                                            ))
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.text_muted),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:.1} s",
                                                                stats.duration_sec
                                                            ))
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.text_muted),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{} ms TTFT",
                                                                stats.time_to_first_token_ms
                                                            ))
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.text_muted),
                                                        );
                                                    });
                                                }
                                            });

                                            let turn_end = ui.min_rect().bottom();
                                            ui.ctx().data_mut(|d| d.insert_temp(turn_id, turn_end));
                                        }
                                    }
                                    ui.add_space(22.0);
                                }
                            }
                            ui.add_space(12.0);
                            if force_scroll_bottom {
                                ui.scroll_to_cursor(Some(Align::BOTTOM));
                            }
                        });
                    });
                });
        });
    app.scroll_to_bottom_once = false;

    if let Some((key, txt)) = copy_action {
        ui.ctx().copy_text(txt);
        app.mark_copied(key);
    }
    if let Some((mid, open)) = toggle_reasoning {
        app.expanded_reasoning.insert(mid, open);
    }
    if open_models_view {
        app.view = AppView::Models;
    }
    if open_inspector {
        app.inspector_open = true;
        if narrow {
            app.sidebar_open = false;
        }
    }
    if cancel_edit_msg {
        app.editing_msg_id = None;
        app.edit_msg_buffer.clear();
    } else if let Some((id, next_text)) = commit_edit_msg {
        app.edit_and_resend_message(&id, next_text, ui.ctx());
    } else if let Some((id, current_text)) = start_edit_msg {
        app.editing_msg_id = Some(id);
        app.edit_msg_buffer = current_text;
    }
    if let Some((id, next_max)) = raise_and_retry {
        app.state.params.max_tokens = next_max;
        app.mark_dirty();
        app.regenerate_message(&id, ui.ctx());
    } else if let Some(id) = regenerate_id {
        app.regenerate_message(&id, ui.ctx());
    }
    if let Some(id) = delete_msg_id {
        app.delete_message(&id);
    }
}
