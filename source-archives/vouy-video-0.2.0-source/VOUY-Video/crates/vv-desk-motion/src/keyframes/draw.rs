//! Painting the rows and the curves, and finding what is under the pointer in them.

use gpui::{App, Bounds, ContentMask, Context, Hsla, Pixels, Point, Window, fill, point, px, size};
use vv_core::registry::ParamDef;
use vv_core::{Clip, Command, Ease, Id, Key, Value};

use super::curves::{Stretch, ends, extent, in_step, leading, part, with_part};
use super::fields::measure;
use super::keys::{self, KeyId, Line};
use super::view::{Axis, EDGE, Mark, LINE, area, line, mark, mark_of, nice_step, range, ruler, wide, write};
use super::work::{Work, work};
use super::{Doing, Drag, Keyframes, chosen, layer, lead};
use crate::state::{app, transport};
use crate::theme::{BW, BW_SEL, R_CLIP, R_SEL, Sizes, Theme};
use crate::ui::{show_number, with_unit};

/// How wide and high the grips are at the ends of the chosen keyframes.
const GRIP: (f32, f32) = (7., 11.);

/// What is under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    /// Keyframes that lie at one place. On a curve also the number that is drawn there.
    Keys {
        keys: Vec<KeyId>,
        dim: Option<usize>,
    },
    /// A handle of the stretch that begins with the keyframe at `at`.
    Handle {
        clip: Id,
        path: String,
        at: i64,
        arrives: bool,
        dim: usize,
    },
    Curve {
        clip: Id,
        path: String,
        dim: usize,
    },
    Row(usize),
    /// An end of the chosen keyframes, in the ruler.
    End { first: bool },
}

/// How much a curve stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// Not chosen: a thin line.
    Rest,
    /// Chosen beside the one that leads, or its other number.
    Beside,
    /// Its handles and its scale are shown.
    Lead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub clip: Id,
    pub path: String,
    pub dim: usize,
    pub rank: Rank,
}

/// The numbers of a setting that need a curve each. Width and height that are always equal share one.
fn curves_of(c: &Clip, path: &str) -> usize {
    let n = keys::def_of(c, path).map_or(1, keys::dims);
    let equal = path == "transform.scale" && keys::keys_of(c, path).iter().all(|k| k.v.point()[0] == k.v.point()[1]);
    if equal { 1 } else { n.min(3) }
}

/// The curves of a layer and of what was picked elsewhere, the leading one last.
pub fn curves(w: &Work, layer: Option<Id>, picked: &[(Id, String)], lead: Option<&(Id, String)>, dim: Option<usize>) -> Vec<Curve> {
    let mut all: Vec<(Id, String)> = vec![];
    if let Some(c) = layer.and_then(|id| w.find(id)) {
        all.extend(keys::animated(c).into_iter().flat_map(|g| g.2).filter(|(_, d)| keys::dims(d) > 0).map(|(p, _)| (c.id, p)));
    }
    all.extend(picked.iter().filter(|p| !all.contains(p) && w.find(p.0).is_some_and(|c| !keys::keys_of(c, &p.1).is_empty())).cloned().collect::<Vec<_>>());
    let mut out = vec![];
    for one in all {
        let Some(c) = w.find(one.0).filter(|c| !keys::ruled(c, &one.1)) else { continue };
        let n = curves_of(c, &one.1);
        let first = lead == Some(&one);
        for d in 0..n {
            let rank = match (first, picked.contains(&one)) {
                (true, _) if d == dim.unwrap_or(0).min(n - 1) => Rank::Lead,
                (true, _) | (_, true) => Rank::Beside,
                _ => Rank::Rest,
            };
            out.push(Curve { clip: one.0, path: one.1.clone(), dim: d, rank });
        }
    }
    out.sort_by_key(|c| c.rank);
    out
}

/// "Position, across", or only the name when the setting has one curve.
fn curve_name(c: &Clip, path: &str, dim: usize) -> String {
    let name = keys::name_of(c, path);
    let Some(d) = keys::def_of(c, path) else { return name };
    match (keys::dims(d), curves_of(c, path), dim) {
        (_, 1, _) => name,
        (2, _, 0) => format!("{name}, across"),
        (2, _, _) => format!("{name}, down"),
        (_, _, 0) => format!("{name}, red"),
        (_, _, 1) => format!("{name}, green"),
        _ => format!("{name}, blue"),
    }
}

/// The value of a setting with one of its numbers at a new height. With `shape`, width and height stay in step.
pub fn placed(def: &ParamDef, old: &Value, dim: usize, to: f64, shape: bool) -> Value {
    let old = super::fields::blendable(def, old.clone());
    let equal = def.key == "scale" && old.point()[0] == old.point()[1];
    if def.key == "scale" && (shape || equal) { in_step(old.point(), dim, to).into() } else { with_part(&old, dim, to) }
}

/// The dimension that leads when nobody chose one: what changes most.
fn most(c: &Clip, path: &str) -> usize {
    let list = keys::keys_of(c, path);
    let n = curves_of(c, path);
    let far = |d: usize| ends(list, d).map_or(0., |(a, b)| b - a);
    match list {
        [a, b] => leading(&a.v, &b.v, n),
        _ => (0..n).max_by(|a, b| far(*a).total_cmp(&far(*b)).then(b.cmp(a))).unwrap_or(0),
    }
}

