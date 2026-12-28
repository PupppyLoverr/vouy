//! Draws a layout with its style and motion.

use super::Cache;
use super::anim::{BoxPose, Caret, Motion, Pose};
use super::fonts::Picture;
use super::layout::{Align, Layout};
use super::raster::{self, Clip, Mask, Mat, Paint, Pen, Pt};
use rayon::prelude::*;
use std::sync::{Arc, LazyLock};
use vv_frame::{Frame, Px};
use zeno::Command;

/// How letters are coloured. Colours are straight RGBA in working values, sizes are sequence pixels.
#[derive(Clone, Debug)]
pub struct Style {
    pub color: [f32; 4],
    /// The second colour and its direction in degrees.
    pub gradient: Option<([f32; 4], f32)>,
    pub stroke_color: [f32; 4],
    pub stroke: f32,
    pub stroke_only: bool,
    pub shadow_color: [f32; 4],
    pub shadow_blur: f32,
    pub shadow_offset: Pt,
    pub box_color: [f32; 4],
    pub box_padding: f32,
    pub box_radius: f32,
}

impl Style {
    pub fn plain(color: [f32; 4]) -> Style {
        Style {
            color,
            gradient: None,
            stroke_color: [0.0; 4],
            stroke: 0.0,
            stroke_only: false,
            shadow_color: [0.0; 4],
            shadow_blur: 0.0,
            shadow_offset: [0.0; 2],
            box_color: [0.0; 4],
            box_padding: 0.0,
            box_radius: 0.0,
        }
    }

    fn numbers(&self) -> Vec<f32> {
        let mut n = vec![self.stroke, self.stroke_only as u8 as f32, self.shadow_blur, self.box_padding, self.box_radius];
        let (g, a) = self.gradient.unwrap_or(([-1.0; 4], 0.0));
        [self.color, g, self.stroke_color, self.shadow_color, self.box_color].iter().for_each(|c| n.extend(c));
        n.extend(self.shadow_offset);
        n.push(a);
        n
    }
}

/// Changes for one word of a caption.
#[derive(Clone, Debug)]
pub struct Mark {
    pub color: Option<Ink>,
    pub pose: Pose,
}

#[derive(Clone, Copy, Debug)]
pub enum Ink {
    Flat([f32; 4]),
    /// Changes from the first to the second colour at a height or width in sequence pixels.
    Split {
        x: f32,
        soft: f32,
        left: [f32; 4],
        right: [f32; 4],
    },
}

/// A shape between the box and the letters.
#[derive(Clone, Debug)]
pub struct Plate {
    pub path: Vec<Command>,
    pub color: [f32; 4],
}

pub struct Scene<'a> {
    pub layout: &'a Arc<Layout>,
    pub style: &'a Style,
    pub motion: &'a Motion,
    pub align: Align,
    /// By word, or empty.
    pub marks: &'a [Mark],
    pub plates: &'a [Plate],
    /// Middle of the block in output pixels.
    pub center: Pt,
    pub scale: f32,
    pub size: (usize, usize),
    pub seed: u32,
}

/// A small picture and where its top left pixel goes.
pub struct Layer {
    pub frame: Frame,
    pub x: i32,
    pub y: i32,
}

/// The background box of a text, in sequence pixels around the middle of the block.
pub fn plate_box(l: &Layout, padding: f32) -> [f32; 4] {
    let x0 = l.lines.iter().map(|l| l.x0).fold(f32::MAX, f32::min);
    let x1 = l.lines.iter().map(|l| l.x1).fold(f32::MIN, f32::max);
    let (side, lift) = (0.06 * l.size + padding, 0.13 * l.size + padding);
    let (top, bottom) = (l.lines[0].base - l.cap, l.lines[l.lines.len() - 1].base);
    [x0 - side, top - lift, x1 + side, bottom + lift]
}

struct Item {
    fill: Mask,
    stroke: Mask,
    /// Colours of an emoji. The mask holds its shape.
    picture: Option<Layer>,
    paint: Paint,
    alpha: f32,
}

