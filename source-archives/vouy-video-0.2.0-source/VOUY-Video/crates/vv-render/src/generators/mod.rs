//! Drawn content: titles, shapes, backgrounds, particles, charts.

mod backgrounds;
mod devices;
mod hud;
mod particles;
mod shapes;
mod splat;
mod titles;

use crate::text::raster::Mat;
use crate::{Params, Sources};
use vv_core::{Id, Project, Word};
use vv_frame::Frame;

pub struct GeneratorContext<'a> {
    pub params: Params<'a>,
    /// Output pixels per sequence pixel.
    pub scale: f32,
    /// Like `frame`, but goes on after a cut.
    pub seconds: f64,
    /// Frame of the clip.
    pub frame: f64,
    pub fps: f64,
    /// Clip length in frames, for animating out.
    pub duration: f64,
    pub seed: u32,
    pub draft: bool,
    pub sources: &'a dyn Sources,
    pub project: &'a Project,
    pub sequence: Id,
    pub sequence_seconds: f64,
    /// Word timing for captions, in clip seconds.
    pub words: &'a [Word],
}

/// Draws a generator on a transparent picture the size of the sequence times `scale`.
/// Shapes and text sit around the centre; the clip transform moves them.
pub fn draw(kind: &str, width: usize, height: usize, cx: &GeneratorContext) -> Frame {
    let c = Canvas::new(cx, width, height);
    match kind {
        "title" | "counter" | "caption" => titles::draw(kind, &c),
        "solid" => backgrounds::solid(&c),
        "gradient" => backgrounds::gradient(&c),
        "mesh" => backgrounds::mesh(&c),
        "noise" => backgrounds::noise(&c),
        "grid" => backgrounds::grid(&c),
        "starfield" => backgrounds::starfield(&c),
        "rectangle" | "ellipse" | "polygon" | "line" | "path" | "rays" => shapes::draw(kind, &c),
        "particles" => particles::draw(&c),
        "chart" => hud::chart(&c),
        "progress" => hud::progress(&c),
        "waveform" => hud::waveform(&c),
        "frame" => devices::draw(&c),
        _ => Frame::new(width, height),
    }
}

/// The box that text or a shape fills, in sequence pixels from the centre as x, y, width, height. None fills the frame.
pub fn bounds(kind: &str, cx: &GeneratorContext, width: f64, height: f64) -> Option<[f64; 4]> {
    let k = cx.scale.max(1e-4) as f64;
    let c = Canvas::new(cx, (width * k).round() as usize, (height * k).round() as usize);
    let b = match kind {
        "title" | "counter" | "caption" => titles::bounds(kind, &c),
        "rectangle" | "ellipse" | "polygon" | "line" | "path" => shapes::bounds(kind, &c),
        "chart" | "progress" | "waveform" | "frame" => {
            let s = if kind == "frame" { devices::size(&c) } else { c.size("size") };
            Some([-s[0] * 0.5, -s[1] * 0.5, s[0] * 0.5, s[1] * 0.5])
        }
        _ => None,
    }?;
    Some([b[0] as f64, b[1] as f64, (b[2] - b[0]) as f64, (b[3] - b[1]) as f64])
}

/// The empty area inside a device frame, as x, y, width, height in sequence pixels from the centre, and its corner radius.
/// A clip placed here sits behind the glass.
pub fn frame_screen(cx: &GeneratorContext) -> ([f64; 4], f64) {
    let ([x0, y0, x1, y1], r) = devices::screen(&Canvas::new(cx, 1, 1));
    ([x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64], r as f64)
}

/// Reads settings and turns sequence pixels into output pixels.
pub(crate) struct Canvas<'a> {
    pub cx: &'a GeneratorContext<'a>,
    pub w: usize,
    pub h: usize,
    /// Output pixels per sequence pixel.
    pub k: f32,
    pub mid: [f32; 2],
    hdr: bool,
}

impl<'a> Canvas<'a> {
    fn new(cx: &'a GeneratorContext<'a>, w: usize, h: usize) -> Self {
        let hdr = cx.project.sequence(cx.sequence).is_some_and(|s| s.settings.color != vv_core::ColorMode::Rec709);
        Canvas { cx, w: w.max(1), h: h.max(1), k: cx.scale.max(1e-4), mid: [w.max(1) as f32 * 0.5, h.max(1) as f32 * 0.5], hdr }
    }

    pub fn blank(&self) -> Frame {
        Frame::new(self.w, self.h)
    }

    pub fn num(&self, key: &str) -> f32 {
        self.cx.params.num(key)
    }

    pub fn text(&self, key: &str) -> String {
        self.cx.params.text(key)
    }

    pub fn point(&self, key: &str) -> [f32; 2] {
        self.cx.params.point(key)
    }

    pub fn size(&self, key: &str) -> [f32; 2] {
        self.point(key).map(|v| v.abs().max(0.5))
    }

    /// Every clip has its own pattern, unless somebody picked one: a chosen seed looks the same in every clip.
    pub fn seed(&self) -> u32 {
        let own = if self.cx.params.map.contains_key("seed") { 1 } else { self.cx.seed };
        own.wrapping_mul(7919).wrapping_add((self.num("seed") * 16.0) as u32)
    }

    /// A setting's colour in the values of the sequence. Settings are Rec.709, HDR sequences are Rec.2020.
    pub fn color(&self, key: &str) -> [f32; 4] {
        self.fit(self.cx.params.color(key))
    }

    pub fn fit(&self, c: [f32; 4]) -> [f32; 4] {
        if !self.hdr {
            return c;
        }
        use vv_frame::color::{REC709_TO_REC2020, from_linear, mul, to_linear};
        let o = mul(&REC709_TO_REC2020, [c[0], c[1], c[2]].map(to_linear)).map(from_linear);
        [o[0], o[1], o[2], c[3]]
    }

    /// Whether the user has changed a setting from its default.
    pub fn is_set(&self, key: &str) -> bool {
        match self.cx.params.map.get(key) {
            Some(p) => p.animated() || self.cx.params.def.param(key).is_some_and(|d| d.default_value() != p.value),
            None => false,
        }
    }

    /// Sequence pixels from the centre to output pixels.
    pub fn place(&self) -> Mat {
        Mat::shift(self.mid[0], self.mid[1]).after(Mat::scale(self.k, self.k))
    }
}
