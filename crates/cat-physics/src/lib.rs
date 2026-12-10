//! Pure-Rust second-order spring physics & behavioral state machine for **Maru Desktop**.
//!
//! Zero OS dependencies — shared cleanly between Windows (`cat-app-win`) and future macOS (`cat-ffi`).

pub mod config;
pub mod pose_key;
pub mod spring;

pub use config::{PhysicsConfig, WindowBounds};
pub use pose_key::RenderedPoseKey;
pub use spring::{Spring1D, Spring2D, substep_params};

use cat_character::CatCharacterSpec;
use cat_input_state::{InputState, MouseButton};
use cat_renderer::{
    CatPose, FloatingPill, Particle, ParticleKind, TabletStrokePoint, tail_hover_point,
};
use cat_rig::{
    CANVAS_HEIGHT, CANVAS_WIDTH, DeskHandedness, GamepadBoard, GamepadMode, GamepadPose,
    KeyboardLayout, PhysicalKey, STYLUS_BARREL_GRIP_DISTANCE, STYLUS_BASE_ANGLE_LEFT_HANDED,
    STYLUS_BASE_ANGLE_RIGHT_HANDED, TabletMode, Vec2, lerpf, smooth01, smoothstep,
    tablet_quad_point,
};
use std::collections::{HashMap, HashSet};

const TAP_HOLD_WINDOW_SECS: f64 = 0.14;
const COZY_MILESTONE_STEP: u64 = 500;

/// Lightweight deterministic xorshift32 PRNG (no external `rand` crate needed, reproducible tests!).
#[derive(Debug, Clone)]
struct FastRng(u32);

impl FastRng {
    fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        let unit = (self.next_u32() as f32) / (u32::MAX as f32);
        min + (max - min) * unit
    }
}

#[derive(Debug, Clone)]
struct ActivePill {
    label: String,
    key: Option<PhysicalKey>,
    mouse_btn: Option<MouseButton>,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    lifetime: f32,
    rotation: f32,
}

#[derive(Debug, Clone, Copy)]
struct ActiveParticle {
    kind: ParticleKind,
    pos: Vec2,
    vel: Vec2,
    age: f32,
    lifetime: f32,
    sway_phase: f32,
}

/// Complete kinematic & emotional simulation for Maru.
#[derive(Debug, Clone)]
pub struct CatPhysics {
    // Limbs & tuck-paw
    pub left_paw: Spring2D,
    pub right_paw: Spring2D,
    pub left_tuck_paw: Spring1D,
    pub right_tuck_paw: Spring1D,
    pub hind_foot: Spring2D,
    pub hind_foot_active: Spring1D,
    pub left_paw_active: bool,
    pub right_paw_active: bool,
    pub left_paw_on_mouse: bool,
    pub right_paw_on_mouse: bool,

    // Tail (idle sway, 4th-key typing, hover flick/curl/agility)
    pub tail_phase: f32,
    pub tail_tip: Spring2D,
    pub tail_typing: Spring1D,
    pub tail_flick: Spring2D,
    pub tail_curl: Spring1D,
    pub tail_agility: Spring1D,
    tail_flick_hold: f32,
    tail_flick_cooldown: f32,

    // Head, ears, eyes & body
    pub body_shift_x: Spring1D,
    pub body_tilt: Spring1D,
    pub body_squash: Spring1D,
    pub head_yaw: Spring1D,
    pub head_pitch: Spring1D,
    pub head_tilt: Spring1D,
    pub head_offset_y: Spring1D,
    pub eye_gaze: Spring2D,
    pub pupil_scale: Spring1D,
    pub ear_fold: Spring1D,
    pub ear_twitch: Spring1D,

    // Mouse 2D sliding, split L/R clicks & scroll wheel paw-scrub
    pub mouse_slide: Spring2D,
    pub mouse_press_left: Spring1D,
    pub mouse_press_right: Spring1D,
    pub mouse_press_middle: Spring1D,
    pub scroll_wheel_phase: f32,
    pub scroll_glow: f32,
    pub scroll_paw_offset: Spring1D,
    last_scroll_time: f64,

    // Pen Tablet & stylus (Phase 5)
    pub tablet_active: bool,
    pub tablet_nib: Spring2D,
    pub tablet_pen_press: Spring1D,
    pub tablet_pen_tilt: Spring1D,
    pub tablet_trail: Vec<TabletStrokePoint>,

    // Gamepad & 3-coil helical tail (Phase 5)
    pub gamepad: GamepadPose,

    // Behavioral intensities & timers
    pub hunt_intensity: Spring1D,
    pub anger_intensity: Spring1D,
    pub dizzy_intensity: Spring1D,
    pub dizzy_phase: f32,
    pub scruff_dizzy_intensity: Spring1D,
    pub lie_intensity: Spring1D,
    pub pet_head_intensity: f32,
    pub pet_body_intensity: f32,
    pub sleepiness: f32,
    idle_bounce_timer: f32,
    pub yawn_amount: f32,
    pub cozy_smile_intensity: f32,
    pub total_pet_sessions: u64,

    // Scruff drag ("long cat" pendulum)
    pub scruff_drag: Spring1D,
    pub scruff_swing: Spring1D,
    pub scruff_swing_y: Spring1D,
    pub scruff_tail_swing: Spring1D,
    is_scruff_dragging: bool,
    scruff_hold_time: f32,
    scruff_drag_dx: f32,
    scruff_drag_dy: f32,
    scruff_drag_accum_x: f32,
    scruff_drag_accum_y: f32,
    scruff_shake_duration: f32,
    scruff_shake_dir: Vec2,
    scruff_shake_last_reversal: f32,
    scruff_dizzy_timer: f32,

    // Music headphones (Phase 5 SMTC/WASAPI hooks into `is_music_playing`)
    pub is_music_playing: bool,
    pub music_intensity: f32,
    pub music_phase: f32,

    // Password privacy (Red-Line #9)
    pub password_focused: bool,

    // Keyboard lighting & RGB marquee
    pub key_glows: HashMap<PhysicalKey, f32>,
    pub marquee_phase: f32,
    pub marquee_boost: Spring1D,

    // Simulation clock & internal behavioral timers
    pub time: f32,
    next_blink_time: f32,
    blink_progress: f32,
    is_blinking: bool,
    blink_timer: f32,

    yawn_timer: f32,
    is_yawning: bool,
    has_yawned_this_idle: bool,
    sleep_z_cooldown: f32,

    fast_mouse_duration: f32,
    dizzy_timer: f32,

    fast_type_accum: f32,
    anger_burst_timer: f32,
    anger_cooldown: f32,

    pet_stroke_accum: f32,
    last_pet_time: f64,
    is_currently_petting: bool,
    pet_particle_cooldown: f32,
    pet_heart_toggle: bool,

    cozy_smile_timer: f32,
    last_cozy_milestone: u64,

    recent_left_key: Option<PhysicalKey>,
    recent_left_time: f64,
    recent_right_key: Option<PhysicalKey>,
    recent_right_time: f64,
    last_typed_point: Option<Vec2>,

    badge_cascade: usize,
    last_badge_time: f64,
    pills: Vec<ActivePill>,
    particles: Vec<ActiveParticle>,
    rng: FastRng,
    last_handedness: DeskHandedness,
}

impl Default for CatPhysics {
    fn default() -> Self {
        Self::new(DeskHandedness::RightHanded)
    }
}

