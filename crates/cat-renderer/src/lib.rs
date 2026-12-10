//! Pure-Rust `tiny-skia` 2.5D procedural vector renderer for **Maru Desktop**.

mod desk;
mod draw_helpers;
mod effects;
mod maru;
mod peripherals;
pub mod pose;

pub use maru::SceneProfileUs;
pub use pose::{CatPose, FloatingPill, Particle, ParticleKind, TabletStrokePoint};

use cat_character::{CatCharacterSpec, DeskTheme};
use cat_rig::{CANVAS_HEIGHT, CANVAS_WIDTH, HEAD_REST_Y, HEAD_SHIFT_PER_YAW, Vec2};
use desk::KeyboardCache;
use draw_helpers::{GlyphTextCache, ScratchMasks};
use fontdue::{Font, FontSettings};
use maru::{BakedCoatCache, SleepingCatCache};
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
    text_cache: GlyphTextCache,
    keyboard_cache: KeyboardCache,
    coat_cache: BakedCoatCache,
    sleep_cache: SleepingCatCache,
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
        let settings = FontSettings {
            collection_index: 0,
            scale: 20.0,
            load_substitutions: false,
        };
        let font = font_bytes.and_then(|bytes| Font::from_bytes(bytes, settings).ok());
        Self {
            font,
            text_cache: GlyphTextCache::default(),
            keyboard_cache: KeyboardCache::default(),
            coat_cache: BakedCoatCache::default(),
            sleep_cache: SleepingCatCache::default(),
            scratch_masks: ScratchMasks::default(),
        }
    }

    pub fn invalidate_caches(&mut self) {
        self.keyboard_cache.invalidate();
        self.coat_cache.invalidate();
        self.sleep_cache.invalidate();
        self.text_cache.clear();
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

        // Desk footprint (gamepad, pen tablet, keyboard + sliding mouse)
        if pose.gamepad.active {
            let gy = cat_rig::GAMEPAD_CENTER_Y;
            if (point.x - cx).abs() <= cat_rig::GAMEPAD_HIT_HALF_WIDTH
                && point.y >= gy + cat_rig::GAMEPAD_HIT_TOP
                && point.y <= gy + cat_rig::GAMEPAD_HIT_BOTTOM
            {
                return CatHitZone::Body;
            }
        } else {
            if pose.tablet_active {
                let tc = cat_rig::tablet_quad_point(0.5, 0.5, pose.handedness);
                if (point.x - tc.x).abs() <= 44.0 && (point.y - tc.y).abs() <= 30.0 {
                    return CatHitZone::Body;
                }
            } else {
                let mouse = pose.live_mouse_center();
                let mdx = (point.x - mouse.x) / 26.0;
                let mdy = (point.y - mouse.y) / 24.0;
                if mdx * mdx + mdy * mdy <= 1.0 {
                    return CatHitZone::Body;
                }
            }
            let kb_dx = pose.handedness.keyboard_offset_x();
            if point.x >= 96.0 + kb_dx
                && point.x <= 294.0 + kb_dx
                && point.y >= 232.0
                && point.y <= 296.0
            {
                return CatHitZone::Body;
            }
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
        let base_ts = Transform::from_scale(sx, sy);

        maru::draw_maru_scene(
            pixmap,
            &mut self.scratch_masks,
            &mut self.keyboard_cache,
            &mut self.coat_cache,
            &mut self.sleep_cache,
            self.font.as_ref(),
            &mut self.text_cache,
            spec,
            pose,
            theme,
            base_ts,
        );

        effects::draw_floating_pills(
            pixmap,
            self.font.as_ref(),
            &mut self.text_cache,
            pose,
            theme,
            base_ts,
        );
        effects::draw_particles(
            pixmap,
            self.font.as_ref(),
            &mut self.text_cache,
            pose,
            spec,
            base_ts,
        );
    }

    /// Profiles each render stage (microseconds) for a seated pose.
    pub fn profile_seated(
        &mut self,
        pose: &CatPose,
        spec: &CatCharacterSpec,
        theme: &DeskTheme,
        pixmap: &mut Pixmap,
    ) -> SceneProfileUs {
        let sx = (pixmap.width() as f32) / CANVAS_WIDTH;
        let sy = (pixmap.height() as f32) / CANVAS_HEIGHT;
        maru::profile_seated_scene(
            pixmap,
            &mut self.scratch_masks,
            &mut self.keyboard_cache,
            &mut self.coat_cache,
            self.font.as_ref(),
            &mut self.text_cache,
            spec,
            pose,
            theme,
            Transform::from_scale(sx, sy),
        )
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
