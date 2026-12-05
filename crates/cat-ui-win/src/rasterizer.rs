//! Fast CPU premultiplied sRGBA triangle rasterizer for `egui` primitives into a Win32 BGRA8 DIB.
//!
//! Avoids loading OpenGL / Direct3D / wgpu DLLs so closing the Settings Studio frees 100% of UI
//! memory back to 0 MB idle overhead.

use egui::epaint::textures::{TextureFilter, TextureOptions, TextureWrapMode, TexturesDelta};
use egui::epaint::{ClippedPrimitive, Color32, ImageData, ImageDelta, Mesh, Primitive, TextureId};
use std::collections::HashMap;

struct CpuTexture {
    width: usize,
    height: usize,
    /// Premultiplied sRGBA pixels `[r, g, b, a]`.
    pixels: Vec<[u8; 4]>,
    options: TextureOptions,
}

impl CpuTexture {
    fn from_image_data(data: &ImageData, options: TextureOptions) -> Self {
        match data {
            ImageData::Color(img) => {
                let [w, h] = img.size;
                let pixels = img.pixels.iter().map(|c| c.to_array()).collect();
                Self {
                    width: w,
                    height: h,
                    pixels,
                    options,
                }
            }
            ImageData::Font(img) => {
                let [w, h] = img.size;
                let pixels = img.srgba_pixels(None).map(|c| c.to_array()).collect();
                Self {
                    width: w,
                    height: h,
                    pixels,
                    options,
                }
            }
        }
    }

    fn update_subrect(&mut self, pos: [usize; 2], data: &ImageData, options: TextureOptions) {
        self.options = options;
        let [sw, sh] = data.size();
        let [px, py] = pos;
        match data {
            ImageData::Color(img) => {
                for row in 0..sh {
                    let dy = py + row;
                    if dy >= self.height {
                        break;
                    }
                    for col in 0..sw {
                        let dx = px + col;
                        if dx >= self.width {
                            break;
                        }
                        self.pixels[dy * self.width + dx] = img.pixels[row * sw + col].to_array();
                    }
                }
            }
            ImageData::Font(img) => {
                let mut iter = img.srgba_pixels(None);
                for row in 0..sh {
                    let dy = py + row;
                    for col in 0..sw {
                        let Some(c) = iter.next() else {
                            break;
                        };
                        let dx = px + col;
                        if dy < self.height && dx < self.width {
                            self.pixels[dy * self.width + dx] = c.to_array();
                        }
                    }
                }
            }
        }
    }

    #[inline]
    fn wrap_coord(v: f32, mode: TextureWrapMode) -> f32 {
        match mode {
            TextureWrapMode::ClampToEdge => v.clamp(0.0, 1.0),
            TextureWrapMode::Repeat => v.rem_euclid(1.0),
            TextureWrapMode::MirroredRepeat => {
                let t = v.rem_euclid(2.0);
                if t > 1.0 { 2.0 - t } else { t }
            }
        }
    }

    #[inline]
    fn wrap_index(idx: i32, len: usize, mode: TextureWrapMode) -> usize {
        let n = len as i32;
        if n <= 1 {
            return 0;
        }
        match mode {
            TextureWrapMode::ClampToEdge => idx.clamp(0, n - 1) as usize,
            TextureWrapMode::Repeat => idx.rem_euclid(n) as usize,
            TextureWrapMode::MirroredRepeat => {
                let p = idx.rem_euclid(2 * n);
                if p >= n {
                    (2 * n - 1 - p) as usize
                } else {
                    p as usize
                }
            }
        }
    }

    #[inline]
    fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        if self.width == 0 || self.height == 0 {
            return [255, 255, 255, 255];
        }
        let mode = self.options.wrap_mode;
        let u = Self::wrap_coord(u, mode);
        let v = Self::wrap_coord(v, mode);

