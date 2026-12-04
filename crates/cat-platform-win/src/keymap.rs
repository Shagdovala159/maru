//! Windows Raw Input scancode mapping, HKL-aware async VK resolution (Red-Line #7),
//! and no-state-change `ToUnicodeEx` keycap badge labeling.

use cat_input_state::async_virtual_key;
use cat_rig::PhysicalKey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HKL, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx, VK_BACK, VK_CAPITAL,
    VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9,
    VK_F10, VK_F11, VK_F12, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_OEM_1, VK_OEM_2,
    VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE, VK_TAB,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, RI_KEY_E0,
};

/// Maps Windows Raw Input hardware scancode + E0 flag (+ VKey fallback) to `PhysicalKey`.
/// Hardware scancodes are independent of IME state and work inside DirectX/Vulkan games.
/// Windows `kbdclass` has already applied the registry Scancode Map, so never re-apply it.
pub fn map_raw_input_key(make_code: u16, flags: u16, vkey: u16) -> Option<PhysicalKey> {
    use PhysicalKey::*;
    let is_e0 = (flags & (RI_KEY_E0 as u16)) != 0;

    if is_e0 {
        let mapped = match make_code {
            0x1C => Some(Enter),        // Numpad Enter
            0x1D => Some(RightControl), // Right Ctrl
            0x35 => Some(Slash),        // Numpad /
            0x38 => Some(RightOption),  // Right Alt
            0x48 => Some(ArrowUp),
            0x4B => Some(ArrowLeft),
            0x4D => Some(ArrowRight),
            0x50 => Some(ArrowDown),
            0x53 => Some(ForwardDelete),
            0x5B => Some(LeftCommand),  // Left Win
            0x5C => Some(RightCommand), // Right Win
            _ => None,
        };
        if mapped.is_some() {
            return mapped;
        }
    } else {
        let mapped = match make_code {
            0x01 => Some(Escape),
            0x02 => Some(K1),
            0x03 => Some(K2),
            0x04 => Some(K3),
            0x05 => Some(K4),
            0x06 => Some(K5),
            0x07 => Some(K6),
            0x08 => Some(K7),
            0x09 => Some(K8),
            0x0A => Some(K9),
            0x0B => Some(K0),
            0x0C => Some(Minus),
            0x0D => Some(Equal),
            0x0E => Some(Backspace),
            0x0F => Some(Tab),
            0x10 => Some(Q),
            0x11 => Some(W),
            0x12 => Some(E),
            0x13 => Some(R),
            0x14 => Some(T),
            0x15 => Some(Y),
            0x16 => Some(U),
            0x17 => Some(I),
            0x18 => Some(O),
            0x19 => Some(P),
            0x1A => Some(LeftBracket),
            0x1B => Some(RightBracket),
            0x1C => Some(Enter),
            0x1D => Some(LeftControl),
            0x1E => Some(A),
            0x1F => Some(S),
            0x20 => Some(D),
            0x21 => Some(F),
            0x22 => Some(G),
            0x23 => Some(H),
            0x24 => Some(J),
            0x25 => Some(K),
            0x26 => Some(L),
            0x27 => Some(Semicolon),
            0x28 => Some(Quote),
            0x29 => Some(Grave),
            0x2A => Some(LeftShift),
            0x2B => Some(Backslash),
            0x2C => Some(Z),
            0x2D => Some(X),
            0x2E => Some(C),
            0x2F => Some(V),
            0x30 => Some(B),
            0x31 => Some(N),
            0x32 => Some(M),
            0x33 => Some(Comma),
            0x34 => Some(Period),
            0x35 => Some(Slash),
            0x36 => Some(RightShift),
            0x38 => Some(LeftOption),
            0x39 => Some(Space),
            0x3A => Some(CapsLock),
            0x3B => Some(F1),
            0x3C => Some(F2),
            0x3D => Some(F3),
            0x3E => Some(F4),
            0x3F => Some(F5),
            0x40 => Some(F6),
            0x41 => Some(F7),
            0x42 => Some(F8),
            0x43 => Some(F9),
            0x44 => Some(F10),
            0x57 => Some(F11),
            0x58 => Some(F12),
            // Numpad digits
            0x47 => Some(K7),
            0x48 => Some(K8),
            0x49 => Some(K9),
            0x4B => Some(K4),
            0x4C => Some(K5),
            0x4D => Some(K6),
            0x4F => Some(K1),
            0x50 => Some(K2),
            0x51 => Some(K3),
            0x52 => Some(K0),
            0x53 => Some(Period),
            _ => None,
        };
        if mapped.is_some() {
            return mapped;
        }
    }

    // Virtual-key fallback
    const LETTERS: [PhysicalKey; 26] = [
        A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    ];
    if (b'A' as u16..=b'Z' as u16).contains(&vkey) {
        return Some(LETTERS[(vkey - b'A' as u16) as usize]);
    }
    match vkey {
        v if v == VK_SPACE.0 => Some(Space),
        v if v == VK_RETURN.0 => Some(Enter),
        v if v == VK_BACK.0 => Some(Backspace),
        v if v == VK_DELETE.0 => Some(ForwardDelete),
        v if v == VK_ESCAPE.0 => Some(Escape),
        v if v == VK_UP.0 => Some(ArrowUp),
        v if v == VK_DOWN.0 => Some(ArrowDown),
        v if v == VK_LEFT.0 => Some(ArrowLeft),
        v if v == VK_RIGHT.0 => Some(ArrowRight),
        _ => None,
    }
}

