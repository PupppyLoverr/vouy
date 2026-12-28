//! The animation of a layer as pictures and as an SVG file that moves.

use std::collections::BTreeSet;

use vds_doc::motion::{AnimProperty, TimelineSettings, base_position, evaluate_node};
use vds_doc::{Affine, Color, Document, FrameProps, Node, NodeId, NodeKind, Paint, Rect};
use vds_engine::util;
use vds_export::{SvgOptions, export_svg, render_bounds};
use vds_render::tiny_skia::{Pixmap, PixmapPaint, Transform};

use super::motion_css::{Part, css_of};
use crate::editor::{EditError, EditResult};

pub const MAX_PICTURES: usize = 1200;
const MAX_TOTAL_PIXELS: f64 = 400_000_000.;
const MAX_SIDE: f32 = 8192.;
/// Moments that are looked at to see how far a layer goes.
const LOOKS: u32 = 64;

/// A layer on a stage of its own, which is as large as the whole animation needs.
pub struct Film {
    doc: Document,
    stage: NodeId,
    still: Vec<Node>,
    timeline: TimelineSettings,
}

impl Film {
    pub fn new(doc: &Document, id: NodeId) -> EditResult<Self> {
        let root = doc.get(id).ok_or(EditError::NoLayer(id.0))?;
        if matches!(root.kind, NodeKind::Page { .. }) {
            return Err(EditError::invalid("Choose a frame or a layer, not a page."));
        }
        let mut out = Document::new("Film");
        out.images = doc.images.clone();
        doc.walk(id, |n, _| {
            out.nodes.insert(n.id, n.clone());
        });
        let still: Vec<Node> = out.nodes.values().filter(|n| !n.motion.is_empty()).cloned().collect();
        if still.is_empty() {
            return Err(EditError::invalid("Nothing here is animated yet."));
        }
        let last = doc.nodes.keys().next_back().map_or(0, |id| id.0);
        let (page, stage) = (NodeId(last + 1), NodeId(last + 2));
        let timeline = doc.page_of(id).map(|p| doc.timeline(p)).unwrap_or_default();
        let mut film = Self { doc: out, stage, still, timeline };
        let area = film.area(id);
        if !(area.w > 0. && area.h > 0. && area.w.is_finite() && area.h.is_finite()) {
            return Err(EditError::invalid("This layer has no size."));
        }
        let mut frame = Node::frame(stage, area);
        frame.fills.clear();
        frame.kind = NodeKind::Frame(FrameProps { clips_content: true, ..Default::default() });
        (frame.parent, frame.children) = (Some(page), vec![id]);
        let mut sheet = Node::new(page, NodeKind::Page { background: Color::TRANSPARENT });
        sheet.children = vec![stage];
        film.doc.nodes.insert(page, sheet);
        film.doc.nodes.insert(stage, frame);
        film.doc.pages.push(page);
        film.doc.timelines.insert(page, timeline);
        let to_stage = Affine::translate(-area.x, -area.y);
        if let Some(n) = film.doc.get_mut(id) {
            n.parent = Some(stage);
            n.transform = to_stage * n.transform;
            n.visible = true;
        }
        // The keys of the layer itself speak of the place it came from.
        if let Some(n) = film.doc.get_mut(id) {
            super::motion::move_path(&mut n.motion, vds_doc::Vec2::new(-area.x, -area.y));
        }
        let moved = film.doc.get(id).cloned();
        if let (Some(moved), Some(n)) = (moved, film.still.iter_mut().find(|n| n.id == id)) {
            *n = moved;
        }
        Ok(film)
    }

    /// All the room the layer takes while it plays. A frame that cuts off what leaves it stays its own size.
    fn area(&mut self, id: NodeId) -> Rect {
        let of = |doc: &Document| {
            let n = &doc.nodes[&id];
            let cuts = n.kind.frame_props().is_some_and(|f| f.clips_content);
            let own = if cuts { Rect::new(0., 0., n.size.x, n.size.y) } else { render_bounds(doc, id) };
            util::aabb_of(&util::rect_corners(&own).map(|p| n.transform.apply(p)))
        };
        let mut area = of(&self.doc);
        for i in 0..=LOOKS {
            self.seek(self.timeline.duration_ms as f32 * i as f32 / LOOKS as f32);
            area = area.union(&of(&self.doc));
        }
        self.rest();
        let (x, y) = (area.x.floor(), area.y.floor());
        Rect::new(x, y, (area.x + area.w).ceil() - x, (area.y + area.h).ceil() - y)
    }

