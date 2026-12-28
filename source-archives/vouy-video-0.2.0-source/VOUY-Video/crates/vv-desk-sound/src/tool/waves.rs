//! The wave of a clip as it is heard, with its level and its fades. The sums are those of the timeline, so a clip looks
//! the same in both places.

use gpui::{Bounds, Hsla, Pixels, Window, fill};
use vv_core::Rate;
use vv_core::model::Clip;

use crate::draw::area;
use crate::waves::{Steps, strength};

/// Half the height a loudness is drawn with. The root shows quiet speech without hiding how loud parts differ.
pub fn half_of(amplitude: f32, tall: f32) -> f32 {
    ((amplitude.clamp(0., 1.).sqrt() * tall).round() / 2.).max(0.5)
}

/// The wave of a clip whose whole place is `room`, as far as `seen` goes. `later` is where in what it sounds from it
/// begins, in seconds.
#[allow(clippy::too_many_arguments)]
pub fn paint(s: &Steps, c: &Clip, later: f64, rate: Rate, ppf: f64, room: Bounds<Pixels>, seen: (f32, f32), color: Hsla, window: &mut Window) {
    let (left, wide): (f32, f32) = (room.left().into(), room.size.width.into());
    let (map, per, strength) = (c.time_map(rate), s.of.per_second as f64, strength(c, rate.fps()));
    let place = |x: f32| (map.at(x as f64 / ppf) + later) * per;
    let mut runs = Runs::new(room, color);
    let mut x = (seen.0 - left).max(0.).floor();
    let to = (seen.1 - left).min(wide);
    let mut a = place(x);
    while x < to {
        let b = place(x + 1.);
        if let Some(p) = s.loudest(a.min(b), a.max(b).max(a.min(b) + 0.01)) {
            runs.add(x, p * strength(x as f64 / ppf), window);
        }
        a = b;
        x += 1.;
    }
    runs.end(window);
}

/// The wave of a whole file, for a row in a list.
pub fn small(s: &Steps, room: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let wide = f32::from(room.size.width).floor() as usize;
    let each = s.of.values.len() as f64 / wide.max(1) as f64;
    let mut runs = Runs::new(room, color);
    for x in 0..wide {
        if let Some(p) = s.loudest(x as f64 * each, (x + 1) as f64 * each) {
            runs.add(x as f32, p, window);
        }
    }
    runs.end(window);
}

/// Columns of a wave. Neighbours of the same height become one rectangle.
struct Runs {
    left: f32,
    mid: f32,
    tall: f32,
    color: Hsla,
    now: Option<(f32, f32, f32)>,
}

impl Runs {
    fn new(room: Bounds<Pixels>, color: Hsla) -> Self {
        let tall: f32 = room.size.height.into();
        Self { left: room.left().into(), mid: f32::from(room.top()) + tall / 2., tall, color, now: None }
    }

    fn add(&mut self, x: f32, amplitude: f32, window: &mut Window) {
        let h = half_of(amplitude, self.tall);
        match &mut self.now {
            Some((_, to, tall)) if *tall == h && *to == x => *to = x + 1.,
            _ => {
                self.end(window);
                self.now = Some((x, x + 1., h));
            }
        }
    }

    fn end(&mut self, window: &mut Window) {
        if let Some((from, to, h)) = self.now.take() {
            window.paint_quad(fill(area(self.left + from, self.mid - h, to - from, h * 2.), self.color));
        }
    }
}
