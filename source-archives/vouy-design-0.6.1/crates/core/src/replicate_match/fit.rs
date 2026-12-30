//! Finds the font, size, weight, spacing and place of words in a picture.
//!
//! The words are drawn with the outlines of the app and compared with the ink of the original. Its colour
//! is worked out for each try, so a light font in black is not mistaken for a heavy one in grey.

use std::time::{Duration, Instant};

use vds_doc::{LineHeight, Node, NodeId, NodeKind, PathCmd, TextAlignH, TextAutoResize, TextProps, TextStyle, Vec2};
use vds_engine::textmeasure::measure;
use vds_render::tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Transform};
use vds_render::{text_geometry, text_runs};

use super::draw;
use super::score::common;
use super::{Area, Picture, Pixel, distance, seen};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Placement;

const MAX_WORDS: usize = 2000;
const MAX_AREA: usize = 2_000_000;
/// Clear pixels around the ink in which a try may be wrong.
const PAD: usize = 4;
const WEIGHTS: [u16; 9] = [100, 200, 300, 400, 500, 600, 700, 800, 900];
/// The size at which widths are measured first.
const REFERENCE: f32 = 100.;
const SIZES: std::ops::RangeInclusive<f32> = 1. ..=2000.;

pub struct Ask<'a> {
    pub original: &'a Picture,
    pub area: Area,
    pub scale: f32,
    pub words: &'a str,
    pub families: Vec<String>,
    /// Case, features and paragraph settings of a layer that the text will go into.
    pub like: Option<&'a TextProps>,
    /// No new font is begun after this time, and three times as much is the most that is taken.
    pub patience: Duration,
}

/// One way to draw the words. Lengths are in units of the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub size: f32,
    pub spacing: f32,
    /// Only for several lines. One line does not show it.
    pub line_height: Option<f32>,
    pub align: TextAlignH,
    pub color: [u8; 3],
    /// Place of a text layer that hugs its words.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The words with a line break where the original has one.
    pub lines: String,
    /// The box of the drawn letters.
    pub ink: [f32; 4],
    /// Difference that is left, as a share of the ink. 0 is a perfect fit.
    pub left: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub best: Vec<Fit>,
    pub families_tried: usize,
    pub out_of_time: bool,
}

/// The original around its ink: how far each pixel is from the background towards the ink.
struct Target {
    w: usize,
    h: usize,
    /// Left and top of the crop in the original.
    at: (f32, f32),
    ink: Vec<f32>,
    energy: f64,
    ground: [f32; 3],
    towards: [f32; 3],
    /// Rows with ink of each line, from the top of the crop.
    rows: Vec<(f32, f32)>,
    /// The left and right end of each line.
    ends: Vec<(f32, f32)>,
}

impl Target {
    fn read(p: &Picture, area: &Area) -> Option<Self> {
        let ground = common(p, area).0;
        let [gr, gg, gb] = seen(ground).map(f32::from);
        let off = |c: Pixel| {
            let [r, g, b] = seen(c).map(f32::from);
            [r - gr, g - gg, b - gb]
        };
        let mut most = 0;
        for y in area.y0..area.y1 {
            most = p.row(y, area).iter().map(|c| distance(*c, ground)).max().unwrap_or(0).max(most);
        }
        if most < 12 {
            return None;
        }
        let mut towards = [0_f64; 3];
        let mut bounds: Option<Area> = None;
        for y in area.y0..area.y1 {
            for (i, c) in p.row(y, area).iter().enumerate() {
                let d = distance(*c, ground);
                if f32::from(d) >= f32::from(most) * 0.6 {
                    off(*c).iter().zip(&mut towards).for_each(|(v, t)| *t += f64::from(*v));
                }
                if f32::from(d) >= f32::from(most) * 0.08 {
                    let one = Area { x0: area.x0 + i, y0: y, x1: area.x0 + i + 1, y1: y + 1 };
                    bounds = Some(bounds.map_or(one, |b| b.joined(&one)));
                }
            }
        }
        let length = towards.iter().map(|v| v * v).sum::<f64>().sqrt();
        if length < 1. {
            return None;
        }
        let towards = towards.map(|v| (v / length) as f32);
        let crop = bounds?.grown(PAD, p.w, p.h);
        let mut ink = Vec::with_capacity(crop.size());
        for y in crop.y0..crop.y1 {
            // What is outside the asked area does not belong to the words.
            let inside = (area.y0..area.y1).contains(&y);
            for (i, c) in p.row(y, &crop).iter().enumerate() {
                let o = off(*c);
                let there = inside && (area.x0..area.x1).contains(&(crop.x0 + i));
                ink.push(if there { o[0] * towards[0] + o[1] * towards[1] + o[2] * towards[2] } else { 0. });
            }
        }
        let energy = ink.iter().map(|v| f64::from(*v) * f64::from(*v)).sum();
        let mut out = Self {
            w: crop.w(),
            h: crop.h(),
            at: (crop.x0 as f32, crop.y0 as f32),
            ink,
            energy,
            ground: [gr, gg, gb],
            towards,
            rows: Vec::new(),
            ends: Vec::new(),
        };
        out.find_lines();
        (!out.rows.is_empty()).then_some(out)
    }

