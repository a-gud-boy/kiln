use std::path::PathBuf;

use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, Vec2,
};

use crate::app::{KilnApp, LogFilter, SnippetLang};
use crate::backend::{
    LaunchSpec, ServerLifecycleState, format_host_port, format_launch_command, probe_host_for_bind,
};
use crate::theme::{
    Palette, TEXT_BASE, TEXT_LG, TEXT_SM, TEXT_TITLE, TEXT_XS, font_mono, font_sans, font_semibold,
};
use crate::types::{LogLevel, SamplingParams};
use crate::widgets::{
    Icon, ghost_button, ghost_icon_label_button, h_divider, icon_button, paint_icon, pill_badge,
    primary_button, secondary_button, segmented_control, sparkline, status_dot, surface_frame,
    toggle_switch,
};

pub fn render_server_view(ctx: &egui::Context, app: &mut KilnApp, p: Palette) {
    let mut dirty = false;
    let mut action_start = false;
    let mut action_restart = false;
    let mut action_stop = false;

    let is_bundled = app.state.backend_config.is_bundled();
    let needs_restart = app.bundled_server_needs_restart();
    let bind_display_url = format!(
        "http://{}",
        format_host_port(&app.state.server_config.host, app.state.server_config.port)
    );
    let client_base_url = if is_bundled {
        format!(
            "http://{}",
            format_host_port(
                probe_host_for_bind(&app.state.server_config.host),
                app.state.server_config.port
            )
        )
    } else {
        app.state
            .backend_config
            .base_url
            .trim()
            .trim_end_matches('/')
            .to_owned()
    };

    // Aligned 48px Server Top Bar
    egui::TopBottomPanel::top("server_top_bar")
        .exact_height(48.0)
        .frame(
            Frame::new()
                .fill(p.bg_canvas)
                .inner_margin(Margin::symmetric(20, 0)),
        )
        .show_separator_line(true)
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("Local API server")
                        .font(font_semibold(TEXT_LG))
                        .color(p.text_primary),
                );
                ui.add_space(8.0);

                let probe_url = app.state.backend_config.base_url.trim().to_owned();
                let (dot_col, badge_txt, badge_bg, meta_txt) = if is_bundled {
                    match &app.backend_server.state {
                        ServerLifecycleState::Running { pid, .. } => (
                            p.status_ok,
                            "Online".to_owned(),
                            p.status_ok_tint,
                            format!("PID {pid}   {bind_display_url}"),
                        ),
                        ServerLifecycleState::Starting { model_name, .. } => (
                            p.status_warn,
                            "Loading".to_owned(),
                            p.accent_tint,
                            model_name.clone(),
                        ),
                        ServerLifecycleState::ExternalRunning { .. } => (
                            p.status_ok,
                            "Attached".to_owned(),
                            p.status_ok_tint,
                            probe_url,
                        ),
                        ServerLifecycleState::Stopping => (
                            p.text_secondary,
                            "Stopping".to_owned(),
                            p.bg_subtle,
                            String::new(),
                        ),
                        ServerLifecycleState::Failed(_) => (
                            p.status_err,
                            "Error".to_owned(),
                            p.status_err_tint,
                            String::new(),
                        ),
                        ServerLifecycleState::Stopped => (
                            p.text_muted,
                            "Stopped".to_owned(),
                            p.bg_subtle,
                            String::new(),
                        ),
                    }
                } else {
                    match app.server_online {
                        Some(true) => (
                            p.status_ok,
                            "Online".to_owned(),
                            p.status_ok_tint,
                            probe_url,
                        ),
                        Some(false) => (
                            p.status_err,
                            "Offline".to_owned(),
                            p.status_err_tint,
                            probe_url,
                        ),
                        None => (p.text_muted, "Unchecked".to_owned(), p.bg_subtle, probe_url),
                    }
                };

                status_dot(ui, dot_col, dot_col == p.status_ok);
                pill_badge(ui, &badge_txt, dot_col, badge_bg, None, false);
                if !meta_txt.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(meta_txt)
                            .font(font_mono(TEXT_XS))
                            .color(p.text_muted),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_bundled {
                        match &app.backend_server.state {
                            ServerLifecycleState::Running { .. } => {
                                if secondary_button(ui, "Stop", true, p).clicked() {
                                    action_stop = true;
                                }
                                if needs_restart {
                                    if primary_button(ui, "Apply & restart", true, p).clicked() {
                                        action_restart = true;
                                    }
                                } else if secondary_button(ui, "Restart", true, p).clicked() {
                                    action_restart = true;
                                }
                            }
                            ServerLifecycleState::Starting { .. } => {
                                if secondary_button(ui, "Stop", true, p).clicked() {
                                    action_stop = true;
                                }
                            }
                            ServerLifecycleState::Stopping => {
                                let _ = secondary_button(ui, "Stopping...", false, p);
                            }
                            ServerLifecycleState::ExternalRunning { .. } => {
                                let check_lbl = if app.testing_connection {
                                    "Checking..."
                                } else {
                                    "Refresh status"
                                };
                                if secondary_button(ui, check_lbl, !app.testing_connection, p)
                                    .clicked()
                                {
                                    app.start_connection_test(ui.ctx());
                                }
                            }
                            ServerLifecycleState::Stopped | ServerLifecycleState::Failed(_) => {
                                if primary_button(ui, "Start server", true, p).clicked() {
                                    action_start = true;
                                }
                            }
                        }
                    } else {
                        let check_lbl = if app.testing_connection {
                            "Checking..."
                        } else {
                            "Refresh status"
                        };
                        if secondary_button(ui, check_lbl, !app.testing_connection, p).clicked() {
                            app.start_connection_test(ui.ctx());
                        }
                    }
                });
            });
        });

    if action_start {
        app.start_bundled_server(None);
    } else if action_restart {
        app.restart_bundled_server();
    } else if action_stop {
        app.stop_bundled_server();
    }

    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .id_salt("server_page_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let col_w = (avail - 40.0).clamp(480.0, 1220.0);
                    let pad = ((avail - col_w) * 0.5).max(16.0);

                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            ui.set_width(col_w);

                            if is_bundled {
                                if let ServerLifecycleState::Failed(err) =
                                    &app.backend_server.state
                                {
                                    Frame::new()
                                        .fill(p.status_err_tint)
                                        .stroke(Stroke::new(1.0_f32, p.status_err))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(16, 11))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(err)
                                                    .font(font_sans(TEXT_SM))
                                                    .color(p.status_err),
                                            );
                                        });
                                    ui.add_space(16.0);
                                } else if needs_restart {
                                    Frame::new()
                                        .fill(p.accent_tint)
                                        .stroke(Stroke::new(1.0_f32, p.accent_border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(16, 11))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(
                                                    "Listener or launch parameters changed. Click \"Apply & restart\" above to reload llama-server.",
                                                )
                                                .font(font_sans(TEXT_SM))
                                                .color(p.accent),
                                            );
                                        });
                                    ui.add_space(16.0);
                                }
                            }

                            let two_col = col_w >= 920.0;
                            let gap = 16.0;
                            let half_w = if two_col {
                                (col_w - gap) * 0.5
                            } else {
                                col_w
                            };

                            if two_col {
                                ui.horizontal_top(|ui| {
                                    dirty |= render_listener_card(ui, app, half_w, p);
                                    ui.add_space(gap);
                                    render_snippets_card(ui, app, &client_base_url, half_w, p);
                                });
                            } else {
                                dirty |= render_listener_card(ui, app, half_w, p);
                                ui.add_space(16.0);
                                render_snippets_card(ui, app, &client_base_url, half_w, p);
                            }

                            ui.add_space(16.0);

                            let tps_pts: Vec<(f32, &str)> = app
                                .telemetry
                                .iter()
                                .map(|t| (t.tokens_per_sec, t.time.as_str()))
                                .collect();
                            let vram_pts: Vec<(f32, &str)> = app
                                .telemetry
                                .iter()
                                .map(|t| (t.vram_gb, t.time.as_str()))
                                .collect();
                            let latest_tps = tps_pts.last().map(|(v, _)| *v).unwrap_or(0.0);
                            let latest_vram = app.displayed_vram_gb();

                            if two_col {
                                ui.horizontal_top(|ui| {
                                    render_tps_card(ui, &tps_pts, latest_tps, half_w, p);
                                    ui.add_space(gap);
                                    render_vram_card(
                                        ui,
                                        &vram_pts,
                                        latest_vram,
                                        app.state.hardware.vram_gb,
                                        half_w,
                                        p,
                                    );
                                });
                            } else {
                                render_tps_card(ui, &tps_pts, latest_tps, half_w, p);
                                ui.add_space(16.0);
                                render_vram_card(
                                    ui,
                                    &vram_pts,
                                    latest_vram,
                                    app.state.hardware.vram_gb,
                                    half_w,
                                    p,
                                );
                            }

                            ui.add_space(16.0);

                            // Runtime Console
                            render_runtime_console(ui, app, p);

                            ui.add_space(28.0);
                        });
                    });
                });
        });

    if dirty {
        app.mark_dirty();
    }
}

