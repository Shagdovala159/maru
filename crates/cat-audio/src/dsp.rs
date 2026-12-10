//! Zero-asset 48 kHz procedural DSP for mechanical switches, mouse micro-switches,
//! scroll wheel detents, and Maru's continuous asymmetric-breath purr synthesizer.
//!
//! 100% Pure Rust, zero OS dependencies — shared across Windows and future macOS (`cat-ffi`).

use rtrb::Consumer;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Canonical synthesis sample rate (matches KuroCat `KeySound.hpp`).
pub const SAMPLE_RATE: u32 = 48_000;
/// Maximum simultaneous voices mixed before dropping the oldest voice.
pub const MAX_VOICES: usize = 24;
/// Number of pre-rendered randomized variants per `down/up x normal/wide` key category.
pub const KEY_VARIANTS: usize = 6;
/// Number of pre-rendered randomized variants per `down/up` mouse micro-switch clip.
pub const MOUSE_VARIANTS: usize = 4;
/// Number of pre-rendered randomized variants per `up/down` scroll wheel detent clip.
pub const SCROLL_VARIANTS: usize = 4;
/// Number of pre-rendered pentatonic piano notes spanning 2+ octaves (C4..D6).
pub const PIANO_NOTE_COUNT: usize = 12;
/// C-major pentatonic scale frequencies (Hz) for zero-dissonance musical typing (`C4..D6`).
pub const PIANO_SCALE_HZ: [f32; PIANO_NOTE_COUNT] = [
    261.63,  // C4
    293.66,  // D4
    329.63,  // E4
    392.00,  // G4
    440.00,  // A4
    523.25,  // C5
    587.33,  // D5
    659.25,  // E5
    783.99,  // G5
    880.00,  // A5
    1046.50, // C6
    1174.66, // D6
];
/// Minimum spacing (22 ms) between scroll detent ticks so free-spinning wheels stay gentle.
pub const SCROLL_RATE_LIMIT_SECS: f64 = 0.022;

/// Persisted keyboard switch audio profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum SwitchProfile {
    #[default]
    Off = 0,
    Linear = 1,
    Tactile = 2,
    Clicky = 3,
    Mahjong = 4,
    Piano = 5,
}

impl SwitchProfile {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Linear,
        Self::Tactile,
        Self::Clicky,
        Self::Mahjong,
        Self::Piano,
    ];

    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Linear,
            2 => Self::Tactile,
            3 => Self::Clicky,
            4 => Self::Mahjong,
            5 => Self::Piano,
            _ => Self::Off,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Linear => "Linear (Red)",
            Self::Tactile => "Tactile (Brown)",
            Self::Clicky => "Clicky (Blue)",
            Self::Mahjong => "Mahjong (PBT/POM)",
            Self::Piano => "Piano (Acoustic)",
        }
    }
}

/// Persisted continuous cat purring mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum PurrMode {
    Off = 0,
    #[default]
    PetOrSleep = 1,
    Ambient = 2,
}

impl PurrMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::PetOrSleep, Self::Ambient];

    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Off,
            2 => Self::Ambient,
            _ => Self::PetOrSleep,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::PetOrSleep => "Pet or Sleep",
            Self::Ambient => "Ambient",
        }
    }
}

/// Complete persisted audio configuration stored inside `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub switch_profile: SwitchProfile,
    pub key_volume: u8,
    pub mouse_click_sound: bool,
    pub scroll_tick_sound: bool,
    pub mouse_volume: u8,
    pub purr_mode: PurrMode,
    pub purr_volume: u8,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            switch_profile: SwitchProfile::Off,
            key_volume: 65,
            mouse_click_sound: false,
            scroll_tick_sound: false,
            mouse_volume: 55,
            purr_mode: PurrMode::PetOrSleep,
            purr_volume: 55,
        }
    }
}

/// Perceptual volume slider (`0..=100`) mapped to linear amplitude (`v^2`) so 50 feels like half.
#[inline]
pub fn volume_gain(volume: u8) -> f32 {
    let v = (volume.min(100) as f32) / 100.0;
    v * v
}

/// Unified mood -> normalized purr intensity `[0, 1]` shared across platforms.
///
/// Red-Line #10 hard veto: anger (`> 0.08`), dizziness (`> 0.08`), or hidden window always stops
/// purring immediately.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn purr_target_level(
    mode: PurrMode,
    pet_intensity: f32,
    sleepiness: f32,
    lie_intensity: f32,
    anger_intensity: f32,
    dizzy_intensity: f32,
    scruff_dizzy_intensity: f32,
    visible: bool,
) -> f32 {
    if !visible || mode == PurrMode::Off {
        return 0.0;
    }
    if anger_intensity > 0.08 || dizzy_intensity.max(scruff_dizzy_intensity) > 0.08 {
        return 0.0;
    }
    let pet = ((pet_intensity - 0.10) / 0.55).clamp(0.0, 1.0);
    let sleep =
        (((sleepiness - 0.50) / 0.40).clamp(0.0, 1.0) * 0.85).max(lie_intensity.clamp(0.0, 1.0));
    let cozy = pet.max(sleep);
    match mode {
        PurrMode::Off => 0.0,
        PurrMode::PetOrSleep => cozy,
        PurrMode::Ambient => 0.58 + 0.42 * cozy,
    }
}

/// Pre-rendered mono PCM clip synthesized at [`SAMPLE_RATE`] (48 kHz).
#[derive(Debug, Clone)]
pub struct Clip {
    pub samples: Vec<f32>,
}

/// Small deterministic LCG matching KuroCat `KeySound.hpp` so every platform renders identical clips.
#[derive(Debug, Clone, Copy)]
struct Rng {
    state: u32,
}

