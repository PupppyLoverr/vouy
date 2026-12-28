//! Fits a sequence into another shape by following faces and movement.
//!
//! The sequence is copied. In the copy each picture fills the new frame and is moved so that people stay in view: fixed where they
//! hardly move, along a line, or along a smooth path. Every shot is planned alone, so the picture never slides across a cut.
//!
//! Every copy is cut from the main film, also when a copy is open: a square made from a tall copy would have lost the sides.

mod again;
mod fit;
mod path;
mod variants;
mod watch;

use crate::{AiError, Plan, Progress, Result, Step, Toolbox};
use path::{Mode, Room, Sample};
use std::sync::Arc;
use vv_core::edit::{Target, TrackPatch};
use vv_core::*;
pub use fit::{Misfit, misfits};
pub use variants::{Ask, Film, Left, Version, plan_variants};
pub use watch::{Seen, Sight, watch};

/// Fits a sequence into another shape by following faces and motion. Writes position and scale keyframes in a copy of the sequence.
///
/// Reads the pictures that are used, which takes a while for long sequences. See [`plan_with`] for progress.
pub fn plan(project: &Project, sequence: Id, width: u32, height: u32) -> Result<Plan> {
    plan_with(project, sequence, width, height, &|_, _| true)
}

/// Like [`plan`], with progress and a way to stop.
pub fn plan_with(project: &Project, sequence: Id, width: u32, height: u32, progress: Progress) -> Result<Plan> {
    plan_using(project, sequence, width, height, &NoTools, progress)
}

/// Like [`plan_with`]. What is seen in the files is kept by `tools`, so the next plan takes it from there.
pub fn plan_using(project: &Project, sequence: Id, width: u32, height: u32, tools: &dyn Toolbox, progress: Progress) -> Result<Plan> {
    plan_shapes(project, sequence, &[[width, height]], tools, progress)
}

/// One copy for each shape, all of them from the main film.
pub fn plan_shapes(project: &Project, sequence: Id, sizes: &[[u32; 2]], tools: &dyn Toolbox, progress: Progress) -> Result<Plan> {
    let from = source(project, sequence);
    let film = project.sequence(from).ok_or_else(|| AiError::Invalid("This sequence is no longer in the project.".into()))?;
    let own = [film.settings.width, film.settings.height];
    let mut wanted: Vec<[u32; 2]> = vec![];
    for s in sizes.iter().map(|s| s.map(|v| v & !1)).filter(|s| *s != own) {
        if !wanted.contains(&s) {
            wanted.push(s);
        }
    }
    if wanted.is_empty() {
        let name = if from == sequence { "The sequence".to_string() } else { format!("The main film \"{}\"", film.name) };
        return Err(AiError::Invalid(format!("{name} is already {} by {}.", own[0], own[1])));
    }
    let album = watch::study(&needed_for(project, from, &wanted)?, tools, progress)?;
    let eyes = |item: &MediaItem, span: [f64; 2], _: usize, _: usize| Ok(album.get(&item.id).map(|s| s.sights(span)).unwrap_or_default());
    let shown = wanted.iter().map(|s| shape(s[0] as f64, s[1] as f64)).collect::<Vec<_>>();
    let mut d = crate::planners::kit::Draft::new(project, format!("Make {} copies: {}", wanted.len(), shown.join(", ")));
    let mut first = 0;
    for [w, h] in &wanted {
        let plan = plan_from(&d.project, from, *w, *h, &eyes)?;
        if wanted.len() == 1 {
            d.plan.title = plan.title.clone();
        }
        d.absorb(plan)?;
        if first == 0 {
            first = d.project.active_sequence;
        }
    }
    if wanted.len() > 1 {
        d.step("Open the first copy", "", 1.0).required = true;
        d.run(Command::SetActiveSequence { id: first })?;
    }
    if wanted.len() < sizes.len() && sizes.iter().any(|s| s.map(|v| v & !1) == own) {
        d.warn(format!("The main film is {} already, so it got no copy of that shape.", shape(own[0] as f64, own[1] as f64)));
    }
    if from != sequence {
        d.warn(format!("Cut from the main film \"{}\". What was changed only in the open copy is not in it.", film.name));
    }
    Ok(d.plan)
}

/// The film that a copy of this sequence is cut from: the main film. A version that has other words or another length is a
/// film of its own, so it is copied itself.
pub fn source(project: &Project, sequence: Id) -> Id {
    let mut at = sequence;
    for _ in &project.sequences {
        let up = project.sequence(at).and_then(|s| s.main.as_ref()).filter(|o| o.differs.iter().all(|d| is_shape(d)) && project.sequence(o.sequence).is_some());
        match up {
            Some(o) => at = o.sequence,
            None => break,
        }
    }
    at
}

/// The film at the root of all copies of a copy.
pub fn main_film(project: &Project, sequence: Id) -> Id {
    let mut at = sequence;
    for _ in &project.sequences {
        match project.sequence(at).and_then(|s| s.main.as_ref()).filter(|o| project.sequence(o.sequence).is_some()) {
            Some(o) => at = o.sequence,
            None => break,
        }
    }
    at
}

