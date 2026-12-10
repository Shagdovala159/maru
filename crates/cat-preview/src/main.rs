use cat_character::{CatCharacterSpec, DeskTheme};
use cat_input_state::InputState;
use cat_physics::{CatPhysics, PhysicsConfig, WindowBounds};
use cat_renderer::{CatPose, CatRenderer, FloatingPill, Particle, ParticleKind, TabletStrokePoint};
use cat_rig::{
    DeskHandedness, GamepadBoard, GamepadInput, GamepadKey, GamepadLayout, GamepadPose,
    KeyboardLayout, PhysicalKey, Vec2, tablet_quad_point,
};
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::time::Instant;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

fn load_system_bold_font() -> Option<Vec<u8>> {
    let candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/Library/Fonts/Arial Bold.ttf",
    ];
    for p in candidates {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(bytes);
        }
    }
    None
}

fn save_pixmap_png(pixmap: &Pixmap, path: &PathBuf) {
    let file = File::create(path).expect("create output png");
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, pixmap.width(), pixmap.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("write png header");

    // Un-premultiply tiny-skia premultiplied RGBA -> straight RGBA for PNG
    let mut straight = Vec::with_capacity((pixmap.width() * pixmap.height() * 4) as usize);
    for px in pixmap.pixels() {
        let a = px.alpha();
        if a == 0 {
            straight.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            straight.extend_from_slice(&[px.red(), px.green(), px.blue(), 255]);
        } else {
            let af = a as f32 / 255.0;
            let r = (px.red() as f32 / af).round().clamp(0.0, 255.0) as u8;
            let g = (px.green() as f32 / af).round().clamp(0.0, 255.0) as u8;
            let b = (px.blue() as f32 / af).round().clamp(0.0, 255.0) as u8;
            straight.extend_from_slice(&[r, g, b, a]);
        }
    }
    writer
        .write_image_data(&straight)
        .expect("write png pixels");
}

