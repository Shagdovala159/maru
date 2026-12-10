use cat_rig::{
    DeskHandedness, GamepadPose, HEAD_REST_Y, HEAD_SHIFT_PER_YAW, PhysicalKey, Vec2, lerpf,
    smooth01, smoothstep,
};
use std::collections::HashMap;

/// Single decaying ink stroke sample drawn on Maru's 2.5D Pen Tablet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabletStrokePoint {
    pub point: Vec2,
    pub age: f32,
}

#[derive(Debug, Clone)]
pub struct FloatingPill {
    pub label: String,
    pub pos: Vec2,
    pub scale: f32,
    pub alpha: f32,
    pub rotation: f32,
    /// When true, uses active highlight tint (e.g., pressed `Left` / `Right` mouse pill or held key).
    pub highlighted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    Heart,
    Sparkle,
    SleepZ,
}

#[derive(Debug, Clone, Copy)]
pub struct Particle {
    pub kind: ParticleKind,
    pub pos: Vec2,
    pub progress: f32,
}

/// Complete kinematic & behavioral pose snapshot consumed by `CatRenderer`.
#[derive(Debug, Clone)]
pub struct CatPose {
    pub time: f32,
    pub handedness: DeskHandedness,
    pub level_keyboard: bool,
    pub white_sticker_outline: bool,
    pub flip_horizontal: bool,
    pub rotation_deg: f32,

    // Head & eyes
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub head_tilt: f32,
    pub head_offset_y: f32,
    pub eye_gaze: Vec2,
    pub pupil_scale: f32,
    pub blink_progress: f32,

    // Ears
    pub ear_fold: f32,
    pub ear_twitch: f32,

    // Body
    pub body_shift_x: f32,
    pub body_tilt: f32,
    pub body_squash: f32,

    // Behavioral intensities [0..1]
    pub hunt_intensity: f32,
    pub pet_head_intensity: f32,
    pub pet_body_intensity: f32,
    pub sleepiness: f32,
    pub lie_intensity: f32,
    pub yawn_amount: f32,
    pub anger_intensity: f32,
    pub dizzy_intensity: f32,
    pub dizzy_phase: f32,
    pub scruff_dizzy_intensity: f32,
    pub cozy_smile_intensity: f32,
    pub password_focused: bool,

    // Scruff drag ("long cat")
    pub scruff_drag: f32,
    pub scruff_swing: f32,
    pub scruff_swing_y: f32,
    pub scruff_tail_swing: f32,
    pub scruff_startle: f32,

    // Music headphones
    pub music_intensity: f32,
    pub music_phase: f32,

    // Tail
    pub tail_phase: f32,
    pub tail_typing: f32,
    pub tail_tip_target: Vec2,
    pub tail_flick: Vec2,
    pub tail_curl: f32,
    pub tail_agility: f32,

    // Front & hind limbs (viewer-left = left_paw, viewer-right = right_paw)
    pub left_paw: Vec2,
    pub right_paw: Vec2,
    pub left_paw_active: bool,
    pub right_paw_active: bool,
    pub left_paw_on_mouse: bool,
    pub right_paw_on_mouse: bool,
    /// Cozy idle paw tuck against chest when the other hand types [0..1].
    pub left_paw_tuck: f32,
    pub right_paw_tuck: f32,
    pub hind_foot: Vec2,
    pub hind_foot_active: f32,

    // Mouse & scroll wheel
    pub mouse_slide: Vec2,
    pub mouse_press_left: f32,
    pub mouse_press_right: f32,
    pub mouse_press_middle: f32,
    pub scroll_wheel_phase: f32,
    pub scroll_glow: f32,
    pub scroll_paw_offset: f32,

    // Pen Tablet & stylus (Phase 5)
    pub tablet_active: bool,
    pub tablet_nib: Vec2,
    pub tablet_pen_press: f32,
    pub tablet_pen_tilt: f32,
    pub tablet_trail: Vec<TabletStrokePoint>,

    // Gamepad & 3-coil helical tail (Phase 5)
    pub gamepad: GamepadPose,

    // Keyboard lighting & marquee
    pub key_glows: HashMap<PhysicalKey, f32>,
    pub marquee_enabled: bool,
    pub marquee_phase: f32,

    // Overlay HUD & particles
    pub floating_pills: Vec<FloatingPill>,
    pub particles: Vec<Particle>,
}