impl Rng {
    #[inline]
    const fn new(seed: u32) -> Self {
        Self {
            state: seed.wrapping_mul(2_654_435_761).wrapping_add(1),
        }
    }

    #[inline]
    fn uniform(&mut self) -> f32 {
        self.state = self
            .state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        ((self.state >> 8) & 0x00FF_FFFF) as f32 / (0x00FF_FFFF as f32)
    }

    #[inline]
    fn bipolar(&mut self) -> f32 {
        self.uniform() * 2.0 - 1.0
    }
}

#[derive(Debug, Clone, Copy)]
struct Mode {
    at: f32,
    freq: f32,
    amp: f32,
    tau: f32,
    attack: f32,
}

#[derive(Debug, Clone, Copy)]
struct Impact {
    at: f32,
    amp: f32,
    low_hz: f32,
    high_hz: f32,
    tau: f32,
}

fn add_mode(out: &mut [f32], m: Mode) {
    if m.amp <= 0.0 || m.freq <= 0.0 || m.tau <= 0.0 {
        return;
    }
    let sr = SAMPLE_RATE as f32;
    let start = (m.at * sr) as usize;
    if start >= out.len() {
        return;
    }
    let inv_tau = 1.0 / m.tau;
    let inv_atk = if m.attack > 1e-6 { 1.0 / m.attack } else { 0.0 };
    let omega = TAU * m.freq;
    for (offset, sample) in out[start..].iter_mut().enumerate() {
        let t = (offset as f32) / sr;
        let decay = (-t * inv_tau).exp();
        if decay < 1e-4 {
            break;
        }
        let atk = if inv_atk > 0.0 {
            1.0 - (-t * inv_atk).exp()
        } else {
            1.0
        };
        *sample += m.amp * atk * decay * (omega * t).sin();
    }
}

fn add_impact(out: &mut [f32], imp: Impact, rng: &mut Rng) {
    if imp.amp <= 0.0 || imp.tau <= 0.0 {
        return;
    }
    let sr = SAMPLE_RATE as f32;
    let start = (imp.at * sr) as usize;
    if start >= out.len() {
        return;
    }
    let a_low = 1.0 - (-TAU * imp.low_hz / sr).exp();
    let a_high = if imp.high_hz > 0.0 {
        1.0 - (-TAU * imp.high_hz / sr).exp()
    } else {
        0.0
    };
    let inv_tau = 1.0 / imp.tau;
    let mut lp = 0.0_f32;
    let mut hp_state = 0.0_f32;
    for (offset, sample) in out[start..].iter_mut().enumerate() {
        let t = (offset as f32) / sr;
        let env = (-t * inv_tau).exp();
        if env < 1e-4 {
            break;
        }
        lp += a_low * (rng.bipolar() - lp);
        let mut x = lp;
        if a_high > 0.0 {
            hp_state += a_high * (x - hp_state);
            x -= hp_state;
        }
        *sample += imp.amp * env * x;
    }
}

fn apply_ceiling_and_fade(samples: &mut [f32], base_gain: f32, ceiling: f32, fade_samples: usize) {
    let mut raw_peak = 1e-6_f32;
    for &s in samples.iter() {
        raw_peak = raw_peak.max(s.abs());
    }
    let gain = base_gain * (ceiling / (base_gain * raw_peak).max(1e-6)).min(1.0);
    let len = samples.len();
    let fade = fade_samples.min(len);
    for (i, sample) in samples.iter_mut().enumerate() {
        let mut g = gain;
        let left = len - i;
        if left < fade && fade > 0 {
            g *= (left as f32) / (fade as f32);
        }
        *sample *= g;
    }
}

