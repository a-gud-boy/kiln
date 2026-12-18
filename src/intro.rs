use std::f32::consts::{PI, TAU};
use std::time::Instant;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, Order, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};

use crate::theme::{Palette, font_bold, font_mono};
use crate::types::ThemeMode;

const TOTAL_DURATION_SECS: f32 = 2.05;
const EXIT_START_SECS: f32 = 1.52;
const SKIP_FADE_SECS: f32 = 0.22;

/// Choreographed startup intro animation built around the Kiln logo emblem.
pub struct StartupIntro {
    warmup_frames: u8,
    started_at: Option<Instant>,
    skip_started_at: Option<f32>,
    finished: bool,
}

impl StartupIntro {
    pub fn new(skip: bool) -> Self {
        Self {
            warmup_frames: 0,
            started_at: None,
            skip_started_at: None,
            finished: skip,
        }
    }

    pub fn is_active(&self) -> bool {
        !self.finished
    }

    /// Replays the startup animation from the beginning.
    pub fn restart(&mut self) {
        self.warmup_frames = 2;
        self.started_at = Some(Instant::now());
        self.skip_started_at = None;
        self.finished = false;
    }

    /// Renders the fullscreen intro overlay on top of the live workspace.
    /// Returns `true` while the animation is still active and needs continuous repaints.
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        p: Palette,
        theme: ThemeMode,
        status_line: &str,
    ) -> bool {
        if self.finished {
            return false;
        }

        // Wait 2 rendered frames before starting the clock so window mapping & font upload
        // latency on cold startup never skips the opening frames of the logo animation.
        let elapsed = if self.warmup_frames < 2 {
            self.warmup_frames += 1;
            0.0
        } else {
            let started = *self.started_at.get_or_insert_with(Instant::now);
            started.elapsed().as_secs_f32()
        };

        // Allow skipping gracefully via Escape, Space, or Enter.
        let key_skip = elapsed > 0.25
            && ctx.input(|i| {
                i.key_pressed(Key::Escape) || i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)
            });
        if key_skip && self.skip_started_at.is_none() {
            self.skip_started_at = Some(elapsed);
        }

        let exit_progress = if let Some(skip_t) = self.skip_started_at {
            ease_in_out_cubic(progress(elapsed, skip_t, skip_t + SKIP_FADE_SECS))
        } else {
            ease_in_out_cubic(progress(elapsed, EXIT_START_SECS, TOTAL_DURATION_SECS))
        };

        if exit_progress >= 1.0 {
            self.finished = true;
            return false;
        }

        let overlay_alpha = (1.0 - exit_progress).clamp(0.0, 1.0);
        let screen = ctx.screen_rect();

        let area_resp = egui::Area::new(Id::new("kiln_startup_intro_overlay"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .constrain(false)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                let painter = ui.painter_at(rect);

                paint_intro_frame(
                    &painter,
                    rect,
                    elapsed,
                    exit_progress,
                    overlay_alpha,
                    p,
                    theme,
                    status_line,
                );

                resp
            });

        if elapsed > 0.25 && area_resp.inner.clicked() && self.skip_started_at.is_none() {
            self.skip_started_at = Some(elapsed);
        }

        ctx.request_repaint();
        true
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_intro_frame(
    painter: &Painter,
    rect: Rect,
    t: f32,
    exit_progress: f32,
    overlay_alpha: f32,
    p: Palette,
    theme: ThemeMode,
    status_line: &str,
) {
    let center = rect.center();
    let lift_y = -14.0 * exit_progress;
    let logo_center = Pos2::new(center.x, center.y - 26.0 + lift_y);

    // 1. Solid studio backdrop matching active theme
    painter.rect_filled(rect, 0.0, p.bg_rail.gamma_multiply(overlay_alpha));

    // Soft atmospheric center radial lift behind the logo
    let vignette_col = match theme {
        ThemeMode::Dark => p.bg_surface,
        ThemeMode::Light => p.bg_canvas,
    };
    let vignette_r = rect.width().min(rect.height()) * 0.44;
    for i in (0..6).rev() {
        let frac = (i + 1) as f32 / 6.0;
        let a = (1.0 - frac * 0.78) * 0.12 * overlay_alpha;
        painter.circle_filled(
            logo_center,
            vignette_r * frac,
            vignette_col.gamma_multiply(a),
        );
    }

    // 2. Thermal aura blooming behind the logo
    let aura_in = ease_out_cubic(progress(t, 0.10, 0.78));
    let ignite_boost = (progress(t, 0.50, 0.68) * (1.0 - progress(t, 0.85, 1.35))).clamp(0.0, 1.0);
    let breathe = 1.0 + 0.045 * ((t - 0.55).max(0.0) * 3.8).sin();
    let aura_strength = match theme {
        ThemeMode::Dark => 0.15 + 0.07 * ignite_boost,
        ThemeMode::Light => 0.10 + 0.05 * ignite_boost,
    };
    if aura_in > 0.004 {
        let base_r = (148.0 + 22.0 * ignite_boost) * (0.70 + 0.30 * aura_in) * breathe;
        for step in (1..=8).rev() {
            let frac = step as f32 / 8.0;
            let ring_alpha = (1.0 - frac).powf(1.65) * aura_strength * aura_in * overlay_alpha;
            if ring_alpha > 0.001 {
                painter.circle_filled(
                    logo_center,
                    base_r * frac,
                    p.accent.gamma_multiply(ring_alpha),
                );
            }
        }
    }

    // 3. Precision pyrometer dial, orbiting accent arcs & corner brackets around the logo
    paint_logo_orbit_instruments(painter, logo_center, t, exit_progress, overlay_alpha, p);

    // 4. Twin ignition shockwave rings radiating outward from the logo when the spark block locks
    paint_ignition_shockwaves(painter, logo_center, t, overlay_alpha, p);

    // 5. Crisp geometric ember sparks radiating around the logo perimeter
    paint_logo_sparks(painter, logo_center, t, overlay_alpha, p);

    // 6. Hero sculpted Kiln logo tile + sequential geometric K & spark block assembly
    let tile_in = ease_out_quint(progress(t, 0.06, 0.46));
    let tile_scale = egui::lerp(0.82..=1.0, tile_in) * (1.0 + 0.04 * exit_progress);
    let tile_offset_y = (1.0 - tile_in) * 10.0;
    let tile_center = Pos2::new(logo_center.x, logo_center.y + tile_offset_y);
    let tile_size = 104.0 * tile_scale;
    let tile_rect = Rect::from_center_size(tile_center, Vec2::splat(tile_size));
    let tile_alpha = ease_out_cubic(progress(t, 0.05, 0.28)) * overlay_alpha;

    if tile_alpha > 0.004 {
        paint_animated_kiln_logo(painter, tile_rect, t, tile_alpha, p, theme);
    }

    // 7. Luminous perimeter trace sweeping symmetrically around the logo tile edge
    paint_logo_perimeter_trace(painter, tile_rect, t, overlay_alpha, p);

    // 8. Staggered "KILN" wordmark + hairline accent bar below the logo
    let wordmark_y = logo_center.y + 92.0;
    paint_staggered_wordmark(
        painter,
        Pos2::new(logo_center.x, wordmark_y),
        t,
        overlay_alpha,
        p,
    );

    let rule_y = wordmark_y + 24.0;
    let rule_expand = ease_out_cubic(progress(t, 0.62, 0.94));
    let rule_half_w = 78.0 * rule_expand;
    if rule_half_w > 1.0 {
        let track_left = logo_center.x - rule_half_w;
        let track_right = logo_center.x + rule_half_w;
        let track_rect = Rect::from_min_max(
            Pos2::new(track_left, rule_y - 0.75),
            Pos2::new(track_right, rule_y + 0.75),
        );
        painter.rect_filled(
            track_rect,
            CornerRadius::same(1),
            p.border_strong.gamma_multiply(0.60 * overlay_alpha),
        );

        let fill_t = ease_in_out_cubic(progress(t, 0.72, 1.40));
        if fill_t > 0.005 {
            let fill_right = egui::lerp(track_left..=track_right, fill_t);
            let fill_rect = Rect::from_min_max(
                Pos2::new(track_left, rule_y - 1.0),
                Pos2::new(fill_right, rule_y + 1.0),
            );
            painter.rect_filled(
                fill_rect,
                CornerRadius::same(1),
                p.accent.gamma_multiply(overlay_alpha),
            );
            if fill_t < 0.99 {
                painter.circle_filled(
                    Pos2::new(fill_right, rule_y),
                    2.6,
                    p.accent_hover.gamma_multiply(0.88 * overlay_alpha),
                );
            }
        }
    }

    // 9. Studio subtitle & live status readout
    let sub_t = ease_out_cubic(progress(t, 0.74, 1.04));
    if sub_t > 0.005 {
        let sub_y = rule_y + 20.0 + (1.0 - sub_t) * 5.0;
        painter.text(
            Pos2::new(logo_center.x, sub_y),
            Align2::CENTER_CENTER,
            "LOCAL MODEL STUDIO",
            font_mono(11.0),
            p.text_secondary.gamma_multiply(sub_t * overlay_alpha),
        );
    }

    let status_t = ease_out_cubic(progress(t, 0.86, 1.14));
    if status_t > 0.005 && !status_line.is_empty() {
        let status_y = rule_y + 39.0 + (1.0 - status_t) * 4.0;
        painter.text(
            Pos2::new(logo_center.x, status_y),
            Align2::CENTER_CENTER,
            status_line,
            font_mono(10.0),
            p.text_muted.gamma_multiply(0.85 * status_t * overlay_alpha),
        );
    }
}

