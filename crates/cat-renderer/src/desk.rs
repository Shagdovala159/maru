use crate::draw_helpers::{
    GlyphTextCache, ScratchMasks, blit_premultiplied_at, draw_text_centered, ellipse_path,
    hsv_to_rgba8, polygon_path, polyline_path, round_stroke, rounded_rect_path, solid_paint,
};
use crate::pose::CatPose;
use cat_character::{DeskTheme, Rgba8};
use cat_rig::{DeskHandedness, KeyboardLayout, PhysicalKey, Vec2, VisualKeycap};
use fontdue::Font;
use tiny_skia::{FillRule, PathBuilder, Pixmap, Transform};

#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyboardCacheKey {
    theme: DeskTheme,
    handedness: DeskHandedness,
    level_keyboard: bool,
    flip_horizontal: bool,
    rotation_deg_10: i32,
    width: u32,
    height: u32,
}

/// Tight-cropped offscreen cache for the idle 3D mechanical keyboard chassis, resting keycaps,
/// and legends — blits only the ~18% keyboard footprint instead of the full canvas!
#[derive(Default)]
pub struct KeyboardCache {
    key: Option<KeyboardCacheKey>,
    pixmap: Option<Pixmap>,
    offset_x: i32,
    offset_y: i32,
}

impl KeyboardCache {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.pixmap = None;
        self.offset_x = 0;
        self.offset_y = 0;
    }
}

struct KeycapShades {
    top: Rgba8,
    skirt: Rgba8,
    highlight_alpha: u8,
}

fn keycap_shades(fill: Rgba8) -> KeycapShades {
    let dark = fill.luminance() < 0.45;
    let top = if dark {
        fill.blend(Rgba8::rgb(255, 255, 255), 0.10)
    } else {
        fill
    };
    let skirt = fill.blend(Rgba8::rgb(0, 0, 0), if dark { 0.30 } else { 0.24 });
    let highlight_alpha = if dark { 42 } else { 145 };
    KeycapShades {
        top,
        skirt,
        highlight_alpha,
    }
}