pub fn draw(s: &Scene) -> Frame {
    type Key = (usize, Vec<u32>, (usize, usize));
    static KEPT: LazyLock<Cache<Key, (Arc<Layer>, Arc<Layout>)>> = LazyLock::new(|| Cache::within(24, 80 << 20, |v| v.0.frame.pixels().len() * 16));
    let (w, h) = s.size;
    let layer = if s.motion.still && s.marks.is_empty() && s.plates.is_empty() {
        let mut n = s.style.numbers();
        n.extend([s.center[0], s.center[1], s.scale]);
        let key = (Arc::as_ptr(s.layout) as usize, n.iter().map(|v| v.to_bits()).collect(), s.size);
        // The layout is kept too, so its address stays unique.
        KEPT.get(key, || (Arc::new(render(s)), s.layout.clone())).0
    } else {
        Arc::new(render(s))
    };
    place(&layer, w, h)
}

/// Draws a still text over a picture. `center` is the middle of the block in pixels.
pub fn stamp(f: &mut Frame, l: &Arc<Layout>, style: &Style, center: Pt, scale: f32) {
    if l.clusters.is_empty() {
        return;
    }
    let motion = Motion { unit_of: vec![0; l.clusters.len()], poses: vec![Pose::REST], caret: None, glitch: None, plate: BoxPose::Fade(1.0), still: true };
    let layer = render(&Scene { layout: l, style, motion: &motion, align: Align::Center, marks: &[], plates: &[], center, scale, size: f.size(), seed: 0 });
    over(f, [0, 0], &layer, 1.0);
}

fn place(l: &Layer, w: usize, h: usize) -> Frame {
    let mut out = Frame::new(w, h);
    let (lw, lh) = l.frame.size();
    let (x0, x1) = (l.x.max(0), (l.x + lw as i32).min(w as i32));
    if x1 <= x0 {
        return out;
    }
    out.rows_mut().for_each(|(y, row)| {
        let sy = y as i32 - l.y;
        if sy >= 0 && sy < lh as i32 {
            row[x0 as usize..x1 as usize].copy_from_slice(&l.frame.row(sy as usize)[(x0 - l.x) as usize..(x1 - l.x) as usize]);
        }
    });
    out
}

