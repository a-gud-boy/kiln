use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, Vec2,
};

use crate::app::KilnApp;
use crate::client::{
    gpu_telemetry_badge_label, gpu_telemetry_description, is_live_gpu_telemetry_available,
};
use crate::theme::{
    Palette, TEXT_BASE, TEXT_LG, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold,
};
use crate::types::RuntimeModeSelection;
use crate::widgets::{
    ghost_button, pill_badge, primary_button, secondary_button, status_dot, surface_frame,
    toggle_switch,
};

pub fn render_backend_view(ctx: &egui::Context, app: &mut KilnApp, p: Palette) {
    let mut dirty = false;
    let selected_mode = app.state.backend_config.runtime_selection();

    // Aligned 48px Backend Top Bar
    egui::TopBottomPanel::top("backend_top_bar")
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
                    RichText::new("Backend & hardware")
                        .font(font_semibold(TEXT_LG))
                        .color(p.text_primary),
                );
                ui.add_space(8.0);
                let mode_tag = match selected_mode {
                    RuntimeModeSelection::Bundled => "Bundled llama-server",
                    RuntimeModeSelection::External => "External endpoint",
                };
                pill_badge(
                    ui,
                    mode_tag,
                    p.accent,
                    p.accent_tint,
                    Some(p.accent_border),
                    false,
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn_lbl = if app.testing_connection {
                        "Checking..."
                    } else {
                        "Test connection"
                    };
                    if primary_button(ui, btn_lbl, !app.testing_connection, p).clicked() {
                        app.start_connection_test(ui.ctx());
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(Frame::new().fill(p.bg_canvas).inner_margin(Margin::same(0)))
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .id_salt("backend_page_scroll")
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

                            let modes = [
                                (
                                    RuntimeModeSelection::Bundled,
                                    "Bundled llama-server",
                                    "Kiln starts and stops the bundled llama-server binary automatically with your local GGUF weights.",
                                ),
                                (
                                    RuntimeModeSelection::External,
                                    "External OpenAI-compatible endpoint",
                                    "Connect over HTTP to an external llama-server, Ollama, vLLM, or OpenAI-compatible API.",
                                ),
                            ];

                            let mut next_mode: Option<RuntimeModeSelection> = None;
                            let gap = 16.0;
                            let two_col = col_w >= 760.0;
                            let half_w = if two_col {
                                (col_w - gap) * 0.5
                            } else {
                                col_w
                            };

                            if two_col {
                                ui.horizontal_top(|ui| {
                                    for (idx, (mode, title, desc)) in modes.iter().enumerate() {
                                        if idx > 0 {
                                            ui.add_space(gap);
                                        }
                                        if render_mode_tile(
                                            ui,
                                            title,
                                            desc,
                                            *mode == selected_mode,
                                            half_w,
                                            p,
                                        ) {
                                            next_mode = Some(*mode);
                                        }
                                    }
                                });
                            } else {
                                for (mode, title, desc) in modes {
                                    if render_mode_tile(
                                        ui,
                                        title,
                                        desc,
                                        mode == selected_mode,
                                        half_w,
                                        p,
                                    ) {
                                        next_mode = Some(mode);
                                    }
                                    ui.add_space(8.0);
                                }
                            }

                            if let Some(m) = next_mode
                                && m != selected_mode
                            {
                                app.set_runtime_mode(m, ui.ctx());
                                dirty = true;
                            }

                            ui.add_space(16.0);

                            let cards_two_col = col_w >= 920.0;
                            let card_w = if cards_two_col {
                                (col_w - gap) * 0.5
                            } else {
                                col_w
                            };

                            if cards_two_col {
                                ui.horizontal_top(|ui| {
                                    dirty |= render_transport_card(ui, app, card_w, p);
                                    ui.add_space(gap);
                                    dirty |= render_hardware_card(ui, app, card_w, p);
                                });
                            } else {
                                dirty |= render_transport_card(ui, app, card_w, p);
                                ui.add_space(16.0);
                                dirty |= render_hardware_card(ui, app, card_w, p);
                            }

                            ui.add_space(28.0);
                        });
                    });
                });
        });

    if dirty {
        app.mark_dirty();
    }
}

