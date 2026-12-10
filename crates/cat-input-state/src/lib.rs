//! Pure-Rust multi-source input arbitration, NKRO key state, 2D mouse/cursor tracking,
//! scroll wheel delta state, KPM statistics, and silent stuck-key recovery.
//!
//! Zero OS dependencies — shared across Windows (`cat-platform-win`) and future macOS (`cat-ffi`).

use cat_rig::{GamepadInput, GamepadLayout, PhysicalKey, Vec2};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

/// Default delay (40 ms) before draining low-level hook events so Raw Input claims gestures first.
pub const DEFAULT_HOOK_DELAY_SECS: f64 = 0.040;
/// Maximum timestamp skew (ms) to correlate a Raw Input and LL-Hook packet as the same keypress.
pub const CROSS_SOURCE_TICK_WINDOW_MS: i32 = 30;
/// Guard window (80 ms) preventing `GetAsyncKeyState` from resurrecting a freshly released key.
pub const ASYNC_RESURRECT_GUARD_SECS: f64 = 0.080;
/// Quiet period (200 ms) required before async polling silently repairs a stuck key or mouse button.
pub const STUCK_KEY_REPAIR_QUIET_SECS: f64 = 0.200;
/// Quiet period (250 ms) required before async polling asserts a mouse button press without Raw Input.
pub const ASYNC_MOUSE_PRESS_QUIET_SECS: f64 = 0.250;
/// Maximum queued low-level hook events before dropping overflows.
pub const MAX_PENDING_HOOK_EVENTS: usize = 256;
/// Standard Windows `WHEEL_DELTA` per physical scroll notch.
pub const STANDARD_WHEEL_DELTA: f32 = 120.0;

/// Rejects synthetic keyboard overrun (`0xff`) and invalid virtual-key (`>= 0xff`) packets.
#[inline]
pub const fn valid_packet(scan: u32, vk: u32) -> bool {
    scan != 0xff && vk < 0xff
}

/// Normalizes a hardware scancode with E0/E1 prefix flags into a unique 16-bit code.
#[inline]
pub const fn normalize_scan(scan: u32, e0: bool, e1: bool) -> u32 {
    let prefix = if e1 {
        0xe100
    } else if e0 {
        0xe000
    } else {
        0
    };
    (scan & 0xff) | prefix
}

/// Resolves main-zone physical keys (`0x01..=0x35`) through the foreground thread's active keyboard
/// layout (`HKL`) while keeping Left Control (`0x1d`) and Left Shift (`0x2a`) on their side-specific VK.
///
/// Prevents phantom keys and broken holds on Colemak, Dvorak, and AZERTY layouts (Red-Line #7).
pub fn async_virtual_key<K, FScanToKey, FScanToVk>(
    key: K,
    fallback: u32,
    mut scan_to_key: FScanToKey,
    mut scan_to_vk: FScanToVk,
) -> u32
where
    K: Eq + Copy,
    FScanToKey: FnMut(u32) -> Option<K>,
    FScanToVk: FnMut(u32) -> u32,
{
    for scan in 0x01..=0x35 {
        if scan == 0x1d || scan == 0x2a {
            continue;
        }
        if scan_to_key(scan) == Some(key) {
            let vk = scan_to_vk(scan);
            return if vk != 0 { vk } else { fallback };
        }
    }
    fallback
}

#[derive(Debug, Clone, Copy)]
struct RawHold {
    scan: u32,
    owner: bool,
}

#[derive(Debug, Clone, Copy)]
struct KeyStamp {
    tick: u32,
    received: f64,
    scan: u32,
    vk: u32,
}

#[derive(Debug, Clone)]
struct KeyEntry {
    raw: HashMap<usize, RawHold>,
    hook: bool,
    hook_owner: bool,
    async_down: bool,
    raw_down: VecDeque<KeyStamp>,
    hook_down: VecDeque<KeyStamp>,
    released: f64,
    changed: f64,
}