/// Canonical QWERTY Windows Virtual Key for each `PhysicalKey`.
pub const fn physical_key_to_vk(key: PhysicalKey) -> u32 {
    use PhysicalKey::*;
    match key {
        A => b'A' as u32,
        B => b'B' as u32,
        C => b'C' as u32,
        D => b'D' as u32,
        E => b'E' as u32,
        F => b'F' as u32,
        G => b'G' as u32,
        H => b'H' as u32,
        I => b'I' as u32,
        J => b'J' as u32,
        K => b'K' as u32,
        L => b'L' as u32,
        M => b'M' as u32,
        N => b'N' as u32,
        O => b'O' as u32,
        P => b'P' as u32,
        Q => b'Q' as u32,
        R => b'R' as u32,
        S => b'S' as u32,
        T => b'T' as u32,
        U => b'U' as u32,
        V => b'V' as u32,
        W => b'W' as u32,
        X => b'X' as u32,
        Y => b'Y' as u32,
        Z => b'Z' as u32,
        K0 => b'0' as u32,
        K1 => b'1' as u32,
        K2 => b'2' as u32,
        K3 => b'3' as u32,
        K4 => b'4' as u32,
        K5 => b'5' as u32,
        K6 => b'6' as u32,
        K7 => b'7' as u32,
        K8 => b'8' as u32,
        K9 => b'9' as u32,
        Space => VK_SPACE.0 as u32,
        Enter => VK_RETURN.0 as u32,
        Backspace => VK_BACK.0 as u32,
        Tab => VK_TAB.0 as u32,
        Escape => VK_ESCAPE.0 as u32,
        CapsLock => VK_CAPITAL.0 as u32,
        LeftShift => VK_LSHIFT.0 as u32,
        RightShift => VK_RSHIFT.0 as u32,
        LeftControl => VK_LCONTROL.0 as u32,
        RightControl => VK_RCONTROL.0 as u32,
        LeftOption => VK_LMENU.0 as u32,
        RightOption => VK_RMENU.0 as u32,
        LeftCommand => VK_LWIN.0 as u32,
        RightCommand => VK_RWIN.0 as u32,
        ArrowUp => VK_UP.0 as u32,
        ArrowDown => VK_DOWN.0 as u32,
        ArrowLeft => VK_LEFT.0 as u32,
        ArrowRight => VK_RIGHT.0 as u32,
        F1 => VK_F1.0 as u32,
        F2 => VK_F2.0 as u32,
        F3 => VK_F3.0 as u32,
        F4 => VK_F4.0 as u32,
        F5 => VK_F5.0 as u32,
        F6 => VK_F6.0 as u32,
        F7 => VK_F7.0 as u32,
        F8 => VK_F8.0 as u32,
        F9 => VK_F9.0 as u32,
        F10 => VK_F10.0 as u32,
        F11 => VK_F11.0 as u32,
        F12 => VK_F12.0 as u32,
        Minus => VK_OEM_MINUS.0 as u32,
        Equal => VK_OEM_PLUS.0 as u32,
        LeftBracket => VK_OEM_4.0 as u32,
        RightBracket => VK_OEM_6.0 as u32,
        Backslash => VK_OEM_5.0 as u32,
        Semicolon => VK_OEM_1.0 as u32,
        Quote => VK_OEM_7.0 as u32,
        Comma => VK_OEM_COMMA.0 as u32,
        Period => VK_OEM_PERIOD.0 as u32,
        Slash => VK_OEM_2.0 as u32,
        Grave => VK_OEM_3.0 as u32,
        ForwardDelete => VK_DELETE.0 as u32,
    }
}

/// Returns the foreground thread's active keyboard layout (`HKL`).
pub fn foreground_keyboard_layout() -> HKL {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        GetKeyboardLayout(tid)
    }
}

/// Resolves the `GetAsyncKeyState` virtual key for `key` under `layout` (Red-Line #7).
pub fn resolve_async_vk_for_hkl(key: PhysicalKey, layout: HKL) -> u32 {
    async_virtual_key(
        key,
        physical_key_to_vk(key),
        |scan| map_raw_input_key(scan as u16, 0, 0),
        |scan| unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, layout) },
    )
}

/// Translates a printable main-zone key into its active-layout floating badge label using
/// `ToUnicodeEx` with flag `4` (Windows 10 1607+ no-dead-key-state-change).
pub fn layout_key_badge(key: PhysicalKey, scan_code: u32) -> String {
    let fallback = key.badge_label();
    if fallback.len() != 1 || !fallback.is_ascii() {
        return fallback.to_string();
    }

    let mut scan = scan_code & 0xff;
    if scan == 0 {
        for cand in 1..0x36 {
            if map_raw_input_key(cand as u16, 0, 0) == Some(key) {
                scan = cand;
                break;
            }
        }
    }
    // Numpad keys keep their fixed labels.
    if scan == 0 || scan >= 0x47 {
        return fallback.to_string();
    }

    unsafe {
        let layout = foreground_keyboard_layout();
        let vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, layout);
        if vk == 0 {
            return fallback.to_string();
        }
        let keys = [0u8; 256];
        let mut chars = [0u16; 8];
        // Flag 4 = do not change keyboard dead-key state (Win10 1607+).
        let len = ToUnicodeEx(vk, scan, &keys, &mut chars, 4, layout);
        if len == 0 || chars[0] <= b' ' as u16 || chars[0] == 0x7f {
            return fallback.to_string();
        }
        let count = if len < 0 {
            1
        } else {
            (len as usize).min(chars.len())
        };
        if let Ok(s) = String::from_utf16(&chars[..count]) {
            let trimmed = s.trim();
            if !trimmed.is_empty() && trimmed.is_ascii() {
                return trimmed.to_uppercase();
            }
        }
    }
    fallback.to_string()
}
