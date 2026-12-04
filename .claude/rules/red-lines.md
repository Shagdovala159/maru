---
description: Non-negotiable visual, interaction, input, audio, and OS red-line invariants
---

# Engineering Red-Lines (Never Regress)

1. **Forearm Visual Consistency**: Seated idle forearms (`draw_idle_front_leg`), active raised arms (`draw_limb`), and scruff-drag forearms (`draw_drag_limb`) must share identical layer order and gradients: shoulder alpha fade (`0.04 -> 0.32`) -> character arm markings -> smooth paw-sock fade (`0.70 -> 0.86`). Never introduce hard seams.
2. **In-Place Drag + Headphone Retention**: Window dragging starts from the exact pointer grab point (never snap the cat scruff to the cursor), uses the front-facing long-cat pendulum pose, and keeps music headphones anchored to `head_center`.
3. **Static Keyboard & Sleeping Layer Cache**: Cache the idle keyboard chassis, resting keycaps, and legends in an offscreen `Pixmap` (rebuild only when theme, legends toggle, handedness, or scale changes). Cache sleeping cat layer when marquee is active.
4. **8000 Hz Mouse Anti-Starvation (Windows)**: Cap Win32 `PeekMessageW` draining to at most `10 ms` per loop iteration before running the due-frame render check.
5. **Multi-Monitor DPI Drag Safety (`WM_DPICHANGED`)**: Never reload persisted `(pos_x, pos_y)` inside `WM_DPICHANGED` while dragging across monitors with different DPI scales.
6. **OBS Green Screen Needs a Fresh Non-Layered HWND**: Never toggle `WS_EX_LAYERED` off in-place; destroy and recreate a standard non-layered window with `#00FF00` fill, `WM_PAINT`, and `WM_PRINTCLIENT`.
7. **Non-QWERTY Layouts & Scancode Map**: Do not double-apply Windows kernel `Scancode Map`; resolve virtual keys in `GetAsyncKeyState` fallback using the foreground thread's `HKL` (`MapVirtualKeyExW`).
8. **Silent Stuck-Key Recovery**: Session lock, display change, or stuck-key reconciliation must never trigger `on_key_up` sound bursts.
9. **Password Privacy Guard**: Close eyes immediately and suppress typing animations, floating keycaps, sounds, and KPM/daily stats whenever a password field has focus (`ES_PASSWORD` + UIA verified against `GetForegroundWindow()` on Windows; `IsSecureEventInputEnabled()` + AX on macOS).
10. **Audio Hygiene & Startup Coordinate Clamping**: Release the OS audio stream after 1.5-2.0 s of silence (retry transient failures with 500-1500 ms backoff; never permanently mute for the session), veto purring when `anger > 0.08` or `dizzy > 0.08`, and clamp persisted window coordinates into the nearest monitor work area on startup.
