use cat_character::DeskTheme;
use cat_input_state::{InputState, MouseButton};
use cat_physics::{CatPhysics, PhysicsConfig, RenderedPoseKey, Spring1D, WindowBounds};
use cat_renderer::ParticleKind;
use cat_rig::{
    DeskHandedness, GamepadInput, GamepadKey, GamepadLayout, GamepadMode, PhysicalKey, TabletMode,
    Vec2,
};

fn advance(
    phys: &mut CatPhysics,
    input: &InputState,
    cfg: &PhysicsConfig,
    now: &mut f64,
    seconds: f32,
    dt: f32,
) {
    let steps = (seconds / dt).round() as usize;
    let wb = WindowBounds::default();
    for _ in 0..steps {
        *now += dt as f64;
        phys.step(dt, input, cfg, wb, (180, 160), *now);
    }
}

#[test]
fn springs_snap_to_equilibrium_and_stay_stable_at_low_fps() {
    let mut s = Spring1D::new(0.0);
    s.target = 1.0;
    for _ in 0..300 {
        s.step(1.0 / 60.0, 260.0, 22.0);
    }
    assert_eq!(s.value, 1.0);
    assert_eq!(s.velocity, 0.0);
    assert!(!s.step(1.0 / 60.0, 260.0, 22.0));

    // Stiff springs (k = 400) inside CatPhysics must remain finite at slow 10 Hz (dt = 0.1s)
    let mut phys = CatPhysics::default();
    let input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut now = 1.0;
    phys.trigger_mouse_click(MouseButton::Left, true, false, &cfg, now);
    advance(&mut phys, &input, &cfg, &mut now, 1.5, 0.10);
    assert!(phys.is_sane());
    assert!((phys.mouse_press_left.value - 1.0).abs() < 0.05);
}

#[test]
fn four_limb_nkro_tuck_paw_and_left_handed_desk() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut ev = Vec::new();
    let mut now = 10.0;

    // 1 key on viewer-right side (A) -> right paw types, idle left paw tucks against chest!
    input.on_raw_key(
        PhysicalKey::A,
        1,
        true,
        0x1e,
        b'A' as u32,
        100,
        now,
        &mut ev,
    );
    phys.trigger_key_down(PhysicalKey::A, Some("A"), 1, &cfg, now);
    advance(&mut phys, &input, &cfg, &mut now, 0.4, 1.0 / 60.0);
    assert!(phys.right_paw_active);
    assert!(!phys.left_paw_active);
    assert!(phys.left_tuck_paw.value > 0.75);
    assert!(phys.right_tuck_paw.value < 0.1);

    // Add 2nd, 3rd, 4th held keys -> both paws + hind foot + tail typing activate!
    for (i, k) in [PhysicalKey::J, PhysicalKey::D, PhysicalKey::K]
        .into_iter()
        .enumerate()
    {
        input.on_raw_key(
            k,
            1,
            true,
            0x20 + i as u32,
            b'D' as u32,
            120 + i as u32,
            now,
            &mut ev,
        );
        phys.trigger_key_down(k, None, 2 + i as u64, &cfg, now);
    }
    advance(&mut phys, &input, &cfg, &mut now, 0.45, 1.0 / 60.0);
    assert!(phys.left_paw_active && phys.right_paw_active);
    assert!(phys.hind_foot_active.value > 0.7);
    assert!(phys.tail_typing.value > 0.7);
    assert!(phys.pupil_scale.value > 1.15);

    // True Left-Handed desk puts mouse on viewer-right paw (right_paw_on_mouse)
    let mut lh_cfg = PhysicsConfig {
        handedness: DeskHandedness::LeftHanded,
        ..PhysicsConfig::default()
    };
    let mut lh_phys = CatPhysics::new(DeskHandedness::LeftHanded);
    let mut lh_input = InputState::new();
    let mut t = 20.0;
    lh_input.on_raw_mouse_delta(10.0, 0.0, t);
    lh_phys.step(
        1.0 / 60.0,
        &lh_input,
        &lh_cfg,
        WindowBounds::default(),
        (500, 300),
        t,
    );
    assert!(lh_phys.right_paw_on_mouse);
    assert!(!lh_phys.left_paw_on_mouse);
    lh_cfg.handedness = DeskHandedness::RightHanded;
    t += 0.016;
    lh_phys.step(
        1.0 / 60.0,
        &lh_input,
        &lh_cfg,
        WindowBounds::default(),
        (500, 300),
        t,
    );
    assert!(lh_phys.left_paw_on_mouse);
}