/// Concentric precision instrument rings, tick marks, orbiting accent arcs, and corner brackets
/// framing the hero Kiln logo.
fn paint_logo_orbit_instruments(
    painter: &Painter,
    center: Pos2,
    t: f32,
    exit_progress: f32,
    overlay_alpha: f32,
    p: Palette,
) {
    let ring_in = ease_out_cubic(progress(t, 0.05, 0.62));
    if ring_in <= 0.004 {
        return;
    }

    let expand_out = 1.0 + 0.14 * exit_progress;
    let alpha = ring_in * overlay_alpha;

    // Outer calibrated pyrometer dial ring (subtle hairline + 24 radial ticks)
    let outer_r = egui::lerp(74.0..=92.0, ring_in) * expand_out;
    painter.circle_stroke(
        center,
        outer_r,
        Stroke::new(1.0_f32, p.border_strong.gamma_multiply(0.32 * alpha)),
    );

    // Slow precision rotation that decelerates smoothly into lock
    let dial_rot = -0.32 * (1.0 - ease_out_quint(progress(t, 0.04, 1.25))) + t * 0.06;
    let tick_count = 24;
    for i in 0..tick_count {
        let angle = dial_rot + (i as f32 / tick_count as f32) * TAU;
        let is_cardinal = i % 6 == 0;
        let len = if is_cardinal { 7.5 } else { 3.5 };
        let tick_a = if is_cardinal { 0.62 } else { 0.30 } * alpha;
        let tick_col = if is_cardinal {
            p.accent
        } else {
            p.border_strong
        };
        let r0 = outer_r + 2.0;
        let r1 = r0 + len;
        painter.line_segment(
            [polar(center, r0, angle), polar(center, r1, angle)],
            Stroke::new(
                if is_cardinal { 1.35_f32 } else { 1.0_f32 },
                tick_col.gamma_multiply(tick_a),
            ),
        );
    }

    // Inner tight orbit ring with two opposing Pyrometer Gold energy arcs sweeping around the logo
    let inner_r = egui::lerp(60.0..=72.0, ring_in) * expand_out;
    painter.circle_stroke(
        center,
        inner_r,
        Stroke::new(1.0_f32, p.border.gamma_multiply(0.45 * alpha)),
    );

    let arc_spin = ease_out_cubic(progress(t, 0.08, 1.38)) * PI * 1.18 + t * 0.22;
    let arc_span = egui::lerp(0.15..=0.92, ease_out_cubic(progress(t, 0.10, 0.56)))
        * (1.0 - 0.30 * progress(t, 1.05, 1.55));
    let arc_alpha = (0.82 * ring_in * (1.0 - 0.25 * progress(t, 1.15, 1.55))) * overlay_alpha;

    for pair in 0..2 {
        let base_angle = -PI * 0.75 + pair as f32 * PI + arc_spin;
        paint_tapered_arc(
            painter, center, inner_r, base_angle, arc_span, 2.0, p.accent, arc_alpha,
        );
        // Bright leading node on each orbiting arc
        let tip = polar(center, inner_r, base_angle + arc_span);
        painter.circle_filled(tip, 2.3, p.accent_hover.gamma_multiply(arc_alpha));
    }

    // Four machined corner viewfinder brackets framing the logo tile
    let bracket_in = ease_out_quint(progress(t, 0.12, 0.54));
    let bracket_half = egui::lerp(76.0..=64.0, bracket_in) + 16.0 * exit_progress;
    let bracket_len = 11.0 * bracket_in;
    let bracket_stroke = Stroke::new(
        1.25_f32,
        p.accent_border
            .gamma_multiply(0.75 * bracket_in * overlay_alpha),
    );
    let frame = Rect::from_center_size(center, Vec2::splat(bracket_half * 2.0));
    let corners = [
        (frame.left_top(), 1.0_f32, 1.0_f32),
        (frame.right_top(), -1.0_f32, 1.0_f32),
        (frame.left_bottom(), 1.0_f32, -1.0_f32),
        (frame.right_bottom(), -1.0_f32, -1.0_f32),
    ];
    for (corner, dx, dy) in corners {
        painter.line_segment(
            [corner, Pos2::new(corner.x + dx * bracket_len, corner.y)],
            bracket_stroke,
        );
        painter.line_segment(
            [corner, Pos2::new(corner.x, corner.y + dy * bracket_len)],
            bracket_stroke,
        );
    }
}

