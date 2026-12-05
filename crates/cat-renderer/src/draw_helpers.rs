use cat_character::Rgba8;
use cat_rig::Vec2;
use fontdue::Font;
use std::collections::HashMap;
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

/// Computes the pixel-space bounding box of `r` mapped through `transform` with generous AA padding.
#[inline]
fn transformed_pixel_bounds(r: Rect, transform: Transform, w: i32, h: i32) -> (i32, i32, i32, i32) {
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
}

/// Mask paired with its last drawn pixel bounding box so clearing only zeroes dirty pixels
/// (typically 2-30 KB instead of 460 KB per clear at 720x640!).
pub struct TrackedMask {
    mask: Mask,
    dirty: Option<(i32, i32, i32, i32)>,
}

impl TrackedMask {
    fn new(w: u32, h: u32) -> Option<Self> {
        Some(Self {
            mask: Mask::new(w, h)?,
            dirty: None,
        })
    }

    #[inline]
    pub fn as_mask(&self) -> &Mask {
        &self.mask
    }

    fn clear_dirty(&mut self) {
        let Some((x0, y0, x1, y1)) = self.dirty.take() else {
            return;
        };
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.mask.width() as usize;
        let data = self.mask.data_mut();
        if x0 == 0 && x1 == w as i32 {
            data[y0 as usize * w..y1 as usize * w].fill(0);
        } else {
            let ux0 = x0 as usize;
            let ux1 = x1 as usize;
            for y in y0..y1 {
                let row = y as usize * w;
                data[row + ux0..row + ux1].fill(0);
            }
        }
    }

    fn fill_path(&mut self, path: &Path, transform: Transform) {
        self.clear_dirty();
        let w = self.mask.width() as i32;
        let h = self.mask.height() as i32;
        self.mask
            .fill_path(path, FillRule::Winding, true, transform);
        self.dirty = Some(transformed_pixel_bounds(path.bounds(), transform, w, h));
    }
}

/// Reusable scratch mask pool with dirty-bbox clearing (zero per-frame heap allocations,
/// ~15x less memory bandwidth than full-canvas clears).
#[derive(Default)]
pub struct ScratchMasks {
    w: u32,
    h: u32,
    pub primary: Option<TrackedMask>,
    pub secondary: Option<TrackedMask>,
    pub tertiary: Option<TrackedMask>,
}

impl ScratchMasks {
    pub fn ensure_size(&mut self, w: u32, h: u32) {
        if self.w == w && self.h == h && self.primary.is_some() {
            return;
        }
        self.w = w;
        self.h = h;
        self.primary = TrackedMask::new(w, h);
        self.secondary = TrackedMask::new(w, h);
        self.tertiary = TrackedMask::new(w, h);
    }

    #[inline]
    pub fn primary_mask(&self) -> Option<&Mask> {
        self.primary.as_ref().map(TrackedMask::as_mask)
    }

    #[inline]
    pub fn secondary_mask(&self) -> Option<&Mask> {
        self.secondary.as_ref().map(TrackedMask::as_mask)
    }

    pub fn fill_primary(&mut self, path: &Path, transform: Transform) -> Option<&Mask> {
        let m = self.primary.as_mut()?;
        m.fill_path(path, transform);
        Some(m.as_mask())
    }

    /// Intersects `secondary` (filled with `path`) against `primary`, operating strictly inside
    /// `bounds_hint` (or `primary`'s dirty rect).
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
        secondary.fill_path(path, transform);
        intersect_tracked_masks(secondary, primary, bounds_hint, transform);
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
        tertiary.fill_path(path, transform);
        intersect_tracked_masks(primary, tertiary, bounds_hint, transform);
    }
}