/// Whether the main film was changed after this copy was made from it. None for a film that is no copy.
pub fn behind(project: &Project, sequence: Id) -> Option<bool> {
    let o = project.sequence(sequence)?.main.as_ref()?;
    project.sequence(o.sequence)?;
    Some(o.print != project.print_of(o.sequence))
}

fn is_shape(text: &str) -> bool {
    text.split_once(':').or_else(|| text.split_once(" × ")).is_some_and(|(a, b)| a.parse::<f64>().is_ok() && b.parse::<f64>().is_ok())
}

/// Looks at what [`plan_shapes`] needs and makes no plan. `tools` keeps what is seen.
pub fn look(project: &Project, sequence: Id, sizes: &[[u32; 2]], tools: &dyn Toolbox, progress: Progress) -> Result<()> {
    watch::study(&needed_for(project, source(project, sequence), sizes)?, tools, progress).map(|_| ())
}

/// The files whose content matters for the new shape. Their analysis tells cuts to the frame.
pub fn footage(project: &Project, sequence: Id, width: u32, height: u32) -> Result<Vec<Id>> {
    footage_for(project, sequence, &[[width, height]])
}

/// Like [`footage`], for several shapes.
pub fn footage_for(project: &Project, sequence: Id, sizes: &[[u32; 2]]) -> Result<Vec<Id>> {
    Ok(needed_for(project, source(project, sequence), sizes)?.iter().map(|(m, _)| m.id).collect())
}

/// Seconds of footage that nobody looked at yet and that [`plan_shapes`] would look at first.
pub fn unseen(project: &Project, sequence: Id, sizes: &[[u32; 2]], tools: &dyn Toolbox) -> Result<f64> {
    Ok(watch::to_see(&needed_for(project, source(project, sequence), sizes)?, tools))
}

struct NoTools;

impl Toolbox for NoTools {
    fn asset(&self, _: &crate::AssetRequest) -> Result<MediaItem> {
        Err(AiError::Invalid("There is nothing to make files with.".into()))
    }
    fn find(&self, _: &str, _: &str) -> Vec<(String, String)> {
        vec![]
    }
    fn sound(&self, _: &MediaItem) -> Result<Vec<f32>> {
        Err(AiError::Invalid("There is nothing to listen with.".into()))
    }
    fn models(&self) -> std::path::PathBuf {
        Default::default()
    }
}

/// What any of these shapes needs. The shape that the film has already needs nothing.
fn needed_for(project: &Project, sequence: Id, sizes: &[[u32; 2]]) -> Result<Vec<(Arc<MediaItem>, Vec<[f64; 2]>)>> {
    let mut out: Vec<(Arc<MediaItem>, Vec<[f64; 2]>)> = vec![];
    for [w, h] in sizes {
        for (item, spans) in needed(project, sequence, *w, *h)? {
            match out.iter_mut().find(|o| o.0.id == item.id) {
                Some(o) => spans.into_iter().for_each(|s| if !o.1.contains(&s) { o.1.push(s) }),
                None => out.push((item, spans)),
            }
        }
    }
    Ok(out)
}

/// The parts of files whose content matters for the new shape.
fn needed(project: &Project, sequence: Id, width: u32, height: u32) -> Result<Vec<(Arc<MediaItem>, Vec<[f64; 2]>)>> {
    let (s, old, new) = shapes(project, sequence, width, height)?;
    let mut out: Vec<(Arc<MediaItem>, Vec<[f64; 2]>)> = vec![];
    if alike(old, new) {
        return Ok(out);
    }
    let mut place: std::collections::HashMap<Id, usize> = Default::default();
    for clip in s.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips) {
        let Some(p) = Picture::of(project, &s, clip, old, new).filter(Picture::needs_eyes) else { continue };
        let item = p.item.clone().unwrap();
        let i = *place.entry(item.id).or_insert_with(|| {
            out.push((item, vec![]));
            out.len() - 1
        });
        out[i].1.push(p.span(clip, s.settings.rate));
    }
    Ok(out)
}

/// Shows what is in part of a media item, given in seconds. The numbers say which part of how many this is.
pub type Eyes<'a> = &'a dyn Fn(&MediaItem, [f64; 2], usize, usize) -> Result<Vec<Sight>>;

/// Like [`plan`], with the sights from elsewhere. An empty list falls back to the shots in the project.
pub fn plan_from(project: &Project, sequence: Id, width: u32, height: u32, eyes: Eyes) -> Result<Plan> {
    let (s, old, new) = shapes(project, sequence, width, height)?;
    if new == old {
        return Err(AiError::Invalid(format!("The sequence is already {width} by {height}.")));
    }
    plan_copy(project, &s, old, new, &Copy::default(), eyes)
}

