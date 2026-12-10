//! On-demand Win32 Settings & Recolor Studio window hosted on the main UI thread.
//!
//! Renders `egui` via [`CpuRasterizer`] into a top-down 32bpp BGRA `CreateDIBSection` and blits
//! with `BitBlt` — zero OpenGL/Direct3D DLLs loaded, and 100% of resources are freed the instant
//! the window closes.

use crate::rasterizer::CpuRasterizer;
use crate::studio_ui::{PreviewDemoState, StudioActions, StudioState};
use cat_character::{CatCharacterSpec, DeskTheme};
use cat_platform_win::AppConfig;
use cat_platform_win::tray::create_maru_tray_icon;
use cat_renderer::CatRenderer;
use cat_rig::{DeskHandedness, GamepadMode};
use egui::{
    Color32, ColorImage, Event, FontData, FontDefinitions, FontFamily, Frame, Key, Modifiers,
    MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, TextureHandle, TextureOptions, ViewportId,
    vec2,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;
use std::time::Instant;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, GetDC, GetMonitorInfoW, HBITMAP, HDC,
    HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
    ReleaseDC, SRCCOPY, ScreenToClient, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_BACK,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, GetClientRect, GetCursorPos,
    HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IsWindow, LoadCursorW, RegisterClassExW, SW_RESTORE,
    SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, WINDOW_EX_STYLE, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SETICON,
    WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SIZEBOX, WS_SYSMENU,
};
use windows::core::PCWSTR;

const WM_MOUSELEAVE: u32 = 0x02A3;