fn render(s: &Scene) -> Layer {
    let (l, st, k) = (s.layout, s.style, s.scale);
    let (w, h) = (s.size.0 as i32, s.size.1 as i32);
    let to_px = Mat::shift(s.center[0], s.center[1]).after(Mat::scale(k, k));
    let shadow_on = st.shadow_color[3] > 0.0 && (st.shadow_blur > 0.0 || st.shadow_offset != [0.0; 2]);
    let sigma = st.shadow_blur * 0.5 * k;
    let reach = if shadow_on { (sigma * 3.0 + (st.shadow_offset[0].abs() + st.shadow_offset[1].abs()) * k).ceil() as i32 + 2 } else { 2 };
    let clip: Clip = [-reach, -reach, w + reach, h + reach];
    let base_paint = fill_paint(l, st, &to_px);
    let items: Vec<Item> = parts(s).into_par_iter().flat_map_iter(|p| build(s, &p, &to_px, clip, &base_paint)).collect();

    // The picture only needs to hold what is drawn.
    let mut b: Clip = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    let mut grow = |x0: i32, y0: i32, x1: i32, y1: i32| b = [b[0].min(x0), b[1].min(y0), b[2].max(x1), b[3].max(y1)];
    for i in &items {
        for m in [&i.fill, &i.stroke] {
            if !m.is_empty() {
                grow(m.x, m.y, m.x + m.w as i32, m.y + m.h as i32);
            }
        }
    }
    let mut under: Vec<(Mask, Paint, f32)> = vec![];
    let mut add = |path: &[Command], c: [f32; 4], alpha: f32| {
        let m = Mask::fill(&raster::transform(path, &to_px), [0, 0, w, h]);
        if !m.is_empty() && c[3] * alpha > 0.0 {
            under.push((m, Paint::flat(c), alpha));
        }
    };
    if st.box_color[3] > 0.0 {
        let (path, alpha) = plate_path(l, st, s.align, s.motion.plate);
        add(&path, st.box_color, alpha);
    }
    for p in s.plates {
        add(&p.path, p.color, 1.0);
    }
    let text_box = b;
    let mut grow = |m: &Mask| b = [b[0].min(m.x), b[1].min(m.y), b[2].max(m.x + m.w as i32), b[3].max(m.y + m.h as i32)];
    under.iter().for_each(|u| grow(&u.0));
    let caret =
        s.motion.caret.filter(|c| c.alpha > 0.0).map(|c| Mask::fill(&raster::transform(&caret_path(l, &c), &to_px), [0, 0, w, h])).filter(|m| !m.is_empty());
    if let Some(m) = &caret {
        grow(m);
    }

    let mut shadow = None;
    if shadow_on && text_box[0] < text_box[2] {
        let mut m = Mask::empty(text_box[0], text_box[1], (text_box[2] - text_box[0]) as usize, (text_box[3] - text_box[1]) as usize);
        for i in &items {
            m.join(&i.stroke, i.alpha * st.stroke_color[3]);
            m.join(&i.fill, i.alpha * if st.stroke_only && i.picture.is_none() { 0.0 } else { st.color[3] });
        }
        let mut m = m.blurred(sigma, [i32::MIN / 4, i32::MIN / 4, i32::MAX / 4, i32::MAX / 4]);
        m = shifted(m, st.shadow_offset[0] * k, st.shadow_offset[1] * k);
        b = [b[0].min(m.x), b[1].min(m.y), b[2].max(m.x + m.w as i32), b[3].max(m.y + m.h as i32)];
        shadow = Some(m);
    }
    if b[0] >= b[2] {
        return Layer { frame: Frame::new(1, 1), x: 0, y: 0 };
    }
    if let Some((g, _)) = s.motion.glitch {
        let r = (g * l.size * k * 0.7).ceil() as i32 + 2;
        b = [b[0] - r, b[1], b[2] + r, b[3]];
    }
    b = [b[0].max(0), b[1].max(0), b[2].min(w), b[3].min(h)];
    if b[0] >= b[2] || b[1] >= b[3] {
        return Layer { frame: Frame::new(1, 1), x: 0, y: 0 };
    }

    let origin = [b[0], b[1]];
    let mut f = Frame::new((b[2] - b[0]) as usize, (b[3] - b[1]) as usize);
    for (m, p, a) in &under {
        raster::paint_at(&mut f, origin, m, p, *a);
    }
    if let Some(m) = &shadow {
        raster::paint_at(&mut f, origin, m, &Paint::flat(st.shadow_color), 1.0);
    }
    if st.stroke > 0.0 && text_box[0] < text_box[2] {
        // Outlines join into one shape first, so a clear colour stays even where letters touch.
        let mut m = Mask::empty(text_box[0], text_box[1], (text_box[2] - text_box[0]) as usize, (text_box[3] - text_box[1]) as usize);
        items.iter().for_each(|i| m.join(&i.stroke, i.alpha));
        raster::paint_at(&mut f, origin, &m, &Paint::flat(st.stroke_color), 1.0);
    }
    for i in &items {
        match &i.picture {
            Some(p) => over(&mut f, origin, p, i.alpha),
            None if !st.stroke_only => raster::paint_at(&mut f, origin, &i.fill, &i.paint, i.alpha),
            None => {}
        }
    }
    if let (Some(m), Some(c)) = (&caret, s.motion.caret) {
        raster::paint_at(&mut f, origin, m, &base_paint, c.alpha);
    }
    if let Some((g, step)) = s.motion.glitch {
        f = broken(&f, g, step, l.size * k, s.seed);
    }
    Layer { frame: f, x: b[0], y: b[1] }
}

/// Clusters that share a pose and a colour.
struct Part {
    clusters: Vec<usize>,
    pose: Pose,
    ink: Option<Ink>,
}

fn parts(s: &Scene) -> Vec<Part> {
    let l = s.layout;
    let mut out: Vec<Part> = vec![];
    let mut last = None;
    for (i, c) in l.clusters.iter().enumerate() {
        let unit = s.motion.unit_of[i];
        let mark = s.marks.get(c.word);
        // Long still texts are split so that all cores can help.
        let key = (unit, if mark.is_some() { c.word } else { i / 24 }, c.line);
        let soft = s.motion.poses[unit].blur > 0.0 && mark.is_none();
        if last != Some(key) && !(soft && last.is_some_and(|k: (usize, usize, usize)| k.0 == unit)) {
            let pose = s.motion.poses[unit];
            let pose = mark.map_or(pose, |m| m.pose.then(pose));
            out.push(Part { clusters: vec![], pose, ink: mark.and_then(|m| m.color) });
        }
        last = Some(key);
        out.last_mut().unwrap().clusters.push(i);
    }
    out.retain(|p| p.pose.alpha > 1e-3);
    out
}