        match self.options.magnification {
            TextureFilter::Nearest => {
                let x = ((u * self.width as f32).floor() as i32).clamp(0, self.width as i32 - 1)
                    as usize;
                let y = ((v * self.height as f32).floor() as i32).clamp(0, self.height as i32 - 1)
                    as usize;
                self.pixels[y * self.width + x]
            }
            TextureFilter::Linear => {
                let fx = u * self.width as f32 - 0.5;
                let fy = v * self.height as f32 - 0.5;
                let x0 = fx.floor() as i32;
                let y0 = fy.floor() as i32;
                let tx = fx - x0 as f32;
                let ty = fy - y0 as f32;

                let ix0 = Self::wrap_index(x0, self.width, mode);
                let ix1 = Self::wrap_index(x0 + 1, self.width, mode);
                let iy0 = Self::wrap_index(y0, self.height, mode);
                let iy1 = Self::wrap_index(y0 + 1, self.height, mode);

                let c00 = self.pixels[iy0 * self.width + ix0];
                let c10 = self.pixels[iy0 * self.width + ix1];
                let c01 = self.pixels[iy1 * self.width + ix0];
                let c11 = self.pixels[iy1 * self.width + ix1];

                let w00 = (1.0 - tx) * (1.0 - ty);
                let w10 = tx * (1.0 - ty);
                let w01 = (1.0 - tx) * ty;
                let w11 = tx * ty;

                let mix = |i: usize| -> u8 {
                    (c00[i] as f32 * w00
                        + c10[i] as f32 * w10
                        + c01[i] as f32 * w01
                        + c11[i] as f32 * w11
                        + 0.5)
                        .clamp(0.0, 255.0) as u8
                };
                [mix(0), mix(1), mix(2), mix(3)]
            }
        }
    }
}

/// Stateful CPU texture store + clipped triangle rasterizer for `egui`.
#[derive(Default)]
pub struct CpuRasterizer {
    textures: HashMap<TextureId, CpuTexture>,
}