impl Default for KeyEntry {
    fn default() -> Self {
        Self {
            raw: HashMap::new(),
            hook: false,
            hook_owner: false,
            async_down: false,
            raw_down: VecDeque::new(),
            hook_down: VecDeque::new(),
            released: -100.0,
            changed: -100.0,
        }
    }
}

impl KeyEntry {
    #[inline]
    fn is_active(&self) -> bool {
        self.raw.values().any(|h| h.owner) || (self.hook && self.hook_owner) || self.async_down
    }
}

#[inline]
fn stamp_matches(s: &KeyStamp, tick: u32, now: f64, scan: u32, vk: u32) -> bool {
    // Signed wrapping subtraction correctly handles 32-bit GetTickCount wraparound.
    let tick_diff = tick.wrapping_sub(s.tick) as i32;
    tick_diff.abs() <= CROSS_SOURCE_TICK_WINDOW_MS
        && (now - s.received).abs() < 1.0
        && s.scan == scan
        && s.vk == vk
}

/// Multi-source keyboard lifecycle arbitrator (Raw Input + LL-Hook + HKL-aware Async fallback).
#[derive(Debug, Default, Clone)]
pub struct KeyboardState<K: Eq + Hash + Copy> {
    states: HashMap<K, KeyEntry>,
}

impl<K: Eq + Hash + Copy> KeyboardState<K> {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
        }
    }

    #[inline]
    pub fn active(&self, key: K) -> bool {
        self.states.get(&key).is_some_and(KeyEntry::is_active)
    }

    /// Processes a Raw Input (`raw = true`) or Low-Level Hook (`raw = false`) key edge.
    #[allow(clippy::too_many_arguments)]
    pub fn event(
        &mut self,
        key: K,
        raw: bool,
        device: usize,
        down: bool,
        scan: u32,
        vk: u32,
        tick: u32,
        now: f64,
    ) {
        let s = self.states.entry(key).or_default();
        let was = s.is_active();

        if down {
            let repeated = if raw {
                s.raw.contains_key(&device)
            } else {
                s.hook
            };
            if !repeated {
                let (other, own) = if raw {
                    (&mut s.hook_down, &mut s.raw_down)
                } else {
                    (&mut s.raw_down, &mut s.hook_down)
                };
                while other.front().is_some_and(|st| now - st.received > 1.0) {
                    other.pop_front();
                }
                while own.front().is_some_and(|st| now - st.received > 1.0) {
                    own.pop_front();
                }

                // Match closest event tick, retaining older rapid taps until their counterpart arrives.
                let mut best_idx: Option<usize> = None;
                let mut best_diff = i32::MAX;
                for (idx, st) in other.iter().enumerate() {
                    if stamp_matches(st, tick, now, scan, vk) {
                        let diff = (tick.wrapping_sub(st.tick) as i32).abs();
                        if diff < best_diff {
                            best_diff = diff;
                            best_idx = Some(idx);
                        }
                    }
                }

                let duplicate = best_idx.is_some();
                let owner = !duplicate || was;
                if raw {
                    s.raw.insert(device, RawHold { scan, owner });
                    // Transfer a fallback hook hold to Raw Input while keeping hook source state intact.
                    if owner {
                        s.hook_owner = false;
                    }
                } else {
                    s.hook = true;
                    s.hook_owner = owner && s.raw.is_empty();
                }

                if let Some(idx) = best_idx {
                    other.remove(idx);
                } else {
                    own.push_back(KeyStamp {
                        tick,
                        received: now,
                        scan,
                        vk,
                    });
                }
            }
        } else if raw {
            if s.raw.get(&device).is_some_and(|h| h.scan == scan) {
                s.raw.remove(&device);
            }
        } else {
            s.hook = false;
            s.hook_owner = false;
        }

        s.changed = now;
        if was && !s.is_active() {
            s.released = now;
        }
    }

    /// Reconciles asynchronous key state (`GetAsyncKeyState`).
    ///
    /// Returns `true` when a stuck Raw/Hook key was silently repaired after the quiet period.
    pub fn poll(&mut self, key: K, down: bool, now: f64) -> bool {
        let s = self.states.entry(key).or_default();
        let was = s.is_active();
        let mut repaired_stuck = false;

        if down {
            if !was
                && now - s.released >= ASYNC_RESURRECT_GUARD_SECS
                && now - s.changed >= ASYNC_RESURRECT_GUARD_SECS
            {
                s.async_down = true;
            }
        } else {
            s.async_down = false;
            if now - s.changed > STUCK_KEY_REPAIR_QUIET_SECS
                && (!s.raw.is_empty() || s.hook || s.hook_owner)
            {
                s.raw.clear();
                s.hook = false;
                s.hook_owner = false;
                repaired_stuck = was;
            }
        }

        if was && !s.is_active() {
            s.released = now;
        }
        repaired_stuck
    }

    /// Releases all Raw Input holds owned by a disconnected device (`GIDC_REMOVAL`).
    pub fn remove_device(&mut self, device: usize, now: f64) -> Vec<K> {
        let mut changed = Vec::new();
        for (&key, s) in &mut self.states {
            if s.raw.remove(&device).is_some() {
                s.changed = now;
                if !s.is_active() {
                    s.released = now;
                }
                changed.push(key);
            }
        }
        changed
    }

    /// Clears all keyboard state immediately (e.g. session lock, suspend/resume, display change).
    pub fn reset(&mut self) {
        self.states.clear();
    }
}