fn build(s: &Scene, p: &Part, to_px: &Mat, clip: Clip, base: &Paint) -> Vec<Item> {
    let (l, st, k) = (s.layout, s.style, s.scale);
    let m = to_px.after(p.pose.m);
    let sigma = p.pose.blur * k;
    let grow = (sigma * 3.0).ceil() as i32;
    let room: Clip = [clip[0] - grow, clip[1] - grow, clip[2] + grow, clip[3] + grow];
    let paint = match p.ink {
        None => base.clone(),
        Some(Ink::Flat(c)) => Paint::flat(c),
        Some(Ink::Split { x, soft, left, right }) => {
            let px = |c: [f32; 4]| vv_frame::premultiply([c[0], c[1], c[2]], c[3]);
            Paint::Split { x: m.at([x, 0.0])[0], soft: soft * k, left: px(left), right: px(right) }
        }
    };
    let mut path: Vec<Command> = vec![];
    let mut out = vec![];
    for i in &p.clusters {
        let c = &l.clusters[*i];
        for g in &l.glyphs[c.glyphs.clone()] {
            let choice = &l.faces[g.face];
            let place = Mat::shift(g.x, g.y).after(choice.slant_matrix()).after(Mat::scale(l.size, l.size));
            let big = l.size * m.growth();
            if let Some(pic) = choice.face.picture(g.id, big / (1.0 + sigma * 0.6)) {
                if let Some((layer, fill)) = picture(&pic, &m.after(place), room) {
                    let mut item = Item { fill, stroke: Mask::default(), picture: Some(layer), paint: paint.clone(), alpha: p.pose.alpha };
                    if let Some([a, b]) = p.pose.clip {
                        crop(&mut item, to_px.at([0.0, a])[1], to_px.at([0.0, b])[1]);
                    }
                    out.push(item);
                }
                continue;
            }
            let (mut id, mut shift) = (g.id, 0.0);
            if let Some(r) = p.pose.swap {
                (id, shift) = other_letter(choice, c.x1 - c.x0, l.size, c.small, r).unwrap_or((id, 0.0));
            }
            path.extend(raster::transform(&choice.face.outline(id, choice.weight).path, &Mat::shift(shift, 0.0).after(place)));
        }
    }
    if path.is_empty() {
        return out;
    }
    let pen = Pen { width: st.stroke * 2.0 * k * p.pose.m.growth(), join: zeno::Join::Round, cap: zeno::Cap::Round, dash: 0.0 };
    let px = raster::transform(&path, &m);
    let mut fill = Mask::fill(&px, room);
    let mut line = if st.stroke > 0.0 { Mask::stroke(&px, pen, room) } else { Mask::default() };
    if st.stroke > 0.0 && (st.stroke_only || st.color[3] < 0.999) {
        // See-through letters must not show the inner half of the outline.
        line.weigh(&fill, |a, b| a * (1.0 - b));
    }
    if let Some((at, far)) = p.pose.zoom {
        let c = m.at(at);
        fill = smeared(&fill, c, far, clip);
        line = smeared(&line, c, far, clip);
    }
    if sigma > 0.05 {
        fill = fill.blurred(sigma, clip);
        line = line.blurred(sigma, clip);
    }
    if let Some([a, b]) = p.pose.clip {
        let (a, b) = (to_px.at([0.0, a])[1], to_px.at([0.0, b])[1]);
        fill.keep_rows(a, b);
        line.keep_rows(a, b);
    }
    out.push(Item { fill, stroke: line, picture: None, paint, alpha: p.pose.alpha });
    out
}

fn crop(i: &mut Item, top: f32, bottom: f32) {
    let before = i.fill.a.clone();
    i.fill.keep_rows(top, bottom);
    if let Some(p) = &mut i.picture {
        for ((px, was), now) in p.frame.pixels_mut().iter_mut().zip(&before).zip(&i.fill.a) {
            if *was > 0.0 {
                *px = px.map(|v| v * now / was);
            }
        }
    }
}

