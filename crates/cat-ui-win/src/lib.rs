//! On-demand Windows Settings & Live **"Recolor Everything" Studio** (`egui` + CPU DIB).
//!
//! Spawns only when opened by the user and drops 100% of UI memory, fonts, and handles on close.

pub mod rasterizer;
pub mod studio_ui;
#[cfg(windows)]
pub mod window;

pub use studio_ui::{ColorSlot, PreviewDemoState, StudioActions, StudioState, StudioTab};
#[cfg(windows)]
pub use window::SettingsWindow;
