//! Per-Monitor DPI v2 awareness, multi-monitor cursor normalization, and startup coordinate clamping.

use cat_rig::Vec2;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

/// Enables Per-Monitor DPI Awareness V2 on Windows 10/11.
pub fn enable_best_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Computes the default bottom-right desktop origin inside the primary monitor's work area.
pub fn default_window_origin(w: i32, h: i32) -> (i32, i32) {
    let mut work = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let x = work.right - w - 24;
    let y = work.bottom - h - 12;
    (x.max(work.left), y.max(work.top))
}

/// Clamps persisted startup coordinates into the nearest monitor work area (Red-Line #10).
/// If the saved rectangle is completely off the virtual desktop, resets to the default origin.
pub fn clamp_origin_to_monitor_work_area(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        let (mut cx, mut cy) =
            if x + w < vx + 40 || x > vx + vw - 40 || y + h < vy + 40 || y > vy + vh - 40 {
                default_window_origin(w, h)
            } else {
                (x, y)
            };

        let center = POINT {
            x: cx + w / 2,
            y: cy + h / 2,
        };
        let mon = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !mon.is_invalid() && GetMonitorInfoW(mon, &mut mi).as_bool() {
            let work = mi.rcWork;
            let max_x = (work.right - w).max(work.left);
            let max_y = (work.bottom - h).max(work.top);
            cx = cx.clamp(work.left, max_x);
            cy = cy.clamp(work.top, max_y);
        }
        (cx, cy)
    }
}

/// Maps a global screen cursor position into `[0, 1]^2` normalized coordinates on its active monitor.
pub fn normalized_cursor_on_active_monitor(cursor: (i32, i32)) -> Vec2 {
    unsafe {
        let pt = POINT {
            x: cursor.0,
            y: cursor.1,
        };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !mon.is_invalid() && GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            let mw = (r.right - r.left).max(1) as f32;
            let mh = (r.bottom - r.top).max(1) as f32;
            return Vec2::new(
                ((cursor.0 - r.left) as f32 / mw).clamp(0.0, 1.0),
                ((cursor.1 - r.top) as f32 / mh).clamp(0.0, 1.0),
            );
        }
    }
    Vec2::new(0.5, 0.5)
}

/// Returns the DPI scale factor (`1.0` at 96 DPI, `2.0` at 192 DPI) for `hwnd`.
pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let dpi = if hwnd.0.is_null() {
            96
        } else {
            GetDpiForWindow(hwnd)
        };
        let dpi = if dpi == 0 { 96 } else { dpi };
        (dpi as f32 / 96.0).clamp(1.0, 3.0)
    }
}
