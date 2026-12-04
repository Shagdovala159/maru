use cat_character::Rgba8;
use cat_rig::Vec2;
use fontdue::Font;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};

#[inline]
pub fn to_color(c: Rgba8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

#[inline]
pub fn solid_paint(c: Rgba8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(to_color(c));
    p.anti_alias = true;
    p
}

#[inline]
pub fn round_stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

/// Reusable scratch mask pool eliminating per-frame 460 KB heap allocations during rendering.
#[derive(Default)]
pub struct ScratchMasks {
    w: u32,
    h: u32,
    pub primary: Option<Mask>,
    pub secondary: Option<Mask>,
    pub tertiary: Option<Mask>,
}

impl ScratchMasks {
    pub fn ensure_size(&mut self, w: u32, h: u32) {
        if self.w == w && self.h == h && self.primary.is_some() {
            return;
        }
        self.w = w;
        self.h = h;
        self.primary = Mask::new(w, h);
        self.secondary = Mask::new(w, h);
        self.tertiary = Mask::new(w, h);
    }

    pub fn fill_primary(&mut self, path: &Path, transform: Transform) -> Option<&Mask> {
        let m = self.primary.as_mut()?;
        m.clear();
        m.fill_path(path, FillRule::Winding, true, transform);
        Some(m)
    }

    /// Intersects `secondary` with `primary` (writing the result into `secondary`) using only the
    /// transformed bounding rectangle of `bounds_hint` when available.
    pub fn fill_and_intersect_secondary(
        &mut self,
        path: &Path,
        transform: Transform,
        bounds_hint: Option<Rect>,
    ) -> bool {
        let (Some(primary), Some(secondary)) = (self.primary.as_ref(), self.secondary.as_mut())
        else {
            return false;
        };
        secondary.clear();
        secondary.fill_path(path, FillRule::Winding, true, transform);
        intersect_masks_clipped(secondary, primary, bounds_hint, transform);
        true
    }

    pub fn intersect_primary_with_tertiary(
        &mut self,
        path: &Path,
        transform: Transform,
        bounds_hint: Option<Rect>,
    ) {
        let (Some(primary), Some(tertiary)) = (self.primary.as_mut(), self.tertiary.as_mut())
        else {
            return;
        };
        tertiary.clear();
        tertiary.fill_path(path, FillRule::Winding, true, transform);
        intersect_masks_clipped(primary, tertiary, bounds_hint, transform);
    }
}

/// Multiplies `dst` by `other` across `dst`, restricting work to the pixel bounding box of
/// `bounds_hint` (with generous padding) when provided.
fn intersect_masks_clipped(
    dst: &mut Mask,
    other: &Mask,
    bounds_hint: Option<Rect>,
    transform: Transform,
) {
    let w = dst.width() as i32;
    let h = dst.height() as i32;
    let (x0, y0, x1, y1) = if let Some(r) = bounds_hint {
        let pts = [
            tiny_skia::Point::from_xy(r.left(), r.top()),
            tiny_skia::Point::from_xy(r.right(), r.top()),
            tiny_skia::Point::from_xy(r.right(), r.bottom()),
            tiny_skia::Point::from_xy(r.left(), r.bottom()),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for mut pt in pts {
            transform.map_point(&mut pt);
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_x = max_x.max(pt.x);
            max_y = max_y.max(pt.y);
        }
        (
            (min_x.floor() as i32 - 4).clamp(0, w),
            (min_y.floor() as i32 - 4).clamp(0, h),
            (max_x.ceil() as i32 + 4).clamp(0, w),
            (max_y.ceil() as i32 + 4).clamp(0, h),
        )
    } else {
        (0, 0, w, h)
    };

    let dst_data = dst.data_mut();
    let other_data = other.data();
    let stride = w as usize;

    // Zero rows outside active bbox in case secondary had pixels beyond hint
    if y0 > 0 {
        dst_data[..y0 as usize * stride].fill(0);
    }
    if y1 < h {
        dst_data[y1 as usize * stride..].fill(0);
    }
    for y in y0..y1 {
        let row_start = y as usize * stride;
        if x0 > 0 {
            dst_data[row_start..row_start + x0 as usize].fill(0);
        }
        if x1 < w {
            dst_data[row_start + x1 as usize..row_start + stride].fill(0);
        }
        let s = row_start + x0 as usize;
        let e = row_start + x1 as usize;
        for (d, &o) in dst_data[s..e].iter_mut().zip(&other_data[s..e]) {
            if *d != 0 {
                *d = (((*d as u16) * (o as u16) + 127) / 255) as u8;
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CubicSeg {
    pub c1: (f32, f32),
    pub c2: (f32, f32),
    pub end: (f32, f32),
}

impl CubicSeg {
    pub const fn new(ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) -> Self {
        Self {
            c1: (ax, ay),
            c2: (bx, by),
            end: (x, y),
        }
    }
}

/// Builds a closed cubic Bezier shape mapped through `map(x, y) -> Vec2`.
pub fn mapped_cubic_path<F>(origin: (f32, f32), segments: &[CubicSeg], mut map: F) -> Option<Path>
where
    F: FnMut(f32, f32) -> Vec2,
{
    let mut pb = PathBuilder::new();
    let p0 = map(origin.0, origin.1);
    pb.move_to(p0.x, p0.y);
    for seg in segments {
        let a = map(seg.c1.0, seg.c1.1);
        let b = map(seg.c2.0, seg.c2.1);
        let e = map(seg.end.0, seg.end.1);
        pb.cubic_to(a.x, a.y, b.x, b.y, e.x, e.y);
    }
    pb.close();
    pb.finish()
}

pub fn polygon_path(pts: &[Vec2]) -> Option<Path> {
    if pts.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].x, pts[0].y);
    for p in &pts[1..] {
        pb.line_to(p.x, p.y);
    }
    pb.close();
    pb.finish()
}

pub fn polyline_path(pts: &[Vec2]) -> Option<Path> {
    if pts.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].x, pts[0].y);
    for p in &pts[1..] {
        pb.line_to(p.x, p.y);
    }
    pb.finish()
}

pub fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<Path> {
    let k = 0.5522848_f32;
    let kx = rx * k;
    let ky = ry * k;
    let mut pb = PathBuilder::new();
    pb.move_to(cx, cy - ry);
    pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    pb.close();
    pb.finish()
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = r * 0.5522848;
    let x1 = x + w;
    let y1 = y + h;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Composites a single-line centered string using `fontdue` into `pixmap`, honoring `transform`
/// (including 180-degree rotation for cat-facing keyboard legends).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_centered(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text: &str,
    center: Vec2,
    logical_px: f32,
    color: Rgba8,
    rotation_rad: f32,
    transform: Transform,
) {
    let Some(font) = font else {
        return;
    };
    if text.is_empty() || color.a == 0 {
        return;
    }

    let scale = transform.sx.hypot(transform.kx).max(0.5);
    let px_size = (logical_px * scale).clamp(5.0, 96.0);

    let mut glyphs = Vec::with_capacity(text.len());
    let mut total_w = 0.0_f32;
    let mut max_ascent = 0.0_f32;
    let mut max_descent = 0.0_f32;
    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, px_size);
        let top = metrics.ymin + metrics.height as i32;
        if (top as f32) > max_ascent {
            max_ascent = top as f32;
        }
        if (-metrics.ymin as f32) > max_descent {
            max_descent = -metrics.ymin as f32;
        }
        total_w += metrics.advance_width;
        glyphs.push((metrics, bitmap));
    }

    let box_w = (total_w.ceil() as u32).saturating_add(4);
    let box_h = ((max_ascent + max_descent).ceil() as u32).saturating_add(4);
    if box_w == 0 || box_h == 0 {
        return;
    }

    let Some(mut text_pm) = Pixmap::new(box_w, box_h) else {
        return;
    };
    let baseline_y = 2.0 + max_ascent;
    let mut pen_x = 2.0_f32;
    let pm_w = text_pm.width() as i32;
    let pm_h = text_pm.height() as i32;
    let pixels = text_pm.pixels_mut();

    for (metrics, bitmap) in &glyphs {
        let gx0 = (pen_x + metrics.xmin as f32).round() as i32;
        let gy0 = (baseline_y - metrics.ymin as f32 - metrics.height as f32).round() as i32;
        for row in 0..metrics.height {
            let py = gy0 + row as i32;
            if py < 0 || py >= pm_h {
                continue;
            }
            for col in 0..metrics.width {
                let px = gx0 + col as i32;
                if px < 0 || px >= pm_w {
                    continue;
                }
                let cov = bitmap[row * metrics.width + col];
                if cov == 0 {
                    continue;
                }
                let alpha = (((cov as u16) * (color.a as u16) + 127) / 255) as u8;
                let pr = (((color.r as u16) * (alpha as u16) + 127) / 255) as u8;
                let pg = (((color.g as u16) * (alpha as u16) + 127) / 255) as u8;
                let pb = (((color.b as u16) * (alpha as u16) + 127) / 255) as u8;
                let idx = (py * pm_w + px) as usize;
                let dst = pixels[idx];
                let inv = 255u16 - alpha as u16;
                let nr = (pr as u16 + ((dst.red() as u16 * inv + 127) / 255)).min(255) as u8;
                let ng = (pg as u16 + ((dst.green() as u16 * inv + 127) / 255)).min(255) as u8;
                let nb = (pb as u16 + ((dst.blue() as u16 * inv + 127) / 255)).min(255) as u8;
                let na = (alpha as u16 + ((dst.alpha() as u16 * inv + 127) / 255)).min(255) as u8;
                if let Some(c) = tiny_skia::PremultipliedColorU8::from_rgba(nr, ng, nb, na) {
                    pixels[idx] = c;
                }
            }
        }
        pen_x += metrics.advance_width;
    }

    let inv_scale = 1.0 / scale;
    let draw_ts = transform
        .pre_translate(center.x, center.y)
        .pre_rotate(rotation_rad.to_degrees())
        .pre_scale(inv_scale, inv_scale)
        .pre_translate(-(box_w as f32) * 0.5, -(box_h as f32) * 0.5);

    let paint = tiny_skia::PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: tiny_skia::FilterQuality::Bilinear,
    };
    pixmap.draw_pixmap(0, 0, text_pm.as_ref(), &paint, draw_ts, None);
}

#[inline]
pub fn hsv_to_rgba8(hue: f32, sat: f32, val: f32, alpha: u8) -> Rgba8 {
    let h = hue.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - (i as f32);
    let p = val * (1.0 - sat);
    let q = val * (1.0 - sat * f);
    let t = val * (1.0 - sat * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (val, t, p),
        1 => (q, val, p),
        2 => (p, val, t),
        3 => (p, q, val),
        4 => (t, p, val),
        _ => (val, p, q),
    };
    Rgba8::rgba(
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
        alpha,
    )
}