    fn find_lines(&mut self) {
        let top = self.ink.iter().copied().fold(0., f32::max);
        let floor = top * 0.08;
        // The edge of a letter covers part of a pixel. The strongest pixel says how much.
        let row = |y: usize| self.ink[y * self.w..(y + 1) * self.w].iter().copied().fold(0., f32::max);
        let mut rows: Vec<(usize, usize)> = Vec::new();
        for y in (0..self.h).filter(|y| row(*y) > floor) {
            match rows.last_mut() {
                Some(r) if r.1 == y => r.1 = y + 1,
                _ => rows.push((y, y + 1)),
            }
        }
        // Dots and accents belong to the line they are next to.
        let tallest = rows.iter().map(|r| r.1 - r.0).max().unwrap_or(0);
        let mut joined: Vec<(usize, usize)> = Vec::new();
        for r in rows {
            let small = |r: &(usize, usize)| (r.1 - r.0) * 3 < tallest;
            match joined.last_mut() {
                Some(l) if (small(&r) || small(l)) && (r.0 - l.1) * 3 < tallest.max(3) => l.1 = r.1,
                _ => joined.push(r),
            }
        }
        for (y0, y1) in joined {
            let (mut x0, mut x1) = (self.w, 0);
            for y in y0..y1 {
                for x in (0..self.w).filter(|x| self.ink[y * self.w + x] > floor) {
                    (x0, x1) = (x0.min(x), x1.max(x + 1));
                }
            }
            if x1 > x0 {
                self.rows.push((y0 as f32, y1 as f32));
                self.ends.push((x0 as f32, x1 as f32));
            }
        }
    }

    fn bounds(&self) -> [f32; 4] {
        let x0 = self.ends.iter().map(|e| e.0).fold(f32::MAX, f32::min);
        let x1 = self.ends.iter().map(|e| e.1).fold(0., f32::max);
        [x0, self.rows[0].0, x1, self.rows[self.rows.len() - 1].1]
    }

    fn align(&self) -> TextAlignH {
        let spread = |f: &dyn Fn(&(f32, f32)) -> f32| {
            let (low, high) = self.ends.iter().map(f).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            high - low
        };
        let (left, center, right) = (spread(&|e| e.0), spread(&|e| (e.0 + e.1) / 2.), spread(&|e| e.1));
        if left <= center * 1.5 + 2. && left <= right * 1.5 + 2. {
            TextAlignH::Left
        } else if center <= right {
            TextAlignH::Center
        } else {
            TextAlignH::Right
        }
    }