fn render_runtime_console(ui: &mut Ui, app: &mut KilnApp, p: Palette) {
    let mut copy_logs_clicked = false;
    let copy_key = "server:logs";
    let logs_copied = app.is_recently_copied(copy_key);

    surface_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Runtime console")
                    .font(font_semibold(TEXT_BASE))
                    .color(p.text_primary),
            );
            ui.add_space(8.0);
            Frame::new()
                .fill(p.bg_code)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        paint_icon(ui.painter(), ic_r, Icon::Search, p.text_muted);
                        let has_q = !app.log_search.is_empty();
                        ui.add_sized(
                            Vec2::new(if has_q { 130.0 } else { 150.0 }, 18.0),
                            TextEdit::singleline(&mut app.log_search)
                                .hint_text("Filter logs...")
                                .font(font_mono(TEXT_XS))
                                .frame(false),
                        );
                        if has_q
                            && icon_button(ui, Icon::Close, 16.0, false, p.text_muted, p).clicked()
                        {
                            app.log_search.clear();
                        }
                    });
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, "Clear", p.text_muted, p).clicked() {
                    app.logs.clear();
                }
                if ghost_icon_label_button(ui, Icon::Download, "Export", p.text_secondary, p)
                    .clicked()
                {
                    app.export_logs_async(ui.ctx());
                }
                let (c_ic, c_lbl, c_col) = if logs_copied {
                    (Icon::Check, "Copied", p.status_ok)
                } else {
                    (Icon::Copy, "Copy", p.text_secondary)
                };
                if ghost_icon_label_button(ui, c_ic, c_lbl, c_col, p).clicked() {
                    copy_logs_clicked = true;
                }
                ui.add_space(6.0);
                let filters = [
                    (LogFilter::All, "All"),
                    (LogFilter::Inference, "Inference"),
                    (LogFilter::Info, "System"),
                    (LogFilter::Error, "Errors"),
                ];
                segmented_control(ui, &filters, &mut app.log_filter, false, false, p);
            });
        });

        let q = app.log_search.trim().to_lowercase();
        let mut filtered_lines: Vec<String> = Vec::new();

        ui.add_space(12.0);
        Frame::new()
            .fill(p.bg_code)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt("runtime_logs_scroll")
                    .max_height(260.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let mut count = 0;
                        for entry in &app.logs {
                            let show = match app.log_filter {
                                LogFilter::All => true,
                                LogFilter::Inference => entry.level == LogLevel::Inference,
                                LogFilter::Info => entry.level == LogLevel::Info,
                                LogFilter::Error => {
                                    entry.level == LogLevel::Error || entry.level == LogLevel::Warn
                                }
                            };
                            if !show {
                                continue;
                            }
                            if !q.is_empty()
                                && !entry.message.to_lowercase().contains(&q)
                                && !entry.source.to_lowercase().contains(&q)
                            {
                                continue;
                            }
                            if copy_logs_clicked {
                                filtered_lines.push(format!(
                                    "{} [{}] ({}) {}",
                                    entry.timestamp,
                                    entry.level.as_str().to_uppercase(),
                                    entry.source,
                                    entry.message
                                ));
                            }
                            if count > 0 {
                                h_divider(ui, p.border);
                            }
                            count += 1;
                            ui.add_space(4.0);
                            ui.horizontal_top(|ui| {
                                ui.add_sized(
                                    Vec2::new(66.0, 18.0),
                                    egui::Label::new(
                                        RichText::new(&entry.timestamp)
                                            .font(font_mono(TEXT_XS))
                                            .color(p.text_muted),
                                    ),
                                );
                                let (level_txt, level_fg, level_bg) = match entry.level {
                                    LogLevel::Error => ("error", p.status_err, p.status_err_tint),
                                    LogLevel::Warn => ("warn", p.status_warn, p.accent_tint),
                                    LogLevel::Inference => ("infer", p.status_ok, p.status_ok_tint),
                                    LogLevel::Info => ("info", p.text_muted, p.bg_subtle),
                                };
                                ui.allocate_ui(Vec2::new(56.0, 18.0), |ui| {
                                    pill_badge(ui, level_txt, level_fg, level_bg, None, true);
                                });
                                ui.add_sized(
                                    Vec2::new(68.0, 18.0),
                                    egui::Label::new(
                                        RichText::new(&entry.source)
                                            .font(font_mono(TEXT_XS))
                                            .color(p.text_secondary),
                                    ),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&entry.message)
                                            .font(font_mono(TEXT_XS))
                                            .color(p.text_primary),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                            ui.add_space(4.0);
                        }
                        if count == 0 {
                            ui.label(
                                RichText::new("No log entries match this filter.")
                                    .font(font_mono(TEXT_XS))
                                    .color(p.text_muted),
                            );
                        }
                    });
            });

        if copy_logs_clicked {
            ui.ctx().copy_text(filtered_lines.join("\n"));
            app.mark_copied(copy_key.to_owned());
        }
    });
}

