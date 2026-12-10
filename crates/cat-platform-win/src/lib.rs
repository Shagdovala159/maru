//! Windows 10/11 native platform host for Maru Desktop:
//! layered transparent overlay, premultiplied BGRA DIB presentation, 3-layer global input,
//! native system tray, click-through unlock paths, and anti-starvation event loop.

pub mod config;

#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod dib;
#[cfg(windows)]
pub mod dpi;
#[cfg(windows)]
pub mod gamepad;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod keymap;
#[cfg(windows)]
pub mod music;
#[cfg(windows)]
pub mod overlay;
#[cfg(windows)]
pub mod password;
#[cfg(windows)]
pub mod stats;
#[cfg(windows)]
pub mod tray;

pub use config::{AppConfig, ObsCaptureMode};
#[cfg(windows)]
pub use keymap::layout_key_badge;
#[cfg(windows)]
pub use overlay::{OverlayDelegate, RunOptions, SettingsPollResult, run_overlay_app};
#[cfg(windows)]
pub use stats::DailyStats;
