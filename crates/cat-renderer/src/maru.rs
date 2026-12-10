//! Procedural 2.5D vector renderer tailored specifically for **Maru**
//! (chonky grey-brown mackerel tabby with forehead M, dark-rimmed chartreuse eyes,
//! dusty-pink lynx-tip ears, chest necklaces, warm sandy belly, dark smoky paws,
//! and ringed tail with solid black tip).

use crate::desk::{KeyboardCache, draw_keyboard, draw_mouse};
use crate::draw_helpers::{
    CubicSeg, GlyphTextCache, ScratchMasks, append_ellipse, append_mapped_cubic,
    blit_premultiplied_at, ellipse_path, mapped_cubic_path, polygon_path, polyline_path,
    round_stroke, solid_paint, to_color,
};
use crate::peripherals::{
    draw_gamepad_badges, draw_gamepad_controller, draw_gamepad_tail, draw_held_stylus,
    draw_parked_stylus, draw_pen_tablet,
};
use crate::pose::CatPose;
use cat_character::{CatCharacterSpec, DeskTheme, Rgba8};
use cat_rig::{
    DeskHandedness, PITCH_PER_UNIT, Vec2, YAW_PER_UNIT, body_point, eval_cubic, eval_cubic_tangent,
    jaw_side_polygon, lerpf, project_head_3d, smooth01, smoothstep, tabby_face_depth,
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
            dir * 53.0 * tl + flick.x * 0.65 - dir * curl * 0.45,
            -13.0 + wag1 + hunt_drop * 0.7 + flick.y * 0.60 - curl * 0.55,
        );
    let tip_idle = root_idle
        + Vec2::new(
            dir * 68.0 * tl + flick.x,
            -19.0 + wag2 + hunt_drop + flick.y,
        );

    // Sleep curl wrapping snugly around front of loaf
    let root_sleep = Vec2::new(seat.x + dir * 47.0 * bw, seat.y - 35.0);
    let c1_sleep = seat + Vec2::new(dir * 83.0 * bw, -4.0);
    let c2_sleep = seat + Vec2::new(dir * 45.0 * bw, 16.0);
    let tip_sleep = seat + Vec2::new(-dir * 13.0 * bw, 4.5 + (p * 0.6).sin() * 0.8);

    let mut root = root_idle.lerp(root_sleep, lie_s);
    let mut c1 = c1_idle.lerp(c1_sleep, lie_s);
    let mut c2 = c2_idle.lerp(c2_sleep, lie_s);
    let mut tip = tip_idle.lerp(tip_sleep, lie_s);
    let sweep = lie_s * (1.0 - lie_s);
    c1.y -= 100.0 * sweep;
    tip.x += dir * 60.0 * sweep;
    tip.y += 86.0 * sweep;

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

/// Finds the nearest sample on the visible seated tail for the hover animation.
pub fn tail_hover_point(point: Vec2, pose: &CatPose, spec: &CatCharacterSpec) -> Option<Vec2> {
    if pose.scruff_drag > 0.005 || pose.gamepad.active || pose.dizzy_intensity > 0.01 {
        return None;
    }
    let lie = smooth01(pose.lie_intensity);
    let seat = pose.seated_anchor();
    let tail = compute_tail_curve(seat, spec, pose, lie);
    [0.35, 0.55, 0.70, 0.85, 1.0]
        .into_iter()
        .map(|t| eval_cubic(tail.root, tail.c1, tail.c2, tail.tip, t))
        .map(|sample| (sample.distance(point), sample))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, sample)| sample)
}

/// Builds a closed capsule polygon along the tail cubic Bezier so we can clip Maru's dark rings
/// and solid jet-black tail tip seamlessly inside the tail silhouette!
fn tail_outline_path(tail: &TailBezier, from_t: f32) -> Option<Path> {
    const STEPS: usize = 24;
    let mut left_pts = Vec::with_capacity(STEPS + 1);
    let mut right_pts = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let t = lerpf(from_t, 1.0, i as f32 / STEPS as f32);
        let p = eval_cubic(tail.root, tail.c1, tail.c2, tail.tip, t);
        let tan = eval_cubic_tangent(tail.root, tail.c1, tail.c2, tail.tip, t).normalized();
        let n = Vec2::new(-tan.y, tan.x);
        // Slightly plush & softly tapered toward the rounded black tip
        let taper = 1.0 - 0.14 * t;
        let hw = tail.width * 0.5 * taper;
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
    let tip_hw = tail.width * 0.5 * 0.86;
    let tip_l = *left_pts.last().unwrap();
    let tip_r = *right_pts.last().unwrap();
    let cap = tip_tan * (tip_hw * 4.0 / 3.0);
    let c1 = tip_l + cap;
    let c2 = tip_r + cap;
    pb.cubic_to(c1.x, c1.y, c2.x, c2.y, tip_r.x, tip_r.y);

    for p in right_pts.iter().rev().skip(1) {
        pb.line_to(p.x, p.y);
    }
    // Fill closes the strip. Leave the root edge unstroked where it emerges from the coat.
    pb.finish()
}

