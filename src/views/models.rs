use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::app::{KilnApp, ModelFilter, ModelSort};
use crate::theme::{
    Palette, TEXT_BASE, TEXT_LG, TEXT_SM, TEXT_TITLE, TEXT_XS, font_mono, font_sans, font_semibold,
};
use crate::types::{LocalModel, ModelStatus};
use crate::views::chat::format_int;
use crate::widgets::{
    Icon, ghost_button, h_divider, icon_button, meter_bar_colored, paint_icon, pill_badge,
    primary_button, primary_button_wide, secondary_button, segmented_control, status_dot,
};

pub fn render_models_view(ctx: &egui::Context, app: &mut KilnApp, p: Palette) {
    let win_w = ctx.screen_rect().width();
    let show_right_dossier = win_w >= 1060.0;
    let is_bundled = app.state.backend_config.is_bundled();

    let mut select_id: Option<String> = None;
    let mut toggle_load_id: Option<String> = None;
    let mut open_chat_id: Option<String> = None;
    let mut remove_id: Option<String> = None;

    // Aligned 48px View Header Bar
    egui::TopBottomPanel::top("models_top_bar")
        .exact_height(48.0)
        .frame(
            Frame::new()
                .fill(p.bg_canvas)
                .inner_margin(Margin::symmetric(20, 0)),
        )
        .show_separator_line(true)
        .show(ctx, |ui| {
            let loaded_count = app
                .state
                .models
                .iter()
                .filter(|m| m.status == ModelStatus::Loaded)
                .count();
            let used_vram = app.displayed_vram_gb();
            let total_vram = app.state.hardware.vram_gb.max(1.0);
            let disk_gb: f32 = app.state.models.iter().map(|m| m.size_gb).sum();

            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("Model library")
                        .font(font_semibold(TEXT_LG))
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                let count_lbl = if app.state.models.len() == 1 {
                    "1 model".to_owned()
                } else {
                    format!("{} models", app.state.models.len())
                };
                pill_badge(
                    ui,
                    &count_lbl,
                    p.text_secondary,
                    p.bg_surface,
                    Some(p.border),
                    false,
                );
                if loaded_count > 0 {
                    pill_badge(
                        ui,
                        &format!("{loaded_count} loaded"),
                        p.status_ok,
                        p.status_ok_tint,
                        None,
                        false,
                    );
                }

                if win_w >= 960.0 {
                    ui.add_space(12.0);
                    ui.allocate_ui(Vec2::new(64.0, 14.0), |ui| {
                        ui.centered_and_justified(|ui| {
                            meter_bar_colored(ui, used_vram / total_vram, None, 4.0, p);
                        });
                    });
                    ui.label(
                        RichText::new(format!("{used_vram:.1} / {total_vram:.0} GB VRAM"))
                            .font(font_mono(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    if win_w >= 1160.0 && disk_gb > 0.05 {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("{disk_gb:.1} GB on disk"))
                                .font(font_mono(TEXT_XS))
                                .color(p.text_muted),
                        );
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "+ Add local GGUF", true, p).clicked() {
                        app.add_model_open = true;
                    }
                    let scan_lbl = if app.scanning_models {
                        "Scanning..."
                    } else {
                        "Scan folders"
                    };
                    if secondary_button(ui, scan_lbl, !app.scanning_models, p).clicked() {
                        app.scan_local_models_async(ui.ctx());
                    }
                });
            });
        });

    let q = app.model_search.trim().to_lowercase();
    let mut indices: Vec<usize> = app
        .state
        .models
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            if app.model_filter == ModelFilter::Loaded
                && m.status != ModelStatus::Loaded
                && m.status != ModelStatus::Loading
            {
                return false;
            }
            if !q.is_empty() {
                let matches_q = m.name.to_lowercase().contains(&q)
                    || m.family.to_lowercase().contains(&q)
                    || m.quantization.to_lowercase().contains(&q)
                    || m.file_path.to_lowercase().contains(&q);
                if !matches_q {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let ma = &app.state.models[a];
        let mb = &app.state.models[b];
        match app.model_sort {
            ModelSort::Name => ma.name.cmp(&mb.name),
            ModelSort::Size => mb
                .size_gb
                .partial_cmp(&ma.size_gb)
                .unwrap_or(std::cmp::Ordering::Equal),
        }
    });

    let selected_idx = app
        .state
        .models
        .iter()
        .position(|m| m.id == app.selected_model_id)
        .or_else(|| indices.first().copied());

    // Right Docked Model Dossier Pane
    if show_right_dossier && let Some(sidx) = selected_idx {
        let model_snapshot = app.state.models[sidx].clone();
        let exists_on_disk = app.is_model_on_disk_cached(&model_snapshot);
        egui::SidePanel::right("model_dossier_panel")
            .exact_width(356.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.bg_sidebar)
                    .inner_margin(Margin::same(0)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                render_model_dossier(
                    ui,
                    &model_snapshot,
                    exists_on_disk,
                    is_bundled,
                    p,
                    &mut toggle_load_id,
                    &mut open_chat_id,
                    &mut remove_id,
                );
            });
    }

    let mut remove_dir_idx: Option<usize> = None;
    let mut browse_dir_clicked = false;
    let mut add_dir_text: Option<String> = None;

    // Main Model Catalog Panel
    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .id_salt("models_catalog_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new().inner_margin(Margin::same(20)).show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // Filter + Search Toolbar
                        ui.horizontal_wrapped(|ui| {
                            let filters = [
                                (ModelFilter::All, "All"),
                                (ModelFilter::Loaded, "Loaded"),
                            ];
                            segmented_control(
                                ui,
                                &filters,
                                &mut app.model_filter,
                                false,
                                false,
                                p,
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                egui::ComboBox::from_id_salt("models_sort")
                                    .width(136.0)
                                    .selected_text(
                                        RichText::new(match app.model_sort {
                                            ModelSort::Name => "Sort by name",
                                            ModelSort::Size => "Sort by size",
                                        })
                                        .font(font_sans(TEXT_SM))
                                        .color(p.text_secondary),
                                    )
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut app.model_sort,
                                            ModelSort::Name,
                                            "Sort by name",
                                        );
                                        ui.selectable_value(
                                            &mut app.model_sort,
                                            ModelSort::Size,
                                            "Sort by size",
                                        );
                                    });

                                ui.add_space(6.0);
                                Frame::new()
                                    .fill(p.bg_surface)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(9, 5))
                                    .show(ui, |ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(208.0, 20.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                let (ic_r, _) = ui.allocate_exact_size(
                                                    Vec2::splat(13.0),
                                                    Sense::hover(),
                                                );
                                                paint_icon(
                                                    ui.painter(),
                                                    ic_r,
                                                    Icon::Search,
                                                    p.text_muted,
                                                );
                                                let has_q = !app.model_search.is_empty();
                                                ui.add_sized(
                                                    Vec2::new(
                                                        if has_q { 164.0 } else { 184.0 },
                                                        20.0,
                                                    ),
                                                    TextEdit::singleline(&mut app.model_search)
                                                        .hint_text("Search local models")
                                                        .font(font_sans(TEXT_SM))
                                                        .frame(false),
                                                );
                                                if has_q
                                                    && icon_button(
                                                        ui,
                                                        Icon::Close,
                                                        18.0,
                                                        false,
                                                        p.text_muted,
                                                        p,
                                                    )
                                                    .clicked()
                                                {
                                                    app.model_search.clear();
                                                }
                                            },
                                        );
                                    });
                            });
                        });

                        ui.add_space(16.0);

                        let pointer_pos = ui.input(|i| i.pointer.hover_pos());

                        for &idx in &indices {
                            let m = &app.state.models[idx];
                            let is_sel = app.selected_model_id == m.id;
                            let exists_on_disk = app.is_model_on_disk_cached(m);
                            let row_w = ui.available_width();
                            let card_rect_id = ui.make_persistent_id(("model_row_r", &m.id));
                            let prev_rect = ui
                                .ctx()
                                .data(|d| d.get_temp::<Rect>(card_rect_id))
                                .unwrap_or(Rect::NOTHING);
                            let hov = pointer_pos.is_some_and(|pos| prev_rect.contains(pos));

                            let fill = if is_sel || hov {
                                p.bg_surface
                            } else {
                                p.bg_sidebar
                            };
                            let border = if is_sel {
                                p.accent_border
                            } else if hov {
                                p.border_strong
                            } else {
                                p.border
                            };

                            let card_resp = Frame::new()
                                .fill(fill)
                                .stroke(Stroke::new(1.0_f32, border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(16, 13))
                                .show(ui, |ui| {
                                    ui.set_width((row_w - 32.0).max(240.0));
                                    ui.horizontal(|ui| {
                                        let actions_w = if is_bundled { 152.0 } else { 72.0 };
                                        let metrics_w = if row_w >= 620.0 { 96.0 } else { 0.0 };
                                        let info_w = (ui.available_width() - actions_w - metrics_w)
                                            .max(160.0);

                                        let info_resp = ui
                                            .allocate_ui_with_layout(
                                                Vec2::new(info_w, 42.0),
                                                Layout::top_down(Align::LEFT),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.y = 4.0;
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 7.0;
                                                        let dot_col = match m.status {
                                                            ModelStatus::Loaded => p.status_ok,
                                                            ModelStatus::Loading => p.status_warn,
                                                            ModelStatus::Idle
                                                            | ModelStatus::Unknown => p.text_muted,
                                                        };
                                                        status_dot(
                                                            ui,
                                                            dot_col,
                                                            m.status == ModelStatus::Loaded,
                                                        );
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&m.name)
                                                                    .font(font_semibold(TEXT_BASE))
                                                                    .color(p.text_primary),
                                                            )
                                                            .truncate(),
                                                        );
                                                        pill_badge(
                                                            ui,
                                                            &m.quantization,
                                                            p.text_secondary,
                                                            p.bg_subtle,
                                                            None,
                                                            true,
                                                        );
                                                        if m.supports_vision() {
                                                            pill_badge(
                                                                ui,
                                                                "Vision",
                                                                p.accent,
                                                                p.accent_tint,
                                                                Some(p.accent_border),
                                                                false,
                                                            );
                                                        }
                                                    });
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 12.0;
                                                        ui.add_space(15.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&m.file_path)
                                                                    .font(font_mono(TEXT_XS))
                                                                    .color(p.text_muted),
                                                            )
                                                            .truncate(),
                                                        );
                                                    });
                                                },
                                            )
                                            .response
                                            .interact(Sense::click())
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);

                                        if info_resp.clicked() {
                                            select_id = Some(m.id.clone());
                                        }

                                        if metrics_w > 0.0 && m.size_gb > 0.05 {
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(metrics_w, 42.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    ui.vertical(|ui| {
                                                        ui.spacing_mut().item_spacing.y = 2.0;
                                                        ui.label(
                                                            RichText::new("Disk")
                                                                .font(font_sans(TEXT_XS))
                                                                .color(p.text_muted),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{:.1} GB",
                                                                m.size_gb
                                                            ))
                                                            .font(font_mono(TEXT_SM))
                                                            .color(p.text_primary),
                                                        );
                                                    });
                                                },
                                            );
                                        }

                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                if ghost_button(ui, "Chat", p.text_secondary, p)
                                                    .clicked()
                                                {
                                                    open_chat_id = Some(m.id.clone());
                                                }
                                                if is_bundled {
                                                    let load_lbl = match m.status {
                                                        ModelStatus::Loaded => "Unload",
                                                        ModelStatus::Loading => "Loading...",
                                                        _ => "Load",
                                                    };
                                                    let load_enabled =
                                                        m.status != ModelStatus::Loading
                                                            && (exists_on_disk
                                                                || m.status == ModelStatus::Loaded);
                                                    if secondary_button(
                                                        ui,
                                                        load_lbl,
                                                        load_enabled,
                                                        p,
                                                    )
                                                    .clicked()
                                                    {
                                                        toggle_load_id = Some(m.id.clone());
                                                    }
                                                }
                                            },
                                        );
                                    });
                                })
                                .response;

                            ui.ctx()
                                .data_mut(|d| d.insert_temp(card_rect_id, card_resp.rect));

                            if is_sel {
                                let r = card_resp.rect;
                                let bar = Rect::from_min_max(
                                    Pos2::new(r.left() + 1.0, r.top() + 12.0),
                                    Pos2::new(r.left() + 3.5, r.bottom() - 12.0),
                                );
                                ui.painter()
                                    .rect_filled(bar, CornerRadius::same(2), p.accent);
                            }

                            ui.add_space(8.0);
                        }

                        if indices.is_empty() {
                            Frame::new()
                                .fill(p.bg_surface)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(24))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let empty_msg = if app.state.models.is_empty() {
                                        "No GGUF models found in your scan folders. Place a .gguf file in ~/models and click Scan folders, or click + Add local GGUF."
                                    } else {
                                        "No installed models match the current filter."
                                    };
                                    ui.label(
                                        RichText::new(empty_msg)
                                            .font(font_sans(TEXT_SM))
                                            .color(p.text_muted),
                                    );
                                });
                        }

                        // Configurable model scan folders section
                        ui.add_space(16.0);
                        Frame::new()
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Model scan folders")
                                            .font(font_semibold(TEXT_SM))
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if secondary_button(ui, "Browse folder...", true, p)
                                            .clicked()
                                        {
                                            browse_dir_clicked = true;
                                        }
                                    });
                                });
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    let can_remove = app.state.model_dirs.len() > 1;
                                    for (i, dir) in app.state.model_dirs.iter().enumerate() {
                                        Frame::new()
                                            .fill(p.bg_subtle)
                                            .stroke(Stroke::new(1.0_f32, p.border_strong))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(8, 3))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(dir)
                                                            .font(font_mono(TEXT_XS))
                                                            .color(p.text_primary),
                                                    );
                                                    if can_remove
                                                        && icon_button(
                                                            ui,
                                                            Icon::Close,
                                                            16.0,
                                                            false,
                                                            p.text_muted,
                                                            p,
                                                        )
                                                        .clicked()
                                                    {
                                                        remove_dir_idx = Some(i);
                                                    }
                                                });
                                            });
                                    }
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let w = (ui.available_width() - 88.0).max(160.0);
                                    ui.add_sized(
                                        Vec2::new(w, 28.0),
                                        TextEdit::singleline(&mut app.new_model_dir_input)
                                            .hint_text("Add folder path (e.g. /mnt/models)")
                                            .font(font_mono(TEXT_XS)),
                                    );
                                    if secondary_button(
                                        ui,
                                        "Add path",
                                        !app.new_model_dir_input.trim().is_empty(),
                                        p,
                                    )
                                    .clicked()
                                    {
                                        add_dir_text =
                                            Some(std::mem::take(&mut app.new_model_dir_input));
                                    }
                                });
                            });

                        if !show_right_dossier && let Some(sidx) = selected_idx {
                            ui.add_space(14.0);
                            let model_snapshot = app.state.models[sidx].clone();
                            let exists_on_disk = app.is_model_on_disk_cached(&model_snapshot);
                            Frame::new()
                                .fill(p.bg_surface)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(0))
                                .show(ui, |ui| {
                                    render_model_dossier(
                                        ui,
                                        &model_snapshot,
                                        exists_on_disk,
                                        is_bundled,
                                        p,
                                        &mut toggle_load_id,
                                        &mut open_chat_id,
                                        &mut remove_id,
                                    );
                                });
                        }
                    });
                });
        });

    if let Some(id) = select_id {
        app.selected_model_id = id;
    }
    if let Some(id) = toggle_load_id {
        app.toggle_model_load(&id);
    }
    if let Some(id) = open_chat_id {
        app.create_conversation(Some(&id));
    }
    if let Some(id) = remove_id {
        app.remove_model(&id);
    }
    if let Some(i) = remove_dir_idx {
        app.remove_model_dir(i);
    }
    if browse_dir_clicked {
        app.browse_model_dir_async(ctx);
    }
    if let Some(dir) = add_dir_text {
        app.add_model_dir(dir, ctx);
    }

    if app.add_model_open {
        render_add_model_dialog(ctx, app, p);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_model_dossier(
    ui: &mut Ui,
    m: &LocalModel,
    exists_on_disk: bool,
    is_bundled: bool,
    p: Palette,
    toggle_load_id: &mut Option<String>,
    open_chat_id: &mut Option<String>,
    remove_id: &mut Option<String>,
) {
    let is_remote = m.file_path.starts_with("http://") || m.file_path.starts_with("https://");

    ScrollArea::vertical()
        .id_salt(("model_dossier_scroll", &m.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(18)).show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal_wrapped(|ui| {
                    let (status_txt, status_fg, status_bg) = match m.status {
                        ModelStatus::Loaded => ("Loaded", p.status_ok, p.status_ok_tint),
                        ModelStatus::Loading => ("Loading", p.accent, p.accent_tint),
                        ModelStatus::Idle | ModelStatus::Unknown => {
                            ("Idle", p.text_muted, p.bg_subtle)
                        }
                    };
                    pill_badge(ui, status_txt, status_fg, status_bg, None, false);
                    pill_badge(
                        ui,
                        &m.quantization,
                        p.text_secondary,
                        p.bg_subtle,
                        None,
                        true,
                    );
                    if m.supports_vision() {
                        pill_badge(
                            ui,
                            "Vision",
                            p.accent,
                            p.accent_tint,
                            Some(p.accent_border),
                            false,
                        );
                    }
                    if is_remote {
                        pill_badge(
                            ui,
                            "External server",
                            p.text_secondary,
                            p.bg_subtle,
                            None,
                            false,
                        );
                    } else if exists_on_disk {
                        pill_badge(
                            ui,
                            "Verified on disk",
                            p.status_ok,
                            p.status_ok_tint,
                            None,
                            false,
                        );
                    } else {
                        pill_badge(
                            ui,
                            "File missing",
                            p.status_err,
                            p.status_err_tint,
                            None,
                            false,
                        );
                    }
                });

                ui.add_space(10.0);
                ui.label(
                    RichText::new(&m.name)
                        .font(font_semibold(TEXT_TITLE))
                        .color(p.text_primary),
                );
                if !m.notes.trim().is_empty() {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&m.notes)
                                .font(font_sans(TEXT_SM))
                                .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                }

                ui.add_space(16.0);

                if primary_button_wide(ui, "Open in Chat", true, p).clicked() {
                    *open_chat_id = Some(m.id.clone());
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if is_bundled {
                        let load_lbl = match m.status {
                            ModelStatus::Loaded => "Unload from server",
                            ModelStatus::Loading => "Loading...",
                            _ => "Load into server",
                        };
                        if secondary_button(
                            ui,
                            load_lbl,
                            m.status != ModelStatus::Loading
                                && (exists_on_disk || m.status == ModelStatus::Loaded),
                            p,
                        )
                        .clicked()
                        {
                            *toggle_load_id = Some(m.id.clone());
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, "Remove", p.status_err, p).clicked() {
                            *remove_id = Some(m.id.clone());
                        }
                    });
                });

                ui.add_space(16.0);

                kv_row(ui, "Model ID", &m.id, true, p.text_primary, p);
                kv_row(ui, "Family", &m.family, false, p.text_secondary, p);
                if !m.parameters.is_empty() {
                    kv_row(ui, "Parameters", &m.parameters, true, p.text_primary, p);
                }
                kv_row(
                    ui,
                    "Layers",
                    &m.layers.to_string(),
                    true,
                    p.text_secondary,
                    p,
                );
                kv_row(
                    ui,
                    "Max context",
                    &format!("{} tokens", format_int(m.max_context as usize)),
                    true,
                    p.text_secondary,
                    p,
                );
                if m.size_gb > 0.05 {
                    kv_row(
                        ui,
                        "Disk size",
                        &format!("{:.1} GB", m.size_gb),
                        true,
                        p.text_primary,
                        p,
                    );
                }
                if m.vram_estimate_gb > 0.05 {
                    kv_row(
                        ui,
                        "Est. VRAM",
                        &format!("~{:.1} GB (16K Q8 KV)", m.vram_estimate_gb),
                        true,
                        p.text_secondary,
                        p,
                    );
                }
                if let Some(mmproj) = &m.mmproj_path {
                    kv_row(ui, "Vision mmproj", mmproj, true, p.accent, p);
                }
                kv_row(ui, "Weights path", &m.file_path, true, p.text_secondary, p);
            });
        });
}