fn build_6_poses() -> Vec<(&'static str, CatPose, DeskTheme)> {
    // 1. Idle (Default Sakura Plum Gradient, blank minimalist keycaps)
    let mut p_idle = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_idle.tail_phase = 0.6;
    let t_idle = DeskTheme::sakura_plum_gradient();

    // 2. Typing + Hold + Legends ON + Cozy Tuck-Paw
    let mut p_type = CatPose::with_handedness(DeskHandedness::RightHanded);
    let key_e =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::E, DeskHandedness::RightHanded, true);
    let key_sp =
        KeyboardLayout::canvas_point_for_key(PhysicalKey::Space, DeskHandedness::RightHanded, true);
    p_type.right_paw = key_e;
    p_type.right_paw_active = true;
    p_type.left_paw_tuck = 0.95;
    p_type.head_yaw = 0.35;
    p_type.head_pitch = 0.38;
    p_type.head_tilt = 0.08;
    p_type.head_offset_y = 3.5;
    p_type.eye_gaze = Vec2::new(0.42, 0.55);
    p_type.body_shift_x = 5.0;
    p_type.body_tilt = 0.04;
    p_type.body_squash = 0.96;
    p_type.key_glows.insert(PhysicalKey::E, 1.0);
    p_type.key_glows.insert(PhysicalKey::Space, 0.85);
    p_type.floating_pills.push(FloatingPill {
        label: "E".into(),
        pos: key_e + Vec2::new(8.0, -34.0),
        scale: 1.0,
        alpha: 1.0,
        rotation: 0.04,
        highlighted: false,
    });
    p_type.floating_pills.push(FloatingPill {
        label: "space".into(),
        pos: key_sp + Vec2::new(-8.0, -26.0),
        scale: 1.0,
        alpha: 1.0,
        rotation: -0.02,
        highlighted: true,
    });
    let mut t_type = DeskTheme::sakura_plum_gradient();
    t_type.show_keycap_legends = true;

    // 3. Mouse Sliding + Left Click Lighting + Scroll Wheel Paw Scrub
    let mut p_mouse = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_mouse.mouse_slide = Vec2::new(-10.0, 5.0);
    p_mouse.mouse_press_left = 1.0;
    p_mouse.scroll_glow = 0.95;
    p_mouse.scroll_wheel_phase = 0.35;
    p_mouse.scroll_paw_offset = -3.2;
    let m_center = p_mouse.live_mouse_center();
    p_mouse.left_paw = m_center + Vec2::new(2.0, -3.0);
    p_mouse.left_paw_on_mouse = true;
    p_mouse.body_shift_x = -11.0;
    p_mouse.body_tilt = -0.075;
    p_mouse.head_yaw = -0.52;
    p_mouse.head_pitch = 0.32;
    p_mouse.head_tilt = -0.09;
    p_mouse.eye_gaze = Vec2::new(-0.55, 0.45);
    p_mouse.floating_pills.push(FloatingPill {
        label: "Left".into(),
        pos: Vec2::new(146.0, 48.0),
        scale: 1.0,
        alpha: 1.0,
        rotation: 0.0,
        highlighted: true,
    });
    p_mouse.floating_pills.push(FloatingPill {
        label: "Right".into(),
        pos: Vec2::new(198.0, 48.0),
        scale: 1.0,
        alpha: 0.92,
        rotation: 0.0,
        highlighted: false,
    });
    let mut t_mouse = DeskTheme::cozy_cream_lime();
    t_mouse.show_keycap_legends = true;

    // 4. Hunting Boba Eyes + True Left-Handed Mode + Pastel Mint Recolor!
    let mut p_hunt = CatPose::with_handedness(DeskHandedness::LeftHanded);
    p_hunt.hunt_intensity = 1.0;
    p_hunt.mouse_slide = Vec2::new(10.0, -4.0);
    p_hunt.mouse_press_right = 0.9;
    let lh_mouse = p_hunt.live_mouse_center();
    p_hunt.right_paw = lh_mouse + Vec2::new(-2.0, -3.0);
    p_hunt.right_paw_on_mouse = true;
    p_hunt.body_shift_x = 10.0;
    p_hunt.body_tilt = 0.07;
    p_hunt.body_squash = 0.89;
    p_hunt.head_offset_y = 9.5;
    p_hunt.head_yaw = 0.48;
    p_hunt.head_pitch = 0.14;
    p_hunt.ear_fold = -0.18;
    p_hunt.eye_gaze = Vec2::new(0.55, 0.25);
    p_hunt.tail_phase = 1.6;
    let t_hunt = DeskTheme::pastel_mint();

    // 5. Petting Happy Closed Eyes + Hearts 💛 + Midnight Navy Theme
    let mut p_pet = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_pet.pet_head_intensity = 0.95;
    p_pet.ear_fold = 0.62;
    p_pet.head_tilt = 0.08;
    p_pet.head_offset_y = 4.0;
    p_pet.particles = vec![
        Particle {
            kind: ParticleKind::Heart,
            pos: Vec2::new(146.0, 70.0),
            progress: 0.48,
        },
        Particle {
            kind: ParticleKind::Heart,
            pos: Vec2::new(220.0, 62.0),
            progress: 0.62,
        },
        Particle {
            kind: ParticleKind::Heart,
            pos: Vec2::new(186.0, 48.0),
            progress: 0.35,
        },
        Particle {
            kind: ParticleKind::Sparkle,
            pos: Vec2::new(128.0, 96.0),
            progress: 0.50,
        },
        Particle {
            kind: ParticleKind::Sparkle,
            pos: Vec2::new(242.0, 90.0),
            progress: 0.42,
        },
    ];
    let t_pet = DeskTheme::midnight_navy();

    // 6. Suspended pose with the music headphones attached to the head.
    let (mut p_drag, _) = lift_frames().pop().expect("lifted pose");
    p_drag.music_intensity = 1.0;
    p_drag.music_phase = 1.1;
    p_drag.ear_fold = 0.30;
    let mut t_drag = DeskTheme::cozy_cream_lime();
    t_drag.show_keycap_legends = true;

    vec![
        ("1. Idle (Blank Keycaps)", p_idle, t_idle),
        ("2. Typing + Hold + Legends + Tuck Paw", p_type, t_type),
        ("3. Sliding Mouse + L/R + Scroll Follow", p_mouse, t_mouse),
        ("4. Hunting Boba + Left-Handed + Mint", p_hunt, t_hunt),
        ("5. Petting Happy + Hearts + Navy", p_pet, t_pet),
        ("6. Scruff Drag + Music Headphones", p_drag, t_drag),
    ]
}