impl Keyframes {
    pub(super) fn lead_dim(&self, cx: &App) -> Option<usize> {
        let (id, path) = lead(cx)?;
        chosen(cx).dim.or_else(|| work(cx).find(id).map(|c| most(c, &path)))
    }

    fn curves(&self, cx: &App) -> Vec<Curve> {
        curves(&work(cx), layer(cx), &chosen(cx).settings, lead(cx).as_ref(), self.lead_dim(cx))
    }

    /// The heights of one curve, in its own unit.
    fn axis_of(&self, clip: Id, path: &str, dim: usize) -> Axis {
        let known = self.ranges.iter().find(|(k, _)| k.0 == clip && k.2 == dim && k.1 == path);
        self.axis.of(known.map_or((0., 1.), |k| *k.1))
    }

    pub(super) fn resize(&mut self, b: Bounds<Pixels>, cx: &mut Context<Self>) {
        let (wide, high) = (f32::from(b.size.width), (f32::from(b.size.height) - self.ruler - LINE).max(1.));
        let new = (self.span.width - wide).abs() > 0.5;
        (self.span.width, self.axis.height) = (wide, high);
        if new && self.auto && self.drag.is_none() {
            self.fit(cx);
        }
        if self.auto {
            self.axis.whole();
        }
        if !self.graph || self.drag.is_some() {
            return;
        }
        let w = work(cx);
        let fps = if self.speed { w.seq.settings.rate.fps() } else { 1. };
        self.ranges.clear();
        for c in self.curves(cx) {
            let Some(clip) = w.find(c.clip) else { continue };
            let list = keys::keys_of(clip, &c.path);
            let Some(all) = extent(list, c.dim, self.speed).map(|(a, b)| (a * fps, b * fps)) else { continue };
            let own = if self.speed { all } else { ends(list, c.dim).unwrap_or(all) };
            self.ranges.insert((c.clip, c.path, c.dim), range(own, all));
        }
    }

    /// The place of a handle as frame of the clip and value.
    fn handle_place(&self, s: &Stretch, arrives: bool, fps: f64) -> [f64; 2] {
        let at = s.handle(arrives);
        if self.speed { [at[0], s.slope(arrives) * fps] } else { at }
    }

    /// The value of a keyframe in the graph. The graph of the speed has it where the curve leaves the keyframe.
    fn key_height(&self, list: &[Key], i: usize, dim: usize, fps: f64) -> f64 {
        if !self.speed {
            return part(&list[i].v, dim);
        }
        let (a, arrives) = if i + 1 < list.len() { (i, false) } else { (i.saturating_sub(1), true) };
        if a + 1 >= list.len() {
            return 0.;
        }
        let s = Stretch::between(&list[a], &list[a + 1], dim);
        if s.has_handles() { s.slope(arrives) * fps } else { s.speed(if arrives { s.t1 } else { s.t0 }) * fps }
    }

    /// The keyframes of a layer or a setting nearest to a place in time.
    fn near(&self, w: &Work, all: Vec<KeyId>, x: f32) -> Option<Hit> {
        let far = |k: &KeyId| w.find(k.0).map_or(f32::MAX, |c| (self.span.at((c.start + k.2) as f64) - x).abs());
        let t = all.iter().map(|k| (k.2, far(k))).filter(|(_, d)| *d <= 9.).min_by(|a, b| a.1.total_cmp(&b.1))?.0;
        Some(Hit::Keys { keys: all.into_iter().filter(|k| k.2 == t).collect(), dim: None })
    }

    /// The ends of the chosen keyframes, from the left of the lanes. They are drawn out from there.
    fn ends_at(&self, w: &Work, cx: &App) -> Option<(f32, f32)> {
        let (a, b) = keys::reach(&w.seq, &app(cx).read(cx).selection.keys)?;
        Some((self.span.at(a as f64), self.span.at(b as f64)))
    }

    /// Where the two grips begin. They stand outside, so that they can be told apart however near the ends are, but not
    /// beyond the end of the ruler.
    fn grips(&self, (a, b): (f32, f32)) -> (f32, f32) {
        (a - GRIP.0, if b <= self.span.width { b.min(self.span.width - GRIP.0) } else { b })
    }