/// Mouse button identifier for unified input events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Low-level keyboard hook event held briefly before arbitration so Raw Input wins first.
#[derive(Debug, Clone, Copy)]
pub struct HookKeyEvent {
    pub key: PhysicalKey,
    pub is_down: bool,
    pub scan: u32,
    pub vk: u32,
    pub tick: u32,
    pub received: f64,
}

/// Delay queue giving Raw Input a 40 ms head start over `WH_KEYBOARD_LL`.
#[derive(Debug, Default, Clone)]
pub struct PendingHookQueue {
    events: VecDeque<HookKeyEvent>,
}

impl PendingHookQueue {
    pub fn push(&mut self, ev: HookKeyEvent) {
        if self.events.len() < MAX_PENDING_HOOK_EVENTS {
            self.events.push_back(ev);
        }
    }

    pub fn drain_ready(&mut self, now: f64, delay_secs: f64) -> Vec<HookKeyEvent> {
        let mut ready = Vec::new();
        while let Some(front) = self.events.front() {
            if now - front.received >= delay_secs {
                if let Some(ev) = self.events.pop_front() {
                    ready.push(ev);
                }
            } else {
                break;
            }
        }
        ready
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

/// High-level semantic input events emitted by `InputState` for physics and procedural audio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    KeyDown {
        key: PhysicalKey,
        scan: u32,
        is_wide: bool,
    },
    /// When `silent == true`, the key was released via stuck-key repair or system reset (Red-Line #8):
    /// physics releases the paw, but audio MUST NOT play a key-up sound burst.
    KeyUp { key: PhysicalKey, silent: bool },
    MouseButton {
        button: MouseButton,
        down: bool,
        silent: bool,
    },
    Scroll {
        /// Positive = scroll up/forward, negative = scroll down/backward (1.0 = 1 standard notch).
        delta_notches: f32,
    },
}

/// Complete platform-independent input engine state (NKRO keyboard, 2D mouse, scroll, KPM, recovery).
#[derive(Debug, Clone)]
pub struct InputState {
    keyboard: KeyboardState<PhysicalKey>,
    hook_queue: PendingHookQueue,
    pub active_keys: HashSet<PhysicalKey>,
    pub pressed_order: Vec<PhysicalKey>,
    recent_key_times: VecDeque<f64>,
    pub total_keystrokes_today: u64,
    pub suppress_stats: bool,

    pub left_mouse_down: bool,
    pub right_mouse_down: bool,
    pub middle_mouse_down: bool,

