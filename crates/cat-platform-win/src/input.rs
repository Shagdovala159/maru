//! Windows 3-layer global input engine:
//! 1. Raw Input (`RIDEV_INPUTSINK | RIDEV_DEVNOTIFY`, zero-alloc 256 B stack buffer, `RI_MOUSE_WHEEL`).
//! 2. Dedicated `WH_KEYBOARD_LL` background thread (40 ms delay queue so Raw Input wins first).
//! 3. HKL-aware `GetAsyncKeyState` fallback + 5-second auto-recovery + UIPI elevation check.

use crate::dpi::normalized_cursor_on_active_monitor;
use crate::gamepad::WinGamepadEngine;
use crate::keymap::{
    foreground_keyboard_layout, map_raw_input_key, physical_key_to_vk, resolve_async_vk_for_hkl,
};
use cat_input_state::{
    HookKeyEvent, InputEvent, InputState, MouseButton, normalize_scan, valid_packet,
};
use cat_rig::PhysicalKey;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenProcess,
    OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, SetThreadPriority,
    THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_PAUSE, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT,
    RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEHID,
    RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetForegroundWindow, GetMessageTime, GetMessageW,
    GetSystemMetrics, GetWindowThreadProcessId, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW, RI_KEY_BREAK, RI_KEY_E0,
    RI_KEY_E1, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN,
    RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP,
    RI_MOUSE_WHEEL, SM_SWAPBUTTON, SW_SHOWNORMAL, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};
use windows::core::PCWSTR;

const MOUSE_MOVE_ABSOLUTE_FLAG: u16 = 0x0001;

pub const WM_HOOK_KEY_EVENT: u32 = WM_APP + 61;
const WM_HOOK_REINSTALL: u32 = WM_APP + 62;

/// High-precision monotonic clock in seconds (shared across main thread and LL-hook thread).
pub fn now_seconds() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

#[repr(C, align(8))]
struct RawInputStackBuf([u8; 256]);

struct HookShared {
    queue: Mutex<Vec<HookKeyEvent>>,
    notify_hwnd: AtomicIsize,
    thread_id: AtomicU32,
    hook_active: AtomicBool,
}

impl HookShared {
    fn new() -> Self {
        Self {
            queue: Mutex::new(Vec::with_capacity(32)),
            notify_hwnd: AtomicIsize::new(0),
            thread_id: AtomicU32::new(0),
            hook_active: AtomicBool::new(false),
        }
    }
}

thread_local! {
    static HOOK_SHARED_TLS: std::cell::RefCell<Option<Arc<HookShared>>> =
        const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code == HC_ACTION as i32 && l_param.0 != 0 {
        let msg = w_param.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if is_down || is_up {
            let kb = unsafe { &*(l_param.0 as *const KBDLLHOOKSTRUCT) };
            let extended = (kb.flags.0 & LLKHF_EXTENDED.0) != 0;
            let flags = if extended { RI_KEY_E0 as u16 } else { 0 };
            if let Some(key) = map_raw_input_key(kb.scanCode as u16, flags, kb.vkCode as u16) {
                let scan = normalize_scan(kb.scanCode, extended, kb.vkCode == VK_PAUSE.0 as u32);
                let ev = HookKeyEvent {
                    key,
                    is_down,
                    scan,
                    vk: physical_key_to_vk(key),
                    tick: kb.time,
                    received: now_seconds(),
                };
                HOOK_SHARED_TLS.with(|cell| {
                    if let Some(shared) = cell.borrow().as_ref() {
                        if let Ok(mut q) = shared.queue.lock()
                            && q.len() < 256
                        {
                            q.push(ev);
                        }
                        let raw_hwnd = shared.notify_hwnd.load(Ordering::Relaxed);
                        if raw_hwnd != 0 {
                            let _ = unsafe {
                                PostMessageW(
                                    HWND(raw_hwnd as *mut _),
                                    WM_HOOK_KEY_EVENT,
                                    WPARAM(0),
                                    LPARAM(0),
                                )
                            };
                        }
                    }
                });
            }
        }
    }
    unsafe { CallNextHookEx(HHOOK::default(), n_code, w_param, l_param) }
}

pub struct WinInputEngine {
    pub state: InputState,
    pub raw_input_registered: bool,
    hook_shared: Arc<HookShared>,
    hook_thread: Option<JoinHandle<()>>,
    cached_hkl: isize,
    cached_async_vks: Vec<u32>,
    last_async_poll_time: f64,
    verified_pen_cache: HashMap<usize, bool>,
    last_tablet_scan_time: f64,
}