#[test]
fn scroll_wheel_scrubs_paw_and_decays_cleanly() {
    let mut phys = CatPhysics::default();
    let input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut now = 5.0;

    phys.trigger_scroll(1.0, now);
    assert!(phys.scroll_glow > 0.9);
    assert!(phys.scroll_wheel_phase > 0.6);
    advance(&mut phys, &input, &cfg, &mut now, 0.08, 1.0 / 60.0);
    assert!(phys.scroll_paw_offset.value < -1.5);

    // After 0.5s with no further scrolling, paw offset settles back to 0 and glow fades
    advance(&mut phys, &input, &cfg, &mut now, 0.65, 1.0 / 60.0);
    assert!(phys.scroll_paw_offset.value.abs() < 0.15);
    assert!(phys.scroll_glow < 0.05);
}

#[test]
fn hunting_boba_eyes_and_mouse_shake_dizzy_collapse() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut now = 1.0;

    // Sustained > 1500 px/s mouse shake -> hunt ramps up quickly
    input.mouse_velocity = Vec2::new(2600.0, 0.0);
    input.last_mouse_move_time = now;
    advance(&mut phys, &input, &cfg, &mut now, 1.2, 1.0 / 60.0);
    assert!(phys.hunt_intensity.value > 0.7);
    assert!(phys.body_squash.value < 0.94);

    // Keep shaking past 6.8s (pre-dizzy warning around ~8.4s) and past 10.0s (full dizzy collapse)
    advance(&mut phys, &input, &cfg, &mut now, 7.8, 1.0 / 60.0);
    assert!(phys.dizzy_intensity.value > 0.15 && phys.dizzy_intensity.value < 0.55);
    advance(&mut phys, &input, &cfg, &mut now, 3.0, 1.0 / 60.0);
    assert!(phys.dizzy_intensity.value > 0.85);

    // Always Hunt keeps hunt = 1.0 without triggering dizzy
    let ah_cfg = PhysicsConfig {
        always_hunt: true,
        ..PhysicsConfig::default()
    };
    let mut ah_phys = CatPhysics::default();
    let mut t = 1.0;
    advance(&mut ah_phys, &input, &ah_cfg, &mut t, 12.0, 1.0 / 60.0);
    assert!(ah_phys.hunt_intensity.value > 0.95);
    assert!(ah_phys.dizzy_intensity.value < 0.05);
}

#[test]
fn episodic_anger_triggers_at_high_kpm_and_petting_soothes_faster() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut ev = Vec::new();
    let mut now = 1.0;

    // Feed 50 rapid keystrokes within 1s => 300 KPM (>= 260 KPM threshold)
    for i in 0..50 {
        let k = if i % 2 == 0 {
            PhysicalKey::F
        } else {
            PhysicalKey::J
        };
        input.on_raw_key(k, 1, true, 0x21, b'F' as u32, i * 10, now, &mut ev);
        input.on_raw_key(
            k,
            1,
            false,
            0x21,
            b'F' as u32,
            i * 10 + 4,
            now + 0.004,
            &mut ev,
        );
        now += 0.01;
    }
    assert!(input.current_kpm() >= 260);

    // Hold brisk KPM for 4.2s to trigger episodic anger burst
    advance(&mut phys, &input, &cfg, &mut now, 4.2, 1.0 / 60.0);
    assert!(phys.anger_intensity.value > 0.5);

    // Petting Maru's head increments pet sessions, spawns hearts, and soothes anger rapidly!
    let mut petted_session = false;
    for _ in 0..12 {
        if phys.register_pet_stroke(Vec2::new(184.0, 120.0), 10.0, true, &cfg, now) {
            petted_session = true;
        }
        advance(&mut phys, &input, &cfg, &mut now, 0.15, 1.0 / 60.0);
    }
    assert!(petted_session);
    assert_eq!(phys.total_pet_sessions, 1);
    let pose = phys.export_pose(&input, &cfg);
    assert!(pose.particles.iter().any(|p| p.kind == ParticleKind::Heart));
    assert!(phys.anger_intensity.value < 0.25);
}

