//! Coloured glyphs: pictures stored in the font, and layered vector glyphs.

use super::fonts::Picture;
use super::raster::{Mask, Mat, transform};
use skrifa::bitmap::{BitmapData, Origin};
use skrifa::color::{Brush, ColorPainter, ColorStop, Transform};
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::BoundingBox;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::tables::colr::{CompositeMode, Extend};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use vv_frame::{Frame, Px};
use zeno::{Command, Vector};

pub fn draw(font: &FontRef, glyph: GlyphId, size: f32) -> Option<Picture> {
    vector(font, glyph, size).or_else(|| stored(font, glyph, size))
}

fn stored(font: &FontRef, glyph: GlyphId, size: f32) -> Option<Picture> {
    let g = font.bitmap_strikes().glyph_for_size(Size::new(size), glyph)?;
    let mut image = match g.data {
        BitmapData::Png(d) => decode(d)?,
        BitmapData::Bgra(d) => {
            let (w, h) = (g.width as usize, g.height as usize);
            if d.len() < w * h * 4 {
                return None;
            }
            Frame::from_fn(w, h, |x, y| {
                let p = &d[(y * w + x) * 4..][..4];
                [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0, p[3] as f32 / 255.0]
            })
        }
        BitmapData::Mask(_) => return None,
    };
    let upem = font.metrics(Size::unscaled(), LocationRef::default()).units_per_em.max(1) as f32;
    let (kx, ky) = (1.0 / g.ppem_x.max(1.0), 1.0 / g.ppem_y.max(1.0));
    let (w, h) = (g.width as f32 * kx, g.height as f32 * ky);
    let x = g.bearing_x / upem + g.inner_bearing_x * kx;
    let y = match g.placement_origin {
        Origin::TopLeft => -(g.bearing_y / upem + g.inner_bearing_y * ky),
        Origin::BottomLeft => -(g.bearing_y / upem + g.inner_bearing_y * ky) - h,
    };
    let (tw, th) = ((w * size).ceil() as usize, (h * size).ceil() as usize);
    if tw < image.width() {
        image = image.resized(tw, th);
    }
    Some(Picture { image, x, y, w, h })
}

pub fn decode(data: &[u8]) -> Option<Frame> {
    let mut d = png::Decoder::new(std::io::Cursor::new(data));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let n = info.color_type.samples();
    let wide: Vec<u8> = buf[..w * h * n]
        .chunks_exact(n)
        .flat_map(|p| match n {
            1 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[0], p[0], p[1]],
            3 => [p[0], p[1], p[2], 255],
            _ => [p[0], p[1], p[2], p[3]],
        })
        .collect();
    Some(Frame::from_rgba8(w, h, &wide))
}

fn vector(font: &FontRef, glyph: GlyphId, size: f32) -> Option<Picture> {
    let g = font.color_glyphs().get(glyph)?;
    let upem = font.metrics(Size::unscaled(), LocationRef::default()).units_per_em.max(1) as f32;
    let b = g.bounding_box(LocationRef::default(), Size::new(1.0)).unwrap_or(BoundingBox { x_min: -0.15, y_min: -0.35, x_max: 1.45, y_max: 1.15 });
    let (x, y) = (b.x_min - 0.02, -b.y_max - 0.02);
    let (w, h) = (b.x_max - b.x_min + 0.04, b.y_max - b.y_min + 0.04);
    let (pw, ph) = (((w * size).ceil() as usize).clamp(1, 2048), ((h * size).ceil() as usize).clamp(1, 2048));
    let palette = font
        .color_palettes()
        .get(0)
        .map(|p| p.colors().iter().map(|c| [c.red, c.green, c.blue, c.alpha].map(|v| v as f32 / 255.0)).collect())
        .unwrap_or_default();
    let k = size / upem;
    let base = Mat([[k, 0.0, -x * size], [0.0, -k, -y * size], [0.0, 0.0, 1.0]]);
    let mut p = Painter { font, palette, size: (pw, ph), at: vec![base], clips: vec![], layers: vec![(Frame::new(pw, ph), CompositeMode::SrcOver)] };
    g.paint(LocationRef::default(), &mut p).ok()?;
    let image = p.layers.swap_remove(0).0;
    Some(Picture { image, x, y, w: pw as f32 / size, h: ph as f32 / size })
}

