//! Procedural 2.5D vector renderer tailored specifically for **Maru**
//! (chonky grey-brown mackerel tabby with forehead M, dark-rimmed chartreuse eyes,
//! dusty-pink lynx-tip ears, chest necklaces, warm sandy belly, dark smoky paws,
//! and ringed tail with solid black tip).

use crate::desk::{KeyboardCache, draw_keyboard, draw_mouse};
use crate::draw_helpers::{
    CubicSeg, GlyphTextCache, ScratchMasks, append_ellipse, append_mapped_cubic,
    blit_premultiplied_at, ellipse_path, mapped_cubic_path, polygon_path, polyline_path,
    round_stroke, rounded_rect_path, solid_paint, to_color,
};
use crate::peripherals::{
    draw_gamepad_badges, draw_gamepad_controller, draw_gamepad_tail, draw_held_stylus,
    draw_parked_stylus, draw_pen_tablet,
};
use crate::pose::CatPose;
use cat_character::{CatCharacterSpec, DeskTheme, Rgba8};
use cat_rig::{
    DeskHandedness, HEAD_REST_Y, HEAD_SHIFT_PER_YAW, PITCH_PER_UNIT, Vec2, YAW_PER_UNIT,
    body_point, eval_cubic, eval_cubic_tangent, jaw_side_polygon, lerpf, project_head_3d, smooth01,
    smoothstep, tabby_face_depth,
};
use fontdue::Font;
use tiny_skia::{
    FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point, SpreadMode,
    Transform,
};

struct HeadCtx {
    center: Vec2,
    yaw_rad: f32,
    pitch_rad: f32,
    tilt: f32,
    scale: f32,
}

impl HeadCtx {
    fn face(&self, x: f32, y: f32) -> Vec2 {
        let z = tabby_face_depth(x, y);
        let q = project_head_3d(x, y, z, self.yaw_rad, self.pitch_rad) * self.scale;
        self.center + q.rotate(self.tilt)
    }

    fn local(&self, x: f32, y: f32) -> Vec2 {
        self.center + (Vec2::new(x, y) * self.scale).rotate(self.tilt)
    }
}

struct BodyCtx {
    seat: Vec2,
    width: f32,
    squash: f32,
    lie: f32,
    tilt: f32,
}

impl BodyCtx {
    fn pt(&self, x: f32, y: f32) -> Vec2 {
        body_point(
            x,
            y,
            self.width,
            self.squash,
            self.lie,
            self.tilt,
            self.seat.x,
            self.seat.y,
        )
    }
}

#[derive(Clone, Copy)]
struct TailBezier {
    root: Vec2,
    c1: Vec2,
    c2: Vec2,
    tip: Vec2,
    width: f32,
}

fn compute_tail_curve(
    seat: Vec2,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    lie_s: f32,
) -> TailBezier {
    let bw = spec.proportions.body_width;
    let tl = spec.proportions.tail_length;
    let tw = 11.0 * spec.proportions.tail_thickness;
    let dir = match pose.handedness {
        DeskHandedness::RightHanded => 1.0_f32,
        DeskHandedness::LeftHanded => -1.0_f32,
    };

    let reach = pose.tail_typing.clamp(0.0, 1.0);
    let damp = (1.0 - reach) * (1.0 - lie_s);
    let p = pose.tail_phase;
    let wag1 = p.sin() * (7.5 + 5.5 * pose.hunt_intensity + 4.0 * pose.tail_agility) * damp;
    let wag2 = (p * 1.3).cos() * (5.5 + 4.5 * pose.hunt_intensity + 3.5 * pose.tail_agility) * damp;
    let hunt_drop = pose.hunt_intensity * 12.0 * (1.0 - lie_s);

    // Idle resting tail curving gracefully out to the open side (with hover flick & curl)
    let flick = pose.tail_flick * damp;
    let curl = pose.tail_curl * damp;
    let root_idle = Vec2::new(seat.x + dir * 34.0 * bw, seat.y - 6.0);
    let c1_idle = root_idle
        + Vec2::new(
            dir * 26.0 * tl + flick.x * 0.25,
            10.0 + wag1 * 0.4 + hunt_drop * 0.4 + flick.y * 0.22 + curl * 0.35,
        );
    let c2_idle = root_idle
        + Vec2::new(
            dir * 52.0 * tl + flick.x * 0.65 - dir * curl * 0.45,
            -14.0 + wag1 + hunt_drop * 0.7 + flick.y * 0.60 - curl * 0.55,
        );
    let tip_idle = root_idle
        + Vec2::new(
            dir * 76.0 * tl + flick.x,
            -26.0 + wag2 + hunt_drop + flick.y,
        );

    // Sleep curl wrapping snugly around front of loaf
    let root_sleep = Vec2::new(seat.x + dir * 40.0 * bw, seat.y - 2.0);
    let c1_sleep = seat + Vec2::new(dir * 54.0 * bw, 13.0);
    let c2_sleep = seat + Vec2::new(dir * 14.0 * bw, 18.0);
    let tip_sleep = seat + Vec2::new(-dir * 26.0 * bw, 9.0 + (p * 0.6).sin() * 2.0);

    let mut root = root_idle.lerp(root_sleep, lie_s);
    let mut c1 = c1_idle.lerp(c1_sleep, lie_s);
    let mut c2 = c2_idle.lerp(c2_sleep, lie_s);
    let mut tip = tip_idle.lerp(tip_sleep, lie_s);

    // 4th-key tail typing override
    if reach > 0.01 {
        let bounce = -reach * (1.0 + (pose.time * 18.0).sin()) * 3.0;
        let t_target = pose.tail_tip_target + Vec2::new(0.0, bounce);
        c1 = c1 + Vec2::new(dir * 12.0 * reach, -18.0 * reach);
        c2 = c2.lerp(t_target + Vec2::new(dir * 24.0, -30.0), reach);
        tip = tip.lerp(t_target, reach);
    }

    // Clamp root inside canvas safely
    root.x = root.x.clamp(20.0, 340.0);

    TailBezier {
        root,
        c1,
        c2,
        tip,
        width: tw,
    }
}

/// Builds a closed capsule polygon along the tail cubic Bezier so we can clip Maru's dark rings
/// and solid jet-black tail tip seamlessly inside the tail silhouette!
fn tail_outline_path(tail: &TailBezier, extra_half_w: f32) -> Option<Path> {
    const STEPS: usize = 24;
    let mut left_pts = Vec::with_capacity(STEPS + 1);
    let mut right_pts = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let t = (i as f32) / (STEPS as f32);
        let p = eval_cubic(tail.root, tail.c1, tail.c2, tail.tip, t);
        let tan = eval_cubic_tangent(tail.root, tail.c1, tail.c2, tail.tip, t).normalized();
        let n = Vec2::new(-tan.y, tan.x);
        // Slightly plush & softly tapered toward the rounded black tip
        let taper = 1.0 - 0.14 * t;
        let hw = tail.width * 0.5 * taper + extra_half_w;
        left_pts.push(p + n * hw);
        right_pts.push(p - n * hw);
    }

    let mut pb = PathBuilder::new();
    pb.move_to(left_pts[0].x, left_pts[0].y);
    for p in &left_pts[1..] {
        pb.line_to(p.x, p.y);
    }
    // Rounded tail tip cap
    let tip_tan = eval_cubic_tangent(tail.root, tail.c1, tail.c2, tail.tip, 1.0).normalized();
    let tip_hw = tail.width * 0.5 * 0.86 + extra_half_w;
    let tip_l = *left_pts.last().unwrap();
    let tip_r = *right_pts.last().unwrap();
    let tip_apex = tail.tip + tip_tan * (tip_hw * 1.15);
    let qc1 = tip_l + tip_tan * (tip_hw * 0.9);
    let qm = tip_apex.lerp(tip_l, 0.15);
    let qc2 = tip_apex + tip_tan * 0.5;
    let qe2 = tip_r + tip_tan * (tip_hw * 0.9);
    pb.quad_to(qc1.x, qc1.y, qm.x, qm.y);
    pb.quad_to(qc2.x, qc2.y, qe2.x, qe2.y);
    pb.line_to(tip_r.x, tip_r.y);

    for p in right_pts.iter().rev().skip(1) {
        pb.line_to(p.x, p.y);
    }
    pb.close();
    pb.finish()
}