    fn seek(&mut self, t: f32) {
        for base in &self.still {
            if let Some(n) = self.doc.get_mut(base.id) {
                evaluate_node(base, t).apply_to(base, n);
            }
        }
    }

    fn rest(&mut self) {
        for base in &self.still {
            self.doc.nodes.insert(base.id, base.clone());
        }
    }

    /// Puts a color behind everything, for formats that know no half transparent pixels.
    pub fn on(&mut self, color: Color) {
        if let Some(n) = self.doc.get_mut(self.stage) {
            n.fills = vec![Paint::solid(color)];
        }
    }

    pub fn length_ms(&self) -> f32 {
        self.timeline.duration_ms as f32
    }

    pub fn loops(&self) -> bool {
        self.timeline.looping
    }

    pub fn size(&self) -> (f32, f32) {
        self.doc.get(self.stage).map_or((1., 1.), |n| (n.size.x, n.size.y))
    }

    pub fn picture(&mut self, t: f32, scale: f32) -> Option<Pixmap> {
        self.seek(t);
        vds_render::render_node(&self.doc, self.stage, scale)
    }

    /// The moments of a film of `fps` pictures a second. A loop leaves out the end, which is its start.
    pub fn moments(&self, fps: u32) -> Vec<f32> {
        let steps = ((self.length_ms() / 1000. * fps as f32).round() as usize).max(1);
        let count = if self.loops() { steps } else { steps + 1 };
        (0..count).map(|i| (i as f32 * 1000. / fps as f32).min(self.length_ms())).collect()
    }

    pub fn check(&self, count: usize, scale: f32) -> EditResult {
        let (w, h) = self.size();
        let pixels = f64::from(w * scale) * f64::from(h * scale) * count as f64;
        if !(0.05..=8.).contains(&scale) || w * scale > MAX_SIDE || h * scale > MAX_SIDE || count > MAX_PICTURES || pixels > MAX_TOTAL_PIXELS {
            return Err(EditError::invalid("This animation would be too large. Choose a smaller size, fewer pictures or a shorter timeline."));
        }
        Ok(())
    }

    fn all_moments(&self, fps: u32, scale: f32) -> EditResult<Vec<f32>> {
        if !(1..=60).contains(&fps) {
            return Err(EditError::invalid("Choose between 1 and 60 pictures a second."));
        }
        let moments = self.moments(fps);
        self.check(moments.len(), scale)?;
        Ok(moments)
    }

    /// The film as an animated GIF, and how many pictures it has.
    pub fn gif(&mut self, fps: u32, scale: f32) -> EditResult<(Vec<u8>, usize)> {
        let moments = self.all_moments(fps, scale)?;
        let (count, rest) = (moments.len(), if self.loops() { 2 } else { 80 });
        let bytes = crate::play::gif_of(count, moments.into_iter().map(|t| self.picture(t, scale)), fps, rest);
        bytes.map(|b| (b, count)).ok_or_else(|| EditError::invalid("The GIF could not be made."))
    }

    /// Every picture of the film.
    pub fn pictures(&mut self, fps: u32, scale: f32) -> EditResult<Vec<Pixmap>> {
        self.all_moments(fps, scale)?
            .into_iter()
            .map(|t| self.picture(t, scale).ok_or_else(|| EditError::invalid("The pictures could not be drawn.")))
            .collect()
    }

