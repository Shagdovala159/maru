use cat_input_state::{
    InputEvent, InputState, KeyboardState, MouseButton, async_virtual_key, normalize_scan,
    valid_packet,
};
use cat_rig::{PhysicalKey, Vec2};

struct Harness {
    model: KeyboardState<u32>,
    presses: u32,
}

impl Harness {
    fn new() -> Self {
        Self {
            model: KeyboardState::new(),
            presses: 0,
        }
    }

    fn e(&mut self, raw: bool, down: bool, tick: u32, received: f64, device: usize) {
        let was = self.model.active(1);
        self.model
            .event(1, raw, device, down, 30, 65, tick, received);
        if self.model.active(1) && !was {
            self.presses += 1;
        }
    }
}

#[test]
fn colemak_hkl_async_virtual_key_prevents_phantom_keys_and_premature_release() {
    // Colemak: physical E (scan 0x12) resolves to VK 'F' (70), physical F (scan 0x21) to VK 'T' (84).
    let scan_to_key = |scan: u32| match scan {
        0x12 => Some(1u32),
        0x21 => Some(2u32),
        _ => None,
    };
    let layout_vk = |scan: u32| match scan {
        0x12 => 70u32,
        0x21 => 84u32,
        _ => 0u32,
    };

    let e_vk = async_virtual_key(1, 69, scan_to_key, layout_vk);
    let f_vk = async_virtual_key(2, 70, scan_to_key, layout_vk);
    assert_eq!(e_vk, 70);
    assert_eq!(f_vk, 84);
    assert_eq!(async_virtual_key(1, 69, scan_to_key, |_| 0), 69);
    assert_eq!(async_virtual_key(3, 112, scan_to_key, layout_vk), 112);

    let mut m = KeyboardState::new();
    m.event(1, true, 1, true, 0x12, 69, 100, 1.0);
    m.event(1, false, 0, true, 0x12, 69, 100, 1.01);
    m.poll(1, e_vk == 70, 1.3);
    m.poll(2, f_vk == 70, 1.3);
    assert!(m.active(1));
    assert!(!m.active(2));
    m.event(1, true, 1, false, 0x12, 69, 110, 1.31);
    m.event(1, false, 0, false, 0x12, 69, 110, 1.32);
    assert!(!m.active(1));
}

#[test]
fn hook_before_raw_and_raw_before_hook_deduplicate_to_single_press() {
    // Hook arrives first, then matching Raw arrives within 30ms tick window
    let mut t1 = Harness::new();
    t1.e(false, true, 100, 1.0, 1);
    t1.e(false, false, 110, 1.01, 1);
    t1.e(true, true, 100, 1.1, 1);
    t1.e(true, false, 110, 1.11, 1);
    assert_eq!(t1.presses, 1);
    assert!(!t1.model.active(1));

    // Raw arrives first, hook arrives, hook releases, raw still held
    let mut t2 = Harness::new();
    t2.e(true, true, 100, 1.0, 1);
    t2.e(false, true, 100, 1.01, 1);
    t2.e(false, false, 110, 1.02, 1);
    t2.e(true, true, 100, 1.03, 1);
    assert_eq!(t2.presses, 1);
    assert!(t2.model.active(1));
    t2.e(true, false, 110, 1.04, 1);
    assert!(!t2.model.active(1));

    // Hook claims ownership, then Raw takes over; releasing Hook keeps Raw hold alive
    let mut t3 = Harness::new();
    t3.e(false, true, 100, 1.0, 1);
    t3.e(true, true, 100, 1.05, 1);
    t3.e(false, false, 110, 1.06, 1);
    assert!(t3.model.active(1));
    assert_eq!(t3.presses, 1);
    t3.e(true, false, 110, 1.07, 1);
    assert!(!t3.model.active(1));
    t3.model.reset();
    assert!(!t3.model.active(1));
}

#[test]
fn rapid_double_taps_and_delayed_hook_echoes_count_accurately() {
    for raw in [false, true] {
        let mut t = Harness::new();
        t.e(raw, true, 100, 1.0, 1);
        t.e(raw, false, 101, 1.001, 1);
        t.e(raw, true, 102, 1.002, 1);
        t.e(raw, false, 103, 1.003, 1);
        assert_eq!(t.presses, 2);
        assert!(!t.model.active(1));
    }

    // Two rapid Raw taps followed 40ms later by both Hook duplicates
    let mut t = Harness::new();
    t.e(true, true, 100, 1.0, 1);
    t.e(true, false, 101, 1.001, 1);
    t.e(true, true, 104, 1.004, 1);
    t.e(true, false, 105, 1.005, 1);
    t.e(false, true, 100, 1.04, 1);
    t.e(false, false, 101, 1.041, 1);
    t.e(false, true, 104, 1.044, 1);
    t.e(false, false, 105, 1.045, 1);
    assert_eq!(t.presses, 2);
    assert!(!t.model.active(1));
}