fn draw_tail(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    tail: &TailBezier,
    spec: &CatCharacterSpec,
    transform: Transform,
    outline_only: bool,
) {
    let Some(tail_path) = tail_outline_path(tail, 0.0) else {
        return;
    };
    if outline_only {
        pixmap.stroke_path(
            &tail_path,
            &solid_paint(Rgba8::rgb(255, 255, 255)),
            &round_stroke(3.6),
            transform,
            None,
        );
        return;
    }

    // 1. Plush grey-brown tail base
    pixmap.fill_path(
        &tail_path,
        &solid_paint(spec.palette.tail_base),
        FillRule::Winding,
        transform,
        None,
    );

    // 2. Clipped bold charcoal rings + Maru's solid jet-black tip (last 22%)!
    if let Some(mask) = masks.fill_primary(&tail_path, transform) {
        let on_tail = |t: f32, across: f32| -> Vec2 {
            let tc = t.clamp(0.0, 1.0);
            let p = eval_cubic(tail.root, tail.c1, tail.c2, tail.tip, tc);
            let tan = eval_cubic_tangent(tail.root, tail.c1, tail.c2, tail.tip, tc).normalized();
            let extra = if t > 1.0 {
                tan * ((t - 1.0) * 28.0)
            } else {
                Vec2::ZERO
            };
            let n = Vec2::new(-tan.y, tan.x);
            p + extra + n * across
        };

        // Batch the 3 dark rings into one Path + draw solid jet-black tip from t = 0.78 onward
        let segs = [
            CubicSeg::new(0.28, -5.0, -0.10, 3.0, 0.0, 13.0),
            CubicSeg::new(0.40, 13.0, 0.70, 13.0, 1.0, 13.0),
            CubicSeg::new(0.85, 4.0, 1.22, -4.0, 1.0, -13.0),
            CubicSeg::new(0.65, -13.0, 0.40, -13.0, 0.0, -13.0),
        ];
        let mut rings_pb = PathBuilder::new();
        for &(t0, t1) in &[(0.16_f32, 0.25_f32), (0.37, 0.47), (0.58, 0.68)] {
            append_mapped_cubic(&mut rings_pb, (0.0, -13.0), &segs, |u, across| {
                on_tail(t0 + (t1 - t0) * u, across)
            });
        }
        if let Some(rings_path) = rings_pb.finish() {
            pixmap.fill_path(
                &rings_path,
                &solid_paint(spec.palette.stripe_dark),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
        if let Some(tip_path) = mapped_cubic_path((0.0, -13.0), &segs, |u, across| {
            on_tail(0.78 + (1.25 - 0.78) * u, across)
        }) {
            pixmap.fill_path(
                &tip_path,
                &solid_paint(spec.palette.tail_tip),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
    }

    // 3. Cozy warm outline
    pixmap.stroke_path(
        &tail_path,
        &solid_paint(spec.palette.outline),
        &round_stroke(1.35),
        transform,
        None,
    );
}

fn draw_ears(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    head: &HeadCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
    outline_only: bool,
) {
    let props = spec.proportions;
    let ear_ts = transform
        .pre_translate(head.center.x, head.center.y)
        .pre_rotate(head.tilt.to_degrees())
        .pre_scale(head.scale, head.scale);

    for sign in [-1.0_f32, 1.0_f32] {
        let is_left = sign < 0.0;
        let twitch = pose.ear_twitch * 0.045;
        let fold_ang =
            sign * (0.06 + pose.ear_fold * 0.34) + if is_left { twitch } else { -twitch };
        let ear_len = 32.0;
        let tip_dx = fold_ang.sin() * ear_len;
        let tip_dy = -fold_ang.cos() * ear_len;

        let ear_shift_x = (9.0 + 35.0) * 0.5 * (props.ear_spacing - 1.0);
        let mut inner_base = project_head_3d(
            sign * (9.0 + ear_shift_x),
            -16.0,
            0.0,
            head.yaw_rad,
            head.pitch_rad,
        );
        let mut outer_base = project_head_3d(
            sign * (35.0 + ear_shift_x),
            -5.0,
            -2.0,
            head.yaw_rad,
            head.pitch_rad,
        );
        let mut tip_3d = project_head_3d(
            sign * (24.5 + ear_shift_x) + tip_dx,
            -20.0 + tip_dy,
            -3.0,
            head.yaw_rad,
            head.pitch_rad,
        );

        let mid = inner_base.lerp(outer_base, 0.5);
        inner_base = mid + (inner_base - mid) * (props.ear_size * props.ear_base_width);
        outer_base = mid + (outer_base - mid) * (props.ear_size * props.ear_base_width);
        tip_3d = mid + (tip_3d - mid) * props.ear_size;

        let spread = 3.8 / props.ear_pointiness;
        let tip_l = Vec2::new(tip_3d.x - sign * spread, tip_3d.y + 2.8);
        let tip_r = Vec2::new(tip_3d.x + sign * spread, tip_3d.y + 3.2);
        let apex = Vec2::new(tip_3d.x, tip_3d.y - 2.2 * props.ear_pointiness);

        let mut pb = PathBuilder::new();
        let e1 = inner_base.lerp(tip_l, 0.55) + Vec2::new(-sign * 1.4, -2.2);
        let e2 = outer_base.lerp(tip_r, 0.55) + Vec2::new(sign * 2.2, -1.6);
        pb.move_to(inner_base.x, inner_base.y);
        pb.quad_to(e1.x, e1.y, tip_l.x, tip_l.y);
        pb.quad_to(apex.x, apex.y, tip_r.x, tip_r.y);
        pb.quad_to(e2.x, e2.y, outer_base.x, outer_base.y);
        pb.close();
        let Some(ear_path) = pb.finish() else {
            continue;
        };

        if outline_only {
            pixmap.stroke_path(
                &ear_path,
                &solid_paint(Rgba8::rgb(255, 255, 255)),
                &round_stroke(3.6),
                ear_ts,
                None,
            );
            continue;
        }

        // 1. Outer ear fill
        pixmap.fill_path(
            &ear_path,
            &solid_paint(spec.palette.ear_outer),
            FillRule::Winding,
            ear_ts,
            None,
        );

        // 2. Clipped dusty-pink inner ear + dark outer rim + dark charcoal ear tip shadow
        if let Some(mask) = masks.fill_primary(&ear_path, ear_ts) {
            let in_inner = inner_base.lerp(mid, 0.25).lerp(tip_3d, 0.14);
            let in_outer = outer_base.lerp(mid, 0.22).lerp(tip_3d, 0.16);
            let in_tip = mid.lerp(tip_3d, 0.78);

            let mut ipb = PathBuilder::new();
            let ic1 = in_inner.lerp(in_tip, 0.55);
            let ic2 = in_outer.lerp(in_tip, 0.55);
            ipb.move_to(in_inner.x, in_inner.y);
            ipb.quad_to(ic1.x, ic1.y, in_tip.x, in_tip.y);
            ipb.quad_to(ic2.x, ic2.y, in_outer.x, in_outer.y);
            ipb.close();
            if let Some(inner_path) = ipb.finish() {
                pixmap.fill_path(
                    &inner_path,
                    &solid_paint(spec.palette.ear_inner),
                    FillRule::Winding,
                    ear_ts,
                    Some(mask),
                );
            }

            // Darker charcoal ear tip shading
            if let Some(tip_cap) = ellipse_path(tip_3d.x, tip_3d.y + 1.5, 9.0, 7.5) {
                pixmap.fill_path(
                    &tip_cap,
                    &solid_paint(spec.palette.ear_lynx_tip.with_alpha(150)),
                    FillRule::Winding,
                    ear_ts,
                    Some(mask),
                );
            }
        }

        // 3. Soft dark lynx-tip ear tuft (subtle & natural like IMG_0798.jpg & IMG_3531.jpg!)
        let tuft_dir = (tip_3d - mid).normalized();
        let tuft_perp = Vec2::new(-tuft_dir.y, tuft_dir.x);
        let t_base1 = apex - tuft_dir * 1.0 - tuft_perp * 1.1;
        let t_base2 = apex - tuft_dir * 1.0 + tuft_perp * 1.1;
        let t_tip = apex + tuft_dir * 2.5 + Vec2::new(sign * 0.5, -0.3);
        if let Some(tuft) = polygon_path(&[t_base1, t_tip, t_base2]) {
            pixmap.fill_path(
                &tuft,
                &solid_paint(spec.palette.ear_lynx_tip),
                FillRule::Winding,
                ear_ts,
                None,
            );
        }

        // 4. Ear outline
        pixmap.stroke_path(
            &ear_path,
            &solid_paint(spec.palette.outline),
            &round_stroke(1.35),
            ear_ts,
            None,
        );
    }
}

fn build_unified_silhouette(
    head: &HeadCtx,
    body: &BodyCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    breath: f32,
) -> Option<Path> {
    let props = spec.proportions;
    let cheek_shift = pose.head_yaw * 3.0;
    let crown_drop = pose.head_pitch * 2.0;

    let cheek_half_w = 42.5 * props.cheek_fullness;
    let crown_ctrl_w = 26.0;
    let crown_base_y = -30.0;
    let cheek_y = 5.0;
    let cheek_ctrl_top_y = -14.0;
    let neck_pinch_x = 2.5;
    let neck_ctrl_y = 24.0;
    let hip_half_w = 49.0;
    let waist_ctrl_w = 51.5;
    let waist_ctrl_y = -48.0;
    let bot_outer_w = 47.0;
    let bot_inner_w = 36.0;
    let bot_half_w = 24.0;

    let left_cheek_x = -cheek_half_w + cheek_shift * 0.4;
    let right_cheek_x = cheek_half_w + cheek_shift * 0.4;

    let crown = head.local(cheek_shift * 0.2, crown_base_y + crown_drop);
    let r_cheek = head.local(right_cheek_x, cheek_y);
    let r_hip = body.pt(hip_half_w, -14.0);
    let r_bot = body.pt(bot_half_w, 12.0);
    let l_bot = body.pt(-bot_half_w, 12.0);
    let l_hip = body.pt(-hip_half_w, -14.0);
    let l_cheek = head.local(left_cheek_x, cheek_y);

    let nw = props.neck_width;
    let neck_center = cheek_shift * 0.4;
    let r_neck_x = neck_center + (right_cheek_x - neck_pinch_x - neck_center) * nw;
    let l_neck_x = neck_center + (left_cheek_x + neck_pinch_x - neck_center) * nw;
    let neck_waist_w = waist_ctrl_w * (1.0 + (nw - 1.0) * 0.32);

    let mut pb = PathBuilder::new();
    pb.move_to(crown.x, crown.y);
    let c1 = head.local(crown_ctrl_w + cheek_shift * 0.3, crown_base_y + crown_drop);
    let c2 = head.local(right_cheek_x + 1.5, cheek_ctrl_top_y);
    pb.cubic_to(c1.x, c1.y, c2.x, c2.y, r_cheek.x, r_cheek.y);

    let c3 = head.local(r_neck_x, neck_ctrl_y);
    let c4 = body.pt(neck_waist_w, waist_ctrl_y + breath * 0.5);
    pb.cubic_to(c3.x, c3.y, c4.x, c4.y, r_hip.x, r_hip.y);

    let c5 = body.pt(bot_outer_w, 5.0);
    let c6 = body.pt(bot_inner_w, 12.0);
    pb.cubic_to(c5.x, c5.y, c6.x, c6.y, r_bot.x, r_bot.y);

    pb.line_to(l_bot.x, l_bot.y);

    let c7 = body.pt(-bot_inner_w, 12.0);
    let c8 = body.pt(-bot_outer_w, 5.0);
    pb.cubic_to(c7.x, c7.y, c8.x, c8.y, l_hip.x, l_hip.y);

    let c9 = body.pt(-neck_waist_w, waist_ctrl_y + breath * 0.5);
    let c10 = head.local(l_neck_x, neck_ctrl_y);
    pb.cubic_to(c9.x, c9.y, c10.x, c10.y, l_cheek.x, l_cheek.y);

    let c11 = head.local(left_cheek_x - 1.5, cheek_ctrl_top_y);
    let c12 = head.local(-crown_ctrl_w + cheek_shift * 0.3, crown_base_y + crown_drop);
    pb.cubic_to(c11.x, c11.y, c12.x, c12.y, crown.x, crown.y);
    pb.close();
    pb.finish()
}

/// Renders Maru's chonky mackerel tabby coat, forehead M, chest necklaces, warm sandy belly,
/// off-white muzzle pads, and dark charcoal tucked hind paws inside the unified silhouette.
#[allow(clippy::too_many_arguments)]
fn draw_maru_silhouette(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    head: &HeadCtx,
    body: &BodyCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    breath: f32,
    transform: Transform,
    outline_only: bool,
) {
    let Some(sil_path) = build_unified_silhouette(head, body, spec, pose, breath) else {
        return;
    };

    let bw = spec.proportions.body_width;
    let stagger = spec.proportions.paw_stagger;
    let hind_w = 17.5_f32;
    let left_hind_x = (-35.0 + hind_w * 0.5) * bw - hind_w * 0.5;
    let right_hind_x = (18.0 + hind_w * 0.5) * bw - hind_w * 0.5;
    let left_hind_y = 3.0_f32;
    let left_hind_h = 11.2_f32;
    let right_hind_y = lerpf(3.0, 4.5, stagger);
    let right_hind_h = lerpf(11.2, 12.5, stagger);
    let right_tucked = pose.hind_foot_active < 0.35;

    let lie_s = smooth01(pose.lie_intensity);
    let sy = pose.body_squash * (1.0 - lie_s * 0.42);
    let sx = (1.0 + (1.0 - pose.body_squash) * 0.55) * (1.0 + lie_s * 0.03);
    let paw_ts = transform
        .pre_translate(body.seat.x, body.seat.y)
        .pre_rotate(body.tilt.to_degrees())
        .pre_scale(sx, sy);

    if outline_only {
        let wp = solid_paint(Rgba8::rgb(255, 255, 255));
        let ws = round_stroke(3.6);
        pixmap.stroke_path(&sil_path, &wp, &ws, transform, None);
        if let Some(lp) = ellipse_path(
            left_hind_x + hind_w * 0.5,
            left_hind_y + left_hind_h * 0.5,
            hind_w * 0.5,
            left_hind_h * 0.5,
        ) {
            pixmap.stroke_path(&lp, &wp, &ws, paw_ts, None);
        }
        if right_tucked
            && let Some(rp) = ellipse_path(
                right_hind_x + hind_w * 0.5,
                right_hind_y + right_hind_h * 0.5,
                hind_w * 0.5,
                right_hind_h * 0.5,
            )
        {
            pixmap.stroke_path(&rp, &wp, &ws, paw_ts, None);
        }
        return;
    }

    // 1. Fill primary scratch mask with silhouette
    let bounds = sil_path.bounds();
    if masks.fill_primary(&sil_path, transform).is_none() {
        return;
    }

    // 2. 5-stop horizontal taupe grey-brown fur gradient for lush 3D cylindrical volume
    let cg = spec.palette.coat_gradient;
    let grad_stops = vec![
        GradientStop::new(0.00, to_color(cg[0])),
        GradientStop::new(0.20, to_color(cg[1])),
        GradientStop::new(0.48, to_color(cg[2])),
        GradientStop::new(0.74, to_color(cg[3])),
        GradientStop::new(1.00, to_color(cg[4])),
    ];
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(bounds.left() - 2.0, bounds.top()),
        Point::from_xy(bounds.right() + 2.0, bounds.top()),
        grad_stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&sil_path, &paint, FillRule::Winding, transform, None);
    }

    // Continuous throat coordinate field (adapted from KuroCat TabbyCoat.hpp)
    let map_coat = |x: f32, y: f32| -> Vec2 {
        let t = smooth01((y - 12.0) / 45.0);
        let h = head.face(x, y);
        let b = body.pt(x, y - 100.0 + lie_s * 28.0);
        h.lerp(b, t)
    };

    // Build tight jaw-line body mask in `masks.secondary` intersected with `masks.primary` inside silhouette bbox
    let sep_blend = smooth01(lie_s.max(pose.scruff_drag) / 0.25);
    let jaw_pts: Vec<Vec2> = jaw_side_polygon(false, spec.proportions.cheek_fullness)
        .into_iter()
        .map(|p| {
            let cx = p.x.clamp(-95.0, 95.0);
            let cy = p.y.clamp(-20.0, 220.0);
            head.face(cx, cy) + Vec2::new(0.0, -(1.0 - sep_blend) * 24.0)
        })
        .collect();
    let has_body_clip = jaw_pts
        .first()
        .and_then(|_| polygon_path(&jaw_pts))
        .is_some_and(|jp| masks.fill_and_intersect_secondary(&jp, transform, Some(bounds)));
    let body_mask = if has_body_clip {
        masks.secondary_mask()
    } else {
        masks.primary_mask()
    };
    let sil_mask = masks.primary_mask();

    let dark_paint = solid_paint(spec.palette.stripe_dark);
    let soft_paint = solid_paint(spec.palette.stripe_soft);
    let hi_paint = solid_paint(spec.palette.fur_highlight);

    // 3. Maru's bold forked charcoal mackerel flank stripes (batched into 2 paths!)
    {
        let s1 = [
            CubicSeg::new(42.0, 26.0, 36.0, 31.0, 25.0, 34.0),
            CubicSeg::new(35.0, 34.0, 42.0, 32.0, 52.0, 29.0),
            CubicSeg::new(56.0, 27.0, 57.0, 24.0, 54.0, 22.0),
        ];
        let s2 = [
            CubicSeg::new(45.0, 30.0, 35.0, 42.0, 20.0, 43.0),
            CubicSeg::new(26.0, 46.0, 34.0, 45.0, 38.0, 42.0),
            CubicSeg::new(35.0, 46.0, 32.0, 48.0, 28.0, 50.0),
            CubicSeg::new(41.0, 49.0, 47.0, 43.0, 57.0, 39.0),
            CubicSeg::new(59.0, 36.0, 59.0, 34.0, 57.0, 31.0),
        ];
        let s3 = [
            CubicSeg::new(45.0, 48.0, 34.0, 61.0, 17.0, 61.0),
            CubicSeg::new(26.0, 65.0, 35.0, 62.0, 41.0, 59.0),
            CubicSeg::new(47.0, 57.0, 51.0, 58.0, 56.0, 56.0),
            CubicSeg::new(58.0, 53.0, 58.0, 51.0, 57.0, 49.0),
        ];
        let s4 = [
            CubicSeg::new(44.0, 63.0, 37.0, 73.0, 26.0, 75.0),
            CubicSeg::new(37.0, 75.0, 45.0, 72.0, 54.0, 68.0),
            CubicSeg::new(56.0, 66.0, 56.0, 64.0, 55.0, 62.0),
        ];
        let s5 = [
            CubicSeg::new(44.0, 72.0, 36.0, 85.0, 21.0, 87.0),
            CubicSeg::new(31.0, 89.0, 38.0, 86.0, 40.0, 84.0),
            CubicSeg::new(39.0, 86.0, 37.0, 88.0, 34.0, 91.0),
            CubicSeg::new(46.0, 88.0, 51.0, 84.0, 56.0, 82.0),
            CubicSeg::new(57.0, 78.0, 57.0, 75.0, 56.0, 73.0),
        ];
        let mut soft_pb = PathBuilder::new();
        let mut dark_pb = PathBuilder::new();
        for sign in [-1.0_f32, 1.0_f32] {
            let flank = |x: f32, y: f32| map_coat(sign * x, y + if sign < 0.0 { 1.6 } else { 0.0 });
            append_mapped_cubic(&mut soft_pb, (54.0, 22.0), &s1, flank);
            append_mapped_cubic(&mut soft_pb, (55.0, 62.0), &s4, flank);
            append_mapped_cubic(&mut dark_pb, (57.0, 31.0), &s2, flank);
            append_mapped_cubic(&mut dark_pb, (57.0, 49.0), &s3, flank);
            append_mapped_cubic(&mut dark_pb, (56.0, 73.0), &s5, flank);
        }
        if let Some(p) = soft_pb.finish() {
            pixmap.fill_path(&p, &soft_paint, FillRule::Winding, transform, body_mask);
        }
        if let Some(p) = dark_pb.finish() {
            pixmap.fill_path(&p, &dark_paint, FillRule::Winding, transform, body_mask);
        }
    }

    // 4. Warm sandy-cream lower belly patch (authentic to IMG_0798.jpg & IMG_3531.jpg — soft 2-tier feather!)
    let belly_center = map_coat(0.0, 74.0);
    let belly_rx = 26.0 * bw;
    let belly_ry = 32.0 * sy.max(0.5);
    if let Some(outer) = ellipse_path(belly_center.x, belly_center.y + 3.0, belly_rx, belly_ry) {
        pixmap.fill_path(
            &outer,
            &solid_paint(spec.palette.belly_outer.with_alpha(128)),
            FillRule::Winding,
            transform,
            body_mask,
        );
    }
    if let Some(core) = ellipse_path(
        belly_center.x,
        belly_center.y + 4.0,
        belly_rx * 0.68,
        belly_ry * 0.68,
    ) {
        pixmap.fill_path(
            &core,
            &solid_paint(spec.palette.belly_core.with_alpha(195)),
            FillRule::Winding,
            transform,
            body_mask,
        );
    }

    // 5. Maru's signature curved dark charcoal "chest necklace" bands right under the chin!
    for &(y_mid, y_edge, half_x, w_stroke, alpha) in &[
        (36.0_f32, 24.0_f32, 34.0_f32, 3.6_f32, 215u8),
        (50.0_f32, 38.0_f32, 30.0_f32, 2.7_f32, 165u8),
    ] {
        let p_l = map_coat(-half_x, y_edge);
        let p_c = map_coat(0.0, y_mid);
        let p_r = map_coat(half_x, y_edge);
        let mut npb = PathBuilder::new();
        npb.move_to(p_l.x, p_l.y);
        npb.quad_to(p_c.x, p_c.y + 4.5, p_r.x, p_r.y);
        if let Some(neck_path) = npb.finish() {
            pixmap.stroke_path(
                &neck_path,
                &solid_paint(spec.palette.stripe_dark.with_alpha(alpha)),
                &round_stroke(w_stroke),
                transform,
                body_mask,
            );
        }
    }

    // 6. Maru's 3D Facial Markings: Forehead "M", Cleopatra Cheek Sweeps, White Muzzle & Chin!
    // Batched into 4 combined fill passes (highlights, dark stripes, soft cheek, whisker dots) + muzzles.
    {
        let hl = [
            CubicSeg::new(4.0, -22.0, 6.0, -18.0, 6.0, -12.0),
            CubicSeg::new(8.0, -16.0, 9.0, -23.0, 11.0, -27.0),
            CubicSeg::new(9.0, -31.0, 6.0, -32.0, 4.0, -32.0),
            CubicSeg::new(3.0, -30.0, 2.0, -28.0, 1.0, -26.0),
        ];
        let m_outer = [
            CubicSeg::new(11.5, -30.0, 8.5, -26.5, 6.2, -23.5),
            CubicSeg::new(4.2, -20.0, 4.2, -16.0, 3.2, -13.0),
            CubicSeg::new(1.2, -15.5, 1.2, -20.5, 2.4, -24.0),
            CubicSeg::new(4.4, -27.5, 6.5, -27.5, 7.6, -31.5),
            CubicSeg::new(8.6, -33.5, 8.6, -34.5, 8.6, -36.5),
            CubicSeg::new(9.6, -36.5, 10.6, -36.5, 11.5, -35.5),
        ];
        let m_mid = [
            CubicSeg::new(3.4, -31.0, 3.6, -27.5, 2.6, -24.0),
            CubicSeg::new(1.6, -21.5, 0.8, -20.0, 0.6, -18.0),
            CubicSeg::new(0.0, -21.5, 0.0, -26.0, 0.0, -29.0),
            CubicSeg::new(0.0, -31.5, 0.2, -33.5, 1.0, -34.5),
        ];
        let temple = [
            CubicSeg::new(16.5, -27.0, 11.5, -21.5, 9.5, -14.5),
            CubicSeg::new(14.5, -17.5, 18.0, -23.0, 21.5, -27.0),
            CubicSeg::new(24.5, -29.0, 26.5, -29.0, 27.5, -31.0),
            CubicSeg::new(25.5, -33.5, 21.5, -34.5, 18.5, -34.5),
        ];
        let cheek_hi = [
            CubicSeg::new(36.0, -14.0, 32.0, -8.5, 26.0, -6.5),
            CubicSeg::new(30.5, -4.5, 35.0, -6.5, 38.5, -8.5),
            CubicSeg::new(41.0, -10.0, 43.0, -10.0, 46.0, -10.0),
            CubicSeg::new(46.0, -12.0, 46.0, -13.0, 45.0, -14.0),
        ];
        let cheek_mid = [
            CubicSeg::new(40.0, -1.0, 36.5, 5.2, 30.0, 7.2),
            CubicSeg::new(27.0, 9.0, 25.0, 9.2, 23.0, 9.2),
            CubicSeg::new(26.5, 12.2, 32.0, 11.2, 35.2, 9.2),
            CubicSeg::new(34.0, 11.5, 32.0, 13.5, 29.8, 14.5),
            CubicSeg::new(36.2, 13.5, 40.5, 7.5, 47.0, 7.2),
            CubicSeg::new(49.0, 4.2, 49.0, 2.2, 48.0, 0.0),
        ];
        let cheek_lo = [
            CubicSeg::new(38.0, 12.5, 34.0, 20.5, 24.5, 20.5),
            CubicSeg::new(32.0, 23.5, 37.5, 19.5, 45.0, 17.5),
            CubicSeg::new(47.0, 15.5, 47.0, 13.5, 46.0, 12.5),
        ];
        let brow = [
            CubicSeg::new(14.0, -17.0, 20.0, -19.0, 25.0, -17.0),
            CubicSeg::new(21.0, -17.0, 16.0, -15.0, 13.0, -12.0),
            CubicSeg::new(12.0, -12.0, 12.0, -12.0, 11.0, -13.0),
        ];
        let muz = [
            CubicSeg::new(8.0, 5.5, 14.5, 6.5, 19.0, 7.0),
            CubicSeg::new(22.0, 8.5, 23.5, 12.0, 21.5, 15.5),
            CubicSeg::new(18.0, 20.0, 8.5, 22.0, 3.0, 19.5),
            CubicSeg::new(1.2, 16.0, 1.5, 12.0, 2.5, 8.5),
        ];

        let mut hi_pb = PathBuilder::new();
        let mut dark_pb = PathBuilder::new();
        let mut soft_pb = PathBuilder::new();
        let mut dots_pb = PathBuilder::new();

        for sign in [-1.0_f32, 1.0_f32] {
            let f = |x: f32, y: f32| head.face(sign * x, y + if sign < 0.0 { -0.45 } else { 0.0 });
            append_mapped_cubic(&mut hi_pb, (1.0, -26.0), &hl, f);
            append_mapped_cubic(&mut hi_pb, (11.0, -13.0), &brow, f);
            append_mapped_cubic(&mut dark_pb, (11.5, -35.5), &m_outer, f);
            append_mapped_cubic(&mut dark_pb, (1.0, -34.5), &m_mid, f);
            append_mapped_cubic(&mut dark_pb, (18.5, -34.5), &temple, f);
            append_mapped_cubic(&mut dark_pb, (45.0, -14.0), &cheek_hi, f);
            append_mapped_cubic(&mut dark_pb, (48.0, 0.0), &cheek_mid, f);
            append_mapped_cubic(&mut soft_pb, (46.0, 12.5), &cheek_lo, f);

            for &(dx, dy) in &[(11.4_f32, 12.2_f32), (14.8, 12.8), (13.3, 15.0)] {
                let dot = f(dx, dy);
                append_ellipse(
                    &mut dots_pb,
                    dot.x,
                    dot.y,
                    0.72 * head.scale,
                    0.55 * head.scale,
                );
            }
        }

        if let Some(p) = hi_pb.finish() {
            pixmap.fill_path(&p, &hi_paint, FillRule::Winding, transform, sil_mask);
        }
        if let Some(p) = dark_pb.finish() {
            pixmap.fill_path(&p, &dark_paint, FillRule::Winding, transform, sil_mask);
        }
        if let Some(p) = soft_pb.finish() {
            pixmap.fill_path(&p, &soft_paint, FillRule::Winding, transform, sil_mask);
        }

        let mut muz_pb = PathBuilder::new();
        let mut muz_core_pb = PathBuilder::new();
        for sign in [-1.0_f32, 1.0_f32] {
            let f = |x: f32, y: f32| head.face(sign * x, y + if sign < 0.0 { -0.45 } else { 0.0 });
            append_mapped_cubic(&mut muz_pb, (2.5, 8.5), &muz, f);
            let m_center = f(10.5, 13.0);
            append_ellipse(
                &mut muz_core_pb,
                m_center.x,
                m_center.y,
                8.8 * head.scale,
                6.2 * head.scale,
            );
        }
        if let Some(p) = muz_pb.finish() {
            pixmap.fill_path(
                &p,
                &solid_paint(spec.palette.muzzle_cream.with_alpha(165)),
                FillRule::Winding,
                transform,
                sil_mask,
            );
        }
        if let Some(p) = muz_core_pb.finish() {
            pixmap.fill_path(
                &p,
                &solid_paint(spec.palette.muzzle_cream.with_alpha(195)),
                FillRule::Winding,
                transform,
                sil_mask,
            );
        }
        if let Some(dp) = dots_pb.finish() {
            pixmap.fill_path(
                &dp,
                &solid_paint(spec.palette.whisker_dots),
                FillRule::Winding,
                transform,
                sil_mask,
            );
        }
    }

    // Soft white chin puff right below the mouth (2-tier soft feather)
    let chin = head.face(0.0, 19.5);
    if let Some(chin_ell) = ellipse_path(chin.x, chin.y, 11.5 * head.scale, 6.2 * head.scale) {
        pixmap.fill_path(
            &chin_ell,
            &solid_paint(spec.palette.muzzle_cream.with_alpha(145)),
            FillRule::Winding,
            transform,
            sil_mask,
        );
    }
    if let Some(chin_core) = ellipse_path(chin.x, chin.y, 7.6 * head.scale, 4.1 * head.scale) {
        pixmap.fill_path(
            &chin_core,
            &solid_paint(spec.palette.muzzle_cream.with_alpha(185)),
            FillRule::Winding,
            transform,
            sil_mask,
        );
    }

    // 7. Cozy warm silhouette outline
    pixmap.stroke_path(
        &sil_path,
        &solid_paint(spec.palette.outline),
        &round_stroke(1.4),
        transform,
        None,
    );

    // 8. Tucked chonky smoky-charcoal hind paws (authentic dark paws, NO white socks!)
    let draw_tucked_paw = |pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32| {
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        if let Some(ep) = ellipse_path(cx, cy, w * 0.5, h * 0.5) {
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(cx, y),
                Point::from_xy(cx, y + h),
                vec![
                    GradientStop::new(0.0, to_color(spec.palette.leg_base)),
                    GradientStop::new(0.55, to_color(spec.palette.paw_dark)),
                    GradientStop::new(
                        1.0,
                        to_color(spec.palette.paw_dark.blend(Rgba8::rgb(0, 0, 0), 0.18)),
                    ),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                pixmap.fill_path(&ep, &paint, FillRule::Winding, paw_ts, None);
            }
            pixmap.stroke_path(
                &ep,
                &solid_paint(spec.palette.outline),
                &round_stroke(1.25),
                paw_ts,
                None,
            );
            // Cute toe separation ticks (batched into 1 Path)
            let mut ticks_pb = PathBuilder::new();
            for tx in [-2.6_f32, 2.6_f32] {
                ticks_pb.move_to(cx + tx, cy + h * 0.12);
                ticks_pb.line_to(cx + tx * 0.9, cy + h * 0.44);
            }
            if let Some(ticks) = ticks_pb.finish() {
                pixmap.stroke_path(
                    &ticks,
                    &solid_paint(spec.palette.crease),
                    &round_stroke(1.0),
                    paw_ts,
                    None,
                );
            }
        }
    };

    draw_tucked_paw(pixmap, left_hind_x, left_hind_y, hind_w, left_hind_h);
    if right_tucked {
        draw_tucked_paw(pixmap, right_hind_x, right_hind_y, hind_w, right_hind_h);
    }
}

/// Shared limb renderer obeying Red-Line #1 (identical shoulder fade `0.04->0.32`,
/// 3 charcoal bracelet rings, and smooth smoky paw fade `0.70->0.86` across raised,
/// hind, and drag limbs!).
#[allow(clippy::too_many_arguments)]
fn draw_limb(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    start: Vec2,
    ctrl: Vec2,
    end: Vec2,
    start_w: f32,
    end_w: f32,
    spec: &CatCharacterSpec,
    transform: Transform,
    outline_only: bool,
    paw_fade_start: f32,
    paw_fade_end: f32,
) {
    const STEPS: usize = 10;
    let eval_q = |t: f32| -> Vec2 {
        let u = 1.0 - t;
        start * (u * u) + ctrl * (2.0 * u * t) + end * (t * t)
    };
    let eval_dt = |t: f32| -> Vec2 {
        let u = 1.0 - t;
        ((ctrl - start) * (2.0 * u) + (end - ctrl) * (2.0 * t)).normalized()
    };

    let mut left_pts = Vec::with_capacity(STEPS + 1);
    let mut right_pts = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let t = (i as f32) / (STEPS as f32);
        let p = eval_q(t);
        let tan = eval_dt(t);
        let n = Vec2::new(-tan.y, tan.x);
        let hw = lerpf(start_w, end_w, t) * 0.5;
        left_pts.push(p + n * hw);
        right_pts.push(p - n * hw);
    }

    let mut pb = PathBuilder::new();
    let tan0 = eval_dt(0.0);
    let sh_apex = start - tan0 * (start_w * 0.45);
    pb.move_to(left_pts[0].x, left_pts[0].y);
    for p in &left_pts[1..] {
        pb.line_to(p.x, p.y);
    }
    let tan1 = eval_dt(1.0);
    let paw_r = end_w * 0.58;
    let tip_apex = end + tan1 * (paw_r * 0.95);
    let lc = *left_pts.last().unwrap() + tan1 * (paw_r * 0.8);
    let rc = *right_pts.last().unwrap() + tan1 * (paw_r * 0.8);
    let r_end = *right_pts.last().unwrap();
    pb.quad_to(lc.x, lc.y, tip_apex.x, tip_apex.y);
    pb.quad_to(rc.x, rc.y, r_end.x, r_end.y);
    for p in right_pts.iter().rev().skip(1) {
        pb.line_to(p.x, p.y);
    }
    pb.quad_to(sh_apex.x, sh_apex.y, left_pts[0].x, left_pts[0].y);
    pb.close();

    let Some(limb_path) = pb.finish() else {
        return;
    };

    if outline_only {
        pixmap.stroke_path(
            &limb_path,
            &solid_paint(Rgba8::rgb(255, 255, 255)),
            &round_stroke(3.6),
            transform,
            None,
        );
        return;
    }

    let Some(mask) = masks.fill_primary(&limb_path, transform) else {
        return;
    };

    // 1. Shoulder fade 0.04 -> 0.32 into Maru's grey-brown leg base
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(start.x, start.y),
        Point::from_xy(end.x, end.y),
        vec![
            GradientStop::new(0.00, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.04, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.32, to_color(spec.palette.leg_base)),
            GradientStop::new(1.00, to_color(spec.palette.leg_base)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&limb_path, &paint, FillRule::Winding, transform, None);
    }

    // 2. Three wavy charcoal mackerel bracelet rings along Maru's arm (batched dark rings)
    let map_arm = |side: f32, t: f32| -> Vec2 {
        let tc = t.clamp(0.0, 1.0);
        let p = eval_q(tc);
        let tan = eval_dt(tc);
        let n = Vec2::new(-tan.y, tan.x);
        let w = lerpf(start_w, end_w, tc);
        p + n * (side * w)
    };
    let ring_segs = [
        CubicSeg::new(-0.10, -0.10, 0.23, 0.65, 0.65, 0.12),
        CubicSeg::new(0.66, 0.60, 0.61, 0.83, 0.59, 1.15),
        CubicSeg::new(0.26, 1.60, -0.20, 0.58, -0.61, 0.90),
        CubicSeg::new(-0.66, 0.60, -0.66, 0.20, -0.60, 0.0),
    ];
    if let Some(rp) =
        mapped_cubic_path((-0.60, 0.0), &ring_segs, |x, v| map_arm(x, 0.26 + v * 0.09))
    {
        pixmap.fill_path(
            &rp,
            &solid_paint(spec.palette.stripe_soft),
            FillRule::Winding,
            transform,
            Some(mask),
        );
    }
    let mut dark_rings_pb = PathBuilder::new();
    for &(t_pos, thick) in &[(0.48_f32, 0.10_f32), (0.69, 0.08)] {
        append_mapped_cubic(&mut dark_rings_pb, (-0.60, 0.0), &ring_segs, |x, v| {
            map_arm(x, t_pos + v * thick)
        });
    }
    if let Some(rp) = dark_rings_pb.finish() {
        pixmap.fill_path(
            &rp,
            &solid_paint(spec.palette.stripe_dark),
            FillRule::Winding,
            transform,
            Some(mask),
        );
    }

    // 3. Smooth smoky-charcoal paw fade (`0.70 -> 0.86` active, `0.74 -> 0.85` drag) — NO hard cut!
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(start.x, start.y),
        Point::from_xy(end.x, end.y),
        vec![
            GradientStop::new(0.0, to_color(spec.palette.paw_dark.with_alpha(0))),
            GradientStop::new(
                paw_fade_start,
                to_color(spec.palette.paw_dark.with_alpha(0)),
            ),
            GradientStop::new(paw_fade_end, to_color(spec.palette.paw_dark)),
            GradientStop::new(1.0, to_color(spec.palette.paw_dark)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&limb_path, &paint, FillRule::Winding, transform, None);
    }

    // 4. Seamless outer outline starting after the shoulder blend (`t >= 0.20`) — batched into 1 Path!
    let mut edge_pb = PathBuilder::new();
    edge_pb.move_to(left_pts[2].x, left_pts[2].y);
    for p in &left_pts[3..] {
        edge_pb.line_to(p.x, p.y);
    }
    let l_last = *left_pts.last().unwrap();
    let r_last = *right_pts.last().unwrap();
    let lc2 = l_last + tan1 * (paw_r * 0.8);
    let rc2 = r_last + tan1 * (paw_r * 0.8);
    edge_pb.quad_to(lc2.x, lc2.y, tip_apex.x, tip_apex.y);
    edge_pb.quad_to(rc2.x, rc2.y, r_last.x, r_last.y);
    for p in right_pts[2..right_pts.len() - 1].iter().rev() {
        edge_pb.line_to(p.x, p.y);
    }
    if let Some(edge_path) = edge_pb.finish() {
        pixmap.stroke_path(
            &edge_path,
            &solid_paint(spec.palette.outline),
            &round_stroke(1.35),
            transform,
            None,
        );
    }
    let n1 = Vec2::new(-tan1.y, tan1.x);
    let mut toes_pb = PathBuilder::new();
    for side in [-2.3_f32, 2.3_f32] {
        let p0 = end + n1 * side + tan1 * 1.4;
        let p1 = end + n1 * (side * 0.85) + tan1 * (paw_r * 0.78);
        toes_pb.move_to(p0.x, p0.y);
        toes_pb.line_to(p1.x, p1.y);
    }
    if let Some(toes) = toes_pb.finish() {
        pixmap.stroke_path(
            &toes,
            &solid_paint(spec.palette.crease),
            &round_stroke(1.0),
            transform,
            None,
        );
    }
}

/// Idle seated front leg (matching Red-Line #1: shoulder fade `0.04->0.32`, bracelet rings,
/// smooth smoky paw fade `0.58->0.78`).
fn draw_idle_front_leg(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    top: Vec2,
    bottom: Vec2,
    alpha: f32,
    spec: &CatCharacterSpec,
    transform: Transform,
) {
    if alpha <= 0.01 {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let hw_top = 8.4_f32;
    let hw_bot = 8.2_f32;

    let mut pb = PathBuilder::new();
    pb.move_to(top.x - hw_top, top.y);
    pb.line_to(top.x + hw_top, top.y);
    pb.quad_to(
        top.x + hw_top + 1.0,
        (top.y + bottom.y) * 0.5,
        bottom.x + hw_bot,
        bottom.y,
    );
    pb.cubic_to(
        bottom.x + hw_bot,
        bottom.y + 7.5,
        bottom.x - hw_bot,
        bottom.y + 7.5,
        bottom.x - hw_bot,
        bottom.y,
    );
    pb.quad_to(
        top.x - hw_top - 1.0,
        (top.y + bottom.y) * 0.5,
        top.x - hw_top,
        top.y,
    );
    pb.close();
    let Some(path) = pb.finish() else {
        return;
    };
    let Some(mask) = masks.fill_primary(&path, transform) else {
        return;
    };

    // 1. Shoulder fade 0.04 -> 0.32
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(top.x, top.y),
        Point::from_xy(bottom.x, bottom.y + 6.0),
        vec![
            GradientStop::new(0.00, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.04, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.32, to_color(spec.palette.leg_base.with_alpha(a))),
            GradientStop::new(1.00, to_color(spec.palette.leg_base.with_alpha(a))),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }

    // 2. Two horizontal charcoal bracelet rings
    for &(frac, col) in &[
        (0.34_f32, spec.palette.stripe_soft),
        (0.56_f32, spec.palette.stripe_dark),
    ] {
        let ry = lerpf(top.y, bottom.y, frac);
        if let Some(ring) = rounded_rect_path(top.x - 10.0, ry - 2.2, 20.0, 4.2, 2.0) {
            pixmap.fill_path(
                &ring,
                &solid_paint(col.with_alpha((a as u16 * 220 / 255) as u8)),
                FillRule::Winding,
                transform,
                Some(mask),
            );
        }
    }

    // 3. Smooth smoky charcoal paw fade `0.58 -> 0.78`
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(top.x, top.y),
        Point::from_xy(bottom.x, bottom.y + 6.0),
        vec![
            GradientStop::new(0.00, to_color(spec.palette.paw_dark.with_alpha(0))),
            GradientStop::new(0.58, to_color(spec.palette.paw_dark.with_alpha(0))),
            GradientStop::new(0.78, to_color(spec.palette.paw_dark.with_alpha(a))),
            GradientStop::new(1.00, to_color(spec.palette.paw_dark.with_alpha(a))),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }

    // 4. Side creases & rounded bottom paw contour + toe lines
    let line_col = spec
        .palette
        .outline
        .with_alpha((a as u16 * 210 / 255) as u8);
    let mut seam = PathBuilder::new();
    seam.move_to(top.x - hw_top - 0.2, lerpf(top.y, bottom.y, 0.28));
    seam.line_to(bottom.x - hw_bot, bottom.y);
    seam.cubic_to(
        bottom.x - hw_bot,
        bottom.y + 7.5,
        bottom.x + hw_bot,
        bottom.y + 7.5,
        bottom.x + hw_bot,
        bottom.y,
    );
    seam.line_to(top.x + hw_top + 0.2, lerpf(top.y, bottom.y, 0.28));
    if let Some(sp) = seam.finish() {
        pixmap.stroke_path(
            &sp,
            &solid_paint(line_col),
            &round_stroke(1.35),
            transform,
            None,
        );
    }
    for dx in [-2.6_f32, 2.6_f32] {
        if let Some(toe) = polyline_path(&[
            Vec2::new(bottom.x + dx, bottom.y + 1.5),
            Vec2::new(bottom.x + dx * 0.9, bottom.y + 5.2),
        ]) {
            pixmap.stroke_path(
                &toe,
                &solid_paint(spec.palette.crease.with_alpha((a as u16 * 190 / 255) as u8)),
                &round_stroke(1.0),
                transform,
                None,
            );
        }
    }
}

/// Cozy chest-tuck paw pose (inspired by Littleone video `00:01-00:03` when one paw types).
fn draw_tuck_paw(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    shoulder: Vec2,
    side_sign: f32,
    tuck: f32,
    spec: &CatCharacterSpec,
    transform: Transform,
) {
    let paw_pos = shoulder + Vec2::new(-side_sign * 10.5, 22.0 - 4.0 * tuck);
    let ctrl = shoulder + Vec2::new(side_sign * 3.0, 21.0);
    draw_limb(
        pixmap, masks, shoulder, ctrl, paw_pos, 17.0, 14.2, spec, transform, false, 0.64, 0.82,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_front_paws(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    seat: Vec2,
    head: &HeadCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
    outline_only: bool,
) {
    let lie_s = smooth01(pose.lie_intensity);
    let idle_alpha = 1.0 - smoothstep(0.48, 0.78, lie_s);
    let bw = spec.proportions.body_width;
    let sh_x = 20.0 * bw * spec.proportions.arm_spacing;
    let head_bottom = head.center.y + 44.0 * head.scale;
    let sh_y = (seat.y - 44.0).max(head_bottom);

    let left_sh = Vec2::new(seat.x - sh_x, sh_y);
    let right_sh = Vec2::new(seat.x + sh_x, sh_y);

    // Left front paw (viewer-left)
    if pose.left_paw_active || pose.left_paw_on_mouse {
        let mut target = pose.left_paw;
        if pose.left_paw_on_mouse {
            target.y += pose.scroll_paw_offset;
        }
        let mid = left_sh.lerp(target, 0.48) + Vec2::new(-10.0, -8.0);
        draw_limb(
            pixmap,
            masks,
            left_sh,
            mid,
            target,
            18.5,
            13.5,
            spec,
            transform,
            outline_only,
            0.70,
            0.86,
        );
    } else if !outline_only && pose.left_paw_tuck > 0.12 && spec.cozy_tuck_paw && lie_s < 0.3 {
        draw_tuck_paw(
            pixmap,
            masks,
            left_sh,
            -1.0,
            pose.left_paw_tuck,
            spec,
            transform,
        );
    } else if !outline_only && idle_alpha > 0.01 {
        let top = Vec2::new(seat.x - 16.5 * bw, sh_y - 2.0);
        let bot = Vec2::new(seat.x - 16.0 * bw, seat.y + 8.5);
        draw_idle_front_leg(pixmap, masks, top, bot, idle_alpha, spec, transform);
    }

    // Right front paw (viewer-right)
    if pose.right_paw_active || pose.right_paw_on_mouse {
        let mut target = pose.right_paw;
        if pose.right_paw_on_mouse {
            target.y += pose.scroll_paw_offset;
        }
        let mid = right_sh.lerp(target, 0.48) + Vec2::new(10.0, -8.0);
        draw_limb(
            pixmap,
            masks,
            right_sh,
            mid,
            target,
            18.5,
            13.5,
            spec,
            transform,
            outline_only,
            0.70,
            0.86,
        );
    } else if !outline_only && pose.right_paw_tuck > 0.12 && spec.cozy_tuck_paw && lie_s < 0.3 {
        draw_tuck_paw(
            pixmap,
            masks,
            right_sh,
            1.0,
            pose.right_paw_tuck,
            spec,
            transform,
        );
    } else if !outline_only && idle_alpha > 0.01 {
        let top = Vec2::new(seat.x + 16.5 * bw, sh_y - 2.0);
        let bot = Vec2::new(seat.x + 16.0 * bw, seat.y + 8.5);
        draw_idle_front_leg(pixmap, masks, top, bot, idle_alpha, spec, transform);
    }
}

fn draw_hind_foot(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    seat: Vec2,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
    outline_only: bool,
) {
    if pose.hind_foot_active <= 0.03 {
        return;
    }
    let bw = spec.proportions.body_width;
    let dir = match pose.handedness {
        DeskHandedness::RightHanded => 1.0_f32,
        DeskHandedness::LeftHanded => -1.0_f32,
    };
    let hip = Vec2::new(seat.x + dir * 26.0 * bw, seat.y + 2.0);
    let mid = hip.lerp(pose.hind_foot, 0.5) + Vec2::new(dir * 10.0, -8.0);
    draw_limb(
        pixmap,
        masks,
        hip,
        mid,
        pose.hind_foot,
        15.0,
        12.0,
        spec,
        transform,
        outline_only,
        0.70,
        0.86,
    );
}

fn draw_eye_3d(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    head: &HeadCtx,
    sign: f32,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
) {
    let proj = project_head_3d(sign * 17.2, -2.0, 27.5, head.yaw_rad, head.pitch_rad);
    let eye_normal = head.yaw_rad + sign * 0.34;
    let fore_x = (eye_normal.cos() / 0.34_f32.cos()).clamp(0.64, 1.06);
    let fore_y = (head.pitch_rad * 0.85).cos().clamp(0.78, 1.03);

    let eye_ts = transform
        .pre_translate(head.center.x, head.center.y)
        .pre_rotate(head.tilt.to_degrees())
        .pre_scale(head.scale, head.scale)
        .pre_translate(proj.x, proj.y)
        .pre_scale(fore_x, fore_y);

    // Priority 0: Dizzy spiral (@ @)
    if pose.dizzy_intensity.max(pose.scruff_dizzy_intensity) > 0.28 && !pose.password_focused {
        if let Some(bg) = ellipse_path(0.0, 0.0, 11.5, 11.0) {
            pixmap.fill_path(
                &bg,
                &solid_paint(Rgba8::rgb(252, 250, 245)),
                FillRule::Winding,
                eye_ts,
                None,
            );
            pixmap.stroke_path(
                &bg,
                &solid_paint(spec.eyes.eyeliner_rim),
                &round_stroke(1.4),
                eye_ts,
                None,
            );
        }
        let mut pts = Vec::with_capacity(42);
        let spin = if pose.dizzy_phase.abs() > 1e-4 {
            pose.dizzy_phase * sign
        } else {
            pose.time * 7.5 * sign
        };
        for i in 0..42 {
            let t = i as f32 / 41.0;
            let theta = spin + t * 5.2 * std::f32::consts::PI * sign;
            let r = 1.0 + 8.6 * t;
            pts.push(Vec2::new(theta.cos() * r, theta.sin() * r));
        }
        if let Some(sp) = polyline_path(&pts) {
            pixmap.stroke_path(
                &sp,
                &solid_paint(spec.eyes.pupil),
                &round_stroke(1.5),
                eye_ts,
                None,
            );
        }
        return;
    }

    // Priority 1: Happy closed smiling arc (Petting & Password Privacy!)
    if pose.is_happy_closed_eyes() {
        let mut pb = PathBuilder::new();
        pb.move_to(-11.2, 1.0);
        pb.quad_to(sign * 1.2, 4.2, 11.2, 1.0);
        if let Some(arc) = pb.finish() {
            pixmap.stroke_path(
                &arc,
                &solid_paint(spec.eyes.closed_lid),
                &round_stroke(2.5),
                eye_ts,
                None,
            );
        }
        return;
    }

    // Priority 1b: Peaceful sleeping downward arc
    if pose.sleepiness > 0.62 && pose.scruff_startle < 0.15 {
        let mut pb = PathBuilder::new();
        pb.move_to(-10.5, 0.4);
        pb.quad_to(0.0, 5.2, 10.5, 0.4);
        if let Some(arc) = pb.finish() {
            pixmap.stroke_path(
                &arc,
                &solid_paint(spec.eyes.closed_lid),
                &round_stroke(2.4),
                eye_ts,
                None,
            );
        }
        return;
    }

    // Priority 2: Blissful half-squint (body pet wind-down)
    if pose.is_blissful_squint() {
        let mut pb = PathBuilder::new();
        pb.move_to(-11.0, -0.5);
        pb.quad_to(0.0, 0.6, 11.0, -0.5);
        pb.quad_to(0.0, 4.8, -11.0, -0.5);
        pb.close();
        if let Some(lens) = pb.finish() {
            pixmap.fill_path(
                &lens,
                &solid_paint(spec.eyes.iris_mid),
                FillRule::Winding,
                eye_ts,
                None,
            );
            pixmap.stroke_path(
                &lens,
                &solid_paint(spec.eyes.eyeliner_rim),
                &round_stroke(1.4),
                eye_ts,
                None,
            );
        }
        return;
    }

    // Priority 3: Open 2.5D eye (antialiased clip mask — zero 80x80 supersample hack needed!)
    let hunt = pose.hunt_intensity.clamp(0.0, 1.0);
    let closure = pose
        .effective_eye_closure()
        .max(pose.scruff_startle * 0.44)
        .clamp(0.0, 1.0);
    if closure >= 0.99 {
        let mut pb = PathBuilder::new();
        pb.move_to(-10.5, 1.0);
        pb.quad_to(0.0, 3.6, 10.5, 1.0);
        if let Some(arc) = pb.finish() {
            pixmap.stroke_path(
                &arc,
                &solid_paint(spec.eyes.closed_lid),
                &round_stroke(2.3),
                eye_ts,
                None,
            );
        }
        return;
    }

    let cant_deg = (sign * 0.06 * (1.0 - hunt * 0.6)).to_degrees();
    let open_ts = eye_ts.pre_rotate(cant_deg);
    let rx = 11.8 + 1.2 * hunt;
    let ry = 10.6 + 1.9 * hunt;
    let Some(eye_ellipse) = ellipse_path(0.0, 0.0, rx, ry) else {
        return;
    };

    let eye_bounds = Some(eye_ellipse.bounds());
    if masks.fill_primary(&eye_ellipse, open_ts).is_none() {
        return;
    }

    // Eyelid top-down curtain
    if closure > 0.01 {
        let y_top = -ry + 2.0 * ry * closure;
        let h_open = (2.0 * ry * (1.0 - closure)).max(0.5);
        if let Some(open_rect) =
            rounded_rect_path(-rx - 2.0, y_top, 2.0 * rx + 4.0, h_open + 2.0, 0.0)
        {
            masks.intersect_primary_with_tertiary(&open_rect, open_ts, eye_bounds);
        }
    }

    // Angry V-brow clip
    if pose.anger_intensity > 0.08 {
        let drop = pose.anger_intensity * 8.2;
        let inner_x = -sign * (rx + 4.0);
        let outer_x = sign * (rx + 4.0);
        let brow_poly = [
            Vec2::new(inner_x, -ry + drop),
            Vec2::new(outer_x, -ry - 2.0),
            Vec2::new(outer_x, ry + 4.0),
            Vec2::new(inner_x, ry + 4.0),
        ];
        if let Some(bp) = polygon_path(&brow_poly) {
            masks.intersect_primary_with_tertiary(&bp, open_ts, eye_bounds);
        }
    }

    let clip_mask = masks.primary_mask();

    // 1. Maru's olive-chartreuse vertical iris gradient
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, -ry),
        Point::from_xy(0.0, ry),
        vec![
            GradientStop::new(0.00, to_color(spec.eyes.iris_top)),
            GradientStop::new(0.50, to_color(spec.eyes.iris_mid)),
            GradientStop::new(1.00, to_color(spec.eyes.iris_bottom)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        let iris_mask = if closure > 0.01 || pose.anger_intensity > 0.08 {
            clip_mask
        } else {
            None
        };
        pixmap.fill_path(&eye_ellipse, &paint, FillRule::Winding, open_ts, iris_mask);
    }

    // 2. Pupil morphing smoothly from vertical slit -> huge round boba eye!
    let px = pose.eye_gaze.x * (4.2 - 1.2 * hunt);
    let py = pose.eye_gaze.y * (3.6 - 1.0 * hunt);
    let normal_w = 5.0 * pose.pupil_scale;
    let normal_h = 13.5 * pose.pupil_scale.min(1.12);
    let hunt_diam = 18.6_f32;
    let pupil_w = lerpf(normal_w, hunt_diam, hunt);
    let pupil_h = lerpf(normal_h, hunt_diam, hunt);

    if let Some(pupil_path) = ellipse_path(px, py, pupil_w * 0.5, pupil_h * 0.5) {
        pixmap.fill_path(
            &pupil_path,
            &solid_paint(spec.eyes.pupil),
            FillRule::Winding,
            open_ts,
            clip_mask,
        );
    }

    // 3. Catchlights (subtle glint at rest, bright anime/boba sparkle in hunting!)
    let glint_alpha = if hunt > 0.20 {
        (((hunt - 0.20) / 0.50).min(1.0) * 240.0) as u8
    } else {
        165
    };
    let glint_r = if hunt > 0.20 { 2.3 + 0.9 * hunt } else { 1.45 };
    if let Some(glint) = ellipse_path(
        px - pupil_w * 0.22 - 1.2,
        py - pupil_h * 0.22 - 1.0,
        glint_r,
        glint_r,
    ) {
        pixmap.fill_path(
            &glint,
            &solid_paint(Rgba8::rgba(255, 255, 255, glint_alpha)),
            FillRule::Winding,
            open_ts,
            clip_mask,
        );
    }
    if hunt > 0.40
        && let Some(glint2) = ellipse_path(px + pupil_w * 0.18, py + pupil_h * 0.20, 1.35, 1.35)
    {
        pixmap.fill_path(
            &glint2,
            &solid_paint(Rgba8::rgba(255, 255, 255, (hunt * 200.0) as u8)),
            FillRule::Winding,
            open_ts,
            clip_mask,
        );
    }

    // 4. Maru's iconic dark charcoal eyeliner rim!
    pixmap.stroke_path(
        &eye_ellipse,
        &solid_paint(spec.eyes.eyeliner_rim),
        &round_stroke(1.65),
        open_ts,
        clip_mask,
    );
    // Crisp upper lash accent
    let mut lash_pb = PathBuilder::new();
    lash_pb.move_to(-rx * 0.92, -ry * 0.22);
    lash_pb.quad_to(0.0, -ry * 1.12, rx * 0.92, -ry * 0.22);
    if let Some(lash) = lash_pb.finish() {
        pixmap.stroke_path(
            &lash,
            &solid_paint(spec.eyes.eyeliner_rim),
            &round_stroke(1.8),
            open_ts,
            clip_mask,
        );
    }
}

fn draw_head_features(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    head: &HeadCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
) {
    // 1. Both 2.5D eyes
    draw_eye_3d(pixmap, masks, head, -1.0, spec, pose, transform);
    draw_eye_3d(pixmap, masks, head, 1.0, spec, pose, transform);

    // 2. Terracotta-pink triangle nose (distinctive in all 4 Maru photos!)
    let nose_top_l = head.face(-3.8, 7.6);
    let nose_top_r = head.face(3.8, 7.6);
    let nose_bot = head.face(0.0, 11.8);
    let mut npb = PathBuilder::new();
    npb.move_to(nose_top_l.x, nose_top_l.y);
    npb.quad_to(
        head.face(0.0, 6.8).x,
        head.face(0.0, 6.8).y,
        nose_top_r.x,
        nose_top_r.y,
    );
    npb.quad_to(
        head.face(2.4, 10.6).x,
        head.face(2.4, 10.6).y,
        nose_bot.x,
        nose_bot.y,
    );
    npb.quad_to(
        head.face(-2.4, 10.6).x,
        head.face(-2.4, 10.6).y,
        nose_top_l.x,
        nose_top_l.y,
    );
    npb.close();
    if let Some(nose_path) = npb.finish() {
        pixmap.fill_path(
            &nose_path,
            &solid_paint(spec.palette.nose_fill),
            FillRule::Winding,
            transform,
            None,
        );
        pixmap.stroke_path(
            &nose_path,
            &solid_paint(spec.palette.nose_rim),
            &round_stroke(0.95),
            transform,
            None,
        );
    }

    // 3. Yawn mouth or gentle soft ω mouth
    if pose.yawn_amount > 0.05 {
        let yc = head.face(0.0, 16.5);
        let yr = 5.8 * pose.yawn_amount * head.scale;
        if let Some(yawn) = ellipse_path(yc.x, yc.y, 4.6 * head.scale, yr) {
            pixmap.fill_path(
                &yawn,
                &solid_paint(Rgba8::rgb(0xC9, 0x67, 0x6B)),
                FillRule::Winding,
                transform,
                None,
            );
            pixmap.stroke_path(
                &yawn,
                &solid_paint(spec.palette.mouth),
                &round_stroke(1.1),
                transform,
                None,
            );
        }
    } else if spec.show_neutral_mouth {
        let m_mid = head.face(0.0, 14.5);
        let m_l = head.face(-4.4, 15.2);
        let m_r = head.face(4.4, 15.2);
        let mut mpb = PathBuilder::new();
        mpb.move_to(nose_bot.x, nose_bot.y + 0.5);
        mpb.line_to(m_mid.x, m_mid.y);
        mpb.move_to(m_l.x, m_l.y);
        mpb.quad_to(
            head.face(-2.2, 16.8).x,
            head.face(-2.2, 16.8).y,
            m_mid.x,
            m_mid.y,
        );
        mpb.quad_to(head.face(2.2, 16.8).x, head.face(2.2, 16.8).y, m_r.x, m_r.y);
        if let Some(mouth) = mpb.finish() {
            pixmap.stroke_path(
                &mouth,
                &solid_paint(spec.palette.mouth),
                &round_stroke(1.15),
                transform,
                None,
            );
        }
    }

    // 4. Bright white 3D whiskers (3 per side)
    for sign in [-1.0_f32, 1.0_f32] {
        for &(ry, ty, len) in &[
            (10.2_f32, 8.0_f32, 24.0_f32),
            (13.4, 13.8, 26.0),
            (16.4, 19.2, 22.0),
        ] {
            let p0 = head.face(sign * 21.0, ry);
            let p1 = head.face(sign * (21.0 + len * 0.55), (ry + ty) * 0.5 - 0.6);
            let p2 = head.face(sign * (21.0 + len), ty);
            let mut wpb = PathBuilder::new();
            wpb.move_to(p0.x, p0.y);
            wpb.quad_to(p1.x, p1.y, p2.x, p2.y);
            if let Some(w) = wpb.finish() {
                pixmap.stroke_path(
                    &w,
                    &solid_paint(spec.palette.whiskers),
                    &round_stroke(1.15),
                    transform,
                    None,
                );
            }
        }
    }

    // 5. Episodic anger comic vein mark
    if pose.anger_intensity > 0.25 {
        let pulse = 1.0 + 0.10 * (pose.time * 14.0).sin();
        let vc = head.local(26.0, -22.0);
        let s = 4.6 * pulse;
        let col = Rgba8::rgba(0xE8, 0x45, 0x45, (pose.anger_intensity * 240.0) as u8);
        for &(sx, sy) in &[(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let mut vpb = PathBuilder::new();
            vpb.move_to(vc.x + sx * s * 0.25, vc.y + sy * s);
            vpb.quad_to(
                vc.x + sx * s * 0.25,
                vc.y + sy * s * 0.25,
                vc.x + sx * s,
                vc.y + sy * s * 0.25,
            );
            if let Some(vp) = vpb.finish() {
                pixmap.stroke_path(&vp, &solid_paint(col), &round_stroke(1.5), transform, None);
            }
        }
    }
}

/// 2.5D headphones anchored directly to `head.center` (retained in BOTH Seated AND Scruff-Drag modes — Red-Line #2!).
fn draw_music_headphones(
    pixmap: &mut Pixmap,
    head: &HeadCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
) {
    if pose.music_intensity <= 0.01 {
        return;
    }
    let pop = smooth01(pose.music_intensity);
    let drop_y = -14.0 * (1.0 - pop);
    let mk_col = |r: u8, g: u8, b: u8, a: f32| {
        Rgba8::rgba(r, g, b, (a * pop * 255.0).round().clamp(0.0, 255.0) as u8)
    };
    let beat = 0.72 + 0.28 * pose.music_phase.sin().abs();
    let accent = spec.eyes.iris_mid;
    let cf = spec.proportions.cheek_fullness;
    let yaw_shift = pose.head_yaw * 2.5;
    let ear_x = 43.0 * cf;
    let ear_y = 2.0_f32;
    let crown_y = -36.5_f32;

    let hp_ts = transform
        .pre_translate(head.center.x, head.center.y + drop_y)
        .pre_rotate(head.tilt.to_degrees())
        .pre_scale(head.scale, head.scale);

    // 1. Cushioned over-head arch band + subtle sheen
    let mut bpb = PathBuilder::new();
    bpb.move_to(-ear_x + yaw_shift * 0.4, ear_y - 4.0);
    bpb.cubic_to(
        -ear_x * 0.94 + yaw_shift * 0.2,
        crown_y - 7.5,
        ear_x * 0.94 + yaw_shift * 0.2,
        crown_y - 7.5,
        ear_x + yaw_shift * 0.4,
        ear_y - 4.0,
    );
    if let Some(band) = bpb.finish() {
        pixmap.stroke_path(
            &band,
            &solid_paint(mk_col(41, 44, 54, 0.98)),
            &round_stroke(6.2),
            hp_ts,
            None,
        );
        pixmap.stroke_path(
            &band,
            &solid_paint(mk_col(255, 255, 255, 0.22)),
            &round_stroke(1.6),
            hp_ts,
            None,
        );
    }

    // 2. Left & right cushioned over-ear cups + beat-pulsing Maru olive-gold LED rings
    for side in [-1.0_f32, 1.0_f32] {
        let cup_ts = hp_ts
            .pre_translate(side * ear_x + yaw_shift * 0.55, ear_y)
            .pre_rotate(side * -5.7);
        if let Some(pad) = ellipse_path(-side * 1.5, 0.0, 5.2, 12.0) {
            pixmap.fill_path(
                &pad,
                &solid_paint(mk_col(26, 28, 36, 0.96)),
                FillRule::Winding,
                cup_ts,
                None,
            );
        }
        if let Some(shell) = ellipse_path(side * 2.0, 0.0, 6.6, 13.2) {
            pixmap.fill_path(
                &shell,
                &solid_paint(mk_col(54, 59, 72, 0.99)),
                FillRule::Winding,
                cup_ts,
                None,
            );
        }
        if let Some(ring) = ellipse_path(side * 2.4, 0.0, 4.0, 8.2) {
            pixmap.stroke_path(
                &ring,
                &solid_paint(mk_col(accent.r, accent.g, accent.b, 0.88 * beat)),
                &round_stroke(1.7),
                cup_ts,
                None,
            );
        }
    }

    // 3. Three floating vector musical notes (♪ / ♫) drifting upward on both sides!
    const NOTES: [(f32, f32, bool); 3] =
        [(-1.0, 0.00, false), (1.0, 0.36, true), (-1.0, 0.68, true)];
    for (side, off, dbl) in NOTES {
        let cyc = (pose.music_phase * 0.14 + off).rem_euclid(1.0);
        let fade_in = (cyc / 0.18).min(1.0);
        let fade_out = ((1.0 - cyc) / 0.26).min(1.0);
        let alpha = fade_in * fade_out * 0.92;
        if alpha < 0.03 {
            continue;
        }
        let nx = side * (ear_x + 10.0) + (cyc * std::f32::consts::TAU + off * 4.0).sin() * 5.5;
        let ny = ear_y - 12.0 - cyc * 44.0;
        let n_scale = 0.78 + 0.28 * (cyc * std::f32::consts::PI).sin();

        let note_ts = hp_ts.pre_translate(nx, ny).pre_scale(n_scale, n_scale);
        for pass in 0..2 {
            let p_ts = if pass == 0 {
                note_ts.pre_translate(0.8, 1.0)
            } else {
                note_ts
            };
            let col = if pass == 0 {
                mk_col(26, 28, 38, alpha * 0.80)
            } else {
                mk_col(0xF6, 0xCE, 0x5E, alpha)
            };
            let paint = solid_paint(col);
            let stroke = round_stroke(1.6);

            if let Some(head1) = ellipse_path(-0.6, -0.3, 2.6, 1.9) {
                pixmap.fill_path(&head1, &paint, FillRule::Winding, p_ts, None);
            }
            if dbl {
                if let Some(beam) = polyline_path(&[
                    Vec2::new(1.6, -0.6),
                    Vec2::new(1.6, -11.5),
                    Vec2::new(8.4, -13.2),
                    Vec2::new(8.4, -2.4),
                ]) {
                    pixmap.stroke_path(&beam, &paint, &stroke, p_ts, None);
                }
                if let Some(head2) = ellipse_path(6.2, -2.1, 2.6, 1.9) {
                    pixmap.fill_path(&head2, &paint, FillRule::Winding, p_ts, None);
                }
            } else {
                let mut npb = PathBuilder::new();
                npb.move_to(1.6, -0.6);
                npb.line_to(1.6, -11.5);
                npb.cubic_to(4.4, -11.0, 6.0, -9.4, 6.2, -7.5);
                if let Some(flag) = npb.finish() {
                    pixmap.stroke_path(&flag, &paint, &stroke, p_ts, None);
                }
            }
        }
    }
}

/// Front-facing "long cat" scruff drag pose preserving Red-Line #1 (identical forearms) and Red-Line #2 (headphones).
#[allow(clippy::too_many_arguments)]
fn draw_scruff_drag(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    kb_cache: &mut KeyboardCache,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    let bw = spec.proportions.body_width;
    let hs = spec.proportions.head_scale;
    let seat = pose.handedness.seat_anchor();
    let head_center = Vec2::new(seat.x, 84.0);
    let pinch = Vec2::new(head_center.x, head_center.y - 34.0 * hs);
    let pendulum_deg = (pose.scruff_swing * 0.16).clamp(-0.17, 0.17).to_degrees();

    let drag_ts = transform
        .pre_translate(pinch.x, pinch.y)
        .pre_rotate(pendulum_deg)
        .pre_translate(-pinch.x, -pinch.y);

    let head = HeadCtx {
        center: head_center,
        yaw_rad: pose.head_yaw * YAW_PER_UNIT * 0.4,
        pitch_rad: pose.head_pitch * PITCH_PER_UNIT * 0.4,
        tilt: pose.head_tilt * 0.35,
        scale: hs,
    };

    let torso_len = lerpf(114.0, 98.0, pose.scruff_startle) * (1.0 + pose.scruff_swing_y * 0.08);
    let hip_lag_x = pose.scruff_swing * 18.0 * (1.0 - 0.35 * pose.scruff_startle);
    let rump = Vec2::new(head_center.x + hip_lag_x, head_center.y + torso_len);

    // 1. Limp drooping ringed tail with solid black tip (stays comfortably inside canvas!)
    let tail_dir = match pose.handedness {
        DeskHandedness::RightHanded => 1.0_f32,
        DeskHandedness::LeftHanded => -1.0_f32,
    };
    let t_root = Vec2::new(rump.x + tail_dir * 26.0 * bw, rump.y - 8.0);
    let t_swing_x = pose.scruff_tail_swing * 22.0;
    let tail = TailBezier {
        root: t_root,
        c1: t_root + Vec2::new(tail_dir * 16.0 + t_swing_x * 0.4, 22.0),
        c2: t_root + Vec2::new(tail_dir * 12.0 + t_swing_x * 0.8, 46.0),
        tip: t_root + Vec2::new(tail_dir * 8.0 + t_swing_x, 68.0),
        width: 11.0 * spec.proportions.tail_thickness,
    };
    draw_tail(pixmap, masks, &tail, spec, drag_ts, false);

    // 2. Dangling hind legs
    for sign in [-1.0_f32, 1.0_f32] {
        let hip = Vec2::new(rump.x + sign * 24.0 * bw, rump.y - 4.0);
        let tip = Vec2::new(hip.x + sign * 8.0 + pose.scruff_swing * 14.0, hip.y + 42.0);
        let ctrl = hip.lerp(tip, 0.5) + Vec2::new(sign * 4.0, 4.0);
        draw_limb(
            pixmap, masks, hip, ctrl, tip, 16.0, 12.5, spec, drag_ts, false, 0.74, 0.85,
        );
    }

    // 3. 3D Ears
    draw_ears(pixmap, masks, &head, spec, pose, drag_ts, false);

    // 4. Stretched front-facing long-cat torso + head silhouette
    let body = BodyCtx {
        seat: rump,
        width: bw * 0.90,
        squash: 1.08,
        lie: 0.0,
        tilt: pose.scruff_swing * 0.08,
    };
    draw_maru_silhouette(pixmap, masks, &head, &body, spec, pose, 0.0, drag_ts, false);

    // 5. Face features
    draw_head_features(pixmap, masks, &head, spec, pose, drag_ts);

    // 6. Carried 0.74x miniature desk gear (mouse tucked right beside keyboard!)
    let carry_scale = 0.74_f32;
    let carry_pivot = Vec2::new(rump.x + 2.0, (head_center.y + 112.0).min(220.0));
    let carry_rot_deg = (pose.scruff_swing * 0.12).to_degrees();
    let carry_ts = drag_ts
        .pre_translate(carry_pivot.x, carry_pivot.y)
        .pre_rotate(carry_rot_deg)
        .pre_scale(carry_scale, carry_scale)
        .pre_translate(-seat.x, -264.0);

    // Draw mouse slightly closer to keyboard so Maru's paw grips it cleanly!
    let mut carried_pose = pose.clone();
    let mouse_inward = match pose.handedness {
        DeskHandedness::RightHanded => Vec2::new(14.0, -4.0),
        DeskHandedness::LeftHanded => Vec2::new(-14.0, -4.0),
    };
    carried_pose.mouse_slide = mouse_inward;
    draw_mouse(pixmap, masks, &carried_pose, theme, carry_ts);
    draw_keyboard(
        pixmap, kb_cache, font, text_cache, pose, theme, carry_ts, false,
    );

    // 7. Front arms gripping mouse (on mouse side) + keyboard edge (on kb side), Red-Line #1!
    let sh_y = head_center.y + 42.0 * hs;
    let carried_mouse_local =
        (carried_pose.live_mouse_center() - Vec2::new(seat.x, 264.0)) * carry_scale;
    let carried_mouse_pt = carry_pivot + carried_mouse_local.rotate(carry_rot_deg.to_radians());

    let (left_grip, right_grip) = match pose.handedness {
        DeskHandedness::RightHanded => (
            carried_mouse_pt + Vec2::new(3.0, -2.0),
            carry_pivot + Vec2::new(42.0, -6.0),
        ),
        DeskHandedness::LeftHanded => (
            carry_pivot + Vec2::new(-42.0, -6.0),
            carried_mouse_pt + Vec2::new(-3.0, -2.0),
        ),
    };
    let left_sh = Vec2::new(head_center.x - 24.0 * bw, sh_y);
    let right_sh = Vec2::new(head_center.x + 24.0 * bw, sh_y);
    draw_limb(
        pixmap,
        masks,
        left_sh,
        left_sh.lerp(left_grip, 0.5) + Vec2::new(-12.0, 6.0),
        left_grip,
        18.0,
        13.5,
        spec,
        drag_ts,
        false,
        0.74,
        0.85,
    );
    draw_limb(
        pixmap,
        masks,
        right_sh,
        right_sh.lerp(right_grip, 0.5) + Vec2::new(12.0, 6.0),
        right_grip,
        18.0,
        13.5,
        spec,
        drag_ts,
        false,
        0.74,
        0.85,
    );

    // 8. Retain headphones during drag (Red-Line #2!)
    draw_music_headphones(pixmap, &head, spec, pose, drag_ts);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BakedCoatKey {
    width: u32,
    height: u32,
    handedness: DeskHandedness,
    white_outline: bool,
    flip_horizontal: bool,
    rotation_deg_10: i32,
    head_yaw_24: i32,
    head_pitch_24: i32,
    head_tilt_24: i32,
    head_offset_y_4: i32,
    body_shift_x_4: i32,
    body_tilt_24: i32,
    body_squash_24: i32,
    lie_24: i32,
    breath_2: i32,
    ear_fold_16: i32,
    ear_twitch_16: i32,
    dizzy_24: i32,
    hind_right_tucked: bool,
}

/// Tight-cropped offscreen cache for Maru's 3D ears + unified mackerel tabby coat silhouette.
/// Eliminates re-rasterizing 30+ Bezier stripes & jaw clipping masks on frames where only
/// paws, keys, eyes, mouse, tail, pills, or particles animate (`<= 2.5 ms/frame` @ 2x DPI!).
#[derive(Default)]
pub struct BakedCoatCache {
    key: Option<BakedCoatKey>,
    pixmap: Option<Pixmap>,
    offset_x: i32,
    offset_y: i32,
    local_masks: ScratchMasks,
}

impl BakedCoatCache {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.pixmap = None;
        self.offset_x = 0;
        self.offset_y = 0;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_or_blit(
        &mut self,
        pixmap: &mut Pixmap,
        head: &HeadCtx,
        body: &BodyCtx,
        spec: &CatCharacterSpec,
        pose: &CatPose,
        breath: f32,
        cat_ts: Transform,
    ) {
        let want_key = BakedCoatKey {
            width: pixmap.width(),
            height: pixmap.height(),
            handedness: pose.handedness,
            white_outline: pose.white_sticker_outline,
            flip_horizontal: pose.flip_horizontal,
            rotation_deg_10: (pose.rotation_deg * 10.0).round() as i32,
            head_yaw_24: (pose.head_yaw * 24.0).round() as i32,
            head_pitch_24: (pose.head_pitch * 24.0).round() as i32,
            head_tilt_24: (pose.head_tilt * 24.0).round() as i32,
            head_offset_y_4: (pose.head_offset_y * 4.0).round() as i32,
            body_shift_x_4: (pose.body_shift_x * 4.0).round() as i32,
            body_tilt_24: (pose.body_tilt * 24.0).round() as i32,
            body_squash_24: (pose.body_squash * 24.0).round() as i32,
            lie_24: (pose.lie_intensity * 24.0).round() as i32,
            breath_2: (breath * 2.0).round() as i32,
            ear_fold_16: (pose.ear_fold * 16.0).round() as i32,
            ear_twitch_16: (pose.ear_twitch * 16.0).round() as i32,
            dizzy_24: if pose.dizzy_intensity > 0.01 {
                (pose.dizzy_intensity * 24.0).round() as i32 * 100
                    + (pose.time * 12.0).round() as i32
            } else {
                0
            },
            hind_right_tucked: pose.hind_foot_active <= 0.15,
        };

        if self.key.as_ref() != Some(&want_key) || self.pixmap.is_none() {
            // Compute tight pixel bounding box around Maru's head (with ears) + seated torso
            let cx = body.seat.x;
            let corners = [
                Vec2::new(cx - 88.0, head.center.y - 72.0),
                Vec2::new(cx + 88.0, head.center.y - 72.0),
                Vec2::new(cx + 92.0, body.seat.y + 42.0),
                Vec2::new(cx - 92.0, body.seat.y + 42.0),
            ];
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for c in corners {
                let mut pt = Point::from_xy(c.x, c.y);
                cat_ts.map_point(&mut pt);
                min_x = min_x.min(pt.x);
                min_y = min_y.min(pt.y);
                max_x = max_x.max(pt.x);
                max_y = max_y.max(pt.y);
            }
            let cw_max = pixmap.width() as i32;
            let ch_max = pixmap.height() as i32;
            let ox = (min_x.floor() as i32 - 4).clamp(0, cw_max.saturating_sub(1));
            let oy = (min_y.floor() as i32 - 4).clamp(0, ch_max.saturating_sub(1));
            let x1 = (max_x.ceil() as i32 + 4).clamp(ox + 1, cw_max);
            let y1 = (max_y.ceil() as i32 + 4).clamp(oy + 1, ch_max);
            let crop_w = (x1 - ox) as u32;
            let crop_h = (y1 - oy) as u32;
            let local_ts = cat_ts.post_translate(-(ox as f32), -(oy as f32));

            let mut cpm = self
                .pixmap
                .take()
                .filter(|pm| pm.width() == crop_w && pm.height() == crop_h)
                .or_else(|| Pixmap::new(crop_w, crop_h));
            if let Some(ref mut pm) = cpm {
                pm.fill(tiny_skia::Color::TRANSPARENT);
                self.local_masks.ensure_size(crop_w, crop_h);
                if pose.white_sticker_outline {
                    draw_ears(pm, &mut self.local_masks, head, spec, pose, local_ts, true);
                    draw_maru_silhouette(
                        pm,
                        &mut self.local_masks,
                        head,
                        body,
                        spec,
                        pose,
                        breath,
                        local_ts,
                        true,
                    );
                }
                draw_ears(pm, &mut self.local_masks, head, spec, pose, local_ts, false);
                draw_maru_silhouette(
                    pm,
                    &mut self.local_masks,
                    head,
                    body,
                    spec,
                    pose,
                    breath,
                    local_ts,
                    false,
                );
                self.pixmap = cpm;
                self.offset_x = ox;
                self.offset_y = oy;
                self.key = Some(want_key);
            }
        }

        if let Some(cached) = self.pixmap.as_ref() {
            blit_premultiplied_at(pixmap, cached, self.offset_x, self.offset_y);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SleepingCatKey {
    width: u32,
    height: u32,
    handedness: DeskHandedness,
    white_outline: bool,
    flip_horizontal: bool,
    rotation_deg_10: i32,
    breath_10: i32,
    tail_sin_10: i32,
    lie_20: i32,
    music_20: i32,
    music_phase_10: i32,
}

/// Offscreen cache for sleeping Maru layer when RGB marquee animates (Red-Line #3).
#[derive(Default)]
pub struct SleepingCatCache {
    key: Option<SleepingCatKey>,
    pixmap: Option<Pixmap>,
}

impl SleepingCatCache {
    pub fn invalidate(&mut self) {
        self.key = None;
        self.pixmap = None;
    }
}

/// Entry point rendering Maru + desk + effects in exact seated or scruff-drag Z-order.
#[allow(clippy::too_many_arguments)]
pub fn draw_maru_scene(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    kb_cache: &mut KeyboardCache,
    coat_cache: &mut BakedCoatCache,
    sleep_cache: &mut SleepingCatCache,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    theme: &DeskTheme,
    base_transform: Transform,
) {
    masks.ensure_size(pixmap.width(), pixmap.height());

    let mut ts = base_transform;
    if pose.rotation_deg.abs() > 0.01 {
        let rad = pose.rotation_deg.to_radians();
        let fit = (1.0 - rad.sin().abs() * 0.14).max(0.5);
        ts = ts
            .pre_translate(180.0, 160.0)
            .pre_rotate(pose.rotation_deg)
            .pre_scale(fit, fit)
            .pre_translate(-180.0, -160.0);
    }
    if pose.flip_horizontal {
        ts = ts.pre_translate(360.0, 0.0).pre_scale(-1.0, 1.0);
    }

    if pose.scruff_drag > 0.005 {
        draw_scruff_drag(
            pixmap, masks, kb_cache, font, text_cache, spec, pose, theme, ts,
        );
        return;
    }

    let lie_s = smooth01(pose.lie_intensity);
    let breath = pose.breathing_offset();
    let seat_base = pose.handedness.seat_anchor();
    let seat = Vec2::new(seat_base.x + pose.body_shift_x, seat_base.y + lie_s * 10.0);

    let head_center = Vec2::new(
        seat.x + pose.body_tilt * 36.0 + pose.head_yaw * HEAD_SHIFT_PER_YAW - lie_s * 4.0,
        HEAD_REST_Y + pose.head_offset_y + pose.head_pitch * 4.8 + breath * 1.1 + lie_s * 58.0,
    );

    let head = HeadCtx {
        center: head_center,
        yaw_rad: pose.head_yaw * YAW_PER_UNIT,
        pitch_rad: pose.head_pitch * PITCH_PER_UNIT,
        tilt: pose.head_tilt,
        scale: spec.proportions.head_scale,
    };

    let body = BodyCtx {
        seat,
        width: spec.proportions.body_width,
        squash: pose.body_squash,
        lie: pose.lie_intensity,
        tilt: pose.body_tilt,
    };

    // 1. Desk peripherals (omitted while Gamepad Mode holds the floating controller!)
    if !pose.gamepad.active {
        if pose.tablet_active {
            draw_pen_tablet(pixmap, masks, pose, theme, ts);
            let holding_pen = match pose.handedness {
                DeskHandedness::RightHanded => pose.left_paw_on_mouse,
                DeskHandedness::LeftHanded => pose.right_paw_on_mouse,
            };
            if !holding_pen {
                draw_parked_stylus(pixmap, masks, pose, theme, ts);
            }
        } else {
            draw_mouse(pixmap, masks, pose, theme, ts);
        }
        let allow_kb_cache = pose.rotation_deg.abs() <= 0.01 && !pose.flip_horizontal;
        draw_keyboard(
            pixmap,
            kb_cache,
            font,
            text_cache,
            pose,
            theme,
            ts,
            allow_kb_cache,
        );
    }

    // Red-Line #3: cache sleeping cat layer while deeply asleep so sleeping frames cost <0.4ms.
    let can_cache_sleep = pose.sleepiness >= 0.90
        && pose.dizzy_intensity < 0.01
        && pose.yawn_amount < 0.01
        && pose.tail_typing < 0.01
        && !pose.left_paw_active
        && !pose.right_paw_active
        && !pose.gamepad.active
        && !pose.tablet_active;
    if can_cache_sleep {
        let want_key = SleepingCatKey {
            width: pixmap.width(),
            height: pixmap.height(),
            handedness: pose.handedness,
            white_outline: pose.white_sticker_outline,
            flip_horizontal: pose.flip_horizontal,
            rotation_deg_10: (pose.rotation_deg * 10.0).round() as i32,
            breath_10: (breath * 10.0).round() as i32,
            tail_sin_10: ((pose.tail_phase * 0.6).sin() * 10.0).round() as i32,
            lie_20: (pose.lie_intensity * 20.0).round() as i32,
            music_20: (pose.music_intensity * 20.0).round() as i32,
            music_phase_10: if pose.music_intensity > 0.01 {
                (pose.music_phase * 10.0).round() as i32
            } else {
                0
            },
        };
        if sleep_cache.key.as_ref() != Some(&want_key) || sleep_cache.pixmap.is_none() {
            let mut cached = sleep_cache
                .pixmap
                .take()
                .filter(|pm| pm.width() == pixmap.width() && pm.height() == pixmap.height())
                .or_else(|| Pixmap::new(pixmap.width(), pixmap.height()));
            if let Some(ref mut cpm) = cached {
                cpm.fill(tiny_skia::Color::TRANSPARENT);
                draw_seated_cat_body(
                    cpm, masks, coat_cache, font, text_cache, seat, &head, &body, spec, pose,
                    theme, lie_s, breath, ts,
                );
                sleep_cache.pixmap = cached;
                sleep_cache.key = Some(want_key);
            }
        }
        if let Some(cached) = sleep_cache.pixmap.as_ref() {
            blit_premultiplied_at(pixmap, cached, 0, 0);
            return;
        }
    }

    draw_seated_cat_body(
        pixmap, masks, coat_cache, font, text_cache, seat, &head, &body, spec, pose, theme, lie_s,
        breath, ts,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_seated_cat_body(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    coat_cache: &mut BakedCoatCache,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    seat: Vec2,
    head: &HeadCtx,
    body: &BodyCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    theme: &DeskTheme,
    lie_s: f32,
    breath: f32,
    ts: Transform,
) {
    // Optional dizzy slump transform around seat
    let mut cat_ts = ts;
    if pose.dizzy_intensity > 0.01 {
        let dizzy_fall = smoothstep(0.5, 1.0, pose.dizzy_intensity);
        let pre_wobble = (pose.dizzy_intensity / 0.5).min(1.0) * (1.0 - dizzy_fall);
        let fall_angle = -dizzy_fall * 1.46 + (pose.time * 9.5).sin() * 0.16 * pre_wobble;
        cat_ts = cat_ts
            .pre_translate(seat.x + dizzy_fall * 56.0, seat.y + dizzy_fall * 20.0)
            .pre_rotate(fall_angle.to_degrees())
            .pre_translate(-seat.x, -seat.y);
    }

    let tail = compute_tail_curve(seat, spec, pose, lie_s);
    let tail_in_front = pose.tail_typing > 0.05 || lie_s >= 0.45;
    let holding_gamepad = pose.gamepad.active;

    // 2. Optional Pass 1: Unified white sticker outline (ears + silhouette outline are baked in coat_cache!)
    if pose.white_sticker_outline {
        if holding_gamepad {
            draw_gamepad_tail(pixmap, seat.x, seat.y, pose, spec, cat_ts, false, true);
        } else {
            draw_tail(pixmap, masks, &tail, spec, cat_ts, true);
        }
        draw_hind_foot(pixmap, masks, seat, spec, pose, cat_ts, true);
        draw_front_paws(pixmap, masks, seat, head, spec, pose, cat_ts, true);
    }

    // 3. Back tail
    if holding_gamepad {
        draw_gamepad_tail(pixmap, seat.x, seat.y, pose, spec, cat_ts, false, false);
    } else if !tail_in_front {
        draw_tail(pixmap, masks, &tail, spec, cat_ts, false);
    }

    // 4 & 5. 3D Ears + Unified Silhouette + Maru Tabby Coat + Tucked Hind Paws (tight-cropped cache!)
    coat_cache.draw_or_blit(pixmap, head, body, spec, pose, breath, cat_ts);

    // 6. 3rd-key Hind Foot (or floating Gamepad + 3-coil helical front tail!)
    if holding_gamepad {
        draw_gamepad_controller(pixmap, seat.x, pose, theme, cat_ts);
        draw_gamepad_tail(pixmap, seat.x, seat.y, pose, spec, cat_ts, true, false);
    } else {
        draw_hind_foot(pixmap, masks, seat, spec, pose, cat_ts, false);
    }

    // 7. Front Paws & Arms (+ held stylus on top of drawing paw in Pen Tablet Mode!)
    draw_front_paws(pixmap, masks, seat, head, spec, pose, cat_ts, false);
    if !holding_gamepad && pose.tablet_active {
        let holding_pen = match pose.handedness {
            DeskHandedness::RightHanded => pose.left_paw_on_mouse,
            DeskHandedness::LeftHanded => pose.right_paw_on_mouse,
        };
        if holding_pen {
            draw_held_stylus(pixmap, masks, pose, theme, cat_ts);
        }
    }

    // 8. 2.5D Head Features (Eyes, Terracotta Nose, Whiskers, Mouth)
    draw_head_features(pixmap, masks, head, spec, pose, cat_ts);

    // 9. Music Headphones + Floating Vector Music Notes
    draw_music_headphones(pixmap, head, spec, pose, cat_ts);

    // 10. Front Tail (sleep curl or 4th-key typing) or Gamepad Button Badges
    if holding_gamepad {
        draw_gamepad_badges(pixmap, font, text_cache, seat.x, pose, cat_ts);
    } else if tail_in_front {
        draw_tail(pixmap, masks, &tail, spec, cat_ts, false);
    }
}

/// Optional per-stage microsecond breakdown for performance profiling.
#[derive(Debug, Default, Clone, Copy)]
pub struct SceneProfileUs {
    pub clear_us: f64,
    pub mouse_us: f64,
    pub kb_us: f64,
    pub tail_us: f64,
    pub ears_us: f64,
    pub silhouette_us: f64,
    pub paws_us: f64,
    pub face_us: f64,
    pub effects_us: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn profile_seated_scene(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    kb_cache: &mut KeyboardCache,
    coat_cache: &mut BakedCoatCache,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    theme: &DeskTheme,
    base_transform: Transform,
) -> SceneProfileUs {
    use std::time::Instant;
    let mut prof = SceneProfileUs::default();
    let t0 = Instant::now();
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    prof.clear_us = t0.elapsed().as_secs_f64() * 1e6;

    masks.ensure_size(pixmap.width(), pixmap.height());
    let ts = base_transform;
    let lie_s = smooth01(pose.lie_intensity);
    let breath = pose.breathing_offset();
    let seat_base = pose.handedness.seat_anchor();
    let seat = Vec2::new(seat_base.x + pose.body_shift_x, seat_base.y + lie_s * 10.0);
    let head_center = Vec2::new(
        seat.x + pose.body_tilt * 36.0 + pose.head_yaw * HEAD_SHIFT_PER_YAW - lie_s * 4.0,
        HEAD_REST_Y + pose.head_offset_y + pose.head_pitch * 4.8 + breath * 1.1 + lie_s * 58.0,
    );
    let head = HeadCtx {
        center: head_center,
        yaw_rad: pose.head_yaw * YAW_PER_UNIT,
        pitch_rad: pose.head_pitch * PITCH_PER_UNIT,
        tilt: pose.head_tilt,
        scale: spec.proportions.head_scale,
    };
    let body = BodyCtx {
        seat,
        width: spec.proportions.body_width,
        squash: pose.body_squash,
        lie: pose.lie_intensity,
        tilt: pose.body_tilt,
    };
    let tail = compute_tail_curve(seat, spec, pose, lie_s);

    let t = Instant::now();
    draw_mouse(pixmap, masks, pose, theme, ts);
    prof.mouse_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    draw_keyboard(pixmap, kb_cache, font, text_cache, pose, theme, ts, true);
    prof.kb_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    draw_tail(pixmap, masks, &tail, spec, ts, false);
    prof.tail_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    coat_cache.draw_or_blit(pixmap, &head, &body, spec, pose, breath, ts);
    prof.silhouette_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    draw_hind_foot(pixmap, masks, seat, spec, pose, ts, false);
    draw_front_paws(pixmap, masks, seat, &head, spec, pose, ts, false);
    prof.paws_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    draw_head_features(pixmap, masks, &head, spec, pose, ts);
    draw_music_headphones(pixmap, &head, spec, pose, ts);
    prof.face_us = t.elapsed().as_secs_f64() * 1e6;

    let t = Instant::now();
    crate::effects::draw_floating_pills(pixmap, font, text_cache, pose, theme, ts);
    crate::effects::draw_particles(pixmap, font, text_cache, pose, spec, ts);
    prof.effects_us = t.elapsed().as_secs_f64() * 1e6;

    prof
}
