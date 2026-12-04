//! Pure-Rust `tiny-skia` 2.5D procedural vector renderer for **Maru Desktop**.

mod desk;
mod draw_helpers;
mod effects;
mod maru;
pub mod pose;

pub use pose::{CatPose, FloatingPill, Particle, ParticleKind};

use cat_character::{CatCharacterSpec, DeskTheme};
use cat_rig::{CANVAS_HEIGHT, CANVAS_WIDTH};
use desk::KeyboardCache;
use draw_helpers::ScratchMasks;
use fontdue::{Font, FontSettings};
use tiny_skia::{Color, Pixmap, Transform};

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