impl CatPhysics {
    pub fn new(handedness: DeskHandedness) -> Self {
        Self {
            left_paw: Spring2D::new(handedness.left_paw_rest()),
            right_paw: Spring2D::new(handedness.right_paw_rest()),
            left_tuck_paw: Spring1D::new(0.0),
            right_tuck_paw: Spring1D::new(0.0),
            hind_foot: Spring2D::new(handedness.hind_foot_rest()),
            hind_foot_active: Spring1D::new(0.0),
            left_paw_active: false,
            right_paw_active: false,
            left_paw_on_mouse: false,
            right_paw_on_mouse: false,

            tail_phase: 0.5,
            tail_tip: Spring2D::new(Vec2::new(275.0, 196.0)),
            tail_typing: Spring1D::new(0.0),
            tail_flick: Spring2D::new(Vec2::ZERO),
            tail_curl: Spring1D::new(0.0),
            tail_agility: Spring1D::new(0.0),
            tail_flick_hold: 0.0,
            tail_flick_cooldown: 0.0,

            body_shift_x: Spring1D::new(0.0),
            body_tilt: Spring1D::new(0.0),
            body_squash: Spring1D::new(1.0),
            head_yaw: Spring1D::new(0.0),
            head_pitch: Spring1D::new(0.0),
            head_tilt: Spring1D::new(0.0),
            head_offset_y: Spring1D::new(0.0),
            eye_gaze: Spring2D::new(Vec2::ZERO),
            pupil_scale: Spring1D::new(1.0),
            ear_fold: Spring1D::new(0.0),
            ear_twitch: Spring1D::new(0.0),

            mouse_slide: Spring2D::new(Vec2::ZERO),
            mouse_press_left: Spring1D::new(0.0),
            mouse_press_right: Spring1D::new(0.0),
            mouse_press_middle: Spring1D::new(0.0),
            scroll_wheel_phase: 0.0,
            scroll_glow: 0.0,
            scroll_paw_offset: Spring1D::new(0.0),
            last_scroll_time: -100.0,

            tablet_active: false,
            tablet_nib: Spring2D::new(tablet_quad_point(0.58, 0.50, handedness)),
            tablet_pen_press: Spring1D::new(0.0),
            tablet_pen_tilt: Spring1D::new(0.0),
            tablet_trail: Vec::with_capacity(28),

            gamepad: GamepadPose::default(),

            hunt_intensity: Spring1D::new(0.0),
            anger_intensity: Spring1D::new(0.0),
            dizzy_intensity: Spring1D::new(0.0),
            dizzy_phase: 0.0,
            scruff_dizzy_intensity: Spring1D::new(0.0),
            lie_intensity: Spring1D::new(0.0),
            pet_head_intensity: 0.0,
            pet_body_intensity: 0.0,
            sleepiness: 0.0,
            idle_bounce_timer: 1.6,
            yawn_amount: 0.0,
            cozy_smile_intensity: 0.0,
            total_pet_sessions: 0,

            scruff_drag: Spring1D::new(0.0),
            scruff_swing: Spring1D::new(0.0),
            scruff_swing_y: Spring1D::new(0.0),
            scruff_tail_swing: Spring1D::new(0.0),
            is_scruff_dragging: false,
            scruff_hold_time: 0.0,
            scruff_drag_dx: 0.0,
            scruff_drag_dy: 0.0,
            scruff_drag_accum_x: 0.0,
            scruff_drag_accum_y: 0.0,
            scruff_shake_duration: 0.0,
            scruff_shake_dir: Vec2::ZERO,
            scruff_shake_last_reversal: -100.0,
            scruff_dizzy_timer: 0.0,

            is_music_playing: false,
            music_intensity: 0.0,
            music_phase: 0.0,

            password_focused: false,

            key_glows: HashMap::new(),
            marquee_phase: 0.0,
            marquee_boost: Spring1D::new(0.0),

            time: 0.0,
            next_blink_time: 3.2,
            blink_progress: 0.0,
            is_blinking: false,
            blink_timer: 0.0,

            yawn_timer: 0.0,
            is_yawning: false,
            has_yawned_this_idle: false,
            sleep_z_cooldown: 0.0,

            fast_mouse_duration: 0.0,
            dizzy_timer: 0.0,

            fast_type_accum: 0.0,
            anger_burst_timer: 0.0,
            anger_cooldown: 0.0,

            pet_stroke_accum: 0.0,
            last_pet_time: -100.0,
            is_currently_petting: false,
            pet_particle_cooldown: 0.0,
            pet_heart_toggle: false,

            cozy_smile_timer: 0.0,
            last_cozy_milestone: 0,

            recent_left_key: None,
            recent_left_time: -100.0,
            recent_right_key: None,
            recent_right_time: -100.0,
            last_typed_point: None,

            badge_cascade: 0,
            last_badge_time: -100.0,
            pills: Vec::new(),
            particles: Vec::new(),
            rng: FastRng::new(0x4D41_5255), // "MARU"
            last_handedness: handedness,
        }
    }

    /// Sets password focus state (Red-Line #9: immediately closes eyes and clears key hints).
    pub fn set_password_focused(&mut self, focused: bool) {
        if focused && !self.password_focused {
            self.pills.clear();
            self.key_glows.clear();
            self.recent_left_key = None;
            self.recent_right_key = None;
        }
        self.password_focused = focused;
    }

    fn bounce(&mut self, kick: f32) {
        // Ease off near full compression so a chord and a rapid roll stay springy.
        let room = smoothstep(0.76, 0.96, self.body_squash.value);
        self.body_squash.velocity = (self.body_squash.velocity - kick * room).max(-3.6 * room);
        self.idle_bounce_timer = 3.8;
    }

    /// Triggers a physical key press (impulse kicks, glow, floating pill, optional cozy milestone).
    pub fn trigger_key_down(
        &mut self,
        key: PhysicalKey,
        badge_label: Option<&str>,
        total_keys_today: u64,
        cfg: &PhysicsConfig,
        now: f64,
    ) {
        if self.password_focused {
            return;
        }
        let vk = key.visual_key();
        self.key_glows.insert(vk, 1.0);
        let pt = KeyboardLayout::canvas_point_for_key(vk, cfg.handedness, cfg.level_keyboard);
        self.last_typed_point = Some(pt);

        if key.prefers_viewer_left_paw() {
            self.recent_left_key = Some(vk);
            self.recent_left_time = now;
            self.left_paw.y.velocity -= 180.0;
            self.ear_twitch.velocity -= 3.8;
            self.head_tilt.velocity -= 1.4;
        } else {
            self.recent_right_key = Some(vk);
            self.recent_right_time = now;
            self.right_paw.y.velocity -= 180.0;
            self.ear_twitch.velocity += 3.8;
            self.head_tilt.velocity += 1.4;
        }

        self.bounce(3.1);
        self.pupil_scale.target = 1.16;
        self.sleepiness = 0.0;

        if cfg.show_key_pills {
            let lbl = badge_label
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| key.badge_label());
            self.spawn_key_pill(lbl, Some(key), None, pt, now);
        }