/// Synthesizes a warm procedural acoustic/felt piano note at `freq_hz` (48 kHz) using
/// stiff-string inharmonicity, unison string detuning, 1/7th hammer-node partial shaping,
/// and a soft soundboard/felt hammer transient.
pub fn synthesize_piano_note(freq_hz: f32, wide: bool, seed: u32) -> Clip {
    let freq = freq_hz.clamp(110.0, 2_400.0);
    let rng_seed = seed
        .wrapping_mul(29)
        .wrapping_add(if wide { 0x5049_0002 } else { 0x5049_0001 });
    let mut rng = Rng::new(rng_seed);

    let level = 1.0 + 0.04 * rng.bipolar();
    let duration = if wide { 0.42 } else { 0.34 };
    let mut samples = vec![0.0_f32; (duration * SAMPLE_RATE as f32) as usize];

    // Real steel piano strings have subtle stiffness inharmonicity B that rises in the treble.
    let b_coeff = 0.00022 + ((freq - 260.0) / 1000.0).clamp(0.0, 1.0) * 0.00025;
    let decay_scale = (440.0 / freq).powf(0.32).clamp(0.68, 1.32) * if wide { 1.12 } else { 1.0 };

    // Slight organic micro-detune per render seed (~±0.5 cent).
    let base_freq = freq * (1.0 + 0.0003 * rng.bipolar());

    let mut modes = Vec::with_capacity(12);

    // Partial 1 (fundamental): unison pair (~±1 cent beating) + two-stage prompt/aftersound decay.
    let f1 = base_freq * (1.0 + b_coeff).sqrt();
    modes.push(Mode {
        at: 0.0,
        freq: f1 * 0.99945,
        amp: 0.56,
        tau: 0.24 * decay_scale,
        attack: 0.0014,
    });
    modes.push(Mode {
        at: 0.0,
        freq: f1 * 1.00055,
        amp: 0.44,
        tau: 0.16 * decay_scale,
        attack: 0.0014,
    });

    // Partial 2 (octave): subtle unison pair for singing warmth.
    let f2 = 2.0 * base_freq * (1.0 + 4.0 * b_coeff).sqrt();
    if f2 < 16_000.0 {
        let rolloff2 = (520.0 / f2).min(1.0).powf(0.35);
        modes.push(Mode {
            at: 0.0,
            freq: f2 * 0.9996,
            amp: 0.34 * rolloff2,
            tau: 0.145 * decay_scale,
            attack: 0.0011,
        });
        modes.push(Mode {
            at: 0.0,
            freq: f2 * 1.0007,
            amp: 0.13 * rolloff2,
            tau: 0.085 * decay_scale,
            attack: 0.0011,
        });
    }

    // Upper partials 3..=8 with natural 1/7th hammer-position suppression on partial 7.
    let upper_partials: [(u32, f32, f32, f32); 6] = [
        (3, 0.22, 0.095, 0.0010),
        (4, 0.11, 0.058, 0.0009),
        (5, 0.058, 0.036, 0.0008),
        (6, 0.028, 0.022, 0.0007),
        (7, 0.006, 0.012, 0.0007),
        (8, 0.014, 0.011, 0.0006),
    ];
    for (n, amp, tau, attack) in upper_partials {
        let nf = n as f32;
        let f_n = nf * base_freq * (1.0 + b_coeff * nf * nf).sqrt();
        if f_n >= 16_000.0 {
            break;
        }
        let rolloff = (520.0 / f_n).min(1.0).powf(0.45);
        modes.push(Mode {
            at: 0.0,
            freq: f_n,
            amp: amp * rolloff,
            tau: tau * decay_scale,
            attack,
        });
    }

    // Wooden soundboard knock beneath the string strike.
    modes.push(Mode {
        at: 0.0,
        freq: 148.0 * (1.0 + 0.03 * rng.bipolar()),
        amp: 0.085,
        tau: 0.012,
        attack: 0.0004,
    });

    for m in modes {
        add_mode(&mut samples, m);
    }

    // Soft felt hammer strike transient.
    add_impact(
        &mut samples,
        Impact {
            at: 0.0,
            amp: 0.042,
            low_hz: 1300.0,
            high_hz: 150.0,
            tau: 0.0022,
        },
        &mut rng,
    );

    let fade = if wide {
        (SAMPLE_RATE / 25) as usize // ~40 ms smooth tail fade
    } else {
        (SAMPLE_RATE / 31) as usize // ~32 ms smooth tail fade
    };
    apply_ceiling_and_fade(&mut samples, 0.95 * level, 0.36, fade);

    Clip { samples }
}