/// Twin shockwaves emanating cleanly from the logo on anchor-block ignition.
fn paint_ignition_shockwaves(
    painter: &Painter,
    center: Pos2,
    t: f32,
    overlay_alpha: f32,
    p: Palette,
) {
    let waves = [
        (0.50_f32, 1.18_f32, 52.0_f32, 146.0_f32, 1.7_f32),
        (0.60, 1.30, 56.0, 168.0, 1.0),
    ];
    for (start, end, r0, r1, width) in waves {
        let wt = progress(t, start, end);
        if wt > 0.0 && wt < 1.0 {
            let eased = ease_out_cubic(wt);
            let radius = egui::lerp(r0..=r1, eased);
            let alpha = (1.0 - wt).powf(2.0) * 0.46 * overlay_alpha;
            painter.circle_stroke(
                center,
                radius,
                Stroke::new(width * (1.0 - 0.55 * wt), p.accent.gamma_multiply(alpha)),
            );
        }
    }
}

/// Deterministic geometric micro-sparks drifting outward around the logo on ignition.
fn paint_logo_sparks(painter: &Painter, center: Pos2, t: f32, overlay_alpha: f32, p: Palette) {
    // (angle_rad, delay, start_r, travel_r, size, is_accent)
    const SPARKS: &[(f32, f32, f32, f32, f32, bool)] = &[
        (0.68, 0.50, 48.0, 62.0, 3.6, true),
        (0.96, 0.53, 50.0, 48.0, 2.6, false),
        (0.32, 0.55, 52.0, 54.0, 2.8, true),
        (-0.55, 0.52, 54.0, 58.0, 3.0, true),
        (-1.22, 0.57, 56.0, 46.0, 2.4, false),
        (-2.30, 0.54, 54.0, 54.0, 3.2, true),
        (2.42, 0.56, 52.0, 50.0, 2.6, false),
        (1.68, 0.58, 54.0, 44.0, 2.4, true),
        (-0.08, 0.60, 56.0, 48.0, 2.2, false),
        (-2.92, 0.62, 55.0, 46.0, 2.5, true),
    ];

    for &(angle, delay, start_r, travel_r, size, is_accent) in SPARKS {
        let st = progress(t, delay, delay + 0.78);
        if st <= 0.0 || st >= 1.0 {
            continue;
        }
        let eased = ease_out_cubic(st);
        let r = start_r + travel_r * eased;
        let drift_angle = angle + 0.12 * eased;
        let pos = polar(center, r, drift_angle);
        let fade_in = (st / 0.16).clamp(0.0, 1.0);
        let fade_out = (1.0 - st).powf(1.65);
        let alpha = fade_in * fade_out * 0.85 * overlay_alpha;
        let cur_size = size * (0.55 + 0.45 * (1.0 - st * 0.6));
        let col = if is_accent {
            p.accent_hover
        } else {
            p.text_primary
        };
        painter.rect_filled(
            Rect::from_center_size(pos, Vec2::splat(cur_size)),
            CornerRadius::same(1),
            col.gamma_multiply(alpha),
        );
    }
}