    pub last_key_activity_time: f64,
    pub last_mouse_move_time: f64,
    pub last_mouse_click_time: f64,
    pub last_scroll_time: f64,

    last_cursor_px: Option<(i32, i32)>,
    pub cursor_norm: Vec2,
    pub mouse_velocity: Vec2,
    raw_delta_accum: Vec2,
    pub scroll_wheel_phase: f32,

    last_raw_kb_time: f64,
    last_raw_typing_time: f64,
    last_hook_typing_time: f64,
    last_fallback_typing_time: f64,
    next_keyboard_recovery_time: f64,

    last_raw_mouse_time: f64,
    last_raw_left_btn_time: f64,
    last_raw_right_btn_time: f64,
    last_raw_middle_btn_time: f64,

    // Phase 5 peripherals: Pen Tablet & Gamepad (Pure Core state)
    pub tablet_hardware_present: bool,
    pub last_tablet_event_time: f64,
    pub gamepad_connected: bool,
    pub gamepad_detected_layout: GamepadLayout,
    pub gamepad_input: GamepadInput,
    pub last_gamepad_activity_time: f64,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    pub fn new() -> Self {
        Self {
            keyboard: KeyboardState::new(),
            hook_queue: PendingHookQueue::default(),
            active_keys: HashSet::new(),
            pressed_order: Vec::new(),
            recent_key_times: VecDeque::new(),
            total_keystrokes_today: 0,
            suppress_stats: false,
            left_mouse_down: false,
            right_mouse_down: false,
            middle_mouse_down: false,
            last_key_activity_time: -100.0,
            last_mouse_move_time: -100.0,
            last_mouse_click_time: -100.0,
            last_scroll_time: -100.0,
            last_cursor_px: None,
            cursor_norm: Vec2::new(0.5, 0.5),
            mouse_velocity: Vec2::ZERO,
            raw_delta_accum: Vec2::ZERO,
            scroll_wheel_phase: 0.0,
            last_raw_kb_time: 0.0,
            last_raw_typing_time: -10.0,
            last_hook_typing_time: -10.0,
            last_fallback_typing_time: -10.0,
            next_keyboard_recovery_time: 0.0,
            last_raw_mouse_time: 0.0,
            last_raw_left_btn_time: 0.0,
            last_raw_right_btn_time: 0.0,
            last_raw_middle_btn_time: 0.0,
            tablet_hardware_present: false,
            last_tablet_event_time: -100.0,
            gamepad_connected: false,
            gamepad_detected_layout: GamepadLayout::Xbox,
            gamepad_input: GamepadInput::default(),
            last_gamepad_activity_time: -100.0,
        }
    }

    /// Processes a Raw Input keyboard event.
    #[allow(clippy::too_many_arguments)]
    pub fn on_raw_key(
        &mut self,
        key: PhysicalKey,
        device: usize,
        down: bool,
        scan: u32,
        vk: u32,
        tick: u32,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        self.last_raw_kb_time = now;
        if key.is_typing_key() {
            self.last_raw_typing_time = now;
        }
        self.keyboard
            .event(key, true, device, down, scan, vk, tick, now);
        self.recompute_unified_key(key, scan, now, false, out);
    }

    /// Enqueues a Low-Level Keyboard Hook event; drained after `DEFAULT_HOOK_DELAY_SECS` (40 ms).
    pub fn enqueue_hook_key(
        &mut self,
        key: PhysicalKey,
        is_down: bool,
        scan: u32,
        vk: u32,
        tick: u32,
        now: f64,
    ) {
        self.hook_queue.push(HookKeyEvent {
            key,
            is_down,
            scan,
            vk,
            tick,
            received: now,
        });
    }

    /// Drains matured hook events (`>= 40 ms` old) through keyboard arbitration.
    pub fn drain_hook_events(&mut self, now: f64, out: &mut Vec<InputEvent>) {
        let ready = self.hook_queue.drain_ready(now, DEFAULT_HOOK_DELAY_SECS);
        for ev in ready {
            if ev.key.is_typing_key() {
                self.last_hook_typing_time = now;
            }
            self.keyboard.event(
                ev.key,
                false,
                0,
                ev.is_down,
                ev.scan,
                ev.vk,
                ev.tick,
                ev.received,
            );
            self.recompute_unified_key(ev.key, ev.scan, now, false, out);
        }
    }

