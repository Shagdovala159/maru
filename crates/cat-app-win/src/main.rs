#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cat_character::CatCharacterSpec;
use cat_input_state::{InputEvent, InputState, MouseButton};
use cat_platform_win::{AppConfig, OverlayDelegate, RunOptions, layout_key_badge, run_overlay_app};
use cat_renderer::{CatPose, CatRenderer, FloatingPill, Particle, ParticleKind};
use cat_rig::{DeskHandedness, KeyboardLayout, PhysicalKey, Vec2};
use std::collections::HashMap;
use tiny_skia::Pixmap;

fn load_system_bold_font() -> Option<Vec<u8>> {
    let candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ];
    for p in candidates {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(bytes);
        }
    }
    None
}

#[derive(Debug, Clone)]
struct ActivePill {
    label: String,
    key: Option<PhysicalKey>,
    mouse_btn: Option<MouseButton>,
    origin: Vec2,
    age: f32,
    rotation: f32,
}

#[derive(Debug, Clone, Copy)]
struct ActiveParticle {
    kind: ParticleKind,
    pos: Vec2,
    age: f32,
    duration: f32,
}

/// Phase 2 interactive Maru companion driver (replaced by full `cat-physics` in Phase 3).
struct LiveMaruApp {
    spec: CatCharacterSpec,
    renderer: CatRenderer,
    pose: CatPose,

    // Smooth kinematic trackers
    key_linger: HashMap<PhysicalKey, f64>,
    scroll_paw_target: f32,
    scroll_paw_vel: f32,
    last_scroll_time: f64,

    // Drag pendulum
    dragging: bool,
    drag_swing_vel: f32,
    drag_swing_y_vel: f32,
    drag_tail_vel: f32,

    // Petting & blinking
    last_pet_time: f64,
    pet_accum: f32,
    blink_timer: f32,
    blink_phase: f32,

    // Pills & particles
    pills: Vec<ActivePill>,
    particles: Vec<ActiveParticle>,
}

impl LiveMaruApp {
    fn new() -> Self {
        let font = load_system_bold_font();
        Self {
            spec: CatCharacterSpec::maru(),
            renderer: CatRenderer::new(font.as_deref()),
            pose: CatPose::default(),
            key_linger: HashMap::new(),
            scroll_paw_target: 0.0,
            scroll_paw_vel: 0.0,
            last_scroll_time: -100.0,
            dragging: false,
            drag_swing_vel: 0.0,
            drag_swing_y_vel: 0.0,
            drag_tail_vel: 0.0,
            last_pet_time: -100.0,
            pet_accum: 0.0,
            blink_timer: 2.8,
            blink_phase: 0.0,
            pills: Vec::new(),
            particles: Vec::new(),
        }
    }

    fn spawn_key_pill(&mut self, key: PhysicalKey, scan: u32, cfg: &AppConfig) {
        if !cfg.show_key_pills {
            return;
        }
        let label = layout_key_badge(key, scan);
        if label.is_empty() {
            return;
        }
        let anchor = KeyboardLayout::canvas_point_for_key(key, cfg.handedness, cfg.level_keyboard);
        let jitter = ((self.pills.len() as f32 * 1.73).sin()) * 6.0;
        let rot = ((self.pills.len() as f32 * 2.31).cos()) * 0.05;
        if self.pills.len() >= 16 {
            self.pills.remove(0);
        }
        self.pills.push(ActivePill {
            label,
            key: Some(key),
            mouse_btn: None,
            origin: anchor + Vec2::new(jitter, -30.0),
            age: 0.0,
            rotation: rot,
        });
    }

    fn spawn_mouse_pill(&mut self, button: MouseButton, cfg: &AppConfig) {
        if !cfg.show_mouse_pills {
            return;
        }
        let (label, dx) = match button {
            MouseButton::Left => ("Left", -26.0),
            MouseButton::Right => ("Right", 26.0),
            MouseButton::Middle => ("Mid", 0.0),
        };
        // Replace an existing pill for the same button so rapid clicks stay crisp
        self.pills.retain(|p| p.mouse_btn != Some(button));
        if self.pills.len() >= 16 {
            self.pills.remove(0);
        }
        self.pills.push(ActivePill {
            label: label.to_string(),
            key: None,
            mouse_btn: Some(button),
            origin: Vec2::new(172.0 + dx, 50.0),
            age: 0.0,
            rotation: 0.0,
        });
    }
}

