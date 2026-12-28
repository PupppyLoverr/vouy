//! The one frame of the window: where every region is, as section 3 of `docs/design.md` works it out.
//!
//! [`regions`] is a pure function of the window, the shape of the film and a little state. The frame crate places
//! the regions by it, and a region that needs a rectangle (the picture, the two frames of a trim, the time row)
//! reads what was worked out last with [`now`].

use gpui::{App, Global};

use crate::state::Workspace;
use crate::theme::{SizeChoice, Sizes};

/// The button that brings a closed side back, with its air.
pub const CLOSED: f32 = 36.;
/// That button alone.
pub const CLOSED_BUTTON: f32 = 28.;
/// The picture never gets lower than this.
pub const PICTURE_LEAST: f32 = 200.;
/// A tool needs this much width. Beside a tall picture there is often less.
pub const TOOL_LEAST: f32 = 800.;

/// A rectangle in pixels of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// What the frame depends on besides the window and the film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameState {
    /// The height the person gave the timeline. `None` is its resting height.
    pub timeline: Option<f32>,
    pub left: bool,
    pub right: bool,
    /// Two frames are shown, as in a trim.
    pub two: bool,
    /// A tool stands in the place of the timeline.
    pub tool: bool,
    /// The setting "Size".
    pub size: SizeChoice,
}

impl Default for FrameState {
    fn default() -> Self {
        Self { timeline: None, left: true, right: true, two: false, tool: false, size: SizeChoice::ByWindow }
    }
}

/// One of the two frames of a trim, with the two lines above it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TwoFrame {
    pub name: Rect,
    pub source: Rect,
    pub frame: Rect,
}

/// Every rectangle of the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Regions {
    /// The small set of sizes is in use.
    pub small: bool,
    /// The film is taller than wide, so the timeline stands beside the picture (3.12). Not while a tool is open that
    /// would have too little room there: it gets the whole width under the picture, as in any other film.
    pub tall: bool,
    pub top: Rect,
    /// The sides, where they are open.
    pub left: Option<Rect>,
    pub right: Option<Rect>,
    /// The buttons that bring closed sides back.
    pub open_left: Option<Rect>,
    pub open_right: Option<Rect>,
    /// The width of a side in the resting frame. It does not change with the height of the timeline.
    pub side: f32,
    pub picture_box: Rect,
    pub picture: Rect,
    pub two: Option<[TwoFrame; 2]>,
    pub time_row: Rect,
    pub strip: Rect,
    pub timeline: Rect,
    pub bottom: Rect,
    /// The height of the timeline at rest, and the most a drag can give it.
    pub timeline_rest: f32,
    pub timeline_most: f32,
}

impl Regions {
    /// Everything between the top bar and the bottom line, for a view that takes all of it.
    pub fn between(&self) -> Rect {
        Rect::new(0., self.top.h, self.top.w, self.bottom.y - self.top.h)
    }
}

/// Rounds as the design does its sums: a half goes to the even number.
fn round(x: f32) -> f32 {
    x.round_ties_even()
}