fn build_phase5_poses() -> Vec<(&'static str, CatPose, DeskTheme, Option<Color>)> {
    let warm_bg = Some(Color::from_rgba8(0xF5, 0xF1, 0xE8, 0xFF));
    let green_bg = Some(Color::from_rgba8(0x00, 0xFF, 0x00, 0xFF));

    // 1. Music Headphones + Pulsing LEDs + Floating Musical Notes + Cozy Rhythm
    let mut p_music = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_music.music_intensity = 1.0;
    p_music.music_phase = 0.9;
    p_music.head_tilt = 0.14;
    p_music.head_offset_y = -2.4;
    p_music.tail_phase = 1.1;
    p_music.cozy_smile_intensity = 0.85;
    let t_music = DeskTheme::cozy_cream_lime();

    // 2. Pen Tablet Mode + Glowing Ink Trail + Held Stylus
    let mut p_tablet = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_tablet.tablet_active = true;
    p_tablet.tablet_pen_press = 1.0;
    p_tablet.tablet_pen_tilt = 0.24;
    for (u, v, age) in [
        (0.22_f32, 0.68_f32, 0.58_f32),
        (0.32, 0.42, 0.46),
        (0.44, 0.58, 0.34),
        (0.56, 0.34, 0.20),
        (0.68, 0.48, 0.10),
        (0.76, 0.38, 0.02),
    ] {
        p_tablet.tablet_trail.push(TabletStrokePoint {
            point: tablet_quad_point(u, v, DeskHandedness::RightHanded),
            age,
        });
    }
    let nib = tablet_quad_point(0.76, 0.38, DeskHandedness::RightHanded);
    p_tablet.tablet_nib = nib;
    p_tablet.left_paw = nib + Vec2::new(-12.0, -14.0);
    p_tablet.left_paw_active = false;
    p_tablet.left_paw_on_mouse = true;
    p_tablet.right_paw_tuck = 0.9;
    p_tablet.head_yaw = -0.35;
    p_tablet.head_pitch = 0.28;
    p_tablet.eye_gaze = Vec2::new(-0.4, 0.45);
    let mut t_tablet = DeskTheme::pastel_mint();
    t_tablet.show_keycap_legends = true;

    // 3. Gamepad Mode (Xbox) + 3-Coil Helical Tail + Animated Thumbstick & Triggers
    let mut p_xbox = CatPose::with_handedness(DeskHandedness::RightHanded);
    let mut gp_xbox = GamepadPose::default();
    let xbox_in = GamepadInput {
        keys: GamepadKey::South.bit() | GamepadKey::Rb.bit() | GamepadKey::Left.bit(),
        x: -0.68,
        y: -0.40,
        lt: 0.25,
        rt: 0.92,
    };
    for _ in 0..14 {
        gp_xbox.update(xbox_in, Some(GamepadLayout::Xbox), 1.0 / 60.0);
    }
    let seat_r = DeskHandedness::RightHanded.seat_anchor();
    let board_xbox = GamepadBoard::new(&gp_xbox, 0.4, seat_r.x);
    p_xbox.time = 0.4;
    p_xbox.left_paw = board_xbox.paw_pos(&gp_xbox, true, gp_xbox.left_lift, seat_r.x, seat_r.y);
    p_xbox.right_paw = board_xbox.paw_pos(&gp_xbox, false, gp_xbox.right_lift, seat_r.x, seat_r.y);
    p_xbox.left_paw_active = true;
    p_xbox.right_paw_active = true;
    p_xbox.gamepad = gp_xbox;
    p_xbox.head_yaw = -0.22;
    p_xbox.head_pitch = 0.25;
    p_xbox.eye_gaze = Vec2::new(-0.35, 0.35);
    let t_xbox = DeskTheme::midnight_navy();

    // 4. OBS Green Screen (#00FF00) + PlayStation Controller + Headphones + White Sticker Outline
    let mut p_obs = CatPose::with_handedness(DeskHandedness::RightHanded);
    p_obs.time = 0.8;
    p_obs.music_intensity = 1.0;
    p_obs.music_phase = 2.2;
    p_obs.white_sticker_outline = true;
    let mut gp_ps = GamepadPose::default();
    let ps_in = GamepadInput {
        keys: GamepadKey::East.bit() | GamepadKey::North.bit() | GamepadKey::Lb.bit(),
        x: 0.62,
        y: 0.30,
        lt: 0.85,
        rt: 0.0,
    };
    for _ in 0..14 {
        gp_ps.update(ps_in, Some(GamepadLayout::PlayStation), 1.0 / 60.0);
    }
    let board_ps = GamepadBoard::new(&gp_ps, p_obs.time, seat_r.x);
    p_obs.left_paw = board_ps.paw_pos(&gp_ps, true, gp_ps.left_lift, seat_r.x, seat_r.y);
    p_obs.right_paw = board_ps.paw_pos(&gp_ps, false, gp_ps.right_lift, seat_r.x, seat_r.y);
    p_obs.left_paw_active = true;
    p_obs.right_paw_active = true;
    p_obs.gamepad = gp_ps;
    let t_obs = DeskTheme::cozy_cream_lime();

    vec![
        (
            "1. Music Headphones + Floating Notes",
            p_music,
            t_music,
            warm_bg,
        ),
        (
            "2. Pen Tablet + Ink Trail + Stylus",
            p_tablet,
            t_tablet,
            warm_bg,
        ),
        (
            "3. Gamepad Xbox + 3-Coil Helical Tail",
            p_xbox,
            t_xbox,
            warm_bg,
        ),
        (
            "4. OBS Green Screen (#00FF00) + PS Pad",
            p_obs,
            t_obs,
            green_bg,
        ),
    ]
}