#[inline]
fn exp_smooth(cur: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let alpha = 1.0 - (-rate * dt).exp();
    cur + (target - cur) * alpha
}

#[inline]
fn exp_smooth_vec2(cur: Vec2, target: Vec2, rate: f32, dt: f32) -> Vec2 {
    let alpha = 1.0 - (-rate * dt).exp();
    cur.lerp(target, alpha)
}

impl OverlayDelegate for LiveMaruApp {
    fn character_spec(&self) -> &CatCharacterSpec {
        &self.spec
    }

    fn current_pose(&self) -> &CatPose {
        &self.pose
    }

    fn on_config_changed(&mut self, cfg: &AppConfig) {
        self.pose.handedness = cfg.handedness;
        self.pose.level_keyboard = cfg.level_keyboard;
        self.pose.marquee_enabled = cfg.marquee_enabled;
        self.pose.white_sticker_outline = cfg.white_sticker_outline;
        self.pose.flip_horizontal = cfg.flip_horizontal;
        self.pose.rotation_deg = cfg.rotation_deg;
    }

    fn on_input_events(
        &mut self,
        events: &[InputEvent],
        _input: &InputState,
        cfg: &AppConfig,
        now: f64,
    ) {
        for &ev in events {
            match ev {
                InputEvent::KeyDown { key, scan, .. } => {
                    self.key_linger.insert(key, now + 0.14);
                    self.pose.key_glows.insert(key, 1.0);
                    self.pose.pupil_scale = 1.14;
                    self.pose.body_squash = (self.pose.body_squash - 0.04).max(0.92);
                    self.spawn_key_pill(key, scan, cfg);
                }
                InputEvent::KeyUp { .. } => {}
                InputEvent::MouseButton {
                    button,
                    down,
                    silent,
                } => {
                    if down && !silent {
                        self.pose.pupil_scale = 1.10;
                        match button {
                            MouseButton::Left => {
                                self.pose.mouse_press_left = self.pose.mouse_press_left.max(0.45);
                            }
                            MouseButton::Right => {
                                self.pose.mouse_press_right = self.pose.mouse_press_right.max(0.45);
                            }
                            MouseButton::Middle => {
                                self.pose.mouse_press_middle =
                                    self.pose.mouse_press_middle.max(0.45);
                            }
                        }
                        self.spawn_mouse_pill(button, cfg);
                    }
                }
                InputEvent::Scroll { delta_notches } => {
                    self.pose.scroll_wheel_phase += delta_notches * 0.65;
                    self.pose.scroll_glow = 1.0;
                    self.scroll_paw_target =
                        (self.scroll_paw_target - delta_notches * 3.8).clamp(-5.5, 5.5);
                    self.last_scroll_time = now;
                }
            }
        }
    }

    fn on_drag_state(&mut self, dragging: bool, local_dx: f32, local_dy: f32) {
        self.dragging = dragging;
        if dragging {
            self.drag_swing_vel = (self.drag_swing_vel - local_dx * 0.09).clamp(-10.0, 10.0);
            self.drag_swing_y_vel = (self.drag_swing_y_vel - local_dy * 0.06).clamp(-6.0, 6.0);
            self.drag_tail_vel = (self.drag_tail_vel - local_dx * 0.12).clamp(-12.0, 12.0);
        }
    }

    fn on_head_pet_stroke(&mut self, canvas_pt: Vec2, dist: f32, now: f64) {
        self.last_pet_time = now;
        self.pet_accum += dist;
        if self.pet_accum >= 42.0 {
            self.pet_accum = 0.0;
            if self.particles.len() < 12 {
                self.particles.push(ActiveParticle {
                    kind: ParticleKind::Heart,
                    pos: canvas_pt + Vec2::new(0.0, -18.0),
                    age: 0.0,
                    duration: 1.25,
                });
            }
        }
    }

