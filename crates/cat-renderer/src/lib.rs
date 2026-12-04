//! Pure-Rust `tiny-skia` 2.5D procedural vector renderer for **Maru Desktop**.

mod desk;
mod draw_helpers;
mod effects;
mod maru;
pub mod pose;

pub use pose::{CatPose, FloatingPill, Particle, ParticleKind};

use cat_character::{CatCharacterSpec, DeskTheme};
use cat_rig::{CANVAS_HEIGHT, CANVAS_WIDTH, HEAD_REST_Y, HEAD_SHIFT_PER_YAW, Vec2};
use desk::KeyboardCache;
use draw_helpers::ScratchMasks;
use fontdue::{Font, FontSettings};
use tiny_skia::{Color, Pixmap, Transform};

/// Geometric hit-test zone in cat-local logical `360x320` space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatHitZone {
    None,
    Head,
    Body,
}

pub struct CatRenderer {
    font: Option<Font>,
    keyboard_cache: KeyboardCache,
    scratch_masks: ScratchMasks,
}

impl Default for CatRenderer {
    fn default() -> Self {
        Self::new(None)
    }
}

impl CatRenderer {
    /// Creates a new renderer. Pass TTF/OTF bytes (e.g., Segoe UI Bold or SF Pro Bold)
    /// for crisp antialiased keycap legends and floating keycap pills.
    pub fn new(font_bytes: Option<&[u8]>) -> Self {
        let font =
            font_bytes.and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok());
        Self {
            font,
            keyboard_cache: KeyboardCache::default(),
            scratch_masks: ScratchMasks::default(),
        }
    }

    pub fn invalidate_caches(&mut self) {
        self.keyboard_cache.invalidate();
    }

    /// Maps a point in unflipped `360x320` canvas coordinates into cat-local coordinates
    /// by inverting canvas rotation (+ anti-clipping fit scale) and horizontal flip.
    pub fn canvas_point_to_cat_space(point: Vec2, flipped: bool, rotation_deg: f32) -> Vec2 {
        let mut pt = point;
        if rotation_deg.abs() > 0.01 {
            let cx = CANVAS_WIDTH * 0.5;
            let cy = CANVAS_HEIGHT * 0.5;
            let rad = rotation_deg.to_radians();
            let fit = (1.0 - rad.sin().abs() * 0.14).max(0.5);
            let dx = (pt.x - cx) / fit;
            let dy = (pt.y - cy) / fit;
            let (s, c) = (-rad).sin_cos();
            pt = Vec2::new(cx + dx * c - dy * s, cy + dx * s + dy * c);
        }
        if flipped {
            pt.x = CANVAS_WIDTH - pt.x;
        }
        pt
    }

    /// Geometric click-through & petting hit-test in cat-local `360x320` space.
    pub fn hit_test(point: Vec2, pose: &CatPose, spec: &CatCharacterSpec) -> CatHitZone {
        if pose.scruff_drag > 0.25 {
            let d = ((point.x - 180.0) / 118.0).hypot((point.y - 165.0) / 108.0);
            return if d <= 1.0 {
                CatHitZone::Body
            } else {
                CatHitZone::None
            };
        }

        let props = spec.proportions;
        let seat = pose.handedness.seat_anchor();
        let cx = seat.x + pose.body_shift_x;
        let breath = pose.breathing_offset();
        let head_center = Vec2::new(
            cx + pose.body_tilt * 36.0 + pose.head_yaw * HEAD_SHIFT_PER_YAW,
            HEAD_REST_Y + pose.head_offset_y + pose.head_pitch * 4.8 + breath * 1.1,
        );

        let hdx = (point.x - head_center.x) / (46.0 * props.head_scale * props.cheek_fullness);
        let hdy = (point.y - head_center.y) / (40.0 * props.head_scale);
        if hdx * hdx + hdy * hdy <= 1.0 {
            return CatHitZone::Head;
        }

        let bdx = (point.x - cx) / (60.0 * props.body_width);
        let bdy = (point.y - 196.0) / 56.0;
        if bdx * bdx + bdy * bdy <= 1.0 {
            return CatHitZone::Body;
        }

        // Desk footprint (keyboard + sliding mouse) adapts to Right/Left-Handed layout.
        let mouse = pose.live_mouse_center();
        let mdx = (point.x - mouse.x) / 26.0;
        let mdy = (point.y - mouse.y) / 24.0;
        if mdx * mdx + mdy * mdy <= 1.0 {
            return CatHitZone::Body;
        }
        let kb_dx = pose.handedness.keyboard_offset_x();
        if point.x >= 96.0 + kb_dx
            && point.x <= 294.0 + kb_dx
            && point.y >= 232.0
            && point.y <= 296.0
        {
            return CatHitZone::Body;
        }

        CatHitZone::None
    }

    /// Converts `tiny-skia`'s premultiplied RGBA pixmap into a premultiplied BGRA byte slice
    /// suitable for Win32 32bpp `CreateDIBSection` + `UpdateLayeredWindow`.
    pub fn write_bgra_premultiplied(pixmap: &Pixmap, dst_bgra: &mut [u8]) {
        let src = pixmap.data();
        let len = src.len().min(dst_bgra.len()) & !3;
        let (src_px, _) = src[..len].as_chunks::<4>();
        let (dst_px, _) = dst_bgra[..len].as_chunks_mut::<4>();
        for (s, d) in src_px.iter().zip(dst_px.iter_mut()) {
            *d = [s[2], s[1], s[0], s[3]];
        }
    }

    /// Renders Maru, desk peripherals, floating keycap pills, and particles into `pixmap`,
    /// scaling cleanly from the logical `360x320` canvas to `pixmap`'s dimensions.
    pub fn render(
        &mut self,
        pose: &CatPose,
        spec: &CatCharacterSpec,
        theme: &DeskTheme,
        clear_color: Option<Color>,
        pixmap: &mut Pixmap,
    ) {
        pixmap.fill(clear_color.unwrap_or(Color::TRANSPARENT));
        let sx = (pixmap.width() as f32) / CANVAS_WIDTH;
        let sy = (pixmap.height() as f32) / CANVAS_HEIGHT;
        let mut base_ts = Transform::from_scale(sx, sy);

        if pose.rotation_deg.abs() > 0.01 {
            let cx = CANVAS_WIDTH * 0.5;
            let cy = CANVAS_HEIGHT * 0.5;
            let rad = pose.rotation_deg.to_radians();
            let fit = (1.0 - rad.sin().abs() * 0.14).max(0.5);
            let rot = Transform::from_translate(-cx, -cy)
                .post_scale(fit, fit)
                .post_rotate(pose.rotation_deg)
                .post_translate(cx, cy);
            base_ts = base_ts.pre_concat(rot);
        }
        if pose.flip_horizontal {
            let flip = Transform::from_scale(-1.0, 1.0).post_translate(CANVAS_WIDTH, 0.0);
            base_ts = base_ts.pre_concat(flip);
        }

        maru::draw_maru_scene(
            pixmap,
            &mut self.scratch_masks,
            &mut self.keyboard_cache,
            self.font.as_ref(),
            spec,
            pose,
            theme,
            base_ts,
        );

        effects::draw_floating_pills(pixmap, self.font.as_ref(), pose, theme, base_ts);
        effects::draw_particles(pixmap, self.font.as_ref(), pose, spec, base_ts);
    }

    /// Convenience helper that allocates a `Pixmap` at `scale` (e.g., `2.0` -> `720x640`) and renders into it.
    pub fn render_to_pixmap(
        &mut self,
        pose: &CatPose,
        spec: &CatCharacterSpec,
        theme: &DeskTheme,
        scale: f32,
        clear_color: Option<Color>,
    ) -> Pixmap {
        let w = (CANVAS_WIDTH * scale).round().max(1.0) as u32;
        let h = (CANVAS_HEIGHT * scale).round().max(1.0) as u32;
        let mut pixmap = Pixmap::new(w, h).expect("valid pixmap dimensions");
        self.render(pose, spec, theme, clear_color, &mut pixmap);
        pixmap
    }
}