/// What a copy gets besides its shape.
#[derive(Default)]
struct Copy<'a> {
    name: Option<String>,
    /// Other words for titles, by the clips of the film that is copied.
    words: &'a [Words],
    differs: Vec<String>,
}

/// New words for one field of a title. A text that nobody noted a design for has the field "text".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub clip: Id,
    pub field: String,
    pub text: String,
}

fn plan_copy(project: &Project, s: &Sequence, old: [f64; 2], new: [f64; 2], copy: &Copy, eyes: Eyes) -> Result<Plan> {
    let same_shape = alike(old, new);

    let mut found: Vec<Found> = vec![];
    for (t, track) in s.tracks.iter().enumerate().filter(|(_, t)| t.kind == TrackKind::Video) {
        for (c, clip) in track.clips.iter().enumerate() {
            let part = if same_shape { None } else { Picture::of(project, s, clip, old, new) };
            found.push(Found { track: t, clip: c, part, layout: None });
        }
    }
    let watched = found.iter().filter(|f| f.part.as_ref().is_some_and(Picture::needs_eyes)).count();
    let mut n = 0;
    for f in &mut found {
        let Some(p) = &f.part else { continue };
        let clip = &s.tracks[f.track].clips[f.clip];
        let sights = if p.needs_eyes() {
            n += 1;
            eyes(p.item.as_deref().unwrap(), p.span(clip, s.settings.rate), n - 1, watched)?
        } else {
            vec![]
        };
        f.layout = Some(p.arrange(clip, s.settings.rate, &sights));
    }
    write(project, s, old, new, found, copy)
}

/// The sequence with its size and the new one.
fn shapes(project: &Project, sequence: Id, width: u32, height: u32) -> Result<(Arc<Sequence>, [f64; 2], [f64; 2])> {
    let s = project.sequence(sequence).ok_or_else(|| AiError::Invalid("This sequence is no longer in the project.".into()))?.clone();
    if !(16..=16384).contains(&width) || !(16..=16384).contains(&height) {
        return Err(AiError::Invalid("Choose a width and height between 16 and 16384 pixels.".into()));
    }
    // Most video formats need even sides.
    let new = [(width & !1) as f64, (height & !1) as f64];
    let old = [s.settings.width as f64, s.settings.height as f64];
    Ok((s, old, new))
}

fn alike(old: [f64; 2], new: [f64; 2]) -> bool {
    (new[0] / new[1] / (old[0] / old[1]) - 1.0).abs() < 0.01
}

struct Found {
    track: usize,
    clip: usize,
    part: Option<Picture>,
    layout: Option<Layout>,
}

/// A clip whose picture fills the frame, so it has to be framed again.
struct Picture {
    item: Option<Arc<MediaItem>>,
    /// Added to clip source seconds to get media seconds.
    offset: f64,
    size: [f64; 2],
    new: [f64; 2],
    /// What the clip shows of its media now, as `[x0, y0, x1, y1]`, by clip frame. More than one when the clip moves by itself.
    shown: Vec<(i64, [f64; 4], Ease)>,
}

/// New keys for one clip: frame, centre, zoom and the way to the next key.
struct Layout {
    keys: Vec<(i64, [f64; 2], f64, Ease)>,
    shots: Vec<path::Framing>,
    /// The clip had its own movement, which was kept.
    own: bool,
}

fn number(m: &ParamMap, key: &str, frame: f64, fps: f64) -> f64 {
    registry::TRANSFORM.value(m, key, frame, fps).num()
}

