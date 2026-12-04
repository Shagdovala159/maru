---
description: Core workspace architecture, crate boundaries, and target platforms
---

# Architecture & Platform Rules

## Target Platforms

- **Primary (Now)**: Windows 10/11 (`x86_64-pc-windows-msvc`), 100% Rust (`windows` crate + on-demand `egui`).
- **Secondary (Phase 6)**: macOS Apple Silicon (`aarch64-apple-darwin`), thin Swift + SwiftUI shell calling the shared Rust Core via `cat-ffi`.
- **Do NOT add**: Linux support, Intel macOS (`x86_64-apple-darwin`), Electron/WebView, or runtime multi-skin parsers (`.kurocat`/`.kurokb`/Dressing Room/`SkinSwap`/`PartTextureWarp`).

## Crate Boundaries

- **Pure Rust Core (zero OS-specific dependencies)**:
  - `cat-rig`: `360x320` logical canvas, 2.5D dome/plane head projection, jaw-line clipping, `DeskHandedness` (Right-Handed / Left-Handed without mirroring QWERTY legends), 2D sliding mousepad & scroll wheel rig.
  - `cat-character`: Bespoke specification for **Maru** (chonky grey-brown mackerel tabby modeled from reference photos) + `DeskTheme` live recolor model.
  - `cat-input-state`: Multi-source keyboard deduplication, NKRO state, scroll impulse state, 2D mousepad cursor mapper, gamepad state, KPM & daily stats.
  - `cat-physics`: Second-order damped harmonic springs (`Spring1D`/`Spring2D`), full behavioral state machine (typing, hold, tuck-paw, 4-limb NKRO, scroll paw-scrub, hunting/boba eyes, dizzy, anger, petting + hearts, yawn/sleep, scruff drag, music headphones, password focus), adaptive FPS (`60/30/20/10/4 Hz`), pose dirty-skip.
  - `cat-renderer`: `tiny-skia` CPU SIMD 2D vector renderer + `fontdue`, producing premultiplied RGBA/BGRA `Pixmap` with static keyboard caching.
  - `cat-audio`: Zero-asset 48 kHz procedural DSP (Linear/Tactile/Clicky/Mahjong switches, optional Mouse Click & Scroll Tick, `PurrSynth`) over lock-free `rtrb` + `cpal`.
- **Windows Host**: `cat-platform-win`, `cat-ui-win` (`egui` spawned strictly on-demand), `cat-app-win`.
- **macOS Host (Phase 6)**: `cat-ffi` (`staticlib` + `cbindgen`) + `macos/` Swift/SwiftUI shell.

## Core Design Principles

- **Privacy first**: Process all keyboard and mouse signals strictly in local RAM. Zero keystroke logging, zero telemetry, zero network calls outside optional explicit update checks.
- **Zero idle overhead**: Settings UI (`egui`) is allocated only while open and dropped on close; audio stream closes after 1.5-2.0 s of silence; renderer skips identical quantized poses.
- See `docs/DESIGN.md` for all exact spring constants, coordinate geometry, Z-order layers, and roadmap phases.
