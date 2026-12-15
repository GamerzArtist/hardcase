//! A native egui/epaint software backend. Identical geometry is used by the
//! desktop window and the display-free replay harness. No HTML or WebView.
use egui::{
    epaint::{ImageData, Mesh, Primitive, Vertex},
    Color32 as C, Pos2, Rect, TextureId,
};
use std::collections::HashMap;
#[cfg(feature = "rehearsal")]
use std::path::Path;
type Texel = [u8; 4];
struct Tex {
    w: usize,
    h: usize,
    pixels: Vec<Texel>,
    opaque: bool,
}
#[derive(Default)]
pub struct Cpu {
    tex: HashMap<TextureId, Tex>,
    pub buf: Vec<u32>,
    pub w: usize,
    pub h: usize,
}
#[inline]
fn edge(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}
#[inline]
fn inclusive(a: Pos2, b: Pos2) -> bool {
    a.y < b.y || (a.y == b.y && a.x > b.x)
}
#[inline]
fn sample(t: &Tex, u: f32, v: f32) -> [f32; 4] {
    let x = (u * t.w as f32 - 0.5).clamp(0., t.w as f32 - 1.);
    let y = (v * t.h as f32 - 0.5).clamp(0., t.h as f32 - 1.);
    let x0 = x as usize;
    let y0 = y as usize;
    let x1 = (x0 + 1).min(t.w - 1);
    let y1 = (y0 + 1).min(t.h - 1);
    let x = x - x0 as f32;
    let y = y - y0 as f32;
    let a = t.pixels[y0 * t.w + x0];
    let b = t.pixels[y0 * t.w + x1];
    let c = t.pixels[y1 * t.w + x0];
    let d = t.pixels[y1 * t.w + x1];
    std::array::from_fn(|i| {
        ((1. - x) * a[i] as f32 + x * b[i] as f32) * (1. - y)
            + ((1. - x) * c[i] as f32 + x * d[i] as f32) * y
    })
}
fn draw(buf: &mut [u32], w: usize, h: usize, clip: Rect, t: &Tex, mesh: &Mesh) {
    let left = clip.left().round().max(0.);
    let right = clip.right().round().min(w as f32);
    let top = clip.top().round().max(0.);
    let bottom = clip.bottom().round().min(h as f32);
    let tri = |i: u32| -> Vertex { mesh.vertices[i as usize] };
    for ii in mesh.indices.chunks_exact(3) {
        let a = tri(ii[0]);
        let mut b = tri(ii[1]);
        let mut c = tri(ii[2]);
        let area = edge(a.pos, b.pos, c.pos);
        if area.abs() < 0.0001 {
            continue;
        }
        if area < 0. {
            std::mem::swap(&mut b, &mut c)
        }
        let inv = 1. / area.abs();
        let ca = a.color.to_array();
        let cb = b.color.to_array();
        let cc = c.color.to_array();
        let uniform = ca == cb && ca == cc;
        let flat = a.uv == Pos2::ZERO && b.uv == Pos2::ZERO && c.uv == Pos2::ZERO;
        let (u, v, z) = (a.pos, b.pos, c.pos);
        let min = u.min(v).min(z);
        let max = u.max(v).max(z);
        let (x0, x1) = (
            min.x.floor().max(left) as usize,
            max.x.ceil().min(right) as usize,
        );
        let (y0, y1) = (
            min.y.floor().max(top) as usize,
            max.y.ceil().min(bottom) as usize,
        );
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let e0 = inclusive(v, z);
        let e1 = inclusive(z, u);
        let e2 = inclusive(u, v);
        let solid = (ca[0] as u32) << 16 | (ca[1] as u32) << 8 | ca[2] as u32;
        for y in y0..y1 {
            let row = &mut buf[y * w..(y + 1) * w];
            let fy = y as f32 + 0.5;
            let mut first = x0;
            let mut last = x1;
            if x1 - x0 > 16 {
                // Intersect the triangle with this scanline first. The exact
                // half-open edge rule below is retained on both endpoints;
                // middle spans do not have to repeat geometric rejection.
                for (a, b) in [(v, z), (z, u), (u, v)] {
                    let dy = b.y - a.y;
                    if dy == 0.0 {
                        continue;
                    }
                    let crossing = a.x + (fy - a.y) * (b.x - a.x) / dy;
                    if dy < 0. {
                        first = first.max((crossing - 1.5) as usize);
                    } else {
                        last = last.min((crossing + 1.5) as usize);
                    }
                }
                let inside = |x: usize| {
                    let point = Pos2::new(x as f32 + 0.5, fy);
                    let ok = |e: f32, include: bool| e > 0. || (e == 0. && include);
                    ok(edge(v, z, point), e0)
                        && ok(edge(z, u, point), e1)
                        && ok(edge(u, v, point), e2)
                };
                while first < last && !inside(first) {
                    first += 1;
                }
                while first < last && !inside(last - 1) {
                    last -= 1;
                }
                if first >= last {
                    continue;
                }
                if uniform && flat {
                    if ca[3] == 255 {
                        row[first..last].fill(solid);
                    } else {
                        let fade = 255 - ca[3] as u32;
                        for dst in &mut row[first..last] {
                            let ch = |i: usize, k: u32| {
                                (ca[i] as u32 + (((*dst >> k) & 255) * fade + 127) / 255).min(255)
                                    << k
                            };
                            *dst = ch(0, 16) | ch(1, 8) | ch(2, 0);
                        }
                    }
                    continue;
                }
                if uniform && !flat && t.opaque && ca == [255; 4] {
                    let basis = |x: f32| {
                        let pt = Pos2::new(x, fy);
                        let m = edge(v, z, pt) * inv;
                        let n = edge(z, u, pt) * inv;
                        let q = edge(u, v, pt) * inv;
                        [
                            ((a.uv.x * m + b.uv.x * n + c.uv.x * q) * t.w as f32 - 0.5),
                            ((a.uv.y * m + b.uv.y * n + c.uv.y * q) * t.h as f32 - 0.5),
                        ]
                    };
                    let [sx, sy] = basis(first as f32 + 0.5);
                    let [ex, ey] = basis(last as f32 + 0.5);
                    let dx = (ex - sx) / (last - first) as f32;
                    let dy = (ey - sy) / (last - first) as f32;
                    for (idx, dst) in row[first..last].iter_mut().enumerate() {
                        let px = (sx + dx * idx as f32).clamp(0., t.w as f32 - 1.);
                        let py = (sy + dy * idx as f32).clamp(0., t.h as f32 - 1.);
                        let lx = px as usize;
                        let ly = py as usize;
                        let nx = (lx + 1).min(t.w - 1);
                        let ny = (ly + 1).min(t.h - 1);
                        let wx = ((px - lx as f32) * 256. + 0.5) as u32;
                        let wy = ((py - ly as f32) * 256. + 0.5) as u32;
                        let aa = t.pixels[lx + ly * t.w];
                        let bb = t.pixels[nx + ly * t.w];
                        let cc = t.pixels[lx + ny * t.w];
                        let dd = t.pixels[nx + ny * t.w];
                        let ch = |n: usize| {
                            let a = aa[n] as u32 * (256 - wx) + bb[n] as u32 * wx;
                            let b = cc[n] as u32 * (256 - wx) + dd[n] as u32 * wx;
                            (a * (256 - wy) + b * wy + 32768) >> 16
                        };
                        *dst = (ch(0) << 16) | (ch(1) << 8) | ch(2);
                    }
                    continue;
                }
            }
            for x in first..last {
                let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                let m = edge(v, z, p);
                if m < 0. || (m == 0. && !e0) {
                    continue;
                }
                let n = edge(z, u, p);
                if n < 0. || (n == 0. && !e1) {
                    continue;
                }
                let q = edge(u, v, p);
                if q < 0. || (q == 0. && !e2) {
                    continue;
                }
                if uniform && flat && ca[3] == 255 {
                    row[x] = solid;
                    continue;
                }
                let (m, n, q) = (m * inv, n * inv, q * inv);
                let coeff = if flat {
                    [1.; 4]
                } else {
                    sample(
                        t,
                        a.uv.x * m + b.uv.x * n + c.uv.x * q,
                        a.uv.y * m + b.uv.y * n + c.uv.y * q,
                    )
                    .map(|f| f * (1. / 255.))
                };
                let shade = |i: usize| {
                    (if uniform {
                        ca[i] as f32
                    } else {
                        m * ca[i] as f32 + n * cb[i] as f32 + q * cc[i] as f32
                    }) * coeff[i]
                };
                let dst = row[x];
                let fade = 1. - shade(3) * (1. / 255.);
                let ch = |i: usize, s: u32| {
                    ((shade(i) + fade * ((dst >> s) & 255) as f32 + 0.5) as u32).min(255) << s
                };
                row[x] = ch(0, 16) | ch(1, 8) | ch(2, 0);
            }
        }
    }
}
impl Cpu {
    pub fn paint(&mut self, ctx: &egui::Context, frame: egui::FullOutput, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        self.buf.resize(w * h, 0);
        self.buf.fill(0x080808);
        for (id, delta) in frame.textures_delta.set {
            let [nw, nh] = delta.image.size();
            let pixels: Vec<[u8; 4]> = match delta.image {
                ImageData::Color(im) => im.pixels.iter().map(C::to_array).collect(),
                ImageData::Font(im) => im.srgba_pixels(Some(0.88)).map(|p| p.to_array()).collect(),
            };
            if let Some([x, y]) = delta.pos {
                if let Some(existing) = self.tex.get_mut(&id) {
                    existing.opaque &= pixels.iter().all(|p| p[3] == 255);
                    for (j, line) in pixels.chunks_exact(nw).enumerate() {
                        let s = (y + j) * existing.w + x;
                        existing.pixels[s..s + nw].copy_from_slice(line);
                    }
                }
            } else {
                self.tex.insert(
                    id,
                    Tex {
                        w: nw,
                        h: nh,
                        opaque: pixels.iter().all(|p| p[3] == 255),
                        pixels,
                    },
                );
            }
        }
        for shape in ctx.tessellate(frame.shapes, frame.pixels_per_point) {
            if let Primitive::Mesh(mesh) = shape.primitive {
                if let Some(t) = self.tex.get(&mesh.texture_id) {
                    draw(&mut self.buf, w, h, shape.clip_rect, t, &mesh);
                }
            }
        }
        for id in frame.textures_delta.free {
            self.tex.remove(&id);
        }
    }
    #[cfg(feature = "rehearsal")]
    pub fn save(&self, to: &Path) -> Result<(), String> {
        let f = std::fs::File::create_new(to).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut out = enc.write_header().map_err(|e| e.to_string())?;
        let bytes: Vec<u8> = self
            .buf
            .iter()
            .flat_map(|x| [(x >> 16) as u8, (x >> 8) as u8, *x as u8])
            .collect();
        out.write_image_data(&bytes).map_err(|e| e.to_string())
    }
}