    /// Reconciles one key from `GetAsyncKeyState`. Stuck-key repairs emit `KeyUp { silent: true }`.
    pub fn poll_async_key(
        &mut self,
        key: PhysicalKey,
        down: bool,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        let was = self.keyboard.active(key);
        let repaired = self.keyboard.poll(key, down, now);
        if !was && self.keyboard.active(key) && key.is_typing_key() {
            self.last_fallback_typing_time = now;
        }
        self.recompute_unified_key(key, 0, now, repaired, out);
    }

    /// Handles `WM_INPUT_DEVICE_CHANGE` (`GIDC_REMOVAL`) silently releasing keys on that device.
    pub fn remove_keyboard_device(&mut self, device: usize, now: f64, out: &mut Vec<InputEvent>) {
        let affected = self.keyboard.remove_device(device, now);
        for key in affected {
            self.recompute_unified_key(key, 0, now, true, out);
        }
    }

    /// Accumulates relative hardware mouse deltas (critical for locked-cursor 3D games).
    pub fn on_raw_mouse_delta(&mut self, dx: f32, dy: f32, now: f64) {
        self.last_raw_mouse_time = now;
        if dx != 0.0 || dy != 0.0 {
            self.raw_delta_accum.x += dx;
            self.raw_delta_accum.y += dy;
            self.last_mouse_move_time = now;
        }
    }

    /// Processes a Raw Input mouse button transition (already mapped for `SM_SWAPBUTTON`).
    pub fn on_raw_mouse_button(
        &mut self,
        button: MouseButton,
        down: bool,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        self.last_raw_mouse_time = now;
        match button {
            MouseButton::Left => self.last_raw_left_btn_time = now,
            MouseButton::Right => self.last_raw_right_btn_time = now,
            MouseButton::Middle => self.last_raw_middle_btn_time = now,
        }
        self.update_mouse_button(button, down, now, false, out);
    }

    /// Processes a Raw Input `RI_MOUSE_WHEEL` delta (120 = +1 standard notch up).
    pub fn on_raw_mouse_wheel(&mut self, raw_delta: i16, now: f64, out: &mut Vec<InputEvent>) {
        if raw_delta == 0 {
            return;
        }
        let delta_notches = (raw_delta as f32) / STANDARD_WHEEL_DELTA;
        self.last_raw_mouse_time = now;
        self.last_mouse_move_time = now;
        self.last_scroll_time = now;
        self.scroll_wheel_phase += delta_notches * 0.65;
        out.push(InputEvent::Scroll { delta_notches });
    }

    /// Updates cursor normalized coordinates, smooth mouse velocity (with locked-cursor raw delta
    /// fallback), and trims the 10-second KPM window. Call once per frame tick.
    pub fn poll_mouse_frame(
        &mut self,
        dt: f32,
        cursor_px: (i32, i32),
        cursor_norm: Vec2,
        now: f64,
    ) {
        self.cursor_norm = Vec2::new(cursor_norm.x.clamp(0.0, 1.0), cursor_norm.y.clamp(0.0, 1.0));

        let (mut dx, mut dy) = match self.last_cursor_px {
            Some((px, py)) => ((cursor_px.0 - px) as f32, (cursor_px.1 - py) as f32),
            None => (0.0, 0.0),
        };
        self.last_cursor_px = Some(cursor_px);

        // If cursor is locked by a fullscreen game, fall back to raw hardware mouse deltas.
        if dx.abs() < 0.5
            && dy.abs() < 0.5
            && (self.raw_delta_accum.x.abs() > 0.5 || self.raw_delta_accum.y.abs() > 0.5)
        {
            dx = self.raw_delta_accum.x;
            dy = self.raw_delta_accum.y;
        }
        self.raw_delta_accum = Vec2::ZERO;

        let dist = dx.hypot(dy);
        if dist > 0.4 && dt > 0.001 {
            self.last_mouse_move_time = now;
            self.mouse_velocity = Vec2::new(dx / dt, dy / dt);
        } else {
            self.mouse_velocity = self.mouse_velocity * 0.82;
            if self.mouse_velocity.length() < 0.5 {
                self.mouse_velocity = Vec2::ZERO;
            }
        }

        while self
            .recent_key_times
            .front()
            .is_some_and(|&t| now - t > 10.0)
        {
            self.recent_key_times.pop_front();
        }
    }