    /// Several moments next to each other, in rows, and when each of them is.
    pub fn strip(&mut self, count: usize, side: f32) -> EditResult<(Pixmap, Vec<u32>)> {
        const GAP: f32 = 12.;
        let count = count.clamp(2, 24);
        let (w, h) = self.size();
        let columns = if w > h * 2. { 2 } else { 4 }.min(count);
        let rows = count.div_ceil(columns);
        let scale = ((side - GAP * (columns + 1) as f32) / (w * columns as f32)).min((side - GAP * (rows + 1) as f32) / (h * rows as f32)).clamp(0.01, 2.);
        let (cw, ch) = ((w * scale).ceil().max(1.), (h * scale).ceil().max(1.));
        let failed = || EditError::invalid("The pictures could not be drawn.");
        let total = |n: usize, one: f32| (n as f32 * (one + GAP) + GAP).min(MAX_SIDE) as u32;
        let mut out = Pixmap::new(total(columns, cw), total(rows, ch)).ok_or_else(failed)?;
        out.fill(vds_render::tiny_skia::Color::from_rgba8(128, 128, 132, 255));
        let end = self.still.iter().map(|n| super::motion::end_of(&n.motion)).max().unwrap_or(0) as f32;
        let end = end.clamp(1., self.length_ms().max(1.));
        let mut times = Vec::new();
        for i in 0..count {
            let t = end * i as f32 / (count - 1) as f32;
            let one = self.picture(t, scale).ok_or_else(failed)?;
            let (x, y) = (GAP + (i % columns) as f32 * (cw + GAP), GAP + (i / columns) as f32 * (ch + GAP));
            out.draw_pixmap(x as i32, y as i32, one.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            times.push(t.round() as u32);
        }
        Ok((out, times))
    }

    /// An SVG file whose layers move by themselves, and the names of what it can not animate.
    pub fn svg(&mut self) -> (String, Vec<&'static str>) {
        self.rest();
        let mut lost = BTreeSet::new();
        let mut css = String::new();
        let mut wrapped = Vec::new();
        let mut doc = self.doc.clone();
        for n in &self.still {
            let parts = |p: &AnimProperty| Part::PLAIN.contains(&Part::of(*p));
            lost.extend(AnimProperty::ALL.into_iter().filter(|p| !parts(p) && n.motion.animates(*p)).map(|p| p.name()));
            let class = format!("m{}", n.id.0);
            let Some(rules) = css_of(&self.doc, n.id, &class, &Part::PLAIN) else { continue };
            let at = base_position(n);
            let origin = format!("transform-origin: {}px {}px;", at.x + n.size.x / 2., at.y + n.size.y / 2.);
            css.push_str(&format!(".{class} {{ {origin} }}\n{rules}"));
            let mark = format!("layer-{class}");
            if let Some(c) = doc.get_mut(n.id) {
                c.name.clone_from(&mark);
                if n.motion.animates(AnimProperty::Opacity) {
                    c.opacity = 1.;
                }
            }
            wrapped.push((mark, class, n.name.clone()));
        }
        let mut lines: Vec<String> = export_svg(&doc, self.stage, &SvgOptions::default()).lines().map(str::to_string).collect();
        for (mark, class, name) in wrapped {
            let start = format!("<g data-name=\"{mark}\"");
            let mut from = 0;
            // A mask or a clip can show the layer more than once.
            while let Some(i) = lines.iter().skip(from).position(|l| l.trim_start().starts_with(&start)).map(|i| i + from) {
                let indent = lines[i].len() - lines[i].trim_start().len();
                let close = format!("{}</g>", " ".repeat(indent));
                let Some(end) = lines.iter().skip(i).position(|l| *l == close).map(|e| e + i) else { break };
                lines[i] = lines[i].replacen(&start, &format!("<g class=\"{class}\"><g data-name=\"{}\"", escaped(&name)), 1);
                lines[end].push_str("</g>");
                from = i + 1;
            }
        }
        if let Some(i) = lines.iter().position(|l| l.starts_with("<svg")) {
            lines.insert(i + 1, format!("<style>\n{css}</style>"));
        }
        (lines.join("\n") + "\n", lost.into_iter().collect())
    }
}

fn escaped(s: &str) -> String {
    let plain: String = s.chars().filter(|c| !c.is_control()).collect();
    plain.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