impl Default for WinInputEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WinInputEngine {
    pub fn new() -> Self {
        Self {
            state: InputState::new(),
            raw_input_registered: false,
            hook_shared: Arc::new(HookShared::new()),
            hook_thread: None,
            cached_hkl: 0,
            cached_async_vks: Vec::new(),
            last_async_poll_time: -10.0,
            verified_pen_cache: HashMap::new(),
            last_tablet_scan_time: -10.0,
        }
    }

    pub fn is_mouse_buttons_swapped() -> bool {
        unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 }
    }

    pub fn register_raw_input(&mut self, hwnd: HWND) -> bool {
        let rid = [
            // Keyboard (Generic Desktop 0x01, Usage 0x06)
            RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x06,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            },
            // Mouse (Generic Desktop 0x01, Usage 0x02) — captures relative deltas, clicks, RI_MOUSE_WHEEL
            RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            },
            // Pen Digitizer (Digitizers 0x0D, Usage 0x02) — detects graphics tablet stylus activity
            RAWINPUTDEVICE {
                usUsagePage: 0x0D,
                usUsage: 0x02,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            },
        ];
        self.raw_input_registered = unsafe {
            RegisterRawInputDevices(&rid, std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_ok()
        };
        self.raw_input_registered
    }

    pub fn install_keyboard_hook(&mut self, notify_hwnd: HWND, reinstall: bool) {
        if !notify_hwnd.0.is_null() {
            self.hook_shared
                .notify_hwnd
                .store(notify_hwnd.0 as isize, Ordering::Relaxed);
        }
        if self.hook_thread.is_some() {
            let tid = self.hook_shared.thread_id.load(Ordering::Acquire);
            if tid != 0 && (reinstall || !self.hook_shared.hook_active.load(Ordering::Acquire)) {
                let _ = unsafe {
                    PostThreadMessageW(
                        tid,
                        WM_HOOK_REINSTALL,
                        WPARAM(usize::from(reinstall)),
                        LPARAM(0),
                    )
                };
            }
            return;
        }

        self.hook_shared.thread_id.store(0, Ordering::Relaxed);
        let shared = Arc::clone(&self.hook_shared);
        self.hook_thread = Some(thread::spawn(move || {
            HOOK_SHARED_TLS.with(|cell| {
                *cell.borrow_mut() = Some(Arc::clone(&shared));
            });

            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
                shared
                    .thread_id
                    .store(GetCurrentThreadId(), Ordering::Release);

                let hmod = GetModuleHandleW(None).unwrap_or_default();
                let mut hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hmod, 0).ok();
                shared.hook_active.store(hook.is_some(), Ordering::Release);

                while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                    if msg.message == WM_HOOK_REINSTALL && (hook.is_none() || msg.wParam.0 != 0) {
                        if let Some(old) = hook.take() {
                            let _ = UnhookWindowsHookEx(old);
                        }
                        hook = SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(low_level_keyboard_proc),
                            hmod,
                            0,
                        )
                        .ok();
                        shared.hook_active.store(hook.is_some(), Ordering::Release);
                    }
                }

                if let Some(h) = hook.take() {
                    let _ = UnhookWindowsHookEx(h);
                }
            }

            HOOK_SHARED_TLS.with(|cell| {
                *cell.borrow_mut() = None;
            });
            shared.hook_active.store(false, Ordering::Release);
            shared.thread_id.store(0, Ordering::Release);
        }));
    }

    pub fn uninstall_keyboard_hook(&mut self) {
        if let Some(handle) = self.hook_thread.take() {
            for _ in 0..50 {
                let tid = self.hook_shared.thread_id.load(Ordering::Acquire);
                if tid != 0 {
                    let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(1));
            }
            let _ = handle.join();
        }
    }

    /// Moves thread-queued LL-Hook events into `InputState`'s 40 ms delay queue and drains matured ones.
    pub fn drain_hook_events(&mut self, now: f64, out: &mut Vec<InputEvent>) {
        if let Ok(mut q) = self.hook_shared.queue.lock() {
            for ev in q.drain(..) {
                self.state.enqueue_hook_key(
                    ev.key,
                    ev.is_down,
                    ev.scan,
                    ev.vk,
                    ev.tick,
                    ev.received,
                );
            }
        }
        self.state.drain_hook_events(now, out);
    }

    /// Handles `WM_INPUT` using a stack-allocated 256-byte buffer (zero heap alloc at 8000 Hz!).
    pub fn handle_raw_input(
        &mut self,
        l_param: LPARAM,
        now: f64,
        gamepad: &mut WinGamepadEngine,
        out: &mut Vec<InputEvent>,
    ) {
        let hraw = HRAWINPUT(l_param.0 as *mut _);
        let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let mut size: u32 = 0;

        let res = unsafe { GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size) };
        if res != 0 || size == 0 {
            return;
        }

        let mut stack_buf = RawInputStackBuf([0u8; 256]);
        let mut heap_buf: Vec<u8> = Vec::new();
        let data_ptr = if (size as usize) <= stack_buf.0.len() {
            stack_buf.0.as_mut_ptr()
        } else {
            heap_buf.resize(size as usize, 0);
            heap_buf.as_mut_ptr()
        };

        let copied = unsafe {
            GetRawInputData(
                hraw,
                RID_INPUT,
                Some(data_ptr.cast()),
                &mut size,
                header_size,
            )
        };
        if copied != size {
            return;
        }

        let raw = unsafe { &*(data_ptr as *const RAWINPUT) };
        let dw_type = raw.header.dwType;

        if dw_type == RIM_TYPEKEYBOARD.0 {
            let kb = unsafe { raw.data.keyboard };
            if !valid_packet(kb.MakeCode as u32, kb.VKey as u32) {
                return;
            }
            let Some(key) = map_raw_input_key(kb.MakeCode, kb.Flags, kb.VKey) else {
                return;
            };
            let is_break = (kb.Flags as u32 & RI_KEY_BREAK) != 0;
            let scan = normalize_scan(
                kb.MakeCode as u32,
                (kb.Flags as u32 & RI_KEY_E0) != 0,
                (kb.Flags as u32 & RI_KEY_E1) != 0,
            );
            let tick = unsafe { GetMessageTime() as u32 };
            let device = raw.header.hDevice.0 as usize;
            self.state.on_raw_key(
                key,
                device,
                !is_break,
                scan,
                physical_key_to_vk(key),
                tick,
                now,
                out,
            );
        } else if dw_type == RIM_TYPEMOUSE.0 {
            let m = unsafe { raw.data.mouse };
            if (m.usFlags.0 & MOUSE_MOVE_ABSOLUTE_FLAG) == 0 && (m.lLastX != 0 || m.lLastY != 0) {
                self.state
                    .on_raw_mouse_delta(m.lLastX as f32, m.lLastY as f32, now);
            }

            let btn_flags = unsafe { m.Anonymous.Anonymous.usButtonFlags } as u32;
            let btn_data = unsafe { m.Anonymous.Anonymous.usButtonData };

            let swapped = Self::is_mouse_buttons_swapped();
            let primary = if swapped {
                MouseButton::Right
            } else {
                MouseButton::Left
            };
            let secondary = if swapped {
                MouseButton::Left
            } else {
                MouseButton::Right
            };

            if (btn_flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
                self.state.on_raw_mouse_button(primary, true, now, out);
            }
            if (btn_flags & RI_MOUSE_LEFT_BUTTON_UP) != 0 {
                self.state.on_raw_mouse_button(primary, false, now, out);
            }
            if (btn_flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
                self.state.on_raw_mouse_button(secondary, true, now, out);
            }
            if (btn_flags & RI_MOUSE_RIGHT_BUTTON_UP) != 0 {
                self.state.on_raw_mouse_button(secondary, false, now, out);
            }
            if (btn_flags & RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0 {
                self.state
                    .on_raw_mouse_button(MouseButton::Middle, true, now, out);
            }
            if (btn_flags & RI_MOUSE_MIDDLE_BUTTON_UP) != 0 {
                self.state
                    .on_raw_mouse_button(MouseButton::Middle, false, now, out);
            }
            if (btn_flags & RI_MOUSE_WHEEL) != 0 {
                self.state.on_raw_mouse_wheel(btn_data as i16, now, out);
            }
        } else if dw_type == RIM_TYPEHID.0 {
            let h_dev = raw.header.hDevice;
            let dev_key = h_dev.0 as usize;
            let is_pen = if let Some(&cached) = self.verified_pen_cache.get(&dev_key) {
                cached
            } else {
                if self.verified_pen_cache.len() > 64 {
                    self.verified_pen_cache.clear();
                }
                let ok = Self::is_external_pen_device(h_dev);
                self.verified_pen_cache.insert(dev_key, ok);
                ok
            };
            if is_pen {
                self.state.on_tablet_pen_activity(now);
            } else {
                let hid = unsafe { &raw.data.hid };
                let size_hid = hid.dwSizeHid as usize;
                let count = hid.dwCount as usize;
                let base_offset =
                    (&raw const hid.bRawData as usize).saturating_sub(data_ptr as usize);
                if size_hid > 0 && count > 0 && base_offset < (size as usize) {
                    let avail = (size as usize) - base_offset;
                    let max_count = count.min(avail / size_hid);
                    let raw_slice = unsafe {
                        std::slice::from_raw_parts(data_ptr.add(base_offset), max_count * size_hid)
                    };
                    gamepad.handle_raw_hid(h_dev, raw_slice, size_hid, max_count);
                }
            }
        }
    }

    fn is_external_pen_device(h_dev: HANDLE) -> bool {
        unsafe {
            let mut info = RID_DEVICE_INFO {
                cbSize: std::mem::size_of::<RID_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            let mut len = std::mem::size_of::<RID_DEVICE_INFO>() as u32;
            if GetRawInputDeviceInfoW(
                h_dev,
                RIDI_DEVICEINFO,
                Some((&raw mut info).cast::<c_void>()),
                &mut len,
            ) == u32::MAX
            {
                return false;
            }
            if info.dwType != RIM_TYPEHID
                || info.Anonymous.hid.usUsagePage != 0x0D
                || info.Anonymous.hid.usUsage != 0x02
            {
                return false;
            }
            let mut name_len = 0u32;
            if GetRawInputDeviceInfoW(h_dev, RIDI_DEVICENAME, None, &mut name_len) == u32::MAX
                || name_len == 0
            {
                return false;
            }
            let mut path_w = vec![0u16; name_len as usize];
            if GetRawInputDeviceInfoW(
                h_dev,
                RIDI_DEVICENAME,
                Some(path_w.as_mut_ptr().cast::<c_void>()),
                &mut name_len,
            ) == u32::MAX
            {
                return false;
            }
            let path = String::from_utf16_lossy(&path_w).to_ascii_uppercase();
            !(path.contains("ROOT#")
                || path.contains("VIRTUAL")
                || path.contains("VHID")
                || path.contains("HID_DEVICE_SYSTEM"))
        }
    }

    /// Periodically scans attached Raw Input HID list for physical external drawing tablets.
    pub fn refresh_tablet_presence(&mut self, now: f64) {
        if now - self.last_tablet_scan_time < 2.5 {
            return;
        }
        self.last_tablet_scan_time = now;
        unsafe {
            let mut count = 0u32;
            let entry_sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
            if GetRawInputDeviceList(None, &mut count, entry_sz) == u32::MAX || count == 0 {
                self.state.tablet_hardware_present = false;
                return;
            }
            let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let read = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, entry_sz);
            if read == u32::MAX {
                self.state.tablet_hardware_present = false;
                return;
            }
            let found = list[..(read as usize).min(list.len())]
                .iter()
                .any(|d| d.dwType == RIM_TYPEHID && Self::is_external_pen_device(d.hDevice));
            self.state.tablet_hardware_present = found;
        }
    }

    pub fn remove_keyboard_device(
        &mut self,
        device_handle: HANDLE,
        now: f64,
        out: &mut Vec<InputEvent>,
    ) {
        self.state
            .remove_keyboard_device(device_handle.0 as usize, now, out);
    }

    /// Runs once per render tick: drains LL-hook queue, tracks 2D cursor & raw delta velocity,
    /// and reconciles keys + mouse buttons via HKL-aware `GetAsyncKeyState`.
    pub fn poll_frame(&mut self, dt: f32, now: f64, out: &mut Vec<InputEvent>) {
        self.drain_hook_events(now, out);

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let cursor_px = (pt.x, pt.y);
        let cursor_norm = normalized_cursor_on_active_monitor(cursor_px);
        self.state.poll_mouse_frame(dt, cursor_px, cursor_norm, now);

        // Layer 3: HKL-aware GetAsyncKeyState fallback + stuck-key repair (Red-Line #7 & #8).
        // Throttled to 20 Hz (50 ms) — Raw Input & LL-Hook deliver instant sub-ms edges;
        // caching the HKL -> VK table eliminates 50+ MapVirtualKeyExW syscalls every tick!
        if now - self.last_async_poll_time >= 0.050 {
            self.last_async_poll_time = now;
            let layout = foreground_keyboard_layout();
            let raw_hkl = layout.0 as isize;
            if self.cached_async_vks.len() != PhysicalKey::ALL.len() || self.cached_hkl != raw_hkl {
                self.cached_async_vks.clear();
                self.cached_async_vks.extend(
                    PhysicalKey::ALL
                        .iter()
                        .map(|&key| resolve_async_vk_for_hkl(key, layout)),
                );
                self.cached_hkl = raw_hkl;
            }
            for (&key, &vk) in PhysicalKey::ALL.iter().zip(self.cached_async_vks.iter()) {
                let down = unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
                self.state.poll_async_key(key, down, now, out);
            }

            let swapped = Self::is_mouse_buttons_swapped();
            let primary_vk = if swapped {
                VK_RBUTTON.0 as i32
            } else {
                VK_LBUTTON.0 as i32
            };
            let secondary_vk = if swapped {
                VK_LBUTTON.0 as i32
            } else {
                VK_RBUTTON.0 as i32
            };
            unsafe {
                let p_down = (GetAsyncKeyState(primary_vk) as u16 & 0x8000) != 0;
                let s_down = (GetAsyncKeyState(secondary_vk) as u16 & 0x8000) != 0;
                let m_down = ((GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16 & 0x8000) != 0)
                    || ((GetAsyncKeyState(VK_XBUTTON1.0 as i32) as u16 & 0x8000) != 0)
                    || ((GetAsyncKeyState(VK_XBUTTON2.0 as i32) as u16 & 0x8000) != 0);
                self.state
                    .reconcile_async_mouse_buttons(p_down, s_down, m_down, now, out);
            }
        }
    }

    /// Silent reset on Win+L, sleep/resume, or display-mode changes (Red-Line #8).
    pub fn reset_all_silent(&mut self, now: f64, out: &mut Vec<InputEvent>) {
        if let Ok(mut q) = self.hook_shared.queue.lock() {
            q.clear();
        }
        let mut pt = POINT::default();
        let cursor = unsafe {
            if GetCursorPos(&mut pt).is_ok() {
                Some((pt.x, pt.y))
            } else {
                None
            }
        };
        self.state.reset_all_silent(cursor, now, out);
    }

    pub fn recover_if_needed(&mut self, hwnd: HWND, now: f64, fullscreen: bool) {
        let (should_recover, reinstall_hook) = self.state.check_keyboard_recovery(now, fullscreen);
        if should_recover {
            self.register_raw_input(hwnd);
            self.install_keyboard_hook(hwnd, reinstall_hook);
        }
    }
}