const STUDIO_CLASS_NAME: &str = "MaruSettingsStudioClass";
const DEFAULT_LOGICAL_W: f32 = 860.0;
const DEFAULT_LOGICAL_H: f32 = 670.0;
const PREVIEW_W: u32 = 240;
const PREVIEW_H: u32 = 214;

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn load_ui_font_bytes() -> Option<Vec<u8>> {
    for path in [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\verdana.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

fn load_keycap_font_bytes() -> Option<Vec<u8>> {
    for path in [
        r"C:\Windows\Fonts\verdanab.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

#[derive(Default)]
struct PendingWinEvents {
    events: Vec<Event>,
    focused: bool,
    mouse_tracked: bool,
    resized: bool,
    dpi_changed: bool,
    close_requested: bool,
    needs_paint: bool,
    client_w: i32,
    client_h: i32,
    dpi: u32,
}

struct DibBackbuffer {
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: usize,
    height: usize,
}

impl DibBackbuffer {
    fn new() -> Self {
        Self {
            mem_dc: HDC::default(),
            bitmap: HBITMAP::default(),
            old_obj: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    fn ensure_size(&mut self, w: usize, h: usize) -> bool {
        if w == 0 || h == 0 {
            return false;
        }
        if self.width == w && self.height == h && !self.bits.is_null() {
            return true;
        }
        self.destroy();
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return false;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut ptr, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return false;
            };
            let _ = ReleaseDC(HWND::default(), screen_dc);
            if ptr.is_null() {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(mem_dc);
                return false;
            }
            let old_obj = SelectObject(mem_dc, bmp);
            self.mem_dc = mem_dc;
            self.bitmap = bmp;
            self.old_obj = old_obj;
            self.bits = ptr.cast::<u8>();
            self.width = w;
            self.height = h;
            true
        }
    }

    fn pixels_mut(&mut self) -> Option<&mut [u8]> {
        if self.bits.is_null() || self.width == 0 || self.height == 0 {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts_mut(self.bits, self.width * self.height * 4) })
    }

    fn blit_to(&self, dst_dc: HDC) {
        if self.bits.is_null() || self.mem_dc.is_invalid() {
            return;
        }
        unsafe {
            let _ = BitBlt(
                dst_dc,
                0,
                0,
                self.width as i32,
                self.height as i32,
                self.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }

    fn destroy(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_obj.is_invalid() {
                    let _ = SelectObject(self.mem_dc, self.old_obj);
                    self.old_obj = HGDIOBJ::default();
                }
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(self.bitmap);
                    self.bitmap = HBITMAP::default();
                }
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC::default();
            }
        }
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for DibBackbuffer {
    fn drop(&mut self) {
        self.destroy();
    }
}

struct WindowBridge {
    pending: PendingWinEvents,
    backbuffer: DibBackbuffer,
}

thread_local! {
    static STUDIO_BRIDGE: RefCell<*mut WindowBridge> = const { RefCell::new(std::ptr::null_mut()) };
}

fn with_bridge<R>(f: impl FnOnce(&mut WindowBridge) -> R) -> Option<R> {
    STUDIO_BRIDGE.with(|cell| {
        let ptr = *cell.borrow();
        if ptr.is_null() {
            None
        } else {
            Some(f(unsafe { &mut *ptr }))
        }
    })
}

fn current_modifiers() -> Modifiers {
    unsafe {
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: false,
            command: ctrl,
        }
    }
}

fn map_vk_to_egui_key(vk: u16) -> Option<Key> {
    match vk {
        x if x == VK_BACK.0 => Some(Key::Backspace),
        x if x == VK_DELETE.0 => Some(Key::Delete),
        x if x == VK_RETURN.0 => Some(Key::Enter),
        x if x == VK_ESCAPE.0 => Some(Key::Escape),
        x if x == VK_TAB.0 => Some(Key::Tab),
        x if x == VK_SPACE.0 => Some(Key::Space),
        x if x == VK_LEFT.0 => Some(Key::ArrowLeft),
        x if x == VK_RIGHT.0 => Some(Key::ArrowRight),
        x if x == VK_UP.0 => Some(Key::ArrowUp),
        x if x == VK_DOWN.0 => Some(Key::ArrowDown),
        x if x == VK_HOME.0 => Some(Key::Home),
        x if x == VK_END.0 => Some(Key::End),
        0x41..=0x5A => {
            const LETTERS: [Key; 26] = [
                Key::A,
                Key::B,
                Key::C,
                Key::D,
                Key::E,
                Key::F,
                Key::G,
                Key::H,
                Key::I,
                Key::J,
                Key::K,
                Key::L,
                Key::M,
                Key::N,
                Key::O,
                Key::P,
                Key::Q,
                Key::R,
                Key::S,
                Key::T,
                Key::U,
                Key::V,
                Key::W,
                Key::X,
                Key::Y,
                Key::Z,
            ];
            Some(LETTERS[(vk - 0x41) as usize])
        }
        0x30..=0x39 => {
            const DIGITS: [Key; 10] = [
                Key::Num0,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ];
            Some(DIGITS[(vk - 0x30) as usize])
        }
        _ => None,
    }
}

fn mouse_pos_points(l_param: LPARAM, dpi: u32) -> Pos2 {
    let px = (l_param.0 as i32 & 0xFFFF) as i16 as f32;
    let py = ((l_param.0 as i32 >> 16) & 0xFFFF) as i16 as f32;
    let ppp = (dpi.max(96) as f32) / 96.0;
    Pos2::new(px / ppp, py / ppp)
}

unsafe extern "system" fn studio_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let handled = with_bridge(|bridge| -> Option<LRESULT> {
        let dpi = bridge.pending.dpi.max(96);
        match msg {
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                unsafe {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    bridge.backbuffer.blit_to(hdc);
                    let _ = EndPaint(hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_SIZE => {
                let w = (l_param.0 as u32 & 0xFFFF) as i32;
                let h = ((l_param.0 as u32 >> 16) & 0xFFFF) as i32;
                if w > 0 && h > 0 {
                    bridge.pending.client_w = w;
                    bridge.pending.client_h = h;
                    bridge.pending.resized = true;
                    bridge.pending.needs_paint = true;
                }
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                let new_dpi = (w_param.0 as u32 & 0xFFFF).max(96);
                bridge.pending.dpi = new_dpi;
                bridge.pending.dpi_changed = true;
                bridge.pending.needs_paint = true;
                if l_param.0 != 0 {
                    let suggested = unsafe { *(l_param.0 as *const RECT) };
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND::default(),
                            suggested.left,
                            suggested.top,
                            suggested.right - suggested.left,
                            suggested.bottom - suggested.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                if !bridge.pending.mouse_tracked {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    bridge.pending.mouse_tracked = true;
                }
                let pos = mouse_pos_points(l_param, dpi);
                bridge.pending.events.push(Event::PointerMoved(pos));
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_MOUSELEAVE => {
                bridge.pending.mouse_tracked = false;
                bridge.pending.events.push(Event::PointerGone);
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let pressed = msg == WM_LBUTTONDOWN;
                unsafe {
                    if pressed {
                        SetCapture(hwnd);
                    } else {
                        let _ = ReleaseCapture();
                    }
                }
                bridge.pending.events.push(Event::PointerButton {
                    pos: mouse_pos_points(l_param, dpi),
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: current_modifiers(),
                });
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN | WM_RBUTTONUP => {
                bridge.pending.events.push(Event::PointerButton {
                    pos: mouse_pos_points(l_param, dpi),
                    button: PointerButton::Secondary,
                    pressed: msg == WM_RBUTTONDOWN,
                    modifiers: current_modifiers(),
                });
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_MBUTTONDOWN | WM_MBUTTONUP => {
                bridge.pending.events.push(Event::PointerButton {
                    pos: mouse_pos_points(l_param, dpi),
                    button: PointerButton::Middle,
                    pressed: msg == WM_MBUTTONDOWN,
                    modifiers: current_modifiers(),
                });
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                // WM_MOUSEWHEEL delivers screen coordinates in lParam — sync pointer position first
                // so egui ScrollArea always receives wheel events immediately under the cursor!
                let mut pt = POINT {
                    x: (l_param.0 as i32 & 0xFFFF) as i16 as i32,
                    y: ((l_param.0 as i32 >> 16) & 0xFFFF) as i16 as i32,
                };
                unsafe {
                    if ScreenToClient(hwnd, &mut pt).as_bool() {
                        let ppp = (dpi.max(96) as f32) / 96.0;
                        bridge.pending.events.push(Event::PointerMoved(Pos2::new(
                            pt.x as f32 / ppp,
                            pt.y as f32 / ppp,
                        )));
                    }
                }
                let delta = ((w_param.0 >> 16) as u16) as i16 as f32 / 120.0;
                bridge.pending.events.push(Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, delta * 48.0),
                    modifiers: current_modifiers(),
                });
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_KEYDOWN | WM_KEYUP => {
                let vk = w_param.0 as u16;
                let pressed = msg == WM_KEYDOWN;
                let mods = current_modifiers();
                if let Some(key) = map_vk_to_egui_key(vk) {
                    bridge.pending.events.push(Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed,
                        repeat: false,
                        modifiers: mods,
                    });
                }
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_CHAR => {
                let ch = w_param.0 as u32;
                if ch >= 0x20
                    && ch != 0x7F
                    && let Some(c) = char::from_u32(ch)
                {
                    bridge.pending.events.push(Event::Text(c.to_string()));
                    bridge.pending.needs_paint = true;
                }
                Some(LRESULT(0))
            }
            WM_SETFOCUS => {
                bridge.pending.focused = true;
                bridge.pending.events.push(Event::WindowFocused(true));
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_KILLFOCUS => {
                bridge.pending.focused = false;
                bridge.pending.events.push(Event::WindowFocused(false));
                bridge.pending.needs_paint = true;
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                bridge.pending.close_requested = true;
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                bridge.pending.close_requested = true;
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

#[derive(PartialEq)]
struct PreviewSignature {
    theme: DeskTheme,
    handedness: DeskHandedness,
    level_keyboard: bool,
    marquee_enabled: bool,
    white_sticker_outline: bool,
    flip_horizontal: bool,
    cozy_tuck_paw: bool,
    gamepad_mode: GamepadMode,
    demo: PreviewDemoState,
}

/// Live on-demand Settings & Recolor Studio window.
///
/// Drop this value to destroy the Win32 `HWND`, font data, preview `Pixmap`, and `egui::Context`,
/// returning process RAM back to idle baseline.
pub struct SettingsWindow {
    hwnd: HWND,
    icon: HICON,
    bridge: Box<WindowBridge>,
    ctx: egui::Context,
    rasterizer: CpuRasterizer,
    studio: StudioState,
    preview_renderer: CatRenderer,
    preview_pixmap: Option<Pixmap>,
    preview_texture: Option<TextureHandle>,
    last_preview_sig: Option<PreviewSignature>,
    started_at: Instant,
    next_repaint_at: Option<Instant>,
    dirty_save_at: Option<Instant>,
    closed: bool,
}

impl SettingsWindow {
    /// Opens a fresh Settings & Recolor Studio window centered on screen.
    pub fn open() -> Option<Self> {
        let class_w = wide_null(STUDIO_CLASS_NAME);
        let title_w = wide_null("Maru Studio — Recolor & Settings");
        let h_inst = unsafe { GetModuleHandleW(None).unwrap_or_default() };

        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(studio_wnd_proc),
                hInstance: h_inst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }

        let style = WS_OVERLAPPED
            | WS_CAPTION
            | WS_SYSMENU
            | WS_MINIMIZEBOX
            | WS_MAXIMIZEBOX
            | WS_SIZEBOX
            | WS_CLIPCHILDREN;

        // Place initial hidden window on the cursor's monitor so GetDpiForWindow returns the exact DPI!
        let mut cur_pt = POINT::default();
        let mut work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        unsafe {
            let _ = GetCursorPos(&mut cur_pt);
            let mon = MonitorFromPoint(cur_pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                work = mi.rcWork;
            }
        }

        let mut bridge = Box::new(WindowBridge {
            pending: PendingWinEvents {
                focused: true,
                needs_paint: true,
                client_w: DEFAULT_LOGICAL_W as i32,
                client_h: DEFAULT_LOGICAL_H as i32,
                dpi: 96,
                ..Default::default()
            },
            backbuffer: DibBackbuffer::new(),
        });
        let bridge_raw: *mut WindowBridge = &mut *bridge;
        STUDIO_BRIDGE.with(|cell| *cell.borrow_mut() = bridge_raw);

        let hwnd = unsafe {
            let Ok(h) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                style,
                work.left + 80,
                work.top + 60,
                DEFAULT_LOGICAL_W as i32,
                DEFAULT_LOGICAL_H as i32,
                HWND::default(),
                None,
                h_inst,
                None,
            ) else {
                STUDIO_BRIDGE.with(|cell| *cell.borrow_mut() = std::ptr::null_mut());
                return None;
            };
            h
        };

        let icon = create_maru_tray_icon();
        unsafe {
            if !icon.0.is_null() {
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_SMALL as usize),
                    LPARAM(icon.0 as isize),
                );
                let _ = SendMessageW(
                    hwnd,
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(icon.0 as isize),
                );
            }
            // Request Windows 10/11 dark title bar (silently ignored on older builds).
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            );

            // Resize to exact DPI-scaled 860x670 logical points (clamped to 92% of monitor work area)
            // and center on the active monitor before showing!
            let dpi = GetDpiForWindow(hwnd).max(96);
            bridge.pending.dpi = dpi;
            let scale = dpi as f32 / 96.0;
            let mut wr = RECT {
                left: 0,
                top: 0,
                right: (DEFAULT_LOGICAL_W * scale).round() as i32,
                bottom: (DEFAULT_LOGICAL_H * scale).round() as i32,
            };
            let _ = AdjustWindowRectExForDpi(&mut wr, style, false, WINDOW_EX_STYLE(0), dpi);
            let max_w = ((work.right - work.left) as f32 * 0.92).round() as i32;
            let max_h = ((work.bottom - work.top) as f32 * 0.92).round() as i32;
            let win_w = (wr.right - wr.left).min(max_w.max(480));
            let win_h = (wr.bottom - wr.top).min(max_h.max(380));
            let win_x = work.left + ((work.right - work.left) - win_w).max(0) / 2;
            let win_y = work.top + ((work.bottom - work.top) - win_h).max(0) / 2;
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                win_x,
                win_y,
                win_w,
                win_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );

            let mut cr = RECT::default();
            if GetClientRect(hwnd, &mut cr).is_ok() {
                bridge.pending.client_w = (cr.right - cr.left).max(1);
                bridge.pending.client_h = (cr.bottom - cr.top).max(1);
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }

        let ctx = egui::Context::default();
        if let Some(font_bytes) = load_ui_font_bytes() {
            let mut fonts = FontDefinitions::empty();
            fonts.font_data.insert(
                "system_ui".to_owned(),
                Arc::new(FontData::from_owned(font_bytes)),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("system_ui".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("system_ui".to_owned());
            ctx.set_fonts(fonts);
        }
        StudioState::apply_theme_visuals(&ctx);

        let keycap_font = load_keycap_font_bytes();
        let preview_renderer = CatRenderer::new(keycap_font.as_deref());

        Some(Self {
            hwnd,
            icon,
            bridge,
            ctx,
            rasterizer: CpuRasterizer::new(),
            studio: StudioState::default(),
            preview_renderer,
            preview_pixmap: Pixmap::new(PREVIEW_W, PREVIEW_H),
            preview_texture: None,
            last_preview_sig: None,
            started_at: Instant::now(),
            next_repaint_at: Some(Instant::now()),
            dirty_save_at: None,
            closed: false,
        })
    }

    /// Brings an already-open Settings window to the foreground.
    pub fn focus(&self) {
        unsafe {
            if IsWindow(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Runs one on-demand UI tick (only rasterizes when input, timer, or preview changed).
    pub fn tick(
        &mut self,
        cfg: &mut AppConfig,
        spec: &CatCharacterSpec,
        stats: (u64, u64),
    ) -> StudioActions {
        let mut actions = StudioActions::default();
        if self.closed {
            return actions;
        }
        if self.bridge.pending.close_requested {
            if self.dirty_save_at.take().is_some() {
                cfg.save();
            }
            self.closed = true;
            return actions;
        }

        // Flush debounced config.toml write 250 ms after color/slider drag settles.
        if let Some(save_at) = self.dirty_save_at
            && Instant::now() >= save_at
        {
            self.dirty_save_at = None;
            cfg.save();
        }

        let now_inst = Instant::now();
        let timer_due = self.next_repaint_at.is_some_and(|t| now_inst >= t);
        let has_events = !self.bridge.pending.events.is_empty()
            || self.bridge.pending.needs_paint
            || self.bridge.pending.resized
            || self.bridge.pending.dpi_changed;
        if !has_events && !timer_due {
            return actions;
        }

        self.refresh_preview_if_needed(cfg, spec);

        let w_px = self.bridge.pending.client_w.max(1) as usize;
        let h_px = self.bridge.pending.client_h.max(1) as usize;
        let ppp = (self.bridge.pending.dpi.max(96) as f32) / 96.0;

        let mut raw_input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(w_px as f32 / ppp, h_px as f32 / ppp),
            )),
            time: Some(self.started_at.elapsed().as_secs_f64()),
            focused: self.bridge.pending.focused,
            modifiers: current_modifiers(),
            events: std::mem::take(&mut self.bridge.pending.events),
            ..Default::default()
        };
        if let Some(vp) = raw_input.viewports.get_mut(&ViewportId::ROOT) {
            vp.native_pixels_per_point = Some(ppp);
        }
        self.bridge.pending.needs_paint = false;
        self.bridge.pending.resized = false;
        self.bridge.pending.dpi_changed = false;

        let preview_info = self
            .preview_texture
            .as_ref()
            .map(|h| (h.id(), [PREVIEW_W as f32, PREVIEW_H as f32]));

        let full_output = self.ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    actions = self.studio.show(ui, cfg, stats, preview_info);
                });
        });

        // Refresh preview immediately if the user edited a swatch, preset, or toggle this frame!
        if actions.config_changed {
            self.refresh_preview_if_needed(cfg, spec);
            self.dirty_save_at = Some(now_inst + std::time::Duration::from_millis(250));
        }

        self.rasterizer
            .apply_textures_set(&full_output.textures_delta);
        let primitives = self
            .ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        if self.bridge.backbuffer.ensure_size(w_px, h_px)
            && let Some(pixels) = self.bridge.backbuffer.pixels_mut()
        {
            self.rasterizer.paint_bgra(
                pixels,
                w_px,
                h_px,
                full_output.pixels_per_point,
                Color32::from_rgb(0x18, 0x17, 0x1B),
                &primitives,
            );
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
        self.rasterizer
            .apply_textures_free(&full_output.textures_delta);

        let repaint_delay = full_output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay);
        self.next_repaint_at = repaint_delay.and_then(|d| {
            if d.is_zero() {
                Some(now_inst)
            } else if d < std::time::Duration::from_secs(60) {
                Some(now_inst + d)
            } else {
                None
            }
        });
        if actions.config_changed {
            // Paint one follow-up frame so the updated live Maru preview appears instantly.
            self.next_repaint_at = Some(now_inst);
        }

        actions
    }

    fn refresh_preview_if_needed(&mut self, cfg: &AppConfig, spec: &CatCharacterSpec) {
        let sig = PreviewSignature {
            theme: cfg.theme.clone(),
            handedness: cfg.handedness,
            level_keyboard: cfg.level_keyboard,
            marquee_enabled: cfg.marquee_enabled,
            white_sticker_outline: cfg.white_sticker_outline,
            flip_horizontal: cfg.flip_horizontal,
            cozy_tuck_paw: cfg.cozy_tuck_paw,
            gamepad_mode: cfg.gamepad_mode,
            demo: self.studio.preview,
        };
        if self.last_preview_sig.as_ref() == Some(&sig) && self.preview_texture.is_some() {
            return;
        }
        let pose = self.studio.build_preview_pose(cfg);
        if let Some(pm) = self.preview_pixmap.as_mut() {
            self.preview_renderer
                .render(&pose, spec, &cfg.theme, None, pm);
            // tiny-skia Pixmap stores premultiplied RGBA8, matching egui Color32 directly!
            let raw = pm.data();
            let (chunks, _) = raw.as_chunks::<4>();
            let pixels: Vec<Color32> = chunks
                .iter()
                .map(|c| Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]))
                .collect();
            let img = ColorImage {
                size: [PREVIEW_W as usize, PREVIEW_H as usize],
                pixels,
            };
            match self.preview_texture.as_mut() {
                Some(handle) => handle.set(img, TextureOptions::LINEAR),
                None => {
                    self.preview_texture = Some(self.ctx.load_texture(
                        "maru_studio_preview",
                        img,
                        TextureOptions::LINEAR,
                    ));
                }
            }
            self.last_preview_sig = Some(sig);
        }
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        STUDIO_BRIDGE.with(|cell| *cell.borrow_mut() = std::ptr::null_mut());
        unsafe {
            if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
                self.icon = HICON::default();
            }
        }
    }
}