impl Picture {
    /// `None` for clips that lie on top of the picture, such as titles and inserts.
    fn of(p: &Project, s: &Sequence, clip: &Clip, old: [f64; 2], new: [f64; 2]) -> Option<Picture> {
        let (item, offset) = match &clip.content {
            Content::Media { media } => (Some(p.media(*media)?.clone()), 0.0),
            Content::Multicam { multicam, angle } => {
                let a = p.multicam(*multicam)?.angles.get(*angle)?;
                (Some(p.media(a.media)?.clone()), a.offset)
            }
            // A title is one clip with its layers inside. It lies on top of the picture like text does.
            Content::Sequence { .. } if p.title_of(clip).is_some() => return None,
            Content::Sequence { .. } => (None, 0.0),
            _ => return None,
        };
        let size = match (&item, &clip.content) {
            (Some(m), _) => [m.info.width as f64, m.info.height as f64],
            (None, Content::Sequence { sequence }) => p.sequence(*sequence).map(|n| [n.settings.width as f64, n.settings.height as f64])?,
            _ => return None,
        };
        let m = &clip.transform;
        let plain = clip.parent.is_none() && !clip.three_d && m.values().all(|p| p.expr.is_none());
        let zero = |k: &str| m.get(k).is_none_or(|p| p.keys.is_empty() && p.value.num().abs() < 1e-6);
        let whole = ["rotation", "skew", "crop_left", "crop_right", "crop_top", "crop_bottom", "corner_radius"].iter().all(|k| zero(k));
        if size[0] < 1.0 || size[1] < 1.0 || !plain || !whole {
            return None;
        }
        let fps = s.settings.rate.fps();
        let mut frames: Vec<(i64, Ease)> = vec![];
        for k in ["position", "scale", "anchor"].iter().filter_map(|k| m.get(*k)).flat_map(|p| &p.keys) {
            frames.push((k.t, k.ease));
        }
        frames.sort_by_key(|f| f.0);
        frames.dedup_by_key(|f| f.0);
        if frames.is_empty() {
            frames.push((0, Ease::Linear));
        }
        let fit = registry::TRANSFORM.value(m, "fit", 0.0, fps).text();
        let ratio = [old[0] / size[0], old[1] / size[1]];
        let base = match fit.as_str() {
            "fill" => [ratio[0].max(ratio[1]); 2],
            "none" => [1.0; 2],
            "stretch" => return None,
            _ => [ratio[0].min(ratio[1]); 2],
        };
        let mut shown = vec![];
        let mut covers = true;
        for (f, e) in frames {
            let at = |k: &str| registry::TRANSFORM.value(m, k, f as f64, fps).point();
            let (scale, pos, anchor) = (at("scale"), at("position"), at("anchor"));
            if (scale[0] - scale[1]).abs() > 0.5 {
                return None;
            }
            let layer: [f64; 2] = std::array::from_fn(|c| size[c] * base[c] * scale[c] / 100.0);
            let middle: [f64; 2] = std::array::from_fn(|c| pos[c] - anchor[c] * scale[c] / 100.0);
            // Either the frame is full, or the clip stands in the middle with borders.
            let full = (0..2).all(|c| layer[c] / 2.0 - middle[c].abs() >= old[c] / 2.0 - old[c] * 0.015);
            let framed = (0..2).any(|c| layer[c] >= old[c] * 0.985) && middle.iter().all(|v| v.abs() < 1.5);
            covers &= full || framed;
            let r: [f64; 4] = std::array::from_fn(|i| {
                let c = i % 2;
                let edge = if i < 2 { -old[c] / 2.0 } else { old[c] / 2.0 };
                ((edge - middle[c]) / layer[c] + 0.5).clamp(0.0, 1.0)
            });
            shown.push((f, r, e));
        }
        covers.then_some(Picture { item, offset, size, new, shown })
    }

    fn cover(&self) -> f64 {
        (self.new[0] / self.size[0]).max(self.new[1] / self.size[1])
    }

    fn least(&self) -> f64 {
        (self.new[0] / self.size[0]).min(self.new[1] / self.size[1]) / self.cover()
    }

    /// Whether anything is cut off, so that it matters what is in the picture.
    fn needs_eyes(&self) -> bool {
        self.item.is_some() && (self.shown.len() == 1 || self.breathes()) && self.least() < 0.98
    }

    /// Media seconds that the clip uses.
    fn span(&self, clip: &Clip, rate: Rate) -> [f64; 2] {
        let map = clip.time_map(rate);
        let step = (clip.duration / 200).max(1) as usize;
        let times = (0..clip.duration).step_by(step).chain([clip.duration - 1]).map(|f| map.at(f as f64) + self.offset);
        let (a, b) = times.fold((f64::MAX, f64::MIN), |r, t| (r.0.min(t), r.1.max(t)));
        [a.max(0.0), b.max(0.0)]
    }

    /// How much closer the user went than needed to fill the old frame.
    fn closeness(&self, r: [f64; 4]) -> f64 {
        // Across the side that is cut least.
        (1.0 / (r[2] - r[0]).max(r[3] - r[1]).max(0.01)).max(1.0)
    }

    /// A slow zoom about one place, as a rough cut gives its shots. It says nothing of where to look, so the subject is still found.
    fn breathes(&self) -> bool {
        let (first, close) = (self.shown[0].1, self.shown.iter().map(|s| self.closeness(s.1)));
        let (low, high) = close.fold((f64::MAX, 0.0_f64), |r, c| (r.0.min(c), r.1.max(c)));
        let still = |r: &[f64; 4]| (0..2).all(|c| (r[c] + r[c + 2] - first[c] - first[c + 2]).abs() < 0.06);
        self.shown.len() > 1 && self.shown[0].0 >= 0 && high < low * 1.25 && self.shown.iter().all(|s| still(&s.1))
    }

