//! Small moving pictures of what an entry does. They are drawn by the real renderer on another thread, one picture at a
//! time, and only for what is on screen.
//!
//! The two sample pictures are CC0 1.0 photographs from Budgie Backgrounds: Lake Sherburne and Beacon Street at sunset.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Context, RenderImage};
use vv_core::edit::{NewClip, Placement, Target};
use vv_core::model::{Align, Content, MediaInfo, MediaItem, MediaKind, SequenceSettings, TrackKind};
use vv_core::registry::{self, Def, ParamKind};
use vv_core::{Command, Ease, Editor, Id, Param, ParamMap, Project, Rate, Value};
use vv_engine::Session;
use vv_engine::frame::Frame;
use vv_engine::library::{self, Kind};
use vv_engine::render::Options;

use super::entries::{Entry, Make};
use crate::state::app;
use crate::ui::{drop_picture, to_image};

const LAKE: &[u8] = include_bytes!("sample/lake.jpg");
const STREET: &[u8] = include_bytes!("sample/street.jpg");

/// Pictures in one loop, and how many frames of the sequence lie between them.
pub const COUNT: usize = 16;
const STEP: i64 = 4;
const LENGTH: i64 = COUNT as i64 * STEP;
/// Pictures per second while a preview moves.
pub const SPEED: f32 = 11.;
/// Loops that are kept. The still pictures stay.
const LOOPS: usize = 24;

/// How an entry is shown. Found once with the still picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    /// The standard settings of the effect show nothing, so stronger ones are used.
    strong: bool,
    /// Left, top and size of the part that is shown, as parts of the picture.
    part: (f32, f32, f32),
}

impl Default for Look {
    fn default() -> Self {
        Look { strong: false, part: (0., 0., 1.) }
    }
}

#[derive(Default)]
struct Film {
    still: Option<Arc<RenderImage>>,
    failed: bool,
    look: Look,
    frames: Vec<Arc<RenderImage>>,
}

#[derive(Default)]
pub struct Previews {
    films: HashMap<String, Film>,
    loops: VecDeque<String>,
    samples: Option<[PathBuf; 2]>,
    /// What to draw next, the most wanted first. `true` asks for the next picture of the loop.
    wanted: Vec<(Entry, bool)>,
    busy: bool,
}

impl Previews {
    pub fn still(&self, id: &str) -> Option<Arc<RenderImage>> {
        self.films.get(id)?.still.clone()
    }

    /// The picture of the loop at a moment. Until the loop is complete it runs through what is there.
    pub fn at(&self, id: &str, seconds: f32) -> Option<Arc<RenderImage>> {
        let f = self.films.get(id)?;
        if f.frames.len() < 3 {
            return f.still.clone();
        }
        let n = if f.frames.len() == COUNT { (seconds * SPEED) as usize % COUNT } else { ((seconds * SPEED) as usize).min(f.frames.len() - 1) };
        f.frames.get(n).cloned()
    }

    /// Says what is on screen. `over` is under the pointer and moves.
    pub fn want(&mut self, over: Option<&Entry>, shown: &[&Entry]) {
        self.wanted.clear();
        let film = |e: &Entry| self.films.get(&e.id);
        let mut list = vec![];
        if let Some(e) = over.filter(|e| film(e).is_some_and(|f| !f.failed && f.still.is_some() && f.frames.len() < COUNT)) {
            list.push((e.clone(), true));
        }
        list.extend(shown.iter().filter(|e| film(e).is_none()).map(|e| ((*e).clone(), false)));
        self.wanted = list;
    }

    pub fn forget(&mut self, id: &str, cx: &mut gpui::App) {
        if let Some(f) = self.films.remove(id) {
            f.frames.into_iter().chain(f.still).for_each(|p| drop_picture(p, cx));
        }
    }

    pub fn clear(&mut self, cx: &mut gpui::App) {
        let ids: Vec<String> = self.films.keys().cloned().collect();
        ids.iter().for_each(|id| self.forget(id, cx));
        self.loops.clear();
    }