    /// Reconciles mouse buttons via `GetAsyncKeyState` using per-button timestamps.
    pub fn reconcile_async_mouse_buttons(
        &mut self,
        primary_down: bool,
        secondary_down: bool,
        middle_down: bool,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        if self.left_mouse_down {
            if !primary_down && (now - self.last_raw_left_btn_time) > STUCK_KEY_REPAIR_QUIET_SECS {
                self.update_mouse_button(MouseButton::Left, false, now, true, out);
            }
        } else if primary_down && (now - self.last_raw_mouse_time) > ASYNC_MOUSE_PRESS_QUIET_SECS {
            self.update_mouse_button(MouseButton::Left, true, now, false, out);
        }

        if self.right_mouse_down {
            if !secondary_down && (now - self.last_raw_right_btn_time) > STUCK_KEY_REPAIR_QUIET_SECS
            {
                self.update_mouse_button(MouseButton::Right, false, now, true, out);
            }
        } else if secondary_down && (now - self.last_raw_mouse_time) > ASYNC_MOUSE_PRESS_QUIET_SECS
        {
            self.update_mouse_button(MouseButton::Right, true, now, false, out);
        }

        if self.middle_mouse_down {
            if !middle_down && (now - self.last_raw_middle_btn_time) > STUCK_KEY_REPAIR_QUIET_SECS {
                self.update_mouse_button(MouseButton::Middle, false, now, true, out);
            }
        } else if middle_down && (now - self.last_raw_mouse_time) > ASYNC_MOUSE_PRESS_QUIET_SECS {
            self.update_mouse_button(MouseButton::Middle, true, now, false, out);
        }
    }

    /// Drops every held key and mouse button silently (Red-Line #8: zero sound burst on Win+L,
    /// sleep/resume, or display-mode changes).
    pub fn reset_all_silent(
        &mut self,
        cursor_px: Option<(i32, i32)>,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        let held: Vec<PhysicalKey> = self.pressed_order.clone();
        self.keyboard.reset();
        self.hook_queue.clear();
        for key in held {
            self.recompute_unified_key(key, 0, now, true, out);
        }
        self.active_keys.clear();
        self.pressed_order.clear();

        if self.left_mouse_down {
            self.update_mouse_button(MouseButton::Left, false, now, true, out);
        }
        if self.right_mouse_down {
            self.update_mouse_button(MouseButton::Right, false, now, true, out);
        }
        if self.middle_mouse_down {
            self.update_mouse_button(MouseButton::Middle, false, now, true, out);
        }

        self.raw_delta_accum = Vec2::ZERO;
        self.mouse_velocity = Vec2::ZERO;
        if let Some(px) = cursor_px {
            self.last_cursor_px = Some(px);
        }
        self.last_raw_kb_time = 0.0;
        self.last_raw_typing_time = -10.0;
        self.last_hook_typing_time = -10.0;
        self.last_fallback_typing_time = -10.0;
        self.next_keyboard_recovery_time = 0.0;
        self.last_raw_mouse_time = 0.0;
        self.last_raw_left_btn_time = 0.0;
        self.last_raw_right_btn_time = 0.0;
        self.last_raw_middle_btn_time = 0.0;
        self.gamepad_input = GamepadInput::default();
    }

