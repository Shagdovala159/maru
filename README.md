# Maru

A lightweight (~2.5 MB binary, ~8.5 MB idle RAM) native Rust 2.5D desktop cat companion starring **Maru**. Mirrors your live keyboard, mouse, scroll wheel, pen tablet, and gamepad input using procedural vector rendering and synthesized audio — zero external image or sound files.

## Highlights

- **Hardware-level input mirroring**: True NKRO 4-limb typing (paws, 3rd-key hind paw, 4th-key tail), 2D sliding mouse with split L/R clicks and scroll-following paw, pen tablet with ink trail, and XInput/HID gamepads.
- **Expressive behavior**: Relaxed squinted eyes that widen into boba eyes while hunting, petting with hearts, idle yawn & sleep, scruff drag, auto headphones on music playback, and automatic eye-shield + mute in password fields.
- **Procedural audio**: 48 kHz synthesized keyboard switches (`Linear`, `Tactile`, `Clicky`, `Mahjong`, `Piano`), mouse click, scroll detent tick, and purring — releases the audio device automatically when idle.
- **Maru Studio**: On-demand settings and live peripheral recolor window (0 MB overhead when closed), defaulting to **Sakura Plum Gradient** with 5 additional presets and true Left-Handed desk layout.
- **Streaming ready**: OBS Transparent (WGC + optional Hide on Desktop) and dedicated non-layered OBS Green Screen (`#00FF00`) window modes.

---

## For Users (Windows 10/11)

### Quick Start

Download `maru.exe` from GitHub Releases (or build from source below) and run it — single portable executable, no installer needed. Maru appears at the bottom-right of your screen with a tray icon next to the system clock.

### Controls

| Action           | How                                                                    |
| ---------------- | ---------------------------------------------------------------------- |
| Move Maru        | Left-click and drag anywhere (including across monitors)               |
| Resize           | Scroll mouse wheel over Maru (`Ctrl + wheel` for faster steps)         |
| Keycap legends   | Double-click Maru to toggle QWERTY letters                             |
| Pet Maru         | Move the cursor gently back and forth over Maru's head or body         |
| Quick menu       | Right-click Maru or click the system tray icon                         |
| Open Maru Studio | Double-click the tray icon, or right-click → **Settings & Recolor**    |
| Click-through    | Press `Ctrl + Alt + Shift + P` to let clicks pass through while gaming |

**Unlocking Full Click-Through:** press `Ctrl + Alt + Shift + P` again, hold `Alt` while dragging/right-clicking Maru, click the system tray icon, or re-launch `maru.exe`.

### Games, OBS & Config

- **Elevated / admin games (UIPI):** if keystrokes stop registering inside an Administrator game, right-click the tray icon → **Restart as Administrator**.
- **OBS capture:** choose **Streaming (OBS) → OBS Transparent (WGC)** with _Window Capture → Windows 10 (1903+) → Allow Transparency_, or **OBS Green Screen** with a Chroma Key filter.
- **Autostart:** toggle **Start with Windows** in the tray menu or _System & Controls_ tab.
- **Saved data:** `%APPDATA%\MaruDesktop\config.toml` (settings & theme) and `stats.toml` (daily keys & pet count).

---

## For Developers

### Platform Status & Architecture

- **Windows 10/11 (`x86_64`)** — Complete, 100% Rust (`windows` crate + on-demand CPU-rasterized `egui` Studio).
- **macOS Apple Silicon (`aarch64-apple-darwin`)** — Planned thin SwiftUI shell calling the shared Rust core via `cat-ffi`.
- Full technical blueprint: [docs/DESIGN.md](docs/DESIGN.md).

### Workspace Crates

- **Pure OS-free core:** `cat-rig` (360×320 2.5D rig & 65% layout), `cat-character` (Maru spec & `DeskTheme`), `cat-input-state` (multi-source NKRO deduplication), `cat-physics` (damped springs & state machine), `cat-renderer` (`tiny-skia` vector pipeline + offscreen caches), `cat-audio` (lock-free 48 kHz DSP).
- **Windows host:** `cat-platform-win` (layered/OBS windowing, Raw Input + LL-Hook + async fallback, UIA password guard, SMTC/WASAPI music, XInput/HID gamepad, tray), `cat-ui-win` (on-demand `egui` Studio + CPU BGRA rasterizer), `cat-app-win` (`maru.exe` binary).
- **Tooling:** `cat-preview` (headless PNG/APNG pose renderer & frame-time benchmark).

### Build, Test & Verify

```sh
cargo build --release -p cat-app-win
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run --release -p cat-preview
```

The release executable is built at `target/release/maru.exe`.

### Formatting & Commit Conventions

Enable the repository commit hook on fresh clones (enforces **Conventional Commits**):

```sh
git config core.hooksPath .githooks
```

Format code and docs before committing:

```sh
cargo fmt --all
npm install
npm run format
npm run format:check
```

---

## Credits & License

- Built as a **learning and personal-use** project (not intended as a commercial product).
- Inspired by and adapts portions of [KuroCat](https://github.com/chanke17/KuroCat) (Copyright (c) 2026 chanke17, MIT License) — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for full attribution and original license text.
- Source code is licensed under the [MIT License](LICENSE).