/// Spreads a mask between its own size and `far` times its size, seen from a point.
fn smeared(m: &Mask, c: Pt, far: f32, clip: Clip) -> Mask {
    if m.is_empty() || (far - 1.0).abs() < 1e-3 {
        return m.clone();
    }
    let edge = [m.x as f32 - c[0], m.y as f32 - c[1], (m.x + m.w as i32) as f32 - c[0], (m.y + m.h as i32) as f32 - c[1]];
    let low = |i: usize| ((edge[i].min(edge[i] * far) + c[i % 2]).floor() as i32 - 1).max(clip[i].min([m.x, m.y][i % 2]));
    let high = |i: usize| ((edge[i].max(edge[i] * far) + c[i % 2]).ceil() as i32 + 1).min(clip[i].max([m.x + m.w as i32, m.y + m.h as i32][i % 2]));
    let (x0, y0, x1, y1) = (low(0), low(1), high(2), high(3));
    let mut a = Mask::empty(x0, y0, (x1 - x0).max(1) as usize, (y1 - y0).max(1) as usize);
    a.join(m, 1.0);
    // Each pass doubles the number of copies, so few passes give a smear without steps.
    let reach = edge.iter().fold(0.0f32, |a, v| a.max(v.abs())) * (far - 1.0).abs();
    let passes = (reach.max(2.0).log2().ceil() as i32 + 1).clamp(2, 8);
    for i in 1..=passes {
        let z = 1.0 / far.powf(0.5f32.powi(i));
        let mut b = Mask::empty(a.x, a.y, a.w, a.h);
        let (ox, oy) = (c[0] - a.x as f32 - 0.5, c[1] - a.y as f32 - 0.5);
        let cols: Vec<(i32, f32)> = (0..a.w)
            .map(|x| {
                let v = (x as f32 - ox) * z + ox;
                (v.floor() as i32, v - v.floor())
            })
            .collect();
        for y in 0..a.h {
            let v = (y as f32 - oy) * z + oy;
            let (j, t) = (v.floor() as i32, v - v.floor());
            let row = |j: i32| if j >= 0 && (j as usize) < a.h { a.row(j as usize) } else { &[][..] };
            let (r0, r1) = (row(j), row(j + 1));
            for (x, (o, (i, s))) in b.a[y * a.w..(y + 1) * a.w].iter_mut().zip(&cols).enumerate() {
                let get = |r: &[f32]| {
                    let at = |i: i32| if i < 0 { 0.0 } else { r.get(i as usize).copied().unwrap_or(0.0) };
                    at(*i) * (1.0 - s) + at(i + 1) * s
                };
                *o = 0.5 * a.a[y * a.w + x] + 0.5 * (get(r0) * (1.0 - t) + get(r1) * t);
            }
        }
        a = b;
    }
    a
}

/// Another letter of about the same width, and how far to move it to stay centred.
fn other_letter(c: &super::fonts::Choice, width: f32, size: f32, small: bool, r: f32) -> Option<(u32, f32)> {
    let mut near: Vec<_> = c.face.scramble().iter().filter(|g| g.2 == small).collect();
    near.sort_by(|a, b| (a.1 * size - width).abs().total_cmp(&(b.1 * size - width).abs()));
    near.truncate(9);
    // Narrow letters have few of their kind. Wide ones in their place would cover the next letter.
    if near.iter().filter(|g| g.1 * size <= width * 1.3).count() >= 3 {
        near.retain(|g| g.1 * size <= width * 1.3);
    }
    let g = near.get((r * near.len() as f32) as usize)?;
    Some((g.0, (width - g.1 * size) * 0.5))
}

