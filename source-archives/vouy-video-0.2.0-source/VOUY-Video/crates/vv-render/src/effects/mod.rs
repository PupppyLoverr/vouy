//! Picture effects. Each one takes a layer and gives back a layer of the same size.

mod blur;
mod color;
mod distort;
mod globe;
mod key;
mod light;
mod matte;
mod repair;
mod retro;
mod simd;
mod style;
mod time;
mod util;

use crate::{Params, Sources};
pub use color::{Match, match_data};
use simd::V;
use std::sync::Arc;
use vv_core::MediaItem;
use vv_frame::Frame;

/// What an effect can see besides its own settings.
pub struct EffectContext<'a> {
    pub params: Params<'a>,
    /// Output pixels per sequence pixel. Multiply every pixel setting by this.
    pub scale: f32,
    /// Seconds since the clip began, or since the beginning of the clip that it was cut off.
    pub seconds: f64,
    /// Clip frame. May be fractional for motion blur samples.
    pub frame: f64,
    pub fps: f64,
    /// A stable number for this clip, for noise.
    pub seed: u32,
    pub hdr: bool,
    pub draft: bool,
    /// Extra pixels added around the layer, from `margin`. The real picture starts here.
    pub margin: usize,
    pub sources: &'a dyn Sources,
    /// The media behind the clip and the source second shown, when there is one.
    pub media: Option<(&'a MediaItem, f64)>,
    /// The input of this effect at another clip frame. None outside the clip.
    pub other: &'a (dyn Fn(f64) -> Option<Arc<Frame>> + Sync),
    /// Everything already drawn below this layer, the size of the layer. Adjustment clips get it as their input.
    pub backdrop: Option<&'a Frame>,
}

/// How much of the effect shows, 0 to 1.
fn strength(cx: &EffectContext) -> f32 {
    if cx.params.def.param("mix").is_some() { (cx.params.num("mix") / 100.0).clamp(0.0, 1.0) } else { 1.0 }
}

/// Runs one effect. Unknown kinds return the input unchanged. The `mix` param is applied here.
pub fn apply(kind: &str, input: Frame, cx: &EffectContext) -> Frame {
    let k = strength(cx);
    if k <= 0.0 {
        return input;
    }
    if color::is_grade(kind) {
        return match color::step(kind, cx, k) {
            Some(s) => color::run(&[s], input),
            None => input,
        };
    }
    let before = (k < 1.0).then(|| input.clone());
    let m = cx.margin;
    let mut out = if m > 0 && fills(kind) && input.width() > 2 * m && input.height() > 2 * m && empty_margin(&input, m) {
        // Edges that repeat or mirror are the edges of the picture, not of the empty border around it.
        let (w, h) = (input.width() - 2 * m, input.height() - 2 * m);
        let mut inner = Frame::raw(w, h);
        inner.rows_mut().for_each(|(y, r)| r.copy_from_slice(&input.row(y + m)[m..m + w]));
        let done = run(kind, inner, &EffectContext { margin: 0, backdrop: None, ..*cx });
        let mut out = input;
        out.rows_mut().for_each(|(y, r)| {
            if y >= m && y < m + h {
                r[m..m + w].copy_from_slice(done.row(y - m));
            }
        });
        out
    } else {
        run(kind, input, cx)
    };
    if let Some(b) = before {
        out.rows_mut().for_each(|(y, r)| r.iter_mut().zip(b.row(y)).for_each(|(o, b)| *o = V::of(b).mix(V::of(o), k).px()));
    }
    out
}

/// Runs several effects in order. Neighbouring colour effects share one pass over the picture, which is much faster than one each.
pub fn apply_all(stack: &[(&str, EffectContext)], mut frame: Frame) -> Frame {
    let mut grades = vec![];
    for (kind, cx) in stack {
        if color::is_grade(kind) {
            let k = strength(cx);
            if k > 0.0 {
                grades.extend(color::step(kind, cx, k));
            }
            continue;
        }
        frame = apply(kind, color::run(&grades, frame), cx);
        grades.clear();
    }
    color::run(&grades, frame)
}

/// Effects that only change each pixel's colour. A run of them can go to `apply_all`.
pub fn is_color(kind: &str) -> bool {
    color::is_grade(kind)
}

use rayon::iter::ParallelIterator;