    /// Puts the slow zoom of the clip on top of the new framing.
    fn breathe(&self, keys: &[(i64, [f64; 2], f64, Ease)], close: f64, duration: i64) -> Vec<(i64, [f64; 2], f64, Ease)> {
        let nearer = |f: i64| {
            let i = self.shown.partition_point(|s| s.0 <= f);
            let zoom = |s: &(i64, [f64; 4], Ease)| self.closeness(s.1) / close;
            match (i.checked_sub(1).map(|i| &self.shown[i]), self.shown.get(i)) {
                (Some(a), Some(b)) => zoom(a) + (zoom(b) - zoom(a)) * (f - a.0) as f64 / (b.0 - a.0) as f64,
                (Some(s), None) | (None, Some(s)) => zoom(s),
                (None, None) => 1.0,
            }
        };
        let ease = |f: i64| self.shown.iter().find(|s| s.0 == f && keys.len() == 1).map_or(Ease::Linear, |s| s.2);
        let mut out = vec![];
        for (i, k) in keys.iter().enumerate() {
            let next = keys.get(i + 1);
            let end = next.map_or(i64::MAX, |n| n.0);
            out.push((k.0, k.1, k.2 * nearer(k.0), ease(k.0)));
            for f in self.shown.iter().map(|s| s.0).filter(|f| *f > k.0 && *f < end) {
                let (centre, zoom) = match next.filter(|_| k.3 != Ease::Hold) {
                    Some(n) => {
                        let part = (f - k.0) as f64 / (n.0 - k.0) as f64;
                        (std::array::from_fn(|c| k.1[c] + (n.1[c] - k.1[c]) * part), k.2 + (n.2 - k.2) * part)
                    }
                    None => (k.1, k.2),
                };
                out.push((f, centre, zoom * nearer(f), ease(f)));
            }
            // The picture stands until the cut, and only the zoom goes on.
            if k.3 == Ease::Hold && end <= duration {
                if out.last().is_some_and(|l| l.0 == end - 1) {
                    out.pop();
                }
                out.push((end - 1, k.1, k.2 * nearer(end - 1), Ease::Hold));
            }
        }
        out
    }

    fn arrange(&self, clip: &Clip, rate: Rate, sights: &[Sight]) -> Layout {
        let flips = ["flip_x", "flip_y"].map(|k| registry::TRANSFORM.value(&clip.transform, k, 0.0, 25.0).bool());
        let turn = |p: [f64; 2]| -> [f64; 2] { std::array::from_fn(|c| if flips[c] { 1.0 - p[c] } else { p[c] }) };
        let view = |zoom: f64| -> [f64; 2] { std::array::from_fn(|c| self.new[c] / (self.size[c] * self.cover() * zoom)) };
        let breathes = self.breathes();
        if self.shown.len() > 1 && !breathes {
            let keys = self
                .shown
                .iter()
                .map(|(f, r, e)| {
                    let zoom = self.closeness(*r);
                    let v = view(zoom);
                    let c = std::array::from_fn(|c| if v[c] >= 1.0 { 0.5 } else { ((r[c] + r[c + 2]) / 2.0).clamp(v[c] / 2.0, 1.0 - v[c] / 2.0) });
                    (*f, c, zoom, *e)
                })
                .collect();
            return Layout { keys, shots: vec![], own: true };
        }
        let fps = rate.fps();
        // The widest moment of a slow zoom, so that the subject stays inside all of it.
        let part = self.shown.iter().map(|s| s.1).min_by(|a, b| self.closeness(*a).total_cmp(&self.closeness(*b))).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let close = self.closeness(part);
        let size = self.size.map(|s| s * self.cover() * close);
        let room = Room { view: view(close), part, least: self.least() / close, size, fps };
        let shots = self.item.as_ref().and_then(|m| m.analysis.clone());
        let shots = shots.as_ref().map_or(&[][..], |a| &a.shots[..]);
        let map = clip.time_map(rate);
        let time = |f: i64| map.at(f as f64) + self.offset;
        let cuts: Vec<f64> = sights.iter().zip(sights.iter().skip(1)).filter(|s| s.1.cut).map(|s| (s.0.time + s.1.time) / 2.0).collect();
        // Known shots are exact to the frame. Cuts between two sights are only used without them.
        let scene = |f: i64| {
            let t = time(f) + 0.25 / fps;
            if shots.is_empty() { cuts.partition_point(|c| *c <= t) } else { shots.partition_point(|s| s.start <= t) }
        };
        let grid = (fps / 5.0).round().max(1.0) as i64;
        let mut keys: Vec<(i64, [f64; 2], f64, Ease)> = vec![];
        let mut out = vec![];
        let mut from = 0;
        while from < clip.duration {
            let id = scene(from);
            let to = (from..clip.duration).find(|f| scene(*f) != id).unwrap_or(clip.duration);
            let last = to - 1;
            let mut samples: Vec<Sample> = (from..to)
                .step_by(grid as usize)
                .filter_map(|f| {
                    let t = time(f);
                    let i = sights.partition_point(|s| s.time < t);
                    let near = [i.checked_sub(1), Some(i)]
                        .into_iter()
                        .flatten()
                        .filter_map(|i| sights.get(i))
                        .filter(|s| (s.time - t).abs() < 0.3 || sights.len() == 1);
                    // A sight from the other side of the cut would pull the picture away.
                    let same = |s: &&Sight| shots.is_empty() || shots.partition_point(|x| x.start <= s.time + 1e-3) == id;
                    let s = near.filter(same).min_by(|a, b| (a.time - t).abs().total_cmp(&(b.time - t).abs()))?;
                    let faces = s.faces.iter().map(|f| boxed(f, flips)).collect();
                    Some(Sample { f, faces, point: turn([s.point[0] as f64, s.point[1] as f64]), weight: s.weight as f64 })
                })
                .collect();
            if samples.is_empty() {
                let known = id.checked_sub(1).and_then(|i| shots.get(i));
                samples.push(known.map_or(Sample { f: from, point: [0.5; 2], ..Default::default() }, |s| Sample {
                    f: from,
                    faces: s.faces.iter().map(|f| boxed(f, flips)).collect(),
                    point: turn([s.focus[0] as f64, s.focus[1] as f64]),
                    weight: 0.5,
                }));
            }
            let framing = path::frame(&samples, [from, last], &room);
            for (i, k) in framing.keys.iter().enumerate() {
                let end = i + 1 == framing.keys.len();
                keys.push((k.0, k.1, framing.zoom * close, if end { Ease::Hold } else { Ease::Linear }));
            }
            out.push(framing);
            from = to;
        }
        // Shots that are framed alike need no keys between them.
        keys.dedup_by(|b, a| a.3 == Ease::Hold && b.3 == Ease::Hold && a.2 == b.2 && (0..2).all(|c| ((a.1[c] - b.1[c]) * size[c]).abs() < 0.5));
        if breathes {
            keys = self.breathe(&keys, close, clip.duration);
        }
        Layout { keys, shots: out, own: false }
    }