    /// The share of ink that the drawn letters do not explain, and the best strength of their colour.
    fn compare(&self, drawn: &Pixmap) -> (f64, f64) {
        let (mut both, mut own) = (0., 0.);
        for (p, t) in drawn.pixels().iter().zip(&self.ink) {
            let c = p.alpha();
            if c > 0 {
                let c = f64::from(c) / 255.;
                both += c * f64::from(*t);
                own += c * c;
            }
        }
        if both <= 0. || own <= 0. {
            return (1., 0.);
        }
        (((self.energy - both * both / own) / self.energy).clamp(0., 1.), both / own)
    }

    fn color(&self, strength: f64) -> [u8; 3] {
        [0, 1, 2].map(|i| (f64::from(self.ground[i]) + f64::from(self.towards[i]) * strength).round().clamp(0., 255.) as u8)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Try {
    face: usize,
    size: f32,
    spacing: f32,
    line_height: Option<f32>,
    /// Where the layer starts, in units, from the top left of the crop.
    x: f32,
    y: f32,
}

struct Face {
    family: String,
    weight: u16,
    italic: bool,
    lines: String,
}

struct Search<'a> {
    scale: f32,
    words: &'a str,
    like: Option<&'a TextProps>,
    target: Target,
    faces: Vec<Face>,
    align: TextAlignH,
    sheet: Pixmap,
    /// Results are taken as they are from here on.
    until: Instant,
}

impl Search<'_> {
    fn props(&self, face: &Face, lines: &str, t: (f32, f32, Option<f32>)) -> TextProps {
        let mut p = self.like.cloned().unwrap_or_default();
        p.runs.clear();
        p.max_lines = None;
        p.content = lines.to_string();
        p.auto_resize = TextAutoResize::WidthAndHeight;
        p.style = TextStyle {
            font_family: face.family.clone(),
            font_weight: face.weight,
            italic: face.italic,
            font_size: t.0,
            letter_spacing: t.1,
            line_height: t.2.map_or(LineHeight::Auto, LineHeight::Pixels),
            align_h: self.align,
            paragraph_spacing: 0.,
            ..p.style
        };
        p
    }

    fn path(&self, t: &Try) -> Option<Path> {
        let face = &self.faces[t.face];
        let p = self.props(face, &face.lines, (t.size, t.spacing, t.line_height));
        let size = if face.lines.contains('\n') { measure(&p, None) } else { Vec2::new(1., 1.) };
        outline(&p, size)
    }

    /// Ink box in units for a layer at the origin.
    fn ink(&self, t: &Try) -> Option<[f32; 4]> {
        let b = self.path(t)?.compute_tight_bounds()?;
        Some([b.left(), b.top(), b.right(), b.bottom()])
    }

    fn judge(&mut self, t: &Try) -> f64 {
        self.path(t).map_or(1., |p| self.judge_path(&p, t.x, t.y).0)
    }

    fn judge_path(&mut self, path: &Path, x: f32, y: f32) -> (f64, f64) {
        self.sheet.data_mut().fill(0);
        let s = self.scale;
        // Whole pixels of the crop keep the letters on the raster of the original.
        let ts = Transform::from_row(s, 0., 0., s, x * s, y * s);
        self.sheet.fill_path(path, &Paint::default(), FillRule::Winding, ts, None);
        self.target.compare(&self.sheet)
    }

    /// Puts the middle of the drawn ink on the middle of the ink in the picture.
    fn centre(&self, t: &mut Try) -> Option<()> {
        let (b, want, s) = (self.ink(t)?, self.target.bounds(), self.scale);
        t.x = (want[0] + want[2]) / 2. / s - (b[0] + b[2]) / 2.;
        t.y = (want[1] + want[3]) / 2. / s - (b[1] + b[3]) / 2.;
        Some(())
    }