fn render_listener_card(ui: &mut Ui, app: &mut KilnApp, width: f32, p: Palette) -> bool {
    let mut dirty = false;
    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.label(
                RichText::new("Listener configuration")
                    .font(font_semibold(TEXT_BASE))
                    .color(p.text_primary),
            );
            ui.add_space(12.0);

            let field_half = (ui.available_width() - 12.0) * 0.5;
            let port_valid = app
                .server_port_input
                .trim()
                .parse::<u16>()
                .is_ok_and(|port| port >= 1024);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new("Bind address")
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    if ui
                        .add_sized(
                            Vec2::new(field_half, 32.0),
                            TextEdit::singleline(&mut app.state.server_config.host)
                                .font(font_mono(TEXT_SM)),
                        )
                        .changed()
                    {
                        app.sync_bundled_base_url();
                        dirty = true;
                    }
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new("Port")
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    if ui
                        .add_sized(
                            Vec2::new(field_half, 32.0),
                            TextEdit::singleline(&mut app.server_port_input)
                                .font(font_mono(TEXT_SM)),
                        )
                        .changed()
                        && let Ok(port) = app.server_port_input.trim().parse::<u16>()
                        && port >= 1024
                    {
                        app.state.server_config.port = port;
                        app.sync_bundled_base_url();
                        dirty = true;
                    }
                    if !port_valid {
                        ui.label(
                            RichText::new("Enter a port between 1024 and 65535.")
                                .font(font_sans(TEXT_XS))
                                .color(p.status_err),
                        );
                    }
                });
            });

            let host_trimmed = app.state.server_config.host.trim();
            let is_non_loopback = !matches!(host_trimmed, "127.0.0.1" | "localhost" | "::1" | "[::1]" | "");
            if is_non_loopback && app.state.backend_config.api_key.trim().is_empty() {
                ui.add_space(10.0);
                Frame::new()
                    .fill(p.accent_tint)
                    .stroke(Stroke::new(1.0_f32, p.accent_border))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Warning: Binding to a non-loopback address without an API key exposes local inference to your network. Set a Bearer API key in Backend settings.",
                                )
                                .font(font_sans(TEXT_XS))
                                .color(p.accent),
                            )
                            .wrap(),
                        );
                    });
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Parallel decode slots")
                        .font(font_sans(TEXT_SM))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("srv_slots")
                        .width(164.0)
                        .selected_text(
                            RichText::new(format!(
                                "{} slot{}",
                                app.state.server_config.parallel_slots,
                                if app.state.server_config.parallel_slots == 1 {
                                    " (lowest VRAM)"
                                } else {
                                    "s"
                                }
                            ))
                            .font(font_mono(TEXT_XS)),
                        )
                        .show_ui(ui, |ui| {
                            for n in [1u32, 2, 4] {
                                if ui
                                    .selectable_value(
                                        &mut app.state.server_config.parallel_slots,
                                        n,
                                        if n == 1 {
                                            "1 slot (lowest VRAM)".to_owned()
                                        } else {
                                            format!("{n} slots")
                                        },
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                            }
                        });
                });
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Allow browser CORS origins")
                        .font(font_sans(TEXT_SM))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, &mut app.state.server_config.cors_enabled, p).changed() {
                        dirty = true;
                    }
                });
            });
        });
    });
    dirty
}

