//! Win32 transparent layered overlay host:
//! - Single-instance Named Mutex with wake-existing unlock
//! - `WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`
//! - Geometric click-through + all 4 unlock paths (`Alt` + 50 ms menu defer, `Ctrl+Alt+Shift+P`,
//!   Tray icon, re-launch exe)
//! - In-place window drag (Red-Line #2), `WM_DPICHANGED` drag guard (Red-Line #5),
//!   silent recovery on Win+L/sleep/display-change (Red-Line #8)
//! - Anti-starvation event loop capping `PeekMessageW` at 10 ms (Red-Line #4)

use crate::autostart;
use crate::config::{AppConfig, ObsCaptureMode};
use crate::dib::LayeredSurface;
use crate::dpi::{
    clamp_origin_to_monitor_work_area, default_window_origin, enable_best_dpi_awareness,
};
use crate::gamepad::WinGamepadEngine;
use crate::input::{
    WM_HOOK_KEY_EVENT, WinInputEngine, is_current_process_elevated,
    is_foreground_elevated_or_protected, now_seconds, relaunch_self_elevated,
};
use crate::music::MusicWatcher;
use crate::password::PasswordFocusWatcher;
use crate::tray::{MenuCommand, TrayHost, WM_TRAYICON, show_context_menu};
use cat_audio::{PurrMode, SwitchProfile};
use cat_character::{CatCharacterSpec, DeskTheme};
use cat_input_state::{InputEvent, InputState};
use cat_physics::{RenderedPoseKey, WindowBounds};
use cat_renderer::{CatHitZone, CatPose, CatRenderer};
use cat_rig::{CANVAS_HEIGHT, CANVAS_WIDTH, DeskHandedness, GamepadMode, TabletMode, Vec2};
use std::cell::RefCell;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND,
    LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetDC, GetMonitorInfoW, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT, PtInRect, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_RBUTTON};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    ReleaseCapture, SetCapture, UnregisterHotKey, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, FindWindowW, GIDC_REMOVAL, GW_HWNDPREV, GWL_EXSTYLE,
    GetClassNameW, GetClientRect, GetCursorPos, GetDesktopWindow, GetForegroundWindow,
    GetShellWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, HTCLIENT,
    HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IsIconic, IsWindow,
    IsWindowVisible, KillTimer, LWA_ALPHA, LoadCursorW, MSG, MSGFLT_ALLOW, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassExW,
    RegisterWindowMessageW, SC_KEYMENU, SM_CXDRAG, SM_CXVIRTUALSCREEN, SM_CYDRAG,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSENDCHANGING,
    SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND,
    WM_HOTKEY, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_THICKFRAME,
    WTS_CONSOLE_CONNECT, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_CONNECT, WTS_REMOTE_DISCONNECT,
    WTS_SESSION_LOCK, WTS_SESSION_LOGON, WTS_SESSION_UNLOCK,
};
use windows::core::PCWSTR;

const WM_PRINTCLIENT_MSG: u32 = 0x0318;

const OVERLAY_CLASS_NAME: &str = "MaruDesktopOverlayClass";
const TRAY_OWNER_CLASS_NAME: &str = "MaruDesktopTrayOwnerClass";
const SINGLE_INSTANCE_MUTEX: &str = "Local\\MaruDesktopCatSingleInstance";

const WM_WAKE_EXISTING: u32 = WM_APP + 2;
const WM_REQUEST_QUIT: u32 = WM_APP + 5;
const TIMER_RENDER_ID: usize = 1;
const HOTKEY_CLICKTHROUGH_ID: i32 = 101;
const FRAME_INTERVAL_60HZ: f64 = 1.0 / 60.0;
/// Red-Line #4: never let 8000 Hz Raw Input mice starve rendering.
const MAX_MESSAGE_DRAIN_SECS: f64 = 0.010;

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Synchronization signals returned by an optional on-demand Settings Studio window.
#[derive(Debug, Default, Clone, Copy)]
pub struct SettingsPollResult {
    pub config_changed: bool,
    pub scale_changed: bool,
    pub topmost_changed: bool,
    pub obs_changed: bool,
    pub reset_position: bool,
    pub is_open: bool,
}

/// Callbacks supplied by the binary crate (`cat-app-win`) connecting core physics/pose & rendering.
pub trait OverlayDelegate {
    fn character_spec(&self) -> &CatCharacterSpec;
    fn current_pose(&self) -> &CatPose;
    fn on_input_events(
        &mut self,
        events: &[InputEvent],
        input: &InputState,
        cfg: &AppConfig,
        now: f64,
    );
    fn on_drag_state(&mut self, dragging: bool, local_dx: f32, local_dy: f32);
    fn on_pet_stroke(
        &mut self,
        canvas_pt: Vec2,
        dist: f32,
        is_head: bool,
        cfg: &AppConfig,
        now: f64,
    );
    fn on_hover_point(&mut self, canvas_pt: Option<Vec2>, cfg: &AppConfig);
    fn on_config_changed(&mut self, cfg: &AppConfig);
    fn on_visibility_changed(&mut self, _visible: bool) {}
    fn on_password_focus(&mut self, _focused: bool) {}
    fn on_music_state(&mut self, _playing: bool) {}
    fn on_open_settings(&mut self, _cfg: &mut AppConfig) {}
    fn on_preview_switch(&mut self) {}
    fn poll_settings(&mut self, _cfg: &mut AppConfig, _now: f64) -> SettingsPollResult {
        SettingsPollResult::default()
    }
    fn step(
        &mut self,
        dt: f32,
        input: &InputState,
        cfg: &AppConfig,
        bounds: WindowBounds,
        cursor_px: (i32, i32),
        now: f64,
    );
    fn desired_frame_interval(
        &self,
        input: &InputState,
        visible: bool,
        dragging: bool,
        now: f64,
    ) -> f64;
    fn pose_key(&self, width: u32, height: u32, cfg: &AppConfig) -> RenderedPoseKey;
    fn stats_summary(&self) -> (u64, u64);
    fn render_frame(&mut self, cfg: &AppConfig, green_screen: bool, pixmap: &mut Pixmap);
    fn on_shutdown(&mut self);
}

struct HostState {
    delegate: Box<dyn OverlayDelegate>,
    cfg: AppConfig,
    input: WinInputEngine,
    gamepad: WinGamepadEngine,
    password_watcher: PasswordFocusWatcher,
    music_watcher: MusicWatcher,
    surface: LayeredSurface,
    pixmap: Option<Pixmap>,
    tray: TrayHost,

    h_inst: HINSTANCE,
    overlay_class_w: Vec<u16>,
    hwnd: HWND,
    menu_owner_hwnd: HWND,
    msg_taskbar_created: u32,
    session_notify_registered: bool,
    foreground_hook: HWINEVENTHOOK,
    is_recreating_hwnd: bool,
    obs_green_screen_active: bool,
    obs_offscreen_parked: bool,
    last_password_focused: bool,
    last_music_playing: bool,

    is_visible: bool,
    hidden_by_fullscreen: bool,
    is_elevated: bool,
    warned_elevated_fg: bool,
    blocked_fg_since: f64,

    // Drag & menu interaction state
    is_dragging: bool,
    drag_mouse_button: u8, // 1 = left, 2 = right (when SM_SWAPBUTTON)
    drag_start_cursor: POINT,
    drag_start_origin: POINT,
    r_button_down: bool,
    r_button_down_cursor: POINT,
    pending_menu_after_alt: bool,
    pending_menu_alt_up_time: f64,
    pending_menu_pt: POINT,
    in_context_menu: bool,

    // Petting hover tracking
    has_last_hover: bool,
    last_hover_canvas: Vec2,

    // Timing, dirty-skip & self-healing
    last_tick_time: f64,
    next_frame_time: f64,
    last_render_time: f64,
    next_housekeeping_time: f64,
    pending_topmost_time: f64,
    force_redraw: bool,
    last_rendered_key: Option<RenderedPoseKey>,

    // Scratch buffer for input events (reused every frame)
    event_buf: Vec<InputEvent>,
    quit_requested: bool,
}

thread_local! {
    static HOST_PTR: RefCell<*mut HostState> = const { RefCell::new(std::ptr::null_mut()) };
}