/// Multiplies `dst` by `other` strictly inside the intersection of their active bounding boxes,
/// zeroing only the remaining strip of `dst`'s dirty rectangle outside the active region.
fn intersect_tracked_masks(
    dst: &mut TrackedMask,
    other: &TrackedMask,
    bounds_hint: Option<Rect>,
    transform: Transform,
) {
    let w = dst.mask.width() as i32;
    let h = dst.mask.height() as i32;
    let prev_dirty = dst.dirty.unwrap_or((0, 0, w, h));

    let hint = if let Some(r) = bounds_hint {
        transformed_pixel_bounds(r, transform, w, h)
    } else if let Some(od) = other.dirty {
        od
    } else {
        (0, 0, w, h)
    };

    let x0 = prev_dirty.0.max(hint.0);
    let y0 = prev_dirty.1.max(hint.1);
    let x1 = prev_dirty.2.min(hint.2);
    let y1 = prev_dirty.3.min(hint.3);

    let dst_data = dst.mask.data_mut();
    let other_data = other.mask.data();
    let stride = w as usize;

    // Zero strips of `prev_dirty` that lie outside `[x0..x1, y0..y1]`
    if x0 >= x1 || y0 >= y1 {
        dst.clear_dirty();
        return;
    }

    for y in prev_dirty.1..y0 {
        let row = y as usize * stride;
        dst_data[row + prev_dirty.0 as usize..row + prev_dirty.2 as usize].fill(0);
    }
    for y in y1..prev_dirty.3 {
        let row = y as usize * stride;
        dst_data[row + prev_dirty.0 as usize..row + prev_dirty.2 as usize].fill(0);
    }
    for y in y0..y1 {
        let row = y as usize * stride;
        if prev_dirty.0 < x0 {
            dst_data[row + prev_dirty.0 as usize..row + x0 as usize].fill(0);
        }
        if x1 < prev_dirty.2 {
            dst_data[row + x1 as usize..row + prev_dirty.2 as usize].fill(0);
        }
        let s = row + x0 as usize;
        let e = row + x1 as usize;
        for (d, &o) in dst_data[s..e].iter_mut().zip(&other_data[s..e]) {
            if *d != 0 {
                *d = (((*d as u16) * (o as u16) + 127) / 255) as u8;
            }
        }
    }
    dst.dirty = Some((x0, y0, x1, y1));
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

/// Appends a closed cubic Bezier contour mapped through `map(x, y) -> Vec2` into an existing
/// `PathBuilder`, enabling multi-stripe batching with zero extra path allocations.
#[inline]
pub fn append_mapped_cubic<F>(
    pb: &mut PathBuilder,
    origin: (f32, f32),
    segments: &[CubicSeg],
    mut map: F,
) where
    F: FnMut(f32, f32) -> Vec2,
{
    let p0 = map(origin.0, origin.1);
    pb.move_to(p0.x, p0.y);
    for seg in segments {
        let a = map(seg.c1.0, seg.c1.1);
        let b = map(seg.c2.0, seg.c2.1);
        let e = map(seg.end.0, seg.end.1);
        pb.cubic_to(a.x, a.y, b.x, b.y, e.x, e.y);
    }
    pb.close();
}

/// Builds a closed cubic Bezier shape mapped through `map(x, y) -> Vec2`.
pub fn mapped_cubic_path<F>(origin: (f32, f32), segments: &[CubicSeg], map: F) -> Option<Path>
where
    F: FnMut(f32, f32) -> Vec2,
{
    let mut pb = PathBuilder::new();
    append_mapped_cubic(&mut pb, origin, segments, map);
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

#[inline]
pub fn append_ellipse(pb: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32) {
    let k = 0.5522848_f32;
    let kx = rx * k;
    let ky = ry * k;
    pb.move_to(cx, cy - ry);
    pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    pb.close();
}

pub fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    append_ellipse(&mut pb, cx, cy, rx, ry);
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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextCacheKey {
    text: String,
    px_x2: u16,
    color_rgb: (u8, u8, u8),
}

/// Bounded cache of rasterized `fontdue` text sprites keyed by `(text, size, rgb)` — eliminates
/// per-frame font rasterization & `Pixmap` heap allocations for pills, legends, and sleep `z`.
#[derive(Default)]
pub struct GlyphTextCache {
    entries: HashMap<TextCacheKey, Pixmap>,
}

impl GlyphTextCache {
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn get_or_rasterize(
        &mut self,
        font: &Font,
        text: &str,
        px_size: f32,
        color: Rgba8,
    ) -> Option<&Pixmap> {
        let px_x2 = (px_size * 2.0).round().clamp(10.0, 192.0) as u16;
        let key = TextCacheKey {
            text: text.to_string(),
            px_x2,
            color_rgb: (color.r, color.g, color.b),
        };
        if !self.entries.contains_key(&key) {
            if self.entries.len() >= 192 {
                self.entries.clear();
            }
            let pm = rasterize_text_pixmap(font, text, px_x2 as f32 * 0.5, color.with_alpha(255))?;
            self.entries.insert(key.clone(), pm);
        }
        self.entries.get(&key)
    }
}

fn rasterize_text_pixmap(font: &Font, text: &str, px_size: f32, color: Rgba8) -> Option<Pixmap> {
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
        return None;
    }

    let mut text_pm = Pixmap::new(box_w, box_h)?;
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
                let alpha = cov;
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

    Some(text_pm)
}

/// Composites a single-line centered string using `fontdue` + `GlyphTextCache` into `pixmap`,
/// honoring `transform` (including 180-degree rotation for cat-facing keyboard legends).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_centered(
    pixmap: &mut Pixmap,
    font: Option<&Font>,
    text_cache: &mut GlyphTextCache,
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
    let Some(text_pm) = text_cache.get_or_rasterize(font, text, px_size, color) else {
        return;
    };

    let box_w = text_pm.width() as f32;
    let box_h = text_pm.height() as f32;
    let inv_scale = 1.0 / scale;
    let draw_ts = transform
        .pre_translate(center.x, center.y)
        .pre_rotate(rotation_rad.to_degrees())
        .pre_scale(inv_scale, inv_scale)
        .pre_translate(-box_w * 0.5, -box_h * 0.5);

    let is_axis_aligned =
        draw_ts.kx.abs() < 1e-3 && draw_ts.ky.abs() < 1e-3 && (draw_ts.sx - 1.0).abs() < 0.03;
    let paint = tiny_skia::PixmapPaint {
        opacity: color.a as f32 / 255.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: if is_axis_aligned {
            tiny_skia::FilterQuality::Nearest
        } else {
            tiny_skia::FilterQuality::Bilinear
        },
    };
    pixmap.draw_pixmap(0, 0, text_pm.as_ref(), &paint, draw_ts, None);
}