impl Default for CatPose {
    fn default() -> Self {
        let handedness = DeskHandedness::RightHanded;
        Self {
            time: 0.0,
            handedness,
            level_keyboard: true,
            white_sticker_outline: false,
            flip_horizontal: false,
            rotation_deg: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            head_tilt: 0.0,
            head_offset_y: 0.0,
            eye_gaze: Vec2::ZERO,
            pupil_scale: 1.0,
            blink_progress: 0.0,
            ear_fold: 0.0,
            ear_twitch: 0.0,
            body_shift_x: 0.0,
            body_tilt: 0.0,
            body_squash: 1.0,
            hunt_intensity: 0.0,
            pet_head_intensity: 0.0,
            pet_body_intensity: 0.0,
            sleepiness: 0.0,
            lie_intensity: 0.0,
            yawn_amount: 0.0,
            anger_intensity: 0.0,
            dizzy_intensity: 0.0,
            dizzy_phase: 0.0,
            scruff_dizzy_intensity: 0.0,
            cozy_smile_intensity: 0.0,
            password_focused: false,
            scruff_drag: 0.0,
            scruff_swing: 0.0,
            scruff_swing_y: 0.0,
            scruff_tail_swing: 0.0,
            scruff_startle: 0.0,
            music_intensity: 0.0,
            music_phase: 0.0,
            tail_phase: 0.5,
            tail_typing: 0.0,
            tail_tip_target: Vec2::new(275.0, 196.0),
            tail_flick: Vec2::ZERO,
            tail_curl: 0.0,
            tail_agility: 0.0,
            left_paw: handedness.left_paw_rest(),
            right_paw: handedness.right_paw_rest(),
            left_paw_active: false,
            right_paw_active: false,
            left_paw_on_mouse: false,
            right_paw_on_mouse: false,
            left_paw_tuck: 0.0,
            right_paw_tuck: 0.0,
            hind_foot: handedness.hind_foot_rest(),
            hind_foot_active: 0.0,
            mouse_slide: Vec2::ZERO,
            mouse_press_left: 0.0,
            mouse_press_right: 0.0,
            mouse_press_middle: 0.0,
            scroll_wheel_phase: 0.0,
            scroll_glow: 0.0,
            scroll_paw_offset: 0.0,
            tablet_active: false,
            tablet_nib: Vec2::new(60.0, 261.0),
            tablet_pen_press: 0.0,
            tablet_pen_tilt: 0.0,
            tablet_trail: Vec::new(),
            gamepad: GamepadPose::default(),
            key_glows: HashMap::new(),
            marquee_enabled: false,
            marquee_phase: 0.0,
            floating_pills: Vec::new(),
            particles: Vec::new(),
        }
    }
}

pub fn lying_head_offset(handedness: DeskHandedness, lie_intensity: f32) -> Vec2 {
    let x = match handedness {
        DeskHandedness::RightHanded => -27.0,
        DeskHandedness::LeftHanded => 27.0,
    };
    Vec2::new(x, 69.0) * smooth01(lie_intensity)
}

impl CatPose {
    pub fn with_handedness(handedness: DeskHandedness) -> Self {
        Self {
            handedness,
            left_paw: handedness.left_paw_rest(),
            right_paw: handedness.right_paw_rest(),
            hind_foot: handedness.hind_foot_rest(),
            ..Self::default()
        }
    }

    #[inline]
    pub fn breathing_offset(&self) -> f32 {
        let awake = (self.time * 2.1).sin() * 1.6;
        if self.lie_intensity <= 0.0 {
            return awake;
        }
        lerpf(
            awake,
            (self.time * 1.45).sin() * 1.15,
            smooth01(self.lie_intensity),
        )
    }

    pub(crate) fn seated_anchor(&self) -> Vec2 {
        let lie = smooth01(self.lie_intensity);
        let lift = (self.body_squash - 1.0).clamp(0.0, 0.12) * 90.0 * (1.0 - lie);
        self.handedness.seat_anchor() + Vec2::new(self.body_shift_x, lie * 10.0 - lift)
    }

    pub(crate) fn seated_head_center(&self) -> Vec2 {
        let compression = (1.0 - self.hunt_intensity * 0.11 - self.body_squash).clamp(-0.2, 0.24);
        let bounce = compression * 102.0 * (1.0 - smooth01(self.lie_intensity));
        Vec2::new(
            self.handedness.seat_anchor().x
                + self.body_shift_x
                + self.body_tilt * 36.0
                + self.head_yaw * HEAD_SHIFT_PER_YAW,
            HEAD_REST_Y
                + bounce
                + self.head_offset_y
                + self.head_pitch * 4.8
                + self.breathing_offset() * 1.1,
        ) + lying_head_offset(self.handedness, self.lie_intensity)
    }

    #[inline]
    pub fn is_happy_closed_eyes(&self) -> bool {
        self.password_focused || self.pet_head_intensity > 0.45 || self.cozy_smile_intensity > 0.35
    }

    #[inline]
    pub fn is_blissful_squint(&self) -> bool {
        self.pet_body_intensity > 0.35 && !self.is_happy_closed_eyes()
    }

    #[inline]
    pub fn effective_eye_closure(&self) -> f32 {
        if self.password_focused {
            return 1.0;
        }
        self.blink_progress
            .max(self.pet_head_intensity.max(self.pet_body_intensity * 0.62))
            .max(
                smoothstep(0.0, 0.8, self.sleepiness.max(self.lie_intensity))
                    .max(self.yawn_amount * 0.96),
            )
            .min(1.0)
    }

    #[inline]
    pub fn live_mouse_center(&self) -> Vec2 {
        self.handedness.mouse_base_center() + self.mouse_slide
    }
}
