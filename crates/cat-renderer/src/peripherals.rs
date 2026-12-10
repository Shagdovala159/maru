//! Procedural `tiny-skia` renderers for Phase 5 desk peripherals:
//! - 2.5D Pen Tablet + 28-point decaying ink trail + parked/held stylus
//! - Floating Gamepad (Xbox / PlayStation / Switch Pro) + 3-coil helical tail wrap + button badges

use crate::draw_helpers::{
    GlyphTextCache, ScratchMasks, draw_text_centered, ellipse_path, polygon_path, polyline_path,
    round_stroke, rounded_rect_path, solid_paint,
};
use crate::pose::CatPose;
use cat_character::{CatCharacterSpec, DeskTheme, Rgba8};
use cat_rig::{
    DeskHandedness, GAMEPAD_BADGE_X, GAMEPAD_BADGE_Y, GAMEPAD_TAIL_WIDTH, GamepadBoard, GamepadKey,
    GamepadLayout, GamepadTailPath, STYLUS_BARREL_GRIP_DISTANCE, STYLUS_BASE_ANGLE_LEFT_HANDED,
    STYLUS_BASE_ANGLE_RIGHT_HANDED, Vec2, tablet_quad_point,
};
use fontdue::Font;
use tiny_skia::{FillRule, PathBuilder, Pixmap, Transform};

// ============================================================================
// 1. 2.5D Pen Tablet & Stylus
// ============================================================================