fn with_host<R>(f: impl FnOnce(&mut HostState) -> R) -> Option<R> {
    HOST_PTR.with(|cell| {
        let ptr = *cell.borrow();
        if ptr.is_null() {
            None
        } else {
            Some(f(unsafe { &mut *ptr }))
        }
    })
}

unsafe extern "system" fn on_foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = with_host(|host| {
        if !host.in_context_menu {
            host.pending_topmost_time = now_seconds() + 0.4;
        }
    });
}

fn is_foreground_fullscreen(self_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == self_hwnd || fg == GetDesktopWindow() || fg == GetShellWindow() {
            return false;
        }
        let mut cls = [0u16; 64];
        let len = GetClassNameW(fg, &mut cls) as usize;
        if len > 0 {
            let name = String::from_utf16_lossy(&cls[..len]);
            if matches!(
                name.as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        wr.left <= mi.rcMonitor.left + 2
            && wr.top <= mi.rcMonitor.top + 2
            && wr.right >= mi.rcMonitor.right - 2
            && wr.bottom >= mi.rcMonitor.bottom - 2
    }
}

fn has_visible_window_above(hwnd: HWND) -> bool {
    unsafe {
        let mut prev = GetWindow(hwnd, GW_HWNDPREV).unwrap_or_default();
        let mut steps = 0;
        while !prev.0.is_null() && steps < 16 {
            steps += 1;
            if IsWindowVisible(prev).as_bool() {
                let mut r = RECT::default();
                if GetWindowRect(prev, &mut r).is_ok()
                    && (r.right - r.left) > 4
                    && (r.bottom - r.top) > 4
                {
                    return true;
                }
            }
            prev = GetWindow(prev, GW_HWNDPREV).unwrap_or_default();
        }
        false
    }
}

impl HostState {
    fn canvas_size_px(&self) -> (i32, i32) {
        let w = (CANVAS_WIDTH * self.cfg.scale).round().max(64.0) as i32;
        let h = (CANVAS_HEIGHT * self.cfg.scale).round().max(64.0) as i32;
        (w, h)
    }

    fn window_rect(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        r
    }

    fn set_click_through(&self, transparent: bool) {
        if self.obs_green_screen_active {
            return;
        }
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let is_trans = (ex & (WS_EX_TRANSPARENT.0 as isize)) != 0;
            if is_trans != transparent {
                let next = if transparent {
                    ex | (WS_EX_TRANSPARENT.0 as isize)
                } else {
                    ex & !(WS_EX_TRANSPARENT.0 as isize)
                };
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            }
        }
    }

    fn assert_topmost(&self) {
        if self.hwnd.0.is_null()
            || !self.is_visible
            || self.hidden_by_fullscreen
            || self.obs_offscreen_parked
            || !self.cfg.always_on_top
        {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
            );
        }
    }

    fn sync_password_focus(&mut self) {
        let pw = self.cfg.password_privacy && self.password_watcher.is_password_focused();
        self.input.state.suppress_stats = pw;
        if pw != self.last_password_focused {
            self.last_password_focused = pw;
            self.delegate.on_password_focus(pw);
            self.force_redraw = true;
        }
    }

    fn green_screen_styles(&self) -> (WINDOW_STYLE, WINDOW_EX_STYLE) {
        let style = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 & !(WS_MAXIMIZEBOX.0 | WS_THICKFRAME.0));
        let mut ex = WS_EX_APPWINDOW;
        if self.cfg.always_on_top {
            ex |= WS_EX_TOPMOST;
        }
        (style, ex)
    }

    fn outer_size_for_client(
        &self,
        client_w: i32,
        client_h: i32,
        green_screen: bool,
    ) -> (i32, i32) {
        if !green_screen {
            return (client_w, client_h);
        }
        let (style, ex) = self.green_screen_styles();
        let dpi = if !self.hwnd.0.is_null() {
            unsafe { GetDpiForWindow(self.hwnd).max(96) }
        } else {
            96
        };
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        unsafe {
            let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex, dpi);
        }
        (
            (rc.right - rc.left).max(client_w),
            (rc.bottom - rc.top).max(client_h),
        )
    }

    fn create_cat_window(
        &self,
        x: i32,
        y: i32,
        client_w: i32,
        client_h: i32,
        mode: ObsCaptureMode,
    ) -> Option<HWND> {
        let green = mode == ObsCaptureMode::GreenScreen;
        let (style, ex_style, title, win_w, win_h) = if green {
            let (s, ex) = self.green_screen_styles();
            let (ow, oh) = self.outer_size_for_client(client_w, client_h, true);
            (s, ex, "Maru (OBS Green Screen)", ow, oh)
        } else {
            let mut ex = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            if mode == ObsCaptureMode::Off {
                ex |= WS_EX_TOOLWINDOW;
            }
            if self.cfg.always_on_top
                && !(mode == ObsCaptureMode::Transparent && self.cfg.obs_hide_desktop)
            {
                ex |= WS_EX_TOPMOST;
            }
            (WS_POPUP, ex, "Maru", client_w, client_h)
        };
        let title_w = wide_null(title);
        unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(self.overlay_class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                style,
                x,
                y,
                win_w,
                win_h,
                HWND::default(),
                None,
                self.h_inst,
                None,
            )
            .ok()
        }
    }

    /// Recreates the main HWND when entering or leaving OBS Green Screen mode (Red-Line #6:
    /// never toggle `WS_EX_LAYERED` off in-place on an existing layered HWND).
    fn recreate_cat_window(&mut self) -> bool {
        let (client_w, client_h) = self.canvas_size_px();
        let (raw_x, raw_y) = if !self.obs_offscreen_parked && !self.hwnd.0.is_null() {
            let r = self.window_rect();
            (r.left, r.top)
        } else if let (Some(px), Some(py)) = (self.cfg.pos_x, self.cfg.pos_y) {
            (px, py)
        } else {
            default_window_origin(client_w, client_h)
        };
        let (x, y) = clamp_origin_to_monitor_work_area(raw_x, raw_y, client_w, client_h);
        let mode = self.cfg.obs_capture_mode;

        let Some(new_hwnd) = self.create_cat_window(x, y, client_w, client_h, mode) else {
            return false;
        };

        let old_hwnd = self.hwnd;
        self.is_recreating_hwnd = true;
        self.hwnd = new_hwnd;
        self.obs_green_screen_active = mode == ObsCaptureMode::GreenScreen;
        self.obs_offscreen_parked = false;
        self.is_dragging = false;
        self.drag_mouse_button = 0;
        self.r_button_down = false;
        self.delegate.on_drag_state(false, 0.0, 0.0);

        unsafe {
            if !old_hwnd.0.is_null() && IsWindow(old_hwnd).as_bool() {
                let _ = KillTimer(old_hwnd, TIMER_RENDER_ID);
                if self.session_notify_registered {
                    let _ = WTSUnRegisterSessionNotification(old_hwnd);
                    self.session_notify_registered = false;
                }
                let _ = DestroyWindow(old_hwnd);
            }
        }
        self.is_recreating_hwnd = false;

        self.surface.destroy();
        self.surface.reset_failures();
        self.last_rendered_key = None;
        self.force_redraw = true;

        self.input.register_raw_input(new_hwnd);
        self.gamepad.register_raw_input(new_hwnd);
        self.input.install_keyboard_hook(new_hwnd, false);
        self.session_notify_registered =
            unsafe { WTSRegisterSessionNotification(new_hwnd, NOTIFY_FOR_THIS_SESSION).is_ok() };

        self.tick_and_render();
        unsafe {
            if self.is_visible {
                let cmd = if self.obs_green_screen_active {
                    SW_SHOW
                } else {
                    SW_SHOWNOACTIVATE
                };
                let _ = ShowWindow(new_hwnd, cmd);
            }
        }
        true
    }

    /// Synchronizes Win32 window styles, off-screen parking, or fresh HWND recreation for OBS modes.
    fn apply_obs_mode(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let mode = self.cfg.obs_capture_mode;
        let want_green = mode == ObsCaptureMode::GreenScreen;

        if want_green != self.obs_green_screen_active {
            let _ = self.recreate_cat_window();
            if !self.obs_green_screen_active
                && mode == ObsCaptureMode::Transparent
                && self.cfg.obs_hide_desktop
            {
                self.park_offscreen_for_obs();
            }
            return;
        }

        if want_green {
            self.force_redraw = true;
            return;
        }

        // Layered window (`Off` vs `Transparent`): toggle `WS_EX_TOOLWINDOW` so OBS WGC sees Maru.
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let want_tool = mode == ObsCaptureMode::Off;
            let next = if want_tool {
                ex | (WS_EX_TOOLWINDOW.0 as isize)
            } else {
                ex & !(WS_EX_TOOLWINDOW.0 as isize)
            };
            if next != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }

        if mode == ObsCaptureMode::Transparent && self.cfg.obs_hide_desktop {
            self.park_offscreen_for_obs();
        } else if self.obs_offscreen_parked {
            self.obs_offscreen_parked = false;
            self.apply_scale_and_position(false, false);
        }
        self.force_redraw = true;
    }

    fn park_offscreen_for_obs(&mut self) {
        if !self.obs_offscreen_parked && !self.hwnd.0.is_null() {
            let wr = self.window_rect();
            self.cfg.pos_x = Some(wr.left);
            self.cfg.pos_y = Some(wr.top);
            self.cfg.save();
        }
        unsafe {
            let park_x =
                GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) - 1;
            let park_y =
                GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) - 1;
            let _ = SetWindowPos(
                self.hwnd,
                HWND_BOTTOM,
                park_x,
                park_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.obs_offscreen_parked = true;
        self.force_redraw = true;
    }

    fn apply_scale_and_position(&mut self, anchor_bottom_center: bool, persist: bool) {
        let (client_w, client_h) = self.canvas_size_px();
        let (new_w, new_h) =
            self.outer_size_for_client(client_w, client_h, self.obs_green_screen_active);

        if self.obs_offscreen_parked {
            unsafe {
                let park_x =
                    GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) - 1;
                let park_y =
                    GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) - 1;
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_BOTTOM,
                    park_x,
                    park_y,
                    new_w,
                    new_h,
                    SWP_NOACTIVATE,
                );
            }
            self.force_redraw = true;
            if persist {
                self.cfg.save();
            }
            return;
        }

        let (mut x, mut y) = if anchor_bottom_center && !self.hwnd.0.is_null() {
            let r = self.window_rect();
            let old_mid_x = (r.left + r.right) / 2;
            let old_bot_y = r.bottom;
            (old_mid_x - new_w / 2, old_bot_y - new_h)
        } else if let (Some(px), Some(py)) = (self.cfg.pos_x, self.cfg.pos_y) {
            (px, py)
        } else {
            default_window_origin(new_w, new_h)
        };

        // Red-Line #10: clamp startup/applied coordinates into nearest monitor work area.
        (x, y) = clamp_origin_to_monitor_work_area(x, y, new_w, new_h);

        let after = if self.cfg.always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            let _ = SetWindowPos(self.hwnd, after, x, y, new_w, new_h, SWP_NOACTIVATE);
        }
        self.force_redraw = true;
        if persist {
            self.cfg.pos_x = Some(x);
            self.cfg.pos_y = Some(y);
            self.cfg.save();
        }
    }

    fn set_visible(&mut self, visible: bool, show_hint_balloon: bool) {
        self.is_visible = visible;
        self.hidden_by_fullscreen = false;
        self.delegate.on_visibility_changed(visible);
        unsafe {
            if IsWindow(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
        if visible {
            let now = now_seconds();
            self.last_tick_time = now;
            self.last_render_time = now;
            self.next_frame_time = now;
            self.force_redraw = true;
            self.assert_topmost();
        } else if show_hint_balloon {
            self.tray.show_balloon(
                "Maru is hidden in the system tray",
                "Click the Maru tray icon to bring Maru back to your desktop.",
            );
        }
    }

    /// Full self-repair after Win+L unlock, sleep/resume, or display-mode changes (Red-Line #8).
    fn recover_after_system_event(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let now = now_seconds();
        self.event_buf.clear();
        self.input.reset_all_silent(now, &mut self.event_buf);
        if !self.event_buf.is_empty() {
            let evs = std::mem::take(&mut self.event_buf);
            self.delegate
                .on_input_events(&evs, &self.input.state, &self.cfg, now);
            self.event_buf = evs;
        }
        self.input.register_raw_input(self.hwnd);
        self.gamepad.register_raw_input(self.hwnd);
        self.input.install_keyboard_hook(self.hwnd, true);
        self.input.state.last_mouse_move_time = now;
        self.surface.destroy();
        self.surface.reset_failures();
        self.is_dragging = false;
        self.drag_mouse_button = 0;
        self.r_button_down = false;
        self.delegate.on_drag_state(false, 0.0, 0.0);
        self.last_tick_time = now;
        self.next_frame_time = 0.0;
        self.last_render_time = now;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_RENDER_ID);
            if self.is_visible && !self.hidden_by_fullscreen {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        self.apply_scale_and_position(false, false);
        self.force_redraw = true;
        self.pending_topmost_time = now + 1.5;
    }

    fn execute_menu_command(&mut self, cmd: MenuCommand) {
        match cmd {
            MenuCommand::OpenSettings => {
                self.delegate.on_open_settings(&mut self.cfg);
                self.next_frame_time = now_seconds();
            }
            MenuCommand::ToggleVisible => {
                let next = !self.is_visible;
                self.set_visible(next, !next);
            }
            MenuCommand::ToggleClickThrough => {
                self.cfg.full_click_through = !self.cfg.full_click_through;
                self.cfg.save();
                self.notify_click_through_balloon();
            }
            MenuCommand::ToggleTopmost => {
                self.cfg.always_on_top = !self.cfg.always_on_top;
                self.cfg.save();
                self.apply_scale_and_position(false, false);
            }
            MenuCommand::ToggleAutoHideFs => {
                self.cfg.auto_hide_fullscreen = !self.cfg.auto_hide_fullscreen;
                self.cfg.save();
            }
            MenuCommand::ToggleKeyLegends => {
                self.cfg.theme.show_keycap_legends = !self.cfg.theme.show_keycap_legends;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleLeftHanded => {
                self.cfg.handedness = match self.cfg.handedness {
                    DeskHandedness::RightHanded => DeskHandedness::LeftHanded,
                    DeskHandedness::LeftHanded => DeskHandedness::RightHanded,
                };
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleLevelKeyboard => {
                self.cfg.level_keyboard = !self.cfg.level_keyboard;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleKeyPills => {
                self.cfg.show_key_pills = !self.cfg.show_key_pills;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleMousePills => {
                self.cfg.show_mouse_pills = !self.cfg.show_mouse_pills;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleMarquee => {
                self.cfg.marquee_enabled = !self.cfg.marquee_enabled;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleWhiteOutline => {
                self.cfg.white_sticker_outline = !self.cfg.white_sticker_outline;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleTuckPaw => {
                self.cfg.cozy_tuck_paw = !self.cfg.cozy_tuck_paw;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleAlwaysHunt => {
                self.cfg.always_hunt = !self.cfg.always_hunt;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleFootEasterEgg => {
                self.cfg.foot_easter_egg = !self.cfg.foot_easter_egg;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleTailEasterEgg => {
                self.cfg.tail_easter_egg = !self.cfg.tail_easter_egg;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::TogglePetInteraction => {
                self.cfg.pet_interaction = !self.cfg.pet_interaction;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleEnableAnger => {
                self.cfg.enable_anger = !self.cfg.enable_anger;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleCozyAppreciation => {
                self.cfg.cozy_appreciation = !self.cfg.cozy_appreciation;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ToggleDragAnimation => {
                self.cfg.enable_drag_animation = !self.cfg.enable_drag_animation;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::ThemeSakuraPlumGradient => {
                self.apply_theme_preset(DeskTheme::sakura_plum_gradient())
            }
            MenuCommand::ThemeCozyCreamLime => {
                self.apply_theme_preset(DeskTheme::cozy_cream_lime())
            }
            MenuCommand::ThemePastelMint => self.apply_theme_preset(DeskTheme::pastel_mint()),
            MenuCommand::ThemeMidnightNavy => self.apply_theme_preset(DeskTheme::midnight_navy()),
            MenuCommand::ThemeMidnightHacker => {
                self.apply_theme_preset(DeskTheme::midnight_hacker())
            }
            MenuCommand::ThemeRetroCream => self.apply_theme_preset(DeskTheme::retro_cream()),
            MenuCommand::Scale65 => self.set_scale(0.65),
            MenuCommand::Scale85 => self.set_scale(0.85),
            MenuCommand::Scale100 => self.set_scale(1.00),
            MenuCommand::Scale125 => self.set_scale(1.25),
            MenuCommand::Scale150 => self.set_scale(1.50),
            MenuCommand::ResetPosition => {
                self.cfg.pos_x = None;
                self.cfg.pos_y = None;
                self.apply_scale_and_position(false, true);
            }
            MenuCommand::RelaunchAdmin => {
                if relaunch_self_elevated() {
                    self.request_quit();
                }
            }
            MenuCommand::AudioSwitchOff => self.set_switch_profile(SwitchProfile::Off),
            MenuCommand::AudioSwitchLinear => self.set_switch_profile(SwitchProfile::Linear),
            MenuCommand::AudioSwitchTactile => self.set_switch_profile(SwitchProfile::Tactile),
            MenuCommand::AudioSwitchClicky => self.set_switch_profile(SwitchProfile::Clicky),
            MenuCommand::AudioSwitchMahjong => self.set_switch_profile(SwitchProfile::Mahjong),
            MenuCommand::AudioSwitchPiano => self.set_switch_profile(SwitchProfile::Piano),
            MenuCommand::AudioToggleMouseClick => {
                self.cfg.audio.mouse_click_sound = !self.cfg.audio.mouse_click_sound;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
            }
            MenuCommand::AudioToggleScrollTick => {
                self.cfg.audio.scroll_tick_sound = !self.cfg.audio.scroll_tick_sound;
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
            }
            MenuCommand::AudioPurrOff => self.set_purr_mode(PurrMode::Off),
            MenuCommand::AudioPurrPetOrSleep => self.set_purr_mode(PurrMode::PetOrSleep),
            MenuCommand::AudioPurrAmbient => self.set_purr_mode(PurrMode::Ambient),
            MenuCommand::TogglePasswordPrivacy => {
                self.cfg.password_privacy = !self.cfg.password_privacy;
                self.password_watcher.set_enabled(self.cfg.password_privacy);
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.sync_password_focus();
            }
            MenuCommand::ToggleAutoHeadphones => {
                self.cfg.auto_headphones_on_music = !self.cfg.auto_headphones_on_music;
                self.music_watcher
                    .set_enabled(self.cfg.auto_headphones_on_music);
                if !self.cfg.auto_headphones_on_music {
                    self.last_music_playing = false;
                    self.delegate.on_music_state(false);
                }
                self.cfg.save();
                self.delegate.on_config_changed(&self.cfg);
                self.force_redraw = true;
            }
            MenuCommand::TabletAuto => self.set_tablet_mode(TabletMode::Auto),
            MenuCommand::TabletOn => self.set_tablet_mode(TabletMode::AlwaysOn),
            MenuCommand::TabletOff => self.set_tablet_mode(TabletMode::Off),
            MenuCommand::GamepadAuto => self.set_gamepad_mode(GamepadMode::Auto),
            MenuCommand::GamepadXbox => self.set_gamepad_mode(GamepadMode::Xbox),
            MenuCommand::GamepadPlayStation => self.set_gamepad_mode(GamepadMode::PlayStation),
            MenuCommand::GamepadSwitchPro => self.set_gamepad_mode(GamepadMode::SwitchPro),
            MenuCommand::GamepadOff => self.set_gamepad_mode(GamepadMode::Off),
            MenuCommand::ObsOff => self.set_obs_capture_mode(ObsCaptureMode::Off),
            MenuCommand::ObsTransparent => self.set_obs_capture_mode(ObsCaptureMode::Transparent),
            MenuCommand::ObsGreenScreen => self.set_obs_capture_mode(ObsCaptureMode::GreenScreen),
            MenuCommand::ToggleObsHideDesktop => {
                self.cfg.obs_hide_desktop = !self.cfg.obs_hide_desktop;
                self.cfg.save();
                self.apply_obs_mode();
            }
            MenuCommand::ToggleStartWithWindows => {
                let next = !autostart::is_autostart_enabled();
                let _ = autostart::set_autostart_enabled(next);
            }
            MenuCommand::Quit => self.request_quit(),
        }
    }

    fn set_tablet_mode(&mut self, mode: TabletMode) {
        self.cfg.tablet_mode = mode;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
        self.force_redraw = true;
    }

    fn set_gamepad_mode(&mut self, mode: GamepadMode) {
        self.cfg.gamepad_mode = mode;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
        self.force_redraw = true;
    }

    fn set_obs_capture_mode(&mut self, mode: ObsCaptureMode) {
        self.cfg.obs_capture_mode = mode;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
        self.apply_obs_mode();
    }

    fn set_switch_profile(&mut self, profile: SwitchProfile) {
        self.cfg.audio.switch_profile = profile;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
        if profile != SwitchProfile::Off {
            self.delegate.on_preview_switch();
        }
    }

    fn set_purr_mode(&mut self, mode: PurrMode) {
        self.cfg.audio.purr_mode = mode;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
    }

    fn poll_settings_studio(&mut self) -> bool {
        let now = now_seconds();
        let sync = self.delegate.poll_settings(&mut self.cfg, now);
        if sync.obs_changed {
            self.apply_obs_mode();
        }
        if sync.reset_position {
            self.cfg.pos_x = None;
            self.cfg.pos_y = None;
            self.apply_scale_and_position(false, true);
        } else if sync.scale_changed {
            self.apply_scale_and_position(true, false);
        } else if sync.topmost_changed {
            self.apply_scale_and_position(false, false);
        }
        if sync.config_changed {
            self.password_watcher.set_enabled(self.cfg.password_privacy);
            self.music_watcher
                .set_enabled(self.cfg.auto_headphones_on_music);
            self.sync_password_focus();
            self.delegate.on_config_changed(&self.cfg);
            self.force_redraw = true;
        }
        sync.is_open
    }

    fn apply_theme_preset(&mut self, mut preset: DeskTheme) {
        preset.show_keycap_legends = self.cfg.theme.show_keycap_legends;
        self.cfg.theme = preset;
        self.cfg.save();
        self.delegate.on_config_changed(&self.cfg);
        self.force_redraw = true;
    }

    fn set_scale(&mut self, scale: f32) {
        self.cfg.scale = scale.clamp(0.45, 2.50);
        self.apply_scale_and_position(true, true);
    }

    fn notify_click_through_balloon(&self) {
        if self.cfg.full_click_through {
            self.tray.show_balloon(
                "Maru Full Click-Through Enabled",
                "Press Ctrl+Alt+Shift+P again or hold Alt and right-click Maru to unlock.",
            );
        } else {
            self.tray.show_balloon(
                "Maru Full Click-Through Disabled",
                "You can drag, pet, and right-click Maru normally again.",
            );
        }
    }

    fn open_context_menu(&mut self, pt: POINT) {
        if self.in_context_menu {
            return;
        }
        self.in_context_menu = true;
        // Enable backup WM_TIMER only while Win32 runs TrackPopupMenu's modal loop
        // so idle/sleep desktop CPU isn't woken 62 times/sec needlessly!
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_RENDER_ID, 33, None);
        }
        let (today_keys, total_pets) = self.delegate.stats_summary();
        let cmd = show_context_menu(
            self.menu_owner_hwnd,
            pt,
            &self.cfg,
            self.is_visible,
            self.is_elevated,
            today_keys,
            total_pets,
        );
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_RENDER_ID);
        }
        self.in_context_menu = false;
        if let Some(c) = cmd {
            self.execute_menu_command(c);
        }
    }

    fn request_quit(&mut self) {
        self.quit_requested = true;
        self.input.uninstall_keyboard_hook();
        unsafe {
            if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            } else {
                PostQuitMessage(0);
            }
        }
    }

    fn tick_and_render(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let now = now_seconds();
        let dt = ((now - self.last_tick_time) as f32).clamp(0.001, 0.12);
        self.last_tick_time = now;

        // 0. Password Privacy Guard (Red-Line #9): sync before processing any key edges.
        self.sync_password_focus();

        // 1. Poll 3-layer input engine, external pen tablet presence, and XInput/HID gamepads
        self.event_buf.clear();
        self.input.poll_frame(dt, now, &mut self.event_buf);
        self.input.refresh_tablet_presence(now);
        let gp = self
            .gamepad
            .poll(now, self.cfg.gamepad_mode != GamepadMode::Off);
        self.input
            .state
            .set_gamepad_state(gp.connected, gp.layout, gp.input, now);
        if !self.event_buf.is_empty() {
            let evs = std::mem::take(&mut self.event_buf);
            self.delegate
                .on_input_events(&evs, &self.input.state, &self.cfg, now);
            self.event_buf = evs;
        }

        // 2. Step physics with exact multi-monitor window bounds & global cursor
        let wr = self.window_rect();
        let (w, h) = if self.obs_green_screen_active {
            let mut cr = RECT::default();
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut cr);
            }
            ((cr.right - cr.left).max(1), (cr.bottom - cr.top).max(1))
        } else {
            ((wr.right - wr.left).max(1), (wr.bottom - wr.top).max(1))
        };
        let mut cur = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cur);
        }
        // When parked off-screen for OBS Transparent hide-on-desktop, keep eye tracking anchored
        // to Maru's persisted desktop coordinates so gaze stays natural!
        let (bounds_left, bounds_top) = if self.obs_offscreen_parked {
            match (self.cfg.pos_x, self.cfg.pos_y) {
                (Some(px), Some(py)) => (px as f32, py as f32),
                _ => {
                    let (dx, dy) = default_window_origin(w, h);
                    (dx as f32, dy as f32)
                }
            }
        } else {
            (wr.left as f32, wr.top as f32)
        };
        let bounds = WindowBounds {
            left: bounds_left,
            top: bounds_top,
            width: w as f32,
            height: h as f32,
        };
        self.delegate.step(
            dt,
            &self.input.state,
            &self.cfg,
            bounds,
            (cur.x, cur.y),
            now,
        );

        // 3. Geometric click-through + petting + tail hover avoidance
        if !self.is_dragging && !self.obs_offscreen_parked {
            let alt_held = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
            let hold_clickable = self.r_button_down || self.pending_menu_after_alt;

            if unsafe { PtInRect(&wr, cur).as_bool() } {
                let raw_cp = Vec2::new(
                    (cur.x - wr.left) as f32 / (w as f32) * CANVAS_WIDTH,
                    (cur.y - wr.top) as f32 / (h as f32) * CANVAS_HEIGHT,
                );
                let cp = CatRenderer::canvas_point_to_cat_space(
                    raw_cp,
                    self.cfg.flip_horizontal,
                    self.cfg.rotation_deg,
                );
                let zone = CatRenderer::hit_test(
                    cp,
                    self.delegate.current_pose(),
                    self.delegate.character_spec(),
                );
                self.delegate.on_hover_point(Some(cp), &self.cfg);
                if zone == CatHitZone::Head || zone == CatHitZone::Body {
                    if self.has_last_hover {
                        let d = cp.distance(self.last_hover_canvas);
                        if d > 1.2 && d < 80.0 {
                            self.delegate.on_pet_stroke(
                                cp,
                                d,
                                zone == CatHitZone::Head,
                                &self.cfg,
                                now,
                            );
                        }
                    }
                    self.last_hover_canvas = cp;
                    self.has_last_hover = true;
                } else {
                    self.has_last_hover = false;
                }

                let click_through = !hold_clickable
                    && ((self.cfg.full_click_through && !alt_held) || zone == CatHitZone::None);
                self.set_click_through(click_through);
            } else {
                self.has_last_hover = false;
                self.delegate.on_hover_point(None, &self.cfg);
                let click_through = !hold_clickable;
                self.set_click_through(click_through);
            }
        }

        // 4. Deferred right-click menu 50 ms after releasing Alt (cleanly clears SC_KEYMENU)
        if self.pending_menu_after_alt {
            let alt_held = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
            if !alt_held {
                if self.pending_menu_alt_up_time <= 0.0 {
                    self.pending_menu_alt_up_time = now;
                }
                if now - self.pending_menu_alt_up_time >= 0.05 {
                    self.pending_menu_after_alt = false;
                    self.pending_menu_alt_up_time = 0.0;
                    let pt = self.pending_menu_pt;
                    self.open_context_menu(pt);
                }
            } else {
                self.pending_menu_alt_up_time = 0.0;
            }
        }

        if !self.is_visible || self.hidden_by_fullscreen || unsafe { IsIconic(self.hwnd).as_bool() }
        {
            return;
        }

        // 5. Quantized Pose Dirty-Skip: skip rasterization & UpdateLayeredWindow when pose is unchanged!
        let cur_key = self.delegate.pose_key(w as u32, h as u32, &self.cfg);
        if !self.force_redraw && self.last_rendered_key.as_ref() == Some(&cur_key) {
            self.last_render_time = now;
            return;
        }

        // 6. Render into premultiplied tiny-skia Pixmap & upload via UpdateLayeredWindow
        let need_alloc = self
            .pixmap
            .as_ref()
            .is_none_or(|pm| pm.width() != w as u32 || pm.height() != h as u32);
        if need_alloc {
            self.pixmap = Pixmap::new(w as u32, h as u32);
        }
        if let Some(mut pm) = self.pixmap.take() {
            let green = self.obs_green_screen_active;
            self.delegate.render_frame(&self.cfg, green, &mut pm);
            let presented = if green {
                if self.surface.update_opaque_dib(&pm) {
                    unsafe {
                        let hdc = GetDC(self.hwnd);
                        if !hdc.0.is_null() {
                            self.surface.blit_to(hdc);
                            let _ = ReleaseDC(self.hwnd, hdc);
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                self.surface
                    .present_layered(self.hwnd, wr.left, wr.top, &pm)
            };
            if presented {
                self.last_rendered_key = Some(cur_key);
                self.last_render_time = now;
                self.force_redraw = false;
            } else {
                self.force_redraw = true;
            }
            self.pixmap = Some(pm);
        }
    }

    fn render_if_due(&mut self) {
        let now = now_seconds();
        if !self.force_redraw && now < self.next_frame_time {
            return;
        }
        let visible = self.is_visible && !self.hidden_by_fullscreen;
        let interval = self
            .delegate
            .desired_frame_interval(&self.input.state, visible, self.is_dragging, now)
            .max(FRAME_INTERVAL_60HZ);
        self.next_frame_time = if now - self.next_frame_time < interval {
            self.next_frame_time + interval
        } else {
            now + interval
        };
        self.tick_and_render();
    }

    fn housekeeping(&mut self) {
        let now = now_seconds();
        if now < self.next_housekeeping_time {
            return;
        }
        self.next_housekeeping_time = now + 0.5;
        if self.hwnd.0.is_null() {
            return;
        }

        // Sync Music Headphones watcher (SMTC + WASAPI peak + fallback music-players.json)
        self.password_watcher.set_enabled(self.cfg.password_privacy);
        self.music_watcher
            .set_enabled(self.cfg.auto_headphones_on_music);
        let music_playing =
            self.cfg.auto_headphones_on_music && self.music_watcher.is_music_playing();
        if music_playing != self.last_music_playing {
            self.last_music_playing = music_playing;
            self.delegate.on_music_state(music_playing);
            self.force_redraw = true;
        }

        let fullscreen_fg = is_foreground_fullscreen(self.hwnd);

        // Fullscreen auto-hide (never hide Maru mid-stream when an OBS capture mode is active!)
        if self.is_visible
            && self.cfg.auto_hide_fullscreen
            && self.cfg.obs_capture_mode == ObsCaptureMode::Off
        {
            if fullscreen_fg && !self.hidden_by_fullscreen {
                self.hidden_by_fullscreen = true;
                self.delegate.on_visibility_changed(false);
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            } else if !fullscreen_fg && self.hidden_by_fullscreen {
                self.hidden_by_fullscreen = false;
                self.delegate.on_visibility_changed(true);
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
                self.last_tick_time = now;
                self.last_render_time = now;
                self.assert_topmost();
            }
        } else if self.hidden_by_fullscreen {
            self.hidden_by_fullscreen = false;
            if self.is_visible {
                self.delegate.on_visibility_changed(true);
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
                self.last_tick_time = now;
                self.last_render_time = now;
                self.assert_topmost();
            }
        }

        let effectively_visible = self.is_visible
            && !self.hidden_by_fullscreen
            && !unsafe { IsIconic(self.hwnd).as_bool() };

        // Self-heal if layered surface stalled > 2s while visible
        if effectively_visible && self.last_render_time > 0.0 && now - self.last_render_time > 2.0 {
            self.recover_after_system_event();
            return;
        }
        if effectively_visible && !unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }

        // Keep above borderless fullscreen windows
        if effectively_visible && self.cfg.always_on_top {
            if self.pending_topmost_time > 0.0 && now >= self.pending_topmost_time {
                self.pending_topmost_time = 0.0;
                self.assert_topmost();
            } else if fullscreen_fg || has_visible_window_above(self.hwnd) {
                self.assert_topmost();
            }
        }

        // 5-second keyboard delivery recovery (Raw Input + LL-Hook)
        self.input.recover_if_needed(self.hwnd, now, fullscreen_fg);

        // UIPI admin-foreground detection warning (one-time helpful tray balloon)
        if !self.is_elevated {
            if is_foreground_elevated_or_protected() {
                if self.blocked_fg_since <= 0.0 {
                    self.blocked_fg_since = now;
                }
                if !self.warned_elevated_fg && (fullscreen_fg || now - self.blocked_fg_since >= 1.2)
                {
                    self.warned_elevated_fg = true;
                    self.tray.show_balloon(
                        "Admin window blocks global keys (UIPI)",
                        "This app runs as Administrator. Right-click Maru's tray icon -> Restart as Administrator to capture keys inside it.",
                    );
                }
            } else {
                self.blocked_fg_since = 0.0;
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let handled = with_host(|host| -> Option<LRESULT> {
        if host.msg_taskbar_created != 0
            && msg == host.msg_taskbar_created
            && hwnd == host.menu_owner_hwnd
        {
            host.tray.register(host.menu_owner_hwnd);
            return Some(LRESULT(0));
        }

        match msg {
            WM_ERASEBKGND if hwnd == host.hwnd && host.obs_green_screen_active => Some(LRESULT(1)),
            WM_PAINT if hwnd == host.hwnd && host.obs_green_screen_active => {
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    host.surface.blit_to(hdc);
                    let _ = EndPaint(hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_PRINTCLIENT_MSG if hwnd == host.hwnd && host.obs_green_screen_active => {
                host.surface.blit_to(HDC(w_param.0 as *mut _));
                Some(LRESULT(1))
            }
            WM_HOOK_KEY_EVENT => {
                host.sync_password_focus();
                let now = now_seconds();
                host.event_buf.clear();
                host.input.drain_hook_events(now, &mut host.event_buf);
                if !host.event_buf.is_empty() {
                    let evs = std::mem::take(&mut host.event_buf);
                    host.delegate
                        .on_input_events(&evs, &host.input.state, &host.cfg, now);
                    host.event_buf = evs;
                }
                host.next_frame_time = host.next_frame_time.min(now);
                Some(LRESULT(0))
            }
            WM_INPUT => {
                host.sync_password_focus();
                let now = now_seconds();
                host.event_buf.clear();
                host.input
                    .handle_raw_input(l_param, now, &mut host.gamepad, &mut host.event_buf);
                if !host.event_buf.is_empty() {
                    let evs = std::mem::take(&mut host.event_buf);
                    host.delegate
                        .on_input_events(&evs, &host.input.state, &host.cfg, now);
                    host.event_buf = evs;
                }
                host.next_frame_time = host.next_frame_time.min(now);
                None // Let DefWindowProcW clean up the raw input message
            }
            WM_INPUT_DEVICE_CHANGE => {
                let removed = w_param.0 as u32 == GIDC_REMOVAL;
                host.gamepad
                    .on_device_change(HANDLE(l_param.0 as *mut _), removed);
                if removed {
                    let now = now_seconds();
                    host.event_buf.clear();
                    host.input.remove_keyboard_device(
                        HANDLE(l_param.0 as *mut _),
                        now,
                        &mut host.event_buf,
                    );
                    if !host.event_buf.is_empty() {
                        let evs = std::mem::take(&mut host.event_buf);
                        host.delegate
                            .on_input_events(&evs, &host.input.state, &host.cfg, now);
                        host.event_buf = evs;
                    }
                    host.force_redraw = true;
                }
                Some(LRESULT(0))
            }
            WM_TIMER => {
                if w_param.0 == TIMER_RENDER_ID && hwnd == host.hwnd {
                    host.render_if_due();
                }
                Some(LRESULT(0))
            }
            WM_WTSSESSION_CHANGE if hwnd == host.hwnd => {
                match w_param.0 as u32 {
                    WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => {
                        let now = now_seconds();
                        host.event_buf.clear();
                        host.input.reset_all_silent(now, &mut host.event_buf);
                        if !host.event_buf.is_empty() {
                            let evs = std::mem::take(&mut host.event_buf);
                            host.delegate
                                .on_input_events(&evs, &host.input.state, &host.cfg, now);
                            host.event_buf = evs;
                        }
                    }
                    WTS_SESSION_UNLOCK | WTS_SESSION_LOGON | WTS_CONSOLE_CONNECT
                    | WTS_REMOTE_CONNECT => {
                        host.recover_after_system_event();
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_POWERBROADCAST if hwnd == host.hwnd => {
                let p = w_param.0 as u32;
                if p == PBT_APMRESUMEAUTOMATIC || p == PBT_APMRESUMESUSPEND {
                    host.recover_after_system_event();
                }
                Some(LRESULT(1))
            }
            WM_DISPLAYCHANGE if hwnd == host.hwnd => {
                host.recover_after_system_event();
                Some(LRESULT(0))
            }
            WM_DPICHANGED if hwnd == host.hwnd => {
                // Red-Line #5: NEVER reload persisted pos_x/pos_y mid-drag across DPI boundaries!
                host.force_redraw = true;
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                if (l_param.0 as u32 & 0xFFFF) == HTCLIENT {
                    unsafe {
                        let _ = SetCursor(LoadCursorW(None, IDC_HAND).unwrap_or_default());
                    }
                    return Some(LRESULT(1));
                }
                None
            }
            WM_LBUTTONDBLCLK if hwnd == host.hwnd => {
                // Quick double-click toggles QWERTY keycap legends for instant joy!
                host.execute_menu_command(MenuCommand::ToggleKeyLegends);
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN if hwnd == host.hwnd => {
                let alt_held = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if !host.cfg.full_click_through || alt_held {
                    let wr = host.window_rect();
                    let mut cur = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cur);
                        SetCapture(hwnd);
                    }
                    // Red-Line #2: in-place drag starting from exact grab point (never snap scruff)
                    host.is_dragging = true;
                    host.drag_mouse_button = 1;
                    host.drag_start_cursor = cur;
                    host.drag_start_origin = POINT {
                        x: wr.left,
                        y: wr.top,
                    };
                    host.delegate.on_drag_state(true, 0.0, 0.0);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE if hwnd == host.hwnd => {
                // Support dragging with secondary button when Windows SM_SWAPBUTTON is enabled.
                if host.r_button_down
                    && !host.is_dragging
                    && WinInputEngine::is_mouse_buttons_swapped()
                {
                    let mut cur = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cur);
                    }
                    let tx = unsafe { GetSystemMetrics(SM_CXDRAG).max(5) };
                    let ty = unsafe { GetSystemMetrics(SM_CYDRAG).max(5) };
                    if (cur.x - host.r_button_down_cursor.x).abs() >= tx
                        || (cur.y - host.r_button_down_cursor.y).abs() >= ty
                    {
                        let wr = host.window_rect();
                        host.r_button_down = false;
                        host.is_dragging = true;
                        host.drag_mouse_button = 2;
                        host.drag_start_cursor = host.r_button_down_cursor;
                        host.drag_start_origin = POINT {
                            x: wr.left,
                            y: wr.top,
                        };
                        host.delegate.on_drag_state(true, 0.0, 0.0);
                    }
                }

                if host.is_dragging {
                    let mask = w_param.0 as u32;
                    let active_btn_down = if host.drag_mouse_button == 2 {
                        (mask & MK_RBUTTON.0) != 0
                    } else {
                        (mask & MK_LBUTTON.0) != 0
                    };
                    if !active_btn_down {
                        host.is_dragging = false;
                        host.drag_mouse_button = 0;
                        host.delegate.on_drag_state(false, 0.0, 0.0);
                        unsafe {
                            if GetCapture() == hwnd {
                                let _ = ReleaseCapture();
                            }
                        }
                        let wr = host.window_rect();
                        host.cfg.pos_x = Some(wr.left);
                        host.cfg.pos_y = Some(wr.top);
                        host.cfg.save();
                        return Some(LRESULT(0));
                    }

                    let mut cur = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut cur);
                    }
                    let wr = host.window_rect();
                    let nx = host.drag_start_origin.x + (cur.x - host.drag_start_cursor.x);
                    let ny = host.drag_start_origin.y + (cur.y - host.drag_start_cursor.y);
                    let step_dx = (nx - wr.left) as f32;
                    let step_dy = (ny - wr.top) as f32;
                    let (s, c) = (-host.cfg.rotation_deg).to_radians().sin_cos();
                    let local_dx = step_dx * c - step_dy * s;
                    let local_dy = step_dx * s + step_dy * c;
                    host.delegate.on_drag_state(
                        true,
                        if host.cfg.flip_horizontal {
                            -local_dx
                        } else {
                            local_dx
                        },
                        local_dy,
                    );
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND::default(),
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP if hwnd == host.hwnd => {
                if host.is_dragging && host.drag_mouse_button != 2 {
                    host.is_dragging = false;
                    host.drag_mouse_button = 0;
                    host.delegate.on_drag_state(false, 0.0, 0.0);
                    unsafe {
                        if GetCapture() == hwnd {
                            let _ = ReleaseCapture();
                        }
                    }
                    let wr = host.window_rect();
                    host.cfg.pos_x = Some(wr.left);
                    host.cfg.pos_y = Some(wr.top);
                    host.cfg.save();
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL if hwnd == host.hwnd => {
                let alt_held = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if !host.cfg.full_click_through || alt_held {
                    let wheel_delta = ((w_param.0 >> 16) as u16) as i16;
                    if wheel_delta != 0 {
                        let steps = wheel_delta as f32 / 120.0;
                        let key_state = (w_param.0 & 0xFFFF) as u32;
                        let step_factor = if (key_state & MK_CONTROL.0) != 0 {
                            0.08
                        } else {
                            0.06
                        };
                        let factor = 1.0 + (steps * step_factor).clamp(-0.25, 0.25);
                        host.set_scale(host.cfg.scale * factor);
                    }
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN if hwnd == host.hwnd => {
                let alt_held = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                if !host.cfg.full_click_through || alt_held {
                    host.r_button_down = true;
                    unsafe {
                        let _ = GetCursorPos(&mut host.r_button_down_cursor);
                        SetCapture(hwnd);
                    }
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP if hwnd == host.hwnd => {
                if host.is_dragging && host.drag_mouse_button == 2 {
                    host.is_dragging = false;
                    host.drag_mouse_button = 0;
                    host.delegate.on_drag_state(false, 0.0, 0.0);
                    unsafe {
                        if GetCapture() == hwnd {
                            let _ = ReleaseCapture();
                        }
                    }
                    let wr = host.window_rect();
                    host.cfg.pos_x = Some(wr.left);
                    host.cfg.pos_y = Some(wr.top);
                    host.cfg.save();
                    return Some(LRESULT(0));
                }
                if host.r_button_down {
                    host.r_button_down = false;
                    unsafe {
                        if GetCapture() == hwnd {
                            let _ = ReleaseCapture();
                        }
                    }
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    let alt_held =
                        unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
                    if alt_held {
                        // Defer popup menu 50 ms after Alt release so SC_KEYMENU completes cleanly.
                        host.pending_menu_after_alt = true;
                        host.pending_menu_alt_up_time = 0.0;
                        host.pending_menu_pt = pt;
                    } else {
                        host.open_context_menu(pt);
                    }
                }
                Some(LRESULT(0))
            }
            WM_SYSCOMMAND => {
                if (w_param.0 as u32 & 0xFFF0) == SC_KEYMENU {
                    return Some(LRESULT(0));
                }
                None
            }
            WM_CANCELMODE | WM_CAPTURECHANGED if hwnd == host.hwnd => {
                host.r_button_down = false;
                host.drag_mouse_button = 0;
                if host.is_dragging {
                    host.is_dragging = false;
                    host.delegate.on_drag_state(false, 0.0, 0.0);
                }
                Some(LRESULT(0))
            }
            WM_TRAYICON => {
                let evt = l_param.0 as u32;
                if evt == WM_LBUTTONDBLCLK {
                    if !host.is_visible || host.hidden_by_fullscreen {
                        host.set_visible(true, false);
                    } else {
                        host.execute_menu_command(MenuCommand::OpenSettings);
                    }
                } else if evt == WM_RBUTTONUP || evt == WM_LBUTTONUP || evt == WM_CONTEXTMENU {
                    let mut pt = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut pt);
                    }
                    host.open_context_menu(pt);
                }
                Some(LRESULT(0))
            }
            WM_HOTKEY => {
                if w_param.0 as i32 == HOTKEY_CLICKTHROUGH_ID {
                    host.execute_menu_command(MenuCommand::ToggleClickThrough);
                }
                Some(LRESULT(0))
            }
            WM_WAKE_EXISTING => {
                // Unlock path #4: re-launching maru.exe unlocks click-through, shows Maru & opens menu.
                if host.cfg.full_click_through {
                    host.cfg.full_click_through = false;
                    host.cfg.save();
                }
                if !host.is_visible || host.hidden_by_fullscreen {
                    host.set_visible(true, false);
                }
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                host.open_context_menu(pt);
                Some(LRESULT(0))
            }
            WM_REQUEST_QUIT => {
                host.request_quit();
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                if hwnd == host.menu_owner_hwnd {
                    return Some(LRESULT(0));
                }
                None
            }
            WM_DESTROY if hwnd == host.hwnd => {
                if host.is_recreating_hwnd {
                    return Some(LRESULT(0));
                }
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_RENDER_ID);
                    if host.session_notify_registered {
                        let _ = WTSUnRegisterSessionNotification(hwnd);
                        host.session_notify_registered = false;
                    }
                    if !host.foreground_hook.0.is_null() {
                        let _ = UnhookWinEvent(host.foreground_hook);
                        host.foreground_hook = HWINEVENTHOOK::default();
                    }
                    host.tray.remove();
                    if !host.menu_owner_hwnd.0.is_null() {
                        let _ = UnregisterHotKey(host.menu_owner_hwnd, HOTKEY_CLICKTHROUGH_ID);
                        let _ = DestroyWindow(host.menu_owner_hwnd);
                        host.menu_owner_hwnd = HWND::default();
                    }
                    host.surface.destroy();
                    PostQuitMessage(0);
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    })
    .flatten();

    match handled {
        Some(res) => res,
        None => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
    }
}

/// Optional runtime options for automated smoke testing or forced takeover.
#[derive(Debug, Default, Clone, Copy)]
pub struct RunOptions {
    /// If set, cleanly exits the message loop after `smoke_exit_secs` seconds (for CI/smoke tests).
    pub smoke_exit_secs: Option<f64>,
    /// If true, asks an already-running instance to exit before starting (e.g. elevated takeover).
    pub takeover: bool,
    /// If true, opens the on-demand Settings & Recolor Studio immediately on startup (smoke test).
    pub open_settings_on_start: bool,
    /// If true, starts in non-layered OBS Green Screen (`#00FF00`) mode without saving to `config.toml`.
    pub obs_green_screen_on_start: bool,
}

/// Runs the native Windows transparent overlay event loop until exit.
pub fn run_overlay_app(delegate: Box<dyn OverlayDelegate>, opts: RunOptions) -> i32 {
    enable_best_dpi_awareness();

    let mutex_name = wide_null(SINGLE_INSTANCE_MUTEX);
    let tray_class_w = wide_null(TRAY_OWNER_CLASS_NAME);
    let overlay_class_w = wide_null(OVERLAY_CLASS_NAME);

    // Single-instance guard (unlock path #4)
    let h_mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
    let mutex_err = unsafe { GetLastError() };
    let already_running = (h_mutex.is_ok() && mutex_err == ERROR_ALREADY_EXISTS)
        || (h_mutex.is_err() && mutex_err == ERROR_ACCESS_DENIED);

    if already_running && opts.smoke_exit_secs.is_none() {
        let owner = unsafe { FindWindowW(PCWSTR(tray_class_w.as_ptr()), PCWSTR::null()) };
        if let Ok(owner_hwnd) = owner {
            if opts.takeover {
                let _ = unsafe { PostMessageW(owner_hwnd, WM_REQUEST_QUIT, WPARAM(0), LPARAM(0)) };
                for _ in 0..40 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    if unsafe { FindWindowW(PCWSTR(tray_class_w.as_ptr()), PCWSTR::null()) }
                        .is_err()
                    {
                        break;
                    }
                }
            } else {
                let _ = unsafe { PostMessageW(owner_hwnd, WM_WAKE_EXISTING, WPARAM(0), LPARAM(0)) };
                if let Ok(h) = h_mutex {
                    let _ = unsafe { CloseHandle(h) };
                }
                return 0;
            }
        }
    }

    let mut cfg = AppConfig::load();
    if opts.obs_green_screen_on_start {
        cfg.obs_capture_mode = ObsCaptureMode::GreenScreen;
    }
    let h_inst: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
    let taskbar_w = wide_null("TaskbarCreated");
    let msg_taskbar_created = unsafe { RegisterWindowMessageW(PCWSTR(taskbar_w.as_ptr())) };
    let pw_enabled = cfg.password_privacy;
    let music_enabled = cfg.auto_headphones_on_music;
    let init_green = cfg.obs_capture_mode == ObsCaptureMode::GreenScreen;

    let mut host = Box::new(HostState {
        delegate,
        cfg,
        input: WinInputEngine::new(),
        gamepad: WinGamepadEngine::new(),
        password_watcher: PasswordFocusWatcher::new(pw_enabled),
        music_watcher: MusicWatcher::new(music_enabled),
        surface: LayeredSurface::new(),
        pixmap: None,
        tray: TrayHost::new(),
        h_inst,
        overlay_class_w: overlay_class_w.clone(),
        hwnd: HWND::default(),
        menu_owner_hwnd: HWND::default(),
        msg_taskbar_created,
        session_notify_registered: false,
        foreground_hook: HWINEVENTHOOK::default(),
        is_recreating_hwnd: false,
        obs_green_screen_active: init_green,
        obs_offscreen_parked: false,
        last_password_focused: false,
        last_music_playing: false,
        is_visible: true,
        hidden_by_fullscreen: false,
        is_elevated: is_current_process_elevated(),
        warned_elevated_fg: false,
        blocked_fg_since: 0.0,
        is_dragging: false,
        drag_mouse_button: 0,
        drag_start_cursor: POINT::default(),
        drag_start_origin: POINT::default(),
        r_button_down: false,
        r_button_down_cursor: POINT::default(),
        pending_menu_after_alt: false,
        pending_menu_alt_up_time: 0.0,
        pending_menu_pt: POINT::default(),
        in_context_menu: false,
        has_last_hover: false,
        last_hover_canvas: Vec2::ZERO,
        last_tick_time: now_seconds(),
        next_frame_time: 0.0,
        last_render_time: now_seconds(),
        next_housekeeping_time: 0.0,
        pending_topmost_time: 0.0,
        force_redraw: true,
        last_rendered_key: None,
        event_buf: Vec::with_capacity(32),
        quit_requested: false,
    });
    host.delegate.on_config_changed(&host.cfg);

    let host_raw: *mut HostState = &mut *host;
    HOST_PTR.with(|cell| *cell.borrow_mut() = host_raw);

    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: h_inst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(overlay_class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let tray_wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: h_inst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(tray_class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&tray_wc);

        // Dedicated hidden tray/menu owner window (NO WS_EX_NOACTIVATE / WS_EX_TRANSPARENT)
        let tray_title = wide_null("MaruDesktopTray");
        if let Ok(menu_owner) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            PCWSTR(tray_class_w.as_ptr()),
            PCWSTR(tray_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            None,
            h_inst,
            None,
        ) {
            host.menu_owner_hwnd = menu_owner;
            let _ = SetLayeredWindowAttributes(
                menu_owner,
                windows::Win32::Foundation::COLORREF(0),
                0,
                LWA_ALPHA,
            );
            for m in [WM_TRAYICON, WM_WAKE_EXISTING, WM_REQUEST_QUIT] {
                let _ = ChangeWindowMessageFilterEx(menu_owner, m, MSGFLT_ALLOW, None);
            }
            if msg_taskbar_created != 0 {
                let _ = ChangeWindowMessageFilterEx(
                    menu_owner,
                    msg_taskbar_created,
                    MSGFLT_ALLOW,
                    None,
                );
            }
        }

        let (init_w, init_h) = host.canvas_size_px();
        let (raw_x, raw_y) = match (host.cfg.pos_x, host.cfg.pos_y) {
            (Some(px), Some(py)) => (px, py),
            _ => default_window_origin(init_w, init_h),
        };
        let (init_x, init_y) = clamp_origin_to_monitor_work_area(raw_x, raw_y, init_w, init_h);

        let Some(overlay_hwnd) =
            host.create_cat_window(init_x, init_y, init_w, init_h, host.cfg.obs_capture_mode)
        else {
            HOST_PTR.with(|cell| *cell.borrow_mut() = std::ptr::null_mut());
            if let Ok(h) = h_mutex {
                let _ = CloseHandle(h);
            }
            return 1;
        };
        host.hwnd = overlay_hwnd;

        // Verify initial client rect
        let mut cr = RECT::default();
        let _ = GetClientRect(overlay_hwnd, &mut cr);

        host.input.register_raw_input(overlay_hwnd);
        host.gamepad.register_raw_input(overlay_hwnd);
        host.input.install_keyboard_hook(overlay_hwnd, false);
        host.tray.register(host.menu_owner_hwnd);
        host.session_notify_registered =
            WTSRegisterSessionNotification(overlay_hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
        host.foreground_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        // Unlock path #2: global hotkey Ctrl+Alt+Shift+P
        if !host.menu_owner_hwnd.0.is_null() {
            let _ = RegisterHotKey(
                host.menu_owner_hwnd,
                HOTKEY_CLICKTHROUGH_ID,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                b'P' as u32,
            );
        }

        // First frame before showing so the window never flashes black/empty
        host.last_tick_time = now_seconds();
        host.tick_and_render();
        let show_cmd = if host.obs_green_screen_active {
            SW_SHOW
        } else {
            SW_SHOWNOACTIVATE
        };
        let _ = ShowWindow(overlay_hwnd, show_cmd);
        if !host.obs_green_screen_active
            && host.cfg.obs_capture_mode == ObsCaptureMode::Transparent
            && host.cfg.obs_hide_desktop
        {
            host.park_offscreen_for_obs();
        }
        if opts.open_settings_on_start {
            host.delegate.on_open_settings(&mut host.cfg);
        }
        host.next_frame_time = now_seconds() + FRAME_INTERVAL_60HZ;
    }

    let smoke_deadline = opts.smoke_exit_secs.map(|s| now_seconds() + s);

    // Anti-Starvation Event Loop (Red-Line #4):
    // Cap PeekMessageW draining at 10 ms per iteration so 8000 Hz gaming mice never starve rendering.
    let mut msg = MSG::default();
    let mut exit_code = 0i32;
    let mut running = true;
    let mut settings_open = opts.open_settings_on_start;

    while running {
        let now = now_seconds();
        if let Some(deadline) = smoke_deadline
            && now >= deadline
            && !host.quit_requested
        {
            host.request_quit();
        }

        let cap = if settings_open {
            FRAME_INTERVAL_60HZ
        } else {
            0.25
        };
        let wait_sec = (host.next_frame_time - now).clamp(0.0, cap);
        if wait_sec > 0.0 {
            let wait_ms = (wait_sec * 1000.0).ceil().clamp(1.0, 250.0) as u32;
            unsafe {
                let _ =
                    MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }

        let drain_until = now_seconds() + MAX_MESSAGE_DRAIN_SECS;
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    running = false;
                    exit_code = msg.wParam.0 as i32;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if now_seconds() > drain_until {
                    break;
                }
            }
        }
        if !running {
            break;
        }
        settings_open = host.poll_settings_studio();
        host.render_if_due();
        host.housekeeping();
    }

    host.password_watcher.shutdown();
    host.music_watcher.shutdown();
    host.delegate.on_shutdown();
    host.input.uninstall_keyboard_hook();
    HOST_PTR.with(|cell| *cell.borrow_mut() = std::ptr::null_mut());
    if let Ok(h) = h_mutex {
        let _ = unsafe { CloseHandle(h) };
    }
    exit_code
}