    fn step(&mut self, dt: f32, input: &InputState, cfg: &AppConfig, now: f64) {
        self.pose.time += dt;
        self.pose.handedness = cfg.handedness;
        self.pose.level_keyboard = cfg.level_keyboard;
        self.pose.marquee_enabled = cfg.marquee_enabled;
        self.pose.white_sticker_outline = cfg.white_sticker_outline;
        self.pose.flip_horizontal = cfg.flip_horizontal;
        self.pose.rotation_deg = cfg.rotation_deg;
        self.pose.tail_phase += dt * 1.45;

        if cfg.marquee_enabled {
            let held = input.active_keys.len();
            let hz = if held >= 3 {
                0.42 + ((held.min(7) - 2) as f32) * 0.08
            } else {
                0.42
            };
            self.pose.marquee_phase = (self.pose.marquee_phase + dt * hz).fract();
        }

        // 1. Key glows + quick-tap linger
        self.key_linger
            .retain(|k, &mut until| input.active_keys.contains(k) || now < until);
        for &k in &input.active_keys {
            self.pose.key_glows.insert(k, 1.0);
        }
        self.pose.key_glows.retain(|k, glow| {
            if input.active_keys.contains(k) || self.key_linger.contains_key(k) {
                *glow = 1.0;
                true
            } else {
                *glow = (*glow - dt * 5.8).max(0.0);
                *glow > 0.02
            }
        });

        // 2. 2D sliding mousepad + split L/R clicks + scroll wheel paw follow
        let slide_target = cfg.handedness.mouse_slide_target(
            input.cursor_norm.x,
            input.cursor_norm.y,
            input.mouse_velocity,
        );
        self.pose.mouse_slide = exp_smooth_vec2(self.pose.mouse_slide, slide_target, 14.0, dt);

        self.pose.mouse_press_left = exp_smooth(
            self.pose.mouse_press_left,
            if input.left_mouse_down { 1.0 } else { 0.0 },
            28.0,
            dt,
        );
        self.pose.mouse_press_right = exp_smooth(
            self.pose.mouse_press_right,
            if input.right_mouse_down { 1.0 } else { 0.0 },
            28.0,
            dt,
        );
        self.pose.mouse_press_middle = exp_smooth(
            self.pose.mouse_press_middle,
            if input.middle_mouse_down { 1.0 } else { 0.0 },
            28.0,
            dt,
        );

        if now - self.last_scroll_time > 0.18 {
            self.scroll_paw_target = 0.0;
        }
        let scroll_accel = (self.scroll_paw_target - self.pose.scroll_paw_offset) * 320.0
            - self.scroll_paw_vel * 20.0;
        self.scroll_paw_vel += scroll_accel * dt;
        self.pose.scroll_paw_offset =
            (self.pose.scroll_paw_offset + self.scroll_paw_vel * dt).clamp(-6.0, 6.0);
        self.pose.scroll_glow = (self.pose.scroll_glow - dt * 4.5).max(0.0);

        // 3. Limb allocation (2 front paws + 3rd hind paw + 4th tail + cozy tuck-paw)
        let mouse_recent = input.left_mouse_down
            || input.right_mouse_down
            || input.middle_mouse_down
            || (now - input.last_mouse_move_time < 0.75)
            || (now - self.last_scroll_time < 0.65);

        let mut active_list: Vec<PhysicalKey> = input.pressed_order.clone();
        for (&k, &until) in &self.key_linger {
            if now < until && !active_list.contains(&k) {
                active_list.push(k);
            }
        }

        let mouse_is_viewer_left = cfg.handedness == DeskHandedness::RightHanded;
        let mut left_key: Option<PhysicalKey> = None;
        let mut right_key: Option<PhysicalKey> = None;
        let mut hind_key: Option<PhysicalKey> = None;
        let mut tail_key: Option<PhysicalKey> = None;

        for &k in &active_list {
            let want_left = k.prefers_viewer_left_paw();
            if want_left {
                if left_key.is_none() && !(mouse_recent && mouse_is_viewer_left) {
                    left_key = Some(k);
                } else if right_key.is_none() && !(mouse_recent && !mouse_is_viewer_left) {
                    right_key = Some(k);
                } else if hind_key.is_none() {
                    hind_key = Some(k);
                } else if tail_key.is_none() {
                    tail_key = Some(k);
                }
            } else if right_key.is_none() && !(mouse_recent && !mouse_is_viewer_left) {
                right_key = Some(k);
            } else if left_key.is_none() && !(mouse_recent && mouse_is_viewer_left) {
                left_key = Some(k);
            } else if hind_key.is_none() {
                hind_key = Some(k);
            } else if tail_key.is_none() {
                tail_key = Some(k);
            }
        }

        let live_mouse = self.pose.live_mouse_center();
        let left_on_mouse = mouse_recent && mouse_is_viewer_left && left_key.is_none();
        let right_on_mouse = mouse_recent && !mouse_is_viewer_left && right_key.is_none();

        let left_target = if let Some(k) = left_key {
            KeyboardLayout::canvas_point_for_key(k, cfg.handedness, cfg.level_keyboard)
        } else if left_on_mouse {
            live_mouse + Vec2::new(2.0, -3.0 + self.pose.scroll_paw_offset)
        } else {
            cfg.handedness.left_paw_rest()
        };
        let right_target = if let Some(k) = right_key {
            KeyboardLayout::canvas_point_for_key(k, cfg.handedness, cfg.level_keyboard)
        } else if right_on_mouse {
            live_mouse + Vec2::new(-2.0, -3.0 + self.pose.scroll_paw_offset)
        } else {
            cfg.handedness.right_paw_rest()
        };

        self.pose.left_paw = exp_smooth_vec2(self.pose.left_paw, left_target, 26.0, dt);
        self.pose.right_paw = exp_smooth_vec2(self.pose.right_paw, right_target, 26.0, dt);
        self.pose.left_paw_active = left_key.is_some();
        self.pose.right_paw_active = right_key.is_some();
        self.pose.left_paw_on_mouse = left_on_mouse;
        self.pose.right_paw_on_mouse = right_on_mouse;

        // Cozy Tuck-Paw Pose when 1 hand types and the other hand is idle
        let left_tuck_t =
            if cfg.cozy_tuck_paw && right_key.is_some() && left_key.is_none() && !left_on_mouse {
                1.0
            } else {
                0.0
            };
        let right_tuck_t =
            if cfg.cozy_tuck_paw && left_key.is_some() && right_key.is_none() && !right_on_mouse {
                1.0
            } else {
                0.0
            };
        self.pose.left_paw_tuck = exp_smooth(self.pose.left_paw_tuck, left_tuck_t, 16.0, dt);
        self.pose.right_paw_tuck = exp_smooth(self.pose.right_paw_tuck, right_tuck_t, 16.0, dt);

        // 3rd-key hind foot & 4th-key tail typing
        if let Some(k) = hind_key {
            let pt = KeyboardLayout::canvas_point_for_key(k, cfg.handedness, cfg.level_keyboard);
            self.pose.hind_foot = exp_smooth_vec2(self.pose.hind_foot, pt, 24.0, dt);
            self.pose.hind_foot_active = exp_smooth(self.pose.hind_foot_active, 1.0, 20.0, dt);
        } else {
            self.pose.hind_foot = exp_smooth_vec2(
                self.pose.hind_foot,
                cfg.handedness.hind_foot_rest(),
                18.0,
                dt,
            );
            self.pose.hind_foot_active = exp_smooth(self.pose.hind_foot_active, 0.0, 18.0, dt);
        }
        if let Some(k) = tail_key {
            let pt = KeyboardLayout::canvas_point_for_key(k, cfg.handedness, cfg.level_keyboard);
            self.pose.tail_tip_target = exp_smooth_vec2(self.pose.tail_tip_target, pt, 22.0, dt);
            self.pose.tail_typing = exp_smooth(self.pose.tail_typing, 1.0, 18.0, dt);
        } else {
            self.pose.tail_typing = exp_smooth(self.pose.tail_typing, 0.0, 16.0, dt);
        }

        // 4. 2.5D head/eye tracking & body lean
        let seat = cfg.handedness.seat_anchor();
        let (look_x, look_y, lean_x) = if let Some(&last_k) = active_list.last() {
            let kp =
                KeyboardLayout::canvas_point_for_key(last_k, cfg.handedness, cfg.level_keyboard);
            let lx = ((kp.x - seat.x) / 95.0).clamp(-0.9, 0.9);
            let ly = ((kp.y - 165.0) / 140.0).clamp(-0.35, 0.72);
            (lx, ly, ((kp.x - seat.x) * 0.09).clamp(-10.0, 10.0))
        } else if mouse_recent {
            let lx = ((live_mouse.x - seat.x) / 115.0).clamp(-0.95, 0.95);
            let ly = ((live_mouse.y - 175.0) / 150.0).clamp(-0.3, 0.65);
            let lean = if mouse_is_viewer_left { -10.5 } else { 10.5 };
            (lx, ly, lean)
        } else {
            let lx = ((0.5 - input.cursor_norm.x) * 0.75).clamp(-0.65, 0.65);
            let ly = ((input.cursor_norm.y - 0.5) * 0.45).clamp(-0.35, 0.40);
            (lx, ly, 0.0)
        };

        self.pose.head_yaw = exp_smooth(self.pose.head_yaw, look_x, 12.0, dt);
        self.pose.head_pitch = exp_smooth(self.pose.head_pitch, look_y, 12.0, dt);
        self.pose.head_tilt = exp_smooth(self.pose.head_tilt, look_x * 0.14, 12.0, dt);
        self.pose.head_offset_y = exp_smooth(
            self.pose.head_offset_y,
            if !active_list.is_empty() { 3.2 } else { 0.0 },
            14.0,
            dt,
        );
        self.pose.eye_gaze = exp_smooth_vec2(
            self.pose.eye_gaze,
            Vec2::new(look_x * 0.88, look_y * 0.85),
            18.0,
            dt,
        );
        self.pose.body_shift_x = exp_smooth(self.pose.body_shift_x, lean_x, 11.0, dt);
        self.pose.body_tilt = exp_smooth(self.pose.body_tilt, lean_x * 0.0068, 11.0, dt);
        self.pose.body_squash = exp_smooth(self.pose.body_squash, 1.0, 16.0, dt);
        self.pose.pupil_scale = exp_smooth(self.pose.pupil_scale, 1.0, 12.0, dt);

        // 5. Petting happy closed eyes + yellow hearts
        let pet_active = now - self.last_pet_time < 0.35;
        self.pose.pet_head_intensity = exp_smooth(
            self.pose.pet_head_intensity,
            if pet_active { 1.0 } else { 0.0 },
            10.0,
            dt,
        );
        self.pose.ear_fold = exp_smooth(
            self.pose.ear_fold,
            if self.dragging {
                0.30
            } else if pet_active {
                0.65
            } else {
                0.0
            },
            11.0,
            dt,
        );

        // 6. Natural blinking
        if self.blink_phase > 0.0 {
            self.blink_phase += dt * 7.0;
            if self.blink_phase >= 2.0 {
                self.blink_phase = 0.0;
                self.pose.blink_progress = 0.0;
            } else {
                self.pose.blink_progress = if self.blink_phase <= 1.0 {
                    self.blink_phase
                } else {
                    2.0 - self.blink_phase
                };
            }
        } else {
            self.blink_timer -= dt;
            if self.blink_timer <= 0.0 {
                self.blink_phase = 0.01;
                self.blink_timer = 3.2 + ((self.pose.time * 1.37).sin().abs()) * 2.4;
            }
        }

        // 7. Scruff-drag underdamped pendulum (Red-Line #2)
        self.pose.scruff_drag = exp_smooth(
            self.pose.scruff_drag,
            if self.dragging { 1.0 } else { 0.0 },
            16.0,
            dt,
        );
        let ax = -self.pose.scruff_swing * 92.0 - self.drag_swing_vel * 7.4;
        self.drag_swing_vel += ax * dt;
        self.pose.scruff_swing =
            (self.pose.scruff_swing + self.drag_swing_vel * dt).clamp(-1.0, 1.0);

        let ay = -self.pose.scruff_swing_y * 108.0 - self.drag_swing_y_vel * 8.4;
        self.drag_swing_y_vel += ay * dt;
        self.pose.scruff_swing_y =
            (self.pose.scruff_swing_y + self.drag_swing_y_vel * dt).clamp(-0.8, 0.8);

        let at = -self.pose.scruff_tail_swing * 58.0 - self.drag_tail_vel * 5.2;
        self.drag_tail_vel += at * dt;
        self.pose.scruff_tail_swing =
            (self.pose.scruff_tail_swing + self.drag_tail_vel * dt).clamp(-1.2, 1.2);

        // 8. Update floating pills (held keys remain alive & highlighted!)
        self.pills.retain_mut(|p| {
            let held = p.key.is_some_and(|k| input.active_keys.contains(&k))
                || match p.mouse_btn {
                    Some(MouseButton::Left) => input.left_mouse_down,
                    Some(MouseButton::Right) => input.right_mouse_down,
                    Some(MouseButton::Middle) => input.middle_mouse_down,
                    None => false,
                };
            if held {
                p.age = p.age.min(0.22);
                true
            } else {
                p.age += dt;
                p.age < 1.15
            }
        });
        self.pose.floating_pills.clear();
        for p in &self.pills {
            let held = p.key.is_some_and(|k| input.active_keys.contains(&k))
                || match p.mouse_btn {
                    Some(MouseButton::Left) => input.left_mouse_down,
                    Some(MouseButton::Right) => input.right_mouse_down,
                    Some(MouseButton::Middle) => input.middle_mouse_down,
                    None => false,
                };
            let pop = if p.age < 0.08 {
                0.72 + (p.age / 0.08) * 0.38
            } else if p.age < 0.16 {
                1.10 - ((p.age - 0.08) / 0.08) * 0.10
            } else {
                1.0
            };
            let alpha = if held {
                1.0
            } else if p.age > 0.72 {
                (1.0 - (p.age - 0.72) / 0.43).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let float_y = if held { -4.0 } else { -p.age * 22.0 };
            self.pose.floating_pills.push(FloatingPill {
                label: p.label.clone(),
                pos: p.origin + Vec2::new(0.0, float_y),
                scale: pop,
                alpha,
                rotation: p.rotation,
                highlighted: held || p.mouse_btn.is_some(),
            });
        }

        // 9. Update particles
        self.particles.retain_mut(|pt| {
            pt.age += dt;
            pt.age < pt.duration
        });
        self.pose.particles.clear();
        for pt in &self.particles {
            let progress = (pt.age / pt.duration).clamp(0.0, 1.0);
            let sway = (pt.age * 5.0).sin() * 5.0;
            self.pose.particles.push(Particle {
                kind: pt.kind,
                pos: pt.pos + Vec2::new(sway, -pt.age * 24.0),
                progress,
            });
        }
    }

    fn desired_frame_interval(
        &self,
        input: &InputState,
        visible: bool,
        dragging: bool,
        now: f64,
    ) -> f64 {
        if !visible {
            return 0.25; // 4 Hz when hidden
        }
        let active = !input.active_keys.is_empty()
            || input.left_mouse_down
            || input.right_mouse_down
            || input.middle_mouse_down
            || dragging
            || !self.pills.is_empty()
            || !self.particles.is_empty()
            || !self.pose.key_glows.is_empty()
            || self.pose.scruff_drag > 0.02
            || self.pose.pet_head_intensity > 0.05
            || self.pose.scroll_glow > 0.02
            || (now - input.last_key_activity_time < 1.5)
            || (now - input.last_mouse_move_time < 1.5)
            || (now - input.last_mouse_click_time < 1.5);
        if active {
            1.0 / 60.0 // 60 Hz when active
        } else {
            1.0 / 20.0 // 20 Hz gentle idle breathing & tail sway
        }
    }

    fn render_frame(&mut self, cfg: &AppConfig, pixmap: &mut Pixmap) {
        self.renderer
            .render(&self.pose, &self.spec, &cfg.theme, None, pixmap);
    }
}

fn parse_run_options() -> RunOptions {
    let mut opts = RunOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--takeover" {
            opts.takeover = true;
        } else if arg == "--smoke-exit"
            && let Some(secs_str) = args.next()
            && let Ok(secs) = secs_str.parse::<f64>()
        {
            opts.smoke_exit_secs = Some(secs.clamp(0.1, 30.0));
        }
    }
    opts
}

fn main() {
    let opts = parse_run_options();
    let app = Box::new(LiveMaruApp::new());
    let code = run_overlay_app(app, opts);
    if code != 0 {
        std::process::exit(code);
    }
}