#[test]
fn idle_yawn_sleep_lie_and_password_privacy_override() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut now = 93.0;
    input.last_key_activity_time = 50.0;
    input.last_mouse_move_time = 50.0;

    // At 43s idle -> yawning starts!
    advance(&mut phys, &input, &cfg, &mut now, 0.8, 1.0 / 30.0);
    assert!(phys.yawn_amount > 0.5);

    // At 82s idle -> fully sleeping & lying down with SleepZ particles
    now = 132.0;
    advance(&mut phys, &input, &cfg, &mut now, 3.5, 1.0 / 20.0);
    assert!(phys.sleepiness > 0.85);
    assert!(phys.lie_intensity.value > 0.6);
    assert_eq!(phys.desired_frame_interval(&input, true, false, now), 0.10);

    // Password privacy guard (Red-Line #9) clears pills/glows and blocks typing visualization
    let mut ev = Vec::new();
    input.on_raw_key(
        PhysicalKey::E,
        1,
        true,
        0x12,
        b'E' as u32,
        100,
        now,
        &mut ev,
    );
    phys.trigger_key_down(PhysicalKey::E, Some("E"), 1, &cfg, now);
    assert!(!phys.key_glows.is_empty());

    phys.set_password_focused(true);
    assert!(phys.key_glows.is_empty());
    phys.trigger_key_down(PhysicalKey::P, Some("P"), 2, &cfg, now);
    assert!(phys.key_glows.is_empty());
    let pose = phys.export_pose(&input, &cfg);
    assert!(pose.password_focused);
    assert!(pose.is_happy_closed_eyes());
    assert!(pose.floating_pills.is_empty());
}

#[test]
fn scruff_drag_shake_dizzy_and_pose_dirty_skip_and_nan_healing() {
    let mut phys = CatPhysics::default();
    let input = InputState::new();
    let cfg = PhysicsConfig::default();
    let theme = DeskTheme::cozy_cream_lime();
    let mut now = 10.0;

    // Alternating sharp drag reversals trigger scruff-shake dizzy
    for i in 0..95 {
        let dx = if (i / 6) % 2 == 0 { 26.0 } else { -26.0 };
        phys.set_dragging(true, dx, 0.0);
        now += 1.0 / 60.0;
        phys.step(
            1.0 / 60.0,
            &input,
            &cfg,
            WindowBounds::default(),
            (180, 160),
            now,
        );
    }
    assert!(phys.scruff_drag.value > 0.9);
    assert!(phys.scruff_dizzy_intensity.value > 0.25);

    // Drop landing bounce
    phys.set_dragging(false, 0.0, 0.0);
    assert!(phys.body_squash.velocity < -1.0);

    // Identical pose produces identical RenderedPoseKey (dirty-skip)
    let pose = phys.export_pose(&input, &cfg);
    let k1 = RenderedPoseKey::from_frame(720, 640, &pose, &theme);
    let k2 = RenderedPoseKey::from_frame(720, 640, &pose, &theme);
    assert_eq!(k1, k2);

    // Adaptive FPS checks (4 Hz hidden, 30 Hz music, 20 Hz idle awake)
    assert_eq!(phys.desired_frame_interval(&input, false, false, now), 0.25);
    let mut calm = CatPhysics::default();
    calm.is_music_playing = true;
    assert!((calm.desired_frame_interval(&input, true, false, 100.0) - (1.0 / 30.0)).abs() < 1e-6);
    calm.is_music_playing = false;
    assert_eq!(
        calm.desired_frame_interval(&input, true, false, 100.0),
        0.05
    );

    // NaN self-healing preserves total_pet_sessions
    phys.total_pet_sessions = 42;
    phys.head_yaw.value = f32::NAN;
    assert!(!phys.is_sane());
    phys.step(
        1.0 / 60.0,
        &input,
        &cfg,
        WindowBounds::default(),
        (180, 160),
        now + 0.016,
    );
    assert!(phys.is_sane());
    assert_eq!(phys.total_pet_sessions, 42);
}

