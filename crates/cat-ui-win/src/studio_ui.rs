//! Pure `egui` Settings & Live **"Recolor Everything" Studio** UI for Maru Desktop.

use cat_audio::{PurrMode, SwitchProfile};
use cat_character::{DeskTheme, Rgba8};
use cat_platform_win::{AppConfig, ObsCaptureMode, autostart};
use cat_renderer::{CatPose, Particle, ParticleKind, TabletStrokePoint};
use cat_rig::{
    DeskHandedness, GamepadBoard, GamepadInput, GamepadKey, GamepadLayout, GamepadMode,
    GamepadPose, KeyboardLayout, PhysicalKey, TabletMode, Vec2, tablet_quad_point,
};
use egui::color_picker::{Alpha, color_picker_color32};
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Rect, RichText, ScrollArea, Sense, Slider,
    Stroke, TextureId, Ui, UiBuilder, Visuals, pos2, vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StudioTab {
    Recolor,
    Behavior,
    Audio,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSlot {
    KbBase,
    KbDeck,
    KeyFill,
    KeyBorder,
    KeyAccent,
    KeyPressGlow,
    MouseBody,
    MouseBorder,
    MouseClickGlow,
    ScrollWheel,
    ScrollGlow,
}

impl ColorSlot {
    pub const KEYBOARD_SLOTS: [Self; 6] = [
        Self::KbBase,
        Self::KbDeck,
        Self::KeyFill,
        Self::KeyBorder,
        Self::KeyAccent,
        Self::KeyPressGlow,
    ];

    pub const MOUSE_SLOTS: [Self; 5] = [
        Self::MouseBody,
        Self::MouseBorder,
        Self::MouseClickGlow,
        Self::ScrollWheel,
        Self::ScrollGlow,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::KbBase => "Keyboard Case",
            Self::KbDeck => "Keyboard Deck",
            Self::KeyFill => "Keycap Fill",
            Self::KeyBorder => "Keycap Border",
            Self::KeyAccent => "Accent Keys",
            Self::KeyPressGlow => "Key Press Glow",
            Self::MouseBody => "Mouse Body",
            Self::MouseBorder => "Mouse Border",
            Self::MouseClickGlow => "Mouse Click Glow",
            Self::ScrollWheel => "Scroll Wheel",
            Self::ScrollGlow => "Scroll Glow",
        }
    }

    pub fn get(self, theme: &DeskTheme) -> Rgba8 {
        match self {
            Self::KbBase => theme.kb_base,
            Self::KbDeck => theme.kb_deck,
            Self::KeyFill => theme.key_fill,
            Self::KeyBorder => theme.key_border,
            Self::KeyAccent => theme.key_accent,
            Self::KeyPressGlow => theme.key_press_glow,
            Self::MouseBody => theme.mouse_body,
            Self::MouseBorder => theme.mouse_border,
            Self::MouseClickGlow => theme.mouse_click_glow,
            Self::ScrollWheel => theme.scroll_wheel,
            Self::ScrollGlow => theme.scroll_glow,
        }
    }

    pub fn set(self, theme: &mut DeskTheme, color: Rgba8) {
        match self {
            Self::KbBase => theme.kb_base = color,
            Self::KbDeck => theme.kb_deck = color,
            Self::KeyFill => theme.key_fill = color,
            Self::KeyBorder => theme.key_border = color,
            Self::KeyAccent => theme.key_accent = color,
            Self::KeyPressGlow => theme.key_press_glow = color,
            Self::MouseBody => theme.mouse_body = color,
            Self::MouseBorder => theme.mouse_border = color,
            Self::MouseClickGlow => theme.mouse_click_glow = color,
            Self::ScrollWheel => theme.scroll_wheel = color,
            Self::ScrollGlow => theme.scroll_glow = color,
        }
    }
}

/// Interactive preview showcase toggles inside the Recolor Studio card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewDemoState {
    pub key_glow: bool,
    pub mouse_left: bool,
    pub mouse_right: bool,
    pub scroll_glow: bool,
    pub happy_hearts: bool,
    pub music: bool,
    pub tablet: bool,
    pub gamepad: bool,
}

impl Default for PreviewDemoState {
    fn default() -> Self {
        Self {
            key_glow: true,
            mouse_left: false,
            mouse_right: false,
            scroll_glow: false,
            happy_hearts: false,
            music: false,
            tablet: false,
            gamepad: false,
        }
    }
}

/// Actions emitted by a single Studio UI frame back to the Windows overlay & audio host.
#[derive(Debug, Default, Clone, Copy)]
pub struct StudioActions {
    pub config_changed: bool,
    pub scale_changed: bool,
    pub topmost_changed: bool,
    pub obs_changed: bool,
    pub audio_changed: bool,
    pub reset_position: bool,
    pub preview_switch: bool,
    pub preview_mouse_click: bool,
    pub preview_scroll_tick: bool,
    pub preview_purr: bool,
}

