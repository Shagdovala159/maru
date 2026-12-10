#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cat_audio::{AudioConfig, AudioEngine};
use cat_character::CatCharacterSpec;
use cat_input_state::{InputEvent, InputState};
use cat_physics::{CatPhysics, RenderedPoseKey, WindowBounds};
use cat_platform_win::{
    AppConfig, DailyStats, OverlayDelegate, RunOptions, SettingsPollResult, layout_key_badge,
    run_overlay_app,
};
use cat_renderer::{CatPose, CatRenderer};
use cat_rig::Vec2;
use cat_ui_win::SettingsWindow;
use tiny_skia::{Color, Pixmap};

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

/// Live Windows desktop companion hosting **Maru**
/// (`cat-physics` + `cat-renderer` + `cat-audio` + on-demand `cat-ui-win` + `DailyStats`).
struct LiveMaruApp {
    spec: CatCharacterSpec,
    renderer: CatRenderer,
    physics: CatPhysics,
    pose: CatPose,
    stats: DailyStats,
    audio: AudioEngine,
    settings_window: Option<SettingsWindow>,
    is_visible: bool,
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
            audio: AudioEngine::new(AudioConfig::default()),
            settings_window: None,
            is_visible: true,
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
        self.audio.configure(cfg.audio);
    }

    fn on_visibility_changed(&mut self, visible: bool) {
        self.is_visible = visible;
        if !visible {
            self.audio.silence_purr();
        }
    }

    fn on_password_focus(&mut self, focused: bool) {
        self.physics.set_password_focused(focused);
    }

    fn on_music_state(&mut self, playing: bool) {
        self.physics.is_music_playing = playing;
    }

    fn on_open_settings(&mut self, _cfg: &mut AppConfig) {
        if let Some(win) = self.settings_window.as_ref() {
            win.focus();
        } else {
            self.settings_window = SettingsWindow::open();
        }
    }

    fn on_preview_switch(&mut self) {
        self.audio.preview_switch();
    }

    fn poll_settings(&mut self, cfg: &mut AppConfig, _now: f64) -> SettingsPollResult {
        let stats = self.stats_summary();
        let Some(win) = self.settings_window.as_mut() else {
            return SettingsPollResult::default();
        };

        let actions = win.tick(cfg, &self.spec, stats);
        if actions.audio_changed {
            self.audio.configure(cfg.audio);
        }
        if actions.preview_switch {
            self.audio.preview_switch();
        }
        if actions.preview_mouse_click {
            self.audio.preview_mouse_click();
        }
        if actions.preview_scroll_tick {
            self.audio.preview_scroll_tick();
        }
        if actions.preview_purr {
            self.audio.preview_purr();
        }

        let is_open = if win.is_closed() {
            // Drop SettingsWindow immediately so 100% of egui/font/DIB RAM returns to 0 MB idle!
            self.settings_window = None;
            false
        } else {
            true
        };

        SettingsPollResult {
            config_changed: actions.config_changed,
            scale_changed: actions.scale_changed,
            topmost_changed: actions.topmost_changed,
            obs_changed: actions.obs_changed,
            reset_position: actions.reset_position,
            is_open,
        }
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
                    // Red-Line #9: never emit stats, animations, pills, or sounds in password fields.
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
                    self.audio
                        .key_down_pitched(key.is_wide_stabilizer(), Some(key.piano_note_index()));
                }
                InputEvent::KeyUp { key, silent, .. } => {
                    // Red-Line #8 & #9: suppress sounds on silent recovery or password focus.
                    if !self.physics.password_focused {
                        self.audio.key_up(key.is_wide_stabilizer(), silent);
                    }
                }
                InputEvent::MouseButton {
                    button,
                    down,
                    silent,
                } => {
                    self.physics
                        .trigger_mouse_click(button, down, silent, &pcfg, now);
                    self.audio.mouse_click(down, silent);
                }
                InputEvent::Scroll { delta_notches } => {
                    self.physics.trigger_scroll(delta_notches, now);
                    self.audio.scroll_tick(delta_notches, now);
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

    fn on_hover_point(&mut self, canvas_pt: Option<Vec2>, _cfg: &AppConfig) {
        self.physics
            .update_tail_hover(canvas_pt, &self.pose, &self.spec);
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

        let pet_intensity = self
            .physics
            .pet_head_intensity
            .max(self.physics.pet_body_intensity);
        self.audio.update_purr_mood(
            pet_intensity,
            self.physics.sleepiness,
            self.physics.lie_intensity.value,
            self.physics.anger_intensity.value,
            self.physics.dizzy_intensity.value,
            self.physics.scruff_dizzy_intensity.value,
            self.is_visible,
        );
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

    fn render_frame(&mut self, cfg: &AppConfig, green_screen: bool, pixmap: &mut Pixmap) {
        let clear = if green_screen {
            Some(Color::from_rgba8(0, 255, 0, 255))
        } else {
            None
        };
        if green_screen && self.pose.marquee_enabled {
            // Suppress RGB marquee frame in Green Screen so neon borders never bleed into chroma key.
            let prev = self.pose.marquee_enabled;
            self.pose.marquee_enabled = false;
            self.renderer
                .render(&self.pose, &self.spec, &cfg.theme, clear, pixmap);
            self.pose.marquee_enabled = prev;
        } else {
            self.renderer
                .render(&self.pose, &self.spec, &cfg.theme, clear, pixmap);
        }
    }

    fn on_shutdown(&mut self) {
        self.settings_window = None;
        self.audio.shutdown();
        self.stats.save();
    }
}

fn parse_run_options() -> RunOptions {
    let mut opts = RunOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--takeover" {
            opts.takeover = true;
        } else if arg == "--open-settings" {
            opts.open_settings_on_start = true;
        } else if arg == "--obs-green" {
            opts.obs_green_screen_on_start = true;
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