impl CpuRasterizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies texture uploads/sub-updates before painting a frame.
    pub fn apply_textures_set(&mut self, delta: &TexturesDelta) {
        for (id, image_delta) in &delta.set {
            self.set_texture(*id, image_delta);
        }
    }

    /// Frees retired textures after painting a frame.
    pub fn apply_textures_free(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) {
        if let Some(pos) = delta.pos
            && let Some(existing) = self.textures.get_mut(&id)
        {
            existing.update_subrect(pos, &delta.image, delta.options);
            return;
        }
        self.textures
            .insert(id, CpuTexture::from_image_data(&delta.image, delta.options));
    }

    /// Clears `bgra` to `clear_color` and rasterizes all `primitives` into top-down BGRA8 memory.
    pub fn paint_bgra(
        &self,
        bgra: &mut [u8],
        width: usize,
        height: usize,
        pixels_per_point: f32,
        clear_color: Color32,
        primitives: &[ClippedPrimitive],
    ) {
        if width == 0 || height == 0 || bgra.len() < width * height * 4 {
            return;
        }

        let clear_px = [clear_color.b(), clear_color.g(), clear_color.r(), 255u8];
        let (chunks, _) = bgra[..width * height * 4].as_chunks_mut::<4>();
        chunks.fill(clear_px);

        for prim in primitives {
            let Primitive::Mesh(mesh) = &prim.primitive else {
                continue;
            };
            let min_x = (prim.clip_rect.min.x * pixels_per_point)
                .floor()
                .clamp(0.0, width as f32) as i32;
            let min_y = (prim.clip_rect.min.y * pixels_per_point)
                .floor()
                .clamp(0.0, height as f32) as i32;
            let max_x = (prim.clip_rect.max.x * pixels_per_point)
                .ceil()
                .clamp(0.0, width as f32) as i32;
            let max_y = (prim.clip_rect.max.y * pixels_per_point)
                .ceil()
                .clamp(0.0, height as f32) as i32;
            if min_x >= max_x || min_y >= max_y {
                continue;
            }
            self.rasterize_mesh(
                bgra,
                width,
                pixels_per_point,
                [min_x, min_y, max_x, max_y],
                mesh,
            );
        }
    }

    fn rasterize_mesh(&self, bgra: &mut [u8], width: usize, ppp: f32, clip: [i32; 4], mesh: &Mesh) {
        let tex = self.textures.get(&mesh.texture_id);
        let [clip_min_x, clip_min_y, clip_max_x, clip_max_y] = clip;

        for tri in mesh.indices.as_chunks::<3>().0 {
            let i0 = tri[0] as usize;
            let i1 = tri[1] as usize;
            let i2 = tri[2] as usize;
            if i0 >= mesh.vertices.len() || i1 >= mesh.vertices.len() || i2 >= mesh.vertices.len() {
                continue;
            }
            let v0 = mesh.vertices[i0];
            let mut v1 = mesh.vertices[i1];
            let mut v2 = mesh.vertices[i2];

            let x0 = v0.pos.x * ppp;
            let y0 = v0.pos.y * ppp;
            let mut x1 = v1.pos.x * ppp;
            let mut y1 = v1.pos.y * ppp;
            let mut x2 = v2.pos.x * ppp;
            let mut y2 = v2.pos.y * ppp;

            let mut area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
            if area.abs() < 1e-4 {
                continue;
            }
            if area < 0.0 {
                std::mem::swap(&mut v1, &mut v2);
                std::mem::swap(&mut x1, &mut x2);
                std::mem::swap(&mut y1, &mut y2);
                area = -area;
            }

            let min_x = (x0.min(x1).min(x2).floor() as i32).max(clip_min_x);
            let min_y = (y0.min(y1).min(y2).floor() as i32).max(clip_min_y);
            let max_x = (x0.max(x1).max(x2).ceil() as i32).min(clip_max_x);
            let max_y = (y0.max(y1).max(y2).ceil() as i32).min(clip_max_y);
            if min_x >= max_x || min_y >= max_y {
                continue;
            }

            let inv_area = 1.0 / area;

            // Positive interior edge function: E(a, b, p) = (bx - ax)*(py - ay) - (by - ay)*(px - ax)
            // For area = E(v0, v1, v2) > 0, interior pixels satisfy w0 >= 0, w1 >= 0, w2 >= 0
            // and w0 + w1 + w2 == area.
            let step_x0 = -(y2 - y1);
            let step_y0 = x2 - x1;
            let step_x1 = -(y0 - y2);
            let step_y1 = x0 - x2;
            let step_x2 = -(y1 - y0);
            let step_y2 = x1 - x0;

            let c0 = v0.color.to_array();
            let c1 = v1.color.to_array();
            let c2 = v2.color.to_array();

            let constant_uv = v0.uv == v1.uv && v1.uv == v2.uv;
            let constant_color = c0 == c1 && c1 == c2;

            let start_px = min_x as f32 + 0.5;
            let start_py = min_y as f32 + 0.5;

            let mut row_w0 = step_y0 * (start_py - y1) + step_x0 * (start_px - x1);
            let mut row_w1 = step_y1 * (start_py - y2) + step_x1 * (start_px - x2);
            let mut row_w2 = step_y2 * (start_py - y0) + step_x2 * (start_px - x0);

            if constant_uv && constant_color {
                let t = tex
                    .map(|t| t.sample(v0.uv.x, v0.uv.y))
                    .unwrap_or([255, 255, 255, 255]);
                let src = mul_premul(t, c0);
                if src == [0, 0, 0, 0] {
                    continue;
                }
                let opaque = src[3] == 255;
                let solid_bgra = [src[2], src[1], src[0], 255];

                for py in min_y..max_y {
                    let mut w0 = row_w0;
                    let mut w1 = row_w1;
                    let mut w2 = row_w2;
                    let row_base = (py as usize) * width * 4;
                    for px in min_x..max_x {
                        if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                            let off = row_base + (px as usize) * 4;
                            if opaque {
                                bgra[off..off + 4].copy_from_slice(&solid_bgra);
                            } else {
                                blend_premul_over_bgra(&mut bgra[off..off + 4], src);
                            }
                        }
                        w0 += step_x0;
                        w1 += step_x1;
                        w2 += step_x2;
                    }
                    row_w0 += step_y0;
                    row_w1 += step_y1;
                    row_w2 += step_y2;
                }
            } else {
                let const_t = if constant_uv {
                    Some(
                        tex.map(|t| t.sample(v0.uv.x, v0.uv.y))
                            .unwrap_or([255, 255, 255, 255]),
                    )
                } else {
                    None
                };

                for py in min_y..max_y {
                    let mut w0 = row_w0;
                    let mut w1 = row_w1;
                    let mut w2 = row_w2;
                    let row_base = (py as usize) * width * 4;
                    for px in min_x..max_x {
                        if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                            let b0 = w0 * inv_area;
                            let b1 = w1 * inv_area;
                            let b2 = 1.0 - b0 - b1;

                            let vc = if constant_color {
                                c0
                            } else {
                                [
                                    (c0[0] as f32 * b0
                                        + c1[0] as f32 * b1
                                        + c2[0] as f32 * b2
                                        + 0.5)
                                        .clamp(0.0, 255.0)
                                        as u8,
                                    (c0[1] as f32 * b0
                                        + c1[1] as f32 * b1
                                        + c2[1] as f32 * b2
                                        + 0.5)
                                        .clamp(0.0, 255.0)
                                        as u8,
                                    (c0[2] as f32 * b0
                                        + c1[2] as f32 * b1
                                        + c2[2] as f32 * b2
                                        + 0.5)
                                        .clamp(0.0, 255.0)
                                        as u8,
                                    (c0[3] as f32 * b0
                                        + c1[3] as f32 * b1
                                        + c2[3] as f32 * b2
                                        + 0.5)
                                        .clamp(0.0, 255.0)
                                        as u8,
                                ]
                            };

                            let tc = if let Some(ct) = const_t {
                                ct
                            } else if let Some(t) = tex {
                                let u = v0.uv.x * b0 + v1.uv.x * b1 + v2.uv.x * b2;
                                let v = v0.uv.y * b0 + v1.uv.y * b1 + v2.uv.y * b2;
                                t.sample(u, v)
                            } else {
                                [255, 255, 255, 255]
                            };

                            let src = mul_premul(tc, vc);
                            if src != [0, 0, 0, 0] {
                                let off = row_base + (px as usize) * 4;
                                blend_premul_over_bgra(&mut bgra[off..off + 4], src);
                            }
                        }
                        w0 += step_x0;
                        w1 += step_x1;
                        w2 += step_x2;
                    }
                    row_w0 += step_y0;
                    row_w1 += step_y1;
                    row_w2 += step_y2;
                }
            }
        }
    }
}