    /// Breaks the words where the lines of the picture end, and guesses the size from their width.
    fn break_lines(&self, face: &Face) -> Option<(String, f32)> {
        let width = |text: &str| measure(&self.props(face, text, (REFERENCE, 0., None)), None).x / REFERENCE;
        let words = self.words;
        let widths: Vec<f32> = self.target.ends.iter().map(|(a, b)| (b - a) / self.scale).collect();
        let whole: f32 = widths.iter().sum();
        if words.contains('\n') || widths.len() == 1 {
            let lines: f32 = words.lines().map(width).fold(0., f32::max);
            let widest = widths.iter().copied().fold(0., f32::max);
            return (lines > 0.).then(|| (words.to_string(), widest / lines));
        }
        let all: Vec<&str> = words.split_whitespace().collect();
        let each: Vec<f32> = all.iter().map(|w| width(w)).collect();
        let space = (width("n n") - width("nn")).max(0.);
        let total: f32 = each.iter().sum::<f32>() + space * (all.len().saturating_sub(widths.len())) as f32;
        let size = whole / total.max(0.01);
        let mut best: Option<(f32, String)> = None;
        for step in -10..=10 {
            let size = size * (1. + step as f32 * 0.012);
            let limit = widths.iter().copied().fold(0., f32::max) / size + 0.12;
            let (mut lines, mut long) = (vec![String::new()], vec![0_f32]);
            for (w, l) in all.iter().zip(&each) {
                let (line, at) = (lines.last_mut()?, long.last_mut()?);
                if line.is_empty() || *at + space + l <= limit {
                    *at += if line.is_empty() { *l } else { space + l };
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(w);
                } else {
                    lines.push((*w).to_string());
                    long.push(*l);
                }
            }
            if lines.len() != widths.len() {
                continue;
            }
            let off: f32 = long.iter().zip(&widths).map(|(l, w)| (l * size - w).abs()).sum();
            if best.as_ref().is_none_or(|(b, _)| off < *b) {
                best = Some((off, lines.join("\n")));
            }
        }
        best.map(|(_, lines)| (lines, size))
    }

    fn look_at(&mut self, family: &str, weight: u16, italic: bool) -> Option<(f64, Try)> {
        self.faces.push(Face { family: family.to_string(), weight, italic, lines: String::new() });
        self.first_tries(self.faces.len() - 1).into_iter().next()
    }

