//! Pure-Rust behavioral configuration consumed by `CatPhysics` (zero OS dependencies).

use cat_rig::{DeskHandedness, GamepadMode, TabletMode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhysicsConfig {
    pub handedness: DeskHandedness,
    pub level_keyboard: bool,
    pub white_sticker_outline: bool,
    pub flip_horizontal: bool,
    pub rotation_deg: f32,
    pub show_key_pills: bool,
    pub show_mouse_pills: bool,
    pub marquee_enabled: bool,
    pub cozy_tuck_paw: bool,
    pub cozy_appreciation: bool,
    pub foot_easter_egg: bool,
    pub tail_easter_egg: bool,
    pub pet_interaction: bool,
    pub enable_anger: bool,
    pub enable_drag_animation: bool,
    pub always_hunt: bool,
    pub auto_headphones_on_music: bool,
    pub password_privacy: bool,
    pub tablet_mode: TabletMode,
    pub gamepad_mode: GamepadMode,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            handedness: DeskHandedness::RightHanded,
            level_keyboard: true,
            white_sticker_outline: false,
            flip_horizontal: false,
            rotation_deg: 0.0,
            show_key_pills: true,
            show_mouse_pills: true,
            marquee_enabled: false,
            cozy_tuck_paw: true,
            cozy_appreciation: true,
            foot_easter_egg: true,
            tail_easter_egg: true,
            pet_interaction: true,
            enable_anger: true,
            enable_drag_animation: true,
            always_hunt: false,
            auto_headphones_on_music: true,
            password_privacy: true,
            tablet_mode: TabletMode::Auto,
            gamepad_mode: GamepadMode::Auto,
        }
    }
}

/// Window rectangle in physical screen pixels for accurate eye/head tracking toward the global cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowBounds {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width: 360.0,
            height: 320.0,
        }
    }
}