fn picture(p: &Picture, m: &Mat, clip: Clip) -> Option<(Layer, Mask)> {
    let (iw, ih) = p.image.size();
    let corners = [[p.x, p.y], [p.x + p.w, p.y], [p.x + p.w, p.y + p.h], [p.x, p.y + p.h]].map(|c| m.at(c));
    let (x0, x1) = (corners.iter().map(|c| c[0]).fold(f32::MAX, f32::min), corners.iter().map(|c| c[0]).fold(f32::MIN, f32::max));
    let (y0, y1) = (corners.iter().map(|c| c[1]).fold(f32::MAX, f32::min), corners.iter().map(|c| c[1]).fold(f32::MIN, f32::max));
    let b =
        [(x0.floor() as i32 - 1).max(clip[0]), (y0.floor() as i32 - 1).max(clip[1]), (x1.ceil() as i32 + 1).min(clip[2]), (y1.ceil() as i32 + 1).min(clip[3])];
    if b[0] >= b[2] || b[1] >= b[3] {
        return None;
    }
    let back = m.inverse()?;
    let (w, h) = ((b[2] - b[0]) as usize, (b[3] - b[1]) as usize);
    let mut f = Frame::new(w, h);
    let mut mask = Mask::empty(b[0], b[1], w, h);
    for y in 0..h {
        for x in 0..w {
            let q = back.at([(b[0] + x as i32) as f32 + 0.5, (b[1] + y as i32) as f32 + 0.5]);
            let c = p.image.sample_inside((q[0] - p.x) / p.w * iw as f32, (q[1] - p.y) / p.h * ih as f32);
            f.pixels_mut()[y * w + x] = c;
            mask.a[y * w + x] = c[3];
        }
    }
    Some((Layer { frame: f, x: b[0], y: b[1] }, mask))
}

fn over(f: &mut Frame, origin: [i32; 2], l: &Layer, alpha: f32) {
    let (w, h) = f.size();
    let (lw, lh) = l.frame.size();
    for y in 0..lh as i32 {
        let dy = y + l.y - origin[1];
        if dy < 0 || dy >= h as i32 {
            continue;
        }
        for x in 0..lw as i32 {
            let dx = x + l.x - origin[0];
            if dx >= 0 && dx < w as i32 {
                raster::blend(&mut f.pixels_mut()[dy as usize * w + dx as usize], l.frame.at(x as usize, y as usize), alpha);
            }
        }
    }
}

/// Moves a mask by a part of a pixel too.
fn shifted(m: Mask, dx: f32, dy: f32) -> Mask {
    let (ix, iy) = (dx.floor(), dy.floor());
    let (fx, fy) = (dx - ix, dy - iy);
    let moved = Mask { x: m.x + ix as i32, y: m.y + iy as i32, ..m };
    if fx < 1e-3 && fy < 1e-3 {
        return moved;
    }
    let mut o = Mask::empty(moved.x, moved.y, moved.w + 1, moved.h + 1);
    let get = |x: usize, y: usize| if x < moved.w && y < moved.h { moved.a[y * moved.w + x] } else { 0.0 };
    for y in 0..o.h {
        for x in 0..o.w {
            let (a, b) = (get(x, y), if x > 0 { get(x - 1, y) } else { 0.0 });
            let (c, d) = if y > 0 { (get(x, y - 1), if x > 0 { get(x - 1, y - 1) } else { 0.0 }) } else { (0.0, 0.0) };
            o.a[y * o.w + x] = (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + d * fx) * fy;
        }
    }
    o
}

fn fill_paint(l: &Layout, st: &Style, to_px: &Mat) -> Paint {
    let Some((second, angle)) = st.gradient else { return Paint::flat(st.color) };
    let x0 = l.lines.iter().map(|l| l.x0).fold(f32::MAX, f32::min);
    let x1 = l.lines.iter().map(|l| l.x1).fold(f32::MIN, f32::max);
    let (y0, y1) = (l.lines[0].base - l.cap, l.lines[l.lines.len() - 1].base + 0.08 * l.size);
    let (a, b) = (to_px.at([x0, y0]), to_px.at([x1, y1]));
    let (s, c) = angle.to_radians().sin_cos();
    let len = ((b[0] - a[0]) * c.abs() + (b[1] - a[1]) * s.abs()).max(1.0);
    let (dx, dy) = (c / len, s / len);
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    Paint::Ramp { colors: Arc::new(ramp(&[(0.0, st.color), (1.0, second)], 257)), dx, dy, c: 0.5 - mid[0] * dx - mid[1] * dy }
}

/// Colour steps mixed evenly to the eye. Premultiplied.
pub fn ramp(stops: &[(f32, [f32; 4])], n: usize) -> Vec<Px> {
    let labs: Vec<(f32, [f32; 4])> = stops.iter().map(|(t, c)| (*t, to_lab(*c))).collect();
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let j = labs.partition_point(|s| s.0 <= t).clamp(1, labs.len() - 1);
            let (a, b) = (&labs[j - 1], &labs[j]);
            let k = ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
            from_lab(mix_lab(a.1, b.1, k))
        })
        .collect()
}