fn render_snippets_card(ui: &mut Ui, app: &mut KilnApp, base_url: &str, width: f32, p: Palette) {
    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Client snippets")
                        .font(font_semibold(TEXT_BASE))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let langs = [
                        (SnippetLang::Llama, "llama-server"),
                        (SnippetLang::Curl, "cURL"),
                        (SnippetLang::Python, "Python"),
                        (SnippetLang::TypeScript, "TS"),
                    ];
                    segmented_control(ui, &langs, &mut app.snippet_lang, false, false, p);
                });
            });

            ui.add_space(10.0);
            let (model_id, model_path, launch_spec) = if let Some(m) = app.active_model() {
                (m.id.clone(), m.file_path.clone(), app.build_launch_spec(m))
            } else {
                (
                    "local-model".to_owned(),
                    "~/models/model.gguf".to_owned(),
                    LaunchSpec {
                        binary_override: app.state.backend_config.binary_path.clone(),
                        model_id: "local-model".to_owned(),
                        model_name: "Local Model".to_owned(),
                        model_path: PathBuf::from("~/models/model.gguf"),
                        mmproj_path: None,
                        model_layers: 40,
                        host: app.state.server_config.host.clone(),
                        port: app.state.server_config.port,
                        parallel_slots: app.state.server_config.parallel_slots,
                        cors_enabled: app.state.server_config.cors_enabled,
                        api_key: app.state.backend_config.api_key.clone(),
                        context_length: app.state.params.context_length,
                        gpu_layers: app.state.params.gpu_layers,
                        flash_attention: app.state.params.flash_attention,
                        kv_cache_quant: app.state.params.kv_cache_quant,
                        lazy_mmap: app.state.params.lazy_mmap,
                    },
                )
            };

            let chat_endpoint = format!("{base_url}/v1/chat/completions");
            let has_api_key = !app.state.backend_config.api_key.trim().is_empty();
            let snippet = build_snippet(
                app.snippet_lang,
                &launch_spec,
                &model_path,
                base_url,
                &chat_endpoint,
                &model_id,
                has_api_key,
                &app.state.params,
            );
            let header_text = if app.snippet_lang == SnippetLang::Llama {
                "Synced directly with active model & launch args".to_owned()
            } else {
                chat_endpoint
            };
            let copy_id = "server:snippet";
            let is_copied = app.is_recently_copied(copy_id);

            Frame::new()
                .fill(p.bg_code)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    Frame::new()
                        .fill(p.bg_sidebar)
                        .corner_radius(CornerRadius {
                            nw: 8,
                            ne: 8,
                            sw: 0,
                            se: 0,
                        })
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&header_text)
                                        .font(font_mono(TEXT_XS))
                                        .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (ic, lbl, col) = if is_copied {
                                        (Icon::Check, "Copied", p.status_ok)
                                    } else {
                                        (Icon::Copy, "Copy", p.text_secondary)
                                    };
                                    if ghost_icon_label_button(ui, ic, lbl, col, p).clicked() {
                                        ui.ctx().copy_text(snippet.clone());
                                        app.mark_copied(copy_id.to_owned());
                                    }
                                });
                            });
                        });
                    h_divider(ui, p.border);
                    Frame::new()
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ScrollArea::horizontal()
                                .id_salt("server_snippet_scroll")
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&snippet)
                                                .font(font_mono(TEXT_XS))
                                                .color(p.text_primary),
                                        )
                                        .selectable(true)
                                        .extend(),
                                    );
                                });
                        });
                });
        });
    });
}