/// Synthesizes one keyboard press (`down = true`) or release (`down = false`) clip using
/// damped modal cavity resonators and ceiling-only gain (or acoustic piano synthesis for `Piano`).
pub fn synthesize_key(profile: SwitchProfile, down: bool, wide: bool, seed: u32) -> Clip {
    if profile == SwitchProfile::Off {
        return Clip {
            samples: Vec::new(),
        };
    }

    if profile == SwitchProfile::Piano && down {
        // Normal keys pick upper-mid pentatonic (C5..C6); wide keys pick warm bass octave (C4..C5).
        let base_idx = if wide { 0 } else { 5 };
        let offset = (seed.saturating_sub(1) as usize) % 6;
        let freq = PIANO_SCALE_HZ[(base_idx + offset) % PIANO_NOTE_COUNT];
        return synthesize_piano_note(freq, wide, seed);
    }

    let rng_seed = seed
        .wrapping_mul(4)
        .wrapping_add(u32::from(!down))
        .wrapping_add(if wide { 2 } else { 0 })
        .wrapping_add((profile as u32).wrapping_mul(977));
    let mut rng = Rng::new(rng_seed);

    let pitch_jitter = if profile == SwitchProfile::Mahjong {
        0.028
    } else {
        0.035
    };
    let pitch = (1.0 + pitch_jitter * rng.bipolar()) * if wide { 0.88 } else { 1.0 };
    let level = (1.0 + 0.06 * rng.bipolar()) * if wide { 0.95 } else { 1.0 };
    let duration = if profile == SwitchProfile::Piano {
        // Soft piano key felt-damper release (`down == false`).
        if wide { 0.055 } else { 0.045 }
    } else if down {
        if wide { 0.085 } else { 0.075 }
    } else if wide {
        0.065
    } else {
        0.055
    };

    let mut samples = vec![0.0_f32; (duration * SAMPLE_RATE as f32) as usize];

    let rel_amp = if down { 1.0 } else { 0.45 };
    let rel_freq = if down { 1.0 } else { 1.08 };
    let rel_tau = if down { 1.0 } else { 0.55 };
    let f_scale = pitch * rel_freq;

    let mut modes = Vec::with_capacity(6);
    let mut impacts = Vec::with_capacity(2);

    match profile {
        SwitchProfile::Linear => {
            modes.push(Mode {
                at: 0.000,
                freq: 190.0 * f_scale,
                amp: 0.30 * rel_amp,
                tau: 0.018 * rel_tau,
                attack: 0.00030,
            });
            modes.push(Mode {
                at: 0.000,
                freq: 420.0 * f_scale,
                amp: 0.10 * rel_amp,
                tau: 0.009 * rel_tau,
                attack: 0.00030,
            });
            modes.push(Mode {
                at: 0.000,
                freq: 900.0 * f_scale,
                amp: 0.025 * rel_amp,
                tau: 0.003 * rel_tau,
                attack: 0.00030,
            });
            impacts.push(Impact {
                at: 0.000,
                amp: 0.015 * rel_amp,
                low_hz: 1200.0 * pitch,
                high_hz: 0.0,
                tau: 0.0008 * rel_tau,
            });
        }
        SwitchProfile::Tactile => {
            if down {
                modes.push(Mode {
                    at: 0.000,
                    freq: 720.0 * f_scale,
                    amp: 0.18,
                    tau: 0.005,
                    attack: 0.00015,
                });
                modes.push(Mode {
                    at: 0.000,
                    freq: 1250.0 * f_scale,
                    amp: 0.07,
                    tau: 0.003,
                    attack: 0.00015,
                });
                impacts.push(Impact {
                    at: 0.000,
                    amp: 0.020,
                    low_hz: 2600.0 * pitch,
                    high_hz: 500.0,
                    tau: 0.0006,
                });
                modes.push(Mode {
                    at: 0.006,
                    freq: 310.0 * f_scale,
                    amp: 0.24,
                    tau: 0.012,
                    attack: 0.00020,
                });
                modes.push(Mode {
                    at: 0.006,
                    freq: 950.0 * f_scale,
                    amp: 0.09,
                    tau: 0.006,
                    attack: 0.00020,
                });
                impacts.push(Impact {
                    at: 0.006,
                    amp: 0.012,
                    low_hz: 1800.0 * pitch,
                    high_hz: 200.0,
                    tau: 0.0005,
                });
            } else {
                modes.push(Mode {
                    at: 0.000,
                    freq: 310.0 * f_scale,
                    amp: 0.24 * rel_amp,
                    tau: 0.012 * rel_tau,
                    attack: 0.00020,
                });
                modes.push(Mode {
                    at: 0.000,
                    freq: 780.0 * f_scale,
                    amp: 0.12 * rel_amp,
                    tau: 0.005 * rel_tau,
                    attack: 0.00018,
                });
                impacts.push(Impact {
                    at: 0.000,
                    amp: 0.009,
                    low_hz: 2200.0 * pitch,
                    high_hz: 400.0,
                    tau: 0.0005,
                });
            }
        }
        SwitchProfile::Clicky => {
            if down {
                modes.push(Mode {
                    at: 0.000,
                    freq: 2900.0 * f_scale,
                    amp: 0.22,
                    tau: 0.0020,
                    attack: 0.00008,
                });
                modes.push(Mode {
                    at: 0.000,
                    freq: 4700.0 * f_scale,
                    amp: 0.11,
                    tau: 0.0012,
                    attack: 0.00008,
                });
                impacts.push(Impact {
                    at: 0.000,
                    amp: 0.028,
                    low_hz: 6500.0 * pitch,
                    high_hz: 1800.0,
                    tau: 0.0004,
                });
                modes.push(Mode {
                    at: 0.008,
                    freq: 260.0 * f_scale,
                    amp: 0.24,
                    tau: 0.010,
                    attack: 0.00018,
                });
                modes.push(Mode {
                    at: 0.008,
                    freq: 760.0 * f_scale,
                    amp: 0.08,
                    tau: 0.004,
                    attack: 0.00018,
                });
                impacts.push(Impact {
                    at: 0.008,
                    amp: 0.014,
                    low_hz: 2200.0 * pitch,
                    high_hz: 0.0,
                    tau: 0.0005,
                });
            } else {
                modes.push(Mode {
                    at: 0.000,
                    freq: 2900.0 * f_scale,
                    amp: 0.22 * rel_amp,
                    tau: 0.0020 * rel_tau,
                    attack: 0.00008,
                });
                modes.push(Mode {
                    at: 0.000,
                    freq: 4700.0 * f_scale,
                    amp: 0.11 * rel_amp,
                    tau: 0.0012 * rel_tau,
                    attack: 0.00008,
                });
                modes.push(Mode {
                    at: 0.004,
                    freq: 260.0 * f_scale,
                    amp: 0.18 * rel_amp,
                    tau: 0.010 * rel_tau,
                    attack: 0.00018,
                });
                impacts.push(Impact {
                    at: 0.000,
                    amp: 0.012,
                    low_hz: 5800.0 * pitch,
                    high_hz: 1800.0,
                    tau: 0.00035,
                });
            }
        }
        SwitchProfile::Mahjong => {
            let cavity_shift = 1.0 + 0.04 * rng.bipolar();
            let main_hz = (780.0 * cavity_shift) * f_scale;
            let warm_hz = (320.0 * cavity_shift) * f_scale;
            modes.push(Mode {
                at: 0.000,
                freq: main_hz,
                amp: 0.28 * rel_amp,
                tau: 0.012 * rel_tau,
                attack: 0.00015,
            });
            modes.push(Mode {
                at: 0.000,
                freq: warm_hz,
                amp: 0.18 * rel_amp,
                tau: 0.018 * rel_tau,
                attack: 0.00015,
            });
            modes.push(Mode {
                at: 0.000,
                freq: 1450.0 * f_scale,
                amp: 0.055 * rel_amp,
                tau: 0.004 * rel_tau,
                attack: 0.00015,
            });
            impacts.push(Impact {
                at: 0.000,
                amp: 0.0025 * rel_amp,
                low_hz: 2400.0 * pitch,
                high_hz: 400.0,
                tau: 0.0003,
            });
        }
        SwitchProfile::Piano => {
            // Soft upright-piano key-return felt damper cushion (`down == false` only).
            modes.push(Mode {
                at: 0.000,
                freq: 155.0 * f_scale,
                amp: 0.058,
                tau: 0.008,
                attack: 0.00050,
            });
            modes.push(Mode {
                at: 0.000,
                freq: 380.0 * f_scale,
                amp: 0.028,
                tau: 0.004,
                attack: 0.00040,
            });
            impacts.push(Impact {
                at: 0.000,
                amp: 0.016,
                low_hz: 850.0 * pitch,
                high_hz: 120.0,
                tau: 0.0014,
            });
        }
        SwitchProfile::Off => {}
    }

    for m in modes {
        add_mode(&mut samples, m);
    }
    for imp in impacts {
        add_impact(&mut samples, imp, &mut rng);
    }

    let base_gain = 0.95 * level;
    let ceiling = if down { 0.36 } else { 0.18 };
    let fade = (SAMPLE_RATE / 250) as usize; // ~4 ms fade-out
    apply_ceiling_and_fade(&mut samples, base_gain, ceiling, fade);

    Clip { samples }
}