/// Renders Maru's 2.5D graphics tablet (themed dynamically from `DeskTheme`) with status LED,
/// 4 ExpressKeys, recessed drawing pad, 28-point fading ink trail, and nib contact halo.
pub fn draw_pen_tablet(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let h = pose.handedness;
    let tl = tablet_quad_point(0.0, 0.0, h);
    let tr = tablet_quad_point(1.0, 0.0, h);
    let bl = tablet_quad_point(0.0, 1.0, h);
    let br = tablet_quad_point(1.0, 1.0, h);
    let depth = 3.6_f32;

    let base_col = theme.kb_base;
    let body_col = theme.kb_deck;
    let pad_col = body_col.blend(Rgba8::rgb(255, 255, 255), 0.10);
    let key_col = body_col.blend(Rgba8::rgb(255, 255, 255), 0.22);
    let accent_col = theme.key_accent;
    let ink_col = theme.key_press_glow;

    // 1. Soft drop shadow
    if let Some(sp) = polygon_path(&[
        Vec2::new(tl.x, tl.y + depth + 2.0),
        Vec2::new(tr.x, tr.y + depth + 2.0),
        Vec2::new(br.x, br.y + depth + 2.6),
        Vec2::new(bl.x, bl.y + depth + 2.6),
    ]) {
        let shadow = solid_paint(Rgba8::rgba(0, 0, 0, 56));
        pixmap.fill_path(&sp, &shadow, FillRule::Winding, transform, None);
        pixmap.stroke_path(&sp, &shadow, &round_stroke(3.0), transform, None);
    }

    // 2. Lower 3D slab
    if let Some(lp) = polygon_path(&[
        Vec2::new(tl.x, tl.y + depth),
        Vec2::new(tr.x, tr.y + depth),
        Vec2::new(br.x, br.y + depth),
        Vec2::new(bl.x, bl.y + depth),
    ]) {
        let bp = solid_paint(base_col);
        pixmap.fill_path(&lp, &bp, FillRule::Winding, transform, None);
        pixmap.stroke_path(&lp, &bp, &round_stroke(2.5), transform, None);
    }

    // 3. Top deck body + rim highlight
    if let Some(tp) = polygon_path(&[tl, tr, br, bl]) {
        let bp = solid_paint(body_col);
        pixmap.fill_path(&tp, &bp, FillRule::Winding, transform, None);
        pixmap.stroke_path(&tp, &bp, &round_stroke(2.0), transform, None);
        pixmap.stroke_path(
            &tp,
            &solid_paint(Rgba8::rgba(255, 255, 255, 42)),
            &round_stroke(0.9),
            transform,
            None,
        );
    }

    // 4. Recessed active drawing surface (ExpressKeys sit on the outer edge for either handedness)
    let (u0, u1, key_u0, key_u1, led_u) = match h {
        DeskHandedness::RightHanded => (0.21_f32, 0.94_f32, 0.06_f32, 0.15_f32, 0.105_f32),
        DeskHandedness::LeftHanded => (0.06_f32, 0.79_f32, 0.85_f32, 0.94_f32, 0.895_f32),
    };
    let p_tl = tablet_quad_point(u0, 0.11, h);
    let p_tr = tablet_quad_point(u1, 0.11, h);
    let p_br = tablet_quad_point(u1, 0.89, h);
    let p_bl = tablet_quad_point(u0, 0.89, h);
    let pad_path = polygon_path(&[p_tl, p_tr, p_br, p_bl]);
    if let Some(ref pp) = pad_path {
        pixmap.fill_path(
            pp,
            &solid_paint(pad_col),
            FillRule::Winding,
            transform,
            None,
        );
    }

    // Corner L-brackets marking the active drawing bounds
    let corner_paint = solid_paint(Rgba8::rgba(255, 255, 255, 92));
    let corner_stroke = round_stroke(0.95);
    let corners = [
        (u0 + 0.03, 0.15, 0.07, 0.11),
        (u1 - 0.03, 0.15, -0.07, 0.11),
        (u0 + 0.03, 0.85, 0.07, -0.11),
        (u1 - 0.03, 0.85, -0.07, -0.11),
    ];
    for (cu, cv, du, dv) in corners {
        let pt = tablet_quad_point(cu, cv, h);
        let ph = tablet_quad_point(cu + du, cv, h);
        let pv = tablet_quad_point(cu, cv + dv, h);
        if let Some(line) = polyline_path(&[ph, pt, pv]) {
            pixmap.stroke_path(&line, &corner_paint, &corner_stroke, transform, None);
        }
    }

    // Status LED + 4 ExpressKeys
    let led_col = if pose.tablet_pen_press > 0.15 {
        ink_col
    } else {
        accent_col
    };
    let led_pt = tablet_quad_point(led_u, 0.14, h);
    if let Some(glow) = ellipse_path(led_pt.x, led_pt.y, 3.6, 3.6) {
        pixmap.fill_path(
            &glow,
            &solid_paint(led_col.with_alpha(96)),
            FillRule::Winding,
            transform,
            None,
        );
    }
    if let Some(dot) = ellipse_path(led_pt.x, led_pt.y, 1.4, 1.4) {
        pixmap.fill_path(
            &dot,
            &solid_paint(led_col),
            FillRule::Winding,
            transform,
            None,
        );
    }

    let kp = solid_paint(key_col);
    for kv in [0.28_f32, 0.44, 0.60, 0.76] {
        if let Some(kpoly) = polygon_path(&[
            tablet_quad_point(key_u0, kv - 0.05, h),
            tablet_quad_point(key_u1, kv - 0.05, h),
            tablet_quad_point(key_u1, kv + 0.05, h),
            tablet_quad_point(key_u0, kv + 0.05, h),
        ]) {
            pixmap.fill_path(&kpoly, &kp, FillRule::Winding, transform, None);
        }
    }

    // 5. Clipped live fading ink trail (up to 28 samples)
    if pose.tablet_trail.len() >= 2
        && let Some(ref pp) = pad_path
        && let Some(mask) = masks.fill_primary(pp, transform)
    {
        for pair in pose.tablet_trail.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if a.point.distance(b.point) > 22.0 {
                continue;
            }
            let life = (1.0 - b.age / 0.72).clamp(0.0, 1.0);
            if life <= 0.01 {
                continue;
            }
            if let Some(seg) = polyline_path(&[a.point, b.point]) {
                pixmap.stroke_path(
                    &seg,
                    &solid_paint(ink_col.with_alpha((life * 224.0) as u8)),
                    &round_stroke(1.2 + life * 1.4),
                    transform,
                    Some(mask),
                );
            }
        }
    }

    // 6. Nib contact glow when pressing stylus onto pad
    let holding_pen = match h {
        DeskHandedness::RightHanded => pose.left_paw_on_mouse,
        DeskHandedness::LeftHanded => pose.right_paw_on_mouse,
    };
    if holding_pen && pose.tablet_pen_press > 0.08 {
        let nib = pose.tablet_nib;
        let r = 6.5 + pose.tablet_pen_press * 3.5;
        if let Some(outer) = ellipse_path(nib.x, nib.y, r, r) {
            pixmap.fill_path(
                &outer,
                &solid_paint(ink_col.with_alpha((60.0 * pose.tablet_pen_press) as u8)),
                FillRule::Winding,
                transform,
                None,
            );
        }
        if let Some(inner) = ellipse_path(nib.x, nib.y, r * 0.45, r * 0.45) {
            pixmap.fill_path(
                &inner,
                &solid_paint(ink_col.with_alpha((125.0 * pose.tablet_pen_press) as u8)),
                FillRule::Winding,
                transform,
                None,
            );
        }
    }
}