impl Drop for WinInputEngine {
    fn drop(&mut self) {
        self.uninstall_keyboard_hook();
    }
}

/// True if the current process is running with elevated Administrator privileges.
pub fn is_current_process_elevated() -> bool {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut te = TOKEN_ELEVATION::default();
        let mut sz = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            Some((&mut te as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut sz,
        )
        .is_ok();
        let _ = CloseHandle(tok);
        ok && te.TokenIsElevated != 0
    }
}

/// True if the current foreground window belongs to an elevated or protected (anti-cheat) process
/// whose keystrokes Windows UIPI blocks from non-elevated overlays.
pub fn is_foreground_elevated_or_protected() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Err(_) => GetLastError() == ERROR_ACCESS_DENIED,
            Ok(hproc) => {
                let mut elevated = false;
                let mut tok = HANDLE::default();
                if OpenProcessToken(hproc, TOKEN_QUERY, &mut tok).is_ok() {
                    let mut te = TOKEN_ELEVATION::default();
                    let mut sz = 0u32;
                    if GetTokenInformation(
                        tok,
                        TokenElevation,
                        Some((&mut te as *mut TOKEN_ELEVATION).cast()),
                        std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                        &mut sz,
                    )
                    .is_ok()
                    {
                        elevated = te.TokenIsElevated != 0;
                    }
                    let _ = CloseHandle(tok);
                } else {
                    elevated = GetLastError() == ERROR_ACCESS_DENIED;
                }
                let _ = CloseHandle(hproc);
                elevated
            }
        }
    }
}

/// Launches an elevated copy of the current executable via UAC (`runas`).
pub fn relaunch_self_elevated() -> bool {
    unsafe {
        let mut buf = [0u16; 520];
        let len = GetModuleFileNameW(None, &mut buf) as usize;
        if len == 0 || len >= buf.len() {
            return false;
        }
        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let params: Vec<u16> = "--takeover\0".encode_utf16().collect();
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(buf.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut sei).is_ok()
    }
}