/// Draws a single 3D mechanical keycap (skirt + inset depressed top face + back-edge highlight + legend).
#[allow(clippy::too_many_arguments)]
fn draw_keycap(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    cap: VisualKeycap,
    theme: &DeskTheme,
    handedness: DeskHandedness,
    level: bool,
    press_glow: f32,
    marquee_strength: f32,
    marquee_color: Rgba8,
    transform: Transform,
) {
    let pad_u = 0.0028_f32;
    let pad_v = 0.014_f32;
    let u0 = cap.x_norm + pad_u;
    let u1 = cap.x_norm + cap.w_norm - pad_u;
    let v0 = (cap.row as f32) / 5.0 + pad_v;
    let v1 = (cap.row as f32 + 1.0) / 5.0 - pad_v;

    let su0 = 1.0 - u1;
    let su1 = 1.0 - u0;
    let sv0 = 1.0 - v1;
    let sv1 = 1.0 - v0;

    let q_tl = KeyboardLayout::screen_quad_point(su0, sv0, handedness, level);
    let q_tr = KeyboardLayout::screen_quad_point(su1, sv0, handedness, level);
    let q_br = KeyboardLayout::screen_quad_point(su1, sv1, handedness, level);
    let q_bl = KeyboardLayout::screen_quad_point(su0, sv1, handedness, level);

    // Base fill: accent key vs standard key, then solid emissive press glow (video style!) + marquee
    let mut fill = if cap.is_accent {
        theme.key_accent
    } else {
        theme.key_fill
    };
    if marquee_strength > 0.015 {
        let hot = marquee_color.blend(
            Rgba8::rgb(255, 255, 255),
            marquee_strength * marquee_strength * 0.5,
        );
        fill = fill.blend(hot, (marquee_strength * 0.85).min(0.9));
    }
    if press_glow > 0.01 {
        // Strong solid lighting so pressed keys pop unmistakably like the Littleone video!
        fill = fill.blend(theme.key_press_glow, (press_glow * 0.88).clamp(0.0, 0.92));
    }

    let shades = keycap_shades(fill);

    // 1. Skirt polygon (full keycap footprint)
    if let Some(skirt_path) = polygon_path(&[q_tl, q_tr, q_br, q_bl]) {
        pixmap.fill_path(
            &skirt_path,
            &solid_paint(shades.skirt),
            FillRule::Winding,
            transform,
            None,
        );
        let border_col = if press_glow > 0.1 {
            theme.key_press_glow.blend(Rgba8::rgb(0, 0, 0), 0.25)
        } else if marquee_strength > 0.10 {
            marquee_color.with_alpha((marquee_strength * 215.0).min(215.0) as u8)
        } else {
            theme.key_border
        };
        pixmap.stroke_path(
            &skirt_path,
            &solid_paint(border_col),
            &round_stroke(0.55),
            transform,
            None,
        );
    }

    // 2. Inset 3D top face (sinks ~1.44px downward into skirt when pressed!)
    let travel = press_glow.clamp(0.0, 1.0) * 0.032;
    let side = 0.0042_f32;
    let top_inset = 0.012 + travel;
    let bot_inset = 0.046 - travel;

    let t_su0 = (su0 + side).min((su0 + su1) * 0.5);
    let t_su1 = (su1 - side).max((su0 + su1) * 0.5);
    let t_sv0 = (sv0 + top_inset).min(sv1);
    let t_sv1 = (sv1 - bot_inset).max(t_sv0 + 0.002);

    let k_tl = KeyboardLayout::screen_quad_point(t_su0, t_sv0, handedness, level);
    let k_tr = KeyboardLayout::screen_quad_point(t_su1, t_sv0, handedness, level);
    let k_br = KeyboardLayout::screen_quad_point(t_su1, t_sv1, handedness, level);
    let k_bl = KeyboardLayout::screen_quad_point(t_su0, t_sv1, handedness, level);

    if let Some(top_path) = polygon_path(&[k_tl, k_tr, k_br, k_bl]) {
        pixmap.fill_path(
            &top_path,
            &solid_paint(shades.top),
            FillRule::Winding,
            transform,
            None,
        );
    }

    // 3. Crisp back-edge top highlight
    if let Some(hi_path) = polyline_path(&[k_tl, k_tr]) {
        pixmap.stroke_path(
            &hi_path,
            &solid_paint(Rgba8::rgba(255, 255, 255, shades.highlight_alpha)),
            &round_stroke(0.55),
            transform,
            None,
        );
    }

    // 4. Optional printed QWERTY legend ("Letters on the keycaps — one switch in Settings")
    if theme.show_keycap_legends {
        let dark_ink = if press_glow > 0.45 {
            theme.key_press_glow.luminance() >= 0.48
        } else if cap.is_accent {
            theme.key_accent.luminance() >= 0.48
        } else {
            theme.use_dark_legend()
        };
        let ink = if dark_ink {
            Rgba8::rgba(0x22, 0x24, 0x2A, 0xCC)
        } else {
            Rgba8::rgba(0xF6, 0xF7, 0xFA, 0xCC)
        };

        let center_su = if cap.key == PhysicalKey::Space {
            t_su0 + (t_su1 - t_su0) * 0.80
        } else {
            (t_su0 + t_su1) * 0.5
        };
        let center_sv = (t_sv0 + t_sv1) * 0.5;
        let center = KeyboardLayout::screen_quad_point(center_su, center_sv, handedness, level);

        if cap.key == PhysicalKey::Enter {
            // Vector return arrow facing the cat (rotated 180 deg)
            let p1 = Vec2::new(center.x - 4.0, center.y + 1.2);
            let p2 = Vec2::new(center.x - 4.0, center.y - 1.2);
            let p3 = Vec2::new(center.x + 3.8, center.y - 1.2);
            if let Some(arrow) = polyline_path(&[p1, p2, p3]) {
                pixmap.stroke_path(
                    &arrow,
                    &solid_paint(ink),
                    &round_stroke(0.95),
                    transform,
                    None,
                );
            }
            if let Some(head) = polyline_path(&[
                Vec2::new(center.x + 1.8, center.y - 2.6),
                p3,
                Vec2::new(center.x + 1.8, center.y + 0.2),
            ]) {
                pixmap.stroke_path(
                    &head,
                    &solid_paint(ink),
                    &round_stroke(0.95),
                    transform,
                    None,
                );
            }
        } else if cap.key == PhysicalKey::Backspace {
            // Vector backspace arrow facing the cat (rotated 180 deg: points right for viewer)
            let p0 = Vec2::new(center.x - 4.0, center.y);
            let p1 = Vec2::new(center.x + 4.0, center.y);
            if let Some(shaft) = polyline_path(&[p0, p1]) {
                pixmap.stroke_path(
                    &shaft,
                    &solid_paint(ink),
                    &round_stroke(0.95),
                    transform,
                    None,
                );
            }
            if let Some(head) = polyline_path(&[
                Vec2::new(center.x + 1.8, center.y - 1.7),
                p1,
                Vec2::new(center.x + 1.8, center.y + 1.7),
            ]) {
                pixmap.stroke_path(
                    &head,
                    &solid_paint(ink),
                    &round_stroke(0.95),
                    transform,
                    None,
                );
            }
        } else {
            let label = cap.key.legend();
            let px = if label.chars().count() == 1 { 5.2 } else { 3.7 };
            let rot = if level {
                std::f32::consts::PI
            } else {
                std::f32::consts::PI + 0.052
            };
            draw_text_centered(
                pixmap, font, text_cache, label, center, px, ink, rot, transform,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_static_keyboard_cropped(
    canvas_w: u32,
    canvas_h: u32,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    theme: &DeskTheme,
    handedness: DeskHandedness,
    level: bool,
    transform: Transform,
) -> Option<(Pixmap, i32, i32)> {
    let depth = 6.0_f32;
    let d_tl = KeyboardLayout::screen_quad_point(-0.015, -0.05, handedness, level);
    let d_tr = KeyboardLayout::screen_quad_point(1.015, -0.05, handedness, level);
    let d_br = KeyboardLayout::screen_quad_point(1.020, 1.05, handedness, level);
    let d_bl = KeyboardLayout::screen_quad_point(-0.020, 1.05, handedness, level);

    // Compute tight pixel bounding box around the keyboard chassis + shadow
    let corners = [
        d_tl + Vec2::new(-4.0, -4.0),
        d_tr + Vec2::new(4.0, -4.0),
        d_br + Vec2::new(5.0, depth + 6.0),
        d_bl + Vec2::new(-5.0, depth + 6.0),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for c in corners {
        let mut pt = tiny_skia::Point::from_xy(c.x, c.y);
        transform.map_point(&mut pt);
        min_x = min_x.min(pt.x);
        min_y = min_y.min(pt.y);
        max_x = max_x.max(pt.x);
        max_y = max_y.max(pt.y);
    }
    let ox = (min_x.floor() as i32 - 2).clamp(0, canvas_w as i32);
    let oy = (min_y.floor() as i32 - 2).clamp(0, canvas_h as i32);
    let x1 = (max_x.ceil() as i32 + 2).clamp(ox + 1, canvas_w as i32);
    let y1 = (max_y.ceil() as i32 + 2).clamp(oy + 1, canvas_h as i32);
    let crop_w = (x1 - ox) as u32;
    let crop_h = (y1 - oy) as u32;
    let local_ts = transform.post_translate(-(ox as f32), -(oy as f32));

    let mut pm = Pixmap::new(crop_w, crop_h)?;

    // 1. Soft desk drop shadow
    let sh_pts = [
        d_tl + Vec2::new(0.0, depth + 2.5),
        d_tr + Vec2::new(0.0, depth + 2.5),
        d_br + Vec2::new(1.5, depth + 3.5),
        d_bl + Vec2::new(-1.5, depth + 3.5),
    ];
    if let Some(sh_path) = polygon_path(&sh_pts) {
        pm.fill_path(
            &sh_path,
            &solid_paint(Rgba8::rgba(0, 0, 0, 56)),
            FillRule::Winding,
            local_ts,
            None,
        );
    }

    // 2. Chunky 3D mechanical keyboard case slab
    let base_pts = [
        d_tl,
        d_tr,
        d_br,
        d_br + Vec2::new(0.0, depth),
        d_bl + Vec2::new(0.0, depth),
        d_bl,
    ];
    if let Some(base_path) = polygon_path(&base_pts) {
        pm.fill_path(
            &base_path,
            &solid_paint(theme.kb_base),
            FillRule::Winding,
            local_ts,
            None,
        );
        pm.stroke_path(
            &base_path,
            &solid_paint(theme.kb_base.blend(Rgba8::rgb(0, 0, 0), 0.35)),
            &round_stroke(1.4),
            local_ts,
            None,
        );
    }

    // 3. Top deck recessed plate
    if let Some(deck_path) = polygon_path(&[d_tl, d_tr, d_br, d_bl]) {
        pm.fill_path(
            &deck_path,
            &solid_paint(theme.kb_deck),
            FillRule::Winding,
            local_ts,
            None,
        );
    }

    // 4. All resting keycaps
    for &cap in KeyboardLayout::keycaps() {
        draw_keycap(
            &mut pm,
            font,
            text_cache,
            cap,
            theme,
            handedness,
            level,
            0.0,
            0.0,
            Rgba8::rgb(255, 255, 255),
            local_ts,
        );
    }

    Some((pm, ox, oy))
}

/// Draws the 65% mechanical keyboard using the tight-cropped static offscreen cache + dynamic pressed keycaps & optional RGB marquee.
#[allow(clippy::too_many_arguments)]
pub fn draw_keyboard(
    pixmap: &mut Pixmap,
    cache: &mut KeyboardCache,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
    allow_cache: bool,
) {
    let caps = KeyboardLayout::keycaps();

    if allow_cache {
        let want_key = KeyboardCacheKey {
            theme: theme.clone(),
            handedness: pose.handedness,
            level_keyboard: pose.level_keyboard,
            flip_horizontal: pose.flip_horizontal,
            rotation_deg_10: (pose.rotation_deg * 10.0).round() as i32,
            width: pixmap.width(),
            height: pixmap.height(),
        };
        if (cache.key.as_ref() != Some(&want_key) || cache.pixmap.is_none())
            && let Some((pm, ox, oy)) = render_static_keyboard_cropped(
                pixmap.width(),
                pixmap.height(),
                font,
                text_cache,
                theme,
                pose.handedness,
                pose.level_keyboard,
                transform,
            )
        {
            cache.pixmap = Some(pm);
            cache.offset_x = ox;
            cache.offset_y = oy;
            cache.key = Some(want_key);
        }
        if let Some(cached) = cache.pixmap.as_ref() {
            blit_premultiplied_at(pixmap, cached, cache.offset_x, cache.offset_y);
        }
    } else if let Some((direct, ox, oy)) = render_static_keyboard_cropped(
        pixmap.width(),
        pixmap.height(),
        font,
        text_cache,
        theme,
        pose.handedness,
        pose.level_keyboard,
        transform,
    ) {
        blit_premultiplied_at(pixmap, &direct, ox, oy);
    }

    if pose.key_glows.is_empty() && !pose.marquee_enabled {
        return;
    }

    // Dynamic pass: optional RGB marquee wave + pressed/glowing keycaps + glow halos
    let mq_color = hsv_to_rgba8(pose.marquee_phase + 0.52, 0.55, 1.0, 255);
    let d_tl =
        KeyboardLayout::screen_quad_point(-0.015, -0.05, pose.handedness, pose.level_keyboard);
    let d_br = KeyboardLayout::screen_quad_point(1.020, 1.05, pose.handedness, pose.level_keyboard);
    let diag = d_br - d_tl;
    let diag_len2 = (diag.x * diag.x + diag.y * diag.y).max(1.0);

    for &cap in caps {
        let mut press_glow = pose.key_glows.get(&cap.key).copied().unwrap_or(0.0);
        if press_glow < 1.0 && !pose.key_glows.is_empty() {
            for (&k, &g) in &pose.key_glows {
                if k.visual_key() == cap.key && g > press_glow {
                    press_glow = g;
                }
            }
        }
        let mut mq_strength = 0.0_f32;
        if pose.marquee_enabled {
            let c = KeyboardLayout::canvas_point(
                cap.normalized_center().x,
                cap.normalized_center().y,
                pose.handedness,
                pose.level_keyboard,
            );
            let rel = c - d_tl;
            let t = ((rel.x * diag.x + rel.y * diag.y) / diag_len2).clamp(0.0, 1.0);
            let mut d = pose.marquee_phase - t;
            if d < 0.0 {
                d += 1.0;
            }
            mq_strength = (-d / 0.125).exp();
        }

        if press_glow > 0.01 || mq_strength > 0.02 {
            draw_keycap(
                pixmap,
                font,
                text_cache,
                cap,
                theme,
                pose.handedness,
                pose.level_keyboard,
                press_glow,
                mq_strength,
                mq_color,
                transform,
            );
        }
    }

    if pose.key_glows.is_empty() {
        return;
    }

    // Soft 2-ring emissive halos over actively pressed keys (fast zero-sqrt soft bloom!)
    for &cap in caps {
        let mut glow = pose.key_glows.get(&cap.key).copied().unwrap_or(0.0);
        if glow < 1.0 {
            for (&k, &g) in &pose.key_glows {
                if k.visual_key() == cap.key && g > glow {
                    glow = g;
                }
            }
        }
        if glow <= 0.05 {
            continue;
        }
        let c = KeyboardLayout::canvas_point(
            cap.normalized_center().x,
            cap.normalized_center().y,
            pose.handedness,
            pose.level_keyboard,
        );
        let r = 12.0 + 4.5 * glow;
        if let Some(outer) = ellipse_path(c.x, c.y, r, r * 0.72) {
            pixmap.fill_path(
                &outer,
                &solid_paint(theme.key_press_glow.with_alpha((32.0 * glow) as u8)),
                FillRule::Winding,
                transform,
                None,
            );
        }
        if let Some(inner) = ellipse_path(c.x, c.y, r * 0.56, r * 0.40) {
            pixmap.fill_path(
                &inner,
                &solid_paint(theme.key_press_glow.with_alpha((52.0 * glow) as u8)),
                FillRule::Winding,
                transform,
                None,
            );
        }
    }
}

/// Draws the 2D sliding mini mouse with independent Left/Right click illumination and animated scroll wheel.
pub fn draw_mouse(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let press_shift = pose
        .mouse_press_left
        .max(pose.mouse_press_right)
        .max(pose.mouse_press_middle)
        * 1.6;
    let center = pose.live_mouse_center() + Vec2::new(0.0, press_shift);
    let rot_deg = pose.handedness.mouse_rotation_rad().to_degrees();

    let mouse_ts = transform
        .pre_translate(center.x, center.y)
        .pre_rotate(rot_deg);

    // 1. Soft ground drop shadow
    if let Some(shadow) = ellipse_path(0.6, 3.0 - press_shift * 0.5, 14.0, 16.5) {
        pixmap.fill_path(
            &shadow,
            &solid_paint(Rgba8::rgba(0, 0, 0, 56)),
            FillRule::Winding,
            mouse_ts,
            None,
        );
    }

    // 2. Mouse body ellipse
    let Some(body_path) = ellipse_path(0.0, 0.0, 13.8, 17.0) else {
        return;
    };
    pixmap.fill_path(
        &body_path,
        &solid_paint(theme.mouse_body),
        FillRule::Winding,
        mouse_ts,
        None,
    );

    // 3. Independent Left & Right button illumination clipped cleanly inside the mouse body!
    if pose.mouse_press_left > 0.03 || pose.mouse_press_right > 0.03 {
        let b_rect = Some(body_path.bounds());
        masks.fill_primary(&body_path, mouse_ts);
        if pose.mouse_press_left > 0.03
            && let Some(half) = rounded_rect_path(0.0, 0.0, 15.0, 18.0, 0.0)
            && masks.fill_and_intersect_secondary(&half, mouse_ts, b_rect)
        {
            let glow = theme
                .mouse_click_glow
                .with_alpha((215.0 * pose.mouse_press_left.clamp(0.0, 1.0)) as u8);
            pixmap.fill_path(
                &body_path,
                &solid_paint(glow),
                FillRule::Winding,
                mouse_ts,
                masks.secondary_mask(),
            );
        }
        if pose.mouse_press_right > 0.03
            && let Some(half) = rounded_rect_path(-15.0, 0.0, 15.0, 18.0, 0.0)
            && masks.fill_and_intersect_secondary(&half, mouse_ts, b_rect)
        {
            let glow = theme
                .mouse_click_glow
                .with_alpha((215.0 * pose.mouse_press_right.clamp(0.0, 1.0)) as u8);
            pixmap.fill_path(
                &body_path,
                &solid_paint(glow),
                FillRule::Winding,
                mouse_ts,
                masks.secondary_mask(),
            );
        }
    }

    // 4. Button divider seam & subtle top contour
    if let Some(seam) = polyline_path(&[Vec2::new(0.0, 16.5), Vec2::new(0.0, 0.8)]) {
        pixmap.stroke_path(
            &seam,
            &solid_paint(theme.mouse_border.with_alpha(95)),
            &round_stroke(1.05),
            mouse_ts,
            None,
        );
    }
    // Slight arc separating button zone from palm rest
    let mut pb = PathBuilder::new();
    pb.move_to(-12.2, 0.8);
    pb.quad_to(0.0, -1.6, 12.2, 0.8);
    if let Some(cross) = pb.finish() {
        pixmap.stroke_path(
            &cross,
            &solid_paint(theme.mouse_border.with_alpha(55)),
            &round_stroke(0.9),
            mouse_ts,
            None,
        );
    }

    // 5. Animated scroll wheel (glows + rolling notch ticks when scrolling!)
    let wheel_press = pose.mouse_press_middle.clamp(0.0, 1.0) * 1.1;
    let wheel_y = 2.6 + wheel_press;
    let wheel_h = 8.4 - wheel_press;
    let wheel_col = theme
        .scroll_wheel
        .blend(theme.scroll_glow, pose.scroll_glow.clamp(0.0, 1.0))
        .blend(Rgba8::rgb(255, 255, 255), pose.mouse_press_middle * 0.45);

    if let Some(wheel) = rounded_rect_path(-2.1, wheel_y, 4.2, wheel_h, 2.0) {
        if pose.scroll_glow > 0.08
            && let Some(glow_ell) = ellipse_path(0.0, wheel_y + wheel_h * 0.5, 5.2, 6.8)
        {
            let gcol = theme
                .scroll_glow
                .with_alpha((95.0 * pose.scroll_glow.clamp(0.0, 1.0)) as u8);
            pixmap.fill_path(
                &glow_ell,
                &solid_paint(gcol),
                FillRule::Winding,
                mouse_ts,
                None,
            );
        }
        pixmap.fill_path(
            &wheel,
            &solid_paint(wheel_col),
            FillRule::Winding,
            mouse_ts,
            None,
        );

        // Moving tactile notch lines inside scroll wheel
        let phase = pose.scroll_wheel_phase.rem_euclid(1.0);
        for i in 0..3 {
            let frac = ((i as f32 + phase) / 3.0).rem_euclid(1.0);
            let ny = wheel_y + 1.1 + frac * (wheel_h - 2.2);
            if let Some(notch) = polyline_path(&[Vec2::new(-1.3, ny), Vec2::new(1.3, ny)]) {
                pixmap.stroke_path(
                    &notch,
                    &solid_paint(Rgba8::rgba(255, 255, 255, 145)),
                    &round_stroke(0.65),
                    mouse_ts,
                    None,
                );
            }
        }
        pixmap.stroke_path(
            &wheel,
            &solid_paint(theme.mouse_border.with_alpha(150)),
            &round_stroke(0.7),
            mouse_ts,
            None,
        );
    }

    // 6. Crisp mouse outer border
    pixmap.stroke_path(
        &body_path,
        &solid_paint(theme.mouse_border),
        &round_stroke(1.75),
        mouse_ts,
        None,
    );
}