/// Mutable state owned by the on-demand Settings Studio window.
pub struct StudioState {
    pub tab: StudioTab,
    pub active_slot: ColorSlot,
    pub preview: PreviewDemoState,
    pub autostart_enabled: bool,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            tab: StudioTab::Recolor,
            active_slot: ColorSlot::KeyPressGlow,
            preview: PreviewDemoState::default(),
            autostart_enabled: autostart::is_autostart_enabled(),
        }
    }
}

impl StudioState {
    /// Builds a showcase `CatPose` matching the current `AppConfig` and live Preview demo toggles.
    pub fn build_preview_pose(&self, cfg: &AppConfig) -> CatPose {
        let mut pose = CatPose {
            handedness: cfg.handedness,
            level_keyboard: cfg.level_keyboard,
            marquee_enabled: cfg.marquee_enabled,
            white_sticker_outline: cfg.white_sticker_outline,
            flip_horizontal: cfg.flip_horizontal,
            rotation_deg: 0.0,
            marquee_phase: 0.35,
            ..CatPose::default()
        };

        let left_handed = cfg.handedness == DeskHandedness::LeftHanded;
        if self.preview.key_glow {
            let demo_keys = [PhysicalKey::E, PhysicalKey::Space, PhysicalKey::A];
            for k in demo_keys {
                pose.key_glows.insert(k, 1.0);
            }
            let pos = KeyboardLayout::canvas_point_for_key(
                PhysicalKey::E,
                cfg.handedness,
                cfg.level_keyboard,
            );
            if left_handed {
                pose.left_paw = pos;
                pose.left_paw_active = true;
                if cfg.cozy_tuck_paw {
                    pose.right_paw_tuck = 0.85;
                }
            } else {
                pose.right_paw = pos;
                pose.right_paw_active = true;
                if cfg.cozy_tuck_paw {
                    pose.left_paw_tuck = 0.85;
                }
            }
            pose.head_yaw = if left_handed { -0.25 } else { 0.25 };
            pose.head_pitch = 0.22;
        }

        if self.preview.mouse_left || self.preview.mouse_right || self.preview.scroll_glow {
            let mouse_center = cfg.handedness.mouse_base_center() + Vec2::new(4.0, -3.0);
            pose.mouse_slide = Vec2::new(4.0, -3.0);
            if self.preview.mouse_left {
                pose.mouse_press_left = 1.0;
            }
            if self.preview.mouse_right {
                pose.mouse_press_right = 1.0;
            }
            if self.preview.scroll_glow {
                pose.scroll_glow = 1.0;
                pose.scroll_wheel_phase = 0.6;
                pose.scroll_paw_offset = -3.0;
            }
            if left_handed {
                pose.right_paw = mouse_center + Vec2::new(0.0, pose.scroll_paw_offset);
                pose.right_paw_active = true;
                pose.right_paw_on_mouse = true;
            } else {
                pose.left_paw = mouse_center + Vec2::new(0.0, pose.scroll_paw_offset);
                pose.left_paw_active = true;
                pose.left_paw_on_mouse = true;
            }
        }

        if self.preview.happy_hearts {
            pose.pet_head_intensity = 0.9;
            pose.cozy_smile_intensity = 1.0;
            pose.ear_fold = 0.45;
            pose.particles.push(Particle {
                kind: ParticleKind::Heart,
                pos: Vec2::new(146.0, 74.0),
                progress: 0.28,
            });
            pose.particles.push(Particle {
                kind: ParticleKind::Heart,
                pos: Vec2::new(224.0, 62.0),
                progress: 0.42,
            });
        }

        if self.preview.music {
            pose.music_intensity = 1.0;
            pose.music_phase = 0.85;
            pose.head_tilt = 0.14;
            pose.head_offset_y = -2.2;
        }

        if self.preview.gamepad {
            let layout = cfg
                .gamepad_mode
                .resolved_layout(GamepadLayout::Xbox)
                .unwrap_or(GamepadLayout::Xbox);
            let mut gp = GamepadPose::default();
            let gp_in = GamepadInput {
                keys: GamepadKey::South.bit() | GamepadKey::Rb.bit() | GamepadKey::Up.bit(),
                x: -0.58,
                y: -0.32,
                lt: 0.0,
                rt: 0.72,
            };
            for _ in 0..12 {
                gp.update(gp_in, Some(layout), 1.0 / 60.0);
            }
            let seat = cfg.handedness.seat_anchor();
            let board = GamepadBoard::new(&gp, pose.time, seat.x);
            pose.left_paw = board.paw_pos(&gp, true, gp.left_lift, seat.x, seat.y);
            pose.right_paw = board.paw_pos(&gp, false, gp.right_lift, seat.x, seat.y);
            pose.left_paw_active = true;
            pose.right_paw_active = true;
            pose.left_paw_on_mouse = false;
            pose.right_paw_on_mouse = false;
            pose.left_paw_tuck = 0.0;
            pose.right_paw_tuck = 0.0;
            pose.gamepad = gp;
        } else if self.preview.tablet {
            pose.tablet_active = true;
            pose.tablet_pen_press = 1.0;
            pose.tablet_pen_tilt = 0.22;
            let samples = [
                (0.28_f32, 0.62_f32, 0.52_f32),
                (0.38, 0.44, 0.40),
                (0.50, 0.56, 0.26),
                (0.60, 0.38, 0.14),
                (0.70, 0.46, 0.03),
            ];
            for (u, v, age) in samples {
                pose.tablet_trail.push(TabletStrokePoint {
                    point: tablet_quad_point(u, v, cfg.handedness),
                    age,
                });
            }
            let nib = tablet_quad_point(0.70, 0.46, cfg.handedness);
            pose.tablet_nib = nib;
            let grip = nib + Vec2::new(if left_handed { 12.0 } else { -12.0 }, -14.0);
            if left_handed {
                pose.right_paw = grip;
                pose.right_paw_active = false;
                pose.right_paw_on_mouse = true;
            } else {
                pose.left_paw = grip;
                pose.left_paw_active = false;
                pose.left_paw_on_mouse = true;
            }
        }

        pose
    }

