//! Persisted configuration (`config.toml`) with atomic save and Red-Line #10 startup safety.

use cat_audio::AudioConfig;
use cat_character::DeskTheme;
use cat_physics::PhysicsConfig;
use cat_rig::DeskHandedness;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
    pub scale: f32,
    pub rotation_deg: f32,
    pub flip_horizontal: bool,
    pub always_on_top: bool,
    pub full_click_through: bool,
    pub auto_hide_fullscreen: bool,
    pub handedness: DeskHandedness,
    pub level_keyboard: bool,
    pub show_key_pills: bool,
    pub show_mouse_pills: bool,
    pub marquee_enabled: bool,
    pub white_sticker_outline: bool,
    pub cozy_tuck_paw: bool,
    pub cozy_appreciation: bool,
    pub foot_easter_egg: bool,
    pub tail_easter_egg: bool,
    pub pet_interaction: bool,
    pub enable_anger: bool,
    pub enable_drag_animation: bool,
    pub always_hunt: bool,
    pub auto_headphones_on_music: bool,
    pub theme: DeskTheme,
    pub audio: AudioConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            pos_x: None,
            pos_y: None,
            scale: 1.0,
            rotation_deg: 0.0,
            flip_horizontal: false,
            always_on_top: true,
            full_click_through: false,
            auto_hide_fullscreen: false,
            handedness: DeskHandedness::RightHanded,
            level_keyboard: true,
            show_key_pills: true,
            show_mouse_pills: true,
            marquee_enabled: false,
            white_sticker_outline: false,
            cozy_tuck_paw: true,
            cozy_appreciation: true,
            foot_easter_egg: true,
            tail_easter_egg: true,
            pet_interaction: true,
            enable_anger: true,
            enable_drag_animation: true,
            always_hunt: false,
            auto_headphones_on_music: true,
            theme: DeskTheme::cozy_cream_lime(),
            audio: AudioConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn to_physics_config(&self) -> PhysicsConfig {
        PhysicsConfig {
            handedness: self.handedness,
            level_keyboard: self.level_keyboard,
            white_sticker_outline: self.white_sticker_outline,
            flip_horizontal: self.flip_horizontal,
            rotation_deg: self.rotation_deg,
            show_key_pills: self.show_key_pills,
            show_mouse_pills: self.show_mouse_pills,
            marquee_enabled: self.marquee_enabled,
            cozy_tuck_paw: self.cozy_tuck_paw,
            cozy_appreciation: self.cozy_appreciation,
            foot_easter_egg: self.foot_easter_egg,
            tail_easter_egg: self.tail_easter_egg,
            pet_interaction: self.pet_interaction,
            enable_anger: self.enable_anger,
            enable_drag_animation: self.enable_drag_animation,
            always_hunt: self.always_hunt,
            auto_headphones_on_music: self.auto_headphones_on_music,
        }
    }

    pub fn config_path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("LOCALAPPDATA"))?;
        Some(PathBuf::from(base).join("MaruDesktop").join("config.toml"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut cfg: Self = toml::from_str(&raw).unwrap_or_default();
        cfg.scale = cfg.scale.clamp(0.45, 2.50);
        cfg
    }

    /// Writes `config.toml` atomically via a temporary file in the same directory.
    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(serialized) = toml::to_string_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("toml.tmp");
        if fs::write(&tmp, &serialized).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&path);
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &serialized);
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}