/// Synthesizes an optional crisp Omron/Kailh mouse micro-switch click (32 ms, Littleone extension).
pub fn synthesize_mouse_click(down: bool, seed: u32) -> Clip {
    let rng_seed = seed
        .wrapping_mul(17)
        .wrapping_add(if down { 0x4D43_0001 } else { 0x4D43_0002 });
    let mut rng = Rng::new(rng_seed);

    let pitch = 1.0 + 0.035 * rng.bipolar();
    let level = 1.0 + 0.05 * rng.bipolar();
    let rel_amp = if down { 1.0 } else { 0.55 };
    let rel_freq = if down { 1.0 } else { 1.12 };
    let rel_tau = if down { 1.0 } else { 0.72 };
    let f_scale = pitch * rel_freq;

    let duration = 0.032_f32;
    let mut samples = vec![0.0_f32; (duration * SAMPLE_RATE as f32) as usize];

    let modes = [
        Mode {
            at: 0.000,
            freq: 3400.0 * f_scale,
            amp: 0.24 * rel_amp,
            tau: 0.0012 * rel_tau,
            attack: 0.00006,
        },
        Mode {
            at: 0.000,
            freq: 680.0 * f_scale,
            amp: 0.16 * rel_amp,
            tau: 0.0040 * rel_tau,
            attack: 0.00014,
        },
        Mode {
            at: 0.000,
            freq: 5200.0 * f_scale,
            amp: 0.08 * rel_amp,
            tau: 0.0008 * rel_tau,
            attack: 0.00005,
        },
    ];
    for m in modes {
        add_mode(&mut samples, m);
    }
    add_impact(
        &mut samples,
        Impact {
            at: 0.000,
            amp: 0.022 * rel_amp,
            low_hz: 6200.0 * pitch,
            high_hz: 1600.0,
            tau: 0.00035,
        },
        &mut rng,
    );

    let ceiling = if down { 0.28 } else { 0.16 };
    let fade = (SAMPLE_RATE / 333) as usize; // ~3 ms fade-out
    apply_ceiling_and_fade(&mut samples, 0.92 * level, ceiling, fade);

    Clip { samples }
}

/// Synthesizes a subtle tactile scroll-wheel detent tick (18 ms, Littleone extension).
pub fn synthesize_scroll_tick(up: bool, seed: u32) -> Clip {
    let rng_seed = seed
        .wrapping_mul(31)
        .wrapping_add(if up { 0x5343_0001 } else { 0x5343_0002 });
    let mut rng = Rng::new(rng_seed);

    let dir_pitch = if up { 1.04 } else { 0.96 };
    let pitch = (1.0 + 0.03 * rng.bipolar()) * dir_pitch;
    let level = 1.0 + 0.05 * rng.bipolar();

    let duration = 0.018_f32;
    let mut samples = vec![0.0_f32; (duration * SAMPLE_RATE as f32) as usize];

    let modes = [
        Mode {
            at: 0.000,
            freq: 1450.0 * pitch,
            amp: 0.18,
            tau: 0.0022,
            attack: 0.00008,
        },
        Mode {
            at: 0.000,
            freq: 520.0 * pitch,
            amp: 0.14,
            tau: 0.0045,
            attack: 0.00012,
        },
    ];
    for m in modes {
        add_mode(&mut samples, m);
    }
    add_impact(
        &mut samples,
        Impact {
            at: 0.000,
            amp: 0.012,
            low_hz: 3200.0 * pitch,
            high_hz: 700.0,
            tau: 0.00025,
        },
        &mut rng,
    );

    let fade = (SAMPLE_RATE / 333) as usize; // ~3 ms fade-out
    apply_ceiling_and_fade(&mut samples, 0.90 * level, 0.16, fade);

    Clip { samples }
}

/// Pre-rendered randomized clip bank with strict non-repeating variant selection.
#[derive(Debug)]
pub struct SoundBank {
    profile: SwitchProfile,
    built_keys: bool,
    key_clips: [Option<Arc<Clip>>; 4 * KEY_VARIANTS],
    last_key_variants: [Option<usize>; 4],
    /// Pre-rendered 12-note C-major pentatonic piano bank (allocated only while `SwitchProfile::Piano` is active).
    piano_notes: Option<[Arc<Clip>; PIANO_NOTE_COUNT]>,
    mouse_clips: Option<[Arc<Clip>; 2 * MOUSE_VARIANTS]>,
    last_mouse_variants: [Option<usize>; 2],
    scroll_clips: Option<[Arc<Clip>; 2 * SCROLL_VARIANTS]>,
    last_scroll_variants: [Option<usize>; 2],
    counter: u32,
}

impl Default for SoundBank {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundBank {
    pub fn new() -> Self {
        Self {
            profile: SwitchProfile::Off,
            built_keys: false,
            key_clips: std::array::from_fn(|_| None),
            last_key_variants: [None; 4],
            piano_notes: None,
            mouse_clips: None,
            last_mouse_variants: [None; 2],
            scroll_clips: None,
            last_scroll_variants: [None; 2],
            counter: 1,
        }
    }

