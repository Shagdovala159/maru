//! Windows Gamepad Engine supporting both XInput (dynamic `xinput1_4.dll` / `xinput9_1_0.dll`)
//! and DirectInput/HID controllers (`HidP_*` for PlayStation DualSense/DS4, Switch Pro, and generic pads).

use cat_rig::{GamepadInput, GamepadKey, GamepadLayout};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidP_GetButtonCaps,
    HidP_GetCaps, HidP_GetUsageValue, HidP_GetUsages, HidP_GetValueCaps, HidP_Input,
    HidP_MaxUsageListLength, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
    XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE, XUSER_MAX_COUNT,
};
use windows::Win32::UI::Input::{
    GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICE, RAWINPUTDEVICELIST,
    RID_DEVICE_INFO, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME,
    RIDI_PREPARSEDDATA, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows::core::{PCSTR, PCWSTR};

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

fn load_xinput_get_state() -> Option<XInputGetStateFn> {
    static FN_PTR: OnceLock<Option<XInputGetStateFn>> = OnceLock::new();
    *FN_PTR.get_or_init(|| unsafe {
        for dll in ["xinput1_4.dll", "xinput9_1_0.dll", "xinput1_3.dll"] {
            let w: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
            let Ok(module) = LoadLibraryExW(PCWSTR(w.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            else {
                continue;
            };
            if let Some(proc) = GetProcAddress(module, PCSTR(c"XInputGetState".as_ptr().cast())) {
                return Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    XInputGetStateFn,
                >(proc));
            }
        }
        None
    })
}

#[derive(Default, Clone, Copy)]
struct ActivityTracker {
    reference: GamepadInput,
    keys: u32,
    order: u64,
}

impl ActivityTracker {
    fn record(&mut self, input: GamepadInput, clock: &mut u64) {
        let pressed = (input.keys & !self.keys) != 0;
        self.keys = input.keys;
        let x = GamepadInput::apply_deadzone(input.x);
        let y = GamepadInput::apply_deadzone(input.y);
        let moved =
            (x != 0.0 || y != 0.0) && (x - self.reference.x).hypot(y - self.reference.y) > 0.09;
        let triggered = (input.lt >= 0.20 && (input.lt - self.reference.lt).abs() > 0.10)
            || (input.rt >= 0.20 && (input.rt - self.reference.rt).abs() > 0.10);
        if pressed || moved || triggered {
            *clock = clock.wrapping_add(1);
            self.order = *clock;
            self.reference = GamepadInput {
                keys: 0,
                x,
                y,
                lt: input.lt,
                rt: input.rt,
            };
        }
        if x == 0.0 && y == 0.0 {
            self.reference.x = 0.0;
            self.reference.y = 0.0;
        }
        if input.lt < 0.12 {
            self.reference.lt = 0.0;
        }
        if input.rt < 0.12 {
            self.reference.rt = 0.0;
        }
    }
}

struct HidPad {
    activity: ActivityTracker,
    layout: GamepadLayout,
    vendor: u32,
    preparsed: Vec<u8>,
    buttons: Vec<HIDP_BUTTON_CAPS>,
    values: Vec<HIDP_VALUE_CAPS>,
    usage_buf: Vec<u16>,
    report_bytes: usize,
    axes: [f32; 6],
    present: [bool; 6],
    hat: u32,
    report_keys: [u32; 256],
    report_ids: bool,
    input: GamepadInput,
}

impl HidPad {
    fn preparsed_ptr(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.preparsed.as_ptr() as isize)
    }

    fn map_button(usage: u16, vendor: u32) -> u32 {
        use GamepadKey::*;
        let table: [GamepadKey; 12] = if vendor == 0x054c {
            [West, South, East, North, Lb, Rb, Lt, Rt, View, Menu, Ls, Rs]
        } else {
            [South, East, West, North, Lb, Rb, Lt, Rt, View, Menu, Ls, Rs]
        };
        if (1..=12).contains(&usage) {
            table[(usage - 1) as usize].bit()
        } else {
            0
        }
    }

    fn process_report(&mut self, report: &mut [u8]) {
        if self.report_bytes == 0 || report.len() < self.report_bytes {
            return;
        }
        let slice = &mut report[..self.report_bytes];
        let report_id = if self.report_ids { slice[0] } else { 0 };
        let prep = self.preparsed_ptr();

        let mut keys = 0u32;
        for cap in &self.buttons {
            if cap.ReportID != report_id || cap.UsagePage != 0x09 || self.usage_buf.is_empty() {
                continue;
            }
            let mut count = self.usage_buf.len() as u32;
            let status = unsafe {
                HidP_GetUsages(
                    HidP_Input,
                    cap.UsagePage,
                    cap.LinkCollection,
                    self.usage_buf.as_mut_ptr(),
                    &mut count,
                    prep,
                    slice,
                )
            };
            if status == HIDP_STATUS_SUCCESS {
                for &u in &self.usage_buf[..(count as usize).min(self.usage_buf.len())] {
                    keys |= Self::map_button(u, self.vendor);
                }
            }
        }
        self.report_keys[report_id as usize] = keys;

        for cap in &self.values {
            if cap.ReportID != report_id || cap.UsagePage != 0x01 {
                continue;
            }
            let (lo, hi) = unsafe {
                if cap.IsRange.as_bool() {
                    (cap.Anonymous.Range.UsageMin, cap.Anonymous.Range.UsageMax)
                } else {
                    (cap.Anonymous.NotRange.Usage, cap.Anonymous.NotRange.Usage)
                }
            };
            let start = lo.max(0x30);
            let end = hi.min(0x39);
            for usage in start..=end {
                let mut value = 0u32;
                let status = unsafe {
                    HidP_GetUsageValue(
                        HidP_Input,
                        cap.UsagePage,
                        cap.LinkCollection,
                        usage,
                        &mut value,
                        prep,
                        slice,
                    )
                };
                if status != HIDP_STATUS_SUCCESS {
                    continue;
                }
                let raw = if cap.LogicalMin < 0
                    && cap.BitSize > 0
                    && cap.BitSize < 32
                    && (value & (1u32 << (cap.BitSize - 1))) != 0
                {
                    (value | (!0u32 << cap.BitSize)) as i32
                } else {
                    value as i32
                };
                if usage == 0x39 {
                    let dir = raw - cap.LogicalMin;
                    let hat_table = [
                        GamepadKey::Up.bit(),
                        GamepadKey::Up.bit() | GamepadKey::Right.bit(),
                        GamepadKey::Right.bit(),
                        GamepadKey::Right.bit() | GamepadKey::Down.bit(),
                        GamepadKey::Down.bit(),
                        GamepadKey::Down.bit() | GamepadKey::Left.bit(),
                        GamepadKey::Left.bit(),
                        GamepadKey::Left.bit() | GamepadKey::Up.bit(),
                    ];
                    self.hat = if (0..8).contains(&dir) && raw <= cap.LogicalMax {
                        hat_table[dir as usize]
                    } else {
                        0
                    };
                } else if usage <= 0x35 && cap.LogicalMax > cap.LogicalMin {
                    let idx = (usage - 0x30) as usize;
                    let norm = ((raw - cap.LogicalMin) as f32
                        / (cap.LogicalMax - cap.LogicalMin) as f32)
                        .clamp(0.0, 1.0);
                    self.axes[idx] = norm;
                    self.present[idx] = true;
                }
            }
        }

        let mut input = GamepadInput {
            keys: self.hat,
            ..Default::default()
        };
        for &rk in &self.report_keys {
            input.keys |= rk;
        }
        let axis = |idx: usize| -> f32 {
            if self.present[idx] {
                self.axes[idx] * 2.0 - 1.0
            } else {
                0.0
            }
        };
        let sony = self.vendor == 0x054c;
        input.x = axis(0);
        input.y = axis(1);
        let alt_stick = sony || (self.vendor == 0x057e && (!self.present[3] || !self.present[4]));
        let (rx, ry) = if alt_stick {
            (axis(2), axis(5))
        } else {
            (axis(3), axis(4))
        };
        if rx * rx + ry * ry > input.x * input.x + input.y * input.y {
            input.x = rx;
            input.y = ry;
        }
        if sony {
            if self.present[3] {
                input.lt = self.axes[3];
                input.keys &= !GamepadKey::Lt.bit();
            }
            if self.present[4] {
                input.rt = self.axes[4];
                input.keys &= !GamepadKey::Rt.bit();
            }
        } else if self.vendor != 0x057e && self.present[2] {
            input.keys &= !(GamepadKey::Lt.bit() | GamepadKey::Rt.bit());
            if self.present[5] {
                input.lt = self.axes[2];
                input.rt = self.axes[5];
            } else {
                input.lt = axis(2).max(0.0);
                input.rt = (-axis(2)).max(0.0);
            }
        }
        self.input = input;
    }
}

/// Snapshot returned by [`WinGamepadEngine::poll`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PolledGamepad {
    pub connected: bool,
    pub layout: GamepadLayout,
    pub input: GamepadInput,
}