/// Fast premultiplied-RGBA `SourceOver` blit at integer pixel offset `(ox, oy)`.
/// Skips fully transparent source pixels (`a == 0`) and copies fully opaque pixels (`a == 255`)
/// directly — ~20-50x faster than `tiny_skia::Pixmap::draw_pixmap` on sparse cached layers.
pub fn blit_premultiplied_at(dst: &mut Pixmap, src: &Pixmap, ox: i32, oy: i32) {
    let dw = dst.width() as i32;
    let dh = dst.height() as i32;
    let sw = src.width() as i32;
    let sh = src.height() as i32;

    let x0 = ox.max(0);
    let y0 = oy.max(0);
    let x1 = (ox + sw).min(dw);
    let y1 = (oy + sh).min(dh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let copy_w = (x1 - x0) as usize;
    let sx0 = (x0 - ox) as usize;
    let dx0 = x0 as usize;
    let dst_stride = dw as usize * 4;
    let src_stride = sw as usize * 4;

    let src_bytes = src.data();
    let dst_bytes = dst.data_mut();

    for y in y0..y1 {
        let sy = (y - oy) as usize;
        let s_row = &src_bytes[sy * src_stride + sx0 * 4..sy * src_stride + (sx0 + copy_w) * 4];
        let d_row = &mut dst_bytes
            [y as usize * dst_stride + dx0 * 4..y as usize * dst_stride + (dx0 + copy_w) * 4];

        let (s_px, _) = s_row.as_chunks::<4>();
        let (d_px, _) = d_row.as_chunks_mut::<4>();
        for (s, d) in s_px.iter().zip(d_px.iter_mut()) {
            let sa = s[3];
            if sa == 0 {
                continue;
            }
            if sa == 255 {
                *d = *s;
            } else {
                let inv = 255u16 - sa as u16;
                d[0] = (s[0] as u16 + ((d[0] as u16 * inv + 127) / 255)).min(255) as u8;
                d[1] = (s[1] as u16 + ((d[1] as u16 * inv + 127) / 255)).min(255) as u8;
                d[2] = (s[2] as u16 + ((d[2] as u16 * inv + 127) / 255)).min(255) as u8;
                d[3] = (sa as u16 + ((d[3] as u16 * inv + 127) / 255)).min(255) as u8;
            }
        }
    }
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