fn render_tps_card(ui: &mut Ui, pts: &[(f32, &str)], latest_tps: f32, width: f32, p: Palette) {
    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Decode throughput")
                        .font(font_semibold(TEXT_BASE))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{latest_tps:.1} tok/s"))
                            .font(font_mono(TEXT_TITLE))
                            .color(p.accent),
                    );
                });
            });
            ui.add_space(8.0);
            sparkline(ui, pts, 30.0, p.accent, p);
        });
    });
}

fn render_vram_card(
    ui: &mut Ui,
    pts: &[(f32, &str)],
    latest_vram: f32,
    max_vram: f32,
    width: f32,
    p: Palette,
) {
    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("VRAM allocation")
                        .font(font_semibold(TEXT_BASE))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{latest_vram:.1} / {max_vram:.0} GB"))
                            .font(font_mono(TEXT_TITLE))
                            .color(p.status_ok),
                    );
                });
            });
            ui.add_space(8.0);
            sparkline(ui, pts, max_vram, p.status_ok, p);
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn build_snippet(
    lang: SnippetLang,
    spec: &LaunchSpec,
    model_path: &str,
    base_url: &str,
    chat_endpoint: &str,
    model_id: &str,
    has_api_key: bool,
    params: &SamplingParams,
) -> String {
    let api_key_placeholder = if has_api_key {
        "<your-api-key>"
    } else {
        "local-none"
    };
    match lang {
        SnippetLang::Llama => format_launch_command(spec, model_path),
        SnippetLang::Curl => {
            let auth_line = if has_api_key {
                "  -H \"Authorization: Bearer <your-api-key>\" \\\n"
            } else {
                ""
            };
            format!(
                "curl --noproxy '*' {chat_endpoint} \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model_id}\",\n    \"stream\": true,\n    \"temperature\": {:.2},\n    \"top_p\": {:.2},\n    \"top_k\": {},\n    \"chat_template_kwargs\": {{ \"enable_thinking\": {} }},\n    \"messages\": [\n      {{ \"role\": \"user\", \"content\": \"Hello\" }}\n    ]\n  }}'",
                params.temperature, params.top_p, params.top_k, params.enable_reasoning
            )
        }
        SnippetLang::Python => format!(
            "from openai import OpenAI\n\nclient = OpenAI(base_url=\"{base_url}/v1\", api_key=\"{api_key_placeholder}\")\n\nstream = client.chat.completions.create(\n    model=\"{model_id}\",\n    messages=[{{\"role\": \"user\", \"content\": \"Hello\"}}],\n    extra_body={{\"chat_template_kwargs\": {{\"enable_thinking\": {}}}}},\n    stream=True,\n)\n\nfor chunk in stream:\n    delta = chunk.choices[0].delta.content\n    if delta:\n        print(delta, end=\"\", flush=True)",
            if params.enable_reasoning {
                "True"
            } else {
                "False"
            }
        ),
        SnippetLang::TypeScript => format!(
            "import OpenAI from \"openai\";\n\nconst client = new OpenAI({{\n  baseURL: \"{base_url}/v1\",\n  apiKey: \"{api_key_placeholder}\",\n}});\n\nconst completion = await client.chat.completions.create({{\n  model: \"{model_id}\",\n  messages: [{{ role: \"user\", content: \"Hello\" }}],\n}});\n\nconsole.log(completion.choices[0].message.content);"
        ),
    }
}