    pub fn profile(&self) -> SwitchProfile {
        self.profile
    }

    /// Rebuilds the 24 switch variants (and the 12-note piano bank when `Piano` is active)
    /// only when `profile` changes.
    pub fn set_profile(&mut self, profile: SwitchProfile) {
        if profile == self.profile && self.built_keys {
            return;
        }
        self.profile = profile;
        self.built_keys = true;
        self.last_key_variants = [None; 4];
        for kind in 0..4 {
            let down = (kind & 1) == 0;
            let wide = (kind & 2) != 0;
            for v in 0..KEY_VARIANTS {
                self.key_clips[kind * KEY_VARIANTS + v] = if profile == SwitchProfile::Off {
                    None
                } else {
                    Some(Arc::new(synthesize_key(
                        profile,
                        down,
                        wide,
                        (v + 1) as u32,
                    )))
                };
            }
        }
        self.piano_notes = if profile == SwitchProfile::Piano {
            Some(std::array::from_fn(|idx| {
                let wide_bass = idx < 5;
                Arc::new(synthesize_piano_note(
                    PIANO_SCALE_HZ[idx],
                    wide_bass,
                    (idx + 1) as u32,
                ))
            }))
        } else {
            None
        };
    }

    /// Returns the pre-rendered pentatonic piano clip for `note_index` when `SwitchProfile::Piano` is active.
    pub fn pick_piano_note(&mut self, note_index: usize) -> Option<Arc<Clip>> {
        if self.profile != SwitchProfile::Piano {
            return None;
        }
        if !self.built_keys {
            self.set_profile(self.profile);
        }
        self.piano_notes
            .as_ref()
            .map(|notes| Arc::clone(&notes[note_index % PIANO_NOTE_COUNT]))
    }

    fn next_non_repeating(counter: &mut u32, last: &mut Option<usize>, count: usize) -> usize {
        *counter = counter.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let mut variant = ((*counter >> 16) as usize) % count;
        if Some(variant) == *last {
            variant = (variant + 1) % count;
        }
        *last = Some(variant);
        variant
    }

    /// Picks a randomized key clip and its variant index, never repeating the same variant twice.
    pub fn pick_key_indexed(&mut self, down: bool, wide: bool) -> Option<(usize, Arc<Clip>)> {
        if self.profile == SwitchProfile::Off {
            return None;
        }
        if !self.built_keys {
            self.set_profile(self.profile);
        }
        let kind = usize::from(!down) + if wide { 2 } else { 0 };
        let variant = Self::next_non_repeating(
            &mut self.counter,
            &mut self.last_key_variants[kind],
            KEY_VARIANTS,
        );
        self.key_clips[kind * KEY_VARIANTS + variant]
            .as_ref()
            .map(|c| (variant, Arc::clone(c)))
    }

    pub fn pick_key(&mut self, down: bool, wide: bool) -> Option<Arc<Clip>> {
        self.pick_key_indexed(down, wide).map(|(_, c)| c)
    }

    /// Lazily builds and picks a non-repeating mouse click micro-switch clip.
    pub fn pick_mouse_click(&mut self, down: bool) -> Arc<Clip> {
        let clips = self.mouse_clips.get_or_insert_with(|| {
            std::array::from_fn(|idx| {
                let is_down = idx < MOUSE_VARIANTS;
                let v = (idx % MOUSE_VARIANTS) as u32 + 1;
                Arc::new(synthesize_mouse_click(is_down, v))
            })
        });
        let kind = usize::from(!down);
        let variant = Self::next_non_repeating(
            &mut self.counter,
            &mut self.last_mouse_variants[kind],
            MOUSE_VARIANTS,
        );
        Arc::clone(&clips[kind * MOUSE_VARIANTS + variant])
    }

    /// Lazily builds and picks a non-repeating scroll-wheel detent tick clip.
    pub fn pick_scroll_tick(&mut self, up: bool) -> Arc<Clip> {
        let clips = self.scroll_clips.get_or_insert_with(|| {
            std::array::from_fn(|idx| {
                let is_up = idx < SCROLL_VARIANTS;
                let v = (idx % SCROLL_VARIANTS) as u32 + 1;
                Arc::new(synthesize_scroll_tick(is_up, v))
            })
        });
        let kind = usize::from(!up);
        let variant = Self::next_non_repeating(
            &mut self.counter,
            &mut self.last_scroll_variants[kind],
            SCROLL_VARIANTS,
        );
        Arc::clone(&clips[kind * SCROLL_VARIANTS + variant])
    }
}

/// Continuous procedural cat purr synthesizer (~25 Hz laryngeal rumble + velvety low-passed
/// airway noise modulated by a 2.45 s asymmetric inhale/exhale breathing cycle).
#[derive(Debug, Clone)]
pub struct PurrSynth {
    rng: Rng,
    target: f32,
    gain: f32,
    env: f32,
    breath_phase: f32,
    purr_phase: f32,
    lfo_phase: f32,
    lp1: f32,
    lp2: f32,
    hp: f32,
    preview_remaining_secs: f32,
}

impl Default for PurrSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl PurrSynth {
    pub fn new() -> Self {
        Self {
            rng: Rng::new(0x5055_5252),
            target: 0.0,
            gain: 0.0,
            env: 0.0,
            breath_phase: 0.08,
            purr_phase: 0.0,
            lfo_phase: 0.0,
            lp1: 0.0,
            lp2: 0.0,
            hp: 0.0,
            preview_remaining_secs: 0.0,
        }
    }