#[inline]
fn mul_premul(a: [u8; 4], b: [u8; 4]) -> [u8; 4] {
    [
        ((a[0] as u32 * b[0] as u32 + 127) / 255) as u8,
        ((a[1] as u32 * b[1] as u32 + 127) / 255) as u8,
        ((a[2] as u32 * b[2] as u32 + 127) / 255) as u8,
        ((a[3] as u32 * b[3] as u32 + 127) / 255) as u8,
    ]
}

#[inline]
fn blend_premul_over_bgra(dst: &mut [u8], src_rgba: [u8; 4]) {
    let sa = src_rgba[3];
    if sa == 255 {
        dst[0] = src_rgba[2];
        dst[1] = src_rgba[1];
        dst[2] = src_rgba[0];
        dst[3] = 255;
        return;
    }
    let inv = (255 - sa) as u32;
    dst[0] = src_rgba[2].saturating_add(((dst[0] as u32 * inv + 127) / 255) as u8);
    dst[1] = src_rgba[1].saturating_add(((dst[1] as u32 * inv + 127) / 255) as u8);
    dst[2] = src_rgba[0].saturating_add(((dst[2] as u32 * inv + 127) / 255) as u8);
    dst[3] = 255;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{Pos2, Rect, Vertex};

    #[test]
    fn rasterizer_paints_clipped_solid_quad() {
        let rast = CpuRasterizer::new();
        let mut mesh = Mesh::default();
        let red = Color32::from_rgb(240, 80, 40);
        mesh.vertices = vec![
            Vertex {
                pos: Pos2::new(2.0, 2.0),
                uv: Pos2::ZERO,
                color: red,
            },
            Vertex {
                pos: Pos2::new(14.0, 2.0),
                uv: Pos2::ZERO,
                color: red,
            },
            Vertex {
                pos: Pos2::new(14.0, 14.0),
                uv: Pos2::ZERO,
                color: red,
            },
            Vertex {
                pos: Pos2::new(2.0, 14.0),
                uv: Pos2::ZERO,
                color: red,
            },
        ];
        mesh.indices = vec![0, 1, 2, 0, 2, 3];

        let prim = ClippedPrimitive {
            clip_rect: Rect::from_min_max(Pos2::new(4.0, 4.0), Pos2::new(10.0, 10.0)),
            primitive: Primitive::Mesh(mesh),
        };
        let mut buf = vec![0u8; 16 * 16 * 4];
        rast.paint_bgra(
            &mut buf,
            16,
            16,
            1.0,
            Color32::from_rgb(10, 12, 16),
            &[prim],
        );

        // Inside clip rect -> red (BGRA: 40, 80, 240, 255)
        let inside = (6 * 16 + 6) * 4;
        assert_eq!(&buf[inside..inside + 4], &[40, 80, 240, 255]);

        // Outside clip rect (even though inside quad) -> clear color (BGRA: 16, 12, 10, 255)
        let clipped = (3 * 16 + 3) * 4;
        assert_eq!(&buf[clipped..clipped + 4], &[16, 12, 10, 255]);
    }
}