    /// Position in pixels and scale in percent for a clip that is set to fill.
    fn place(&self, centre: [f64; 2], zoom: f64) -> ([f64; 2], f64) {
        let round = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        (std::array::from_fn(|c| round((0.5 - centre[c]) * self.size[c] * self.cover() * zoom)), round(zoom * 100.0))
    }
}

fn boxed(f: &[f32; 4], flips: [bool; 2]) -> [f64; 4] {
    let [x, y, w, h] = f.map(|v| v as f64);
    [if flips[0] { 1.0 - x - w } else { x }, if flips[1] { 1.0 - y - h } else { y }, w, h]
}

/// Commands that run on a copy as they are written, so later ids are right.
struct Draft {
    project: Project,
    plan: Plan,
}

impl Draft {
    fn step(&mut self, title: String, reason: String, confidence: f64, at: Option<[i64; 2]>) {
        self.plan.steps.push(Step { title, reason, confidence: confidence.clamp(0.0, 1.0) as f32, at, ..Default::default() });
    }

    fn run(&mut self, command: Command) -> Result<Outcome> {
        let out = ops::apply(&mut self.project, &command).map_err(|e| AiError::Failed(format!("The new layout could not be written: {e}")))?;
        self.plan.steps.last_mut().unwrap().commands.push(command);
        Ok(out)
    }

    fn set(&mut self, clip: Id, key: &str, value: impl Into<Value>) -> Result<()> {
        self.run(Command::SetParam { clip, path: key.into(), value: value.into() }).map(|_| ())
    }

    fn key(&mut self, clip: Id, key: &str, frame: i64, value: impl Into<Value>, ease: Ease) -> Result<()> {
        self.run(Command::SetKey { clip, path: key.into(), frame, value: value.into(), ease: Some(ease) }).map(|_| ())
    }
}

fn shape(w: f64, h: f64) -> String {
    let known = [(9.0, 16.0), (1.0, 1.0), (4.0, 5.0), (16.0, 9.0), (4.0, 3.0), (3.0, 4.0), (21.0, 9.0), (2.0, 3.0), (3.0, 2.0)];
    known.iter().find(|k| (w / h / (k.0 / k.1) - 1.0).abs() < 0.01).map_or(format!("{w} × {h}"), |k| format!("{}:{}", k.0, k.1))
}