pub struct WinGamepadEngine {
    hid: HashMap<usize, HidPad>,
    active_hid: Option<usize>,
    active_slot: usize,
    slot_activity: [ActivityTracker; XUSER_MAX_COUNT as usize],
    clock: u64,
    next_scan: f64,
    xinput_hint_layout: Option<GamepadLayout>,
}

impl Default for WinGamepadEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WinGamepadEngine {
    pub fn new() -> Self {
        Self {
            hid: HashMap::new(),
            active_hid: None,
            active_slot: XUSER_MAX_COUNT as usize,
            slot_activity: [ActivityTracker::default(); XUSER_MAX_COUNT as usize],
            clock: 0,
            next_scan: 0.0,
            xinput_hint_layout: None,
        }
    }

    /// Registers Raw Input HID Joysticks (`0x01/0x04`) and Gamepads (`0x01/0x05`).
    pub fn register_raw_input(&mut self, hwnd: HWND) {
        let devices = [
            RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x04,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            },
            RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x05,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            },
        ];
        unsafe {
            let _ = RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        }
    }

    pub fn on_device_change(&mut self, device: HANDLE, removed: bool) {
        if removed {
            let key = device.0 as usize;
            self.hid.remove(&key);
            if self.active_hid == Some(key) {
                self.active_hid = None;
            }
        }
        self.next_scan = 0.0;
    }

    /// Feeds a `RIM_TYPEHID` packet payload (split into `count` reports of `size_hid` bytes each).
    pub fn handle_raw_hid(
        &mut self,
        device: HANDLE,
        raw_bytes: &[u8],
        size_hid: usize,
        count: usize,
    ) {
        if size_hid == 0 || count == 0 {
            return;
        }
        if !self.add_hid(device, false) {
            return;
        }
        let key = device.0 as usize;
        let Some(pad) = self.hid.get_mut(&key) else {
            return;
        };
        let mut report_buf = vec![0u8; size_hid];
        for i in 0..count {
            let start = i * size_hid;
            let end = start + size_hid;
            if end > raw_bytes.len() {
                break;
            }
            report_buf.copy_from_slice(&raw_bytes[start..end]);
            pad.process_report(&mut report_buf);
            pad.activity.record(pad.input, &mut self.clock);
        }
    }

    fn add_hid(&mut self, handle: HANDLE, collect_hints: bool) -> bool {
        let key = handle.0 as usize;
        if self.hid.contains_key(&key) {
            return true;
        }
        unsafe {
            let mut info = RID_DEVICE_INFO {
                cbSize: std::mem::size_of::<RID_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            let mut len = std::mem::size_of::<RID_DEVICE_INFO>() as u32;
            if GetRawInputDeviceInfoW(
                handle,
                RIDI_DEVICEINFO,
                Some((&raw mut info).cast::<c_void>()),
                &mut len,
            ) == u32::MAX
            {
                return false;
            }
            if info.dwType != RIM_TYPEHID
                || info.Anonymous.hid.usUsagePage != 0x01
                || (info.Anonymous.hid.usUsage != 0x04 && info.Anonymous.hid.usUsage != 0x05)
            {
                return false;
            }

            let mut name_len = 0u32;
            if GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, None, &mut name_len) == u32::MAX
                || name_len == 0
            {
                return false;
            }
            let mut path_w = vec![0u16; name_len as usize];
            if GetRawInputDeviceInfoW(
                handle,
                RIDI_DEVICENAME,
                Some(path_w.as_mut_ptr().cast::<c_void>()),
                &mut name_len,
            ) == u32::MAX
            {
                return false;
            }
            let path = String::from_utf16_lossy(&path_w).to_ascii_uppercase();
            let vendor = info.Anonymous.hid.dwVendorId;
            let layout = GamepadLayout::from_vendor_id(vendor);

            // XInput devices contain "IG_" in their HID path; let XInput handle them to avoid duplicates.
            if path.contains("IG_") && load_xinput_get_state().is_some() {
                if collect_hints {
                    self.xinput_hint_layout = Some(layout);
                }
                return false;
            }

            let mut prep_len = 0u32;
            if GetRawInputDeviceInfoW(handle, RIDI_PREPARSEDDATA, None, &mut prep_len) == u32::MAX
                || prep_len == 0
            {
                return false;
            }
            let mut preparsed = vec![0u8; prep_len as usize];
            if GetRawInputDeviceInfoW(
                handle,
                RIDI_PREPARSEDDATA,
                Some(preparsed.as_mut_ptr().cast::<c_void>()),
                &mut prep_len,
            ) == u32::MAX
            {
                return false;
            }

            let prep = PHIDP_PREPARSED_DATA(preparsed.as_ptr() as isize);
            let mut caps = HIDP_CAPS::default();
            if HidP_GetCaps(prep, &mut caps) != HIDP_STATUS_SUCCESS {
                return false;
            }

            let mut n_btn = caps.NumberInputButtonCaps;
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); n_btn as usize];
            if n_btn > 0
                && HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut n_btn, prep)
                    != HIDP_STATUS_SUCCESS
            {
                n_btn = 0;
            }
            buttons.truncate(n_btn as usize);

            let mut n_val = caps.NumberInputValueCaps;
            let mut values = vec![HIDP_VALUE_CAPS::default(); n_val as usize];
            if n_val > 0
                && HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n_val, prep)
                    != HIDP_STATUS_SUCCESS
            {
                n_val = 0;
            }
            values.truncate(n_val as usize);

            let max_usages = HidP_MaxUsageListLength(HidP_Input, 0x09, prep) as usize;
            let report_ids =
                buttons.iter().any(|b| b.ReportID != 0) || values.iter().any(|v| v.ReportID != 0);

            self.hid.insert(
                key,
                HidPad {
                    activity: ActivityTracker::default(),
                    layout,
                    vendor,
                    preparsed,
                    buttons,
                    values,
                    usage_buf: vec![0u16; max_usages],
                    report_bytes: caps.InputReportByteLength as usize,
                    axes: [0.0; 6],
                    present: [false; 6],
                    hat: 0,
                    report_keys: [0; 256],
                    report_ids,
                    input: GamepadInput::default(),
                },
            );
            true
        }
    }

    fn enumerate_hid(&mut self) {
        unsafe {
            let mut count = 0u32;
            let entry_sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
            if GetRawInputDeviceList(None, &mut count, entry_sz) == u32::MAX {
                return;
            }
            self.xinput_hint_layout = None;
            if count == 0 {
                self.hid.clear();
                self.active_hid = None;
                return;
            }
            let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let read = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, entry_sz);
            if read == u32::MAX {
                return;
            }
            let list = &list[..(read as usize).min(list.len())];
            for dev in list {
                if dev.dwType == RIM_TYPEHID {
                    self.add_hid(dev.hDevice, true);
                }
            }
            self.hid.retain(|&h, _| {
                list.iter()
                    .any(|d| d.dwType == RIM_TYPEHID && (d.hDevice.0 as usize) == h)
            });
            if let Some(ah) = self.active_hid
                && !self.hid.contains_key(&ah)
            {
                self.active_hid = None;
            }
        }
    }

    fn xinput_to_controls(p: XINPUT_GAMEPAD) -> GamepadInput {
        let mut keys = 0u32;
        let map = [
            (XINPUT_GAMEPAD_A.0, GamepadKey::South),
            (XINPUT_GAMEPAD_B.0, GamepadKey::East),
            (XINPUT_GAMEPAD_X.0, GamepadKey::West),
            (XINPUT_GAMEPAD_Y.0, GamepadKey::North),
            (XINPUT_GAMEPAD_LEFT_SHOULDER.0, GamepadKey::Lb),
            (XINPUT_GAMEPAD_RIGHT_SHOULDER.0, GamepadKey::Rb),
            (XINPUT_GAMEPAD_LEFT_THUMB.0, GamepadKey::Ls),
            (XINPUT_GAMEPAD_RIGHT_THUMB.0, GamepadKey::Rs),
            (XINPUT_GAMEPAD_BACK.0, GamepadKey::View),
            (XINPUT_GAMEPAD_START.0, GamepadKey::Menu),
            (XINPUT_GAMEPAD_DPAD_UP.0, GamepadKey::Up),
            (XINPUT_GAMEPAD_DPAD_DOWN.0, GamepadKey::Down),
            (XINPUT_GAMEPAD_DPAD_LEFT.0, GamepadKey::Left),
            (XINPUT_GAMEPAD_DPAD_RIGHT.0, GamepadKey::Right),
        ];
        for (mask, k) in map {
            if (p.wButtons.0 & mask) != 0 {
                keys |= k.bit();
            }
        }
        let mut x = (p.sThumbLX as f32) / 32768.0;
        let mut y = -(p.sThumbLY as f32) / 32768.0;
        let rx = (p.sThumbRX as f32) / 32768.0;
        let ry = -(p.sThumbRY as f32) / 32768.0;
        if rx * rx + ry * ry > x * x + y * y {
            x = rx;
            y = ry;
        }
        GamepadInput {
            keys,
            x,
            y,
            lt: (p.bLeftTrigger as f32) / 255.0,
            rt: (p.bRightTrigger as f32) / 255.0,
        }
    }

    /// Polls all connected XInput + HID controllers and returns the most recently active one.
    pub fn poll(&mut self, now: f64, enabled: bool) -> PolledGamepad {
        if !enabled {
            return PolledGamepad::default();
        }
        if now >= self.next_scan {
            self.next_scan = now + 0.8;
            self.enumerate_hid();
        }

        let max_slots = XUSER_MAX_COUNT as usize;
        let mut inputs = [GamepadInput::default(); XUSER_MAX_COUNT as usize];
        let mut online = [false; XUSER_MAX_COUNT as usize];

        if let Some(get_state) = load_xinput_get_state() {
            for slot in 0..max_slots {
                let mut st = XINPUT_STATE::default();
                let res = unsafe { get_state(slot as u32, &mut st) };
                if res != ERROR_SUCCESS.0 {
                    self.slot_activity[slot] = ActivityTracker::default();
                    continue;
                }
                online[slot] = true;
                inputs[slot] = Self::xinput_to_controls(st.Gamepad);
                self.slot_activity[slot].record(inputs[slot], &mut self.clock);
            }
        }

        let mut slot = if self.active_slot < max_slots && online[self.active_slot] {
            self.active_slot
        } else {
            max_slots
        };
        let mut selected_hid = self.active_hid.filter(|h| self.hid.contains_key(h));
        let mut latest = if slot < max_slots {
            self.slot_activity[slot].order
        } else if let Some(h) = selected_hid {
            self.hid[&h].activity.order
        } else {
            0
        };

        for (candidate, &is_on) in online.iter().enumerate() {
            if !is_on {
                continue;
            }
            let ord = self.slot_activity[candidate].order;
            if ord > latest || (slot == max_slots && selected_hid.is_none()) {
                latest = ord;
                slot = candidate;
                selected_hid = None;
            }
        }
        for (&h, pad) in &self.hid {
            let ord = pad.activity.order;
            if ord > latest || (slot == max_slots && selected_hid.is_none()) {
                latest = ord;
                slot = max_slots;
                selected_hid = Some(h);
            }
        }

        self.active_slot = slot;
        self.active_hid = selected_hid;

        if let Some(h) = selected_hid {
            let pad = &self.hid[&h];
            return PolledGamepad {
                connected: true,
                layout: pad.layout,
                input: pad.input,
            };
        }
        if slot < max_slots {
            return PolledGamepad {
                connected: true,
                layout: self.xinput_hint_layout.unwrap_or(GamepadLayout::Xbox),
                input: inputs[slot],
            };
        }
        PolledGamepad::default()
    }
}