/// Sweeps a symmetric Pyrometer Gold highlight beam around the logo tile perimeter.
fn paint_logo_perimeter_trace(
    painter: &Painter,
    rect: Rect,
    t: f32,
    overlay_alpha: f32,
    p: Palette,
) {
    let trace_t = progress(t, 0.14, 0.74);
    if trace_t <= 0.0 || trace_t >= 1.0 {
        return;
    }

    let r = (rect.width() * 0.24).clamp(6.0, 28.0);
    let fade = (trace_t / 0.18).clamp(0.0, 1.0) * (1.0 - progress(trace_t, 0.70, 1.0));
    let alpha = fade * 0.92 * overlay_alpha;
    if alpha <= 0.005 {
        return;
    }

    let head = ease_in_out_cubic(trace_t);
    let tail = (head - 0.34).max(0.0);

    // Trace symmetrically down both left and right halves of the rounded square
    for dir in [-1.0_f32, 1.0_f32] {
        let steps = 22;
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            let s = egui::lerp(tail..=head, f);
            pts.push(sample_rounded_rect_half(rect, r, s, dir));
        }
        painter.add(Shape::line(
            pts,
            Stroke::new(2.0_f32, p.accent_hover.gamma_multiply(alpha)),
        ));
        let tip = sample_rounded_rect_half(rect, r, head, dir);
        painter.circle_filled(tip, 2.8, p.accent_hover.gamma_multiply(alpha));
    }
}