        // Cozy Appreciation milestone (every 500 keys): brief happy smile + 2 yellow hearts!
        if cfg.cozy_appreciation
            && total_keys_today > 0
            && total_keys_today.is_multiple_of(COZY_MILESTONE_STEP)
            && total_keys_today != self.last_cozy_milestone
            && !self.is_scruff_dragging
            && self.anger_intensity.value < 0.1
            && self.dizzy_intensity.value < 0.1
        {
            self.last_cozy_milestone = total_keys_today;
            self.trigger_cozy_appreciation(cfg.handedness);
        }
    }

    /// Triggers a brief happy closed-eye smile with two rising yellow hearts (`💛`).
    pub fn trigger_cozy_appreciation(&mut self, handedness: DeskHandedness) {
        self.cozy_smile_timer = 1.6;
        let cx = handedness.seat_anchor().x + self.body_shift_x.value;
        for dx in [-24.0_f32, 24.0_f32] {
            let sway_phase = self.rng.range(0.0, std::f32::consts::TAU);
            self.push_particle(ActiveParticle {
                kind: ParticleKind::Heart,
                pos: Vec2::new(cx + dx, 84.0),
                vel: Vec2::new(dx * 0.2, -22.0),
                age: 0.0,
                lifetime: 1.25,
                sway_phase,
            });
        }
    }

    /// Triggers a mouse button edge (split L/R illumination, paw kick, optional `Left`/`Right` pill).
    pub fn trigger_mouse_click(
        &mut self,
        button: MouseButton,
        down: bool,
        silent: bool,
        cfg: &PhysicsConfig,
        now: f64,
    ) {
        if !down {
            match button {
                MouseButton::Left => self.mouse_press_left.target = 0.0,
                MouseButton::Right => self.mouse_press_right.target = 0.0,
                MouseButton::Middle => self.mouse_press_middle.target = 0.0,
            }
            return;
        }
        if silent {
            return;
        }

        self.sleepiness = 0.0;
        if !self.password_focused {
            self.bounce(2.7);
        }
        let mouse_arm = match cfg.handedness {
            DeskHandedness::RightHanded => &mut self.left_paw,
            DeskHandedness::LeftHanded => &mut self.right_paw,
        };
        match button {
            MouseButton::Left => {
                self.mouse_press_left.value = self.mouse_press_left.value.max(0.35);
                self.mouse_press_left.target = 1.0;
                mouse_arm.y.velocity += 130.0;
            }
            MouseButton::Right => {
                self.mouse_press_right.value = self.mouse_press_right.value.max(0.35);
                self.mouse_press_right.target = 1.0;
                mouse_arm.y.velocity += 110.0;
            }
            MouseButton::Middle => {
                self.mouse_press_middle.value = self.mouse_press_middle.value.max(0.35);
                self.mouse_press_middle.target = 1.0;
                mouse_arm.y.velocity += 115.0;
            }
        }
        self.pupil_scale.target = 1.12;
        self.ear_twitch.velocity -= 2.2;

        if cfg.show_mouse_pills {
            let (lbl, dx) = match button {
                MouseButton::Left => ("Left", -26.0),
                MouseButton::Right => ("Right", 26.0),
                MouseButton::Middle => ("Mid", 0.0),
            };
            self.pills.retain(|p| p.mouse_btn != Some(button));
            self.spawn_key_pill(lbl, None, Some(button), Vec2::new(172.0 + dx, 52.0), now);
        }
    }

    /// Triggers a scroll wheel impulse (rotates wheel notches, lights wheel, scrubs mouse paw!).
    pub fn trigger_scroll(&mut self, delta_notches: f32, now: f64) {
        if delta_notches.abs() < 1e-4 {
            return;
        }
        self.sleepiness = 0.0;
        self.scroll_wheel_phase += delta_notches * 0.65;
        self.scroll_glow = 1.0;
        self.scroll_paw_offset.target =
            (self.scroll_paw_offset.target - delta_notches * 3.8).clamp(-5.5, 5.5);
        self.last_scroll_time = now;
    }

    /// Updates in-place window scruff dragging (Red-Line #2: long-cat pendulum + landing bounce).
    pub fn set_dragging(&mut self, dragging: bool, drag_dx: f32, drag_dy: f32) {
        let was_dragging = self.is_scruff_dragging;
        self.is_scruff_dragging = dragging;
        if dragging {
            if !was_dragging {
                self.scruff_hold_time = 0.0;
                self.scruff_drag_accum_x = 0.0;
                self.scruff_drag_accum_y = 0.0;
                self.scruff_shake_duration = 0.0;
                self.scruff_shake_dir = Vec2::ZERO;
                self.scruff_shake_last_reversal = -100.0;
            }
            self.scruff_drag_accum_x += drag_dx;
            self.scruff_drag_accum_y += drag_dy;
            self.sleepiness = 0.0;
            self.dizzy_timer = 0.0;
            self.fast_mouse_duration = 0.0;
        } else {
            self.scruff_drag_dx = 0.0;
            self.scruff_drag_dy = 0.0;
            self.scruff_drag_accum_x = 0.0;
            self.scruff_drag_accum_y = 0.0;
            if was_dragging {
                // Soft landing squash bounce
                self.bounce(3.6);
                self.head_offset_y.velocity += 78.0;
            }
        }
    }

    /// Checks whether the hover pointer is close (`< 24 px`) to Maru's Bezier tail and flicks away.
    pub fn update_tail_hover(
        &mut self,
        canvas_pt: Option<Vec2>,
        pose: &CatPose,
        spec: &CatCharacterSpec,
    ) {
        let Some(cp) = canvas_pt else {
            return;
        };
        if self.tail_typing.value >= 0.25 || self.is_scruff_dragging {
            return;
        }
        let dir = match pose.handedness {
            DeskHandedness::RightHanded => 1.0_f32,
            DeskHandedness::LeftHanded => -1.0_f32,
        };
        if let Some(best_pt) = tail_hover_point(cp, pose, spec)
            && best_pt.distance(cp) < 24.0
        {
            let away = best_pt - cp;
            let len = away.length();
            let (ax, ay) = if len < 1.0 {
                (0.35 * dir, -0.94)
            } else {
                (away.x / len, away.y / len)
            };
            let tx = (ax * 32.0 + if ax >= 0.0 { 6.0 } else { -4.0 }).clamp(-28.0, 36.0);
            let ty = (ay * 40.0 + if ay < 0.0 { -8.0 } else { 6.0 }).clamp(-44.0, 38.0);
            self.tail_flick.set_target(Vec2::new(tx, ty));
            self.tail_curl.target = if ay >= 0.0 { -18.0 } else { 20.0 };
            if self.tail_flick_cooldown <= 0.0 {
                self.tail_flick.x.velocity += ax * 240.0;
                self.tail_flick.y.velocity += ay * 280.0;
                self.tail_curl.velocity += if ay >= 0.0 { -150.0 } else { 170.0 };
                self.ear_twitch.velocity += 1.4;
                self.tail_flick_cooldown = 0.16;
            }
            self.tail_flick_hold = 0.30;
            self.tail_agility.target = 1.0;
            self.sleepiness = (self.sleepiness - 0.15).max(0.0);
        }
    }

    /// Registers a petting stroke across Maru's head (`is_head = true`) or body.
    /// Returns `true` if a brand-new petting session was counted (`total_pet_sessions` incremented).
    pub fn register_pet_stroke(
        &mut self,
        canvas_pt: Vec2,
        delta: f32,
        is_head: bool,
        cfg: &PhysicsConfig,
        now: f64,
    ) -> bool {
        if !cfg.pet_interaction {
            return false;
        }
        self.last_pet_time = now;
        self.sleepiness = 0.0;

        let energy = (delta / 26.0).min(0.35);
        if is_head {
            self.pet_head_intensity = (self.pet_head_intensity + energy + 0.08).min(1.0);
            self.pet_body_intensity = self.pet_body_intensity.max(self.pet_head_intensity * 0.6);
        } else {
            self.pet_body_intensity = (self.pet_body_intensity + energy + 0.07).min(1.0);
        }

        let mut new_session = false;
        self.pet_stroke_accum += delta;
        if !self.is_currently_petting && self.pet_stroke_accum > 45.0 {
            self.is_currently_petting = true;
            self.total_pet_sessions += 1;
            new_session = true;
        }

        let seat_x = cfg.handedness.seat_anchor().x;
        let dx = (canvas_pt.x - seat_x) / 60.0;
        self.head_tilt.target = (dx * 0.16).clamp(-0.18, 0.18);
        self.head_offset_y.velocity += 18.0;
        new_session
    }

    /// Advances the entire physics and behavioral state machine by `raw_dt` seconds (with substepping).
    pub fn step(
        &mut self,
        raw_dt: f32,
        input: &InputState,
        cfg: &PhysicsConfig,
        window_bounds: WindowBounds,
        cursor_px: (i32, i32),
        now: f64,
    ) {
        if cfg.handedness != self.last_handedness {
            self.last_handedness = cfg.handedness;
            self.left_paw.snap(cfg.handedness.left_paw_rest());
            self.right_paw.snap(cfg.handedness.right_paw_rest());
            self.hind_foot.snap(cfg.handedness.hind_foot_rest());
        }

        let (steps, sub_dt) = substep_params(raw_dt);
        for _ in 0..steps {
            self.step_substep(sub_dt, input, cfg, window_bounds, cursor_px, now);
        }

        self.heal_if_non_finite(cfg.handedness);
    }

    fn step_substep(
        &mut self,
        dt: f32,
        input: &InputState,
        cfg: &PhysicsConfig,
        window_bounds: WindowBounds,
        cursor_px: (i32, i32),
        now: f64,
    ) {
        self.time += dt;
        let seat = cfg.handedness.seat_anchor();

        let empty_keys = HashSet::new();
        let empty_order: Vec<PhysicalKey> = Vec::new();
        let active_keys = if self.password_focused {
            &empty_keys
        } else {
            &input.active_keys
        };
        let ordered_keys = if self.password_focused {
            &empty_order
        } else {
            &input.pressed_order
        };

        // 1. Petting decay, yellow hearts (💛) & shimmer sparkles
        if now - self.last_pet_time > 0.28 {
            self.pet_head_intensity = (self.pet_head_intensity - dt * 1.4).max(0.0);
            self.pet_body_intensity = (self.pet_body_intensity - dt * 1.2).max(0.0);
            if self.pet_head_intensity < 0.05 && self.pet_body_intensity < 0.05 {
                self.is_currently_petting = false;
                self.pet_stroke_accum = 0.0;
            }
        } else if self.pet_head_intensity > 0.45 || self.pet_body_intensity > 0.55 {
            self.pet_particle_cooldown -= dt;
            if self.pet_particle_cooldown <= 0.0 {
                self.pet_particle_cooldown = 0.36;
                self.pet_heart_toggle = !self.pet_heart_toggle;
                let kind = if self.pet_heart_toggle && self.pet_head_intensity > 0.45 {
                    ParticleKind::Heart
                } else {
                    ParticleKind::Sparkle
                };
                let lifetime = if kind == ParticleKind::Heart {
                    1.2
                } else {
                    0.9
                };
                let x = seat.x + self.rng.range(-44.0, 44.0);
                let y = 86.0 + self.rng.range(-12.0, 16.0);
                let vx = self.rng.range(-8.0, 8.0);
                let vy = if kind == ParticleKind::Heart {
                    -22.0
                } else {
                    -24.0
                };
                let sway_phase = self.rng.range(0.0, std::f32::consts::TAU);
                self.push_particle(ActiveParticle {
                    kind,
                    pos: Vec2::new(x, y),
                    vel: Vec2::new(vx, vy),
                    age: 0.0,
                    lifetime,
                    sway_phase,
                });
            }
        }

        // Cozy appreciation timer
        if self.cozy_smile_timer > 0.0 {
            self.cozy_smile_timer = (self.cozy_smile_timer - dt).max(0.0);
            let target = (self.cozy_smile_timer / 0.35).min(1.0);
            self.cozy_smile_intensity +=
                (target - self.cozy_smile_intensity) * (dt * 12.0).min(1.0);
        } else {
            self.cozy_smile_intensity = (self.cozy_smile_intensity - dt * 6.0).max(0.0);
        }

        // 2. Idle Yawn (42s -> 2.35s curve) & Sleep (45s..80s -> Lie @ 65%..95% + Sleep `z`)
        let last_any = input
            .last_key_activity_time
            .max(input.last_mouse_move_time)
            .max(input.last_mouse_click_time)
            .max(input.last_gamepad_activity_time)
            .max(self.last_pet_time)
            .max(self.last_scroll_time);
        let idle_sec = if cfg.always_hunt || self.is_scruff_dragging {
            0.0
        } else if last_any > -50.0 {
            (now - last_any).max(0.0)
        } else {
            f64::from(self.time)
        };

        if active_keys.is_empty()
            && idle_sec > 42.0
            && !self.is_yawning
            && !self.has_yawned_this_idle
        {
            self.is_yawning = true;
            self.has_yawned_this_idle = true;
            self.yawn_timer = 0.0;
        }
        if !active_keys.is_empty() || idle_sec < 5.0 {
            self.is_yawning = false;
            self.has_yawned_this_idle = false;
            self.yawn_amount = (self.yawn_amount - dt * 6.0).max(0.0);
        } else if self.is_yawning {
            self.yawn_timer += dt;
            if self.yawn_timer < 0.65 {
                self.yawn_amount = smooth01(self.yawn_timer / 0.65);
            } else if self.yawn_timer < 1.55 {
                self.yawn_amount = 1.0;
            } else if self.yawn_timer < 2.35 {
                self.yawn_amount = smooth01((2.35 - self.yawn_timer) / 0.80);
            } else {
                self.yawn_amount = 0.0;
                self.is_yawning = false;
            }
        } else {
            self.yawn_amount = (self.yawn_amount - dt * 4.0).max(0.0);
        }

        if active_keys.is_empty() && idle_sec > 45.0 {
            let target_sleep = (((idle_sec - 45.0) / 35.0) as f32).min(1.0);
            self.sleepiness += (target_sleep - self.sleepiness) * (dt * 1.5).min(1.0);
            if self.sleepiness > 0.8 {
                self.sleep_z_cooldown -= dt;
                if self.sleep_z_cooldown <= 0.0 {
                    self.sleep_z_cooldown = 2.6;
                    self.push_particle(ActiveParticle {
                        kind: ParticleKind::SleepZ,
                        pos: Vec2::new(seat.x + 47.0, 85.0)
                            + cat_renderer::pose::lying_head_offset(
                                cfg.handedness,
                                self.lie_intensity.value,
                            ),
                        vel: Vec2::new(6.0, -13.0),
                        age: 0.0,
                        lifetime: 1.8,
                        sway_phase: 0.0,
                    });
                }
            }
        } else {
            self.sleepiness = (self.sleepiness - dt * 5.0).max(0.0);
        }

        // 3. Hunting Mode (> 1500 px/s -> boba eyes + crouch) & Mouse-Shake Dizzy (6.8s warn / 10s collapse)
        let mouse_speed = input.mouse_velocity.length();
        if cfg.always_hunt {
            self.hunt_intensity.target = 1.0;
            self.fast_mouse_duration = 0.0;
            self.dizzy_timer = 0.0;
        } else if !self.is_scruff_dragging
            && self.dizzy_timer <= 0.0
            && mouse_speed > 1500.0
            && self.pet_head_intensity < 0.25
            && self.pet_body_intensity < 0.25
        {
            let boost = ((mouse_speed - 1500.0) / 1800.0).min(1.0);
            self.hunt_intensity.target =
                (self.hunt_intensity.target + (0.40 + boost * 1.25) * dt).min(1.0);
            self.sleepiness = 0.0;
        } else {
            self.hunt_intensity.target = (self.hunt_intensity.target - dt * 1.15).max(0.0);
        }
        self.hunt_intensity.step(dt, 85.0, 16.0);
        let hunt = self.hunt_intensity.value.clamp(0.0, 1.0);

        if !cfg.always_hunt && !self.is_scruff_dragging && self.dizzy_timer <= 0.0 && hunt > 0.42 {
            self.fast_mouse_duration += dt;
            if self.fast_mouse_duration >= 10.0 {
                self.dizzy_timer = 6.0;
                self.fast_mouse_duration = 0.0;
                self.hunt_intensity.target = 0.0;
                self.sleepiness = 0.0;
            }
        } else if self.dizzy_timer <= 0.0 {
            self.fast_mouse_duration = (self.fast_mouse_duration - dt * 1.5).max(0.0);
        }

        if self.dizzy_timer > 0.0 {
            self.dizzy_timer = (self.dizzy_timer - dt).max(0.0);
            self.dizzy_intensity.target = 1.0;
            self.dizzy_phase += dt * 7.5;
        } else if self.fast_mouse_duration > 6.8 {
            let pre = ((self.fast_mouse_duration - 6.8) / 3.2).min(1.0);
            self.dizzy_intensity.target = pre * 0.48;
            self.dizzy_phase += dt * 7.5;
        } else {
            self.dizzy_intensity.target = 0.0;
        }
        self.dizzy_intensity.step(dt, 75.0, 14.0);
        let dizzy = self.dizzy_intensity.value.clamp(0.0, 1.0);

        // 4. Scruff Drag ("Long Cat" pendulum) + Scruff-Shake Dizzy
        if !cfg.enable_drag_animation && self.is_scruff_dragging {
            self.is_scruff_dragging = false;
        }
        if self.is_scruff_dragging {
            self.scruff_hold_time += dt;
            let frame_scale = (1.0 / 60.0) / dt.max(1.0 / 120.0);
            let inst_dx = self.scruff_drag_accum_x * frame_scale;
            let inst_dy = self.scruff_drag_accum_y * frame_scale;
            self.scruff_drag_accum_x = 0.0;
            self.scruff_drag_accum_y = 0.0;
            self.scruff_drag_dx = self.scruff_drag_dx * 0.52 + inst_dx * 0.85;
            self.scruff_drag_dy = self.scruff_drag_dy * 0.52 + inst_dy * 0.85;

            let shake_speed = inst_dx.hypot(inst_dy);
            if shake_speed > 9.0 {
                let dir_dot = inst_dx * self.scruff_shake_dir.x + inst_dy * self.scruff_shake_dir.y;
                if (self.scruff_shake_dir.x != 0.0 || self.scruff_shake_dir.y != 0.0)
                    && dir_dot < -16.0
                {
                    self.scruff_shake_last_reversal = self.time;
                    self.scruff_shake_dir = Vec2::new(inst_dx, inst_dy);
                } else if self.scruff_shake_dir.x == 0.0 && self.scruff_shake_dir.y == 0.0 {
                    self.scruff_shake_dir = Vec2::new(inst_dx, inst_dy);
                }
            }
            if shake_speed > 7.5 && (self.time - self.scruff_shake_last_reversal) <= 0.48 {
                self.scruff_shake_duration += dt;
                if self.scruff_shake_duration >= 1.2 {
                    self.scruff_dizzy_timer = 2.5;
                    self.scruff_shake_duration = 0.0;
                }
            } else {
                self.scruff_shake_duration = (self.scruff_shake_duration - dt * 1.4).max(0.0);
            }
        } else {
            if self.scruff_drag.value < 0.02 {
                self.scruff_hold_time = 0.0;
            }
            self.scruff_drag_dx *= 0.80;
            self.scruff_drag_dy *= 0.80;
            self.scruff_shake_duration = 0.0;
        }

        if self.scruff_dizzy_timer > 0.0 {
            self.scruff_dizzy_timer = (self.scruff_dizzy_timer - dt).max(0.0);
            self.scruff_dizzy_intensity.target = 1.0;
            if self.dizzy_timer <= 0.0 && self.fast_mouse_duration <= 6.8 {
                self.dizzy_phase += dt * 7.5;
            }
        } else {
            self.scruff_dizzy_intensity.target = 0.0;
        }
        self.scruff_dizzy_intensity.step(dt, 90.0, 15.0);

        self.scruff_drag.target = if self.is_scruff_dragging { 1.0 } else { 0.0 };
        self.scruff_swing.target = if self.is_scruff_dragging {
            0.92 * (self.scruff_drag_dx / 18.0).tanh()
        } else {
            0.0
        };
        self.scruff_swing_y.target = if self.is_scruff_dragging {
            0.78 * (-self.scruff_drag_dy / 18.0).tanh()
        } else {
            0.0
        };
        self.scruff_tail_swing.target = if self.is_scruff_dragging {
            1.22 * (self.scruff_drag_dx / 16.0).tanh()
        } else {
            0.0
        };
        self.scruff_drag.step(dt, 190.0, 17.0);
        self.scruff_swing.step(dt, 92.0, 7.4);
        self.scruff_swing_y.step(dt, 108.0, 8.4);
        self.scruff_tail_swing.step(dt, 58.0, 5.2);
        let scruff = self.scruff_drag.value.clamp(0.0, 1.0);

        self.lie_intensity.target =
            if !self.is_scruff_dragging && self.dizzy_timer <= 0.0 && self.sleepiness > 0.65 {
                ((self.sleepiness - 0.65) / 0.30).min(1.0)
            } else {
                0.0
            };
        self.lie_intensity.step(dt, 55.0, 14.0);
        let lie = self.lie_intensity.value.clamp(0.0, 1.0);

        // 5. Episodic Anger (>= 260 KPM for 3.2s -> 4.2s grumpy burst, 24..32s cooldown, 2.6x pet soothe)
        let kpm = input.current_kpm() as f32;
        if !cfg.enable_anger || self.is_scruff_dragging || self.dizzy_timer > 0.0 {
            self.fast_type_accum = 0.0;
            self.anger_burst_timer = 0.0;
            self.anger_cooldown = (self.anger_cooldown - dt).max(0.0);
            self.anger_intensity.target = 0.0;
        } else if self.anger_burst_timer > 0.0 {
            let soothe_mul =
                if self.pet_head_intensity > 0.25 || self.pet_body_intensity > 0.25 || kpm < 80.0 {
                    2.6
                } else {
                    1.0
                };
            self.anger_burst_timer = (self.anger_burst_timer - dt * soothe_mul).max(0.0);
            self.anger_intensity.target = (self.anger_burst_timer / 0.7).min(1.0);
        } else {
            if self.anger_cooldown > 0.0 {
                self.anger_cooldown = (self.anger_cooldown - dt).max(0.0);
                self.fast_type_accum = (self.fast_type_accum - dt * 1.2).max(0.0);
            } else if kpm >= 260.0 {
                let speed_factor = (0.75 + (kpm - 260.0) / 220.0).min(1.8);
                self.fast_type_accum += dt * speed_factor;
                if self.fast_type_accum >= 3.2 {
                    self.anger_burst_timer = 4.2;
                    let jitter = (((self.time * 13.0) as i32).rem_euclid(9) - 4) as f32;
                    self.anger_cooldown = 28.0 + jitter;
                    self.fast_type_accum = 0.0;
                }
            } else {
                self.fast_type_accum = (self.fast_type_accum - dt * 0.9).max(0.0);
            }
            self.anger_intensity.target = 0.0;
        }
        self.anger_intensity.step(dt, 70.0, 14.0);
        let anger = self.anger_intensity.value.clamp(0.0, 1.0);

        // 6. 2D Sliding Mousepad & Scroll Wheel Paw-Scrub (Video features!)
        let slide_target = cfg.handedness.mouse_slide_target(
            input.cursor_norm.x,
            input.cursor_norm.y,
            input.mouse_velocity,
        );
        self.mouse_slide.set_target(slide_target);
        self.mouse_slide.step(dt, 160.0, 18.0);
        self.mouse_press_left.step(dt, 400.0, 24.0);
        self.mouse_press_right.step(dt, 400.0, 24.0);
        self.mouse_press_middle.step(dt, 400.0, 24.0);

        if now - self.last_scroll_time > 0.18 {
            self.scroll_paw_offset.target = 0.0;
        }
        self.scroll_paw_offset.step(dt, 320.0, 20.0);
        self.scroll_glow = (self.scroll_glow - dt * 4.5).max(0.0);

        let live_mouse = cfg.handedness.mouse_base_center() + self.mouse_slide.point();

        // 7. 4-Limb NKRO Allocation + Cross-Side Borrow + Quick-Tap Linger + Cozy Tuck-Paw
        let mouse_recent = (now - input.last_mouse_move_time < 2.2)
            || (now - self.last_scroll_time < 2.0)
            || input.left_mouse_down
            || input.right_mouse_down
            || input.middle_mouse_down;
        let mouse_actively_used = (now - input.last_mouse_move_time < 0.75)
            || (now - self.last_scroll_time < 0.75)
            || input.left_mouse_down
            || input.right_mouse_down
            || input.middle_mouse_down;

        let mouse_is_viewer_left = cfg.handedness == DeskHandedness::RightHanded;

        let mut left_cands = Vec::new();
        let mut right_cands = Vec::new();
        for &k in ordered_keys {
            if k.prefers_viewer_left_paw() {
                left_cands.push(k);
            } else {
                right_cands.push(k);
            }
        }

        let mut left_key = left_cands.last().copied();
        let mut right_key = right_cands.last().copied();
        let mut foot_key: Option<PhysicalKey> = None;

        // Cross-side borrow when 2+ keys are pressed on one side and the opposite arm is free
        if left_key.is_none()
            && right_cands.len() >= 2
            && !(mouse_actively_used && mouse_is_viewer_left)
        {
            let mut sorted = right_cands.clone();
            sorted.sort_by(|&a, &b| {
                let ax =
                    KeyboardLayout::canvas_point_for_key(a, cfg.handedness, cfg.level_keyboard).x;
                let bx =
                    KeyboardLayout::canvas_point_for_key(b, cfg.handedness, cfg.level_keyboard).x;
                ax.total_cmp(&bx)
            });
            left_key = sorted.first().copied();
            right_key = sorted.last().copied();
        } else if right_key.is_none()
            && left_cands.len() >= 2
            && !(mouse_actively_used && !mouse_is_viewer_left)
        {
            let mut sorted = left_cands.clone();
            sorted.sort_by(|&a, &b| {
                let ax =
                    KeyboardLayout::canvas_point_for_key(a, cfg.handedness, cfg.level_keyboard).x;
                let bx =
                    KeyboardLayout::canvas_point_for_key(b, cfg.handedness, cfg.level_keyboard).x;
                ax.total_cmp(&bx)
            });
            left_key = sorted.first().copied();
            right_key = sorted.last().copied();
        }

        // 3rd-key Hind Foot NKRO Easter Egg
        if cfg.foot_easter_egg {
            if ordered_keys.len() >= 3 {
                foot_key = ordered_keys
                    .iter()
                    .copied()
                    .find(|&k| Some(k) != left_key && Some(k) != right_key);
            } else if mouse_actively_used
                && mouse_is_viewer_left
                && left_key.is_none()
                && right_cands.len() >= 2
            {
                foot_key = right_cands.iter().copied().find(|&k| Some(k) != right_key);
            } else if mouse_actively_used
                && !mouse_is_viewer_left
                && right_key.is_none()
                && left_cands.len() >= 2
            {
                foot_key = left_cands.iter().copied().find(|&k| Some(k) != left_key);
            }
        }

        // Quick-tap linger window (0.14s) so ultra-fast taps are always visible
        if self.recent_left_key.is_some() && now - self.recent_left_time >= TAP_HOLD_WINDOW_SECS {
            self.recent_left_key = None;
        }
        if self.recent_right_key.is_some() && now - self.recent_right_time >= TAP_HOLD_WINDOW_SECS {
            self.recent_right_key = None;
        }
        if left_key.is_none() {
            left_key = self.recent_left_key;
        }
        if right_key.is_none() {
            right_key = self.recent_right_key;
        }

        // 6b. Phase 5 Peripherals: Pen Tablet (nib + ink trail) & Gamepad (floating controller)
        let gamepad_layout = if !self.password_focused
            && cfg.gamepad_mode != GamepadMode::Off
            && input.is_gamepad_recent(now)
        {
            cfg.gamepad_mode
                .resolved_layout(input.gamepad_detected_layout)
        } else {
            None
        };
        self.gamepad.update(input.gamepad_input, gamepad_layout, dt);

        self.tablet_active = !self.gamepad.active
            && match cfg.tablet_mode {
                TabletMode::AlwaysOn => true,
                TabletMode::Auto => input.is_tablet_recent(now),
                TabletMode::Off => false,
            };

        if self.tablet_active {
            let flip_sign = if cfg.flip_horizontal { -1.0 } else { 1.0 };
            let mapped_nx = match cfg.handedness {
                DeskHandedness::RightHanded => 1.0 - input.cursor_norm.x,
                DeskHandedness::LeftHanded => input.cursor_norm.x,
            };
            let nib_target = tablet_quad_point(
                0.25 + mapped_nx * 0.64,
                0.16 + input.cursor_norm.y * 0.68,
                cfg.handedness,
            );
            self.tablet_nib.set_target(nib_target);
            self.tablet_nib.step(dt, 240.0, 20.0);
            self.tablet_pen_press.target = if input.left_mouse_down { 0.88 } else { 0.0 };
            self.tablet_pen_press.step(dt, 360.0, 22.0);
            self.tablet_pen_tilt.target =
                (input.mouse_velocity.x * 0.00018 * flip_sign).clamp(-0.22, 0.22);
            self.tablet_pen_tilt.step(dt, 120.0, 14.0);

            if self.tablet_pen_press.value > 0.15 {
                let nib = self.tablet_nib.point();
                let should_push = self
                    .tablet_trail
                    .last()
                    .is_none_or(|prev| prev.point.distance(nib) > 1.8);
                if should_push {
                    if self.tablet_trail.len() >= 28 {
                        self.tablet_trail.remove(0);
                    }
                    self.tablet_trail.push(TabletStrokePoint {
                        point: nib,
                        age: 0.0,
                    });
                }
            }
        } else {
            self.tablet_pen_press.target = 0.0;
            self.tablet_pen_press.step(dt, 300.0, 22.0);
        }
        self.tablet_trail.retain_mut(|pt| {
            pt.age += dt;
            pt.age < 0.72
        });

        let stylus_grip_target = {
            let base_ang = match cfg.handedness {
                DeskHandedness::RightHanded => STYLUS_BASE_ANGLE_RIGHT_HANDED,
                DeskHandedness::LeftHanded => STYLUS_BASE_ANGLE_LEFT_HANDED,
            };
            let ang = base_ang + self.tablet_pen_tilt.value;
            let nib = self.tablet_nib.point();
            Vec2::new(
                nib.x + ang.cos() * STYLUS_BARREL_GRIP_DISTANCE,
                nib.y + ang.sin() * STYLUS_BARREL_GRIP_DISTANCE,
            )
        };

        if scruff > 0.24 {
            let scruff_s = smooth01(scruff);
            let head_shift = match cfg.handedness {
                DeskHandedness::RightHanded => -17.0,
                DeskHandedness::LeftHanded => 17.0,
            };
            let lag = self.scruff_swing.value * -19.0;
            let bob = self.scruff_swing_y.value * 6.0;
            for (paw, rest, side, phase) in [
                (
                    &mut self.left_paw,
                    cfg.handedness.left_paw_rest(),
                    -1.0,
                    0.0,
                ),
                (
                    &mut self.right_paw,
                    cfg.handedness.right_paw_rest(),
                    1.0,
                    1.8,
                ),
            ] {
                let beat = self.time * 5.4 + phase;
                let wrist = seat
                    + Vec2::new(
                        head_shift + side * 27.0 + lag + beat.sin() * 5.5,
                        -19.0 + side * 1.8 + bob + beat.cos() * 1.8,
                    );
                paw.set_target(rest.lerp(wrist, scruff_s));
            }
            self.hind_foot.set_target(cfg.handedness.hind_foot_rest());
            self.hind_foot_active.target = 0.0;
            self.left_paw_active = true;
            self.right_paw_active = true;
            self.left_paw_on_mouse = false;
            self.right_paw_on_mouse = false;
            self.left_tuck_paw.target = 0.0;
            self.right_tuck_paw.target = 0.0;
        } else if self.gamepad.active && dizzy <= 0.35 && lie <= 0.45 {
            let board = GamepadBoard::new(&self.gamepad, self.time, seat.x);
            self.left_paw.set_target(board.paw_pos(
                &self.gamepad,
                true,
                self.gamepad.left_lift,
                seat.x,
                seat.y,
            ));
            self.right_paw.set_target(board.paw_pos(
                &self.gamepad,
                false,
                self.gamepad.right_lift,
                seat.x,
                seat.y,
            ));
            self.hind_foot.set_target(cfg.handedness.hind_foot_rest());
            self.hind_foot_active.target = 0.0;
            self.left_paw_active = self.gamepad.left_lift > 0.08;
            self.right_paw_active = self.gamepad.right_lift > 0.08;
            self.left_paw_on_mouse = false;
            self.right_paw_on_mouse = false;
            self.left_tuck_paw.target = 0.0;
            self.right_tuck_paw.target = 0.0;
        } else if dizzy > 0.35 || lie > 0.45 {
            self.left_paw.set_target(cfg.handedness.left_paw_rest());
            self.right_paw.set_target(cfg.handedness.right_paw_rest());
            self.hind_foot.set_target(cfg.handedness.hind_foot_rest());
            self.hind_foot_active.target = 0.0;
            self.left_paw_active = false;
            self.right_paw_active = false;
            self.left_paw_on_mouse = false;
            self.right_paw_on_mouse = false;
            self.left_tuck_paw.target = 0.0;
            self.right_tuck_paw.target = 0.0;
        } else {
            let left_mouse =
                mouse_is_viewer_left && left_key.is_none() && mouse_recent && self.sleepiness < 0.3;
            let right_mouse = !mouse_is_viewer_left
                && right_key.is_none()
                && mouse_recent
                && self.sleepiness < 0.3;

            if let Some(k) = left_key {
                self.left_paw
                    .set_target(KeyboardLayout::canvas_point_for_key(
                        k,
                        cfg.handedness,
                        cfg.level_keyboard,
                    ));
                self.left_paw_active = true;
                self.left_paw_on_mouse = false;
            } else if left_mouse {
                if self.tablet_active {
                    self.left_paw.set_target(stylus_grip_target);
                } else {
                    self.left_paw.set_target(Vec2::new(
                        live_mouse.x + 2.0,
                        live_mouse.y - 3.0 + self.scroll_paw_offset.value,
                    ));
                }
                self.left_paw_active = false;
                self.left_paw_on_mouse = true;
            } else {
                self.left_paw.set_target(cfg.handedness.left_paw_rest());
                self.left_paw_active = false;
                self.left_paw_on_mouse = false;
            }

            if let Some(k) = right_key {
                self.right_paw
                    .set_target(KeyboardLayout::canvas_point_for_key(
                        k,
                        cfg.handedness,
                        cfg.level_keyboard,
                    ));
                self.right_paw_active = true;
                self.right_paw_on_mouse = false;
            } else if right_mouse {
                if self.tablet_active {
                    self.right_paw.set_target(stylus_grip_target);
                } else {
                    self.right_paw.set_target(Vec2::new(
                        live_mouse.x - 2.0,
                        live_mouse.y - 3.0 + self.scroll_paw_offset.value,
                    ));
                }
                self.right_paw_active = false;
                self.right_paw_on_mouse = true;
            } else {
                self.right_paw.set_target(cfg.handedness.right_paw_rest());
                self.right_paw_active = false;
                self.right_paw_on_mouse = false;
            }

            // Cozy Tuck-Paw Pose (Video 00:01-00:03): idle opposite hand curls warmly against chest!
            self.left_tuck_paw.target = if cfg.cozy_tuck_paw
                && self.right_paw_active
                && !self.left_paw_active
                && !self.left_paw_on_mouse
            {
                1.0
            } else {
                0.0
            };
            self.right_tuck_paw.target = if cfg.cozy_tuck_paw
                && self.left_paw_active
                && !self.right_paw_active
                && !self.right_paw_on_mouse
            {
                1.0
            } else {
                0.0
            };

            if let Some(fk) = foot_key {
                self.hind_foot
                    .set_target(KeyboardLayout::canvas_point_for_key(
                        fk,
                        cfg.handedness,
                        cfg.level_keyboard,
                    ));
                self.hind_foot_active.target = 1.0;
            } else {
                self.hind_foot.set_target(cfg.handedness.hind_foot_rest());
                self.hind_foot_active.target = 0.0;
            }
        }

        // 4th-key Tail Typing Easter Egg (or 3rd-key when foot_easter_egg is off)
        let tail_only_trigger = !cfg.foot_easter_egg
            && (ordered_keys.len() >= 3
                || (mouse_actively_used
                    && ordered_keys.len() >= 2
                    && (left_key.is_none() || right_key.is_none())));
        let tail_active_now = cfg.tail_easter_egg
            && scruff <= 0.24
            && dizzy <= 0.35
            && lie <= 0.45
            && (active_keys.len() >= 4 || tail_only_trigger);
        self.tail_typing.target = if tail_active_now { 1.0 } else { 0.0 };
        self.tail_typing.step(dt, 180.0, 24.0);

        let tail_key = if self.tail_typing.target > 0.0 {
            ordered_keys
                .iter()
                .copied()
                .find(|&k| Some(k) != left_key && Some(k) != right_key && Some(k) != foot_key)
        } else {
            None
        };
        let mut tip_target = tail_key.map_or(Vec2::new(275.0, 196.0), |k| {
            KeyboardLayout::canvas_point_for_key(k, cfg.handedness, cfg.level_keyboard)
        });
        tip_target.y -= self.tail_typing.target * (1.0 + (self.time * 18.0).sin()) * 3.0;
        self.tail_tip.set_target(tip_target);
        self.tail_tip.step(dt, 280.0, 26.0);

        self.tail_flick_hold = (self.tail_flick_hold - dt).max(0.0);
        self.tail_flick_cooldown = (self.tail_flick_cooldown - dt).max(0.0);
        if self.tail_flick_hold <= 0.0 {
            self.tail_flick.set_target(Vec2::ZERO);
            self.tail_curl.target = 0.0;
            self.tail_agility.target = 0.0;
        }
        self.tail_flick.step(dt, 150.0, 12.0);
        self.tail_curl.step(dt, 135.0, 10.5);
        self.tail_agility.step(dt, 40.0, 10.0);

        self.left_paw.step(dt, 360.0, 24.0);
        self.right_paw.step(dt, 360.0, 24.0);
        self.left_tuck_paw.step(dt, 220.0, 20.0);
        self.right_tuck_paw.step(dt, 220.0, 20.0);
        self.hind_foot.step(dt, 320.0, 22.0);
        self.hind_foot_active.step(dt, 260.0, 22.0);

        // Keyboard RGB marquee sweep (0.42 -> 0.82 Hz boost across 3..7 held keys)
        if cfg.marquee_enabled {
            self.marquee_boost.target = ((active_keys.len() as f32 - 2.0) / 5.0).clamp(0.0, 1.0);
            self.marquee_boost.step(dt, 90.0, 20.0);
            self.marquee_phase = (self.marquee_phase
                + dt * (0.42 + 0.40 * self.marquee_boost.value))
                .rem_euclid(1.0);
        }

        // 8. Body lean, squash & ear motion
        let (target_shift_x, target_body_tilt) = if self.left_paw_on_mouse && !self.right_paw_active
        {
            (-10.5 + self.mouse_slide.x.value * 0.12, -0.075)
        } else if self.right_paw_on_mouse && !self.left_paw_active {
            (10.5 + self.mouse_slide.x.value * 0.12, 0.075)
        } else if self.left_paw_on_mouse && self.right_paw_active {
            (-3.0, (self.right_paw.x.value - seat.x) * 0.0008)
        } else if self.right_paw_on_mouse && self.left_paw_active {
            (3.0, (self.left_paw.x.value - seat.x) * 0.0008)
        } else if self.left_paw_active || self.right_paw_active {
            let lx = if self.left_paw_active {
                self.left_paw.x.value
            } else {
                seat.x
            };
            let rx = if self.right_paw_active {
                self.right_paw.x.value
            } else {
                seat.x
            };
            let avg_x = (lx + rx) * 0.5;
            ((avg_x - seat.x) * 0.14, (avg_x - seat.x) * 0.0011)
        } else {
            (0.0, 0.0)
        };

        self.body_shift_x.target = target_shift_x.clamp(-16.0, 16.0);
        self.body_tilt.target =
            target_body_tilt.clamp(-0.12, 0.12) + self.scruff_swing.value * scruff;
        self.body_squash.target = 1.0 - hunt * 0.11 + scruff * 0.16;
        let playful_idle = active_keys.is_empty()
            && now - last_any > 1.2
            && idle_sec < 38.0
            && self.sleepiness < 0.05
            && !self.password_focused
            && !self.gamepad.active
            && !self.tablet_active
            && !input.left_mouse_down
            && !input.right_mouse_down
            && !input.middle_mouse_down
            && hunt
                .max(scruff)
                .max(dizzy)
                .max(anger)
                .max(self.music_intensity)
                < 0.05;
        if playful_idle {
            self.idle_bounce_timer -= dt;
            if self.idle_bounce_timer <= 0.0 {
                self.bounce(2.6);
            }
        } else {
            self.idle_bounce_timer = 1.6;
        }
        self.head_offset_y.target = if self.left_paw_active || self.right_paw_active {
            3.5
        } else {
            self.sleepiness * 5.0 + hunt * 10.5
        } - scruff * 10.0;
        self.ear_fold.target = (self.pet_head_intensity * 0.7).max(self.pet_body_intensity * 0.45)
            + self.sleepiness * 0.48
            - hunt * 0.18
            + scruff * 0.35
            + anger * 0.45
            + dizzy * 0.35;
        self.ear_twitch.target = 0.0;

        self.body_shift_x.step(dt, 140.0, 18.0);
        self.body_tilt.step(dt, 140.0, 18.0);
        self.body_squash
            .step(dt, 205.0, 8.5 + 10.0 * self.sleepiness);
        self.head_offset_y.step(dt, 180.0, 19.0);
        self.ear_fold.step(dt, 120.0, 16.0);
        self.ear_twitch.step(dt, 320.0, 16.0);

        // 9. 2.5D Head Turning (Yaw + Pitch), Music Rhythm & Eye Gaze Tracking
        let typing_recently =
            !active_keys.is_empty() || (now - input.last_key_activity_time < 0.65);
        let mouse_moved_recently =
            (now - input.last_mouse_move_time < 1.2) || (now - self.last_scroll_time < 0.8);
        let eye_origin = Vec2::new(
            seat.x + self.body_shift_x.value,
            124.0 + self.head_offset_y.value,
        );

        let win_scale = (window_bounds.width / CANVAS_WIDTH).max(0.2);
        let has_rot = cfg.rotation_deg.abs() > 0.05;
        let rot_rad = cfg.rotation_deg.to_radians();
        let flip_sign = if cfg.flip_horizontal { -1.0 } else { 1.0 };

        let mut head_canvas_x = if cfg.flip_horizontal {
            CANVAS_WIDTH - eye_origin.x
        } else {
            eye_origin.x
        };
        let mut head_canvas_y = eye_origin.y;
        if has_rot {
            let fit = (1.0 - rot_rad.sin().abs() * 0.14).max(0.5);
            let dx = head_canvas_x - CANVAS_WIDTH * 0.5;
            let dy = head_canvas_y - CANVAS_HEIGHT * 0.5;
            let (sr, cr) = rot_rad.sin_cos();
            head_canvas_x = CANVAS_WIDTH * 0.5 + (dx * cr - dy * sr) * fit;
            head_canvas_y = CANVAS_HEIGHT * 0.5 + (dx * sr + dy * cr) * fit;
        }
        let head_screen_x = window_bounds.left + head_canvas_x * win_scale;
        let head_screen_y = window_bounds.top + head_canvas_y * win_scale;

        let raw_dx = cursor_px.0 as f32 - head_screen_x;
        let raw_dy = cursor_px.1 as f32 - head_screen_y;
        let (local_dx, local_dy) = if has_rot {
            let (sr, cr) = (-rot_rad).sin_cos();
            (raw_dx * cr - raw_dy * sr, raw_dx * sr + raw_dy * cr)
        } else {
            (raw_dx, raw_dy)
        };
        let cur_dx = (local_dx / 290.0) * flip_sign;
        let cur_dy = local_dy / 260.0;
        let cur_mag = cur_dx.hypot(cur_dy);
        let clamped_cur = cur_mag.min(1.0);
        let (cursor_nx, cursor_ny) = if cur_mag > 0.001 {
            (
                (cur_dx / cur_mag) * clamped_cur,
                (cur_dy / cur_mag) * clamped_cur,
            )
        } else {
            (0.0, 0.0)
        };

        let (look_x, look_y) = if self.gamepad.active {
            (
                (self.gamepad.x * 0.72 + self.gamepad.recoil_x * self.gamepad.recoil * 0.16)
                    .clamp(-0.9, 0.9),
                (0.28 + self.gamepad.y * 0.42).clamp(-0.4, 0.92),
            )
        } else if let Some(typed_pt) = self.last_typed_point
            && typing_recently
            && !mouse_moved_recently
        {
            (
                ((typed_pt.x - eye_origin.x) / 95.0).clamp(-0.85, 0.85),
                ((typed_pt.y - eye_origin.y) / 125.0).clamp(-0.3, 0.92),
            )
        } else if let Some(typed_pt) = self.last_typed_point
            && typing_recently
            && mouse_moved_recently
        {
            let kdx = ((typed_pt.x - eye_origin.x) / 95.0).clamp(-0.85, 0.85);
            (cursor_nx * 0.72 + kdx * 0.28, cursor_ny * 0.72 + 0.25)
        } else {
            (cursor_nx, cursor_ny)
        };

        // Music headphones & 112 BPM rhythm
        let want_music = if self.is_music_playing && cfg.auto_headphones_on_music {
            1.0
        } else {
            0.0
        };
        let music_rate = if want_music > self.music_intensity {
            3.2
        } else {
            2.0
        };
        self.music_intensity += (want_music - self.music_intensity) * (dt * music_rate).min(1.0);
        if self.music_intensity < 0.002 && want_music == 0.0 {
            self.music_intensity = 0.0;
        }
        if self.music_intensity > 0.005 {
            self.music_phase = (self.music_phase + dt * 5.86).rem_euclid(6283.18);
        }
        let music_rhythm = self.music_intensity
            * (1.0 - (self.sleepiness * 1.1).min(1.0))
            * (1.0 - (scruff * 1.2).min(1.0))
            * (1.0 - (dizzy * 1.4).min(1.0))
            * (1.0 - (anger * 0.8).min(1.0));
        let music_nod = self.music_phase.sin().abs() * 0.14 * music_rhythm;
        let music_sway = (self.music_phase * 0.5).sin() * 0.068 * music_rhythm;

        let drowsy = smoothstep(0.28, 0.70, self.sleepiness);
        self.head_yaw.target = look_x.clamp(-1.0, 1.0) * (1.0 - drowsy);
        self.head_pitch.target = lerpf(
            (look_y + music_nod).clamp(-1.0, 1.0),
            0.45 * self.sleepiness,
            drowsy,
        );
        let head_stiff = 88.0 + hunt * 75.0;
        let head_damp = 14.5 + hunt * 4.5;
        self.head_yaw.step(dt, head_stiff, head_damp);
        self.head_pitch.step(dt, head_stiff, head_damp);

        if now - self.last_pet_time > 0.28 {
            self.head_tilt.target = self.body_tilt.target * 0.45
                + self.head_yaw.value * (0.11 + hunt * 0.05)
                - self.head_yaw.value * self.head_pitch.value * 0.04
                + lie
                    * if cfg.handedness == DeskHandedness::RightHanded {
                        -0.24
                    } else {
                        0.24
                    }
                + music_sway;
        }
        self.head_tilt.step(dt, 130.0, 16.0);

        self.eye_gaze
            .set_target(Vec2::new(look_x * 0.88, look_y * 0.85));
        self.eye_gaze.step(dt, 210.0 + hunt * 80.0, 21.0);

        if self.hind_foot_active.value > 0.3 {
            self.pupil_scale.target = 1.24;
        } else if now - input.last_key_activity_time > 0.45
            && now - input.last_mouse_click_time > 0.45
        {
            self.pupil_scale.target = 1.0;
        }
        self.pupil_scale.step(dt, 150.0, 18.0);

        // 10. Natural blinking (paused when locked-on hunting or sleeping/petting)
        if self.is_blinking {
            self.blink_timer += dt;
            const BLINK_DUR: f32 = 0.14;
            if self.blink_timer >= BLINK_DUR {
                self.is_blinking = false;
                self.blink_progress = 0.0;
                self.next_blink_time = self.time + self.rng.range(2.6, 5.6);
            } else {
                self.blink_progress = ((self.blink_timer / BLINK_DUR) * std::f32::consts::PI).sin();
            }
        } else if self.time >= self.next_blink_time
            && self.sleepiness < 0.5
            && self.pet_head_intensity < 0.3
            && self.cozy_smile_intensity < 0.3
            && hunt < 0.35
        {
            self.is_blinking = true;
            self.blink_timer = 0.0;
        }

        // 11. Tail wag speed
        let kpm_boost = (kpm / 160.0).min(2.4);
        let pet_boost = self.pet_head_intensity.max(self.pet_body_intensity) * 1.4;
        let agility_boost = self.tail_agility.value.clamp(0.0, 1.0) * 3.2;
        let tail_speed = (1.85 + kpm_boost + pet_boost + hunt * 2.8 + anger * 3.5 + agility_boost
            - self.sleepiness * 1.1)
            .max(0.45);
        self.tail_phase =
            (self.tail_phase + dt * tail_speed).rem_euclid(std::f32::consts::TAU * 64.0);

        // 12. Keycap glow decay + hold fidelity
        let mut visual_active = HashSet::new();
        for &k in active_keys {
            visual_active.insert(k.visual_key());
        }
        self.key_glows.retain(|k, glow| {
            if visual_active.contains(k) {
                *glow = 1.0;
                true
            } else {
                *glow -= dt * 4.5;
                *glow > 0.01
            }
        });
        for vk in visual_active {
            self.key_glows.insert(vk, 1.0);
        }

        // 13. Floating pills (held keys/buttons stay pinned & highlighted until released!)
        self.pills.retain_mut(|p| {
            let held = !self.password_focused
                && (p.key.is_some_and(|k| active_keys.contains(&k))
                    || match p.mouse_btn {
                        Some(MouseButton::Left) => input.left_mouse_down,
                        Some(MouseButton::Right) => input.right_mouse_down,
                        Some(MouseButton::Middle) => input.middle_mouse_down,
                        None => false,
                    });
            if held {
                p.age = (p.age + dt).min(0.18);
                true
            } else {
                p.age += dt;
                p.pos.x += p.vel.x * dt;
                p.pos.y += p.vel.y * dt;
                p.vel.x *= (1.0 - dt * 2.4).max(0.0);
                p.vel.y *= (1.0 - dt * 1.6).max(0.0);
                p.age < p.lifetime
            }
        });

        // 14. Particles (Hearts, Sparkles, Sleep Z)
        self.particles.retain_mut(|pt| {
            pt.age += dt;
            let sway = if pt.kind == ParticleKind::Heart {
                (pt.age * 4.6 + pt.sway_phase).sin() * 9.0
            } else {
                0.0
            };
            pt.pos.x += (pt.vel.x + sway) * dt;
            pt.pos.y += pt.vel.y * dt;
            pt.age < pt.lifetime
        });
    }

    /// Exports an immutable `CatPose` snapshot consumed by `CatRenderer`.
    pub fn export_pose(&self, input: &InputState, cfg: &PhysicsConfig) -> CatPose {
        let mut floating_pills = Vec::with_capacity(self.pills.len());
        if !self.password_focused {
            for p in &self.pills {
                let held = p.key.is_some_and(|k| input.active_keys.contains(&k))
                    || match p.mouse_btn {
                        Some(MouseButton::Left) => input.left_mouse_down,
                        Some(MouseButton::Right) => input.right_mouse_down,
                        Some(MouseButton::Middle) => input.middle_mouse_down,
                        None => false,
                    };
                let scale = if p.age < 0.08 {
                    0.72 + (p.age / 0.08) * 0.38
                } else if p.age < 0.16 {
                    1.10 - ((p.age - 0.08) / 0.08) * 0.10
                } else {
                    1.0
                };
                let alpha = if held {
                    1.0
                } else if p.age > 0.78 {
                    (1.0 - (p.age - 0.78) / (p.lifetime - 0.78).max(0.01)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                floating_pills.push(FloatingPill {
                    label: p.label.clone(),
                    pos: p.pos,
                    scale,
                    alpha,
                    rotation: p.rotation,
                    highlighted: held || p.mouse_btn.is_some(),
                });
            }
        }

        let particles = self
            .particles
            .iter()
            .map(|pt| Particle {
                kind: pt.kind,
                pos: pt.pos,
                progress: (pt.age / pt.lifetime).clamp(0.0, 1.0),
            })
            .collect();

        CatPose {
            time: self.time,
            handedness: cfg.handedness,
            level_keyboard: cfg.level_keyboard,
            white_sticker_outline: cfg.white_sticker_outline,
            flip_horizontal: cfg.flip_horizontal,
            rotation_deg: cfg.rotation_deg,

            head_yaw: self.head_yaw.value,
            head_pitch: self.head_pitch.value,
            head_tilt: self.head_tilt.value,
            head_offset_y: self.head_offset_y.value,
            eye_gaze: self.eye_gaze.point(),
            pupil_scale: self.pupil_scale.value,
            blink_progress: self.blink_progress,

            ear_fold: self.ear_fold.value,
            ear_twitch: self.ear_twitch.value,

            body_shift_x: self.body_shift_x.value,
            body_tilt: self.body_tilt.value,
            body_squash: self.body_squash.value,

            hunt_intensity: self.hunt_intensity.value.clamp(0.0, 1.0),
            pet_head_intensity: self.pet_head_intensity,
            pet_body_intensity: self.pet_body_intensity,
            sleepiness: self.sleepiness,
            lie_intensity: self.lie_intensity.value.clamp(0.0, 1.0),
            yawn_amount: self.yawn_amount,
            anger_intensity: self.anger_intensity.value.clamp(0.0, 1.0),
            dizzy_intensity: self.dizzy_intensity.value.clamp(0.0, 1.0),
            dizzy_phase: self.dizzy_phase,
            scruff_dizzy_intensity: self.scruff_dizzy_intensity.value.clamp(0.0, 1.0),
            cozy_smile_intensity: self.cozy_smile_intensity,
            password_focused: self.password_focused,

            scruff_drag: self.scruff_drag.value.clamp(0.0, 1.0),
            scruff_swing: self.scruff_swing.value,
            scruff_swing_y: self.scruff_swing_y.value,
            scruff_tail_swing: self.scruff_tail_swing.value,
            scruff_startle: if self.is_scruff_dragging && self.scruff_hold_time < 0.25 {
                1.0 - self.scruff_hold_time / 0.25
            } else {
                0.0
            },

            music_intensity: self.music_intensity,
            music_phase: self.music_phase,

            tail_phase: self.tail_phase,
            tail_typing: self.tail_typing.value.clamp(0.0, 1.0),
            tail_tip_target: self.tail_tip.point(),
            tail_flick: self.tail_flick.point(),
            tail_curl: self.tail_curl.value,
            tail_agility: self.tail_agility.value.clamp(0.0, 1.0),

            left_paw: self.left_paw.point(),
            right_paw: self.right_paw.point(),
            left_paw_active: self.left_paw_active,
            right_paw_active: self.right_paw_active,
            left_paw_on_mouse: self.left_paw_on_mouse,
            right_paw_on_mouse: self.right_paw_on_mouse,
            left_paw_tuck: self.left_tuck_paw.value.clamp(0.0, 1.0),
            right_paw_tuck: self.right_tuck_paw.value.clamp(0.0, 1.0),
            hind_foot: self.hind_foot.point(),
            hind_foot_active: self.hind_foot_active.value.clamp(0.0, 1.0),

            mouse_slide: self.mouse_slide.point(),
            mouse_press_left: self.mouse_press_left.value.clamp(0.0, 1.0),
            mouse_press_right: self.mouse_press_right.value.clamp(0.0, 1.0),
            mouse_press_middle: self.mouse_press_middle.value.clamp(0.0, 1.0),
            scroll_wheel_phase: self.scroll_wheel_phase,
            scroll_glow: self.scroll_glow,
            scroll_paw_offset: self.scroll_paw_offset.value,

            tablet_active: self.tablet_active,
            tablet_nib: self.tablet_nib.point(),
            tablet_pen_press: self.tablet_pen_press.value.clamp(0.0, 1.0),
            tablet_pen_tilt: self.tablet_pen_tilt.value,
            tablet_trail: self.tablet_trail.clone(),

            gamepad: self.gamepad,

            key_glows: self.key_glows.clone(),
            marquee_enabled: cfg.marquee_enabled,
            marquee_phase: self.marquee_phase,

            floating_pills,
            particles,
        }
    }

    /// Adaptive Frame Pacing (`60 / 30 / 20 / 10 / 4 Hz`) matching `docs/DESIGN.md` §6.3.
    pub fn desired_frame_interval(
        &self,
        input: &InputState,
        visible: bool,
        dragging: bool,
        now: f64,
    ) -> f64 {
        if !visible {
            return 0.25; // 4 Hz when hidden / occluded
        }
        let active = !input.active_keys.is_empty()
            || input.left_mouse_down
            || input.right_mouse_down
            || input.middle_mouse_down
            || dragging
            || self.is_scruff_dragging
            || self.scruff_drag.value > 0.01
            || (self.body_squash.value - self.body_squash.target).abs() > 0.01
            || self.body_squash.velocity.abs() > 0.15
            || self.pet_head_intensity > 0.05
            || self.pet_body_intensity > 0.05
            || self.hunt_intensity.value > 0.05
            || self.dizzy_intensity.value > 0.05
            || self.scruff_dizzy_intensity.value > 0.05
            || self.anger_intensity.value > 0.05
            || self.yawn_amount > 0.02
            || self.cozy_smile_intensity > 0.02
            || self.scroll_glow > 0.02
            || !self.key_glows.is_empty()
            || !self.pills.is_empty()
            || self
                .particles
                .iter()
                .any(|p| p.kind != ParticleKind::SleepZ)
            || !self.tablet_trail.is_empty()
            || self.gamepad.active
            || (now - input.last_key_activity_time < 1.5)
            || (now - input.last_mouse_move_time < 1.5)
            || (now - input.last_mouse_click_time < 1.5)
            || (now - self.last_scroll_time < 1.5);
        if active {
            return 1.0 / 60.0; // 60 Hz active
        }
        if self.music_intensity > 0.01 || self.is_music_playing {
            return 1.0 / 30.0; // 30 Hz music rhythm
        }
        if self.lie_intensity.value >= 0.995 && self.sleepiness >= 0.98 {
            return 0.10; // 10 Hz once fully settled
        }
        if self.lie_intensity.value > 0.005 || self.sleepiness > 0.5 {
            return 1.0 / 30.0; // settling into the curl or unfolding
        }
        0.05 // 20 Hz awake idle
    }

    /// Returns `true` if every spring and intensity is finite (no NaN/Inf).
    pub fn is_sane(&self) -> bool {
        self.left_paw.is_finite()
            && self.right_paw.is_finite()
            && self.hind_foot.is_finite()
            && self.tail_tip.is_finite()
            && self.body_shift_x.is_finite()
            && self.body_tilt.is_finite()
            && self.body_squash.is_finite()
            && self.head_yaw.is_finite()
            && self.head_pitch.is_finite()
            && self.head_tilt.is_finite()
            && self.head_offset_y.is_finite()
            && self.eye_gaze.is_finite()
            && self.mouse_slide.is_finite()
            && self.scroll_paw_offset.is_finite()
            && self.scruff_drag.is_finite()
            && self.scruff_swing.is_finite()
            && self.time.is_finite()
            && self.sleepiness.is_finite()
    }

    fn heal_if_non_finite(&mut self, handedness: DeskHandedness) {
        if !self.is_sane() {
            let pets = self.total_pet_sessions;
            let milestone = self.last_cozy_milestone;
            *self = Self::new(handedness);
            self.total_pet_sessions = pets;
            self.last_cozy_milestone = milestone;
        }
    }

    fn spawn_key_pill(
        &mut self,
        label: &str,
        key: Option<PhysicalKey>,
        mouse_btn: Option<MouseButton>,
        pt: Vec2,
        now: f64,
    ) {
        if label.is_empty() {
            return;
        }
        if now - self.last_badge_time < 0.38 {
            self.badge_cascade = (self.badge_cascade + 1) % 6;
        } else {
            self.badge_cascade = 0;
        }
        self.last_badge_time = now;

        const SPREAD: [f32; 6] = [-10.0, 14.0, -22.0, 26.0, 2.0, 36.0];
        let dx = if mouse_btn.is_some() {
            0.0
        } else {
            SPREAD[self.badge_cascade] + self.rng.range(-3.0, 3.0)
        };
        let start_x = (pt.x + dx * 0.45).clamp(55.0, 315.0);
        let start_y = if mouse_btn.is_some() {
            pt.y
        } else {
            pt.y - 26.0 - ((self.badge_cascade % 2) as f32) * 8.0
        };
        let rot = if mouse_btn.is_some() {
            0.0
        } else {
            self.rng.range(-0.07, 0.07)
        };
        let vy = if mouse_btn.is_some() {
            -18.0
        } else {
            -36.0 - self.rng.range(0.0, 14.0)
        };

        self.pills.push(ActivePill {
            label: label.to_string(),
            key,
            mouse_btn,
            pos: Vec2::new(start_x, start_y),
            vel: Vec2::new(dx * 0.65, vy),
            age: 0.0,
            lifetime: 1.25,
            rotation: rot,
        });
        if self.pills.len() > 16 {
            let excess = self.pills.len() - 16;
            self.pills.drain(0..excess);
        }
    }

    fn push_particle(&mut self, pt: ActiveParticle) {
        if self.particles.len() >= 24 {
            self.particles.remove(0);
        }
        self.particles.push(pt);
    }
}