fn render_mode_tile(
    ui: &mut Ui,
    title: &str,
    desc: &str,
    active: bool,
    width: f32,
    p: Palette,
) -> bool {
    let fill = if active { p.accent_tint } else { p.bg_surface };
    let stroke = if active { p.accent_border } else { p.border };

    let resp = Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((width - 32.0).max(160.0));
                ui.set_min_height(56.0);
                ui.horizontal(|ui| {
                    let dot_col = if active { p.accent } else { p.border_strong };
                    status_dot(ui, dot_col, active);
                    ui.label(
                        RichText::new(title)
                            .font(font_semibold(TEXT_SM))
                            .color(if active { p.accent } else { p.text_primary }),
                    );
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(desc)
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    resp.clicked()
}

fn render_transport_card(ui: &mut Ui, app: &mut KilnApp, width: f32, p: Palette) -> bool {
    let mut dirty = false;
    let mut browse_binary_clicked = false;
    let selected_mode = app.state.backend_config.runtime_selection();

    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.label(
                RichText::new("Connection settings")
                    .font(font_semibold(TEXT_BASE))
                    .color(p.text_primary),
            );
            ui.add_space(12.0);

            if selected_mode == RuntimeModeSelection::Bundled {
                let resolved = app.cached_resolved_binary_display().to_owned();
                ui.label(
                    RichText::new("Active inference binary")
                        .font(font_sans(TEXT_XS))
                        .color(p.text_secondary),
                );
                ui.add_space(4.0);
                Frame::new()
                    .fill(p.bg_code)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(resolved)
                                    .font(font_mono(TEXT_XS))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Custom llama-server binary override (optional)")
                        .font(font_sans(TEXT_XS))
                        .color(p.text_secondary),
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 94.0).max(140.0);
                    if ui
                        .add_sized(
                            Vec2::new(input_w, 32.0),
                            TextEdit::singleline(&mut app.state.backend_config.binary_path)
                                .hint_text("Leave blank to use bundled runtime/llama-server")
                                .font(font_mono(TEXT_XS)),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                    if secondary_button(ui, "Browse...", true, p).clicked() {
                        browse_binary_clicked = true;
                    }
                });
                ui.add_space(10.0);
            }

            let url_label = if selected_mode == RuntimeModeSelection::Bundled {
                "Base URL (synced from Server host and port)"
            } else {
                "Base URL"
            };
            ui.label(
                RichText::new(url_label)
                    .font(font_sans(TEXT_XS))
                    .color(p.text_secondary),
            );
            ui.add_space(3.0);
            let url_editable = selected_mode != RuntimeModeSelection::Bundled;
            ui.add_enabled_ui(url_editable, |ui| {
                if ui
                    .add_sized(
                        Vec2::new(ui.available_width(), 32.0),
                        TextEdit::singleline(&mut app.state.backend_config.base_url)
                            .hint_text("http://127.0.0.1:8080")
                            .font(font_mono(TEXT_SM)),
                    )
                    .changed()
                {
                    app.server_online = None;
                    dirty = true;
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Bearer API key (optional)")
                        .font(font_sans(TEXT_XS))
                        .color(p.text_secondary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let toggle_lbl = if app.show_api_key { "Hide" } else { "Show" };
                    if ghost_button(ui, toggle_lbl, p.text_muted, p).clicked() {
                        app.show_api_key = !app.show_api_key;
                    }
                });
            });
            ui.add_space(3.0);
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 32.0),
                    TextEdit::singleline(&mut app.state.backend_config.api_key)
                        .password(!app.show_api_key)
                        .hint_text("Optional (passed via LLAMA_API_KEY env)")
                        .font(font_mono(TEXT_XS)),
                )
                .changed()
            {
                dirty = true;
            }

            ui.add_space(10.0);
            let field_half = (ui.available_width() - 12.0) * 0.5;
            let stream_timeout_valid = app
                .timeout_input
                .trim()
                .parse::<u64>()
                .is_ok_and(|ms| ms >= 5_000);
            let probe_timeout_valid = app
                .probe_timeout_input
                .trim()
                .parse::<u64>()
                .is_ok_and(|ms| (1_000..=30_000).contains(&ms));

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new("Stream timeout (ms)")
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    if ui
                        .add_sized(
                            Vec2::new(field_half, 32.0),
                            TextEdit::singleline(&mut app.timeout_input).font(font_mono(TEXT_XS)),
                        )
                        .changed()
                        && let Ok(ms) = app.timeout_input.trim().parse::<u64>()
                        && ms >= 5_000
                    {
                        app.state.backend_config.timeout_ms = ms;
                        dirty = true;
                    }
                    if !stream_timeout_valid {
                        ui.label(
                            RichText::new("Must be >= 5000 ms")
                                .font(font_sans(TEXT_XS))
                                .color(p.status_err),
                        );
                    }
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new("Probe timeout (ms)")
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    if ui
                        .add_sized(
                            Vec2::new(field_half, 32.0),
                            TextEdit::singleline(&mut app.probe_timeout_input)
                                .font(font_mono(TEXT_XS)),
                        )
                        .changed()
                        && let Ok(ms) = app.probe_timeout_input.trim().parse::<u64>()
                        && (1_000..=30_000).contains(&ms)
                    {
                        app.state.backend_config.probe_timeout_ms = ms;
                        dirty = true;
                    }
                    if !probe_timeout_valid {
                        ui.label(
                            RichText::new("1000 – 30000 ms")
                                .font(font_sans(TEXT_XS))
                                .color(p.status_err),
                        );
                    }
                });
            });

            if selected_mode == RuntimeModeSelection::External {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            "Send llama.cpp extensions (top_k, repeat_penalty, thinking)",
                        )
                        .font(font_sans(TEXT_XS))
                        .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if toggle_switch(ui, &mut app.state.backend_config.llama_extensions, p)
                            .changed()
                        {
                            dirty = true;
                        }
                    });
                });
            }

            if let Some(res) = &app.connection_result {
                ui.add_space(12.0);
                let (accent, tint) = if res.ok {
                    (p.status_ok, p.status_ok_tint)
                } else {
                    (p.status_err, p.status_err_tint)
                };
                Frame::new()
                    .fill(tint)
                    .stroke(Stroke::new(1.0_f32, accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let title = if res.ok {
                                "Connection verified"
                            } else {
                                "Connection failed"
                            };
                            ui.label(
                                RichText::new(title)
                                    .font(font_semibold(TEXT_SM))
                                    .color(accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{} ms", res.latency_ms))
                                        .font(font_mono(TEXT_XS))
                                        .color(accent),
                                );
                            });
                        });
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new(&res.message)
                                .font(font_sans(TEXT_XS))
                                .color(p.text_secondary),
                        );
                        if !res.discovered_models.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "Models: {}",
                                    res.discovered_models.join(", ")
                                ))
                                .font(font_mono(TEXT_XS))
                                .color(p.text_muted),
                            );
                        }
                    });
            }
        });
    });

    if browse_binary_clicked {
        app.browse_binary_async(ui.ctx());
    }
    dirty
}