fn kv_row(ui: &mut Ui, key: &str, val: &str, mono: bool, val_col: Color32, p: Palette) {
    h_divider(ui, p.border);
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.add_sized(
            Vec2::new(96.0, 18.0),
            egui::Label::new(
                RichText::new(key)
                    .font(font_sans(TEXT_XS))
                    .color(p.text_muted),
            ),
        );
        ui.vertical(|ui| {
            let font = if mono {
                font_mono(TEXT_XS)
            } else {
                font_sans(TEXT_XS)
            };
            ui.add(egui::Label::new(RichText::new(val).font(font).color(val_col)).wrap());
        });
    });
    ui.add_space(6.0);
}

fn render_add_model_dialog(ctx: &egui::Context, app: &mut KilnApp, p: Palette) {
    let mut open = app.add_model_open;
    let mut cancel_clicked = false;
    let mut submit = false;
    let mut browse_clicked = false;

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel_clicked = true;
    }

    let file_size_gb = app.cached_add_path_size_gb();

    egui::Window::new("Add local GGUF model")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(480.0, 0.0))
        .open(&mut open)
        .show(ctx, |ui| {
            field_label(ui, "Local .gguf file path", p);
            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 94.0).max(200.0);
                ui.add_sized(
                    Vec2::new(input_w, 32.0),
                    TextEdit::singleline(&mut app.add_path)
                        .hint_text("~/models/your-model.gguf")
                        .font(font_mono(TEXT_SM)),
                );
                if secondary_button(ui, "Browse...", true, p).clicked() {
                    browse_clicked = true;
                }
            });

            ui.add_space(6.0);
            if let Some(gb) = file_size_gb {
                ui.label(
                    RichText::new(format!("Verified on disk ({gb:.1} GB)"))
                        .font(font_mono(TEXT_XS))
                        .color(p.status_ok),
                );
            } else if !app.add_path.trim().is_empty() {
                ui.label(
                    RichText::new("File not found at this path.")
                        .font(font_sans(TEXT_XS))
                        .color(p.status_err),
                );
            } else {
                ui.label(
                    RichText::new("Select an existing .gguf weights file from your machine.")
                        .font(font_sans(TEXT_XS))
                        .color(p.text_muted),
                );
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let half = (ui.available_width() - 10.0) * 0.5;
                ui.vertical(|ui| {
                    ui.set_width(half);
                    field_label(ui, "Display name (optional)", p);
                    ui.add_sized(
                        Vec2::new(half, 32.0),
                        TextEdit::singleline(&mut app.add_name)
                            .hint_text("Auto from GGUF header / filename")
                            .font(font_sans(TEXT_SM)),
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width(half);
                    field_label(ui, "Quantization tag (optional)", p);
                    ui.add_sized(
                        Vec2::new(half, 32.0),
                        TextEdit::singleline(&mut app.add_quant)
                            .hint_text("Auto from GGUF header / filename")
                            .font(font_mono(TEXT_SM)),
                    );
                });
            });

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, "Register model", file_size_gb.is_some(), p).clicked() {
                        submit = true;
                    }
                    if secondary_button(ui, "Cancel", true, p).clicked() {
                        cancel_clicked = true;
                    }
                });
            });
        });

    app.add_model_open = open && !cancel_clicked;
    if browse_clicked {
        app.browse_local_gguf_async(ctx);
    }
    if submit {
        app.submit_add_model();
        app.add_model_open = false;
    }
}

fn field_label(ui: &mut Ui, text: &str, p: Palette) {
    ui.label(
        RichText::new(text)
            .font(font_sans(TEXT_XS))
            .color(p.text_secondary),
    );
    ui.add_space(2.0);
}