    /// Configures Maru's warm dark Studio visuals once on context creation.
    pub fn apply_theme_visuals(ctx: &egui::Context) {
        let mut visuals = Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(0x18, 0x17, 0x1B);
        visuals.window_fill = Color32::from_rgb(0x1E, 0x1D, 0x22);
        visuals.extreme_bg_color = Color32::from_rgb(0x12, 0x11, 0x14);
        visuals.faint_bg_color = Color32::from_rgb(0x23, 0x22, 0x28);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0x23, 0x22, 0x28);
        visuals.widgets.noninteractive.bg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x36, 0x33, 0x3D));
        visuals.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0xE8, 0xE3, 0xD9));
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2A, 0x28, 0x30);
        visuals.widgets.inactive.bg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x41, 0x3E, 0x4A));
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x37, 0x34, 0x3F);
        visuals.widgets.hovered.bg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0xC6, 0xCB, 0x7C));
        visuals.widgets.active.bg_fill = Color32::from_rgb(0x47, 0x44, 0x38);
        visuals.widgets.active.bg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0xF5, 0xA8, 0x3D));
        visuals.selection.bg_fill = Color32::from_rgb(0x4A, 0x4E, 0x2F);
        visuals.selection.stroke = Stroke::new(1.2_f32, Color32::from_rgb(0xC6, 0xCB, 0x7C));
        ctx.set_visuals(visuals);
    }

    /// Renders the complete Studio UI into `root_ui` and returns all live actions/mutations.
    pub fn show(
        &mut self,
        root_ui: &mut Ui,
        cfg: &mut AppConfig,
        stats: (u64, u64),
        preview_tex: Option<(TextureId, [f32; 2])>,
    ) -> StudioActions {
        let mut actions = StudioActions::default();

        // Hard-clamp both columns to the actual visible viewport so neither sidebar nor content
        // can ever push scrollbars off-screen or cut off bottom controls at any DPI or window size!
        let full_rect = root_ui.max_rect();
        root_ui.painter().rect_filled(
            full_rect,
            CornerRadius::ZERO,
            Color32::from_rgb(0x18, 0x17, 0x1B),
        );

        let pad = 12.0_f32;
        let inner = full_rect.shrink(pad);
        let inner_w = inner.width().max(260.0);
        let inner_h = inner.height().max(180.0);
        let gap = 10.0_f32;
        let sidebar_w = (256.0_f32).min((inner_w * 0.36).max(196.0));
        let right_w = (inner_w - sidebar_w - gap).max(200.0);

        // LEFT SIDEBAR: pixel-bounded with independent vertical ScrollArea so nothing clips on short screens
        let left_rect = Rect::from_min_size(inner.min, vec2(sidebar_w, inner_h));
        root_ui.scope_builder(
            UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(left_rect);
                ScrollArea::vertical()
                    .id_salt("studio_sidebar_scroll")
                    .max_width(sidebar_w)
                    .max_height(inner_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((sidebar_w - 6.0).max(160.0));
                        self.show_sidebar(ui, cfg, stats, preview_tex, &mut actions);
                        ui.add_space(6.0);
                    });
            },
        );

        // RIGHT CONTENT: pixel-bounded rounded card with visible vertical ScrollArea strictly inside right_rect
        let right_rect = Rect::from_min_size(
            pos2(inner.min.x + sidebar_w + gap, inner.min.y),
            vec2(right_w, inner_h),
        );
        root_ui.painter().rect(
            right_rect,
            CornerRadius::same(10),
            Color32::from_rgb(0x20, 0x1F, 0x25),
            Stroke::new(1.0_f32, Color32::from_rgb(0x33, 0x30, 0x3A)),
            egui::StrokeKind::Inside,
        );
        let right_inner = right_rect.shrink(12.0);
        root_ui.scope_builder(
            UiBuilder::new()
                .max_rect(right_inner)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(right_inner);
                ScrollArea::vertical()
                    .id_salt(("studio_content_scroll", self.tab))
                    .max_width(right_inner.width())
                    .max_height(right_inner.height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Reserve 10pt on right for the vertical scrollbar so content never collides with it
                        ui.set_width((right_inner.width() - 10.0).max(160.0));
                        ui.vertical(|ui| {
                            match self.tab {
                                StudioTab::Recolor => self.show_recolor_tab(ui, cfg, &mut actions),
                                StudioTab::Behavior => {
                                    self.show_behavior_tab(ui, cfg, &mut actions)
                                }
                                StudioTab::Audio => self.show_audio_tab(ui, cfg, &mut actions),
                                StudioTab::System => self.show_system_tab(ui, cfg, &mut actions),
                            }
                            ui.add_space(10.0);
                        });
                    });
            },
        );

        actions
    }

    fn show_sidebar(
        &mut self,
        ui: &mut Ui,
        cfg: &AppConfig,
        (today_keys, total_pets): (u64, u64),
        preview_tex: Option<(TextureId, [f32; 2])>,
        _actions: &mut StudioActions,
    ) {
        ui.label(
            RichText::new("Maru Studio")
                .size(20.0)
                .strong()
                .color(Color32::from_rgb(0xF3, 0xEE, 0xE2)),
        );
        ui.label(
            RichText::new("Live Recolor, Behavior & Audio")
                .size(12.0)
                .color(Color32::from_rgb(0xA4, 0x9E, 0x94)),
        );
        ui.add_space(8.0);

        // Live Maru Preview Card
        let preview_card = Frame::new()
            .fill(Color32::from_rgb(0x26, 0x25, 0x2C))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x3C, 0x39, 0x45)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(8));
        preview_card.show(ui, |ui| {
            if let Some((tex_id, size)) = preview_tex {
                let max_img_w = ui.available_width().max(120.0);
                let scale = (max_img_w / size[0].max(1.0)).min(1.0);
                ui.add(egui::Image::new((
                    tex_id,
                    vec2(size[0] * scale, size[1] * scale),
                )));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Theme: {}", cfg.theme.name))
                    .size(11.5)
                    .color(Color32::from_rgb(0xC6, 0xCB, 0x7C)),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.toggle_value(&mut self.preview.key_glow, "Key");
                ui.toggle_value(&mut self.preview.mouse_left, "L-Click");
                ui.toggle_value(&mut self.preview.mouse_right, "R-Click");
                ui.toggle_value(&mut self.preview.scroll_glow, "Scroll");
                ui.toggle_value(&mut self.preview.happy_hearts, "Hearts");
                ui.toggle_value(&mut self.preview.music, "Music");
                if ui
                    .toggle_value(&mut self.preview.tablet, "Tablet")
                    .changed()
                    && self.preview.tablet
                {
                    self.preview.gamepad = false;
                }
                if ui
                    .toggle_value(&mut self.preview.gamepad, "Gamepad")
                    .changed()
                    && self.preview.gamepad
                {
                    self.preview.tablet = false;
                }
            });
        });

        ui.add_space(8.0);

        // Navigation buttons
        for (tab, label) in [
            (StudioTab::Recolor, "Recolor Studio"),
            (StudioTab::Behavior, "Behavior & Desk"),
            (StudioTab::Audio, "Audio Studio"),
            (StudioTab::System, "System & Controls"),
        ] {
            let selected = self.tab == tab;
            let btn = egui::Button::new(RichText::new(label).size(14.0).color(if selected {
                Color32::from_rgb(0x18, 0x17, 0x1B)
            } else {
                Color32::from_rgb(0xE8, 0xE3, 0xD9)
            }))
            .fill(if selected {
                Color32::from_rgb(0xC6, 0xCB, 0x7C)
            } else {
                Color32::from_rgb(0x24, 0x23, 0x2A)
            })
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(ui.available_width(), 32.0));
            if ui.add(btn).clicked() {
                self.tab = tab;
            }
            ui.add_space(4.0);
        }

        ui.add_space(6.0);
        let stats_card = Frame::new()
            .fill(Color32::from_rgb(0x21, 0x20, 0x26))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x34, 0x31, 0x3C)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(8));
        stats_card.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("Today: {today_keys} keys"))
                    .size(12.0)
                    .strong()
                    .color(Color32::from_rgb(0xE8, 0xE3, 0xD9)),
            );
            ui.label(
                RichText::new(format!("Total pet sessions: {total_pets}"))
                    .size(11.5)
                    .color(Color32::from_rgb(0xA4, 0x9E, 0x94)),
            );
        });
    }

    fn show_recolor_tab(&mut self, ui: &mut Ui, cfg: &mut AppConfig, actions: &mut StudioActions) {
        section_heading(ui, "Quick Desk Switches");
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(
                    &mut cfg.theme.show_keycap_legends,
                    "Show Keycap Legends (QWERTY)",
                )
                .changed()
            {
                actions.config_changed = true;
            }
            let mut left_handed = cfg.handedness == DeskHandedness::LeftHanded;
            if ui
                .checkbox(&mut left_handed, "Left-Handed Desk (Mouse Right)")
                .changed()
            {
                cfg.handedness = if left_handed {
                    DeskHandedness::LeftHanded
                } else {
                    DeskHandedness::RightHanded
                };
                actions.config_changed = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut cfg.marquee_enabled, "RGB Marquee")
                .changed()
            {
                actions.config_changed = true;
            }
            if ui
                .checkbox(&mut cfg.white_sticker_outline, "White Sticker Outline")
                .changed()
            {
                actions.config_changed = true;
            }
        });

        ui.add_space(6.0);
        section_heading(ui, "Theme Presets");
        let presets = [
            DeskTheme::sakura_plum_gradient(),
            DeskTheme::cozy_cream_lime(),
            DeskTheme::pastel_mint(),
            DeskTheme::midnight_navy(),
            DeskTheme::midnight_hacker(),
            DeskTheme::retro_cream(),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for preset in presets {
                let active = cfg.theme.name == preset.name;
                let btn =
                    egui::Button::new(RichText::new(&preset.name).size(12.5).color(if active {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    }))
                    .fill(if active {
                        Color32::from_rgb(0xF5, 0xA8, 0x3D)
                    } else {
                        Color32::from_rgb(0x2B, 0x2A, 0x32)
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    let keep_legends = cfg.theme.show_keycap_legends;
                    cfg.theme = preset;
                    cfg.theme.show_keycap_legends = keep_legends;
                    actions.config_changed = true;
                }
            }
        });

        ui.add_space(8.0);
        section_heading(ui, "Recolor Everything (Click a Slot to Edit Live)");

        ui.label(
            RichText::new("Keyboard")
                .size(12.0)
                .color(Color32::from_rgb(0xA4, 0x9E, 0x94)),
        );
        self.show_swatch_grid(ui, &ColorSlot::KEYBOARD_SLOTS, &cfg.theme);

        ui.add_space(6.0);
        ui.label(
            RichText::new("Mouse & Scroll Wheel")
                .size(12.0)
                .color(Color32::from_rgb(0xA4, 0x9E, 0x94)),
        );
        self.show_swatch_grid(ui, &ColorSlot::MOUSE_SLOTS, &cfg.theme);

        ui.add_space(6.0);

        // Live 2D HSV Color Picker + Quick Actions (responsive: side-by-side when wide, stacked when narrow!)
        let slot = self.active_slot;
        let current = slot.get(&cfg.theme);
        let avail_w = ui.available_width();
        let side_by_side = avail_w >= 435.0;

        let draw_picker =
            |ui: &mut Ui, slider_w: f32, cfg: &mut AppConfig, actions: &mut StudioActions| {
                let picker_card = Frame::new()
                    .fill(Color32::from_rgb(0x27, 0x26, 0x2D))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x3D, 0x3A, 0x46)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8));

                picker_card.show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Editing: {}", slot.label()))
                                    .size(13.0)
                                    .strong()
                                    .color(Color32::from_rgb(0xF3, 0xEE, 0xE2)),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    current.r, current.g, current.b
                                ))
                                .size(12.0)
                                .color(Color32::from_rgb(0xC6, 0xCB, 0x7C)),
                            );
                        });
                        ui.add_space(3.0);
                        let mut color = Color32::from_rgb(current.r, current.g, current.b);
                        ui.spacing_mut().slider_width = slider_w;
                        if color_picker_color32(ui, &mut color, Alpha::Opaque) {
                            let updated = Rgba8::rgba(color.r(), color.g(), color.b(), current.a);
                            slot.set(&mut cfg.theme, updated);
                            if matches!(slot, ColorSlot::KeyFill | ColorSlot::KeyAccent) {
                                cfg.theme.key_row_fills = None;
                            }
                            cfg.theme.name = "Custom".into();
                            actions.config_changed = true;
                        }
                    });
                });
            };

        let draw_side =
            |ui: &mut Ui, card_w: f32, cfg: &mut AppConfig, actions: &mut StudioActions| {
                let side_card = Frame::new()
                    .fill(Color32::from_rgb(0x25, 0x24, 0x2B))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x39, 0x36, 0x42)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10));

                side_card.show(ui, |ui| {
                    ui.set_width((card_w - 20.0).max(140.0));
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Legend Ink")
                                .size(13.0)
                                .strong()
                                .color(Color32::from_rgb(0xF3, 0xEE, 0xE2)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (opt, label) in
                                [(None, "Auto"), (Some(true), "Dark"), (Some(false), "Light")]
                            {
                                if ui
                                    .selectable_label(cfg.theme.dark_legend_text == opt, label)
                                    .clicked()
                                {
                                    cfg.theme.dark_legend_text = opt;
                                    actions.config_changed = true;
                                }
                            }
                        });

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Quick Glow Swatches")
                                .size(12.5)
                                .strong()
                                .color(Color32::from_rgb(0xE8, 0xE3, 0xD9)),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                            for quick in [
                                Rgba8::rgb(0x4D, 0xD8, 0x65),
                                Rgba8::rgb(0xF5, 0xA6, 0x23),
                                Rgba8::rgb(0x4F, 0xC3, 0xF7),
                                Rgba8::rgb(0xF4, 0x8F, 0xB1),
                                Rgba8::rgb(0xCE, 0x93, 0xD8),
                                Rgba8::rgb(0xA6, 0xE6, 0xB9),
                                Rgba8::rgb(0xFA, 0xF8, 0xF2),
                                Rgba8::rgb(0x24, 0x2B, 0x4A),
                            ] {
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                ui.painter().rect(
                                    r,
                                    CornerRadius::same(4),
                                    Color32::from_rgb(quick.r, quick.g, quick.b),
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 110),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if resp.clicked() {
                                    slot.set(
                                        &mut cfg.theme,
                                        Rgba8::rgba(quick.r, quick.g, quick.b, current.a),
                                    );
                                    if matches!(slot, ColorSlot::KeyFill | ColorSlot::KeyAccent) {
                                        cfg.theme.key_row_fills = None;
                                    }
                                    cfg.theme.name = "Custom".into();
                                    actions.config_changed = true;
                                }
                            }
                        });

                        ui.add_space(10.0);
                        if ui.button("Reset Default Theme").clicked() {
                            let keep_legends = cfg.theme.show_keycap_legends;
                            cfg.theme = DeskTheme::sakura_plum_gradient();
                            cfg.theme.show_keycap_legends = keep_legends;
                            actions.config_changed = true;
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Changes apply live to Maru and save to config.toml.")
                                .size(11.0)
                                .color(Color32::from_rgb(0x9A, 0x94, 0x8A)),
                        );
                    });
                });
            };

        if side_by_side {
            ui.horizontal_top(|ui| {
                draw_picker(ui, 152.0, cfg, actions);
                ui.add_space(8.0);
                let rem_w = ui.available_width().max(170.0);
                draw_side(ui, rem_w, cfg, actions);
            });
        } else {
            draw_picker(ui, (avail_w - 50.0).clamp(140.0, 220.0), cfg, actions);
            ui.add_space(8.0);
            draw_side(ui, avail_w, cfg, actions);
        }
    }

    fn show_swatch_grid(&mut self, ui: &mut Ui, slots: &[ColorSlot], theme: &DeskTheme) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &slot in slots {
                let c = slot.get(theme);
                let selected = self.active_slot == slot;
                let desired = vec2(142.0, 28.0);
                let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
                if resp.clicked() {
                    self.active_slot = slot;
                }
                let bg = if selected {
                    Color32::from_rgb(0x3B, 0x3D, 0x2B)
                } else if resp.hovered() {
                    Color32::from_rgb(0x33, 0x31, 0x3B)
                } else {
                    Color32::from_rgb(0x28, 0x27, 0x2F)
                };
                let stroke = if selected {
                    Stroke::new(1.5_f32, Color32::from_rgb(0xC6, 0xCB, 0x7C))
                } else {
                    Stroke::new(1.0_f32, Color32::from_rgb(0x3D, 0x3A, 0x46))
                };
                let painter = ui.painter();
                painter.rect(
                    rect,
                    CornerRadius::same(6),
                    bg,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                let swatch = egui::Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(16.0, 16.0));
                painter.rect(
                    swatch,
                    CornerRadius::same(4),
                    Color32::from_rgb(c.r, c.g, c.b),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 90)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    swatch.right_center() + vec2(7.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    slot.label(),
                    egui::FontId::proportional(12.0),
                    Color32::from_rgb(0xEB, 0xE6, 0xDC),
                );
            }
        });
    }

    fn show_behavior_tab(&mut self, ui: &mut Ui, cfg: &mut AppConfig, actions: &mut StudioActions) {
        section_heading(ui, "Size, Orientation & Desk Layout");
        let mut scale_pct = (cfg.scale * 100.0).round();
        if ui
            .add(
                Slider::new(&mut scale_pct, 50.0..=200.0)
                    .suffix("%")
                    .text("Maru Size"),
            )
            .changed()
        {
            cfg.scale = (scale_pct / 100.0).clamp(0.45, 2.50);
            actions.scale_changed = true;
            actions.config_changed = true;
        }
        if ui
            .add(
                Slider::new(&mut cfg.rotation_deg, -45.0..=45.0)
                    .suffix(" deg")
                    .text("Rotation"),
            )
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(&mut cfg.flip_horizontal, "Flip Canvas Horizontally")
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(&mut cfg.level_keyboard, "Level Keyboard Angle")
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(&mut cfg.show_key_pills, "Floating Keycap Pills")
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(&mut cfg.show_mouse_pills, "Floating Mouse Pills (L / R)")
            .changed()
        {
            actions.config_changed = true;
        }

        ui.add_space(12.0);
        section_heading(ui, "Maru Animations & Emotions");
        for (val, label) in [
            (&mut cfg.cozy_tuck_paw, "Cozy Tuck-Paw Pose (1-hand typing)"),
            (&mut cfg.foot_easter_egg, "3rd-Key Hind Paw Typing (NKRO)"),
            (&mut cfg.tail_easter_egg, "4th-Key Tail Typing (NKRO)"),
            (&mut cfg.pet_interaction, "Petting & Yellow Hearts"),
            (&mut cfg.cozy_appreciation, "Cozy Smile (Every 500 Keys)"),
            (&mut cfg.enable_anger, "Episodic Anger (>= 260 KPM)"),
            (&mut cfg.always_hunt, "Always Hunt (Boba Eyes)"),
            (&mut cfg.enable_drag_animation, "Scruff Drag Animation"),
        ] {
            if ui.checkbox(val, label).changed() {
                actions.config_changed = true;
            }
        }

        ui.add_space(12.0);
        section_heading(ui, "Privacy, Music & Peripherals");
        if ui
            .checkbox(
                &mut cfg.password_privacy,
                "Password Privacy Guard (Shield Eyes & Mute in Password Fields)",
            )
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(
                &mut cfg.auto_headphones_on_music,
                "Auto Headphones & Rhythm on Music (SMTC + WASAPI)",
            )
            .changed()
        {
            actions.config_changed = true;
        }

        ui.add_space(6.0);
        ui.label(
            RichText::new("Pen Tablet Mode")
                .size(12.5)
                .color(Color32::from_rgb(0xC2, 0xBC, 0xB2)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for mode in TabletMode::ALL {
                let selected = cfg.tablet_mode == mode;
                let btn =
                    egui::Button::new(RichText::new(mode.label()).size(12.0).color(if selected {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    }))
                    .fill(if selected {
                        Color32::from_rgb(0xC6, 0xCB, 0x7C)
                    } else {
                        Color32::from_rgb(0x2B, 0x2A, 0x32)
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    cfg.tablet_mode = mode;
                    actions.config_changed = true;
                }
            }
        });

        ui.add_space(6.0);
        ui.label(
            RichText::new("Gamepad Controller Mode (XInput & HID)")
                .size(12.5)
                .color(Color32::from_rgb(0xC2, 0xBC, 0xB2)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for mode in GamepadMode::ALL {
                let selected = cfg.gamepad_mode == mode;
                let btn =
                    egui::Button::new(RichText::new(mode.label()).size(12.0).color(if selected {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    }))
                    .fill(if selected {
                        Color32::from_rgb(0xF5, 0xA8, 0x3D)
                    } else {
                        Color32::from_rgb(0x2B, 0x2A, 0x32)
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    cfg.gamepad_mode = mode;
                    actions.config_changed = true;
                }
            }
        });
    }

    fn show_audio_tab(&mut self, ui: &mut Ui, cfg: &mut AppConfig, actions: &mut StudioActions) {
        section_heading(ui, "Mechanical Keyboard Switch Sound");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for profile in SwitchProfile::ALL {
                let selected = cfg.audio.switch_profile == profile;
                let btn = egui::Button::new(RichText::new(profile.label()).size(12.5).color(
                    if selected {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    },
                ))
                .fill(if selected {
                    Color32::from_rgb(0xC6, 0xCB, 0x7C)
                } else {
                    Color32::from_rgb(0x2B, 0x2A, 0x32)
                })
                .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    cfg.audio.switch_profile = profile;
                    actions.audio_changed = true;
                    actions.config_changed = true;
                    if profile != SwitchProfile::Off {
                        actions.preview_switch = true;
                    }
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut key_vol = cfg.audio.key_volume as f32;
            if ui
                .add(
                    Slider::new(&mut key_vol, 0.0..=100.0)
                        .suffix("%")
                        .text("Key Volume"),
                )
                .changed()
            {
                cfg.audio.key_volume = key_vol.round().clamp(0.0, 100.0) as u8;
                actions.audio_changed = true;
                actions.config_changed = true;
            }
            if ui
                .add_enabled(
                    cfg.audio.switch_profile != SwitchProfile::Off,
                    egui::Button::new("Test Key"),
                )
                .clicked()
            {
                actions.preview_switch = true;
            }
        });

        ui.add_space(12.0);
        section_heading(ui, "Mouse Click & Scroll Wheel Audio");
        ui.horizontal(|ui| {
            if ui
                .checkbox(
                    &mut cfg.audio.mouse_click_sound,
                    "Mouse Click Micro-Switch (32 ms)",
                )
                .changed()
            {
                actions.audio_changed = true;
                actions.config_changed = true;
            }
            if ui.button("Test Click").clicked() {
                actions.preview_mouse_click = true;
            }
        });
        ui.horizontal(|ui| {
            if ui
                .checkbox(
                    &mut cfg.audio.scroll_tick_sound,
                    "Scroll Wheel Detent Tick (18 ms)",
                )
                .changed()
            {
                actions.audio_changed = true;
                actions.config_changed = true;
            }
            if ui.button("Test Scroll").clicked() {
                actions.preview_scroll_tick = true;
            }
        });
        let mut mouse_vol = cfg.audio.mouse_volume as f32;
        if ui
            .add(
                Slider::new(&mut mouse_vol, 0.0..=100.0)
                    .suffix("%")
                    .text("Mouse & Scroll Volume"),
            )
            .changed()
        {
            cfg.audio.mouse_volume = mouse_vol.round().clamp(0.0, 100.0) as u8;
            actions.audio_changed = true;
            actions.config_changed = true;
        }

        ui.add_space(12.0);
        section_heading(ui, "Maru Purr Synthesizer");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for mode in PurrMode::ALL {
                let selected = cfg.audio.purr_mode == mode;
                let btn =
                    egui::Button::new(RichText::new(mode.label()).size(12.5).color(if selected {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    }))
                    .fill(if selected {
                        Color32::from_rgb(0xF5, 0xA8, 0x3D)
                    } else {
                        Color32::from_rgb(0x2B, 0x2A, 0x32)
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    cfg.audio.purr_mode = mode;
                    actions.audio_changed = true;
                    actions.config_changed = true;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut purr_vol = cfg.audio.purr_volume as f32;
            if ui
                .add(
                    Slider::new(&mut purr_vol, 0.0..=100.0)
                        .suffix("%")
                        .text("Purr Volume"),
                )
                .changed()
            {
                cfg.audio.purr_volume = purr_vol.round().clamp(0.0, 100.0) as u8;
                actions.audio_changed = true;
                actions.config_changed = true;
            }
            if ui.button("Test Purr (1.8s)").clicked() {
                actions.preview_purr = true;
            }
        });

        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "Zero-asset 48 kHz modal synthesis (0 audio files). Output stream opens lazily \
                 and auto-releases after 1.8 s of silence; purring pauses automatically when Maru \
                 is angry, dizzy, or hidden.",
            )
            .size(11.5)
            .color(Color32::from_rgb(0x9A, 0x94, 0x8A)),
        );
    }

    fn show_system_tab(&mut self, ui: &mut Ui, cfg: &mut AppConfig, actions: &mut StudioActions) {
        section_heading(ui, "Overlay Window");
        if ui
            .checkbox(&mut cfg.always_on_top, "Always on Top")
            .changed()
        {
            actions.topmost_changed = true;
            actions.config_changed = true;
        }
        if ui
            .checkbox(
                &mut cfg.full_click_through,
                "Full Click-Through (Ctrl+Alt+Shift+P)",
            )
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(
                &mut cfg.auto_hide_fullscreen,
                "Auto-Hide in Fullscreen Apps",
            )
            .changed()
        {
            actions.config_changed = true;
        }
        if ui
            .checkbox(&mut self.autostart_enabled, "Start with Windows")
            .changed()
            && !autostart::set_autostart_enabled(self.autostart_enabled)
        {
            self.autostart_enabled = autostart::is_autostart_enabled();
        }

        ui.add_space(10.0);
        if ui.button("Reset Maru Position to Bottom-Right").clicked() {
            actions.reset_position = true;
        }

        ui.add_space(14.0);
        section_heading(ui, "Streaming & OBS Capture");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for mode in ObsCaptureMode::ALL {
                let selected = cfg.obs_capture_mode == mode;
                let btn =
                    egui::Button::new(RichText::new(mode.label()).size(12.0).color(if selected {
                        Color32::from_rgb(0x18, 0x17, 0x1B)
                    } else {
                        Color32::from_rgb(0xEB, 0xE6, 0xDC)
                    }))
                    .fill(if selected {
                        Color32::from_rgb(0xC6, 0xCB, 0x7C)
                    } else {
                        Color32::from_rgb(0x2B, 0x2A, 0x32)
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add(btn).clicked() {
                    cfg.obs_capture_mode = mode;
                    actions.obs_changed = true;
                    actions.config_changed = true;
                }
            }
        });
        ui.add_space(4.0);
        if ui
            .add_enabled(
                cfg.obs_capture_mode == ObsCaptureMode::Transparent,
                egui::Checkbox::new(
                    &mut cfg.obs_hide_desktop,
                    "Hide on Desktop while streaming (OBS Transparent)",
                ),
            )
            .changed()
        {
            actions.obs_changed = true;
            actions.config_changed = true;
        }
        ui.label(
            RichText::new(
                "OBS Transparent strips WS_EX_TOOLWINDOW for Window Capture (WGC + Allow Transparency). \
                 OBS Green Screen opens a fresh non-layered #00FF00 window ready for Chroma Key.",
            )
            .size(11.0)
            .color(Color32::from_rgb(0x9A, 0x94, 0x8A)),
        );

        ui.add_space(14.0);
        section_heading(ui, "Desktop Shortcuts & Tips");
        for tip in [
            "- Drag Maru with left click to reposition anywhere (even across monitors).",
            "- Scroll mouse wheel directly over Maru to resize smoothly.",
            "- Double-click Maru to toggle QWERTY keycap legends instantly.",
            "- Hold Alt while clicking/right-clicking to temporarily unlock Full Click-Through.",
            "- Closing this Settings Studio frees 100% of UI memory immediately.",
        ] {
            ui.label(
                RichText::new(tip)
                    .size(12.0)
                    .color(Color32::from_rgb(0xC2, 0xBC, 0xB2)),
            );
            ui.add_space(3.0);
        }
    }
}

fn section_heading(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(14.5)
            .strong()
            .color(Color32::from_rgb(0xF3, 0xEE, 0xE2)),
    );
    ui.add_space(4.0);
}