#[test]
fn tick_wraparound_near_u32_max_still_correlates() {
    let mut t = Harness::new();
    t.e(true, true, u32::MAX - 5, 1.0, 1);
    t.e(false, true, 8, 1.013, 1); // +14ms across wraparound
    assert_eq!(t.presses, 1);
    t.e(true, false, 20, 1.025, 1);
    t.e(false, false, 20, 1.026, 1);
    assert!(!t.model.active(1));
}

#[test]
fn multi_device_unplug_and_80ms_async_guard_and_200ms_stuck_repair() {
    let mut t = Harness::new();
    t.e(true, true, 100, 1.0, 1);
    t.e(true, true, 100, 1.0, 2);
    t.model.remove_device(1, 1.01);
    assert!(t.model.active(1));
    t.model.remove_device(2, 1.02);
    assert!(!t.model.active(1));
    // Within 80ms of release -> async poll must NOT resurrect
    t.model.poll(1, true, 1.03);
    assert!(!t.model.active(1));
    t.e(false, true, 100, 1.04, 1);
    assert_eq!(t.presses, 1);

    // 80ms guard after release, then async activates at 1.2s, then releases at 1.3s
    let mut g = Harness::new();
    g.e(true, true, 100, 1.0, 1);
    g.e(true, false, 110, 1.01, 1);
    g.model.poll(1, true, 1.02);
    assert!(!g.model.active(1));
    g.model.poll(1, true, 1.20);
    assert!(g.model.active(1));
    g.model.poll(1, false, 1.30);
    assert!(!g.model.active(1));
}

#[test]
fn packet_validation_and_scan_normalization() {
    assert!(!valid_packet(0xff, 65));
    assert!(!valid_packet(30, 0xff));
    assert!(!valid_packet(30, 0x100));
    assert!(valid_packet(30, 65));
    assert_eq!(normalize_scan(0x11d, true, false), 0xe01d);
    assert_eq!(normalize_scan(0x45, true, true), 0xe145);
}

#[test]
fn unified_input_state_hook_delay_scroll_locked_cursor_and_silent_reset() {
    let mut st = InputState::new();
    let mut ev = Vec::new();

    // Hook event waits 40ms before firing so Raw Input claims first
    st.enqueue_hook_key(PhysicalKey::Space, true, 0x39, 0x20, 1000, 1.00);
    st.drain_hook_events(1.02, &mut ev);
    assert!(ev.is_empty());
    assert!(st.active_keys.is_empty());

    // Raw arrives at 1.01 -> fires KeyDown once; delayed hook at 1.05 deduplicates
    st.on_raw_key(PhysicalKey::Space, 7, true, 0x39, 0x20, 1005, 1.01, &mut ev);
    assert_eq!(
        ev,
        vec![InputEvent::KeyDown {
            key: PhysicalKey::Space,
            scan: 0x39,
            is_wide: true
        }]
    );
    ev.clear();
    st.drain_hook_events(1.05, &mut ev);
    assert!(ev.is_empty());
    assert_eq!(st.total_keystrokes_today, 1);
    assert_eq!(st.current_kpm(), 6);

    // Password privacy suppresses stats & KPM
    st.suppress_stats = true;
    st.on_raw_key(
        PhysicalKey::A,
        7,
        true,
        0x1e,
        b'A' as u32,
        1020,
        1.10,
        &mut ev,
    );
    assert_eq!(st.total_keystrokes_today, 1);
    assert_eq!(st.current_kpm(), 6);
    ev.clear();

    // Scroll wheel + locked-cursor raw mouse delta fallback
    st.on_raw_mouse_wheel(120, 1.20, &mut ev);
    assert_eq!(ev, vec![InputEvent::Scroll { delta_notches: 1.0 }]);
    assert!((st.scroll_wheel_phase - 0.65).abs() < 1e-5);
    ev.clear();

    st.poll_mouse_frame(0.016, (500, 500), Vec2::new(0.5, 0.5), 1.20);
    st.on_raw_mouse_delta(32.0, -16.0, 1.21);
    st.poll_mouse_frame(0.016, (500, 500), Vec2::new(0.5, 0.5), 1.216);
    assert!((st.mouse_velocity.x - 2000.0).abs() < 1.0);
    assert!((st.mouse_velocity.y + 1000.0).abs() < 1.0);

    // Silent reset (Red-Line #8: zero sound burst!)
    st.on_raw_mouse_button(MouseButton::Left, true, 1.22, &mut ev);
    ev.clear();
    st.reset_all_silent(Some((500, 500)), 1.25, &mut ev);
    assert!(st.active_keys.is_empty());
    assert!(!st.left_mouse_down);
    assert!(ev.iter().all(|e| matches!(
        e,
        InputEvent::KeyUp { silent: true, .. }
            | InputEvent::MouseButton {
                down: false,
                silent: true,
                ..
            }
    )));
}
