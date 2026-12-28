//! Transitions between two full-size pictures.

mod basic;
mod cinema;
mod digital;
pub(crate) mod kit;
mod light;
mod motion;
mod shapes;
pub(crate) mod simd;
mod solid;

use crate::Params;
use kit::Aff;
use vv_frame::Frame;

pub struct TransitionContext<'a> {
    pub params: Params<'a>,
    pub scale: f32,
    pub fps: f64,
    /// Length of the transition in frames.
    pub duration: f64,
    pub seed: u32,
    pub draft: bool,
}

impl TransitionContext<'_> {
    fn dir(&self) -> Dir {
        match self.params.text("direction").as_str() {
            "right" => Dir::Right,
            "up" => Dir::Up,
            "down" => Dir::Down,
            _ => Dir::Left,
        }
    }

    /// Part of the whole move covered while the shutter is open, for a blur setting where 1 is a normal film shutter.
    /// Very long transitions keep some blur, because the blur is part of the look.
    fn shutter(&self, t: f32, blur: f32) -> f32 {
        kit::speed(t) / (self.duration as f32).clamp(4.0, 16.0) * 0.5 * blur
    }

    /// Frames since the transition began.
    fn elapsed(&self, t: f32) -> f32 {
        t * self.duration.clamp(1.0, 1e5) as f32
    }
}

/// The way the pictures move on screen. The next picture comes from the opposite side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    fn vertical(self) -> bool {
        matches!(self, Dir::Up | Dir::Down)
    }

    /// True when the strip runs against the pixel order.
    fn flipped(self) -> bool {
        matches!(self, Dir::Right | Dir::Down)
    }

    /// Unit vector of the movement on screen.
    fn vector(self) -> [f32; 2] {
        match self {
            Dir::Left => [-1.0, 0.0],
            Dir::Right => [1.0, 0.0],
            Dir::Up => [0.0, -1.0],
            Dir::Down => [0.0, 1.0],
        }
    }
}

/// Mixes `from` into `to`. `t` runs from 0 to 1 after easing. Both pictures have the same size and may be transparent.
/// Unknown kinds fall back to a cross dissolve.
///
/// At 0 the result is `from` and at 1 it is `to`, to the last bit. Moves such as push and spin follow eases that swing past the ends;
/// the other kinds hold there.
pub fn apply(kind: &str, from: &Frame, to: &Frame, t: f32, cx: &TransitionContext) -> Frame {
    let t = if t.is_finite() { t } else { 0.0 };
    let swings = matches!(kind, "push" | "slide" | "whip" | "zoom_in" | "zoom_out" | "spin" | "roll");
    let t = if swings { t.clamp(-0.4, 1.4) } else { t.clamp(0.0, 1.0) };
    if t == 0.0 {
        return from.clone();
    }
    let sized;
    let to = if to.size() == from.size() {
        to
    } else {
        sized = to.resized(from.width(), from.height());
        &sized
    };
    if t == 1.0 {
        return to.clone();
    }
    match kind {
        "dip_to_color" => basic::dip(from, to, t, cx),
        "additive_dissolve" => basic::additive(from, to, t),
        "blur_dissolve" => basic::blur(from, to, t, cx),
        "luma_fade" => basic::luma(from, to, t, cx),
        "push" => motion::push(from, to, t, cx),
        "slide" => motion::slide(from, to, t, cx),
        "whip" => motion::whip(from, to, t, cx),
        "zoom_in" => motion::zoom(from, to, t, cx, true),
        "zoom_out" => motion::zoom(from, to, t, cx, false),
        "spin" => motion::spin(from, to, t, cx),
        "roll" => motion::roll(from, to, t, cx),
        "elastic" => motion::elastic(from, to, t, cx),
        "shake_cut" => motion::shake(from, to, t, cx),
        "cube" => solid::cube(from, to, t, cx),
        "flip" => solid::flip(from, to, t, cx),
        "fold" => solid::fold(from, to, t, cx),
        "page_curl" => solid::page_curl(from, to, t, cx),
        "wipe" => shapes::wipe(from, to, t, cx),
        "circle" => shapes::circle(from, to, t, cx),
        "diamond" => shapes::diamond(from, to, t, cx),
        "clock" => shapes::clock(from, to, t, cx),
        "blinds" => shapes::blinds(from, to, t, cx),
        "checker" => shapes::checker(from, to, t, cx),
        "split" => shapes::split(from, to, t, cx),
        "shape_blocks" => shapes::blocks(from, to, t, cx),
        "ink" => cinema::ink(from, to, t, cx),
        "burn" => cinema::burn(from, to, t, cx),
        "defocus" => cinema::defocus(from, to, t, cx),
        "ripple" => cinema::ripple(from, to, t, cx),
        "morph" => crate::flow::morph(from, to, t, cx.draft),
        "light_leak" => light::leak(from, to, t, cx),
        "flash" => light::flash(from, to, t, cx),
        "lens_flare" => light::flare(from, to, t, cx),
        "glitch" => digital::glitch(from, to, t, cx),
        "pixelate" => digital::pixelate(from, to, t, cx),
        "rgb_split" => digital::split(from, to, t, cx),
        "static" => digital::noise_burst(from, to, t, cx),
        "data_mosh" => digital::smear(from, to, t, cx),
        _ => basic::dissolve(from, to, t),
    }
}