fn paint_animated_kiln_logo(
    painter: &Painter,
    rect: Rect,
    t: f32,
    alpha: f32,
    p: Palette,
    theme: ThemeMode,
) {
    let radius = CornerRadius::same((rect.width() * 0.24).round().clamp(6.0, 30.0) as u8);

    // Soft layered elevation shadow beneath the logo tile
    let shadow_alpha = match theme {
        ThemeMode::Dark => 0.42,
        ThemeMode::Light => 0.10,
    } * alpha;
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 8.0)).expand(4.0),
        radius,
        Color32::BLACK.gamma_multiply(shadow_alpha * 0.45),
    );
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 4.0)).expand(1.5),
        radius,
        Color32::BLACK.gamma_multiply(shadow_alpha),
    );

    // Border warms to accent_border on ignition, then settles to crisp architectural bevel
    let ignite_glow = (progress(t, 0.46, 0.70) * (1.0 - progress(t, 0.88, 1.32))).clamp(0.0, 1.0);
    let border_col = lerp_color(p.border_strong, p.accent, ignite_glow * 0.72);

    painter.rect(
        rect,
        radius,
        p.bg_surface.gamma_multiply(alpha),
        Stroke::new(1.5_f32, border_col.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );

    // Recessed precision inner frame hairline (inspired by kiln-icon.svg)
    let inner_rect = rect.shrink(6.0);
    let inner_radius =
        CornerRadius::same((inner_rect.width() * 0.20).round().clamp(3.0, 26.0) as u8);
    let inner_line_col = match theme {
        ThemeMode::Dark => Color32::WHITE.gamma_multiply(0.065 * alpha),
        ThemeMode::Light => p.border.gamma_multiply(0.65 * alpha),
    };
    painter.rect_stroke(
        inner_rect,
        inner_radius,
        Stroke::new(1.0_f32, inner_line_col),
        StrokeKind::Inside,
    );

    // Exact 32x32 logo glyph coordinate space matching `widgets::draw_kiln_glyph`
    let sx = rect.width() / 32.0;
    let sy = rect.height() / 32.0;
    let pt = |x: f32, y: f32| Pos2::new(rect.left() + x * sx, rect.top() + y * sy);
    let fg = p.accent.gamma_multiply(alpha);

    // Subtle warm interior kiln glow in the lower-right quadrant behind the anchor block
    let inner_glow_t = ease_out_cubic(progress(t, 0.44, 0.80));
    if inner_glow_t > 0.01 {
        let glow_center = pt(23.5, 22.0);
        let clipped = painter.with_clip_rect(rect.shrink(2.0));
        for step in (1..=4).rev() {
            let frac = step as f32 / 4.0;
            let a = (1.0 - frac * 0.75) * 0.14 * inner_glow_t * alpha;
            clipped.circle_filled(
                glow_center,
                rect.width() * 0.42 * frac,
                p.accent.gamma_multiply(a),
            );
        }
    }

    // 1. Vertical stem drops cleanly from top to bottom
    let stem_t = ease_out_cubic(progress(t, 0.18, 0.44));
    if stem_t > 0.005 {
        let stem_bottom = egui::lerp(8.2..=23.8, stem_t);
        painter.rect_filled(
            Rect::from_min_max(pt(8.8, 8.2), pt(12.2, stem_bottom)),
            0.0,
            fg,
        );
    }

    // 2. Upper diagonal arm sweeps outward from the central junction
    let top_arm_t = ease_out_cubic(progress(t, 0.28, 0.54));
    if top_arm_t > 0.005 {
        let p0 = lerp_pos(pt(12.0, 16.0), pt(17.8, 8.2), top_arm_t);
        let p1 = lerp_pos(pt(15.0, 16.0), pt(21.8, 8.2), top_arm_t);
        let p2 = pt(15.0, 16.0);
        let p3 = pt(12.0, 16.0);
        painter.add(Shape::convex_polygon(
            vec![p0, p1, p2, p3],
            fg,
            Stroke::NONE,
        ));
    }

    // 3. Lower diagonal arm sweeps downward-right from the central junction
    let bot_arm_t = ease_out_cubic(progress(t, 0.36, 0.62));
    if bot_arm_t > 0.005 {
        let p0 = pt(12.0, 15.6);
        let p1 = pt(15.2, 15.6);
        let p2 = lerp_pos(pt(15.2, 15.6), pt(22.2, 23.8), bot_arm_t);
        let p3 = lerp_pos(pt(12.0, 15.6), pt(18.1, 23.8), bot_arm_t);
        painter.add(Shape::convex_polygon(
            vec![p0, p1, p2, p3],
            fg,
            Stroke::NONE,
        ));
    }

    // 4. Precision anchor spark block pops into the lower-right corner
    let block_t = progress(t, 0.48, 0.72);
    if block_t > 0.005 {
        let scale = ease_out_back(block_t).max(0.0);
        let block_center = pt(23.9, 22.2);
        let block_size = Vec2::new(3.0 * sx * scale, 3.2 * sy * scale);
        let block_rect = Rect::from_center_size(block_center, block_size);

        let flash = (1.0 - block_t).powf(1.8);
        if flash > 0.02 {
            painter.circle_filled(
                block_center,
                (5.8 * sx) * (0.55 + 0.65 * block_t),
                p.accent_hover.gamma_multiply(0.38 * flash * alpha),
            );
        }

        let block_col = lerp_color(p.accent_hover, p.text_primary, ease_out_cubic(block_t));
        painter.rect_filled(
            block_rect,
            CornerRadius::same((sx * 0.95).round().max(1.0) as u8),
            block_col.gamma_multiply(alpha),
        );
    }

    // 5. Crisp diagonal specular metallic glint sweeping across the logo tile
    let glint_t = progress(t, 0.66, 1.12);
    if glint_t > 0.0 && glint_t < 1.0 {
        let clipped = painter.with_clip_rect(rect.shrink(3.0));
        let sweep = egui::lerp(-0.65..=1.65, ease_in_out_cubic(glint_t));
        let band_w = rect.width() * 0.28;
        let x0 = rect.left() + sweep * rect.width();
        let skew = rect.height() * 0.44;
        let quad = vec![
            Pos2::new(x0, rect.top() - 4.0),
            Pos2::new(x0 + band_w, rect.top() - 4.0),
            Pos2::new(x0 + band_w - skew, rect.bottom() + 4.0),
            Pos2::new(x0 - skew, rect.bottom() + 4.0),
        ];
        let sheen_peak = (glint_t * PI).sin();
        let sheen_alpha = match theme {
            ThemeMode::Dark => 0.13,
            ThemeMode::Light => 0.28,
        } * sheen_peak
            * alpha;
        clipped.add(Shape::convex_polygon(
            quad,
            Color32::WHITE.gamma_multiply(sheen_alpha),
            Stroke::NONE,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_tapered_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    span: f32,
    max_width: f32,
    color: Color32,
    alpha: f32,
) {
    let segs = 18;
    for i in 0..segs {
        let f0 = i as f32 / segs as f32;
        let f1 = (i + 1) as f32 / segs as f32;
        let a0 = start_angle + f0 * span;
        let a1 = start_angle + f1 * span;
        let weight = f1.powf(1.3);
        let seg_alpha = weight * alpha;
        if seg_alpha <= 0.004 {
            continue;
        }
        painter.line_segment(
            [polar(center, radius, a0), polar(center, radius, a1)],
            Stroke::new(
                (max_width * (0.45 + 0.55 * weight)).max(0.8),
                color.gamma_multiply(seg_alpha),
            ),
        );
    }
}

/// Parameterizes half of a rounded-square perimeter from top-center (`s = 0.0`)
/// to bottom-center (`s = 1.0`) along the right (`dir = 1.0`) or left (`dir = -1.0`) side.
fn sample_rounded_rect_half(rect: Rect, radius: f32, s: f32, dir: f32) -> Pos2 {
    let s = s.clamp(0.0, 1.0);
    let half_w = (rect.width() * 0.5 - radius).max(0.0);
    let side_h = (rect.height() - 2.0 * radius).max(0.0);
    let arc_len = 0.5 * PI * radius;
    let total = half_w + arc_len + side_h + arc_len + half_w;
    let d = s * total;

    let cx = rect.center().x;
    let top = rect.top();
    let bot = rect.bottom();
    let edge_x = if dir > 0.0 { rect.right() } else { rect.left() };

    if d <= half_w {
        Pos2::new(cx + dir * d, top)
    } else if d <= half_w + arc_len {
        let a = (d - half_w) / arc_len * (0.5 * PI);
        let corner_cx = edge_x - dir * radius;
        let corner_cy = top + radius;
        Pos2::new(
            corner_cx + dir * a.sin() * radius,
            corner_cy - a.cos() * radius,
        )
    } else if d <= half_w + arc_len + side_h {
        let y = top + radius + (d - half_w - arc_len);
        Pos2::new(edge_x, y)
    } else if d <= half_w + 2.0 * arc_len + side_h {
        let a = (d - half_w - arc_len - side_h) / arc_len * (0.5 * PI);
        let corner_cx = edge_x - dir * radius;
        let corner_cy = bot - radius;
        Pos2::new(
            corner_cx + dir * a.cos() * radius,
            corner_cy + a.sin() * radius,
        )
    } else {
        let rem = d - (half_w + 2.0 * arc_len + side_h);
        Pos2::new(edge_x - dir * (radius + rem), bot)
    }
}

fn paint_staggered_wordmark(
    painter: &Painter,
    center: Pos2,
    t: f32,
    overlay_alpha: f32,
    p: Palette,
) {
    let letters = ["K", "I", "L", "N"];
    let spacing = 22.0;
    let total_w = spacing * (letters.len() as f32 - 1.0);
    let start_x = center.x - total_w * 0.5;

    for (idx, ch) in letters.iter().enumerate() {
        let delay = 0.56 + idx as f32 * 0.045;
        let lt = ease_out_cubic(progress(t, delay, delay + 0.30));
        if lt <= 0.004 {
            continue;
        }
        let y_off = (1.0 - lt) * 9.0;
        let pos = Pos2::new(start_x + idx as f32 * spacing, center.y + y_off);
        painter.text(
            pos,
            Align2::CENTER_CENTER,
            *ch,
            font_bold(24.0),
            p.text_primary.gamma_multiply(lt * overlay_alpha),
        );
    }
}

fn polar(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    Pos2::new(
        center.x + angle.cos() * radius,
        center.y + angle.sin() * radius,
    )
}

fn progress(t: f32, start: f32, end: f32) -> f32 {
    if end <= start {
        return if t >= end { 1.0 } else { 0.0 };
    }
    ((t - start) / (end - start)).clamp(0.0, 1.0)
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn ease_out_quint(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv * inv
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

fn ease_out_back(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    let c1 = 1.35;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    Pos2::new(egui::lerp(a.x..=b.x, t), egui::lerp(a.y..=b.y, t))
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let blend = |c0: u8, c1: u8| -> u8 {
        ((c0 as f32) + ((c1 as f32) - (c0 as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        blend(a.r(), b.r()),
        blend(a.g(), b.g()),
        blend(a.b(), b.b()),
        blend(a.a(), b.a()),
    )
}