fn draw_stylus_body(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    len: f32,
    theme: &DeskTheme,
    pressed: f32,
    transform: Transform,
) {
    let barrel_col = theme.kb_base.blend(Rgba8::rgb(46, 48, 59), 0.55);
    let grip_col = barrel_col.blend(Rgba8::rgb(255, 255, 255), 0.18);
    let ring_col = theme.key_accent;
    let nib_col = if pressed > 0.15 {
        theme.key_press_glow
    } else {
        Rgba8::rgb(240, 240, 240)
    };

    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0);
    pb.line_to(7.5, -2.4);
    pb.line_to(len - 3.0, -2.6);
    pb.quad_to(len, -2.4, len, 0.0);
    pb.quad_to(len, 2.4, len - 3.0, 2.6);
    pb.line_to(7.5, 2.4);
    pb.close();
    let Some(pen_path) = pb.finish() else {
        return;
    };

    pixmap.stroke_path(
        &pen_path,
        &solid_paint(Rgba8::rgba(245, 245, 245, 204)),
        &round_stroke(1.6),
        transform,
        None,
    );
    pixmap.fill_path(
        &pen_path,
        &solid_paint(barrel_col),
        FillRule::Winding,
        transform,
        None,
    );

    if let Some(mask) = masks.fill_primary(&pen_path, transform) {
        if let Some(grip) = rounded_rect_path(7.5, -3.0, 11.5, 6.0, 0.5) {
            pixmap.fill_path(
                &grip,
                &solid_paint(grip_col),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
        if let Some(ring) = rounded_rect_path(19.0, -3.0, 2.4, 6.0, 0.3) {
            pixmap.fill_path(
                &ring,
                &solid_paint(ring_col),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
        if let Some(nib) = rounded_rect_path(-0.5, -1.5, 3.4, 3.0, 0.3) {
            pixmap.fill_path(
                &nib,
                &solid_paint(nib_col),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
        if let Some(spec) = rounded_rect_path(8.0, -1.9, (len - 12.0).max(1.0), 1.1, 0.4) {
            pixmap.fill_path(
                &spec,
                &solid_paint(Rgba8::rgba(255, 255, 255, 60)),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
    }

    if let Some(btn) = rounded_rect_path(11.0, -3.1, 6.0, 1.4, 0.7) {
        pixmap.fill_path(
            &btn,
            &solid_paint(Rgba8::rgba(199, 199, 199, 230)),
            FillRule::Winding,
            transform,
            None,
        );
    }
}

/// Renders the stylus resting along the upper bevel of the tablet when Maru isn't holding it.
pub fn draw_parked_stylus(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let h = pose.handedness;
    let (nib, tail) = match h {
        DeskHandedness::RightHanded => (
            tablet_quad_point(0.88, -0.02, h),
            tablet_quad_point(0.18, -0.02, h),
        ),
        DeskHandedness::LeftHanded => (
            tablet_quad_point(0.12, -0.02, h),
            tablet_quad_point(0.82, -0.02, h),
        ),
    };
    let ang_deg = (tail.y - nib.y).atan2(tail.x - nib.x).to_degrees();
    let len = nib.distance(tail);

    let shadow_ts = transform
        .pre_translate(nib.x, nib.y + 2.2)
        .pre_rotate(ang_deg);
    if let Some(sp) = rounded_rect_path(2.0, -2.0, (len - 4.0).max(4.0), 4.5, 1.8) {
        pixmap.fill_path(
            &sp,
            &solid_paint(Rgba8::rgba(0, 0, 0, 56)),
            FillRule::Winding,
            shadow_ts,
            None,
        );
    }

    let pen_ts = transform.pre_translate(nib.x, nib.y).pre_rotate(ang_deg);
    draw_stylus_body(pixmap, masks, len, theme, 0.0, pen_ts);
}

/// Renders the stylus gripped smoothly inside Maru's active drawing paw.
pub fn draw_held_stylus(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let (paw_pos, base_ang) = match pose.handedness {
        DeskHandedness::RightHanded => (pose.left_paw, STYLUS_BASE_ANGLE_RIGHT_HANDED),
        DeskHandedness::LeftHanded => (pose.right_paw, STYLUS_BASE_ANGLE_LEFT_HANDED),
    };
    let press = pose.tablet_pen_press.clamp(0.0, 1.0);
    let angle_rad = base_ang + pose.tablet_pen_tilt;
    let nib = Vec2::new(
        paw_pos.x - angle_rad.cos() * STYLUS_BARREL_GRIP_DISTANCE,
        paw_pos.y - angle_rad.sin() * STYLUS_BARREL_GRIP_DISTANCE + press * 1.4,
    );
    let pen_ts = transform
        .pre_translate(nib.x, nib.y)
        .pre_rotate(angle_rad.to_degrees());
    draw_stylus_body(pixmap, masks, 35.0, theme, press, pen_ts);
}

// ============================================================================
// 2. Floating Gamepad Controller, 3-Coil Helical Tail & Button Badges
// ============================================================================

/// Renders Maru's ringed tail wrapping 3 helical coils around the floating gamepad waist.
/// Call with `front = false` behind the controller and `front = true` in front of it!
#[allow(clippy::too_many_arguments)]
pub fn draw_gamepad_tail(
    pixmap: &mut Pixmap,
    seat_x: f32,
    seat_y: f32,
    pose: &CatPose,
    spec: &CatCharacterSpec,
    transform: Transform,
    front: bool,
    outline_only: bool,
) {
    let board = GamepadBoard::new(&pose.gamepad, pose.time, seat_x);
    let path = GamepadTailPath::build(&board, pose.time, seat_x, seat_y);
    let w = GAMEPAD_TAIL_WIDTH * (spec.proportions.tail_thickness / 1.18).clamp(0.85, 1.15);

    let stroke_slice = |pixmap: &mut Pixmap, from: usize, to: usize, width: f32, color: Rgba8| {
        if to <= from || to >= path.points.len() {
            return;
        }
        if let Some(p) = polyline_path(&path.points[from..=to]) {
            pixmap.stroke_path(
                &p,
                &solid_paint(color),
                &round_stroke(width),
                transform,
                None,
            );
        }
    };

    if outline_only {
        if !front {
            stroke_slice(
                pixmap,
                0,
                GamepadTailPath::LAST_COIL,
                w + 3.6,
                Rgba8::rgb(255, 255, 255),
            );
            stroke_slice(
                pixmap,
                GamepadTailPath::LAST_COIL,
                GamepadTailPath::TIP,
                5.7 + 3.6,
                Rgba8::rgb(255, 255, 255),
            );
        }
        return;
    }

    let base = spec.palette.tail_base;
    let ring = spec.palette.stripe_dark;
    let tip_col = spec.palette.tail_tip;
    let shade = Rgba8::rgba(24, 22, 26, 92);

    let s = GamepadTailPath::STEPS;
    let fc = GamepadTailPath::FIRST_COIL;
    if !front {
        // Back segments: root -> bend -> back half of coils 1, 2, 3
        stroke_slice(pixmap, 0, fc, w + 1.8, spec.palette.outline);
        stroke_slice(pixmap, 0, fc, w, base);
        // Tabby bands along the stem
        stroke_slice(pixmap, 8, 12, w * 0.92, ring);
        stroke_slice(pixmap, 20, 24, w * 0.92, ring);

        // Back halves of the 3 coils (passing behind the controller body)
        for coil_idx in 0..3 {
            let back_start = fc + (coil_idx * 2 + 1) * s;
            let back_end = (back_start + s).min(GamepadTailPath::LAST_COIL);
            stroke_slice(pixmap, back_start, back_end, w + 1.8, shade);
            stroke_slice(pixmap, back_start, back_end, w, base.blend(ring, 0.25));
        }
    } else {
        // Front halves of the 3 coils (passing across the front of the controller body)
        for coil_idx in 0..3 {
            let front_start = fc + (coil_idx * 2) * s;
            let front_end = (front_start + s).min(GamepadTailPath::LAST_COIL);
            stroke_slice(pixmap, front_start, front_end, w + 2.0, shade);
            stroke_slice(pixmap, front_start, front_end, w, base);
            // Maru dark tabby ring centered on each coil
            let r0 = front_start + s / 3;
            let r1 = (front_start + (s * 2) / 3).min(front_end);
            stroke_slice(pixmap, r0, r1, w * 0.94, ring);
            // Subtle rim specular
            stroke_slice(
                pixmap,
                front_start + 2,
                front_end.saturating_sub(2),
                1.2,
                Rgba8::rgba(255, 255, 255, 58),
            );
        }
        // Solid jet-black tail tip curling neatly at the left of the waist
        stroke_slice(
            pixmap,
            GamepadTailPath::LAST_COIL,
            GamepadTailPath::TIP,
            7.6,
            spec.palette.outline,
        );
        stroke_slice(
            pixmap,
            GamepadTailPath::LAST_COIL,
            GamepadTailPath::TIP,
            6.0,
            tip_col,
        );
    }
}

/// Renders the floating ergonomic 2.5D Gamepad controller (Xbox, PlayStation, or Switch Pro).
pub fn draw_gamepad_controller(
    pixmap: &mut Pixmap,
    seat_x: f32,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let pad = &pose.gamepad;
    let board = GamepadBoard::new(pad, pose.time, seat_x);
    let gp_ts = transform
        .pre_translate(board.center.x, board.center.y)
        .pre_rotate(pad.angle(pose.time).to_degrees())
        .pre_scale(board.scale, board.scale);

    let (shell_rim, shell_fill, inner_face, accent_bar) = match pad.layout {
        GamepadLayout::Xbox => (
            Rgba8::rgb(0x98, 0xA0, 0xB2),
            Rgba8::rgb(0xE8, 0xEA, 0xF2),
            Rgba8::rgb(0xD4, 0xD8, 0xE5),
            None,
        ),
        GamepadLayout::PlayStation => (
            Rgba8::rgb(0x9E, 0xA5, 0xB7),
            Rgba8::rgb(0xEC, 0xEE, 0xF5),
            Rgba8::rgb(0x32, 0x36, 0x44),
            Some(Rgba8::rgb(0x62, 0xB4, 0xF5)),
        ),
        GamepadLayout::SwitchPro => (
            Rgba8::rgb(0x3D, 0x40, 0x4D),
            Rgba8::rgb(0x55, 0x59, 0x68),
            Rgba8::rgb(0x3B, 0x3E, 0x4C),
            None,
        ),
    };

    // Shoulder triggers & bumpers (light up with theme.key_press_glow when pressed!)
    let lt_on = (pad.keys & GamepadKey::Lt.bit()) != 0;
    let rt_on = (pad.keys & GamepadKey::Rt.bit()) != 0;
    let lb_on = (pad.keys & GamepadKey::Lb.bit()) != 0;
    let rb_on = (pad.keys & GamepadKey::Rb.bit()) != 0;

    for (x, on) in [(-46.0_f32, lt_on), (30.0_f32, rt_on)] {
        let col = if on {
            theme.key_press_glow
        } else {
            Rgba8::rgb(0x41, 0x45, 0x52)
        };
        if let Some(tr) = rounded_rect_path(x, -25.0, 16.0, 12.0, 3.5) {
            if pose.white_sticker_outline {
                pixmap.stroke_path(
                    &tr,
                    &solid_paint(Rgba8::rgb(255, 255, 255)),
                    &round_stroke(3.2),
                    gp_ts,
                    None,
                );
            }
            pixmap.fill_path(&tr, &solid_paint(col), FillRule::Winding, gp_ts, None);
        }
    }
    for (x, on) in [(-49.0_f32, lb_on), (27.0_f32, rb_on)] {
        let col = if on {
            theme.key_accent
        } else {
            Rgba8::rgb(0x62, 0x69, 0x7A)
        };
        if let Some(bm) = rounded_rect_path(x, -20.4, 22.0, 9.5, 3.0) {
            pixmap.fill_path(&bm, &solid_paint(col), FillRule::Winding, gp_ts, None);
        }
    }

    // Ergonomic dual-grip controller silhouette (exact KuroCat Rig.hpp Bezier contour!)
    let build_shell = |inset: f32| -> Option<tiny_skia::Path> {
        let s = 1.0 - inset;
        let mut pb = PathBuilder::new();
        pb.move_to(-31.0 * s, -14.0 * s);
        pb.cubic_to(
            -13.0 * s,
            -17.0 * s,
            13.0 * s,
            -17.0 * s,
            31.0 * s,
            -14.0 * s,
        );
        pb.cubic_to(47.0 * s, -17.0 * s, 52.0 * s, -7.0 * s, 57.0 * s, 13.0 * s);
        pb.cubic_to(63.0 * s, 32.0 * s, 52.0 * s, 33.0 * s, 43.0 * s, 25.0 * s);
        pb.cubic_to(37.0 * s, 21.0 * s, 34.0 * s, 16.0 * s, 28.0 * s, 12.0 * s);
        pb.cubic_to(12.0 * s, 14.0 * s, -12.0 * s, 14.0 * s, -28.0 * s, 12.0 * s);
        pb.cubic_to(
            -34.0 * s,
            16.0 * s,
            -37.0 * s,
            21.0 * s,
            -43.0 * s,
            25.0 * s,
        );
        pb.cubic_to(
            -52.0 * s,
            33.0 * s,
            -63.0 * s,
            32.0 * s,
            -57.0 * s,
            13.0 * s,
        );
        pb.cubic_to(
            -52.0 * s,
            -7.0 * s,
            -47.0 * s,
            -17.0 * s,
            -31.0 * s,
            -14.0 * s,
        );
        pb.close();
        pb.finish()
    };

    if let Some(outer) = build_shell(0.0) {
        if pose.white_sticker_outline {
            pixmap.stroke_path(
                &outer,
                &solid_paint(Rgba8::rgb(255, 255, 255)),
                &round_stroke(3.6),
                gp_ts,
                None,
            );
        }
        pixmap.fill_path(
            &outer,
            &solid_paint(shell_rim),
            FillRule::Winding,
            gp_ts,
            None,
        );
    }
    if let Some(inner) = build_shell(0.03) {
        pixmap.fill_path(
            &inner,
            &solid_paint(shell_fill),
            FillRule::Winding,
            gp_ts,
            None,
        );
    }

    // Center faceplate / touchpad
    if let Some(face) = rounded_rect_path(-24.0, -10.5, 48.0, 20.0, 4.5) {
        pixmap.fill_path(
            &face,
            &solid_paint(inner_face),
            FillRule::Winding,
            gp_ts,
            None,
        );
    }
    if let Some(bar_col) = accent_bar
        && let Some(bar) = rounded_rect_path(-21.0, -11.6, 42.0, 2.4, 1.2)
    {
        pixmap.fill_path(&bar, &solid_paint(bar_col), FillRule::Winding, gp_ts, None);
    }

    // Left D-Pad (lights up directional cross when pressed)
    let dpad_col = Rgba8::rgb(0x2D, 0x30, 0x3B);
    if let Some(h_bar) = rounded_rect_path(-44.0, -2.5, 13.0, 5.0, 1.5) {
        pixmap.fill_path(
            &h_bar,
            &solid_paint(dpad_col),
            FillRule::Winding,
            gp_ts,
            None,
        );
    }
    if let Some(v_bar) = rounded_rect_path(-40.0, -6.5, 5.0, 13.0, 1.5) {
        pixmap.fill_path(
            &v_bar,
            &solid_paint(dpad_col),
            FillRule::Winding,
            gp_ts,
            None,
        );
    }
    for (k, dx, dy) in [
        (GamepadKey::Up, -37.5, -4.5),
        (GamepadKey::Down, -37.5, 4.5),
        (GamepadKey::Left, -42.0, 0.0),
        (GamepadKey::Right, -33.0, 0.0),
    ] {
        if (pad.keys & k.bit()) != 0
            && let Some(dot) = ellipse_path(dx, dy, 2.2, 2.2)
        {
            pixmap.fill_path(
                &dot,
                &solid_paint(theme.key_press_glow),
                FillRule::Winding,
                gp_ts,
                None,
            );
        }
    }

    // Animated thumbsticks (tilt smoothly with stick X/Y)
    let stick_dx = pad.x * 3.0;
    let stick_dy = pad.y * 2.5;
    for (cx, cy, pressed) in [
        (-16.0_f32, 3.0_f32, (pad.keys & GamepadKey::Ls.bit()) != 0),
        (16.0_f32, 3.0_f32, (pad.keys & GamepadKey::Rs.bit()) != 0),
    ] {
        if let Some(well) = ellipse_path(cx, cy, 6.2, 6.2) {
            pixmap.fill_path(
                &well,
                &solid_paint(Rgba8::rgba(20, 22, 28, 120)),
                FillRule::Winding,
                gp_ts,
                None,
            );
        }
        let cap_col = if pressed {
            theme.key_press_glow
        } else {
            Rgba8::rgb(0x36, 0x39, 0x46)
        };
        if let Some(cap) = ellipse_path(cx + stick_dx, cy + stick_dy, 4.6, 4.6) {
            pixmap.fill_path(&cap, &solid_paint(cap_col), FillRule::Winding, gp_ts, None);
            pixmap.stroke_path(
                &cap,
                &solid_paint(Rgba8::rgba(255, 255, 255, 65)),
                &round_stroke(0.9),
                gp_ts,
                None,
            );
        }
    }

    // 4 Face Buttons (South, East, West, North) with brand-colored accents & live glow
    for (key, bx, by) in [
        (GamepadKey::South, 37.5, 4.5),
        (GamepadKey::East, 43.0, -0.5),
        (GamepadKey::West, 32.0, -0.5),
        (GamepadKey::North, 37.5, -5.5),
    ] {
        let on = (pad.keys & key.bit()) != 0;
        let rgb = key.badge_rgb(pad.layout);
        let col = if on {
            theme.key_press_glow
        } else {
            Rgba8::rgb(
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
            )
        };
        if let Some(btn) = ellipse_path(bx, by, 2.5, 2.5) {
            pixmap.fill_path(&btn, &solid_paint(col), FillRule::Winding, gp_ts, None);
        }
    }
}

/// Renders crisp floating 3D-bevel controller button pills above Maru's gamepad paws.
pub fn draw_gamepad_badges(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    seat_x: f32,
    pose: &CatPose,
    transform: Transform,
) {
    let pad = &pose.gamepad;
    let board = GamepadBoard::new(pad, pose.time, seat_x);

    for on_left in [true, false] {
        let newest = pad.newest(on_left);
        for (i, slot) in newest.iter().enumerate() {
            let Some(key) = *slot else {
                continue;
            };
            let fade = pad.badges[key as usize].clamp(0.0, 1.0);
            if fade < 0.04 {
                continue;
            }
            let label = key.badge_label(pad.layout);
            let sign = if on_left { -1.0 } else { 1.0 };
            let p = board.map(
                sign * (GAMEPAD_BADGE_X + (i as f32) * 31.0),
                GAMEPAD_BADGE_Y - (i as f32) * 9.0,
            );
            let w = (9.0 + (label.len() as f32) * 6.0).max(21.0);
            let pop = 0.82 + 0.18 * fade;
            let alpha = (fade * 255.0).round() as u8;
            let rgb = key.badge_rgb(pad.layout);
            let ink = Rgba8::rgba(
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
                alpha,
            );

            let pill_ts = transform
                .pre_translate(p.x, p.y + 6.0 * (1.0 - fade))
                .pre_scale(if pose.flip_horizontal { -pop } else { pop }, pop);

            if let Some(base) = rounded_rect_path(-w * 0.5, -7.0, w, 18.0, 5.0) {
                pixmap.fill_path(
                    &base,
                    &solid_paint(Rgba8::rgba(0xB5, 0xBB, 0xCA, alpha)),
                    FillRule::Winding,
                    pill_ts,
                    None,
                );
            }
            if let Some(face) = rounded_rect_path(-w * 0.5, -9.0, w, 18.0, 5.0) {
                pixmap.fill_path(
                    &face,
                    &solid_paint(Rgba8::rgba(0xFF, 0xFE, 0xF8, alpha)),
                    FillRule::Winding,
                    pill_ts,
                    None,
                );
            }
            draw_text_centered(
                pixmap,
                font,
                text_cache,
                label,
                Vec2::new(0.0, 0.0),
                10.0,
                ink,
                0.0,
                pill_ts,
            );
        }
    }
}