fn write(project: &Project, s: &Sequence, old: [f64; 2], new: [f64; 2], found: Vec<Found>, wish: &Copy) -> Result<Plan> {
    let form = if new[0] < new[1] * 0.98 { "tall" } else if new[0] > new[1] * 1.02 { "wide" } else { "square" };
    let title = format!("Make a {form} copy, {}", shape(new[0], new[1]));
    let mut d = Draft { project: project.clone(), plan: Plan { title, base_next_id: project.next_id, ..Default::default() } };
    d.step("Copy the sequence".into(), format!("The copy is {} × {} pixels. The original stays as it is.", new[0], new[1]), 1.0, None);
    let made = d.run(Command::DuplicateSequence { id: s.id, name: Some(wish.name.clone().unwrap_or_else(|| format!("{} {}", s.name, shape(new[0], new[1])))) })?;
    let copy =
        made.created.first().copied().filter(|id| d.project.sequence(*id).is_some()).or_else(|| d.project.sequences.last().map(|s| s.id)).unwrap_or_default();
    let settings = SequenceSettings { width: new[0] as u32, height: new[1] as u32, ..s.settings.clone() };
    d.run(Command::SetSequenceSettings { id: copy, settings })?;
    d.run(Command::SetActiveSequence { id: copy })?;
    // A copy of a copy names the same main film, and what the first copy did differently.
    let mut origin = s.main.clone().filter(|o| project.sequence(o.sequence).is_some()).unwrap_or_else(|| Origin { sequence: s.id, print: project.print_of(s.id), differs: vec![] });
    if origin.differs.iter().any(|d| is_shape(d)) && old != new {
        d.plan.warnings.push(format!("\"{}\" is a version with its own words or length, so the copy is cut from it and not from the main film. What its frame leaves out stays out.", s.name));
    }
    if old != new || !wish.differs.is_empty() {
        origin.differs.retain(|d| !is_shape(d));
        origin.differs.extend(wish.differs.iter().cloned());
        origin.differs.push(shape(new[0], new[1]));
    }
    d.run(Command::SetMain { sequence: copy, main: Some(origin) })?;
    let twin = d.project.sequence(copy).ok_or_else(|| AiError::Failed("The sequence could not be copied.".into()))?.clone();
    let ids: Vec<(Id, Vec<Id>)> = twin.tracks.iter().map(|t| (t.id, t.clips.iter().map(|c| c.id).collect())).collect();
    let locked: Vec<Id> = twin.tracks.iter().filter(|t| t.locked).map(|t| t.id).collect();
    let lock = |d: &mut Draft, id: Id, on: bool| d.run(Command::UpdateTrack { id, patch: TrackPatch { locked: Some(on), ..Default::default() } });
    for id in &locked {
        lock(&mut d, *id, false)?;
    }
    // Blurred copies lie on a track of their own, directly below.
    let borders = |f: &Found| f.layout.as_ref().is_some_and(|l| l.shots.iter().any(|s| s.zoom < 0.999));
    let mut under: Vec<usize> = found.iter().filter(|f| borders(f)).map(|f| f.track).collect();
    under.dedup();
    for t in under {
        let at = d.project.sequence(copy).and_then(|q| q.tracks_of(TrackKind::Video).position(|x| x.id == ids[t].0));
        let name = Some(format!("{} blurred", s.tracks[t].name));
        d.run(Command::AddTrack { sequence: copy, kind: TrackKind::Video, name, index: at, role: Some(TrackRole::Picture) })?;
    }
    d.plan.steps[0].required = true;

    let mut counts = [0usize; 5];
    for f in &found {
        let clip = &s.tracks[f.track].clips[f.clip];
        let id = ids[f.track].1[f.clip];
        let at = Some([clip.start, clip.end()]);
        let name = if clip.name.is_empty() { "Clip".to_owned() } else { clip.name.clone() };
        let (Some(p), Some(l)) = (&f.part, &f.layout) else {
            again::title(&mut d, clip, id, &name, wish.words, [old, new])?;
            continue;
        };
        let (title, reason, confidence) = l.words(p, &name);
        d.step(title, reason, confidence, at);
        if l.shots.iter().any(|s| s.zoom < 0.999) {
            counts[3] += 1;
            backdrop(&mut d, clip, id, new)?;
        }
        d.set(id, "transform.fit", "fill")?;
        if clip.transform.contains_key("anchor") {
            d.set(id, "transform.anchor", [0.0, 0.0])?;
        }
        let first = p.place(l.keys[0].1, l.keys[0].2);
        d.set(id, "transform.scale", [first.1, first.1])?;
        d.set(id, "transform.position", first.0)?;
        if l.keys.len() > 1 {
            if !l.own {
                d.set(id, "transform.spatial_curve", false)?;
            }
            let zooms = l.keys.iter().any(|k| (k.2 - l.keys[0].2).abs() > 1e-4);
            for (frame, centre, zoom, ease) in &l.keys {
                let (pos, scale) = p.place(*centre, *zoom);
                d.key(id, "transform.position", *frame, pos, *ease)?;
                if zooms {
                    d.key(id, "transform.scale", *frame, [scale, scale], *ease)?;
                }
            }
        }
        match l.mode() {
            _ if l.own => counts[4] += 1,
            Mode::Hold => counts[0] += 1,
            Mode::Pan => counts[1] += 1,
            Mode::Follow => counts[2] += 1,
        }
        if l.shots.iter().any(|s| s.left_out) {
            d.plan.warnings.push(format!("In \"{name}\" people stand too far apart for this shape. The larger face is kept."));
        }
        let kept = l.shots.iter().map(|s| s.kept).fold(1.0, f64::min);
        if kept < 0.95 {
            d.plan.warnings.push(format!(
                "In \"{name}\" the face leaves the picture for about {:.0} % of a shot. Move the keyframes there by hand.",
                (1.0 - kept) * 100.0
            ));
        }
    }
    if old != new {
        for f in found.iter().filter(|f| f.part.is_none()) {
            let clip = &s.tracks[f.track].clips[f.clip];
            // The tallest picture with borders that lies under this title. A picture without borders leaves no room.
            let below = found.iter().filter(|o| o.track < f.track).filter_map(|o| Some((&s.tracks[o.track].clips[o.clip], o.part.as_ref()?, o.layout.as_ref()?)));
            let halves: Vec<f64> = below
                .filter(|(c, ..)| c.enabled && c.start < clip.end() && c.end() > clip.start)
                .map(|(_, p, l)| l.keys.iter().map(|k| p.size[1] * p.cover() * k.2 / 2.0).fold(0.0, f64::max))
                .collect();
            if !halves.is_empty() {
                again::above(&mut d, ids[f.track].1[f.clip], halves.into_iter().fold(0.0, f64::max), new)?;
            }
        }
    }
    if !locked.is_empty() {
        d.step("Lock tracks again".into(), "They were locked in the original.".into(), 1.0, None);
        for id in &locked {
            lock(&mut d, *id, true)?;
        }
    }
    let total: usize = counts[0] + counts[1] + counts[2] + counts[4];
    let mut parts: Vec<String> = [(0, "held still"), (1, "moved along a line"), (2, "following the subject"), (4, "with their own movement")]
        .iter()
        .filter(|(i, _)| counts[*i] > 0)
        .map(|(i, w)| format!("{} {w}", counts[*i]))
        .collect();
    if counts[3] > 0 {
        parts.push(format!("{} with blurred borders", counts[3]));
    }
    let clips = if total == 1 { "1 clip".to_owned() } else { format!("{total} clips") };
    d.plan.summary = format!(
        "Makes a {} × {} copy. {}",
        new[0],
        new[1],
        if parts.is_empty() { "Nothing has to be cropped.".into() } else { format!("{clips}: {}.", parts.join(", ")) }
    );
    d.plan.warnings.dedup();
    Ok(d.plan)
}

