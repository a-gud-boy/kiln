use eframe::egui::{
    self, Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui,
    Vec2,
};

use crate::app::{CMD_KEY_PREFIX, KilnApp};
use crate::data::SYSTEM_PROMPT_PRESETS;
use crate::theme::{Palette, TEXT_LG, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold};
use crate::types::KvCacheQuant;
use crate::widgets::{
    Icon, ghost_button, h_divider, icon_button, kiln_slider_f32, kiln_slider_u32,
    primary_button_wide, segmented_control, toggle_switch,
};

use super::format_int;

const CONTEXT_OPTIONS: &[u32] = &[4096, 8192, 16_384, 32_768, 65_536, 131_072];

pub fn render_inspector(ui: &mut Ui, app: &mut KilnApp, p: Palette) {
    // Aligned 48px Inspector Header
    egui::TopBottomPanel::top("inspector_header")
        .exact_height(48.0)
        .frame(
            Frame::new()
                .fill(p.bg_sidebar)
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show_separator_line(true)
        .show_inside(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("Parameters")
                        .font(font_semibold(TEXT_LG))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icon_button(ui, Icon::Close, 28.0, false, p.text_secondary, p)
                        .on_hover_text(format!("Close parameters ({CMD_KEY_PREFIX}I)"))
                        .clicked()
                    {
                        app.inspector_open = false;
                    }
                    if icon_button(ui, Icon::Refresh, 28.0, false, p.text_secondary, p)
                        .on_hover_text("Reset parameters to defaults")
                        .clicked()
                    {
                        app.reset_params();
                    }
                });
            });
        });

    let max_layers = app.active_model().map(|m| m.layers.max(1)).unwrap_or(40);
    let mut dirty = false;
    let mut dirty_conv_id: Option<String> = None;

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(p.bg_sidebar)
                .inner_margin(Margin::same(0)),
        )
        .show_inside(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("inspector_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // Per-chat vs Global System Prompt
                        let active_conv_idx = app.active_conversation_idx();
                        let has_conv_override = active_conv_idx.is_some_and(|i| {
                            app.state.conversations[i].system_prompt_override.is_some()
                        });

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if has_conv_override {
                                    "Chat system prompt"
                                } else {
                                    "System prompt"
                                })
                                .font(font_semibold(TEXT_SM))
                                .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let current_text = active_conv_idx
                                    .and_then(|i| {
                                        app.state.conversations[i].system_prompt_override.clone()
                                    })
                                    .unwrap_or_else(|| app.state.params.system_prompt.clone());

                                let current_preset = SYSTEM_PROMPT_PRESETS
                                    .iter()
                                    .find(|pr| pr.prompt == current_text)
                                    .map(|pr| pr.label)
                                    .unwrap_or("Custom");

                                egui::ComboBox::from_id_salt("inspector_preset")
                                    .width(126.0)
                                    .selected_text(
                                        RichText::new(current_preset)
                                            .font(font_sans(TEXT_XS))
                                            .color(p.text_secondary),
                                    )
                                    .show_ui(ui, |ui| {
                                        for preset in SYSTEM_PROMPT_PRESETS {
                                            if ui
                                                .selectable_label(
                                                    current_text == preset.prompt,
                                                    RichText::new(preset.label)
                                                        .font(font_sans(TEXT_SM)),
                                                )
                                                .clicked()
                                            {
                                                if has_conv_override
                                                    && let Some(cidx) = active_conv_idx
                                                {
                                                    app.state.conversations[cidx]
                                                        .system_prompt_override =
                                                        Some(preset.prompt.to_owned());
                                                    dirty_conv_id = Some(
                                                        app.state.conversations[cidx].id.clone(),
                                                    );
                                                } else {
                                                    app.state.params.system_prompt =
                                                        preset.prompt.to_owned();
                                                    dirty = true;
                                                }
                                            }
                                        }
                                    });
                            });
                        });

                        if let Some(cidx) = active_conv_idx {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let mut per_chat = app.state.conversations[cidx]
                                    .system_prompt_override
                                    .is_some();
                                ui.label(
                                    RichText::new(if per_chat {
                                        "Scoped to this conversation"
                                    } else {
                                        "Using global default"
                                    })
                                    .font(font_sans(TEXT_XS))
                                    .color(p.text_muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let toggle_lbl = if per_chat {
                                        "Use global"
                                    } else {
                                        "Customize for chat"
                                    };
                                    if ghost_button(ui, toggle_lbl, p.accent, p).clicked() {
                                        per_chat = !per_chat;
                                        if per_chat {
                                            app.state.conversations[cidx].system_prompt_override =
                                                Some(app.state.params.system_prompt.clone());
                                        } else {
                                            app.state.conversations[cidx].system_prompt_override =
                                                None;
                                        }
                                        dirty_conv_id =
                                            Some(app.state.conversations[cidx].id.clone());
                                    }
                                });
                            });
                        }

                        ui.add_space(6.0);
                        Frame::new()
                            .fill(p.bg_canvas)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                let changed = if let Some(cidx) = active_conv_idx
                                    && let Some(ref mut ov) =
                                        app.state.conversations[cidx].system_prompt_override
                                {
                                    let c = ui
                                        .add_sized(
                                            Vec2::new(ui.available_width(), 72.0),
                                            TextEdit::multiline(ov)
                                                .font(font_sans(TEXT_SM))
                                                .frame(false)
                                                .desired_rows(3),
                                        )
                                        .changed();
                                    if c {
                                        dirty_conv_id =
                                            Some(app.state.conversations[cidx].id.clone());
                                    }
                                    c
                                } else {
                                    ui.add_sized(
                                        Vec2::new(ui.available_width(), 72.0),
                                        TextEdit::multiline(&mut app.state.params.system_prompt)
                                            .font(font_sans(TEXT_SM))
                                            .frame(false)
                                            .desired_rows(3),
                                    )
                                    .changed()
                                };
                                if changed && dirty_conv_id.is_none() {
                                    dirty = true;
                                }
                            });

                        ui.add_space(16.0);
                        h_divider(ui, p.border);
                        ui.add_space(14.0);

                        // Sampling section
                        dirty |= slider_f32(
                            ui,
                            "Temperature",
                            &mut app.state.params.temperature,
                            0.0..=1.5,
                            0.05,
                            p,
                        );
                        dirty |= slider_f32(
                            ui,
                            "Top P",
                            &mut app.state.params.top_p,
                            0.1..=1.0,
                            0.02,
                            p,
                        );
                        dirty |=
                            slider_u32(ui, "Top K", &mut app.state.params.top_k, 1..=100, 1.0, p);
                        dirty |= slider_f32(
                            ui,
                            "Repeat penalty",
                            &mut app.state.params.repeat_penalty,
                            1.0..=1.4,
                            0.02,
                            p,
                        );
                        dirty |= slider_u32(
                            ui,
                            "Max tokens",
                            &mut app.state.params.max_tokens,
                            256..=32_768,
                            256.0,
                            p,
                        );

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let half = (ui.available_width() - 8.0) * 0.5;
                            ui.vertical(|ui| {
                                ui.set_width(half);
                                ui.label(
                                    RichText::new("Seed")
                                        .font(font_sans(TEXT_XS))
                                        .color(p.text_muted),
                                );
                                ui.add_space(3.0);
                                Frame::new()
                                    .fill(p.bg_canvas)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        if ui
                                            .add_sized(
                                                Vec2::new((half - 18.0).max(40.0), 18.0),
                                                TextEdit::singleline(&mut app.state.params.seed)
                                                    .hint_text("Random")
                                                    .font(font_mono(TEXT_XS))
                                                    .frame(false),
                                            )
                                            .changed()
                                        {
                                            app.state.params.seed.retain(|c| c.is_ascii_digit());
                                            dirty = true;
                                        }
                                    });
                            });
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.set_width(half);
                                ui.label(
                                    RichText::new("Stop sequences")
                                        .font(font_sans(TEXT_XS))
                                        .color(p.text_muted),
                                );
                                ui.add_space(3.0);
                                Frame::new()
                                    .fill(p.bg_canvas)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        if ui
                                            .add_sized(
                                                Vec2::new((half - 18.0).max(40.0), 18.0),
                                                TextEdit::singleline(
                                                    &mut app.state.params.stop_sequences,
                                                )
                                                .hint_text("Model default EOS")
                                                .font(font_mono(TEXT_XS))
                                                .frame(false),
                                            )
                                            .changed()
                                        {
                                            dirty = true;
                                        }
                                    });
                            });
                        });

                        ui.add_space(16.0);
                        h_divider(ui, p.border);
                        ui.add_space(14.0);

                        // Runtime section
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Context window")
                                    .font(font_sans(TEXT_SM))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                egui::ComboBox::from_id_salt("inspector_ctx")
                                    .width(96.0)
                                    .selected_text(
                                        RichText::new(format!(
                                            "{}",
                                            app.state.params.context_length
                                        ))
                                        .font(font_mono(TEXT_XS))
                                        .color(p.text_primary),
                                    )
                                    .show_ui(ui, |ui| {
                                        for &ctx_val in CONTEXT_OPTIONS {
                                            if ui
                                                .selectable_label(
                                                    app.state.params.context_length == ctx_val,
                                                    RichText::new(format!(
                                                        "{} tokens",
                                                        format_int(ctx_val as usize)
                                                    ))
                                                    .font(font_mono(TEXT_XS)),
                                                )
                                                .clicked()
                                            {
                                                app.state.params.context_length = ctx_val;
                                                dirty = true;
                                            }
                                        }
                                    });
                            });
                        });

                        ui.add_space(10.0);
                        let mut layers = app.state.params.gpu_layers.min(max_layers);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("GPU offload layers")
                                    .font(font_sans(TEXT_SM))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{layers}/{max_layers}"))
                                        .font(font_mono(TEXT_XS))
                                        .color(p.accent),
                                );
                            });
                        });
                        if kiln_slider_u32(ui, &mut layers, 0..=max_layers, 1, p) {
                            app.state.params.gpu_layers = layers;
                            dirty = true;
                        }

                        ui.add_space(12.0);
                        dirty |= switch_row(
                            ui,
                            "Reasoning trace",
                            &mut app.state.params.enable_reasoning,
                            p,
                        );
                        dirty |= switch_row(
                            ui,
                            "Flash Attention",
                            &mut app.state.params.flash_attention,
                            p,
                        );
                        dirty |= switch_row(ui, "Lazy mmap", &mut app.state.params.lazy_mmap, p);

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("KV cache quantization")
                                .font(font_sans(TEXT_SM))
                                .color(p.text_primary),
                        );
                        ui.add_space(6.0);
                        let kv_opts = [
                            (KvCacheQuant::Fp16, KvCacheQuant::Fp16.as_str()),
                            (KvCacheQuant::Q8_0, KvCacheQuant::Q8_0.as_str()),
                            (KvCacheQuant::Q4_0, KvCacheQuant::Q4_0.as_str()),
                        ];
                        if segmented_control(
                            ui,
                            &kv_opts,
                            &mut app.state.params.kv_cache_quant,
                            true,
                            true,
                            p,
                        ) {
                            dirty = true;
                        }

                        if app.bundled_server_needs_restart() {
                            ui.add_space(14.0);
                            if primary_button_wide(ui, "Apply & restart server", true, p).clicked()
                            {
                                app.restart_bundled_server();
                            }
                        }

                        ui.add_space(12.0);
                    });
                });
        });

    if let Some(cid) = dirty_conv_id {
        app.mark_conv_dirty(&cid);
    } else if dirty {
        app.mark_dirty();
    }
}

fn slider_f32(
    ui: &mut Ui,
    label: &str,
    val: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    p: Palette,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(font_sans(TEXT_SM))
                .color(p.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{:.2}", *val))
                    .font(font_mono(TEXT_XS))
                    .color(p.accent),
            );
        });
    });
    let changed = kiln_slider_f32(ui, val, range, step as f32, p);
    ui.add_space(6.0);
    changed
}

fn slider_u32(
    ui: &mut Ui,
    label: &str,
    val: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    step: f64,
    p: Palette,
) -> bool {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(font_sans(TEXT_SM))
                .color(p.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}", *val))
                    .font(font_mono(TEXT_XS))
                    .color(p.accent),
            );
        });
    });
    let changed = kiln_slider_u32(ui, val, range, step as u32, p);
    ui.add_space(6.0);
    changed
}

fn switch_row(ui: &mut Ui, label: &str, on: &mut bool, p: Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(font_sans(TEXT_SM))
                .color(p.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if toggle_switch(ui, on, p).changed() {
                changed = true;
            }
        });
    });
    ui.add_space(5.0);
    changed
}