/// Capture the normal idle state machine at the same cadence as the desktop overlay.
fn sleep_frames() -> Vec<(CatPose, f64)> {
    let mut physics = CatPhysics::default();
    let cfg = PhysicsConfig::default();
    let mut input = InputState::new();
    input.last_mouse_move_time = 0.0;
    let mut now = 0.0;
    let mut frames = Vec::new();
    while now < 84.0 {
        let dt = physics.desired_frame_interval(&input, true, false, now);
        if now >= 67.0 {
            frames.push((physics.export_pose(&input, &cfg), dt));
        }
        now += dt;
        physics.step(
            dt as f32,
            &input,
            &cfg,
            WindowBounds::default(),
            (180, 160),
            now,
        );
    }

    frames
}

fn bounce_frames() -> Vec<(CatPose, f64)> {
    let mut physics = CatPhysics::default();
    let mut input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut frames = Vec::new();
    let mut events = Vec::new();
    for tick in 0..282 {
        let now = tick as f64 / 60.0;
        // One idle hop, then a single tap followed by a quick pair.
        for (start, key, scan, vk) in [
            (152, PhysicalKey::A, 0x1e, b'A'),
            (207, PhysicalKey::J, 0x24, b'J'),
            (225, PhysicalKey::A, 0x1e, b'A'),
        ] {
            if tick != start && tick != start + 8 {
                continue;
            }
            let down = tick == start;
            input.on_raw_key(
                key,
                1,
                down,
                scan,
                vk.into(),
                (now * 1000.0) as u32,
                now,
                &mut events,
            );
            if down {
                physics.trigger_key_down(key, None, input.total_keystrokes_today, &cfg, now);
            }
        }
        physics.step(
            1.0 / 60.0,
            &input,
            &cfg,
            WindowBounds::default(),
            (180, 160),
            now,
        );
        if tick % 2 == 0 {
            frames.push((physics.export_pose(&input, &cfg), 1.0 / 30.0));
        }
    }
    frames
}