impl Layout {
    fn mode(&self) -> Mode {
        let has = |m| self.shots.iter().any(|s| s.mode == m);
        if has(Mode::Follow) {
            Mode::Follow
        } else if has(Mode::Pan) {
            Mode::Pan
        } else {
            Mode::Hold
        }
    }

    fn words(&self, p: &Picture, name: &str) -> (String, String, f64) {
        if self.own {
            return (format!("Keep the movement of \"{name}\""), "This clip already has keyframes. They were fitted to the new shape.".into(), 0.7);
        }
        let faces = self.shots.iter().map(|s| s.faces).max().unwrap_or(0);
        let who = match faces {
            0 if p.item.is_none() => "the middle",
            0 => "the subject",
            1 => "the face",
            _ => "the faces",
        };
        let sure = self.shots.iter().map(|s| s.sure).sum::<f64>() / self.shots.len().max(1) as f64;
        let mut reason = match self.mode() {
            Mode::Hold if faces == 0 && sure < 0.2 => "Nothing stands out, so the picture stays in the middle.".to_owned(),
            Mode::Hold if self.shots.len() > 1 => format!("{} shots, each held where {who} {}.", self.shots.len(), if faces > 1 { "are" } else { "is" }),
            Mode::Hold => format!("{} hardly {}, so the picture is held.", capital(who), if faces > 1 { "move" } else { "moves" }),
            Mode::Pan => format!("{} {} steadily, so the picture goes along in a line.", capital(who), if faces > 1 { "move" } else { "moves" }),
            Mode::Follow => format!("{} {} around, so the picture follows slowly.", capital(who), if faces > 1 { "move" } else { "moves" }),
        };
        if self.shots.iter().any(|s| s.zoom < 0.999) {
            reason.push_str(" It is made smaller so that everyone fits, with a blurred copy behind.");
        }
        let verb = match self.mode() {
            Mode::Hold => "Hold",
            Mode::Pan => "Pan with",
            Mode::Follow => "Follow",
        };
        (format!("{verb} {who} in \"{name}\""), reason, 0.35 + 0.6 * sure)
    }
}

fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// A blurred copy that fills the frame behind a clip with borders.
fn backdrop(d: &mut Draft, clip: &Clip, id: Id, new: [f64; 2]) -> Result<()> {
    let made = d.run(Command::CopyClips { ids: vec![id], at: clip.start, track_delta: -1, placement: Placement::Overwrite })?;
    let Some(copy) = made.created.first().copied() else { return Ok(()) };
    d.set(copy, "transform.fit", "fill")?;
    d.set(copy, "transform.scale", [108.0, 108.0])?;
    d.set(copy, "transform.position", [0.0, 0.0])?;
    if clip.transform.contains_key("anchor") {
        d.set(copy, "transform.anchor", [0.0, 0.0])?;
    }
    let radius = (new[0].min(new[1]) * 0.04).round();
    d.run(Command::AddEffect {
        target: Target::Clip { id: copy },
        kind: "gaussian_blur".into(),
        params: [("radius".to_owned(), Param::from(Value::from(radius)))].into_iter().collect(),
        index: None,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;