fn run(kind: &str, f: Frame, cx: &EffectContext) -> Frame {
    match kind {
        "gaussian_blur" => blur::gaussian(f, cx),
        "directional_blur" => blur::directional(f, cx),
        "radial_blur" => blur::radial(f, cx),
        "lens_blur" => blur::lens(f, cx),
        "tilt_shift" => blur::tilt_shift(f, cx),
        "sharpen" => blur::sharpen(f, cx),
        "denoise" => repair::denoise(f, cx),
        "stabilize" => repair::stabilize(f, cx),
        "deflicker" => repair::deflicker(f, cx),
        "lens_correct" => distort::lens_correct(f, cx),
        "globe" => globe::globe(f, cx),
        "glow" => light::glow(f, cx),
        "light_rays" => light::light_rays(f, cx),
        "lens_flare" => light::lens_flare(f, cx),
        "light_leak" => light::light_leak(f, cx),
        "vignette" => light::vignette(f, cx),
        "fog" => light::fog(f, cx),
        "spotlight" => light::spotlight(f, cx),
        "drop_shadow" => style::drop_shadow(f, cx),
        "outline" => style::outline(f, cx),
        "film_grain" => retro::film_grain(f, cx),
        "old_film" => retro::old_film(f, cx),
        "vhs" => retro::vhs(f, cx),
        "crt" => retro::crt(f, cx),
        "halftone" => style::halftone(f, cx),
        "pixelate" => style::pixelate(f, cx),
        "edges" => style::edges(f, cx),
        "cartoon" => style::cartoon(f, cx),
        "emboss" => style::emboss(f, cx),
        "ascii" => style::ascii(f, cx),
        "repeat" => style::repeat(f, cx),
        "reflection" => style::reflection(f, cx),
        "glitch" => distort::glitch(f, cx),
        "chromatic" => distort::chromatic(f, cx),
        "wave" => distort::wave(f, cx),
        "ripple" => distort::ripple(f, cx),
        "turbulence" => distort::turbulence(f, cx),
        "heat_haze" => distort::heat_haze(f, cx),
        "bulge" => distort::bulge(f, cx),
        "twirl" => distort::twirl(f, cx),
        "fisheye" => distort::fisheye(f, cx),
        "kaleidoscope" => distort::kaleidoscope(f, cx),
        "mirror" => distort::mirror(f, cx),
        "corner_pin" => distort::corner_pin(f, cx),
        "shake" => distort::shake(f, cx),
        "punch_zoom" => distort::punch_zoom(f, cx),
        "chroma_key" => key::chroma_key(f, cx),
        "luma_key" => key::luma_key(f, cx),
        "difference_key" => key::difference_key(f, cx),
        "remove_background" => key::remove_background(f, cx),
        "matte_choke" => key::matte_choke(f, cx),
        "echo" => time::echo(f, cx),
        "strobe" => time::strobe(f, cx),
        "posterize_time" => time::posterize_time(f, cx),
        _ => f,
    }
}

/// Effects that treat the picture as a filled rectangle and never draw outside it.
fn fills(kind: &str) -> bool {
    !matches!(
        kind,
        "gaussian_blur"
            | "drop_shadow"
            | "outline"
            | "glow"
            | "light_rays"
            | "lens_flare"
            | "reflection"
            | "corner_pin"
            | "matte_choke"
            | "echo"
            | "strobe"
            | "posterize_time"
            | "denoise"
            | "deflicker"
            | "difference_key"
            | "remove_background"
    )
}

/// True when nothing has been drawn in the border yet.
fn empty_margin(f: &Frame, m: usize) -> bool {
    let (w, h) = f.size();
    let clear = |r: &[vv_frame::Px]| r.iter().all(|p| p[3] <= 0.0);
    // The rows and columns next to the picture tell enough: effects spread outward from it.
    if m == 0 || w <= 2 * m || h <= 2 * m {
        return true;
    }
    clear(f.row(m - 1)) && clear(f.row(h - m)) && (m..h - m).all(|y| f.at(m - 1, y)[3] <= 0.0 && f.at(w - m, y)[3] <= 0.0)
}

/// How far an effect can draw outside the layer, in sequence pixels.
pub fn margin(kind: &str, params: &Params) -> f32 {
    let n = |k: &str| params.num(k).max(0.0);
    match kind {
        "gaussian_blur" if !params.bool("repeat_edges") => n("radius") * 1.5,
        "drop_shadow" if params.color("color")[3] > 0.0 => n("distance") + n("blur") * 1.5 + 1.0,
        "outline" if params.color("color")[3] > 0.0 => n("width") + 1.0,
        "glow" if n("intensity") > 0.0 => n("radius") * 1.6,
        "matte_choke" => (-params.num("amount")).max(0.0) + n("feather") + 1.0,
        // The height of the layer is not known here. A 1080 line picture is assumed.
        "reflection" if n("opacity") > 0.0 => n("gap") + n("length") * 1080.0,
        "corner_pin" => {
            let out =
                ["top_left", "top_right", "bottom_right", "bottom_left"].iter().flat_map(|k| params.point(k)).map(|v| (-v).max(v - 1.0)).fold(0.0, f32::max);
            if out > 0.0 { (out * 1920.0 + 1.0).min(1024.0) } else { 0.0 }
        }
        _ => 0.0,
    }
}

/// How far a blur carries a layer past the edge that a mask gave it, in layer units.
/// A whole picture needs none of this: there the edge pixels repeat.
pub fn spread(kind: &str, params: &Params) -> f32 {
    let n = |k: &str| params.num(k).max(0.0);
    match kind {
        "gaussian_blur" => n("radius") * 1.5,
        "lens_blur" => n("radius") + 1.0,
        "directional_blur" => n("length") * 0.5 + 1.0,
        // Half of the widest streak in a 1080 line picture.
        "radial_blur" if params.text("style") == "spin" => (n("amount").to_radians() * 0.5).min(1.0) * 1100.0,
        "radial_blur" => (n("amount") / 200.0).min(1.0) * 1100.0,
        _ => 0.0,
    }
}

/// Effects that need other frames are skipped when `draft` is on.
pub fn needs_time(kind: &str) -> bool {
    matches!(kind, "echo" | "denoise" | "deflicker" | "posterize_time")
}
