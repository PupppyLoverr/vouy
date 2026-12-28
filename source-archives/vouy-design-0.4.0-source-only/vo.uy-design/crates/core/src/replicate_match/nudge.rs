//! Small moves, sizes and colours for one layer that bring the design closer to the original.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use vds_doc::{Color, NodeId, NodeKind, Paint, PaintKind, TextAutoResize};

use super::score::{score, shift};
use super::{Area, Picture, Pixel, Score, box_of, distance, draw};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Placement;

/// The page is drawn at most this many times.
const MAX_TRIES: usize = 90;
/// After this time nothing further is tried.
const PATIENCE: Duration = Duration::from_secs(10);
/// How far around the layer a change may show, in pixels.
const AROUND: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Nudged {
    pub place: Placement,
    pub fill: Option<Color>,
    pub area: Area,
    pub before: Score,
    pub after: Score,
    pub notes: Vec<&'static str>,
}

impl Nudged {
    pub fn changes(&self) -> bool {
        self.place != Placement::default() || self.fill.is_some()
    }
}

/// Sets what was found, as one undo step.
pub fn apply_nudge(e: &mut Editor, id: NodeId, place: Placement, fill: Option<Color>) -> EditResult {
    e.one_step(|e| {
        if let Some(c) = fill {
            let paint = vec![Paint::solid(c)];
            e.edit_nodes(&[id], |n| match &mut n.kind {
                NodeKind::Text(t) => {
                    t.style.fills = paint.clone();
                    t.runs.iter_mut().for_each(|r| r.style.fills = paint.clone());
                }
                _ => n.fills = paint.clone(),
            })?;
        }
        if place != Placement::default() {
            e.place(&[id], place)?;
        }
        Ok(())
    })
}

struct Trial<'a> {
    e: &'a mut Editor,
    frame: NodeId,
    id: NodeId,
    original: &'a Picture,
    scale: f32,
    area: Area,
    left: usize,
    until: Instant,
}

impl Trial<'_> {
    fn draw(&mut self) -> EditResult<Picture> {
        draw(&self.e.doc, self.frame, self.scale, self.original.w, self.original.h)
    }

    /// Mean difference with these changes, which are taken back again.
    fn judge(&mut self, place: Placement, fill: Option<Color>) -> f64 {
        self.left = if Instant::now() < self.until { self.left.saturating_sub(1) } else { 0 };
        let steps = self.e.steps();
        let made = apply_nudge(self.e, self.id, place, fill).and_then(|()| self.draw());
        let back = self.e.take_back(steps);
        match (made, back) {
            (Ok(made), Ok(())) => score(self.original, &made, &self.area).mean,
            _ => f64::MAX,
        }
    }
}

/// The one solid colour of a layer.
fn solid(e: &Editor, id: NodeId) -> Option<Color> {
    let n = e.doc.get(id)?;
    let paints = match &n.kind {
        NodeKind::Text(t) if t.runs.iter().all(|r| r.style.fills == t.style.fills) => &t.style.fills,
        NodeKind::Text(_) => return None,
        _ => &n.fills,
    };
    match paints.as_slice() {
        [Paint { kind: PaintKind::Solid(c), visible: true, opacity, .. }] if *opacity == 1. && c.a == 1. => Some(*c),
        _ => None,
    }
}

/// The colour that the original mostly has where the design shows exactly the fill.
fn wanted_fill(original: &Picture, made: &Picture, area: &Area, fill: Pixel) -> Option<Pixel> {
    let mut counts: HashMap<Pixel, usize> = HashMap::new();
    let mut all = 0;
    for y in area.y0..area.y1 {
        for x in (area.x0..area.x1).filter(|x| distance(made.at(*x, y), fill) <= 1) {
            *counts.entry(original.at(x, y)).or_default() += 1;
            all += 1;
        }
    }
    let (c, n) = counts.into_iter().max_by_key(|(c, n)| (*n, *c))?;
    (n * 4 >= all && c[3] == 255 && c != fill).then_some(c)
}