fn draw_tail(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    tail: &TailBezier,
    spec: &CatCharacterSpec,
    transform: Transform,
    outline_only: bool,
    from_t: f32,
) {
    let Some(tail_path) = tail_outline_path(tail, from_t) else {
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

    let outer = [
        CubicSeg::new(-13.0, -10.0, -5.0, -25.0, 3.0, -30.0),
        CubicSeg::new(6.0, -32.5, 9.0, -32.0, 10.0, -28.0),
        CubicSeg::new(15.0, -16.0, 19.0, -4.0, 14.0, 10.0),
    ];
    let inner = [
        CubicSeg::new(-8.0, -9.0, -1.0, -21.0, 5.0, -25.0),
        CubicSeg::new(8.0, -26.5, 12.0, -9.0, 12.0, 4.0),
        CubicSeg::new(5.0, 2.0, -4.0, 0.0, -12.0, 2.0),
    ];

    for sign in [-1.0_f32, 1.0_f32] {
        let splay = 0.05 + pose.ear_fold * 0.63 + (1.0 - pose.body_squash) * 0.42;
        let twitch = pose.ear_twitch * 0.16;
        let angle = sign * splay + twitch;
        let hinge = 30.5 * props.ear_spacing;
        let map_ear = |x: f32, y: f32| {
            let point = Vec2::new(
                sign * x * props.ear_size * props.ear_base_width,
                y * props.ear_size * props.ear_pointiness * (1.0 - 0.18 * pose.scruff_drag),
            )
            .rotate(angle);
            project_head_3d(
                sign * hinge + point.x,
                -19.0 + point.y,
                -2.0,
                head.yaw_rad,
                head.pitch_rad,
            )
        };
        let Some(ear_path) = mapped_cubic_path((-17.0, 5.0), &outer, map_ear) else {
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

        // The crown overlaps both ear bases.
        pixmap.fill_path(
            &ear_path,
            &solid_paint(spec.palette.ear_outer),
            FillRule::Winding,
            ear_ts,
            None,
        );

        if let Some(inner_path) = mapped_cubic_path((-12.0, 2.0), &inner, map_ear) {
            let top = map_ear(5.0, -24.0);
            let base = map_ear(5.0, -4.0);
            let paint = LinearGradient::new(
                Point::from_xy(top.x, top.y),
                Point::from_xy(base.x, base.y),
                vec![
                    GradientStop::new(0.0, to_color(spec.palette.ear_inner)),
                    GradientStop::new(
                        1.0,
                        to_color(
                            spec.palette
                                .ear_inner
                                .blend(spec.palette.ear_lynx_tip, 0.45),
                        ),
                    ),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .map_or_else(
                || solid_paint(spec.palette.ear_inner),
                |shader| Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                },
            );
            pixmap.fill_path(&inner_path, &paint, FillRule::Winding, ear_ts, None);
        }

        pixmap.stroke_path(
            &ear_path,
            &solid_paint(spec.palette.outline),
            &round_stroke(1.65),
            ear_ts,
            None,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_curled_body(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    body: &BodyCtx,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    breath: f32,
    ts: Transform,
    sticker: bool,
) {
    let curl = smooth01(body.lie);
    if curl < 0.001 {
        return;
    }
    let side = match pose.handedness {
        DeskHandedness::RightHanded => 1.0,
        DeskHandedness::LeftHanded => -1.0,
    };
    // Expand from inside the seated torso. Breathing lifts the back, with
    // the underside anchored where the cat rests against the desk.
    let map = |x: f32, y: f32| {
        let rise = breath * (y / 65.0).clamp(-1.0, 0.0);
        body.seat
            + Vec2::new(
                side * x * lerpf(0.45, 1.0, curl),
                lerpf(7.0 + y * 0.48, y + rise, curl),
            )
            .rotate(body.tilt)
    };
    draw_rounded_back(pixmap, masks, spec, ts, sticker, map);
}

fn draw_rounded_back(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    spec: &CatCharacterSpec,
    ts: Transform,
    sticker: bool,
    map: impl Fn(f32, f32) -> Vec2 + Copy,
) {
    let back = [
        CubicSeg::new(-46.0, -17.0, -29.0, -62.0, 9.0, -66.0),
        CubicSeg::new(43.0, -73.0, 74.0, -50.0, 75.0, -24.0),
        CubicSeg::new(76.0, -3.0, 55.0, 5.5, 27.0, 6.0),
        CubicSeg::new(-5.0, 7.0, -32.0, 6.0, -38.0, -5.0),
    ];
    let Some(path) = mapped_cubic_path((-38.0, -5.0), &back, map) else {
        return;
    };
    if sticker {
        pixmap.stroke_path(
            &path,
            &solid_paint(Rgba8::rgb(255, 255, 255)),
            &round_stroke(3.6),
            ts,
            None,
        );
        return;
    }
    let coat = spec.palette.coat_gradient;
    let top = map(8.0, -66.0);
    let base = map(22.0, 5.0);
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(top.x, top.y),
        Point::from_xy(base.x, base.y),
        vec![
            GradientStop::new(0.0, to_color(coat[2])),
            GradientStop::new(1.0, to_color(coat[1])),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        pixmap.fill_path(
            &path,
            &Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            },
            FillRule::Winding,
            ts,
            None,
        );
    }
    if let Some(mask) = masks.fill_primary(&path, ts) {
        let mut stripes = PathBuilder::new();
        let stripe = [
            CubicSeg::new(0.0, 9.0, 5.0, 18.0, 13.5, 24.0),
            CubicSeg::new(10.0, 15.0, 8.0, 7.0, 10.0, -2.0),
        ];
        for (x, y, height) in [
            (6.0, -70.0, 0.8),
            (24.0, -69.0, 1.1),
            (42.0, -63.0, 1.0),
            (58.0, -55.0, 0.85),
        ] {
            append_mapped_cubic(&mut stripes, (0.0, -2.0), &stripe, |dx, dy| {
                map(x + dx, y + dy * height)
            });
        }
        if let Some(mark) = stripes.finish() {
            pixmap.fill_path(
                &mark,
                &solid_paint(spec.palette.stripe_dark),
                FillRule::Winding,
                ts,
                Some(mask),
            );
        }
    }
    pixmap.stroke_path(
        &path,
        &solid_paint(spec.palette.outline),
        &round_stroke(1.4),
        ts,
        None,
    );
}

fn fill_tabby_coat(
    pixmap: &mut Pixmap,
    path: &Path,
    spec: &CatCharacterSpec,
    transform: Transform,
) {
    let bounds = path.bounds();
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
        pixmap.fill_path(path, &paint, FillRule::Winding, transform, None);
    }
}

fn draw_face_markings(
    pixmap: &mut Pixmap,
    head: &HeadCtx,
    spec: &CatCharacterSpec,
    transform: Transform,
    sil_mask: Option<&tiny_skia::Mask>,
) {
    let dark_paint = solid_paint(spec.palette.stripe_dark);
    let hi_paint = solid_paint(spec.palette.fur_highlight);
    // Keep the forehead M and cheek stripes attached to the turn of the head.
    let forehead = [
        CubicSeg::new(-13.0, -28.0, -10.0, -24.0, -9.0, -17.0),
        CubicSeg::new(-6.0, -20.0, -4.0, -25.0, 0.0, -25.0),
        CubicSeg::new(4.0, -25.0, 6.0, -20.0, 9.0, -17.0),
        CubicSeg::new(10.0, -24.0, 13.0, -28.0, 18.0, -32.0),
        CubicSeg::new(14.0, -35.0, 11.0, -29.0, 8.0, -24.0),
        CubicSeg::new(5.0, -29.0, 3.0, -32.0, 0.0, -33.0),
        CubicSeg::new(-3.0, -32.0, -5.0, -29.0, -8.0, -24.0),
        CubicSeg::new(-11.0, -29.0, -14.0, -35.0, -18.0, -32.0),
    ];
    let temple = [
        CubicSeg::new(25.0, -26.0, 23.0, -25.0, 19.0, -21.0),
        CubicSeg::new(24.0, -22.0, 28.0, -25.0, 34.0, -26.0),
        CubicSeg::new(33.0, -29.0, 30.0, -29.0, 28.0, -29.0),
    ];
    let upper_cheek = [
        CubicSeg::new(43.0, -5.0, 38.0, -1.0, 32.0, 2.0),
        CubicSeg::new(39.0, 2.0, 45.0, -1.0, 52.0, -4.0),
        CubicSeg::new(52.0, -6.0, 52.0, -8.0, 51.0, -9.0),
    ];
    let lower_cheek = [
        CubicSeg::new(42.0, 8.0, 36.0, 12.5, 28.0, 13.5),
        CubicSeg::new(34.0, 16.0, 41.0, 13.0, 46.0, 12.0),
        CubicSeg::new(48.0, 11.0, 50.0, 9.0, 51.0, 7.0),
    ];
    let cheek_fur = [
        CubicSeg::new(41.0, 15.0, 35.0, 18.5, 30.0, 18.5),
        CubicSeg::new(34.0, 20.5, 42.0, 18.5, 46.0, 17.0),
        CubicSeg::new(47.0, 16.0, 48.0, 14.0, 48.0, 13.0),
    ];
    let mut stripes = PathBuilder::new();
    let mut highlights = PathBuilder::new();
    append_mapped_cubic(&mut stripes, (-18.0, -32.0), &forehead, |x, y| {
        head.face(x, y)
    });
    for sign in [-1.0, 1.0] {
        let face = |x, y| head.face(sign * x, y);
        append_mapped_cubic(&mut stripes, (28.0, -29.0), &temple, face);
        append_mapped_cubic(&mut stripes, (51.0, -9.0), &upper_cheek, face);
        append_mapped_cubic(&mut stripes, (51.0, 7.0), &lower_cheek, face);
        append_mapped_cubic(&mut highlights, (48.0, 13.0), &cheek_fur, face);
    }
    if let Some(path) = stripes.finish() {
        pixmap.fill_path(&path, &dark_paint, FillRule::Winding, transform, sil_mask);
    }
    if let Some(path) = highlights.finish() {
        pixmap.fill_path(&path, &hi_paint, FillRule::Winding, transform, sil_mask);
    }

    // The two whisker pads and the chin form one cream marking.
    let muzzle = [
        CubicSeg::new(8.0, 6.0, 18.0, 6.0, 21.0, 11.0),
        CubicSeg::new(24.0, 16.0, 18.0, 20.5, 10.0, 20.0),
        CubicSeg::new(6.0, 25.0, -6.0, 25.0, -10.0, 20.0),
        CubicSeg::new(-18.0, 20.5, -24.0, 16.0, -21.0, 11.0),
        CubicSeg::new(-18.0, 6.0, -8.0, 6.0, 0.0, 10.0),
    ];
    if let Some(path) = mapped_cubic_path((0.0, 10.0), &muzzle, |x, y| head.face(x * 0.82, y)) {
        pixmap.fill_path(
            &path,
            &solid_paint(spec.palette.muzzle_cream.with_alpha(218)),
            FillRule::Winding,
            transform,
            sil_mask,
        );
    }

    let mut dots = PathBuilder::new();
    for sign in [-1.0, 1.0] {
        for (x, y) in [(11.0, 13.0), (15.5, 12.0), (13.8, 16.0)] {
            let dot = head.face(sign * x * 0.82, y);
            append_ellipse(
                &mut dots,
                dot.x,
                dot.y,
                0.72 * head.scale,
                0.62 * head.scale,
            );
        }
    }
    if let Some(path) = dots.finish() {
        pixmap.fill_path(
            &path,
            &solid_paint(spec.palette.whisker_dots),
            FillRule::Winding,
            transform,
            sil_mask,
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
    let lie = smooth01(body.lie);
    let cheek_shift = pose.head_yaw * 3.0;
    let crown_drop = pose.head_pitch * 2.0;

    let cheek_half_w = 44.0 * props.cheek_fullness;
    let crown_ctrl_w = 27.0;
    let crown_base_y = -29.0;
    let cheek_y = 8.0;
    let cheek_ctrl_top_y = -12.0;
    let hip_half_w = 49.0 + 10.0 * lie;
    let waist_ctrl_w = 51.5;
    let waist_ctrl_y = -48.0;
    let bot_outer_w = lerpf(47.0, hip_half_w, lie);
    let bot_inner_w = 36.0;
    let bot_half_w = 24.0;

    let left_cheek_x = -cheek_half_w + cheek_shift * 0.4;
    let right_cheek_x = cheek_half_w + cheek_shift * 0.4;

    let crown = head.local(cheek_shift * 0.2, crown_base_y + crown_drop);
    let r_cheek = head.local(right_cheek_x, cheek_y);
    // The chest tucks beneath the face until only the rounded jaw is visible.
    let chin = |x, y, chin_x, chin_y| body.pt(x, y).lerp(head.local(chin_x, chin_y), lie);
    let jaw_y = lerpf(27.0, 23.0, lie);
    let jaw_width = lerpf(1.025, 0.70, lie);
    let r_jaw = head.local(right_cheek_x * jaw_width, jaw_y);
    let r_hip = chin(hip_half_w, -14.0, 22.0, 28.0);
    let r_bot = chin(bot_half_w, 12.0, 6.0, 31.0);
    let l_bot = chin(-bot_half_w, 12.0, -6.0, 31.0);
    let l_hip = chin(-hip_half_w, -14.0, -22.0, 28.0);
    let l_jaw = head.local(left_cheek_x * jaw_width, jaw_y);
    let l_cheek = head.local(left_cheek_x, cheek_y);

    let neck_inset = 2.0 / props.neck_width;
    let neck_waist_w = waist_ctrl_w * (1.0 + (props.neck_width - 1.0) * 0.32);

    let mut pb = PathBuilder::new();
    pb.move_to(crown.x, crown.y);
    let c1 = head.local(crown_ctrl_w + cheek_shift * 0.3, crown_base_y + crown_drop);
    let c2 = head.local(right_cheek_x + 1.5, cheek_ctrl_top_y);
    pb.cubic_to(c1.x, c1.y, c2.x, c2.y, r_cheek.x, r_cheek.y);

    let cheek_round = head.local(right_cheek_x, 17.0);
    let cheek_slope = lerpf(1.01, 0.88, lie);
    let jaw_round = head.local(right_cheek_x * cheek_slope, 22.0);
    pb.cubic_to(
        cheek_round.x,
        cheek_round.y,
        jaw_round.x,
        jaw_round.y,
        r_jaw.x,
        r_jaw.y,
    );

    let jaw_ctrl_y = lerpf(34.0, 24.5, lie);
    let shoulder_ctrl_y = lerpf(waist_ctrl_y + breath * 0.5, -28.0, lie);
    let shoulder_ctrl_x = lerpf(neck_waist_w, hip_half_w, lie);
    let neck_x = |x: f32| x * jaw_width + x.signum() * lerpf(0.9, -neck_inset, lie);
    let c3 = head.local(neck_x(right_cheek_x), jaw_ctrl_y);
    let c4 = chin(shoulder_ctrl_x, shoulder_ctrl_y, 27.0, 26.0);
    pb.cubic_to(c3.x, c3.y, c4.x, c4.y, r_hip.x, r_hip.y);

    let c5 = chin(bot_outer_w, 5.0, 17.0, 30.0);
    let c6 = chin(bot_inner_w, 12.0, 11.0, 31.0);
    pb.cubic_to(c5.x, c5.y, c6.x, c6.y, r_bot.x, r_bot.y);

    pb.line_to(l_bot.x, l_bot.y);

    let c7 = chin(-bot_inner_w, 12.0, -11.0, 31.0);
    let c8 = chin(-bot_outer_w, 5.0, -17.0, 30.0);
    pb.cubic_to(c7.x, c7.y, c8.x, c8.y, l_hip.x, l_hip.y);

    let c9 = chin(-shoulder_ctrl_x, shoulder_ctrl_y, -27.0, 26.0);
    let c10 = head.local(neck_x(left_cheek_x), jaw_ctrl_y);
    pb.cubic_to(c9.x, c9.y, c10.x, c10.y, l_jaw.x, l_jaw.y);

    let jaw_round = head.local(left_cheek_x * cheek_slope, 22.0);
    let cheek_round = head.local(left_cheek_x, 17.0);
    pb.cubic_to(
        jaw_round.x,
        jaw_round.y,
        cheek_round.x,
        cheek_round.y,
        l_cheek.x,
        l_cheek.y,
    );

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

    fill_tabby_coat(pixmap, &sil_path, spec, transform);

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

    let belly = [
        CubicSeg::new(16.0, -54.0, 27.0, -39.0, 28.0, -18.0),
        CubicSeg::new(29.0, 0.0, 18.0, 12.0, 1.0, 12.0),
        CubicSeg::new(-16.0, 12.0, -29.0, 3.0, -28.0, -16.0),
        CubicSeg::new(-27.0, -36.0, -15.0, -53.0, 0.0, -52.0),
    ];
    let belly_top = body.pt(0.0, -52.0);
    let belly_bottom = body.pt(0.0, 12.0);
    let belly_alpha = |alpha| (alpha * (1.0 - 0.78 * lie_s)) as u8;
    if let Some(path) = mapped_cubic_path((0.0, -52.0), &belly, |x, y| body.pt(x, y))
        && let Some(shader) = LinearGradient::new(
            Point::from_xy(belly_top.x, belly_top.y),
            Point::from_xy(belly_bottom.x, belly_bottom.y),
            vec![
                GradientStop::new(
                    0.0,
                    to_color(spec.palette.belly_outer.with_alpha(belly_alpha(50.0))),
                ),
                GradientStop::new(
                    0.70,
                    to_color(spec.palette.belly_core.with_alpha(belly_alpha(195.0))),
                ),
                GradientStop::new(
                    1.0,
                    to_color(spec.palette.belly_outer.with_alpha(belly_alpha(190.0))),
                ),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
    {
        pixmap.fill_path(
            &path,
            &Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            },
            FillRule::Winding,
            transform,
            body_mask,
        );
    }

    // 5. Maru's signature curved dark charcoal "chest necklace" bands right under the chin!
    for &(y_mid, y_edge, half_x, w_stroke, alpha) in &[
        (36.0_f32, 30.0_f32, 22.0_f32, 2.2_f32, 105u8),
        (46.0_f32, 43.0_f32, 16.0_f32, 1.6_f32, 68u8),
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

    draw_face_markings(pixmap, head, spec, transform, sil_mask);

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

/// Draws the same shoulder fade, tabby rings and dark paw in every pose.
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
    alpha: f32,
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
    let width_at = |t: f32| lerpf(start_w, end_w, t) - 14.0 * t * (1.0 - t);
    let tint = |color: Rgba8| color.with_alpha((color.a as f32 * alpha).round() as u8);

    let mut left_pts = [Vec2::ZERO; STEPS + 1];
    let mut right_pts = [Vec2::ZERO; STEPS + 1];
    for i in 0..=STEPS {
        let t = (i as f32) / (STEPS as f32);
        let p = eval_q(t);
        let tan = eval_dt(t);
        let n = Vec2::new(-tan.y, tan.x);
        let hw = width_at(t) * 0.5;
        left_pts[i] = p + n * hw;
        right_pts[i] = p - n * hw;
    }

    let mut pb = PathBuilder::new();
    let tan0 = eval_dt(0.0);
    let sh_apex = start - tan0 * (start_w * 0.45);
    pb.move_to(left_pts[0].x, left_pts[0].y);
    for p in &left_pts[1..] {
        pb.line_to(p.x, p.y);
    }
    let tan1 = eval_dt(1.0);
    let paw_depth = end_w * 0.39;
    let cap = tan1 * (paw_depth * 4.0 / 3.0);
    let lc = *left_pts.last().unwrap() + cap;
    let r_end = *right_pts.last().unwrap();
    let rc = r_end + cap;
    pb.cubic_to(lc.x, lc.y, rc.x, rc.y, r_end.x, r_end.y);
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
            &solid_paint(tint(Rgba8::rgb(255, 255, 255))),
            &round_stroke(3.6),
            transform,
            None,
        );
        return;
    }

    let Some(mask) = masks.fill_primary(&limb_path, transform) else {
        return;
    };
    let bounds = limb_path.bounds();

    // 1. Shoulder fade 0.04 -> 0.32 into Maru's grey-brown leg base
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(start.x, start.y),
        Point::from_xy(end.x, end.y),
        vec![
            GradientStop::new(0.00, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.04, to_color(spec.palette.leg_base.with_alpha(0))),
            GradientStop::new(0.32, to_color(tint(spec.palette.leg_base))),
            GradientStop::new(1.00, to_color(tint(spec.palette.leg_base))),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_rect(bounds, &paint, transform, Some(mask));
    }

    // 2. Three wavy charcoal mackerel bracelet rings along Maru's arm (batched dark rings)
    let map_arm = |side: f32, t: f32| -> Vec2 {
        let tc = t.clamp(0.0, 1.0);
        let p = eval_q(tc);
        let tan = eval_dt(tc);
        let n = Vec2::new(-tan.y, tan.x);
        let w = width_at(tc);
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
            &solid_paint(tint(spec.palette.stripe_soft)),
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
            &solid_paint(tint(spec.palette.stripe_dark)),
            FillRule::Winding,
            transform,
            Some(mask),
        );
    }

    // 3. Smooth smoky-charcoal paw fade from wrist to paw.
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(start.x, start.y),
        Point::from_xy(end.x, end.y),
        vec![
            GradientStop::new(0.0, to_color(spec.palette.paw_dark.with_alpha(0))),
            GradientStop::new(0.70, to_color(spec.palette.paw_dark.with_alpha(0))),
            GradientStop::new(0.86, to_color(tint(spec.palette.paw_dark))),
            GradientStop::new(1.0, to_color(tint(spec.palette.paw_dark))),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        pixmap.fill_rect(bounds, &paint, transform, Some(mask));
    }

    // 4. Fade the contour in below the shoulder.
    let mut edge_pb = PathBuilder::new();
    edge_pb.move_to(left_pts[2].x, left_pts[2].y);
    for p in &left_pts[3..] {
        edge_pb.line_to(p.x, p.y);
    }
    edge_pb.cubic_to(lc.x, lc.y, rc.x, rc.y, r_end.x, r_end.y);
    for p in right_pts[2..right_pts.len() - 1].iter().rev() {
        edge_pb.line_to(p.x, p.y);
    }
    if let Some(edge_path) = edge_pb.finish()
        && let Some(shader) = LinearGradient::new(
            Point::from_xy(start.x, start.y),
            Point::from_xy(end.x, end.y),
            vec![
                GradientStop::new(0.25, to_color(spec.palette.outline.with_alpha(0))),
                GradientStop::new(0.88, to_color(tint(spec.palette.outline))),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
    {
        pixmap.stroke_path(
            &edge_path,
            &Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            },
            &round_stroke(1.35),
            transform,
            None,
        );
    }
    let n1 = Vec2::new(-tan1.y, tan1.x);
    let mut toes_pb = PathBuilder::new();
    for side in [-0.18_f32, 0.18_f32] {
        let p0 = end + n1 * (side * end_w) + tan1 * 1.1;
        let p1 = end + n1 * (side * end_w * 0.84) + tan1 * (paw_depth * 0.82);
        toes_pb.move_to(p0.x, p0.y);
        toes_pb.line_to(p1.x, p1.y);
    }
    if let Some(toes) = toes_pb.finish() {
        pixmap.stroke_path(
            &toes,
            &solid_paint(tint(spec.palette.crease)),
            &round_stroke(1.0),
            transform,
            None,
        );
    }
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
    let lie = smooth01(pose.lie_intensity);
    let width = spec.proportions.body_width;
    let shoulder_x = 20.0 * width * spec.proportions.arm_spacing;
    let shoulder_y = (seat.y - 44.0).max(head.center.y + 39.0 * head.scale);

    for (side, active, on_pointer, target, tuck) in [
        (
            -1.0,
            pose.left_paw_active,
            pose.left_paw_on_mouse,
            pose.left_paw,
            pose.left_paw_tuck,
        ),
        (
            1.0,
            pose.right_paw_active,
            pose.right_paw_on_mouse,
            pose.right_paw,
            pose.right_paw_tuck,
        ),
    ] {
        let shoulder = seat + Vec2::new(side * shoulder_x, shoulder_y - seat.y);
        if active || on_pointer {
            let end = target
                + Vec2::new(
                    0.0,
                    if on_pointer {
                        pose.scroll_paw_offset
                    } else {
                        0.0
                    },
                );
            let elbow = shoulder.lerp(end, 0.48) + Vec2::new(side * 10.0, -8.0);
            draw_limb(
                pixmap,
                masks,
                shoulder,
                elbow,
                end,
                18.5,
                15.0,
                spec,
                transform,
                outline_only,
                1.0,
            );
        } else {
            let fold = if spec.cozy_tuck_paw {
                smooth01(tuck) * (1.0 - smoothstep(0.10, 0.30, lie))
            } else {
                0.0
            };
            let rest_shoulder = Vec2::new(seat.x + side * 17.5 * width, shoulder_y - 12.0);
            let rest = seat + Vec2::new(side * 16.0 * width, 9.0);
            let tucked = shoulder + Vec2::new(-side * 9.0, 20.0);
            let pillow = Vec2::new(head.center.x + side * 10.0, seat.y + 1.5);
            let end = rest.lerp(tucked, fold).lerp(pillow, lie);
            let start = rest_shoulder
                .lerp(shoulder, fold)
                .lerp(pillow + Vec2::new(side * 6.0, -10.0), lie);
            let elbow = start.lerp(end, 0.48) + Vec2::new(side * lerpf(1.0, 12.0, fold), 0.0);
            draw_limb(
                pixmap,
                masks,
                start,
                elbow,
                end,
                16.5,
                lerpf(16.5, 16.0, fold),
                spec,
                transform,
                outline_only,
                1.0,
            );
        }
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
        1.0,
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
    let proj = project_head_3d(sign * 17.4, -4.8, 27.5, head.yaw_rad, head.pitch_rad);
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
        let lift = if pose.password_focused { 4.0 } else { -7.0 };
        pb.move_to(-11.2, 2.0);
        pb.quad_to(sign * 1.2, lift, 11.2, 2.0);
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

    // Priority 3: Open 2.5D eye (sleek slightly-squinted almond + vertical slit at rest,
    // widening dramatically into huge glossy round boba eyes during Hunting / Scruff Drag!)
    let hunt = pose.hunt_intensity.max(pose.scruff_drag).clamp(0.0, 1.0);
    let closure = pose
        .effective_eye_closure()
        .max(pose.scruff_startle * 0.44)
        .clamp(0.0, 1.0);
    let drowsy = smoothstep(0.28, 0.80, pose.sleepiness.max(pose.lie_intensity));
    // Subtle upward feline outer-corner slant at rest, relaxing toward round in hunting/drowsy
    let cant_deg = (-sign * 0.11 * (1.0 - hunt * 0.72) * (1.0 - drowsy)).to_degrees();
    let open_ts = eye_ts.pre_rotate(cant_deg);
    let rx = lerpf(13.8 + 1.2 * hunt, 10.6, drowsy);
    let ry = lerpf(8.8, 13.8, hunt);
    let lid_y = lerpf(2.5, 5.4, drowsy);
    let corner = lerpf(0.6, lerpf(1.6, 0.5, drowsy), closure);
    if closure >= 0.995 {
        let mut pb = PathBuilder::new();
        pb.move_to(-rx, corner);
        pb.cubic_to(-rx * 0.67, lid_y, rx * 0.67, lid_y, rx, corner);
        if let Some(arc) = pb.finish() {
            pixmap.stroke_path(
                &arc,
                &solid_paint(spec.eyes.closed_lid),
                &round_stroke(lerpf(1.7, 2.25, drowsy)),
                open_ts,
                None,
            );
        }
        return;
    }

    let closed_mid = lerpf(corner, lid_y, 0.75);
    // Slightly lowered relaxed upper eyelid at rest for Maru's signature chill squint
    let rest_upper_relax = (1.0 - hunt) * 1.15;
    let top = lerpf(-ry + rest_upper_relax, closed_mid, closure);
    let bottom = lerpf(ry, closed_mid, closure);
    let edge_x = rx * lerpf(lerpf(0.86, 0.98, hunt), 0.68, closure);
    let upper_edge = lerpf(corner, top, lerpf(0.42, 0.60, hunt));
    let lower_edge = lerpf(corner, bottom, lerpf(0.50, 0.60, hunt));
    let mut eye = PathBuilder::new();
    eye.move_to(-rx, corner);
    eye.cubic_to(-edge_x, upper_edge, -rx * 0.52, top, 0.0, top);
    eye.cubic_to(rx * 0.52, top, edge_x, upper_edge, rx, corner);
    eye.cubic_to(edge_x, lower_edge, rx * 0.52, bottom, 0.0, bottom);
    eye.cubic_to(-rx * 0.52, bottom, -edge_x, lower_edge, -rx, corner);
    eye.close();
    let Some(eye_shape) = eye.finish() else {
        return;
    };

    let eye_bounds = Some(eye_shape.bounds());
    if masks.fill_primary(&eye_shape, open_ts).is_none() {
        return;
    }

    let angry = pose.anger_intensity > 0.08;
    if angry {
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
        let iris_mask = if angry { clip_mask } else { None };
        pixmap.fill_path(&eye_shape, &paint, FillRule::Winding, open_ts, iris_mask);
    }

    // 2. Crisp feline vertical slit pupil at rest -> dilates into large glossy boba eye during hunting!
    let px = pose.eye_gaze.x * (4.4 - 1.5 * hunt);
    let py = pose.eye_gaze.y * (2.6 - 0.6 * hunt);
    let normal_w = 5.2 * pose.pupil_scale.min(1.20);
    let normal_h = 11.4 * pose.pupil_scale.min(1.14);
    let hunt_diam = 21.8_f32;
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

    // 3. Catchlights (subtle glint at rest, bright twin anime/boba sparkle in hunting!)
    let glint_alpha = lerpf(175.0, 245.0, hunt) as u8;
    let glint_r = lerpf(1.45, 2.85, hunt);
    let glint_x = px - lerpf(1.8, pupil_w * 0.22, hunt);
    let glint_y = py - lerpf(2.2, pupil_h * 0.24, hunt);
    if let Some(glint) = ellipse_path(glint_x, glint_y, glint_r, glint_r) {
        pixmap.fill_path(
            &glint,
            &solid_paint(Rgba8::rgba(255, 255, 255, glint_alpha)),
            FillRule::Winding,
            open_ts,
            clip_mask,
        );
    }
    if hunt > 0.22 {
        let h2 = ((hunt - 0.22) / 0.78).clamp(0.0, 1.0);
        let glint2_r = 0.75 + 0.85 * h2;
        if let Some(glint2) =
            ellipse_path(px + pupil_w * 0.19, py + pupil_h * 0.20, glint2_r, glint2_r)
        {
            pixmap.fill_path(
                &glint2,
                &solid_paint(Rgba8::rgba(255, 255, 255, (205.0 * h2) as u8)),
                FillRule::Winding,
                open_ts,
                clip_mask,
            );
        }
    }

    // 4. Maru's iconic dark charcoal eyeliner rim + slightly bolder relaxed upper lash line!
    let rim_mask = if angry { clip_mask } else { None };
    pixmap.stroke_path(
        &eye_shape,
        &solid_paint(spec.eyes.eyeliner_rim),
        &round_stroke(lerpf(1.65, 2.2, drowsy * closure)),
        open_ts,
        rim_mask,
    );
    let mut upper_lid = PathBuilder::new();
    upper_lid.move_to(-rx * 0.96, corner);
    upper_lid.cubic_to(-edge_x, upper_edge, -rx * 0.52, top, 0.0, top);
    upper_lid.cubic_to(rx * 0.52, top, edge_x, upper_edge, rx * 0.96, corner);
    if let Some(lid_path) = upper_lid.finish() {
        pixmap.stroke_path(
            &lid_path,
            &solid_paint(spec.eyes.eyeliner_rim),
            &round_stroke(lerpf(2.25, 1.85, hunt)),
            open_ts,
            rim_mask,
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

    // 4. Three curved whiskers fan out past each cheek.
    let mut whiskers = PathBuilder::new();
    for sign in [-1.0_f32, 1.0_f32] {
        for (root_x, root_y, tip_x, tip_y) in [
            (22.0, 10.5, 44.0, 6.8),
            (23.0, 13.5, 46.0, 13.8),
            (21.5, 16.0, 42.0, 21.0),
        ] {
            let lift = pose.pet_head_intensity * 2.8 + pose.hunt_intensity * 1.5
                - 3.5 * pose.lie_intensity;
            let p0 = head.face(sign * root_x, root_y);
            let p1 = head.face(sign * 36.0, lerpf(root_y, tip_y, 0.55) - 2.6 - lift);
            let p2 = head.face(sign * tip_x, tip_y - lift);
            whiskers.move_to(p0.x, p0.y);
            whiskers.quad_to(p1.x, p1.y, p2.x, p2.y);
        }
    }
    if let Some(path) = whiskers.finish() {
        let color = spec.palette.whiskers.blend(spec.palette.outline, 0.25);
        pixmap.stroke_path(
            &path,
            &solid_paint(color),
            &round_stroke(1.3),
            transform,
            None,
        );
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

/// The head faces the viewer while the suspended rump peeks out to one side.
fn draw_scruff_drag(
    pixmap: &mut Pixmap,
    masks: &mut ScratchMasks,
    spec: &CatCharacterSpec,
    pose: &CatPose,
    transform: Transform,
) {
    let side = match pose.handedness {
        DeskHandedness::RightHanded => 1.0,
        DeskHandedness::LeftHanded => -1.0,
    };
    let lift = smooth01(pose.scruff_drag);
    let seat = pose.handedness.seat_anchor();
    let head = HeadCtx {
        center: pose
            .seated_head_center()
            .lerp(seat + Vec2::new(-side * 17.0, -96.0), lift),
        yaw_rad: pose.head_yaw * YAW_PER_UNIT * 0.4,
        pitch_rad: pose.head_pitch * PITCH_PER_UNIT * 0.4,
        tilt: pose.head_tilt * 0.35,
        scale: spec.proportions.head_scale * lerpf(1.0, 1.35, lift),
    };
    let hinge = head.local(0.0, -32.0);
    let swing = pose.scruff_swing.clamp(-1.2, 1.2);
    let vertical = pose.scruff_swing_y.clamp(-1.0, 1.0);
    let ts = transform
        .pre_translate(hinge.x, hinge.y)
        .pre_rotate((swing * 0.16 * lift).to_degrees())
        .pre_translate(-hinge.x, -hinge.y);

    let rump = seat
        + Vec2::new(
            (5.0 * side - 6.0 * swing) * lift,
            (-57.0 + vertical * 5.0) * lift,
        );
    let back = |x: f32, y: f32| {
        let arch = 20.0 * lift * smooth01((-y - 20.0) / 45.0);
        rump + Vec2::new(
            side * x * spec.proportions.body_width * lerpf(0.64, 0.86, lift),
            y * lerpf(1.30, 1.12, lift) - arch,
        )
    };
    let root = back(60.0, -33.0);
    let phase = pose.tail_phase * 2.0;
    // The tip follows the base with a delay, and keeps swishing when the hand is still.
    let mid_sway = side * 7.0 * phase.sin() - pose.scruff_tail_swing * 13.0;
    let tip_sway = side * 14.0 * (phase - 0.8).sin() - pose.scruff_tail_swing * 27.0;
    let seated_tail = compute_tail_curve(
        pose.seated_anchor(),
        spec,
        pose,
        smooth01(pose.lie_intensity),
    );
    let tip = root
        + Vec2::new(
            side * 13.0 + tip_sway,
            (73.0 - tip_sway.abs() * 0.15) * spec.proportions.tail_length,
        );
    let tail = TailBezier {
        root: seated_tail.root.lerp(root, lift),
        c1: seated_tail
            .c1
            .lerp(root + Vec2::new(side * 17.0, 15.0), lift),
        c2: seated_tail
            .c2
            .lerp(root + Vec2::new(side * 19.0 + mid_sway, 47.0), lift),
        tip: seated_tail.tip.lerp(tip, lift),
        width: lerpf(
            seated_tail.width,
            13.0 * spec.proportions.tail_thickness,
            lift,
        ),
    };
    draw_tail(pixmap, masks, &tail, spec, ts, false, 0.0);

    // Far and near hind paws hang at staggered depths below the belly.
    for (hip_x, length, offset) in [(21.0, 37.0, 1.6), (55.0, 43.0, 0.0)] {
        let hip = back(hip_x, -18.0);
        let angle = (pose.tail_phase * 3.0 + offset).sin() * 0.12 - swing * 0.30;
        let tip = hip + Vec2::new(0.0, lerpf(27.0, length + vertical * 5.0, lift)).rotate(-angle);
        let knee = hip.lerp(tip, 0.52) + Vec2::new(side * 4.0, 2.0);
        draw_limb(
            pixmap, masks, hip, knee, tip, 21.0, 17.0, spec, ts, false, 1.0,
        );
    }
    draw_rounded_back(pixmap, masks, spec, ts, false, back);

    // Use the same spring-driven wrists as the physics rig, independently of desk layout.
    for (paw_side, tip) in [(-1.0, pose.left_paw), (1.0, pose.right_paw)] {
        let shoulder = head.local(paw_side * 19.0, 12.0);
        let elbow = shoulder.lerp(tip, 0.53) + Vec2::new(paw_side * 3.0 + swing * 3.0, 3.0);
        draw_limb(
            pixmap, masks, shoulder, elbow, tip, 28.0, 23.0, spec, ts, false, 1.0,
        );
    }

    draw_ears(pixmap, &head, spec, pose, ts, false);
    let cheeks = [
        CubicSeg::new(23.0, -31.0, 41.0, -20.0, 45.0, -3.0),
        CubicSeg::new(52.0, 21.0, 33.0, 29.0, 0.0, 29.0),
        CubicSeg::new(-33.0, 29.0, -52.0, 21.0, -45.0, -3.0),
        CubicSeg::new(-41.0, -20.0, -23.0, -31.0, 0.0, -31.0),
    ];
    if let Some(face) = mapped_cubic_path((0.0, -31.0), &cheeks, |x, y| head.local(x, y)) {
        fill_tabby_coat(pixmap, &face, spec, ts);
        let mask = masks.fill_primary(&face, ts);
        draw_face_markings(pixmap, &head, spec, ts, mask);
        pixmap.stroke_path(
            &face,
            &solid_paint(spec.palette.outline),
            &round_stroke(1.8),
            ts,
            None,
        );
    }
    draw_head_features(pixmap, masks, &head, spec, pose, ts);
    draw_music_headphones(pixmap, &head, spec, pose, ts);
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
    head_center_y_4: i32,
    body_shift_x_4: i32,
    body_tilt_24: i32,
    body_squash_128: i32,
    lie_512: i32,
    breath: i32,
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
            head_center_y_4: (head.center.y * 4.0).round() as i32,
            body_shift_x_4: (pose.body_shift_x * 4.0).round() as i32,
            body_tilt_24: (pose.body_tilt * 24.0).round() as i32,
            body_squash_128: (pose.body_squash * 128.0).round() as i32,
            lie_512: (pose.lie_intensity * 512.0).round() as i32,
            breath: (breath * if pose.lie_intensity > 0.01 { 12.0 } else { 2.0 }).round() as i32,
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
            let left = (cx - 92.0).min(head.center.x - 70.0);
            let right = (cx + 92.0).max(head.center.x + 70.0);
            let corners = [
                Vec2::new(left, head.center.y - 72.0),
                Vec2::new(right, head.center.y - 72.0),
                Vec2::new(right, body.seat.y + 42.0),
                Vec2::new(left, body.seat.y + 42.0),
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
                    draw_curled_body(
                        pm,
                        &mut self.local_masks,
                        body,
                        spec,
                        pose,
                        breath,
                        local_ts,
                        true,
                    );
                    draw_ears(pm, head, spec, pose, local_ts, true);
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
                draw_curled_body(
                    pm,
                    &mut self.local_masks,
                    body,
                    spec,
                    pose,
                    breath,
                    local_ts,
                    false,
                );
                draw_ears(pm, head, spec, pose, local_ts, false);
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
        draw_scruff_drag(pixmap, masks, spec, pose, ts);
        return;
    }

    let lie_s = smooth01(pose.lie_intensity);
    let breath = pose.breathing_offset();
    let seat = pose.seated_anchor();

    let head_center = pose.seated_head_center();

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
    let can_cache_sleep = pose.sleepiness >= 0.98
        && pose.lie_intensity >= 0.998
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
    let typing_tail = pose.tail_typing > 0.05;
    let holding_gamepad = pose.gamepad.active;

    // 2. Optional Pass 1: Unified white sticker outline (ears + silhouette outline are baked in coat_cache!)
    if pose.white_sticker_outline {
        if holding_gamepad {
            draw_gamepad_tail(pixmap, seat.x, seat.y, pose, spec, cat_ts, false, true);
        } else {
            draw_tail(pixmap, masks, &tail, spec, cat_ts, true, 0.0);
        }
        draw_hind_foot(pixmap, masks, seat, spec, pose, cat_ts, true);
        draw_front_paws(pixmap, masks, seat, head, spec, pose, cat_ts, true);
    }

    // 3. Back tail
    if holding_gamepad {
        draw_gamepad_tail(pixmap, seat.x, seat.y, pose, spec, cat_ts, false, false);
    } else if !typing_tail {
        draw_tail(pixmap, masks, &tail, spec, cat_ts, false, 0.0);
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
    } else if typing_tail || lie_s > 0.09 {
        // The tip passes the outer flank first. Reveal progressively more of the
        // same striped curve as it wraps forward around the resting paws.
        let from_t = if typing_tail {
            0.0
        } else {
            lerpf(1.0, 0.32, smoothstep(0.09, 0.78, lie_s))
        };
        draw_tail(pixmap, masks, &tail, spec, cat_ts, false, from_t);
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
    let seat = pose.seated_anchor();
    let head_center = pose.seated_head_center();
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
    draw_tail(pixmap, masks, &tail, spec, ts, false, 0.0);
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
