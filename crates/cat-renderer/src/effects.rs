use crate::draw_helpers::{
    GlyphTextCache, draw_text_centered, ellipse_path, round_stroke, rounded_rect_path, solid_paint,
};
use crate::pose::{CatPose, ParticleKind};
use cat_character::{CatCharacterSpec, DeskTheme, Rgba8};
use cat_rig::Vec2;
use fontdue::Font;
use tiny_skia::{FillRule, PathBuilder, Pixmap, Transform};

/// Draws floating keycap & mouse pills (`E`, `space`, `Left`, `Right`, etc.).
pub fn draw_floating_pills(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    pose: &CatPose,
    theme: &DeskTheme,
    transform: Transform,
) {
    for pill in &pose.floating_pills {
        if pill.alpha <= 0.01 {
            continue;
        }
        let char_count = pill.label.chars().count();
        let w = match char_count {
            0..=1 => 23.0,
            2 => 27.0,
            3 => 32.0,
            4 => 38.0,
            5 => 45.0,
            _ => 52.0,
        };
        let h = 21.0_f32;
        let a = (pill.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;

        let pill_ts = transform
            .pre_translate(pill.pos.x, pill.pos.y)
            .pre_rotate(pill.rotation.to_degrees())
            .pre_scale(pill.scale, pill.scale);

        // 3D bottom lip (+2.5px dark base)
        if let Some(base) = rounded_rect_path(-w * 0.5, -h * 0.5 + 2.5, w, h, 5.5) {
            pixmap.fill_path(
                &base,
                &solid_paint(Rgba8::rgba(0x26, 0x26, 0x2B, a)),
                FillRule::Winding,
                pill_ts,
                None,
            );
        }

        // Main keycap pill face
        let face_col = if pill.highlighted {
            theme
                .mouse_click_glow
                .blend(Rgba8::rgb(255, 250, 232), 0.35)
                .with_alpha(a)
        } else {
            Rgba8::rgba(0xF9, 0xF8, 0xF3, a)
        };
        if let Some(face) = rounded_rect_path(-w * 0.5, -h * 0.5, w, h, 5.5) {
            pixmap.fill_path(
                &face,
                &solid_paint(face_col),
                FillRule::Winding,
                pill_ts,
                None,
            );
            pixmap.stroke_path(
                &face,
                &solid_paint(Rgba8::rgba(0x29, 0x29, 0x2E, a)),
                &round_stroke(1.45),
                pill_ts,
                None,
            );
        }

        let font_px = if char_count <= 2 { 10.5 } else { 9.0 };
        draw_text_centered(
            pixmap,
            font,
            text_cache,
            &pill.label,
            Vec2::new(0.0, 0.2),
            font_px,
            Rgba8::rgba(0x23, 0x24, 0x29, a),
            0.0,
            pill_ts,
        );
    }
}

/// Draws floating hearts (💛), 4-point shimmer sparkles, sleep `z`s, and dizzy stars.
pub fn draw_particles(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
    pose: &CatPose,
    spec: &CatCharacterSpec,
    transform: Transform,
) {
    for p in &pose.particles {
        let prog = p.progress.clamp(0.0, 1.0);
        let alpha_f = (prog * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        let a = (alpha_f * 230.0).round() as u8;
        if a < 4 {
            continue;
        }
        match p.kind {
            ParticleKind::Heart => {
                draw_heart(
                    pixmap,
                    p.pos,
                    6.8 + 2.2 * alpha_f,
                    spec.palette.heart_color.with_alpha(a),
                    transform,
                );
            }
            ParticleKind::Sparkle => {
                let r = 3.5 + 1.8 * prog;
                let col = spec.eyes.iris_bottom.with_alpha(a);
                let mut pb = PathBuilder::new();
                pb.move_to(p.pos.x, p.pos.y - r);
                pb.quad_to(p.pos.x + r * 0.18, p.pos.y - r * 0.18, p.pos.x + r, p.pos.y);
                pb.quad_to(p.pos.x + r * 0.18, p.pos.y + r * 0.18, p.pos.x, p.pos.y + r);
                pb.quad_to(p.pos.x - r * 0.18, p.pos.y + r * 0.18, p.pos.x - r, p.pos.y);
                pb.quad_to(p.pos.x - r * 0.18, p.pos.y - r * 0.18, p.pos.x, p.pos.y - r);
                pb.close();
                if let Some(path) = pb.finish() {
                    pixmap.fill_path(&path, &solid_paint(col), FillRule::Winding, transform, None);
                }
            }
            ParticleKind::SleepZ => {
                let px = 11.0 + 3.5 * prog;
                draw_text_centered(
                    pixmap,
                    font,
                    text_cache,
                    "z",
                    p.pos,
                    px,
                    spec.eyes.iris_mid.with_alpha(a),
                    -0.12,
                    transform,
                );
            }
        }
    }

    // Orbiting golden dizzy stars (always upright!)
    let effective_dizzy = pose.dizzy_intensity.max(pose.scruff_dizzy_intensity);
    if effective_dizzy > 0.10 {
        let head_top = Vec2::new(
            pose.handedness.seat_anchor().x + pose.body_shift_x,
            82.0 + pose.head_offset_y,
        );
        let a = ((effective_dizzy * 2.0).min(1.0) * 235.0) as u8;
        let phase = if pose.dizzy_phase.abs() > 1e-4 {
            pose.dizzy_phase * 0.56
        } else {
            pose.time * 4.2
        };
        for i in 0..3 {
            let ang = phase + (i as f32) * (std::f32::consts::TAU / 3.0);
            let pos = Vec2::new(head_top.x + ang.cos() * 26.0, head_top.y + ang.sin() * 6.5);
            if let Some(dot) = ellipse_path(pos.x, pos.y, 3.2, 3.2) {
                pixmap.fill_path(
                    &dot,
                    &solid_paint(Rgba8::rgba(0xFA, 0xD2, 0x4D, a)),
                    FillRule::Winding,
                    transform,
                    None,
                );
            }
        }
    }
}

fn draw_heart(pixmap: &mut Pixmap, center: Vec2, size: f32, color: Rgba8, transform: Transform) {
    let s = size * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(center.x, center.y + s * 0.95);
    pb.cubic_to(
        center.x - s * 1.45,
        center.y + s * 0.15,
        center.x - s * 1.35,
        center.y - s * 1.05,
        center.x,
        center.y - s * 0.30,
    );
    pb.cubic_to(
        center.x + s * 1.35,
        center.y - s * 1.05,
        center.x + s * 1.45,
        center.y + s * 0.15,
        center.x,
        center.y + s * 0.95,
    );
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &solid_paint(color),
            FillRule::Winding,
            transform,
            None,
        );
        let rim = Rgba8::rgba(0xC9, 0x98, 0x26, (color.a as u16 * 150 / 255) as u8);
        pixmap.stroke_path(
            &path,
            &solid_paint(rim),
            &round_stroke(0.9),
            transform,
            None,
        );
    }
}