fn render_hardware_card(ui: &mut Ui, app: &mut KilnApp, width: f32, p: Palette) -> bool {
    let mut dirty = false;
    surface_frame(p).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width((width - 36.0).max(260.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Hardware & app preferences")
                        .font(font_semibold(TEXT_BASE))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if is_live_gpu_telemetry_available() {
                        pill_badge(
                            ui,
                            gpu_telemetry_badge_label(),
                            p.status_ok,
                            p.status_ok_tint,
                            None,
                            true,
                        );
                    } else {
                        pill_badge(ui, "manual profile", p.text_muted, p.bg_subtle, None, true);
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(gpu_telemetry_description())
                    .font(font_sans(TEXT_XS))
                    .color(p.text_secondary),
            );
            ui.add_space(12.0);

            ui.label(
                RichText::new("GPU name")
                    .font(font_sans(TEXT_XS))
                    .color(p.text_secondary),
            );
            ui.add_space(3.0);
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 32.0),
                    TextEdit::singleline(&mut app.state.hardware.gpu_name).font(font_sans(TEXT_SM)),
                )
                .changed()
            {
                dirty = true;
            }

            ui.add_space(10.0);
            let field_half = (ui.available_width() - 12.0) * 0.5;
            let vram_valid = app
                .hw_vram_input
                .trim()
                .parse::<f32>()
                .is_ok_and(|v| v >= 4.0);
            let ram_valid = app
                .hw_ram_input
                .trim()
                .parse::<f32>()
                .is_ok_and(|r| r >= 8.0);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new(if cfg!(target_os = "macos") {
                            "Metal GPU Memory (GB)"
                        } else {
                            "GPU VRAM (GB)"
                        })
                        .font(font_sans(TEXT_XS))
                        .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    let resp = ui.add_sized(
                        Vec2::new(field_half, 32.0),
                        TextEdit::singleline(&mut app.hw_vram_input).font(font_mono(TEXT_SM)),
                    );
                    app.vram_input_focused = resp.has_focus();
                    if resp.changed()
                        && let Ok(v) = app.hw_vram_input.trim().parse::<f32>()
                        && v >= 4.0
                    {
                        app.state.hardware.vram_gb = v;
                        dirty = true;
                    }
                    if !vram_valid {
                        ui.label(
                            RichText::new("Enter >= 4 GB")
                                .font(font_sans(TEXT_XS))
                                .color(p.status_err),
                        );
                    }
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(field_half);
                    ui.label(
                        RichText::new("System RAM (GB)")
                            .font(font_sans(TEXT_XS))
                            .color(p.text_secondary),
                    );
                    ui.add_space(3.0);
                    if ui
                        .add_sized(
                            Vec2::new(field_half, 32.0),
                            TextEdit::singleline(&mut app.hw_ram_input).font(font_mono(TEXT_SM)),
                        )
                        .changed()
                        && let Ok(r) = app.hw_ram_input.trim().parse::<f32>()
                        && r >= 8.0
                    {
                        app.state.hardware.system_ram_gb = r;
                        dirty = true;
                    }
                    if !ram_valid {
                        ui.label(
                            RichText::new("Enter >= 8 GB")
                                .font(font_sans(TEXT_XS))
                                .color(p.status_err),
                        );
                    }
                });
            });

            ui.add_space(10.0);
            ui.label(
                RichText::new("CPU profile")
                    .font(font_sans(TEXT_XS))
                    .color(p.text_secondary),
            );
            ui.add_space(3.0);
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 32.0),
                    TextEdit::singleline(&mut app.state.hardware.cpu_name).font(font_sans(TEXT_SM)),
                )
                .changed()
            {
                dirty = true;
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Skip startup intro animation")
                        .font(font_sans(TEXT_SM))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if toggle_switch(ui, &mut app.state.skip_startup_intro, p).changed() {
                        dirty = true;
                    }
                });
            });
        });
    });
    dirty
}