    /// The size and spacing that give the ink its width and height, and some around them.
    fn first_tries(&mut self, face: usize) -> Vec<(f64, Try)> {
        let Some((lines, by_width)) = self.break_lines(&self.faces[face]) else { return Vec::new() };
        self.faces[face].lines = lines;
        let several = self.faces[face].lines.lines().count() > 1;
        let base = Try { face, size: REFERENCE, spacing: 0., line_height: several.then_some(REFERENCE), x: 0., y: 0. };
        let (Some(plain), Some(wide)) = (self.ink(&base), self.ink(&Try { spacing: 10., ..base.clone() })) else { return Vec::new() };
        let (width, height) = (plain[2] - plain[0], plain[3] - plain[1]);
        let gaps = (wide[2] - wide[0] - width) / 10.;
        if width <= 0. || height <= 0. {
            return Vec::new();
        }
        let count = self.faces[face].lines.lines().count() as f32;
        // Several lines: the height without the steps from line to line.
        let one = if several { height - (count - 1.) * REFERENCE } else { height };
        let b = self.target.bounds();
        let (tw, th) = ((b[2] - b[0]) / self.scale, (b[3] - b[1]) / self.scale);
        let mut sizes = vec![tw / width * REFERENCE, by_width];
        let by_height = if several { by_width } else { th / height * REFERENCE };
        let step = (0.7 / th * self.scale.recip()).clamp(0.015, 0.05);
        sizes.extend((-3..=3).map(|i| by_height * (1. + i as f32 * step)));
        let mut out = Vec::new();
        for size in sizes.into_iter().filter(|s| SIZES.contains(s)) {
            let spacing = if gaps > 0.5 { ((tw - width * size / REFERENCE) / gaps).clamp(-0.2 * size, size) } else { 0. };
            let line_height = several.then(|| ((th - one * size / REFERENCE) / (count - 1.)).max(1.));
            let mut t = Try { face, size, spacing, line_height, x: 0., y: 0. };
            if self.centre(&mut t).is_some() {
                out.push((self.judge(&t), t));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Moves one value at a time for as long as that helps.
    fn refine(&mut self, mut best: (f64, Try), place_only: bool, finest: f32) -> (f64, Try) {
        let unit = 1. / self.scale;
        let mut step = 0.5;
        while step >= finest && best.0 > 1e-7 && Instant::now() < self.until {
            let mut better = false;
            let mut around: Vec<Try> = Vec::new();
            for sign in [-1., 1.] {
                let by = sign * step * unit;
                let t = &best.1;
                around.push(Try { x: t.x + by, ..t.clone() });
                around.push(Try { y: t.y + by, ..t.clone() });
                if !place_only {
                    let mut size = Try { size: t.size + by * 0.5, ..t.clone() };
                    // The words keep their width and middle while the size changes.
                    if let (Some(a), Some(b)) = (self.ink(t), self.ink(&size)) {
                        size.x += (a[0] + a[2] - b[0] - b[2]) / 2.;
                        size.y += (a[1] + a[3] - b[1] - b[3]) / 2.;
                        let glyphs = self.faces[t.face].lines.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(2) as f32 - 1.;
                        let kept = (a[2] - a[0] - b[2] + b[0]) / glyphs;
                        around.push(Try { spacing: size.spacing + kept, x: size.x - kept * glyphs / 2., ..size.clone() });
                    }
                    around.push(size);
                    around.push(Try { spacing: t.spacing + by * 0.1, ..t.clone() });
                    around.push(Try { spacing: t.spacing + by * 0.02, ..t.clone() });
                    if let Some(l) = t.line_height {
                        around.push(Try { line_height: Some((l + by).max(1.)), ..t.clone() });
                    }
                }
            }
            for t in around.into_iter().filter(|t| SIZES.contains(&t.size)) {
                let left = self.judge(&t);
                if left < best.0 {
                    best = (left, t);
                    better = true;
                }
            }
            if !better {
                step /= 2.;
            }
        }
        best
    }

    /// Designs mostly use round numbers. Takes them when they fit at least about as well.
    fn rounded(&mut self, best: (f64, Try)) -> (f64, Try) {
        let t = best.1.clone();
        let mut sizes: Vec<f32> = vec![t.size.round(), (t.size * 2.).round() / 2., t.size.round() - 1., t.size.round() + 1.];
        sizes.push((t.size * 10.).round() / 10.);
        let mut found: Vec<(f64, u8, Try)> = Vec::new();
        let middle = self.ink(&t);
        let mut seen: Vec<(u32, u32)> = Vec::new();
        for size in sizes.into_iter().filter(|s| SIZES.contains(s) && (s - t.size).abs() < 1.6) {
            let em = (t.spacing / size * 100.).round() / 100. * size;
            for (rough, spacing) in [(0, 0.), (1, (t.spacing * 2.).round() / 2.), (1, (t.spacing * 10.).round() / 10.), (2, em)] {
                if Instant::now() > self.until || (spacing - t.spacing).abs() > 0.03 * size || seen.contains(&(size.to_bits(), f32::to_bits(spacing + 0.))) {
                    continue;
                }
                seen.push((size.to_bits(), f32::to_bits(spacing + 0.)));
                let rough = rough + if size.fract() == 0. { 0 } else { 1 };
                let mut one = Try { size, spacing, line_height: t.line_height.map(|l| l.round().max(1.)), ..t.clone() };
                if let (Some(a), Some(b)) = (middle, self.ink(&one)) {
                    one.x += (a[0] + a[2] - b[0] - b[2]) / 2.;
                    one.y += (a[1] + a[3] - b[1] - b[3]) / 2.;
                }
                let Some(path) = self.path(&one) else { continue };
                // Layers mostly start at whole units too.
                let (at, scale) = (self.target.at, self.scale);
                let near = |v: f32, at: f32| [0., 0.5].map(|half| (v + at / scale - half).round() + half - at / scale);
                let mut places = vec![(one.x, one.y)];
                for x in near(one.x, at.0).into_iter().chain([one.x]) {
                    for y in near(one.y, at.1).into_iter().chain([one.y]) {
                        places.push((x, y));
                    }
                }
                let first = places
                    .into_iter()
                    .map(|(x, y)| (self.judge_path(&path, x, y).0, Try { x, y, ..one.clone() }))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap_or((1., one));
                let (left, one) = self.refine(first, true, 0.1);
                found.push((left, rough, one));
            }
        }
        let least = found.iter().map(|f| f.0).fold(best.0, f64::min);
        let good = found.into_iter().filter(|f| f.0 <= least * 1.1 + 0.0005);
        good.min_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0))).map_or(best, |(left, _, t)| (left, t))
    }