    pub fn set_state(&mut self, target_level: f32, volume_gain: f32) {
        self.target = target_level.clamp(0.0, 1.0);
        self.gain = volume_gain.max(0.0);
        if self.gain <= 1e-5 {
            self.preview_remaining_secs = 0.0;
        }
    }

    pub fn trigger_preview(&mut self, volume_gain: f32) {
        self.gain = volume_gain.max(0.0);
        if self.gain > 1e-5 {
            self.preview_remaining_secs = 1.8;
        } else {
            self.preview_remaining_secs = 0.0;
        }
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        let want_output = (self.target * self.gain > 1e-5)
            || (self.preview_remaining_secs > 0.0 && self.gain > 1e-5);
        want_output || self.env > 1e-4
    }

    /// Mixes purring into `out` at `sample_rate` Hz. Returns `true` if any sample was written.
    pub fn render_add(&mut self, out: &mut [f32], sample_rate: u32) -> bool {
        if !self.is_active() || out.is_empty() {
            return false;
        }
        let sr = (sample_rate.max(8_000)) as f32;
        let dt = 1.0 / sr;
        let attack = 1.0 / (0.28 * sr);
        let release = 1.0 / (0.22 * sr);
        let breath_inc = 1.0 / (2.45 * sr);

        // Scale 1-pole filter alphas accurately for non-48kHz WASAPI endpoints (e.g. 44.1 kHz).
        let alpha_hp = 1.0 - (-TAU * 38.0 / sr).exp();
        let alpha_lp_exhale = 1.0 - (-TAU * 235.0 / sr).exp();
        let alpha_lp_inhale = 1.0 - (-TAU * 375.0 / sr).exp();

        let mut wrote = false;
        for sample_out in out.iter_mut() {
            let mut desired = self.target;
            if self.preview_remaining_secs > 0.0 {
                let fade = (self.preview_remaining_secs / 0.25).min(1.0);
                desired = desired.max(0.92 * fade);
                self.preview_remaining_secs = (self.preview_remaining_secs - dt).max(0.0);
            }
            let step = desired * self.gain;
            if step > self.env {
                self.env = (self.env + attack).min(step);
            } else {
                self.env = (self.env - release).max(step);
            }
            if self.env <= 1e-5 {
                continue;
            }

            self.breath_phase += breath_inc;
            if self.breath_phase >= 1.0 {
                self.breath_phase -= 1.0;
            }

            let mut breath_env = 0.14_f32;
            let mut purr_hz = 25.5_f32;
            let mut lp_alpha = alpha_lp_inhale;
            let mut noise_weight = 0.72_f32;
            if self.breath_phase < 0.46 {
                let u = self.breath_phase / 0.46;
                let s = (PI * u).sin().max(0.0);
                breath_env = 0.16 + 0.74 * s.powf(0.85);
                purr_hz = 26.2 + 0.8 * (TAU * u).sin();
                lp_alpha = alpha_lp_inhale;
                noise_weight = 0.76;
            } else if self.breath_phase < 0.52 {
                breath_env = 0.16;
                purr_hz = 24.5;
            } else if self.breath_phase < 0.95 {
                let u = (self.breath_phase - 0.52) / 0.43;
                let s = (PI * u).sin().max(0.0);
                breath_env = 0.18 + 0.82 * s.powf(0.75);
                purr_hz = 23.6 - 0.6 * u;
                lp_alpha = alpha_lp_exhale;
                noise_weight = 0.64;
            }

            self.lfo_phase += 0.37 * dt;
            if self.lfo_phase >= 1.0 {
                self.lfo_phase -= 1.0;
            }
            purr_hz += 0.45 * (TAU * self.lfo_phase).sin();

            self.purr_phase += purr_hz * dt;
            if self.purr_phase >= 1.0 {
                self.purr_phase -= 1.0;
            }

            let th = TAU * self.purr_phase;
            let harmonic =
                0.48 * th.sin() + 0.32 * (2.0 * th + 0.2).sin() + 0.14 * (3.0 * th + 0.4).sin();
            let pulse_mod = 0.45 + 0.55 * (0.5 + 0.5 * th.sin());

            let white = self.rng.bipolar();
            self.lp1 += lp_alpha * (white - self.lp1);
            self.lp2 += lp_alpha * (self.lp1 - self.lp2);
            self.hp += alpha_hp * (self.lp2 - self.hp);
            let airway_noise = (self.lp2 - self.hp) * 3.8;

            let sample = (harmonic * 0.14 + airway_noise * noise_weight * pulse_mod * 0.18)
                * breath_env
                * self.env;
            *sample_out += sample;
            wrote = true;
        }
        wrote
    }
}

/// Lock-free commands transferred from UI/input thread to the real-time audio callback via `rtrb`.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    TriggerClip {
        clip: Arc<Clip>,
        gain: f32,
        /// Optional sample-accurate onset delay in milliseconds (used for switch preview release).
        delay_ms: u32,
    },
    SetPurr {
        target: f32,
        gain: f32,
    },
    TriggerPurrPreview {
        gain: f32,
    },
    ClearVoices,
}

#[derive(Debug, Clone)]
struct Voice {
    clip: Arc<Clip>,
    /// Sample playhead in `SAMPLE_RATE` (48 kHz) coordinates for arbitrary device-rate resampling.
    pos: f64,
    /// Remaining silence frames at `SAMPLE_RATE` before this voice begins sounding.
    delay_samples: f64,
    gain: f32,
}

/// Lock-free 24-voice polyphonic mixer + `PurrSynth` owned exclusively by the audio thread.
pub struct AudioMixer {
    consumer: Consumer<AudioCommand>,
    voices: Vec<Voice>,
    purr: PurrSynth,
    scratch: Vec<f32>,
}

