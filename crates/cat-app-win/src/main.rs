#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cat_character::CatCharacterSpec;
use cat_input_state::{InputEvent, InputState};
use cat_physics::{CatPhysics, RenderedPoseKey, WindowBounds};
use cat_platform_win::{
    AppConfig, DailyStats, OverlayDelegate, RunOptions, layout_key_badge, run_overlay_app,
};
use cat_renderer::{CatPose, CatRenderer};
use cat_rig::Vec2;
use tiny_skia::Pixmap;

fn load_system_bold_font() -> Option<Vec<u8>> {
    // Prefer compact crisp bold screen fonts (~200 KB) to keep idle RAM well under 15 MB.
    let candidates = [
        r"C:\Windows\Fonts\verdanab.ttf",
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

/// Live Windows desktop companion hosting **Maru** (`cat-physics` + `cat-renderer` + `DailyStats`).
struct LiveMaruApp {
    spec: CatCharacterSpec,
    renderer: CatRenderer,
    physics: CatPhysics,
    pose: CatPose,
    stats: DailyStats,
}

impl LiveMaruApp {
    fn new() -> Self {
        let font = load_system_bold_font();
        let stats = DailyStats::load();
        let mut physics = CatPhysics::default();
        physics.total_pet_sessions = stats.total_pet_sessions;
        Self {
            spec: CatCharacterSpec::maru(),
            renderer: CatRenderer::new(font.as_deref()),
            physics,
            pose: CatPose::default(),
            stats,
        }
    }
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
        let pcfg = cfg.to_physics_config();
        for &ev in events {
            match ev {
                InputEvent::KeyDown { key, scan, .. } => {
                    if self.physics.password_focused {
                        continue;
                    }
                    let today = self.stats.record_keystroke();
                    let label = if cfg.show_key_pills {
                        Some(layout_key_badge(key, scan))
                    } else {
                        None
                    };
                    self.physics
                        .trigger_key_down(key, label.as_deref(), today, &pcfg, now);
                }
                InputEvent::KeyUp { .. } => {}
                InputEvent::MouseButton {
                    button,
                    down,
                    silent,
                } => {
                    self.physics
                        .trigger_mouse_click(button, down, silent, &pcfg, now);
                }
                InputEvent::Scroll { delta_notches } => {
                    self.physics.trigger_scroll(delta_notches, now);
                }
            }
        }
    }

    fn on_drag_state(&mut self, dragging: bool, local_dx: f32, local_dy: f32) {
        self.physics.set_dragging(dragging, local_dx, local_dy);
    }

    fn on_pet_stroke(
        &mut self,
        canvas_pt: Vec2,
        dist: f32,
        is_head: bool,
        cfg: &AppConfig,
        now: f64,
    ) {
        let pcfg = cfg.to_physics_config();
        if self
            .physics
            .register_pet_stroke(canvas_pt, dist, is_head, &pcfg, now)
        {
            self.stats
                .record_pet_sessions(self.physics.total_pet_sessions);
        }
    }

    fn on_hover_point(&mut self, canvas_pt: Option<Vec2>, cfg: &AppConfig) {
        self.physics.update_tail_hover(canvas_pt, cfg.handedness);
    }

    fn step(
        &mut self,
        dt: f32,
        input: &InputState,
        cfg: &AppConfig,
        bounds: WindowBounds,
        cursor_px: (i32, i32),
        now: f64,
    ) {
        let pcfg = cfg.to_physics_config();
        self.physics.step(dt, input, &pcfg, bounds, cursor_px, now);
        self.pose = self.physics.export_pose(input, &pcfg);
    }

    fn desired_frame_interval(
        &self,
        input: &InputState,
        visible: bool,
        dragging: bool,
        now: f64,
    ) -> f64 {
        self.physics
            .desired_frame_interval(input, visible, dragging, now)
    }

    fn pose_key(&self, width: u32, height: u32, cfg: &AppConfig) -> RenderedPoseKey {
        RenderedPoseKey::from_frame(width, height, &self.pose, &cfg.theme)
    }

    fn stats_summary(&self) -> (u64, u64) {
        (self.stats.today_keys, self.stats.total_pet_sessions)
    }

    fn render_frame(&mut self, cfg: &AppConfig, pixmap: &mut Pixmap) {
        self.renderer
            .render(&self.pose, &self.spec, &cfg.theme, None, pixmap);
    }

    fn on_shutdown(&mut self) {
        self.stats.save();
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