struct Painter<'a> {
    font: &'a FontRef<'a>,
    palette: Vec<[f32; 4]>,
    size: (usize, usize),
    at: Vec<Mat>,
    clips: Vec<Mask>,
    layers: Vec<(Frame, CompositeMode)>,
}

struct Pen(Vec<Command>);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(Vector::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(Vector::new(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push(Command::QuadTo(Vector::new(a, b), Vector::new(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(Vector::new(a, b), Vector::new(c, d), Vector::new(x, y)));
    }
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

impl Painter<'_> {
    fn now(&self) -> Mat {
        *self.at.last().unwrap()
    }

    fn color(&self, index: u16, alpha: f32) -> [f32; 4] {
        // 0xFFFF means the text colour, which is dark on a normal page.
        let c = self.palette.get(index as usize).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
        [c[0], c[1], c[2], c[3] * alpha]
    }

    fn clip(&mut self, path: &[Command]) {
        let (w, h) = self.size;
        let mut m = Mask::fill(&transform(path, &self.now()), [0, 0, w as i32, h as i32]);
        if let Some(last) = self.clips.last() {
            for y in 0..m.h {
                for x in 0..m.w {
                    m.a[y * m.w + x] *= last.at(m.x + x as i32, m.y + y as i32);
                }
            }
        }
        self.clips.push(m);
    }

    fn ramp(&self, stops: &[ColorStop], extend: Extend, t: f32) -> Px {
        let t = match extend {
            Extend::Repeat => t.rem_euclid(1.0),
            Extend::Reflect => 1.0 - (t.rem_euclid(2.0) - 1.0).abs(),
            _ => t.clamp(0.0, 1.0),
        };
        let px = |s: &ColorStop| {
            let c = self.color(s.palette_index, s.alpha);
            vv_frame::premultiply([c[0], c[1], c[2]], c[3])
        };
        let i = stops.partition_point(|s| s.offset <= t);
        match (i.checked_sub(1).and_then(|i| stops.get(i)), stops.get(i)) {
            (Some(a), Some(b)) => super::raster::mix(px(a), px(b), (t - a.offset) / (b.offset - a.offset).max(1e-6)),
            (Some(a), None) => px(a),
            (None, Some(b)) => px(b),
            _ => [0.0; 4],
        }
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, t: Transform) {
        let m = Mat([[t.xx, t.xy, t.dx], [t.yx, t.yy, t.dy], [0.0, 0.0, 1.0]]);
        self.at.push(self.now().after(m));
    }

    fn pop_transform(&mut self) {
        if self.at.len() > 1 {
            self.at.pop();
        }
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        let mut pen = Pen(vec![]);
        if let Some(g) = self.font.outline_glyphs().get(glyph) {
            let _ = g.draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen);
        }
        self.clip(&pen.0);
    }

    fn push_clip_box(&mut self, b: BoundingBox) {
        self.clip(&super::raster::rect(b.x_min, b.y_min, b.x_max - b.x_min, b.y_max - b.y_min, 0.0));
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        let (w, h) = self.size;
        let whole;
        let mask = match self.clips.last() {
            Some(m) => m,
            None => {
                whole = Mask { x: 0, y: 0, w, h, a: vec![1.0; w * h] };
                &whole
            }
        };
        let Some(back) = self.now().inverse() else { return };
        let mut out = Frame::new(w, h);
        for y in 0..mask.h {
            for x in 0..mask.w {
                let a = mask.a[y * mask.w + x];
                if a <= 0.0 {
                    continue;
                }
                let (px, py) = (mask.x + x as i32, mask.y + y as i32);
                let p = back.at([px as f32 + 0.5, py as f32 + 0.5]);
                let c = match &brush {
                    Brush::Solid { palette_index, alpha } => {
                        let c = self.color(*palette_index, *alpha);
                        vv_frame::premultiply([c[0], c[1], c[2]], c[3])
                    }
                    Brush::LinearGradient { p0, p1, color_stops, extend } => {
                        let d = [p1.x - p0.x, p1.y - p0.y];
                        let t = ((p[0] - p0.x) * d[0] + (p[1] - p0.y) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9);
                        self.ramp(color_stops, *extend, t)
                    }
                    Brush::RadialGradient { c0, r0, c1, r1, color_stops, extend } => match cone(p, [c0.x, c0.y], *r0, [c1.x, c1.y], *r1) {
                        Some(t) => self.ramp(color_stops, *extend, t),
                        None => [0.0; 4],
                    },
                    Brush::SweepGradient { c0, start_angle, end_angle, color_stops, extend } => {
                        let a = (-(p[1] - c0.y)).atan2(p[0] - c0.x).to_degrees().rem_euclid(360.0);
                        self.ramp(color_stops, *extend, (a - start_angle) / (end_angle - start_angle).abs().max(1e-6))
                    }
                };
                let i = py as usize * w + px as usize;
                out.pixels_mut()[i] = c.map(|v| v * a);
            }
        }
        self.layers.last_mut().unwrap().0.over(&out);
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers.push((Frame::new(self.size.0, self.size.1), mode));
    }

    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let (top, mode) = self.layers.pop().unwrap();
        let below = &mut self.layers.last_mut().unwrap().0;
        for (d, s) in below.pixels_mut().iter_mut().zip(top.pixels()) {
            *d = composite(*s, *d, mode);
        }
    }
}

/// The largest offset along a radial gradient whose circle passes through a point.
fn cone(p: [f32; 2], c0: [f32; 2], r0: f32, c1: [f32; 2], r1: f32) -> Option<f32> {
    let (dx, dy, dr) = (c1[0] - c0[0], c1[1] - c0[1], r1 - r0);
    let (px, py) = (p[0] - c0[0], p[1] - c0[1]);
    let a = dx * dx + dy * dy - dr * dr;
    let b = px * dx + py * dy + r0 * dr;
    let c = px * px + py * py - r0 * r0;
    let ok = |t: f32| (r0 + t * dr >= 0.0).then_some(t);
    if a.abs() < 1e-6 {
        return if b.abs() < 1e-9 { None } else { ok(0.5 * c / b) };
    }
    let q = b * b - a * c;
    if q < 0.0 {
        return None;
    }
    let s = q.sqrt();
    let (t0, t1) = ((b + s) / a, (b - s) / a);
    ok(t0.max(t1)).or_else(|| ok(t0.min(t1)))
}

fn composite(s: Px, d: Px, mode: CompositeMode) -> Px {
    use CompositeMode as M;
    let mixed = |fs: f32, fd: f32| std::array::from_fn(|i| s[i] * fs + d[i] * fd);
    let blended = |f: fn(f32, f32) -> f32| -> Px {
        let (cs, cd) = (vv_frame::straight(s), vv_frame::straight(d));
        let mut o = [0.0; 4];
        for i in 0..3 {
            o[i] = s[i] * (1.0 - d[3]) + d[i] * (1.0 - s[3]) + s[3] * d[3] * f(cs[i], cd[i]);
        }
        o[3] = s[3] + d[3] - s[3] * d[3];
        o
    };
    match mode {
        M::Clear => [0.0; 4],
        M::Src => s,
        M::Dest => d,
        M::DestOver => mixed(1.0 - d[3], 1.0),
        M::SrcIn => mixed(d[3], 0.0),
        M::DestIn => mixed(0.0, s[3]),
        M::SrcOut => mixed(1.0 - d[3], 0.0),
        M::DestOut => mixed(0.0, 1.0 - s[3]),
        M::SrcAtop => mixed(d[3], 1.0 - s[3]),
        M::DestAtop => mixed(1.0 - d[3], s[3]),
        M::Xor => mixed(1.0 - d[3], 1.0 - s[3]),
        M::Plus => mixed(1.0, 1.0).map(|v: f32| v.min(1.0)),
        M::Multiply => blended(|a, b| a * b),
        M::Screen => blended(|a, b| a + b - a * b),
        M::Darken => blended(f32::min),
        M::Lighten => blended(f32::max),
        M::Overlay => blended(|a, b| if b <= 0.5 { 2.0 * a * b } else { 1.0 - 2.0 * (1.0 - a) * (1.0 - b) }),
        M::HardLight => blended(|a, b| if a <= 0.5 { 2.0 * a * b } else { 1.0 - 2.0 * (1.0 - a) * (1.0 - b) }),
        M::SoftLight => blended(|a, b| b + (2.0 * a - 1.0) * (if a <= 0.5 { b - b * b } else { b.sqrt() - b })),
        M::Difference => blended(|a, b| (a - b).abs()),
        M::Exclusion => blended(|a, b| a + b - 2.0 * a * b),
        _ => mixed(1.0, 1.0 - s[3]),
    }
}