fn lift_frames() -> Vec<(CatPose, f64)> {
    let mut physics = CatPhysics::default();
    let input = InputState::new();
    let cfg = PhysicsConfig::default();
    let mut frames = Vec::new();
    let dt = 1.0 / 60.0;
    for tick in 0..318 {
        let held = !(199..238).contains(&tick);
        let dx = match tick {
            65..95 => 7.0,
            95..128 => -7.0,
            249..267 => 4.5,
            _ => 0.0,
        };
        physics.set_dragging(held, dx, dx * -0.28);
        physics.step(
            dt,
            &input,
            &cfg,
            WindowBounds::default(),
            (178, 119),
            f64::from(tick) / 60.0,
        );
        if tick >= 30 && tick % 2 == 0 {
            frames.push((physics.export_pose(&input, &cfg), 1.0 / 30.0));
        }
    }
    frames
}

fn render_animation(
    renderer: &mut CatRenderer,
    spec: &CatCharacterSpec,
    out_dir: &std::path::Path,
    name: &str,
    frames: Vec<(CatPose, f64)>,
    plays: u32,
) {
    let out = File::create(out_dir.join(format!("{name}.apng"))).expect("create animation");
    let mut encoder = png::Encoder::new(BufWriter::new(out), 360, 320);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Default);
    encoder
        .set_animated(frames.len() as u32, plays)
        .expect("animation frames");
    let mut writer = encoder.write_header().expect("animation header");
    let theme = DeskTheme::sakura_plum_gradient();
    let bg = Some(Color::from_rgba8(245, 241, 232, 255));
    let mut frame = Pixmap::new(360, 320).unwrap();
    for (pose, dt) in frames {
        renderer.render(&pose, spec, &theme, bg, &mut frame);
        writer
            .set_frame_delay((dt * 600.0).round() as u16, 600)
            .expect("frame delay");
        writer
            .write_image_data(frame.data())
            .expect("animation frame");
    }
    writer.finish().expect("finish animation");
    save_pixmap_png(&frame, &out_dir.join(format!("{name}.png")));
}