    fn answer(&mut self, (_, t): (f64, Try)) -> Option<Fit> {
        let path = self.path(&t)?;
        let (left, strength) = self.judge_path(&path, t.x, t.y);
        let face = &self.faces[t.face];
        let size = measure(&self.props(face, &face.lines, (t.size, t.spacing, t.line_height)), None);
        let b = path.compute_tight_bounds()?;
        let (x, y) = (t.x + self.target.at.0 / self.scale, t.y + self.target.at.1 / self.scale);
        Some(Fit {
            family: face.family.clone(),
            weight: face.weight,
            italic: face.italic,
            size: tidy(t.size),
            spacing: tidy(t.spacing),
            line_height: t.line_height.map(tidy),
            align: self.align,
            color: self.target.color(strength),
            x: tidy(x),
            y: tidy(y),
            w: size.x,
            h: size.y,
            lines: face.lines.clone(),
            ink: [b.left() + x, b.top() + y, b.right() + x, b.bottom() + y],
            left,
        })
    }
}

fn tidy(v: f32) -> f32 {
    (v * 1000.).round() / 1000. + 0.
}

/// All letters of a text layer as one path, in its own coordinates.
fn outline(p: &TextProps, size: Vec2) -> Option<Path> {
    let mut b = PathBuilder::new();
    for span in text_runs(p, size).lines.iter().flat_map(|l| &l.spans) {
        for c in &span.outline {
            match c {
                PathCmd::MoveTo(p) => b.move_to(p.x, p.y),
                PathCmd::LineTo(p) => b.line_to(p.x, p.y),
                PathCmd::QuadTo(c, p) => b.quad_to(c.x, c.y, p.x, p.y),
                PathCmd::CubicTo(c, d, p) => b.cubic_to(c.x, c.y, d.x, d.y, p.x, p.y),
                PathCmd::Close => b.close(),
            }
        }
    }
    b.finish()
}

