//! Software rasteriser for egui output, used only by tests to produce real
//! screenshots (README preview) without a GPU or a display.

use egui::epaint::{ImageData, Primitive, TextureId, Vertex};
use egui::{Color32, FullOutput, Pos2, Rect};
use std::collections::HashMap;

struct Texture {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

#[derive(Default)]
pub struct Rasterizer {
    textures: HashMap<TextureId, Texture>,
}

impl Rasterizer {
    fn apply_textures(&mut self, out: &FullOutput) {
        for (id, delta) in &out.textures_delta.set {
            let (w, h, px): (usize, usize, Vec<Color32>) = match &delta.image {
                ImageData::Color(img) => (img.size[0], img.size[1], img.pixels.clone()),
                ImageData::Font(img) => {
                    (img.size[0], img.size[1], img.srgba_pixels(None).collect())
                }
            };
            match delta.pos {
                None => {
                    self.textures.insert(*id, Texture { w, h, px });
                }
                Some([x0, y0]) => {
                    if let Some(t) = self.textures.get_mut(id) {
                        for y in 0..h {
                            for x in 0..w {
                                let (tx, ty) = (x0 + x, y0 + y);
                                if tx < t.w && ty < t.h {
                                    t.px[ty * t.w + tx] = px[y * w + x];
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &out.textures_delta.free {
            self.textures.remove(id);
        }
    }

    fn sample(&self, id: TextureId, u: f32, v: f32) -> Color32 {
        let Some(t) = self.textures.get(&id) else {
            return Color32::WHITE;
        };
        let x = ((u * t.w as f32) as isize).clamp(0, t.w as isize - 1) as usize;
        let y = ((v * t.h as f32) as isize).clamp(0, t.h as isize - 1) as usize;
        t.px[y * t.w + x]
    }

    /// Render one frame's output into a premultiplied RGBA8 buffer of `w`x`h`.
    pub fn render(&mut self, ctx: &egui::Context, out: FullOutput, w: usize, h: usize) -> Vec<u8> {
        self.apply_textures(&out);
        let mut buf = vec![255u8; w * h * 4]; // opaque white
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        for prim in prims {
            let Primitive::Mesh(mesh) = prim.primitive else {
                continue;
            };
            let clip = prim.clip_rect.intersect(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(w as f32, h as f32),
            ));
            for tri in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [
                    mesh.vertices[tri[0] as usize],
                    mesh.vertices[tri[1] as usize],
                    mesh.vertices[tri[2] as usize],
                ];
                self.triangle(&mut buf, w, &clip, mesh.texture_id, a, b, c);
            }
        }
        buf
    }

    #[allow(clippy::too_many_arguments)]
    fn triangle(
        &self,
        buf: &mut [u8],
        w: usize,
        clip: &Rect,
        tex: TextureId,
        a: Vertex,
        b: Vertex,
        c: Vertex,
    ) {
        let min_x = a
            .pos
            .x
            .min(b.pos.x)
            .min(c.pos.x)
            .max(clip.min.x)
            .floor()
            .max(0.0) as isize;
        let max_x = a.pos.x.max(b.pos.x).max(c.pos.x).min(clip.max.x).ceil() as isize;
        let min_y = a
            .pos
            .y
            .min(b.pos.y)
            .min(c.pos.y)
            .max(clip.min.y)
            .floor()
            .max(0.0) as isize;
        let max_y = a.pos.y.max(b.pos.y).max(c.pos.y).min(clip.max.y).ceil() as isize;
        let area =
            (b.pos.x - a.pos.x) * (c.pos.y - a.pos.y) - (b.pos.y - a.pos.y) * (c.pos.x - a.pos.x);
        if area.abs() < 1e-6 {
            return;
        }
        let inv = 1.0 / area;
        let h = buf.len() / (w * 4);
        for y in min_y..max_y {
            if y < 0 || y as usize >= h {
                continue;
            }
            let py = y as f32 + 0.5;
            if py < clip.min.y || py >= clip.max.y {
                continue;
            }
            for x in min_x..max_x {
                if x < 0 || x as usize >= w {
                    continue;
                }
                let px = x as f32 + 0.5;
                if px < clip.min.x || px >= clip.max.x {
                    continue;
                }
                let w0 = ((b.pos.x - px) * (c.pos.y - py) - (b.pos.y - py) * (c.pos.x - px)) * inv;
                let w1 = ((c.pos.x - px) * (a.pos.y - py) - (c.pos.y - py) * (a.pos.x - px)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let lerp = |f: fn(&Vertex) -> f32| f(&a) * w0 + f(&b) * w1 + f(&c) * w2;
                let u = lerp(|v| v.uv.x);
                let v = lerp(|v| v.uv.y);
                let t = self.sample(tex, u, v);
                // Vertex colours and textures are premultiplied; multiply per channel.
                let mul = |i: usize, tc: u8| -> f32 {
                    let vc =
                        a.color[i] as f32 * w0 + b.color[i] as f32 * w1 + c.color[i] as f32 * w2;
                    vc * tc as f32 / 255.0
                };
                let src = [mul(0, t.r()), mul(1, t.g()), mul(2, t.b()), mul(3, t.a())];
                let o = (y as usize * w + x as usize) * 4;
                let inv_a = 1.0 - src[3] / 255.0;
                for i in 0..4 {
                    buf[o + i] = (src[i] + buf[o + i] as f32 * inv_a)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Encode a premultiplied RGBA8 buffer as PNG.
pub fn encode_png(buf: Vec<u8>, w: usize, h: usize) -> Vec<u8> {
    let size = tiny_skia::IntSize::from_wh(w as u32, h as u32).expect("size");
    let pixmap = tiny_skia::Pixmap::from_vec(buf, size).expect("pixmap");
    pixmap.encode_png().expect("png")
}