fn main() {
    let spec = CatCharacterSpec::maru();
    let font_bytes = load_system_bold_font();
    let mut renderer = CatRenderer::new(font_bytes.as_deref());

    let out_dir = PathBuf::from("preview_out");
    std::fs::create_dir_all(&out_dir).expect("create preview_out");
    match std::env::args().nth(1).as_deref() {
        Some("--lift") => {
            return render_animation(
                &mut renderer,
                &spec,
                &out_dir,
                "maru_lift",
                lift_frames(),
                0,
            );
        }
        Some("--sleep") => {
            return render_animation(
                &mut renderer,
                &spec,
                &out_dir,
                "maru_sleep",
                sleep_frames(),
                1,
            );
        }
        Some("--bounce") => {
            return render_animation(
                &mut renderer,
                &spec,
                &out_dir,
                "maru_bounce",
                bounce_frames(),
                0,
            );
        }
        _ => {}
    }

    let scale = 2.0_f32; // 720x640 per panel
    let cell_w = (360.0 * scale) as u32;
    let cell_h = (320.0 * scale) as u32;
    let bg = Color::from_rgba8(0xF5, 0xF1, 0xE8, 0xFF);

    let poses = build_6_poses();
    let mut sheet = Pixmap::new(cell_w * 3, cell_h * 2).expect("sheet pixmap");
    sheet.fill(bg);

    for (idx, (name, pose, theme)) in poses.iter().enumerate() {
        let pm = renderer.render_to_pixmap(pose, &spec, theme, scale, Some(bg));
        let single_path = out_dir.join(format!("pose_{}.png", idx + 1));
        save_pixmap_png(&pm, &single_path);

        let col = (idx % 3) as i32;
        let row = (idx / 3) as i32;
        sheet.draw_pixmap(
            col * cell_w as i32,
            row * cell_h as i32,
            pm.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        println!("Rendered panel {}: {name}", idx + 1);
    }

    let sheet_path = out_dir.join("maru_6pose_preview.png");
    save_pixmap_png(&sheet, &sheet_path);
    println!("Saved 6-pose sheet: {}", sheet_path.display());

    // Phase 5 visual showcase sheet (2x2 grid: Music, Pen Tablet, Gamepad Xbox, OBS Green Screen)
    let p5_poses = build_phase5_poses();
    let mut p5_sheet = Pixmap::new(cell_w * 2, cell_h * 2).expect("phase5 sheet pixmap");
    p5_sheet.fill(bg);
    for (idx, (name, pose, theme, panel_bg)) in p5_poses.iter().enumerate() {
        let pm = renderer.render_to_pixmap(pose, &spec, theme, scale, *panel_bg);
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        p5_sheet.draw_pixmap(
            col * cell_w as i32,
            row * cell_h as i32,
            pm.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        println!("Rendered Phase 5 panel {}: {name}", idx + 1);
    }
    let p5_path = out_dir.join("maru_phase5_preview.png");
    save_pixmap_png(&p5_sheet, &p5_path);
    println!("Saved Phase 5 sheet: {}", p5_path.display());

    // Benchmark warm cached render @ 2x DPI (720x640)
    let (_, bench_pose, bench_theme) = &poses[1];
    let mut bench_pm = Pixmap::new(cell_w, cell_h).expect("bench pixmap");
    renderer.render(bench_pose, &spec, bench_theme, None, &mut bench_pm); // warm static keyboard cache
    let iters = 60u32;
    let t0 = Instant::now();
    for _ in 0..iters {
        renderer.render(bench_pose, &spec, bench_theme, None, &mut bench_pm);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / (iters as f64);
    println!(
        "Benchmark (720x640 @ 2x DPI, warm cache): {:.2} ms/frame",
        avg_ms
    );

    let mut sum = cat_renderer::SceneProfileUs::default();
    for _ in 0..iters {
        let p = renderer.profile_seated(bench_pose, &spec, bench_theme, &mut bench_pm);
        sum.clear_us += p.clear_us;
        sum.mouse_us += p.mouse_us;
        sum.kb_us += p.kb_us;
        sum.tail_us += p.tail_us;
        sum.ears_us += p.ears_us;
        sum.silhouette_us += p.silhouette_us;
        sum.paws_us += p.paws_us;
        sum.face_us += p.face_us;
        sum.effects_us += p.effects_us;
    }
    let n = iters as f64;
    println!(
        "Breakdown (ms): clear={:.2} mouse={:.2} kb={:.2} tail={:.2} ears={:.2} sil={:.2} paws={:.2} face={:.2} fx={:.2}",
        sum.clear_us / n / 1000.0,
        sum.mouse_us / n / 1000.0,
        sum.kb_us / n / 1000.0,
        sum.tail_us / n / 1000.0,
        sum.ears_us / n / 1000.0,
        sum.silhouette_us / n / 1000.0,
        sum.paws_us / n / 1000.0,
        sum.face_us / n / 1000.0,
        sum.effects_us / n / 1000.0,
    );
}
