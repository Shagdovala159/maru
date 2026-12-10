//! Quantized visual pose key for dirty-skip rendering (0% idle rasterization when unchanged).

use cat_character::DeskTheme;
use cat_renderer::{CatPose, ParticleKind};
use cat_rig::DeskHandedness;
use std::hash::{Hash, Hasher};

#[inline]
fn q(v: f32, scale: f32) -> i32 {
    if v.is_finite() {
        (v * scale).round() as i32
    } else {
        0
    }
}

/// FNV-1a 64-bit deterministic hasher for fast pose-change detection.
struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(14695981039346656037)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(1099511628211);
        }
    }
}

/// Quantized snapshot of every visually observable parameter of a rendered frame.
/// If `RenderedPoseKey::from_frame(...)` equals the previous frame's key, `tiny-skia` rasterization
/// and Win32 `UpdateLayeredWindow` presentation can be skipped completely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPoseKey {
    pub width: u32,
    pub height: u32,
    pub theme_hash: u64,
    pub handedness: DeskHandedness,
    pub level_keyboard: bool,
    pub white_sticker_outline: bool,
    pub flip_horizontal: bool,
    pub rotation_deg_10: i32,

    pub head_yaw_50: i32,
    pub head_pitch_50: i32,
    pub head_tilt_50: i32,
    pub head_offset_y_10: i32,
    pub eye_gaze_x_25: i32,
    pub eye_gaze_y_25: i32,
    pub pupil_scale_25: i32,
    pub blink_50: i32,
    pub ear_fold_50: i32,
    pub ear_twitch_25: i32,

    pub body_shift_x_10: i32,
    pub body_tilt_50: i32,
    pub body_squash_128: i32,
    pub breath_50: i32,

    pub hunt_50: i32,
    pub pet_head_50: i32,
    pub pet_body_50: i32,
    pub sleepiness_50: i32,
    pub lie_50: i32,
    pub yawn_50: i32,
    pub anger_50: i32,
    pub dizzy_50: i32,
    pub dizzy_phase_20: i32,
    pub scruff_dizzy_50: i32,
    pub cozy_smile_50: i32,
    pub password_focused: bool,

    pub scruff_drag_50: i32,
    pub scruff_swing_50: i32,
    pub scruff_swing_y_50: i32,
    pub scruff_tail_swing_50: i32,

    pub music_50: i32,
    pub music_phase_20: i32,

    pub tail_phase_20: i32,
    pub tail_typing_50: i32,
    pub tail_tip_x_10: i32,
    pub tail_tip_y_10: i32,
    pub tail_flick_x_10: i32,
    pub tail_flick_y_10: i32,
    pub tail_curl_10: i32,

    pub left_paw_x_10: i32,
    pub left_paw_y_10: i32,
    pub right_paw_x_10: i32,
    pub right_paw_y_10: i32,
    pub left_paw_flags: u8,
    pub right_paw_flags: u8,
    pub left_tuck_25: i32,
    pub right_tuck_25: i32,
    pub hind_foot_x_10: i32,
    pub hind_foot_y_10: i32,
    pub hind_active_50: i32,

    pub mouse_slide_x_10: i32,
    pub mouse_slide_y_10: i32,
    pub mouse_press_l_25: i32,
    pub mouse_press_r_25: i32,
    pub mouse_press_m_25: i32,
    pub scroll_phase_20: i32,
    pub scroll_glow_25: i32,
    pub scroll_paw_10: i32,

    pub marquee_25: i32,
    pub key_glow_hash: u64,
    pub pills_hash: u64,
    pub particles_hash: u64,
    pub tablet_hash: u64,
    pub gamepad_hash: u64,
}