    /// Takes the next wanted picture and draws it. `of` finds the previews in the view again.
    pub fn next<V: 'static>(&mut self, of: fn(&mut V) -> &mut Previews, cx: &mut Context<V>) {
        if self.busy || self.wanted.is_empty() {
            return;
        }
        let (e, moving) = self.wanted.remove(0);
        self.busy = true;
        let session = app(cx).read(cx).session.clone();
        let look = self.films.get(&e.id).map(|f| f.look).unwrap_or_default();
        let index = moving.then(|| self.films.get(&e.id).map_or(0, |f| f.frames.len()));
        let samples = self.samples.clone();
        cx.spawn(async move |this, cx| {
            let id = e.id.clone();
            let work = cx.background_executor().spawn(async move {
                let samples = samples.or_else(|| write_samples(&session.folders().cache));
                let made = samples.as_ref().and_then(|s| match index {
                    Some(i) => draw(&session, &e, s, look, i as i64 * STEP).and_then(|f| Some((to_image(&f)?, look))),
                    None => poster(&session, &e, s),
                });
                (samples, made)
            });
            let (samples, made) = work.await;
            this.update(cx, |v, cx| {
                let p = of(v);
                p.busy = false;
                p.samples = samples;
                let film = p.films.entry(id.clone()).or_default();
                match (made, index) {
                    (Some((image, look)), None) => (film.still, film.look) = (Some(image), look),
                    (Some((image, _)), Some(_)) => film.frames.push(image),
                    (None, _) => film.failed = true,
                }
                if index == Some(0) {
                    p.loops.push_back(id);
                    if p.loops.len() > LOOPS
                        && let Some(old) = p.loops.pop_front().and_then(|o| p.films.get_mut(&o))
                    {
                        std::mem::take(&mut old.frames).into_iter().for_each(|i| drop_picture(i, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// A sample picture as a file.
pub fn sample(cache: &Path) -> Option<PathBuf> {
    write_samples(cache).map(|s| s[0].clone())
}

/// The renderer reads its pictures from files, so the samples are written into the cache once.
fn write_samples(cache: &Path) -> Option<[PathBuf; 2]> {
    let dir = cache.join("previews");
    std::fs::create_dir_all(&dir).ok()?;
    let put = |name: &str, data: &[u8]| {
        let p = dir.join(name);
        let there = std::fs::metadata(&p).is_ok_and(|m| m.len() == data.len() as u64);
        (there || std::fs::write(&p, data).is_ok()).then_some(p)
    };
    Some([put("lake.jpg", LAKE)?, put("street.jpg", STREET)?])
}

/// The moment that shows an entry best while nothing moves.
fn best(e: &Entry) -> i64 {
    match e.make {
        Make::Effect { .. } => LENGTH / 3,
        Make::Transition { .. } => LENGTH * 38 / 100,
        _ => 0,
    }
}

fn still(session: &Session, e: &Entry, samples: &[PathBuf; 2]) -> Option<(Frame, Look)> {
    let at = best(e);
    let whole = Look::default();
    let mut plain = e.clone();
    plain.make = Make::Effect { kind: String::new(), params: ParamMap::new(), sound: false };
    let nothing = |at: i64| draw(session, &plain, samples, whole, at);
    match &e.make {
        // An effect that starts out neutral would look like nothing.
        Make::Effect { kind, params, .. } if params.is_empty() => {
            let f = draw(session, e, samples, whole, at)?;
            if apart(&nothing(at)?, &f) >= 0.012 {
                return Some((f, whole));
            }
            let look = Look { strong: true, ..whole };
            Some((draw(session, e, samples, look, at)?, look))
        }
        // The moment that is furthest from a plain picture, as long as the picture is still there.
        Make::Motion(_) => {
            let still = nothing(LENGTH / 4)?;
            if let Some([from, to]) = scene(e, samples, false).as_ref().and_then(journey) {
                return Some((sketch(still, from, to), whole));
            }
            let moments = [2, LENGTH / 8, LENGTH / 2, LENGTH * 7 / 8].into_iter().filter_map(|at| draw(session, e, samples, whole, at));
            let far = moments.map(|f| (apart(&still, &f), f)).filter(|(d, _)| *d < 0.24).max_by(|a, b| a.0.total_cmp(&b.0));
            Some((far.map_or(still, |f| f.1), whole))
        }
        _ => Some((draw(session, e, samples, whole, at)?, whole)),
    }
}

/// The parts of the picture a camera move begins and ends with: left, top and size. `None` for moves that show more than
/// the picture, such as one that flies in.
fn journey(p: &Project) -> Option<[(f32, f32, f32); 2]> {
    let q = p.active();
    let (_, c) = q.clips().next()?;
    let (w, h) = (f64::from(q.settings.width), f64::from(q.settings.height));
    let list = |key: &str, at: i64, or: [f64; 2]| {
        let v = c.transform.get(key).map(|p| p.at(at as f64, 30.).list());
        v.and_then(|v| Some([*v.first()?, *v.get(1).or(v.first())?])).unwrap_or(or)
    };
    let part = |at: i64| {
        let (pos, scale) = (list("position", at, [0.; 2]), list("scale", at, [100.; 2])[0] / 100.);
        let size = 1. / scale.max(0.01);
        let (x, y) = (0.5 - pos[0] / w * size - size / 2., 0.5 - pos[1] / h * size - size / 2.);
        let inside = list("opacity", at, [100.; 2])[0] > 99. && x > -0.02 && y > -0.02 && x + size < 1.02 && y + size < 1.02;
        inside.then_some((x as f32, y as f32, size as f32))
    };
    let (a, b) = (part(0)?, part(LENGTH - 1)?);
    let far = (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs();
    (far > 0.02 && [LENGTH / 4, LENGTH / 2, LENGTH * 3 / 4].iter().all(|t| part(*t).is_some())).then_some([a, b])
}

/// Draws where a camera move begins, as a broken line, and where it ends, as a whole one with the rest darker.
fn sketch(mut f: Frame, from: (f32, f32, f32), to: (f32, f32, f32)) -> Frame {
    let (w, h) = f.size();
    // Differences of a few percent would be hard to see at this size, so the moves are drawn larger than they are.
    let small = from.2.min(to.2);
    let grow = if small > 0.72 { 0.28 / (1. - small).max(0.04) } else { 1. };
    let edges = |p: (f32, f32, f32)| {
        let size = (1. - (1. - p.2) * grow).clamp(0.3, 1.);
        let room = |at: f32| if p.2 < 0.999 { (at / (1. - p.2)).clamp(0., 1.) * (1. - size) } else { 0. };
        let (x, y) = (room(p.0) * w as f32, room(p.1) * h as f32);
        let edge = |v: f32, max: usize| (v.round() as usize).min(max - 1);
        [edge(x, w), edge(y, h), edge(x + size * w as f32 - 1., w), edge(y + size * h as f32 - 1., h)]
    };
    let (a, b) = (edges(from), edges(to));
    let on = |e: &[usize; 4], x: usize, y: usize| {
        let (dx, dy) = (x.abs_diff(e[0]).min(x.abs_diff(e[2])), y.abs_diff(e[1]).min(y.abs_diff(e[3])));
        (e[0]..=e[2]).contains(&x) && (e[1]..=e[3]).contains(&y) && (dx < 2 || dy < 2)
    };
    for y in 0..h {
        for x in 0..w {
            let p = &mut f.pixels_mut()[y * w + x];
            let line = if on(&b, x, y) {
                1.
            } else if on(&a, x, y) && (x + y) / 6 % 2 == 0 {
                0.85
            } else {
                0.
            };
            let light = if (b[0]..=b[2]).contains(&x) && (b[1]..=b[3]).contains(&y) { 1. } else { 0.42 };
            (0..3).for_each(|i| p[i] = p[i] * light * (1. - line) + line * p[3]);
        }
    }
    f
}

/// The still picture from the cache, or a new one that goes there.
fn poster(session: &Session, e: &Entry, samples: &[PathBuf; 2]) -> Option<(Arc<RenderImage>, Look)> {
    let name: String = e.id.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let file = samples[0].with_file_name(format!("{name}-{}.png", env!("CARGO_PKG_VERSION")));
    let info = file.with_extension("json");
    let read = || {
        let (strong, part) = serde_json::from_slice(&std::fs::read(&info).ok()?).ok()?;
        let p = image::open(&file).ok()?.to_rgba8();
        Some((to_image(&Frame::from_rgba8(p.width() as usize, p.height() as usize, &p))?, Look { strong, part }))
    };
    // What the user saved can change without a new name.
    if !e.own
        && let Some(found) = read()
    {
        return Some(found);
    }
    let (f, look) = still(session, e, samples)?;
    if !e.own {
        let (w, h) = f.size();
        if image::save_buffer(&file, &f.to_rgba8(), w as u32, h as u32, image::ColorType::Rgba8).is_ok() {
            std::fs::write(info, serde_json::to_vec(&(look.strong, look.part)).unwrap_or_default()).ok();
        }
    }
    Some((to_image(&f)?, look))
}

/// The mean difference between two pictures.
fn apart(a: &Frame, b: &Frame) -> f32 {
    let (a, b) = (a.to_rgba8(), b.to_rgba8());
    if a.len() != b.len() || a.is_empty() {
        return 1.;
    }
    a.iter().zip(b.iter()).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / a.len() as f32 / 255.
}

fn draw(session: &Session, e: &Entry, samples: &[PathBuf; 2], look: Look, frame: i64) -> Option<Frame> {
    let p = scene(e, samples, look.strong)?;
    let (x, y, part) = look.part;
    let f = session.render_project(&p, p.active_sequence, frame, Options { scale: 0.25 / part.max(0.25), draft: true, ..Default::default() });
    if part >= 1. {
        return Some(f);
    }
    let (w, h) = f.size();
    let (left, top) = ((x * w as f32) as usize, (y * h as f32) as usize);
    Some(Frame::from_fn((part * w as f32) as usize, (part * h as f32) as usize, |a, b| f.at((left + a).min(w - 1), (top + b).min(h - 1))))
}

/// Settings that make a neutral effect visible.
pub fn strong(def: &Def) -> ParamMap {
    let mut out = ParamMap::new();
    let mut set = |k: &str, v: Value| {
        out.insert(k.into(), Param::from(v));
    };
    let mut numbers = 0;
    for p in &def.params {
        match &p.kind {
            ParamKind::Number { default, max, .. } if *default == 0. && *max > 0. && numbers < 4 => {
                numbers += 1;
                set(p.key, (max.min(100.) * 0.2).into());
            }
            ParamKind::Curve if p.key.starts_with("hue_") => set(p.key, Value::Vec(vec![0., 0.5, 0.3, 0.72, 0.6, 0.34, 1., 0.5])),
            ParamKind::Curve if p.key == "master" => set(p.key, Value::Vec(vec![0., 0., 0.28, 0.14, 0.72, 0.88, 1., 1.])),
            ParamKind::Color { .. } if p.key == "lift" => set(p.key, Value::Vec(vec![-0.05, 0.0, 0.07, -0.02])),
            ParamKind::Color { .. } if p.key == "gain" => set(p.key, Value::Vec(vec![0.16, 0.02, -0.12, 0.06])),
            ParamKind::Text { .. } if p.key == "look" => {
                if let Some(a) = library::search(Some(Kind::Lut), "").get(3) {
                    set(p.key, a.id.as_str().into());
                }
            }
            _ => {}
        }
    }
    if out.is_empty()
        && let Some((k, max)) = def.params.iter().find_map(|p| if let ParamKind::Number { max, .. } = p.kind { Some((p.key, max)) } else { None })
    {
        out.insert(k.into(), Param::from(max.min(100.) * 0.7));
    }
    out
}

/// A little film of `LENGTH` frames with the entry in it.
fn scene(e: &Entry, samples: &[PathBuf; 2], stronger: bool) -> Option<Project> {
    let settings = SequenceSettings { width: 960, height: 540, rate: Rate::new(30, 1), ..Default::default() };
    let mut ed = Editor::new(Project::with_settings("Preview", settings));
    let track = ed.project().active().tracks_of(TrackKind::Video).next()?.id;
    let picture = |ed: &mut Editor, i: usize, start: i64, length: i64, moves: bool| -> Option<Id> {
        let info = MediaInfo { width: 640, height: 360, has_video: true, rate: Rate::new(30, 1), ..Default::default() };
        let item = MediaItem {
            id: 0,
            name: "Sample".into(),
            path: samples[i].to_string_lossy().into_owned(),
            kind: MediaKind::Image,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        };
        let media = *ed.apply(Command::AddMedia { item: Box::new(item) }).ok()?.created.first()?;
        let mut c = NewClip::new(Content::Media { media }, start);
        c.duration = Some(length);
        if moves {
            // There and back, so that the end of the loop meets its start.
            let mut at = Param::from(Value::from([-26., 0.]));
            for (t, x) in [(0, -26.), (LENGTH / 2, 26.), (LENGTH, -26.)] {
                at.set_key(t, [x, 0.].into(), Some(Ease::EaseInOut));
            }
            c.transform = ParamMap::from([("position".to_string(), at), ("scale".to_string(), Param::from(Value::from([110., 110.])))]);
        }
        ed.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).ok()?.created.first().copied()
    };
    match &e.make {
        Make::Effect { kind, params, sound: false } => {
            let id = picture(&mut ed, 0, 0, LENGTH, true)?;
            if !kind.is_empty() {
                let mut params = params.clone();
                if stronger {
                    params.extend(strong(registry::effect(kind)?));
                }
                ed.apply(Command::AddEffect { target: Target::Clip { id }, kind: kind.clone(), params, index: None }).ok()?;
            }
        }
        Make::Effect { .. } => return None,
        Make::Transition { kind, params, .. } => {
            let a = picture(&mut ed, 0, 0, LENGTH / 2, false)?;
            let b = picture(&mut ed, 1, LENGTH / 2, LENGTH / 2, false)?;
            let change = Command::AddTransition {
                track,
                kind: kind.clone(),
                left: Some(a),
                right: Some(b),
                duration: LENGTH * 3 / 4,
                align: Align::Center,
                ease: None,
                params: params.clone(),
            };
            ed.apply(change).ok()?;
        }
        // These have cards, which show them over the film.
        Make::Generator { .. } | Make::Title(_) | Make::Template(_) | Make::Letters => return None,
        Make::Motion(id) => {
            let clip = picture(&mut ed, 0, 0, LENGTH, false)?;
            for c in library::motion(id, ed.project(), clip)? {
                ed.apply(c).ok()?;
            }
        }
    }
    Some(ed.project().as_ref().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::entries::entries;

    #[test]
    fn every_entry_with_a_picture_has_a_scene() {
        let samples = [PathBuf::from("/a.jpg"), PathBuf::from("/b.jpg")];
        for e in entries(&[]) {
            let moves = matches!(e.make, Make::Effect { sound: false, .. } | Make::Transition { .. } | Make::Motion(_));
            for stronger in [false, true] {
                assert_eq!(scene(&e, &samples, stronger).is_some(), moves, "{}", e.id);
            }
        }
    }

    #[test]
    fn camera_moves_have_a_beginning_and_an_end() {
        let samples = [PathBuf::from("/a.jpg"), PathBuf::from("/b.jpg")];
        let of = |id: &str| {
            let e = entries(&[]).into_iter().find(|e| e.id == id).unwrap_or_else(|| panic!("no {id}"));
            journey(&scene(&e, &samples, false).unwrap())
        };
        let all: Vec<String> = entries(&[]).into_iter().filter(|e| matches!(e.make, Make::Motion(_)) && e.category == "Camera").map(|e| e.id).collect();
        let drawn = all.iter().filter(|id| of(id).is_some()).count();
        assert!(drawn * 2 > all.len(), "{drawn} of {} camera moves can be drawn", all.len());
        let [a, b] = of("motion/push-in").unwrap();
        assert!(a.2 > b.2, "a push in ends with a smaller part");
        assert_eq!(sketch(Frame::new(80, 45), a, b).size(), (80, 45));
    }

    #[test]
    fn neutral_effects_get_something_to_show() {
        let of = |k: &str| strong(registry::effect(k).unwrap());
        assert!(!of("color").is_empty() && of("curves").contains_key("master") && of("wheels").contains_key("gain"));
        for (k, v) in of("color") {
            let p = registry::effect("color").unwrap().param(&k).unwrap();
            assert_eq!(p.check(v.value.clone()).unwrap(), v.value, "{k} is out of range");
        }
    }
}