impl AudioMixer {
    pub fn new(consumer: Consumer<AudioCommand>) -> Self {
        Self {
            consumer,
            voices: Vec::with_capacity(MAX_VOICES),
            purr: PurrSynth::new(),
            scratch: Vec::with_capacity(1024),
        }
    }

    /// Drains all pending lock-free commands from the SPSC ring buffer.
    pub fn drain_commands(&mut self) {
        while let Ok(cmd) = self.consumer.pop() {
            match cmd {
                AudioCommand::TriggerClip {
                    clip,
                    gain,
                    delay_ms,
                } => {
                    if clip.samples.is_empty() || gain <= 0.0 {
                        continue;
                    }
                    if self.voices.len() >= MAX_VOICES {
                        self.voices.remove(0);
                    }
                    self.voices.push(Voice {
                        clip,
                        pos: 0.0,
                        delay_samples: (delay_ms as f64) * (SAMPLE_RATE as f64) / 1000.0,
                        gain,
                    });
                }
                AudioCommand::SetPurr { target, gain } => {
                    self.purr.set_state(target, gain);
                }
                AudioCommand::TriggerPurrPreview { gain } => {
                    self.purr.trigger_preview(gain);
                }
                AudioCommand::ClearVoices => {
                    self.voices.clear();
                }
            }
        }
    }

    pub fn clear_voices(&mut self) {
        self.voices.clear();
    }

    pub fn is_idle(&self) -> bool {
        self.voices.is_empty() && !self.purr.is_active()
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Mixes `out.len()` mono float frames at `output_sample_rate` Hz (overwriting `out`).
    /// Returns `true` if any voice or purring produced sound.
    pub fn render_mono(&mut self, out: &mut [f32], output_sample_rate: u32) -> bool {
        out.fill(0.0);
        self.drain_commands();

        let had_voices = !self.voices.is_empty();
        let has_purr = self.purr.is_active();
        if !had_voices && !has_purr {
            return false;
        }

        let rate = output_sample_rate.max(8_000);
        if rate == SAMPLE_RATE {
            // Fast path: 1:1 48 kHz integer copy with zero interpolation overhead.
            for voice in &mut self.voices {
                let mut dst_offset = 0usize;
                if voice.delay_samples > 0.0 {
                    let wait = (voice.delay_samples.ceil() as usize).min(out.len());
                    voice.delay_samples = (voice.delay_samples - wait as f64).max(0.0);
                    dst_offset = wait;
                    if dst_offset >= out.len() {
                        continue;
                    }
                }
                let samples = &voice.clip.samples;
                let start = voice.pos as usize;
                if start >= samples.len() {
                    continue;
                }
                let avail_out = out.len() - dst_offset;
                let count = avail_out.min(samples.len() - start);
                let g = voice.gain;
                for (dst, &src) in out[dst_offset..dst_offset + count]
                    .iter_mut()
                    .zip(&samples[start..start + count])
                {
                    *dst += src * g;
                }
                voice.pos = (start + count) as f64;
            }
        } else {
            // Linear resampling for 44.1 kHz / 96 kHz / Bluetooth WASAPI shared endpoints.
            let step = (SAMPLE_RATE as f64) / (rate as f64);
            for voice in &mut self.voices {
                let samples = &voice.clip.samples;
                let last_idx = samples.len().saturating_sub(1);
                let g = voice.gain;
                for dst in out.iter_mut() {
                    if voice.delay_samples > 0.0 {
                        voice.delay_samples = (voice.delay_samples - step).max(0.0);
                        continue;
                    }
                    let idx = voice.pos as usize;
                    if idx >= samples.len() {
                        break;
                    }
                    let frac = (voice.pos - idx as f64) as f32;
                    let s0 = samples[idx];
                    let s1 = samples[(idx + 1).min(last_idx)];
                    *dst += (s0 + (s1 - s0) * frac) * g;
                    voice.pos += step;
                }
            }
        }

        self.voices
            .retain(|v| (v.pos as usize) < v.clip.samples.len());

        let purr_wrote = has_purr && self.purr.render_add(out, rate);
        if !had_voices && !purr_wrote {
            return false;
        }

        // Transparent soft limiter (`tanh`) so chords/bursts never hard-clip.
        for s in out.iter_mut() {
            *s = s.tanh();
        }
        true
    }

    /// Mixes into an interleaved multi-channel buffer via a caller-supplied sample converter.
    pub fn render_interleaved<T, F>(
        &mut self,
        interleaved: &mut [T],
        channels: usize,
        output_sample_rate: u32,
        mut convert: F,
    ) -> bool
    where
        F: FnMut(f32) -> T,
        T: Copy,
    {
        let ch = channels.max(1);
        let frames = interleaved.len() / ch;
        if frames == 0 {
            return false;
        }
        if self.scratch.len() < frames {
            self.scratch.resize(frames, 0.0);
        }
        // Take scratch temporarily to avoid borrow conflict with `&mut self`.
        let mut mono = std::mem::take(&mut self.scratch);
        let active = self.render_mono(&mut mono[..frames], output_sample_rate);
        if ch == 2 {
            for (i, &s) in mono[..frames].iter().enumerate() {
                let converted = convert(s);
                interleaved[i * 2] = converted;
                interleaved[i * 2 + 1] = converted;
            }
        } else {
            for (i, &s) in mono[..frames].iter().enumerate() {
                let converted = convert(s);
                let base = i * ch;
                for c in 0..ch {
                    interleaved[base + c] = converted;
                }
            }
        }
        self.scratch = mono;
        active
    }
}