/// The frame for a window of `width` by `height` and a film whose width divided by its height is `shape`.
pub fn regions(width: f32, height: f32, shape: f32, state: &FrameState) -> Regions {
    let z = Sizes::fit(state.size, gpui::px(width), gpui::px(height));
    let n = |p: gpui::Pixels| f32::from(p);
    let (margin, gap, top, bar) = (n(z.margin), n(z.gap_side), n(z.h_top), n(z.h_bar));
    let (row, strip, pad, end) = (n(z.h_transport), n(z.h_strip), n(z.pad_picture), n(z.pad_side_end));
    let a = if shape.is_finite() && shape > 0. { shape } else { 16. / 9. };

    let most = (height - top - bar - strip - row - pad - PICTURE_LEAST).max(n(z.h_timeline_min));
    let rest = n(z.h_timeline).min(most).max(n(z.h_timeline_min));
    let mut r = Regions {
        small: z.small,
        tall: a < 1.,
        top: Rect::new(0., 0., width, top),
        bottom: Rect::new(0., height - bar, width, bar),
        timeline_rest: rest,
        timeline_most: most,
        ..Default::default()
    };
    let corner = top + pad;
    if !state.left {
        r.open_left = Some(Rect::new(margin, corner, CLOSED_BUTTON, CLOSED_BUTTON));
    }
    if !state.right {
        r.open_right = Some(Rect::new(width - margin - CLOSED_BUTTON, corner, CLOSED_BUTTON, CLOSED_BUTTON));
    }

    if r.tall && state.tool {
        let free = width - margin - n(z.w_side_min) - gap - round((height - top - bar - row - pad) * a) - gap - margin;
        r.tall = free >= TOOL_LEAST;
    }
    if r.tall {
        let side = n(z.w_side_min);
        r.side = side;
        let right_edge = if state.right { width - margin - side - gap } else { width - margin - CLOSED };
        let block_x = if state.left { margin } else { margin + CLOSED };
        let ph = height - top - bar - row - pad;
        // The left block keeps the least width of a side, whatever the shape.
        let pw = round(ph * a).min(right_edge - gap - block_x - side).max(1.);
        let ph = if pw < round(ph * a) { round(pw / a).min(ph) } else { ph };
        let time_y = height - bar - row;
        r.picture = Rect::new(right_edge - pw, time_y - ph, pw, ph);
        r.picture_box = r.picture;
        r.time_row = Rect::new(r.picture.x, time_y, pw, row);
        if state.right {
            r.right = Some(Rect::new(width - margin - side, corner, side, height - bar - end - corner));
        }
        let block_w = r.picture.x - gap - block_x;
        let lane = if state.left { n(z.h_timeline_tallfilm) } else { height - bar - corner - strip };
        r.timeline = Rect::new(block_x, height - bar - lane, block_w, lane);
        r.strip = Rect::new(block_x, r.timeline.y - strip, block_w, strip);
        if state.left {
            r.left = Some(Rect::new(block_x, corner, block_w, r.strip.y - end - corner));
        }
    } else {
        // The side comes from the resting frame alone.
        let s0 = height - top - bar - rest - strip;
        let mut pw = round((s0 - row - pad) * a);
        pw = pw.min(width - 2. * (margin + n(z.w_side_min) + gap));
        let side = n(z.w_side_max).min(round((width - pw) / 2.) - gap - margin);
        r.side = side;

        let lane = state.timeline.map_or(rest, |t| t.max(n(z.h_timeline_min)).min(most));
        let stage = height - top - bar - lane - strip;
        let from = if state.left { margin + side + gap } else { margin + CLOSED };
        let to = width - if state.right { margin + side + gap } else { margin + CLOSED };
        let time_y = top + stage - row;
        r.picture_box = Rect::new(from, corner, to - from, stage - row - pad);
        r.time_row = Rect::new(from, time_y, to - from, row);
        r.strip = Rect::new(0., top + stage, width, strip);
        r.timeline = Rect::new(0., top + stage + strip, width, lane);
        let (mut w, mut h) = (round(r.picture_box.h * a), r.picture_box.h);
        if w > r.picture_box.w {
            w = r.picture_box.w;
            h = round(w / a);
        }
        r.picture = Rect::new(from + round((r.picture_box.w - w) / 2.), time_y - h, w, h);
        let side_h = r.strip.y - end - corner;
        if state.left {
            r.left = Some(Rect::new(margin, corner, side, side_h));
        }
        if state.right {
            r.right = Some(Rect::new(width - margin - side, corner, side, side_h));
        }
    }

    if state.two {
        let (gap_two, label, foot) = (n(z.gap_two), n(z.h_two_label), n(z.h_two_foot));
        let b = r.picture_box;
        let mut w = ((b.w - gap_two) / 2.).floor();
        let mut h = round(w / a);
        let room = b.h - label - foot;
        if h > room {
            h = room;
            w = round(h * a);
        }
        let x = b.x + round((b.w - (2. * w + gap_two)) / 2.);
        let y = r.time_row.y - h;
        let one = |x: f32| TwoFrame { name: Rect::new(x, y - foot - label, w, label), source: Rect::new(x, y - foot, w, foot), frame: Rect::new(x, y, w, h) };
        r.two = Some([one(x), one(x + w + gap_two)]);
    }
    r
}

struct Now(Regions);

impl Global for Now {}

/// The frame as it was placed last. A region reads its own rectangle here.
pub fn now(cx: &App) -> Regions {
    cx.try_global::<Now>().map(|n| n.0).unwrap_or_default()
}

/// The frame says where everything is. True when something moved.
pub fn publish(r: Regions, cx: &mut App) -> bool {
    if cx.try_global::<Now>().is_some_and(|n| n.0 == r) {
        return false;
    }
    cx.set_global(Now(r));
    true
}

/// The old views the one frame gives a place to, by the ids their regions registered them with. A line goes with its
/// view.
pub const PLACED: &[&str] = &[
    "connections",
    "monitor",
    "timeline",
];

/// The views the frame places.
pub struct Places;

impl Places {
    pub fn has(&self, id: &str) -> bool {
        PLACED.contains(&id)
    }

    pub fn panels(&self) -> Vec<&'static str> {
        PLACED.to_vec()
    }
}

// NEXT: goes when `registry.rs` and the test of `vv-desktop` ask for `PLACED` and no longer by workspace.
pub fn defaults(_: Workspace) -> Places {
    Places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_places_every_old_view() {
        assert!(PLACED.windows(2).all(|two| two[0] < two[1]), "each once, by the alphabet");
        assert!(defaults(Workspace::Colour).has("monitor") && !defaults(Workspace::Edit).has("nowhere"));
    }
}