/// The three fonts and settings that come closest to the words in the picture.
pub fn fit_text(ask: &Ask) -> EditResult<Found> {
    let words = ask.words.trim();
    if words.is_empty() || words.len() > MAX_WORDS {
        return Err(EditError::invalid(format!("Give the words of the text, at most {MAX_WORDS} bytes.")));
    }
    if ask.area.size() > MAX_AREA {
        return Err(EditError::invalid("The region is too large. Give the box around one text."));
    }
    let target =
        Target::read(ask.original, &ask.area).ok_or_else(|| EditError::invalid("The original has nothing to read in this region. It has one even colour."))?;
    let count = words.lines().count();
    if count > 1 && count != target.rows.len() {
        return Err(EditError::invalid(format!(
            "The words have {count} lines, but the original shows {} in this region. Give the box around the text alone, or leave out the line breaks.",
            target.rows.len()
        )));
    }
    let sheet = Pixmap::new(target.w as u32, target.h as u32).ok_or_else(|| EditError::invalid("The region is too large."))?;
    let align = if target.rows.len() > 1 { target.align() } else { TextAlignH::Left };
    let start = Instant::now();
    let until = start + ask.patience * 3;
    let mut s = Search { scale: ask.scale, words, like: ask.like, target, faces: Vec::new(), align, sheet, until };
    let late = || start.elapsed() > ask.patience;

    // One look at each font in two weights.
    let mut first: Vec<(f64, Try)> = Vec::new();
    let (mut tried, mut out_of_time) = (0, false);
    for family in &ask.families {
        if tried > 0 && late() {
            out_of_time = true;
            break;
        }
        tried += 1;
        for weight in [400, 700] {
            first.extend(s.look_at(family, weight, false));
        }
    }
    first.sort_by(|a, b| a.0.total_cmp(&b.0));
    if first.is_empty() {
        return Err(EditError::invalid("These words cannot be laid out like the text in this region. Check the words and the region."));
    }
    let mut families: Vec<String> = Vec::new();
    for (_, t) in &first {
        let name = &s.faces[t.face].family;
        if !families.contains(name) && families.len() < 4 {
            families.push(name.clone());
        }
    }
    // The other weights and italics of the best ones.
    for family in &families {
        for (weight, italic) in WEIGHTS.map(|w| (w, false)).into_iter().chain([(400, true), (700, true)]) {
            if (italic || !matches!(weight, 400 | 700)) && Instant::now() < until {
                first.extend(s.look_at(family, weight, italic));
            }
        }
    }
    first.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut kept: Vec<(f64, Try)> = Vec::new();
    for one in first {
        // A font without this weight is drawn in the one next to it.
        let same = |k: &&(f64, Try)| s.faces[k.1.face].family == s.faces[one.1.face].family && (k.0 - one.0).abs() < 1e-9;
        match kept.iter().position(|k| same(&k)) {
            Some(i) => {
                let usual = |t: &Try| s.faces[t.face].weight.abs_diff(400).min(s.faces[t.face].weight.abs_diff(700));
                if usual(&one.1) < usual(&kept[i].1) {
                    kept[i] = one;
                }
            }
            None if kept.len() < 7 => kept.push(one),
            None => {}
        }
    }
    let mut close: Vec<(f64, Try)> = kept.into_iter().map(|t| s.refine(t, false, 0.12)).collect();
    close.sort_by(|a, b| a.0.total_cmp(&b.0));
    close.truncate(4);
    let mut done: Vec<(f64, Try)> = close.into_iter().map(|t| s.rounded(t)).collect();
    done.sort_by(|a, b| a.0.total_cmp(&b.0));
    let best = done.into_iter().take(3).filter_map(|t| s.answer(t)).collect();
    Ok(Found { best, families_tried: tried, out_of_time: out_of_time || Instant::now() > until })
}

/// The fonts to look at when none are named: those in the app first, then the installed ones.
/// The original with what lies behind a text made even, when that is a gradient or a picture that the
/// design already has.
pub fn evened(e: &Editor, frame: NodeId, id: NodeId, original: &Picture, scale: f32, area: &Area) -> Option<Picture> {
    let mut doc = e.doc.clone();
    doc.get_mut(id)?.visible = false;
    let behind = draw(&doc, frame, scale, original.w, original.h).ok()?;
    let ground = common(&behind, area).0;
    let (mut uneven, mut alike) = (false, 0);
    for y in area.y0..area.y1 {
        for (b, o) in behind.row(y, area).iter().zip(original.row(y, area)) {
            uneven |= distance(*b, ground) > 2;
            alike += usize::from(distance(*b, *o) <= 6);
        }
    }
    if !uneven || alike * 5 < area.size() * 2 {
        return None;
    }
    let mut out = Picture { w: original.w, h: original.h, px: original.px.clone() };
    let g = seen(ground);
    for y in area.y0..area.y1 {
        for x in area.x0..area.x1 {
            let (o, b) = (seen(original.at(x, y)), seen(behind.at(x, y)));
            let [r, green, blue] = [0, 1, 2].map(|i| (i16::from(o[i]) - i16::from(b[i]) + i16::from(g[i])).clamp(0, 255) as u8);
            out.px[y * original.w + x] = [r, green, blue, 255];
        }
    }
    Some(out)
}