impl RenderedPoseKey {
    pub fn from_frame(width: u32, height: u32, pose: &CatPose, theme: &DeskTheme) -> Self {
        let mut th = FnvHasher::default();
        theme.hash(&mut th);

        // Order-independent hash for active key glows
        let mut kg_hash = 0u64;
        for (&k, &v) in &pose.key_glows {
            let qv = q(v, 25.0);
            if qv > 0 {
                let mut h = FnvHasher::default();
                k.hash(&mut h);
                qv.hash(&mut h);
                kg_hash ^= h.finish();
            }
        }

        let mut ph = FnvHasher::default();
        pose.floating_pills.len().hash(&mut ph);
        for p in &pose.floating_pills {
            p.label.hash(&mut ph);
            q(p.pos.x, 4.0).hash(&mut ph);
            q(p.pos.y, 4.0).hash(&mut ph);
            q(p.scale, 25.0).hash(&mut ph);
            q(p.alpha, 25.0).hash(&mut ph);
            p.highlighted.hash(&mut ph);
        }

        let mut pth = FnvHasher::default();
        pose.particles.len().hash(&mut pth);
        for pt in &pose.particles {
            let kind_id: u8 = match pt.kind {
                ParticleKind::Heart => 1,
                ParticleKind::Sparkle => 2,
                ParticleKind::SleepZ => 3,
            };
            kind_id.hash(&mut pth);
            q(pt.pos.x, 4.0).hash(&mut pth);
            q(pt.pos.y, 4.0).hash(&mut pth);
            q(pt.progress, 25.0).hash(&mut pth);
        }

        let mut tbh = FnvHasher::default();
        pose.tablet_active.hash(&mut tbh);
        if pose.tablet_active {
            q(pose.tablet_nib.x, 10.0).hash(&mut tbh);
            q(pose.tablet_nib.y, 10.0).hash(&mut tbh);
            q(pose.tablet_pen_press, 25.0).hash(&mut tbh);
            q(pose.tablet_pen_tilt, 25.0).hash(&mut tbh);
            pose.tablet_trail.len().hash(&mut tbh);
            for pt in &pose.tablet_trail {
                q(pt.point.x, 4.0).hash(&mut tbh);
                q(pt.point.y, 4.0).hash(&mut tbh);
                q(pt.age, 20.0).hash(&mut tbh);
            }
        }

        let mut gph = FnvHasher::default();
        pose.gamepad.active.hash(&mut gph);
        if pose.gamepad.active {
            pose.gamepad.layout.hash(&mut gph);
            pose.gamepad.keys.hash(&mut gph);
            q(pose.gamepad.x, 25.0).hash(&mut gph);
            q(pose.gamepad.y, 25.0).hash(&mut gph);
            q(pose.gamepad.left_lift, 25.0).hash(&mut gph);
            q(pose.gamepad.right_lift, 25.0).hash(&mut gph);
            q(pose.gamepad.recoil, 25.0).hash(&mut gph);
            q(pose.time * 3.2, 16.0).hash(&mut gph);
            for &b in &pose.gamepad.badges {
                q(b, 20.0).hash(&mut gph);
            }
        }

        Self {
            width,
            height,
            theme_hash: th.finish(),
            handedness: pose.handedness,
            level_keyboard: pose.level_keyboard,
            white_sticker_outline: pose.white_sticker_outline,
            flip_horizontal: pose.flip_horizontal,
            rotation_deg_10: q(pose.rotation_deg, 10.0),

            head_yaw_50: q(pose.head_yaw, 50.0),
            head_pitch_50: q(pose.head_pitch, 50.0),
            head_tilt_50: q(pose.head_tilt, 50.0),
            head_offset_y_10: q(pose.head_offset_y, 10.0),
            eye_gaze_x_25: q(pose.eye_gaze.x, 25.0),
            eye_gaze_y_25: q(pose.eye_gaze.y, 25.0),
            pupil_scale_25: q(pose.pupil_scale, 25.0),
            blink_50: q(pose.blink_progress, 50.0),
            ear_fold_50: q(pose.ear_fold, 50.0),
            ear_twitch_25: q(pose.ear_twitch, 25.0),

            body_shift_x_10: q(pose.body_shift_x, 10.0),
            body_tilt_50: q(pose.body_tilt, 50.0),
            body_squash_128: q(pose.body_squash, 128.0),
            breath_50: q(pose.breathing_offset(), 20.0),

            hunt_50: q(pose.hunt_intensity, 50.0),
            pet_head_50: q(pose.pet_head_intensity, 50.0),
            pet_body_50: q(pose.pet_body_intensity, 50.0),
            sleepiness_50: q(pose.sleepiness, 50.0),
            lie_50: q(pose.lie_intensity, 50.0),
            yawn_50: q(pose.yawn_amount, 50.0),
            anger_50: q(pose.anger_intensity, 50.0),
            dizzy_50: q(pose.dizzy_intensity, 50.0),
            dizzy_phase_20: if pose.dizzy_intensity > 0.05 || pose.scruff_dizzy_intensity > 0.05 {
                q(pose.dizzy_phase, 15.0)
            } else {
                0
            },
            scruff_dizzy_50: q(pose.scruff_dizzy_intensity, 50.0),
            cozy_smile_50: q(pose.cozy_smile_intensity, 50.0),
            password_focused: pose.password_focused,

            scruff_drag_50: q(pose.scruff_drag, 50.0),
            scruff_swing_50: q(pose.scruff_swing, 50.0),
            scruff_swing_y_50: q(pose.scruff_swing_y, 50.0),
            scruff_tail_swing_50: q(pose.scruff_tail_swing, 50.0),

            music_50: q(pose.music_intensity, 50.0),
            music_phase_20: if pose.music_intensity > 0.01 {
                q(pose.music_phase, 20.0)
            } else {
                0
            },

            tail_phase_20: q(pose.tail_phase.sin(), 24.0) * 100 + q(pose.tail_phase.cos(), 24.0),
            tail_typing_50: q(pose.tail_typing, 50.0),
            tail_tip_x_10: q(pose.tail_tip_target.x, 10.0),
            tail_tip_y_10: q(pose.tail_tip_target.y, 10.0),
            tail_flick_x_10: q(pose.tail_flick.x, 10.0),
            tail_flick_y_10: q(pose.tail_flick.y, 10.0),
            tail_curl_10: q(pose.tail_curl, 10.0),

            left_paw_x_10: q(pose.left_paw.x, 10.0),
            left_paw_y_10: q(pose.left_paw.y, 10.0),
            right_paw_x_10: q(pose.right_paw.x, 10.0),
            right_paw_y_10: q(pose.right_paw.y, 10.0),
            left_paw_flags: u8::from(pose.left_paw_active)
                | (u8::from(pose.left_paw_on_mouse) << 1),
            right_paw_flags: u8::from(pose.right_paw_active)
                | (u8::from(pose.right_paw_on_mouse) << 1),
            left_tuck_25: q(pose.left_paw_tuck, 25.0),
            right_tuck_25: q(pose.right_paw_tuck, 25.0),
            hind_foot_x_10: q(pose.hind_foot.x, 10.0),
            hind_foot_y_10: q(pose.hind_foot.y, 10.0),
            hind_active_50: q(pose.hind_foot_active, 50.0),

            mouse_slide_x_10: q(pose.mouse_slide.x, 10.0),
            mouse_slide_y_10: q(pose.mouse_slide.y, 10.0),
            mouse_press_l_25: q(pose.mouse_press_left, 25.0),
            mouse_press_r_25: q(pose.mouse_press_right, 25.0),
            mouse_press_m_25: q(pose.mouse_press_middle, 25.0),
            scroll_phase_20: q(pose.scroll_wheel_phase, 20.0),
            scroll_glow_25: q(pose.scroll_glow, 25.0),
            scroll_paw_10: q(pose.scroll_paw_offset, 10.0),

            marquee_25: if pose.marquee_enabled {
                q(pose.marquee_phase, 25.0)
            } else {
                -1
            },
            key_glow_hash: kg_hash,
            pills_hash: ph.finish(),
            particles_hash: pth.finish(),
            tablet_hash: tbh.finish(),
            gamepad_hash: gph.finish(),
        }
    }
}
