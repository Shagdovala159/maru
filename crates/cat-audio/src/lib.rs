//! Zero-asset 48 kHz procedural audio DSP and lazy `cpal` playback engine for Maru Desktop.
//!
//! Includes:
//! - Procedural keyboard switch synthesis (`Linear`, `Tactile`, `Clicky`, `Mahjong`, `Piano`)
//! - Optional mouse micro-switch click (`32 ms`) & scroll-wheel detent tick (`18 ms`, `>= 22 ms` rate limit)
//! - Continuous asymmetric-breath `PurrSynth` (`2.45 s` cycle) with Red-Line #10 anger/dizzy/hidden hard veto
//! - Lock-free `rtrb` SPSC audio callback + 24-voice polyphony + `tanh()` soft limiter
//! - 1.8 s idle audio device auto-release & 500–1500 ms transient failure retry backoff

pub mod dsp;
pub mod engine;
pub mod lifecycle;

pub use dsp::{
    AudioCommand, AudioConfig, AudioMixer, Clip, KEY_VARIANTS, MAX_VOICES, MOUSE_VARIANTS,
    PIANO_NOTE_COUNT, PIANO_SCALE_HZ, PurrMode, PurrSynth, SAMPLE_RATE, SCROLL_RATE_LIMIT_SECS,
    SCROLL_VARIANTS, SoundBank, SwitchProfile, purr_target_level, synthesize_key,
    synthesize_mouse_click, synthesize_piano_note, synthesize_scroll_tick, volume_gain,
};
pub use engine::AudioEngine;
pub use lifecycle::{
    IDLE_RELEASE_SECS, LifecycleAction, OPEN_RETRY_BACKOFF_SECS, STREAM_ERROR_BACKOFF_SECS,
    StreamLifecycle, StreamPhase,
};