pub fn all_families() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let known = vds_render::bundled_fonts().iter().map(|f| f.family.to_string());
    for family in known.chain(vds_render::available_families()) {
        let lower = family.to_lowercase();
        let signs = ["emoji", "symbol", "icon", "dingbat", "webdings", "wingdings"].iter().any(|s| lower.contains(s)) || family.starts_with('.');
        if !signs && !out.iter().any(|o| o.eq_ignore_ascii_case(&family)) {
            out.push(family);
        }
    }
    out
}

/// A width at which the words wrap where `lines` breaks them.
fn wrap_width(p: &TextProps, lines: &str) -> f32 {
    let width = |text: &str| {
        let mut p = TextProps { content: text.to_string(), auto_resize: TextAutoResize::WidthAndHeight, ..p.clone() };
        p.runs.clear();
        p.lists.clear();
        text_geometry(&p, Vec2::ZERO).width
    };
    let all: Vec<&str> = lines.lines().collect();
    let least = all.iter().map(|l| width(l)).fold(0., f32::max);
    let next = |w: &[&str]| w[1].split_whitespace().next().map(|word| width(&format!("{} {word}", w[0])));
    let most = all.windows(2).filter_map(next).fold(f32::MAX, f32::min);
    (least + ((most - least) / 2.).clamp(0.1, 8.)).ceil().min(most.max(least + 0.1))
}

/// Gives a text layer the font, size, spacing and place of a fit, as one undo step.
pub fn apply_fit(e: &mut Editor, frame: NodeId, id: NodeId, words: Option<&str>, fit: &Fit) -> EditResult {
    let several = fit.lines.contains('\n');
    e.one_step(|e| {
        if let Some(words) = words {
            e.set_text(id, words.trim())?;
        }
        let set = |s: &mut TextStyle| {
            s.font_family.clone_from(&fit.family);
            (s.font_weight, s.italic, s.font_size, s.letter_spacing) = (fit.weight, fit.italic, fit.size, fit.spacing);
            if let Some(l) = fit.line_height {
                (s.line_height, s.align_h) = (LineHeight::Pixels(l), fit.align);
            }
        };
        e.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                set(&mut t.style);
                t.runs.iter_mut().for_each(|r| set(&mut r.style));
            }
        })?;
        let flows = crate::ops::in_flow(&e.doc, id);
        let text = |e: &Editor| match e.node(id).map(|n| (n.kind.clone(), n.size)) {
            Ok((NodeKind::Text(t), size)) => Ok((t, size)),
            _ => Err(EditError::invalid("This layer has no text.")),
        };
        let (t, size) = text(e)?;
        if !flows {
            if several && !t.content.contains('\n') {
                e.place(&[id], Placement { w: Some(wrap_width(&t, &fit.lines)), ..Placement::default() })?;
                e.edit_nodes(&[id], |n| hug(n, TextAutoResize::Height))?;
            } else if text_geometry(&t, size).lines.len() != fit.lines.lines().count() {
                e.edit_nodes(&[id], |n| hug(n, TextAutoResize::WidthAndHeight))?;
            }
            let (t, size) = text(e)?;
            let to_frame = e.doc.world_transform(frame).invert().map(|m| m * e.doc.world_transform(id));
            let drawn = outline(&t, size).and_then(|p| p.compute_tight_bounds());
            let at = e.position_of(id)?;
            if let (Some(m), Some(b), Some(x), Some(y)) = (to_frame, drawn, at.x, at.y) {
                let now = m.apply(Vec2::new(b.left(), b.top()));
                let hundredth = |v: f32| (v * 100.).round() / 100.;
                let to = |v: f32, now: f32, want: f32| Some(hundredth(v + want - now));
                e.place(&[id], Placement { x: to(x, now.x, fit.ink[0]), y: to(y, now.y, fit.ink[1]), ..Placement::default() })?;
            }
        }
        Ok(())
    })
}

fn hug(n: &mut Node, mode: TextAutoResize) {
    if let NodeKind::Text(t) = &mut n.kind {
        t.auto_resize = mode;
    }
}