/// Looks for the place, size and fill of a layer with the smallest difference. The document stays as it is.
pub fn nudge(e: &mut Editor, frame: NodeId, id: NodeId, original: &Picture, scale: f32) -> EditResult<Nudged> {
    if id == frame || !e.doc.is_ancestor(frame, id) {
        return Err(EditError::invalid("Name a layer inside the frame in \"id\"."));
    }
    let n = e.node(id)?;
    let flows = crate::ops::in_flow(&e.doc, id);
    let sizes = !flows
        && n.children.is_empty()
        && match &n.kind {
            NodeKind::Text(t) => t.auto_resize == TextAutoResize::None,
            NodeKind::Line | NodeKind::Group => false,
            _ => true,
        };
    let mut notes = Vec::new();
    if flows {
        notes.push("The layer is in an auto layout, so only its fill was tried. Change gap and padding to move it.");
    }
    let outside = || EditError::invalid("The layer lies outside the frame.");
    let own = box_of(&e.doc, frame, id, scale).and_then(|r| Area::around(&r, original.w, original.h)).ok_or_else(outside)?;
    let area = own.grown(AROUND, original.w, original.h);
    let start = e.position_of(id)?;
    let (Some(x), Some(y), Some(w), Some(h)) = (start.x, start.y, start.w, start.h) else { return Err(outside()) };
    let mut t = Trial { e, frame, id, original, scale, area, left: MAX_TRIES, until: Instant::now() + PATIENCE };
    let first = t.draw()?;
    let before = score(original, &first, &area);
    let mut best = (before.mean, [x, y, w, h]);
    let mut fill = None;
    let as_place = |v: [f32; 4]| {
        let given = |i: usize, old: f32| ((v[i] - old).abs() > 1e-4).then_some(v[i]);
        Placement { x: given(0, x), y: given(1, y), w: given(2, w), h: given(3, h), rotation: None }
    };
    if !flows && best.0 > 0. {
        if let Some((dx, dy)) = shift(original, &first, &own) {
            let moved = [x + dx as f32 / scale, y + dy as f32 / scale, w, h];
            let mean = t.judge(as_place(moved), None);
            if mean < best.0 {
                best = (mean, moved);
            }
        }
        let unit = 1. / scale;
        let mut step = 4.;
        while step >= 0.25 && t.left > 0 && best.0 > 0. {
            let mut better = false;
            let by = step * unit;
            let mut around = vec![[by, 0., 0., 0.], [-by, 0., 0., 0.], [0., by, 0., 0.], [0., -by, 0., 0.]];
            if sizes {
                around.extend([[0., 0., by, 0.], [0., 0., -by, 0.], [0., 0., 0., by], [0., 0., 0., -by]]);
                // The left or upper edge alone.
                around.extend([[by, 0., -by, 0.], [-by, 0., by, 0.], [0., by, 0., -by], [0., -by, 0., by]]);
            }
            for d in around {
                let v = [0, 1, 2, 3].map(|i| best.1[i] + d[i]);
                if t.left == 0 || v[2] < 1. || v[3] < 1. {
                    continue;
                }
                let mean = t.judge(as_place(v), None);
                if mean < best.0 {
                    best = (mean, v);
                    better = true;
                }
            }
            if !better {
                step /= 2.;
            }
        }
    }
    if let Some(c) = solid(t.e, id).filter(|_| best.0 > 0.) {
        let steps = t.e.steps();
        apply_nudge(t.e, id, as_place(best.1), None)?;
        let now = t.draw();
        t.e.take_back(steps)?;
        let own = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
        if let Some([r, g, b, _]) = wanted_fill(original, &now?, &area, [own[0], own[1], own[2], 255]) {
            let c = Color::rgb(r, g, b);
            let mean = t.judge(as_place(best.1), Some(c));
            if mean < best.0 {
                (best.0, fill) = (mean, Some(c));
            }
        }
    }
    if t.left == 0 {
        notes.push("The search stopped early. Call nudge again after applying this to go on from there.");
    }
    if fill.is_some() && t.e.bindings(id).iter().any(|b| b.key.starts_with("fills/")) {
        notes.push("The fill follows a variable. Setting this color ends that. Change the variable if the color is wrong everywhere.");
    }
    let place = as_place(best.1);
    let steps = t.e.steps();
    apply_nudge(t.e, id, place, fill)?;
    let after = t.draw();
    t.e.take_back(steps)?;
    Ok(Nudged { place, fill, area, before, after: score(original, &after?, &area), notes })
}