    pub(super) fn hit(&self, x: f32, y: f32, cx: &App) -> Option<Hit> {
        let w = work(cx);
        if y < 0. {
            let (a, b) = self.ends_at(&w, cx).filter(|_| y >= -GRIP.1 - 3.).map(|e| self.grips(e))?;
            let on = |from: f32| (from - 2. ..=from + GRIP.0 + 2.).contains(&x);
            return if on(b) { Some(Hit::End { first: false }) } else { on(a).then_some(Hit::End { first: true }) };
        }
        if x < self.span.lead - EDGE - 2. {
            return None;
        }
        if !self.graph {
            let lines = self.lines(cx);
            if y > self.room(lines.len()) {
                return None;
            }
            let i = ((y + self.y) / LINE) as usize;
            let l = lines.get(i)?;
            return self.near(&w, keys::keys_under(&w.seq, l), x).or(Some(Hit::Row(i)));
        }
        if y < LINE {
            return self.near(&w, keys::keys_in(&w.seq, layer(cx)?, None), x);
        }
        let y = y - LINE;
        let fps = w.seq.settings.rate.fps();
        let curves = self.curves(cx);
        let sel = &app(cx).read(cx).selection.keys;
        let mut best: Option<(f32, Hit)> = None;
        for c in &curves {
            let Some(clip) = w.find(c.clip) else { continue };
            let (list, axis) = (keys::keys_of(clip, &c.path), self.axis_of(c.clip, &c.path, c.dim));
            // What was chosen lies on top, so it is taken first.
            let back = if c.rank == Rank::Rest { 4. } else { 0. };
            let far = |f: f64, v: f64| (self.span.at(clip.start as f64 + f) - x).hypot(axis.at(v) - y);
            let mut offer = |d: f32, hit: Hit| {
                if d <= 9. && best.as_ref().is_none_or(|b| d + back <= b.0) {
                    best = Some((d + back, hit));
                }
            };
            for (i, k) in list.iter().enumerate() {
                let d = far(k.t as f64, self.key_height(list, i, c.dim, fps));
                offer(d, Hit::Keys { keys: vec![(c.clip, c.path.clone(), k.t)], dim: Some(c.dim) });
            }
            if c.rank == Rank::Rest {
                continue;
            }
            for (at, st, arrives) in handles_of(list, c, sel) {
                let p = self.handle_place(&st, arrives, fps);
                // A handle that lies on its keyframe gives way to it.
                offer(far(p[0], p[1]) + 0.5, Hit::Handle { clip: c.clip, path: c.path.clone(), at, arrives, dim: c.dim });
            }
        }
        best.map(|b| b.1).or_else(|| {
            curves.iter().rev().find_map(|c| {
                let clip = w.find(c.clip)?;
                let (axis, f) = (self.axis_of(c.clip, &c.path, c.dim), self.span.frame(x) - clip.start as f64);
                // Beside a steep part the way to the curve is short across, not up.
                let v = |by: f64| axis.at(self.curve_height(keys::keys_of(clip, &c.path), c.dim, f + by / self.span.ppf, fps));
                let (a, b, m) = (v(-4.), v(4.), v(0.));
                (a.min(b).min(m) - 5. <= y && y <= a.max(b).max(m) + 5.).then(|| Hit::Curve { clip: c.clip, path: c.path.clone(), dim: c.dim })
            })
        })
    }

    fn curve_height(&self, list: &[Key], dim: usize, f: f64, fps: f64) -> f64 {
        let (Some(first), Some(last)) = (list.first(), list.last()) else { return 0. };
        if f <= first.t as f64 || f >= last.t as f64 {
            return if self.speed { 0. } else { part(if f <= first.t as f64 { &first.v } else { &last.v }, dim) };
        }
        let i = list.partition_point(|k| k.t as f64 <= f) - 1;
        let st = Stretch::between(&list[i], &list[i + 1], dim);
        if self.speed { st.speed(f) * fps } else { st.at(f) }
    }

    /// The number that the renderer uses, or its speed. A clip on a bent path does not go straight from place to place.
    fn bent(&self, list: &[Key], dim: usize, f: f64, fps: f64) -> f64 {
        let v = |f: f64| super::path::point_at(list, true, f)[dim.min(1)];
        if self.speed { (v(f + 0.05) - v(f - 0.05)) * 10. * fps } else { v(f) }
    }

    pub(super) fn in_box(&self, a: Point<Pixels>, b: Point<Pixels>, cx: &App) -> Vec<KeyId> {
        let ((ax, ay), (bx, by)) = (self.local(a), self.local(b));
        let (x0, x1, y0, y1) = (ax.min(bx), ax.max(bx), ay.min(by), ay.max(by));
        let w = work(cx);
        let mut out: Vec<KeyId> = vec![];
        let mut add = |k: KeyId| {
            if !out.contains(&k) {
                out.push(k);
            }
        };
        let inside = |k: &KeyId| w.find(k.0).is_some_and(|c| (x0..=x1).contains(&self.span.at((c.start + k.2) as f64)));
        if !self.graph {
            for (i, l) in self.lines(cx).iter().enumerate() {
                let top = i as f32 * LINE - self.y;
                // A folded layer stands for what is in it; an open one is there again below.
                if matches!(l, Line::Layer { open: true, .. }) || top + LINE - 5. < y0 || top + 5. > y1 {
                    continue;
                }
                keys::keys_under(&w.seq, l).into_iter().filter(inside).for_each(&mut add);
            }
            return out;
        }
        if y0 < LINE
            && let Some(id) = layer(cx)
        {
            keys::keys_in(&w.seq, id, None).into_iter().filter(inside).for_each(&mut add);
        }
        let fps = w.seq.settings.rate.fps();
        for c in self.curves(cx) {
            let Some(clip) = w.find(c.clip) else { continue };
            let (list, axis) = (keys::keys_of(clip, &c.path), self.axis_of(c.clip, &c.path, c.dim));
            for (i, k) in list.iter().enumerate() {
                let one = (c.clip, c.path.clone(), k.t);
                if inside(&one) && (y0 - LINE..=y1 - LINE).contains(&axis.at(self.key_height(list, i, c.dim, fps))) {
                    add(one);
                }
            }
        }
        out
    }