    /// Marks pen-digitizer activity so Pen Tablet mode activates automatically.
    pub fn on_tablet_pen_activity(&mut self, now: f64) {
        self.tablet_hardware_present = true;
        self.last_tablet_event_time = now;
        self.last_mouse_move_time = now;
    }

    /// Updates connected controller state from XInput/HID or macOS GameController.
    pub fn set_gamepad_state(
        &mut self,
        connected: bool,
        layout: GamepadLayout,
        input: GamepadInput,
        now: f64,
    ) {
        let changed =
            connected && (input.keys != self.gamepad_input.keys || input.has_meaningful_input());
        self.gamepad_connected = connected;
        self.gamepad_detected_layout = layout;
        self.gamepad_input = if connected {
            input
        } else {
            GamepadInput::default()
        };
        if changed {
            self.last_gamepad_activity_time = now;
        }
    }

    #[inline]
    pub fn is_tablet_recent(&self, now: f64) -> bool {
        self.tablet_hardware_present && (now - self.last_tablet_event_time) < 12.0
    }

    #[inline]
    pub fn is_gamepad_recent(&self, now: f64) -> bool {
        self.gamepad_connected && (now - self.last_gamepad_activity_time) < 15.0
    }

    /// Checks whether Windows keyboard delivery has stalled and needs a 5-second periodic recovery.
    /// Returns `(should_recover, reinstall_hook)`.
    pub fn check_keyboard_recovery(&mut self, now: f64, fullscreen: bool) -> (bool, bool) {
        if now < self.next_keyboard_recovery_time {
            return (false, false);
        }
        let raw_stalled = fullscreen && (now - self.last_raw_kb_time > 3.0);
        let typing_uses_fallback = (now - self.last_fallback_typing_time < 1.0)
            && (self.last_fallback_typing_time
                - self.last_raw_typing_time.max(self.last_hook_typing_time)
                > 0.25);
        if !raw_stalled && !typing_uses_fallback {
            return (false, false);
        }
        self.next_keyboard_recovery_time = now + 5.0;
        (true, typing_uses_fallback)
    }

    /// Rolling keystrokes-per-minute over the last 10 seconds.
    #[inline]
    pub fn current_kpm(&self) -> u32 {
        (self.recent_key_times.len() as u32) * 6
    }

    #[inline]
    pub fn has_pending_hook_events(&self) -> bool {
        !self.hook_queue.is_empty()
    }

    fn recompute_unified_key(
        &mut self,
        key: PhysicalKey,
        scan: u32,
        now: f64,
        silent_release: bool,
        out: &mut Vec<InputEvent>,
    ) {
        let was_active = self.active_keys.contains(&key);
        let is_now_active = self.keyboard.active(key);
        if is_now_active && !was_active {
            self.active_keys.insert(key);
            self.pressed_order.retain(|&k| k != key);
            self.pressed_order.push(key);
            self.last_key_activity_time = now;
            if !self.suppress_stats {
                self.recent_key_times.push_back(now);
                self.total_keystrokes_today += 1;
            }
            out.push(InputEvent::KeyDown {
                key,
                scan,
                is_wide: key.is_wide_stabilizer(),
            });
        } else if !is_now_active && was_active {
            self.active_keys.remove(&key);
            self.pressed_order.retain(|&k| k != key);
            out.push(InputEvent::KeyUp {
                key,
                silent: silent_release,
            });
        }
    }

    fn update_mouse_button(
        &mut self,
        button: MouseButton,
        down: bool,
        now: f64,
        silent: bool,
        out: &mut Vec<InputEvent>,
    ) {
        let slot = match button {
            MouseButton::Left => &mut self.left_mouse_down,
            MouseButton::Right => &mut self.right_mouse_down,
            MouseButton::Middle => &mut self.middle_mouse_down,
        };
        if *slot != down {
            *slot = down;
            if !silent {
                self.last_mouse_move_time = now;
                if down {
                    self.last_mouse_click_time = now;
                }
            }
            out.push(InputEvent::MouseButton {
                button,
                down,
                silent,
            });
        }
    }
}
