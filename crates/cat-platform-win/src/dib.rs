//! Top-down 32bpp premultiplied BGRA DIB backing surface + `UpdateLayeredWindow` presenter.

use cat_renderer::CatRenderer;
use std::ffi::c_void;
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

pub struct LayeredSurface {
    mem_dc: HDC,
    dib_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    dib_bits: *mut u8,
    width: i32,
    height: i32,
    ulw_failures: u32,
}

impl Default for LayeredSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl LayeredSurface {
    pub fn new() -> Self {
        Self {
            mem_dc: HDC::default(),
            dib_bmp: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            dib_bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
            ulw_failures: 0,
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.mem_dc.0.is_null() && !self.old_bmp.0.is_null() {
                let _ = SelectObject(self.mem_dc, self.old_bmp);
            }
            if !self.dib_bmp.0.is_null() {
                let _ = DeleteObject(self.dib_bmp);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
        self.mem_dc = HDC::default();
        self.dib_bmp = HBITMAP::default();
        self.old_bmp = HGDIOBJ::default();
        self.dib_bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }

    pub fn ensure(&mut self, w: i32, h: i32) -> bool {
        let w = w.max(1);
        let h = h.max(1);
        if w == self.width
            && h == self.height
            && !self.mem_dc.0.is_null()
            && !self.dib_bits.is_null()
        {
            return true;
        }
        self.destroy();

        unsafe {
            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            if mem_dc.0.is_null() {
                return false;
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down 32bpp DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(dib_bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem_dc);
                return false;
            };
            if dib_bmp.0.is_null() || bits.is_null() {
                if !dib_bmp.0.is_null() {
                    let _ = DeleteObject(dib_bmp);
                }
                let _ = DeleteDC(mem_dc);
                return false;
            }

            let old_bmp = SelectObject(mem_dc, dib_bmp);
            self.mem_dc = mem_dc;
            self.dib_bmp = dib_bmp;
            self.old_bmp = old_bmp;
            self.dib_bits = bits.cast::<u8>();
            self.width = w;
            self.height = h;
            true
        }
    }

    /// Uploads `pixmap` (premultiplied RGBA) into the 32bpp BGRA DIB and presents via `UpdateLayeredWindow`.
    pub fn present_layered(
        &mut self,
        hwnd: HWND,
        origin_x: i32,
        origin_y: i32,
        pixmap: &Pixmap,
    ) -> bool {
        let w = pixmap.width() as i32;
        let h = pixmap.height() as i32;
        if !self.ensure(w, h) {
            return false;
        }

        let byte_len = (self.width as usize) * (self.height as usize) * 4;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.dib_bits, byte_len) };
        CatRenderer::write_bgra_premultiplied(pixmap, dst);

        let pt_dst = POINT {
            x: origin_x,
            y: origin_y,
        };
        let sz_wnd = SIZE { cx: w, cy: h };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };

        let ok = unsafe {
            let screen_dc = GetDC(HWND::default());
            let res = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&sz_wnd),
                self.mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(HWND::default(), screen_dc);
            res.is_ok()
        };

        if ok {
            self.ulw_failures = 0;
        } else {
            self.ulw_failures += 1;
            if self.ulw_failures > 30 {
                // Surface lost (e.g., Win+L / display reconnect): rebuild DIB next frame.
                self.ulw_failures = 0;
                self.destroy();
            }
        }
        ok
    }

    /// Copies `pixmap` (premultiplied RGBA) into the 32bpp BGRA DIB for non-layered OBS Green Screen
    /// windows painted via `WM_PAINT` and `WM_PRINTCLIENT` (Red-Line #6).
    pub fn update_opaque_dib(&mut self, pixmap: &Pixmap) -> bool {
        let w = pixmap.width() as i32;
        let h = pixmap.height() as i32;
        if !self.ensure(w, h) {
            return false;
        }
        let byte_len = (self.width as usize) * (self.height as usize) * 4;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.dib_bits, byte_len) };
        CatRenderer::write_bgra_premultiplied(pixmap, dst);
        true
    }

    /// Blits the cached DIB into `dst_dc` (used in `WM_PAINT` and `WM_PRINTCLIENT`).
    pub fn blit_to(&self, dst_dc: HDC) {
        if self.mem_dc.0.is_null() || self.dib_bits.is_null() || self.width <= 0 || self.height <= 0
        {
            return;
        }
        unsafe {
            let _ = BitBlt(
                dst_dc,
                0,
                0,
                self.width,
                self.height,
                self.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }

    pub fn reset_failures(&mut self) {
        self.ulw_failures = 0;
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        self.destroy();
    }
}
