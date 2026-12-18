use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};

use crate::types::ThemeMode;

pub const FONT_SEMIBOLD: &str = "ibm_plex_semibold";
pub const FONT_BOLD: &str = "ibm_plex_bold";

// Intentional studio typography scale (IBM Plex Sans + IBM Plex Mono)
pub const TEXT_HERO: f32 = 24.0;
pub const TEXT_TITLE: f32 = 19.0;
pub const TEXT_LG: f32 = 16.0;
pub const TEXT_BASE: f32 = 14.5;
pub const TEXT_SM: f32 = 13.0;
pub const TEXT_XS: f32 = 11.5;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_rail: Color32,
    pub bg_sidebar: Color32,
    pub bg_canvas: Color32,
    pub bg_surface: Color32,
    pub bg_subtle: Color32,
    pub bg_hover: Color32,
    pub bg_code: Color32,
    pub bg_code_inline: Color32,
    pub text_code_inline: Color32,

    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub border: Color32,
    pub border_strong: Color32,

    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_contrast: Color32,
    pub accent_tint: Color32,
    pub accent_border: Color32,

    pub status_ok: Color32,
    pub status_ok_tint: Color32,
    pub status_warn: Color32,
    pub status_err: Color32,
    pub status_err_tint: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            // "Porcelain & Kiln Bronze" — daylight-neutral architectural studio
            ThemeMode::Light => Self {
                bg_rail: Color32::from_rgb(0xE8, 0xEA, 0xEE),
                bg_sidebar: Color32::from_rgb(0xEF, 0xF1, 0xF4),
                bg_canvas: Color32::from_rgb(0xF6, 0xF7, 0xF9),
                bg_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_subtle: Color32::from_rgb(0xE8, 0xEB, 0xF0),
                bg_hover: Color32::from_rgb(0xDD, 0xE1, 0xE8),
                bg_code: Color32::from_rgb(0xF0, 0xF2, 0xF5),
                bg_code_inline: Color32::from_rgb(0xF4, 0xEC, 0xDF),
                text_code_inline: Color32::from_rgb(0x88, 0x4C, 0x07),

                text_primary: Color32::from_rgb(0x16, 0x18, 0x1D),
                text_secondary: Color32::from_rgb(0x4D, 0x52, 0x5E),
                text_muted: Color32::from_rgb(0x78, 0x7E, 0x8C),

                border: Color32::from_rgb(0xDC, 0xE0, 0xE6),
                border_strong: Color32::from_rgb(0xC2, 0xC8, 0xD2),

                accent: Color32::from_rgb(0xA6, 0x60, 0x0B),
                accent_hover: Color32::from_rgb(0x8B, 0x4F, 0x07),
                accent_contrast: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                accent_tint: Color32::from_rgb(0xFB, 0xF1, 0xE2),
                accent_border: Color32::from_rgb(0xE2, 0xBE, 0x8A),

                status_ok: Color32::from_rgb(0x16, 0x7D, 0x52),
                status_ok_tint: Color32::from_rgb(0xE4, 0xF5, 0xED),
                status_warn: Color32::from_rgb(0xA6, 0x60, 0x0B),
                status_err: Color32::from_rgb(0xC4, 0x38, 0x40),
                status_err_tint: Color32::from_rgb(0xFD, 0xEC, 0xED),
            },
            // "Smoked Basalt & Pyrometer Gold" — precision thermal hardware instrument
            ThemeMode::Dark => Self {
                bg_rail: Color32::from_rgb(0x0E, 0x0F, 0x12),
                bg_sidebar: Color32::from_rgb(0x11, 0x13, 0x17),
                bg_canvas: Color32::from_rgb(0x14, 0x15, 0x19),
                bg_surface: Color32::from_rgb(0x1B, 0x1D, 0x22),
                bg_subtle: Color32::from_rgb(0x23, 0x26, 0x2D),
                bg_hover: Color32::from_rgb(0x2B, 0x2F, 0x38),
                bg_code: Color32::from_rgb(0x0F, 0x11, 0x15),
                bg_code_inline: Color32::from_rgb(0x26, 0x20, 0x18),
                text_code_inline: Color32::from_rgb(0xEB, 0xBC, 0x72),

                text_primary: Color32::from_rgb(0xEF, 0xEC, 0xE6),
                text_secondary: Color32::from_rgb(0xA2, 0xA7, 0xB3),
                text_muted: Color32::from_rgb(0x6D, 0x72, 0x7F),

                border: Color32::from_rgb(0x24, 0x27, 0x30),
                border_strong: Color32::from_rgb(0x35, 0x3A, 0x46),

                accent: Color32::from_rgb(0xE4, 0xA1, 0x3B),
                accent_hover: Color32::from_rgb(0xF1, 0xB4, 0x55),
                accent_contrast: Color32::from_rgb(0x14, 0x15, 0x19),
                accent_tint: Color32::from_rgb(0x26, 0x20, 0x17),
                accent_border: Color32::from_rgb(0x5B, 0x43, 0x21),

                status_ok: Color32::from_rgb(0x3E, 0xCF, 0x8E),
                status_ok_tint: Color32::from_rgb(0x14, 0x27, 0x1F),
                status_warn: Color32::from_rgb(0xE4, 0xA1, 0x3B),
                status_err: Color32::from_rgb(0xE5, 0x6B, 0x6F),
                status_err_tint: Color32::from_rgb(0x2B, 0x18, 0x1A),
            },
        }
    }
}