#[test]
fn pen_tablet_mode_tracks_nib_draws_ink_trail_and_decays_cleanly() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig {
        tablet_mode: TabletMode::Auto,
        ..PhysicsConfig::default()
    };
    let mut now = 10.0;

    // Auto mode stays inactive with no tablet attached
    advance(&mut phys, &input, &cfg, &mut now, 0.1, 1.0 / 60.0);
    assert!(!phys.tablet_active);

    // Simulate external graphics tablet stylus pen press & stroke across screen
    input.on_tablet_pen_activity(now);
    input.left_mouse_down = true;
    for i in 0..24 {
        now += 1.0 / 60.0;
        let t = i as f32 / 24.0;
        input.cursor_norm = Vec2::new(0.2 + 0.6 * t, 0.3 + 0.35 * (t * 4.0).sin().abs());
        input.last_mouse_move_time = now;
        phys.step(
            1.0 / 60.0,
            &input,
            &cfg,
            WindowBounds::default(),
            (400 + i * 12, 300),
            now,
        );
    }
    assert!(phys.tablet_active);
    assert!(phys.tablet_pen_press.value > 0.7);
    assert!(
        phys.tablet_trail.len() >= 4,
        "expected glowing ink trail points, got {}",
        phys.tablet_trail.len()
    );
    assert!(phys.left_paw_on_mouse);
    assert!(!phys.left_paw_active);

    // After lifting stylus and letting trail age > 0.75s, ink fades out completely
    input.left_mouse_down = false;
    advance(&mut phys, &input, &cfg, &mut now, 0.9, 1.0 / 60.0);
    assert!(phys.tablet_trail.is_empty());
    assert!(phys.tablet_pen_press.value < 0.05);
}

#[test]
fn gamepad_mode_activates_controller_wakes_maru_and_suppresses_tablet() {
    let mut phys = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig {
        gamepad_mode: GamepadMode::Auto,
        tablet_mode: TabletMode::AlwaysOn,
        ..PhysicsConfig::default()
    };
    let mut now = 140.0;
    phys.sleepiness = 1.0;

    // Attach PlayStation controller with stick tilt + Cross button pressed
    let gp_in = GamepadInput {
        keys: GamepadKey::South.bit() | GamepadKey::Rb.bit(),
        x: 0.75,
        y: -0.45,
        lt: 0.0,
        rt: 0.8,
    };
    input.set_gamepad_state(true, GamepadLayout::PlayStation, gp_in, now);
    advance(&mut phys, &input, &cfg, &mut now, 0.35, 1.0 / 60.0);

    assert!(phys.gamepad.active);
    assert_eq!(phys.gamepad.layout, GamepadLayout::PlayStation);
    assert!(
        !phys.tablet_active,
        "gamepad should take precedence over tablet"
    );
    assert!(
        phys.sleepiness < 0.1,
        "gamepad activity should wake sleeping Maru"
    );
    assert!(phys.left_paw_active && phys.right_paw_active);
    assert!(phys.gamepad.x > 0.3);
    assert!((phys.desired_frame_interval(&input, true, false, now) - (1.0 / 60.0)).abs() < 1e-6);

    // Pose key distinguishes active gamepad states
    let theme = DeskTheme::cozy_cream_lime();
    let pose_a = phys.export_pose(&input, &cfg);
    let key_a = RenderedPoseKey::from_frame(720, 640, &pose_a, &theme);
    input.set_gamepad_state(
        true,
        GamepadLayout::PlayStation,
        GamepadInput {
            keys: GamepadKey::North.bit(),
            x: -0.75,
            y: 0.45,
            lt: 0.9,
            rt: 0.0,
        },
        now,
    );
    advance(&mut phys, &input, &cfg, &mut now, 0.2, 1.0 / 60.0);
    let pose_b = phys.export_pose(&input, &cfg);
    let key_b = RenderedPoseKey::from_frame(720, 640, &pose_b, &theme);
    assert_ne!(key_a, key_b);
}