    /// Changes one number of the dragged keyframes by a way up or down. With `shape`, width and height stay in step.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lift(&self, base: &Work, all: &[KeyId], held: &KeyId, dim: usize, by: i64, dy: f32, shape: bool) -> Vec<Command> {
        let axis = self.axis_of(held.0, &held.1, dim);
        let up = -(dy as f64) / axis.ppu;
        // One pixel decides how fine the numbers are.
        let grain = 10f64.powf((1. / axis.ppu).log10().floor()).min(1.);
        let mut out = vec![];
        for (id, path, t) in all.iter().filter(|k| k.1 == held.1 && k.0 == held.0) {
            let Some(c) = base.find(*id) else { continue };
            let (Some(k), Some(def)) = (keys::keys_of(c, path).iter().find(|k| k.t == *t), keys::def_of(c, path)) else { continue };
            let m = measure(def, 1.);
            let v = ((part(&k.v, dim) + up) / grain).round() * grain;
            let v = if m.unit == "s" { v } else { v.clamp(m.min / m.factor, m.max / m.factor) };
            out.push(Command::SetKey { clip: *id, path: path.clone(), frame: t + by, value: placed(def, &k.v, dim, v, shape), ease: Some(k.ease) });
        }
        out
    }

    /// Pulls a handle by a way in pixels. The handle on the other side of the keyframe turns with it while they are joined.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pull(&self, d: &Drag, clip: Id, path: &str, at: i64, arrives: bool, dim: usize, (dx, dy): (f32, f32)) -> Vec<Command> {
        let Some(c) = d.base.find(clip) else { return vec![] };
        let list = keys::keys_of(c, path);
        let Some(i) = list.iter().position(|k| k.t == at).filter(|i| i + 1 < list.len()) else { return vec![] };
        let (axis, fps) = (self.axis_of(clip, path, dim), d.base.seq.settings.rate.fps());
        let st = Stretch::between(&list[i], &list[i + 1], dim);
        let from = self.handle_place(&st, arrives, fps);
        let f = (from[0] + dx as f64 / self.span.ppf).clamp(st.t0, st.t1);
        let to = axis.value(axis.at(from[1]) + dy);
        let (key_t, key_v) = if arrives { (st.t1, st.v1) } else { (st.t0, st.v0) };
        let v = match (d.modifiers.shift, self.speed) {
            (true, _) => key_v,
            (_, false) => to,
            (_, true) => key_v + to / fps * (f - key_t),
        };
        let ease = st.pulled(arrives, [f, v]);
        let set = |t: i64, ease: Ease| Command::SetEase { clip, path: path.into(), frame: Some(t), ease };
        let mut out = vec![set(at, ease)];
        let k = if arrives { i + 1 } else { i };
        if !d.modifiers.alt && self.joined(&d.base.seq, &(clip, path.into(), list[k].t)) {
            let other = if arrives { k } else { k - 1 };
            let slope = Stretch { ease, ..st }.slope(arrives);
            let o = Stretch::between(&list[other], &list[other + 1], dim);
            out.push(set(list[other].t, o.with_slope(!arrives, slope)));
        }
        out
    }

    pub(super) fn paint(&mut self, b: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (t, z, w) = (*Theme::get(cx), *Sizes::get(cx), work(cx));
        let sel = app(cx).read(cx).selection.keys.clone();
        let lines = self.lines(cx);
        let head = transport(cx).read(cx);
        let mut taken: Vec<f32> = (!head.playing).then(|| self.span.at(head.frame as f64)).into_iter().collect();
        taken.extend(self.ends_at(&w, cx).into_iter().flat_map(|(a, e)| [a - GRIP.0 / 2., e + GRIP.0 / 2.]));
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            ruler(&self.span, w.seq.settings.rate, &taken, b, &t, &z, window, cx);
            if let Some((a, e)) = self.ends_at(&w, cx) {
                let (left, foot) = (f32::from(b.left()), f32::from(b.top()) + self.ruler);
                let held = matches!(self.drag.as_ref().map(|d| &d.doing), Some(Doing::Stretch { .. }));
                let color = |first: bool| if held || self.over == Some(Hit::End { first }) { t.hand } else { t.dim };
                window.paint_quad(fill(area(left + a, foot - 2., e - a, 2.), t.dim));
                let grips = self.grips((a, e));
                for (x, first) in [(grips.0, true), (grips.1, false)] {
                    window.paint_quad(fill(area(left + x, foot - GRIP.1, GRIP.0, GRIP.1), color(first)).corner_radii(R_CLIP));
                }
            }
        });
        let (left, top) = (b.left(), b.top() + px(self.ruler));
        let high = if self.graph { b.size.height - px(self.ruler) } else { px(self.room(lines.len())) };
        let body = Bounds::new(point(left, top), size(b.size.width, high));
        let gutter = px(self.span.lead - EDGE);
        let lanes = Bounds::new(point(left + gutter, top), size(b.size.width - gutter, high));
        if self.graph {
            self.paint_graph(body, lanes, &t, &z, &w, &sel, window, cx);
        }
        window.with_content_mask(Some(ContentMask { bounds: lanes }), |window| {
            if !self.graph {
                self.paint_rows(body, &t, &w, &lines, &sel, window);
            }
            let Some(d) = &self.drag else { return };
            if let Some(f) = d.snap {
                window.paint_quad(fill(area(f32::from(left) + self.span.at(f as f64) - 0.5, top.into(), 1., high.into()), t.hand));
            }
            if d.doing == Doing::Box && d.moved {
                let r = Bounds::from_corners(point(d.start.x.min(d.at.x), d.start.y.min(d.at.y)), point(d.start.x.max(d.at.x), d.start.y.max(d.at.y)));
                window.paint_quad(fill(r, t.hand.opacity(0.08)).corner_radii(R_CLIP).border_widths(BW).border_color(t.dim));
            }
        });
    }

    /// What a drag has done so far, next to the pointer.
    pub(super) fn says(&self, d: &Drag, cx: &App) -> Option<String> {
        let w = work(cx);
        let sel = &app(cx).read(cx).selection.keys;
        let fps = w.seq.settings.rate.fps();
        match &d.doing {
            Doing::Move { held, dim } => {
                let by = sel.iter().map(|k| k.2).min()? - d.keys.iter().map(|k| k.2).min()?;
                let frames = format!("{}{} {}", if by < 0 { "\u{2212}" } else { "+" }, by.abs(), if by.abs() == 1 { "frame" } else { "frames" });
                let Some(dim) = dim.filter(|_| !self.speed) else { return Some(frames) };
                let c = w.find(held.0)?;
                let k = keys::keys_of(c, &held.1).iter().find(|k| k.t == held.2 + by)?;
                let m = measure(keys::def_of(c, &held.1)?, fps);
                let value = with_unit(&show_number(part(&k.v, dim) * m.factor, m.decimals), m.unit);
                Some(if by == 0 { value } else { format!("{value}  {frames}") })
            }
            Doing::Stretch { fixed, held } => {
                let all: Vec<i64> = sel.iter().filter_map(|k| Some(w.find(k.0)?.start + k.2)).collect();
                let long = all.iter().max()? - all.iter().min()?;
                Some(format!("{} %", (long as f64 / (held - fixed).abs().max(1) as f64 * 100.).round()))
            }
            Doing::Handle { clip, path, at, arrives, dim } => {
                let list = keys::keys_of(w.find(*clip)?, path);
                let i = list.iter().position(|k| k.t == *at)?;
                let st = Stretch::between(&list[i], list.get(i + 1)?, *dim);
                Some(super::ease::side_name(st.ease, *arrives).to_string())
            }
            _ => None,
        }
    }

    fn paint_rows(&self, b: Bounds<Pixels>, t: &Theme, w: &Work, lines: &[Line], sel: &[KeyId], window: &mut Window) {
        let (left, top, high): (f32, f32, f32) = (b.left().into(), b.top().into(), b.size.height.into());
        let over = match &self.over {
            Some(Hit::Keys { keys, .. }) => keys.as_slice(),
            _ => &[],
        };
        for (i, l) in lines.iter().enumerate() {
            let y = top + i as f32 * LINE - self.y;
            if y + LINE < top || y > top + high {
                continue;
            }
            let Some(c) = w.find(l.clip()) else { continue };
            // Parts far outside the view are cut, because very long shapes lose their round corners.
            let x0 = (left + self.span.at(c.start as f64)).max(left - 40.);
            let x1 = (left + self.span.at(c.end() as f64)).min(left + self.span.width + 40.);
            let place = |f: i64| left + self.span.at((c.start + f) as f64);
            let mid = px(y + LINE / 2.);
            let seen = |x: f32| (left - 10. ..=left + self.span.width + 10.).contains(&x);
            let whole = matches!(l, Line::Layer { .. });
            let on = matches!(&self.over, Some(Hit::Row(n)) if *n == i) && !whole;
            window.paint_quad(fill(area(x0, y + 1., x1 - x0, LINE - 2.), if on { t.lane.blend(t.hover) } else { t.lane }).corner_radii(R_SEL));
            if let Line::Setting { path, .. } = l {
                for k in keys::keys_of(c, path).windows(2).filter(|_| !keys::ruled(c, path)) {
                    let (a, z) = (place(k[0].t), place(k[1].t));
                    if k[0].v != k[1].v && k[0].ease != Ease::Hold && z > left && a < left + self.span.width {
                        let a = a.max(left - 8.);
                        window.paint_quad(fill(area(a, y + LINE / 2. - 0.5, z.min(left + self.span.width + 8.) - a, 1.), t.faint));
                    }
                }
                for k in keys::keys_of(c, path) {
                    let x = place(k.t);
                    if seen(x) {
                        let of = |list: &[KeyId]| list.iter().any(|s| s.0 == c.id && s.2 == k.t && s.1 == *path);
                        let (on, lit) = (of(sel), of(over));
                        mark(point(px(x), mid), mark_of(k.ease), if on || lit { 5.6 } else { 5. }, if on || lit { t.hand } else { t.dim }, t.lane, window);
                    }
                }
                continue;
            }
            self.paint_all(&keys::keys_under(&w.seq, l), mid, &place, &seen, t, sel, over, window);
        }
    }

    /// All keyframes of a layer in one row. One that is only partly selected stays grey.
    #[allow(clippy::too_many_arguments)]
    fn paint_all(&self, all: &[KeyId], mid: Pixels, place: &dyn Fn(i64) -> f32, seen: &dyn Fn(f32) -> bool, t: &Theme, sel: &[KeyId], over: &[KeyId], window: &mut Window) {
        let mut frames: Vec<i64> = all.iter().map(|k| k.2).collect();
        frames.sort_unstable();
        frames.dedup();
        for f in frames.into_iter().filter(|f| seen(place(*f))) {
            let on = all.iter().filter(|k| k.2 == f).any(|k| sel.contains(k)) || (over.len() > 1 && over.iter().all(|k| k.2 == f && all.contains(k)));
            mark(point(px(place(f)), mid), Mark::Diamond, 4.6, if on { t.hand } else { t.faint }, t.lane, window);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_graph(&self, b: Bounds<Pixels>, lanes: Bounds<Pixels>, t: &Theme, z: &Sizes, w: &Work, sel: &[KeyId], window: &mut Window, cx: &mut App) {
        let (left, top) = (f32::from(b.left()), f32::from(b.top()));
        let (long, high) = (self.span.width, f32::from(b.size.height));
        let curves = self.curves(cx);
        let fps = w.seq.settings.rate.fps();
        let Some(main) = layer(cx).and_then(|id| w.find(id)) else { return };
        let (a, e) = (self.span.at(main.start as f64).max(-20.), self.span.at(main.end() as f64).min(long + 20.));
        let ground = top + LINE;
        let over = match &self.over {
            Some(Hit::Keys { keys, .. }) => keys.as_slice(),
            _ => &[],
        };
        window.with_content_mask(Some(ContentMask { bounds: lanes }), |window| {
            window.paint_quad(fill(area(left + a, top, e - a, high), t.lane).corner_radii(R_SEL));
            let place = |f: i64| left + self.span.at((main.start + f) as f64);
            let seen = |x: f32| x > left - 10. && x < left + long + 10.;
            self.paint_all(&keys::keys_in(&w.seq, main.id, None), px(top + LINE / 2.), &place, &seen, t, sel, over, window);
        });
        if let Some(c) = curves.last().filter(|c| c.rank == Rank::Lead)
            && let Some(clip) = w.find(c.clip)
            && let Some(def) = keys::def_of(clip, &c.path)
        {
            self.paint_scale(c, clip, def, b, t, z, fps, window, cx);
        }
        let paths = Bounds::new(point(lanes.left(), px(ground)), size(lanes.size.width, px(high - LINE)));
        window.with_content_mask(Some(ContentMask { bounds: paths }), |window| {
            let mut taken = vec![];
            for c in &curves {
                if let Some(clip) = w.find(c.clip) {
                    self.paint_curve(c, clip, (left, ground), t, sel, over, fps, &mut taken, window);
                }
            }
            for c in curves.iter().rev() {
                if let Some(clip) = w.find(c.clip) {
                    let clear = |x: f32, y: f32| {
                        curves.iter().filter(|o| *o != c).all(|o| {
                            let Some(clip) = w.find(o.clip) else { return true };
                            let v = self.curve_height(keys::keys_of(clip, &o.path), o.dim, self.span.frame(x) - clip.start as f64, fps);
                            let at = self.axis_of(o.clip, &o.path, o.dim).at(v);
                            at < y - 3. || at > y + 19.
                        })
                    };
                    self.paint_name(c, clip, (left, ground), t, z, fps, &clear, &mut taken, window, cx);
                }
            }
        });
    }

    /// The numbers of the leading curve at the left, with a thin line for each through the lanes.
    #[allow(clippy::too_many_arguments)]
    fn paint_scale(&self, c: &Curve, clip: &Clip, def: &ParamDef, b: Bounds<Pixels>, t: &Theme, z: &Sizes, fps: f64, window: &mut Window, cx: &mut App) {
        let (left, ground) = (f32::from(b.left()), f32::from(b.top()) + LINE);
        let high = f32::from(b.size.height) - LINE;
        let (axis, m) = (self.axis_of(c.clip, &c.path, c.dim), measure(def, fps));
        let ty = z.label;
        // The name and the unit stand above the numbers, in the row of all keyframes, as wide as the room there.
        let room = self.span.lead - 14.;
        let unit = if self.speed { format!("{}/s", m.unit) } else { m.unit.to_string() };
        let mut name = keys::name_of(clip, &c.path);
        name = name.split(", ").last().unwrap_or(&name).to_string();
        let cut = name.clone();
        while wide(name.clone(), &ty, window) > room && name.pop().is_some() {}
        if name != cut {
            while name.len() > 1 && wide(format!("{name}\u{2026}"), &ty, window) > room {
                name.pop();
            }
            name = format!("{}\u{2026}", name.trim_end());
        }
        write(name, &ty, t.dim, point(px(left), px(ground - LINE - 1.)), 15., window, cx);
        write(if unit.is_empty() && matches!(def.key, "position" | "anchor") { "px".into() } else { unit }, &ty, t.faint, point(px(left), px(ground - 13.)), 14., window, cx);
        let step = nice_step(48. / (axis.ppu / m.factor));
        let decimals = (-step.log10().floor()).max(0.) as usize;
        let (lo, hi) = (axis.value(high) * m.factor, axis.value(0.) * m.factor);
        let (x0, x1) = (self.span.at(clip.start as f64).max(self.span.lead - EDGE), self.span.at(clip.end() as f64).min(self.span.width));
        let mut v = (lo / step).ceil() * step;
        while v <= hi {
            let y = axis.at(v / m.factor);
            window.paint_quad(fill(area(left + x0, ground + y.round(), x1 - x0, 1.), t.line));
            if (8. ..high - 6.).contains(&y) {
                write(show_number(v, decimals), &ty.number(), t.faint, point(px(left), px(ground + y - 8.)), 16., window, cx);
            }
            v += step;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_curve(&self, c: &Curve, clip: &Clip, (left, ground): (f32, f32), t: &Theme, sel: &[KeyId], over: &[KeyId], fps: f64, taken: &mut Vec<Bounds<Pixels>>, window: &mut Window) {
        let list = keys::keys_of(clip, &c.path);
        let (Some(first), Some(last)) = (list.first(), list.last()) else { return };
        let (axis, dim, wide) = (self.axis_of(c.clip, &c.path, c.dim), c.dim, self.span.width);
        let place = |f: f64, v: f64| point(px(left + self.span.at(clip.start as f64 + f)), px(ground + axis.at(v)));
        let (width, color) = match c.rank {
            Rank::Lead => (2., t.text),
            Rank::Beside => (1.5, t.dim),
            Rank::Rest => (1., t.faint),
        };
        let bent = c.path == "transform.position" && super::path::is_curved(clip);
        let rest = |v: f64| if self.speed { 0. } else { v };
        let (v0, v1) = (rest(part(&first.v, dim)), rest(part(&last.v, dim)));
        let end = (clip.duration as f64).max(last.t as f64);
        line(&[place(0f64.min(first.t as f64), v0), place(first.t as f64, v0)], width, color, window);
        line(&[place(last.t as f64, v1), place(end, v1)], width, color, window);
        for k in list.windows(2) {
            let st = Stretch::between(&k[0], &k[1], dim);
            let (a, z) = (self.span.at(clip.start as f64 + st.t0), self.span.at(clip.start as f64 + st.t1));
            if z < 0. || a > wide {
                continue;
            }
            if st.ease == Ease::Hold && !self.speed {
                line(&[place(st.t0, st.v0), place(st.t1, st.v0), place(st.t1, st.v1)], width, color, window);
                continue;
            }
            // Only the part in view is worked out, so a close look at a long stretch stays smooth.
            let (from, to) = (((0. - a) / (z - a)).clamp(0., 1.) as f64, ((wide - a) / (z - a)).clamp(0., 1.) as f64);
            let n = ((z.min(wide) - a.max(0.)) / 3.).clamp(8., 400.) as usize;
            let at = |i: usize| {
                let f = st.t0 + (st.t1 - st.t0) * (from + (to - from) * i as f64 / n as f64);
                let v = match (bent, self.speed) {
                    (true, _) => self.bent(list, dim, f, fps),
                    (_, true) => st.speed(f) * fps,
                    _ => st.at(f),
                };
                place(f, v)
            };
            line(&(0..=n).map(at).collect::<Vec<_>>(), width, color, window);
        }
        if c.rank != Rank::Rest {
            for (at, st, arrives) in handles_of(list, c, sel) {
                let h = self.handle_place(&st, arrives, fps);
                let own = if arrives { st.v1 } else { st.v0 };
                let from = place(if arrives { st.t1 } else { st.t0 }, if self.speed { h[1] } else { own });
                let to = place(h[0], h[1]);
                line(&[from, to], 1., t.dim, window);
                let lit = matches!(&self.over, Some(Hit::Handle { clip, path, at: x, arrives: r, dim: d }) if *clip == c.clip && *path == c.path && *x == at && *r == arrives && *d == dim);
                ring_at(to, if lit { 5. } else { 4. }, color, t.lane, window);
                taken.push(Bounds::centered_at(to, size(px(12.), px(12.))));
            }
        }
        for (i, k) in list.iter().enumerate() {
            let at = place(k.t as f64, self.key_height(list, i, dim, fps));
            let of = |list: &[KeyId]| list.iter().any(|s| s.0 == c.clip && s.2 == k.t && s.1 == c.path);
            let on = of(sel) && c.rank != Rank::Rest;
            let lit = of(over) && matches!(&self.over, Some(Hit::Keys { dim: Some(d), .. }) if *d == dim);
            let r = if on || lit { 5.6 } else { 4.6 };
            // One that is not selected is hollow.
            mark(at, mark_of(k.ease), r, if on { t.hand } else { color }, t.lane, window);
            if !on {
                mark(at, mark_of(k.ease), r - 3., t.lane, t.lane.opacity(0.), window);
            }
            taken.push(Bounds::centered_at(at, size(px(14.), px(14.))));
        }
    }

    /// The name of a curve above or below it, where nothing else stands. Without such a place it has none.
    #[allow(clippy::too_many_arguments)]
    fn paint_name(&self, c: &Curve, clip: &Clip, (left, ground): (f32, f32), t: &Theme, z: &Sizes, fps: f64, clear: &dyn Fn(f32, f32) -> bool, taken: &mut Vec<Bounds<Pixels>>, window: &mut Window, cx: &mut App) {
        let (list, axis) = (keys::keys_of(clip, &c.path), self.axis_of(c.clip, &c.path, c.dim));
        let ty = if c.rank == Rank::Lead { z.label.medium() } else { z.label };
        let name = curve_name(clip, &c.path, c.dim);
        let long = wide(name.clone(), &ty, window);
        let x0 = self.span.at(clip.start as f64).max(self.span.lead) + 12.;
        let x1 = self.span.at(clip.end() as f64).min(self.span.width) - long - 12.;
        if list.is_empty() || x1 < x0 {
            return;
        }
        let height = |x: f32| axis.at(self.curve_height(list, c.dim, self.span.frame(x) - clip.start as f64, fps));
        for part in [0.55, 0.6, 0.65, 0.7, 0.75, 0.5, 0.45, 0.4, 0.35, 0.8, 0.85, 0.9, 0.3, 0.25, 0.2, 0.95, 0.15, 0.1] {
            let x = x0 + (x1 - x0) * part;
            let (a, b) = (height(x), height(x + long));
            for y in [a.min(b).min(height(x + long / 2.)) - 20., a.max(b).max(height(x + long / 2.)) + 4.] {
                let place = area(left + x - 4., ground + y, long + 8., 16.);
                if y < 2. || y + 18. > axis.height || taken.iter().any(|o| o.intersects(&place)) || [0., 0.25, 0.5, 0.75, 1.].iter().any(|p| !clear(x + long * p, y)) {
                    continue;
                }
                let color = match c.rank {
                    Rank::Lead => t.text,
                    Rank::Beside => t.dim,
                    Rank::Rest => t.faint,
                };
                write(name, &ty, color, point(px(left + x), px(ground + y)), 16., window, cx);
                return taken.push(place);
            }
        }
    }
}

/// The handles that show: those next to selected keyframes, where they have an effect.
fn handles_of(list: &[Key], c: &Curve, sel: &[KeyId]) -> Vec<(i64, Stretch, bool)> {
    let on = |k: &Key| sel.iter().any(|s| s.0 == c.clip && s.2 == k.t && s.1 == c.path);
    let mut out = vec![];
    for w in list.windows(2) {
        let st = Stretch::between(&w[0], &w[1], c.dim);
        if w[0].ease == Ease::Hold || (st.v0 == st.v1 && c.rank != Rank::Lead) {
            continue;
        }
        for (k, arrives) in [(&w[0], false), (&w[1], true)] {
            if on(k) {
                out.push((w[0].t, st, arrives));
            }
        }
    }
    out
}

fn ring_at(at: Point<Pixels>, r: f32, color: Hsla, ground: Hsla, window: &mut Window) {
    window.paint_quad(fill(Bounds::centered_at(at, size(px(r * 2.), px(r * 2.))), ground).corner_radii(px(r)).border_widths(BW_SEL).border_color(color));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyframes::keys::tests::sample;
    use crate::keyframes::work::gather;

    #[test]
    fn the_chosen_setting_leads_and_the_others_stay_thin() {
        let (e, a, _) = sample();
        let w = gather(e.project(), &[a]);
        let lead = (a, "transform.position".to_string());
        let all = curves(&w, Some(a), &[], Some(&lead), Some(1));
        let said: Vec<_> = all.iter().map(|c| (c.path.as_str(), c.dim, c.rank)).collect();
        assert_eq!(said, [("transform.opacity", 0, Rank::Rest), ("transform.position", 0, Rank::Beside), ("transform.position", 1, Rank::Lead)]);
        let c = w.find(a).unwrap();
        assert_eq!((curve_name(c, "transform.position", 1), curve_name(c, "transform.opacity", 0)), ("Position, down".into(), "Opacity".into()));
        assert_eq!(most(c, "transform.position"), 0, "it goes 200 across and 50 down");
        // A formula that makes the value alone leaves no curve, one that builds upon the keyframes does.
        let named = |formula: &str| {
            let mut w = gather(e.project(), &[a]);
            let q = std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.seq).tracks[0]);
            let c = q.clips.iter_mut().find(|c| c.id == a).unwrap();
            std::sync::Arc::make_mut(c).transform.get_mut("position").unwrap().expr = Some(formula.into());
            curves(&w, Some(a), &[], Some(&lead), None).iter().filter(|c| c.path == lead.1).count()
        };
        assert_eq!((named("wiggle(2, 10)"), named("value + wiggle(2, 10)")), (0, 2));
        // Two settings picked together both stand out.
        let both = curves(&w, Some(a), &[(a, "transform.opacity".into()), lead.clone()], Some(&lead), Some(0));
        assert_eq!(both[0].rank, Rank::Beside);
    }

    #[test]
    fn width_and_height_that_are_equal_stay_equal() {
        let def = vv_core::registry::TRANSFORM.param("scale").unwrap();
        assert_eq!(placed(def, &[100., 100.].into(), 0, 120., false), Value::from([120., 120.]));
        assert_eq!(placed(def, &[100., 50.].into(), 0, 120., false), Value::from([120., 50.]));
        assert_eq!(placed(def, &[100., 50.].into(), 0, 120., true), Value::from([120., 60.]));
    }
}