pub fn font_sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_SEMIBOLD.into()))
}

#[allow(dead_code)]
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_BOLD.into()))
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "ibm_plex_sans".to_owned(),
        FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        FONT_SEMIBOLD.to_owned(),
        FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf")).into(),
    );
    fonts.font_data.insert(
        FONT_BOLD.to_owned(),
        FontData::from_static(include_bytes!("../assets/fonts/IBMPlexSans-Bold.ttf")).into(),
    );
    fonts.font_data.insert(
        "ibm_plex_mono".to_owned(),
        FontData::from_static(include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")).into(),
    );

    let mut extra_sans_fallbacks: Vec<String> = Vec::new();
    let mut extra_mono_fallbacks: Vec<String> = Vec::new();

    // Probe platform system font locations for math, symbols, and extended Unicode fallback.
    #[cfg(target_os = "macos")]
    let sans_candidates: &[(&str, &[&str])] = &[
        (
            "sys_apple_symbols",
            &["/System/Library/Fonts/Apple Symbols.ttf"],
        ),
        (
            "sys_arial_unicode",
            &[
                "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
                "/Library/Fonts/Arial Unicode.ttf",
            ],
        ),
    ];

    #[cfg(not(target_os = "macos"))]
    let sans_candidates: &[(&str, &[&str])] = &[
        (
            "sys_dejavu_sans",
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            ],
        ),
        (
            "sys_noto_math",
            &[
                "/usr/share/fonts/truetype/noto/NotoSansMath-Regular.ttf",
                "/usr/share/fonts/noto/NotoSansMath-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSansMath-Regular.ttf",
            ],
        ),
        (
            "sys_noto_sym2",
            &[
                "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
                "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSansSymbols2-Regular.ttf",
            ],
        ),
    ];
    for (key, paths) in sans_candidates {
        for path in *paths {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert((*key).to_owned(), FontData::from_owned(bytes).into());
                extra_sans_fallbacks.push((*key).to_owned());
                break;
            }
        }
    }

    #[cfg(target_os = "macos")]
    let mono_paths = [
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
    ];
    #[cfg(not(target_os = "macos"))]
    let mono_paths = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
    ];
    for path in mono_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "sys_dejavu_mono".to_owned(),
                FontData::from_owned(bytes).into(),
            );
            extra_mono_fallbacks.push("sys_dejavu_mono".to_owned());
            break;
        }
    }

    let default_prop_tail: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let prop_family = fonts.families.entry(FontFamily::Proportional).or_default();
    prop_family.insert(0, "ibm_plex_sans".to_owned());
    for (idx, fb) in extra_sans_fallbacks.iter().enumerate() {
        prop_family.insert(1 + idx, fb.clone());
    }

    let mono_family = fonts.families.entry(FontFamily::Monospace).or_default();
    mono_family.insert(0, "ibm_plex_mono".to_owned());
    let mut mono_pos = 1;
    for fb in &extra_mono_fallbacks {
        mono_family.insert(mono_pos, fb.clone());
        mono_pos += 1;
    }
    for fb in &extra_sans_fallbacks {
        mono_family.insert(mono_pos, fb.clone());
        mono_pos += 1;
    }

    let mut semibold_chain = vec![FONT_SEMIBOLD.to_owned(), "ibm_plex_sans".to_owned()];
    semibold_chain.extend(extra_sans_fallbacks.iter().cloned());
    semibold_chain.extend(default_prop_tail.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(FONT_SEMIBOLD.into()), semibold_chain);

    let mut bold_chain = vec![
        FONT_BOLD.to_owned(),
        FONT_SEMIBOLD.to_owned(),
        "ibm_plex_sans".to_owned(),
    ];
    bold_chain.extend(extra_sans_fallbacks);
    bold_chain.extend(default_prop_tail);
    fonts
        .families
        .insert(FontFamily::Name(FONT_BOLD.into()), bold_chain);

    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };

    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_surface;
    visuals.extreme_bg_color = p.bg_code;
    visuals.faint_bg_color = p.bg_subtle;
    visuals.code_bg_color = p.bg_code;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.accent_tint;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(match mode {
            ThemeMode::Dark => 130,
            ThemeMode::Light => 32,
        }),
    };
    visuals.window_shadow = visuals.popup_shadow;

    visuals.widgets.noninteractive.bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_subtle;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = p.bg_surface;
    visuals.widgets.inactive.weak_bg_fill = p.bg_surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = p.bg_subtle;
    visuals.widgets.hovered.weak_bg_fill = p.bg_subtle;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.active.bg_fill = p.bg_hover;
    visuals.widgets.active.weak_bg_fill = p.bg_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.open.bg_fill = p.bg_surface;
    visuals.widgets.open.weak_bg_fill = p.bg_surface;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent_border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(8);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_inner_margin = 3.0;
    style.spacing.combo_height = 280.0;
    style
        .text_styles
        .insert(egui::TextStyle::Body, font_sans(TEXT_BASE));
    style
        .text_styles
        .insert(egui::TextStyle::Button, font_sans(TEXT_SM));
    style
        .text_styles
        .insert(egui::TextStyle::Small, font_sans(TEXT_XS));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, font_semibold(TEXT_LG));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, font_mono(TEXT_SM));

    ctx.set_style(style);
    p
}