/// Mixes by weight of alpha, so a clear colour does not tint the other.
pub fn mix_lab(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let alpha = a[3] + (b[3] - a[3]) * t;
    let k = if alpha > 1e-6 { b[3] * t / alpha } else { t };
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, alpha]
}

/// Working colour to Oklab, alpha kept.
pub fn to_lab(c: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = [c[0], c[1], c[2]].map(vv_frame::color::to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        c[3],
    ]
}

/// Oklab to a premultiplied working pixel.
pub fn from_lab(c: [f32; 4]) -> Px {
    let l = (c[0] + 0.396_337_78 * c[1] + 0.215_803_76 * c[2]).powi(3);
    let m = (c[0] - 0.105_561_346 * c[1] - 0.063_854_17 * c[2]).powi(3);
    let s = (c[0] - 0.089_484_18 * c[1] - 1.291_485_5 * c[2]).powi(3);
    let rgb = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    vv_frame::premultiply(rgb.map(|v| vv_frame::color::from_linear(v.max(0.0))), c[3])
}

fn plate_path(l: &Layout, st: &Style, align: Align, pose: BoxPose) -> (Vec<Command>, f32) {
    let [x0, y0, x1, y1] = plate_box(l, st.box_padding);
    let (w, h) = (x1 - x0, y1 - y0);
    let full = |k: f32| raster::rect(x0, y0, w * k, h, st.box_radius);
    match pose {
        BoxPose::Fade(a) => (full(1.0), a),
        BoxPose::Wipe(k) if k <= 0.003 => (vec![], 0.0),
        BoxPose::Wipe(k) => {
            let x = match align {
                Align::Left => x0,
                Align::Center => x0 + w * (1.0 - k) * 0.5,
                Align::Right => x1 - w * k,
            };
            (raster::rect(x, y0, w * k, h, st.box_radius), 1.0)
        }
        BoxPose::Grow(k) => {
            let z = 0.7 + 0.3 * k;
            let c = [(x0 + x1) * 0.5, (y0 + y1) * 0.5];
            (raster::transform(&full(1.0), &Mat::scale(z, z).about(c[0], c[1])), k)
        }
    }
}

fn caret_path(l: &Layout, c: &Caret) -> Vec<Command> {
    let base = l.lines[c.line].base;
    raster::rect(c.x, base - l.cap - 0.09 * l.size, c.width, l.cap + 0.18 * l.size, 0.0)
}

/// Shifted strips and split colours.
fn broken(f: &Frame, amount: f32, step: u32, size: f32, seed: u32) -> Frame {
    let rnd = |a: u32, b: u32| super::rnd(seed ^ 0x51, step.wrapping_mul(31).wrapping_add(a), b);
    let split = (size * 0.09 * amount * (0.5 + rnd(0, 1))).max(1.0) * if rnd(0, 2) < 0.5 { -1.0 } else { 1.0 };
    let h = f.height();
    let mut shift = vec![0.0f32; h];
    let count = 3 + (rnd(0, 3) * 5.0) as u32;
    for i in 1..=count {
        let y = (rnd(i, 1) * h as f32) as usize;
        let t = ((0.02 + 0.13 * rnd(i, 2)) * h as f32).max(2.0) as usize;
        let d = (rnd(i, 3) - 0.5) * size * 0.9 * amount;
        shift[y..(y + t).min(h)].iter_mut().for_each(|v| *v = d);
    }
    let mut out = Frame::raw(f.width(), h);
    out.rows_mut().for_each(|(y, row)| {
        let src = f.row(y);
        let get = |x: f32| {
            let i = x.floor();
            let t = x - i;
            let at = |i: i64| if i < 0 || i >= src.len() as i64 { [0.0; 4] } else { src[i as usize] };
            raster::mix(at(i as i64), at(i as i64 + 1), t)
        };
        for (x, o) in row.iter_mut().enumerate() {
            let x = x as f32 - shift[y];
            let (a, b) = (get(x - split), get(x + split));
            // Red comes from one side, green and blue from the other.
            *o = [a[0], b[1], b[2], a[3].max(b[3])];
        }
    });
    out
}
