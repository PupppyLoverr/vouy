//! What a change touches: which tracks, which time, or the whole film. It is read off the film before and after the change,
//! so it is right for every command, also for the ones that move things they do not name. Every rule about who may change
//! what, and about steps that depend on each other, reads this and nothing else.

use crate::model::*;
use crate::papers::{Papers, settled};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod account;
pub(crate) mod kept;
pub use account::*;

/// A stretch of one track, in sequence frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub sequence: Id,
    pub track: Id,
    pub start: i64,
    pub end: i64,
}

impl Rect {
    pub fn meets(&self, o: &Rect) -> bool {
        self.sequence == o.sequence && self.track == o.track && self.start < o.end && o.start < self.end
    }
}

/// Everything on a track from a frame on moved by the same number of frames, as a ripple edit does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    pub sequence: Id,
    pub track: Id,
    /// Where the first moved clip began before.
    pub from: i64,
    /// Where the last moved clip ended before.
    pub end: i64,
    pub delta: i64,
}

impl Shift {
    /// The stretch that held the moved clips before and holds them now.
    pub fn rect(&self) -> Rect {
        Rect { sequence: self.sequence, track: self.track, start: self.from.min(self.from + self.delta), end: self.end.max(self.end + self.delta) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Touch {
    /// Clips that were made, removed or changed, with the time they covered before and cover now.
    pub rects: Vec<Rect>,
    /// (sequence, track): the track itself changed or went, which counts for all of its time.
    pub tracks: Vec<(Id, Id)>,
    /// (sequence, track): tracks that are new.
    pub new_tracks: Vec<(Id, Id)>,
    /// (sequence, start, end): things that lie at a time and on no track: markers, and the name and note of a scene.
    pub frames: Vec<(Id, i64, i64)>,
    /// (sequence, frame): notes that their author wrote, changed or removed, and notes that got an answer.
    pub said: Vec<(Id, i64)>,
    /// What changed that has no place on a track or in time. Each entry names it for a sentence. Not empty means the whole film.
    pub whole: Vec<String>,
    /// Only filled for a ripple edit. Otherwise moved clips are in `rects`.
    pub moved: Vec<Shift>,
    /// Clips that were made or changed, not the ones a ripple only moved.
    pub clips: Vec<Id>,
    pub new_sequences: Vec<Id>,
    /// (sequence, note): notes the author of the change wrote.
    pub notes: Vec<(Id, Id)>,
    /// Something was added to the lists of media, bins or cameras.
    pub pool: bool,
    /// Sequences that no clip showed before and that a clip shows now. From then on a change inside one counts as a change
    /// of that clip, so the first clip that shows a sequence decides who may change it.
    pub nests: Vec<Id>,
    /// Sequences that a clip showed before and that no clip shows now, while they are still there.
    pub unshown: Vec<Id>,
    /// Cards and other papers that were written, removed or put in another order. A link that only went because its clip or
    /// scene went is not one.
    pub papers: Vec<PaperTouch>,
    pub(crate) after: After,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaperTouch {
    /// A scene card or a finding with its place in the film: the sequence and the frames of its scene, or of the finding
    /// itself. It may be written by whoever holds that place.
    Card { id: Id, name: String, at: (Id, i64, i64) },
    /// What belongs to the film as a whole: the treatment, the shot list, the cast, the order, and a card without a scene.
    Whole(String),
}

/// The film after a change by someone who is held to a part, for the question whether that part only grew or shrank.
#[derive(Clone, Default)]
pub(crate) struct After {
    pub film: Option<Arc<Project>>,
    pub ripple: bool,
}

/// It says nothing about what changed, so it does not count when two are compared.
impl PartialEq for After {
    fn eq(&self, _: &After) -> bool {
        true
    }
}

impl std::fmt::Debug for After {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "After {{ ripple: {} }}", self.ripple)
    }
}

impl Touch {
    pub fn is_empty(&self) -> bool {
        *self == Touch::default()
    }

    /// The frames that changed in one sequence, joined where they meet.
    pub fn ranges(&self, sequence: Id) -> Vec<(i64, i64)> {
        let r = self.rects.iter().filter(|r| r.sequence == sequence).map(|r| (r.start, r.end));
        let said = self.said.iter().filter(|n| n.0 == sequence).map(|n| (n.1, n.1 + 1));
        crate::query::merge_ranges(r.chain(self.frames.iter().filter(|f| f.0 == sequence).map(|f| (f.1, f.2))).chain(said).collect(), 0)
    }

    /// Sequences with a place that changed.
    pub fn sequences(&self) -> Vec<Id> {
        let mut v: Vec<Id> = self.rects.iter().map(|r| r.sequence).chain(self.frames.iter().map(|f| f.0)).chain(self.said.iter().map(|n| n.0)).chain(self.tracks.iter().chain(&self.new_tracks).map(|t| t.0)).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The first frame from which a ripple moved things in a sequence, and by how much.
    pub fn shift(&self, sequence: Id) -> Option<(i64, i64)> {
        let of: Vec<&Shift> = self.moved.iter().filter(|m| m.sequence == sequence).collect();
        let delta = of.first()?.delta;
        of.iter().all(|m| m.delta == delta).then(|| (of.iter().map(|m| m.from).min().unwrap_or(0), delta))
    }

    fn join(&mut self, o: Touch) {
        self.rects.extend(o.rects);
        self.tracks.extend(o.tracks);
        self.new_tracks.extend(o.new_tracks);
        self.frames.extend(o.frames);
        self.said.extend(o.said);
        self.whole.extend(o.whole);
        self.moved.extend(o.moved);
        self.clips.extend(o.clips);
        self.notes.extend(o.notes);
        self.papers.extend(o.papers);
    }
}

fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
    Arc::ptr_eq(a, b) || **a == **b
}

/// What differs between two states of a film. `who` made the change, and `ripple` says that it was a ripple edit: then clips
/// that only moved along with everything after them are listed as moved, not as changed.
pub fn between(before: &Project, after: &Project, who: &str, ripple: bool) -> Touch {
    let mut t = Touch::default();
    if std::ptr::eq(before, after) {
        return t;
    }
    // Every field is named, so that a new one is not forgotten.
    let Project { version: _, name: _, notes: _, media: _, bins: _, multicams: _, sequences: _, active_sequence: _, next_id: _, uid: _, papers: _, consents, brand } = before;
    if *brand != after.brand {
        t.whole.push("the brand of the film".into());
    }
    if *consents != after.consents {
        t.whole.push("the list of people who gave a yes".into());
    }
    papers(before, after, &mut t);
    if before.name != after.name || before.notes != after.notes || before.version != after.version || before.uid != after.uid {
        t.whole.push("the name or the notes of the film".into());
    }
    if before.active_sequence != after.active_sequence {
        t.whole.push("which sequence is open".into());
    }
    pool(&before.media, &after.media, |m| m.id, "the list of media", &mut t);
    pool(&before.multicams, &after.multicams, |m| m.id, "the list of cameras", &mut t);
    if before.bins != after.bins {
        if after.bins.len() > before.bins.len() && after.bins[..before.bins.len()] == before.bins[..] { t.pool = true } else { t.whole.push("the bins".into()) }
    }
    let alone = after.sequences.len() == 1 && before.sequences.len() == 1;
    for b in &before.sequences {
        let Some(a) = after.sequence(b.id) else {
            if !before.sequences.iter().any(|s| s.nested().any(|n| n == b.id)) {
                t.whole.push(format!("the sequence '{}', which was removed", b.name));
            }
            continue;
        };
        if Arc::ptr_eq(a, b) {
            continue;
        }
        let mut inner = Touch::default();
        sequence(b, a, who, ripple, &mut inner);
        if inner.is_empty() {
            continue;
        }
        let hosts = if alone { vec![] } else { shown(after, b.id, 0) };
        if hosts.is_empty() {
            if alone || !before.sequences.iter().any(|s| s.nested().any(|n| n == b.id)) {
                t.join(inner);
            }
        } else {
            // A change inside a title or a compound clip counts as a change of every clip that shows it.
            t.clips.extend(hosts.iter().map(|h| h.1));
            t.rects.extend(hosts.into_iter().map(|h| h.0));
        }
    }
    t.new_sequences = after.sequences.iter().filter(|a| before.sequence(a.id).is_none()).map(|a| a.id).collect();
    let changed = after.sequences.iter().filter(|a| before.sequence(a.id).is_none_or(|b| !Arc::ptr_eq(a, b)));
    let mut nests: Vec<Id> = changed.flat_map(|a| a.nested()).filter(|n| before.sequence(*n).is_some()).collect();
    if !nests.is_empty() {
        nests.sort_unstable();
        nests.dedup();
        nests.retain(|n| !before.sequences.iter().any(|s| s.nested().any(|x| x == *n)));
        t.nests = nests;
    }
    let changed = before.sequences.iter().filter(|b| after.sequence(b.id).is_none_or(|a| !Arc::ptr_eq(a, b)));
    let mut unshown: Vec<Id> = changed.flat_map(|b| b.nested()).filter(|n| after.sequence(*n).is_some()).collect();
    if !unshown.is_empty() {
        unshown.sort_unstable();
        unshown.dedup();
        unshown.retain(|n| !after.sequences.iter().any(|s| s.nested().any(|x| x == *n)));
        t.unshown = unshown;
    }
    if who != crate::editor::PERSON && !t.is_empty() {
        t.after = After { film: Some(Arc::new(after.clone())), ripple };
    }
    t
}

/// The clips that show a sequence, each with its place. A clip inside another nested sequence gives the clips that show that one.
fn shown(p: &Project, sequence: Id, depth: usize) -> Vec<(Rect, Id)> {
    let mut v = vec![];
    for s in &p.sequences {
        for (t, c) in s.clips().filter(|(_, c)| matches!(c.content, Content::Sequence { sequence: n } if n == sequence)) {
            let up = if depth < 8 { shown(p, s.id, depth + 1) } else { vec![] };
            if up.is_empty() { v.push((Rect { sequence: s.id, track: t.id, start: c.start, end: c.end() }, c.id)) } else { v.extend(up) }
        }
    }
    v
}

fn pool<T: PartialEq>(b: &[Arc<T>], a: &[Arc<T>], id: impl Fn(&T) -> Id, name: &str, t: &mut Touch) {
    if b.len() == a.len() && b.iter().zip(a).all(|(x, y)| Arc::ptr_eq(x, y)) {
        return;
    }
    if a.len() >= b.len() && b.iter().zip(a).all(|(x, y)| id(x) == id(y) && same(x, y)) {
        t.pool |= a.len() > b.len();
    } else {
        t.whole.push(name.into());
    }
}

fn papers(before: &Project, after: &Project, t: &mut Touch) {
    let (b, a) = match (&before.papers, &after.papers) {
        (None, None) => return,
        (Some(b), Some(a)) if Arc::ptr_eq(a, b) => return,
        (b, a) if b == a => return,
        (b, a) => (b.as_deref(), a.as_deref()),
    };
    // A link that went, or came back, with the thing it names was not written by anybody.
    let (forth, back) = (settled(b, after), settled(a, before));
    let (b, a) = (b.cloned().unwrap_or_default(), a.cloned().unwrap_or_default());
    let mut out: Vec<PaperTouch> = vec![];
    let Papers { sequence, treatment, footage, scenes, cast, findings, run } = &b;
    if *treatment != a.treatment {
        out.push(PaperTouch::Whole("the treatment".into()));
    }
    if (*sequence != a.sequence && b != Papers::default() && a != Papers::default() && forth.sequence != a.sequence && back.sequence != *sequence) || *run != a.run {
        out.push(PaperTouch::Whole("the state of the work".into()));
    }
    let on = if a.sequence != 0 { a.sequence } else { *sequence };
    fn differ<'a, T: PartialEq>(b: &'a [Arc<T>], a: &'a [Arc<T>], forth: &[Arc<T>], back: &[Arc<T>], id: impl Fn(&T) -> Id) -> Vec<(Option<&'a Arc<T>>, Option<&'a Arc<T>>)> {
        let map = |l: &'a [Arc<T>]| l.iter().map(|x| (id(x), x)).collect::<HashMap<Id, &'a Arc<T>>>();
        let (old, new) = (map(b), map(a));
        let there = |l: &[Arc<T>], x: Id| l.iter().find(|y| id(y) == x).cloned();
        let ids = b.iter().map(|x| id(x)).chain(a.iter().map(|x| id(x)).filter(|x| !old.contains_key(x)));
        ids.map(|i| (i, old.get(&i).copied(), new.get(&i).copied()))
            .filter(|(i, x, y)| match (x, y) {
                (Some(x), Some(y)) if same(x, y) => false,
                _ => there(forth, *i).as_ref() != *y && there(back, *i).as_ref() != *x,
            })
            .map(|(_, x, y)| (x, y))
            .collect()
    }
    for (x, y) in differ(footage, &a.footage, &forth.footage, &back.footage, |c| c.media) {
        let id = x.or(y).map_or(0, |c| c.media);
        out.push(PaperTouch::Whole(format!("the card of '{}'", before.media(id).or(after.media(id)).map_or("a file", |m| &m.name))));
    }
    for (x, y) in differ(cast, &a.cast, &forth.cast, &back.cast, |c| c.id) {
        out.push(PaperTouch::Whole(format!("the cast card '{}'", x.or(y).map_or("", |c| &c.name))));
    }
    // Where a scene lay before the change counts, because that is what its holder holds.
    let place = |scene: Option<Id>| {
        let at = |p: &Project| p.sequence(on).and_then(|s| s.scene(scene?)).map(|x| (on, x.start, x.end()));
        at(before).or_else(|| at(after))
    };
    for (x, y) in differ(scenes, &a.scenes, &forth.scenes, &back.scenes, |c| c.id) {
        for c in x.into_iter().chain(y.filter(|y| x.is_none_or(|x| x.scene != y.scene))) {
            out.push(match place(c.scene) {
                Some(at) => PaperTouch::Card { id: c.id, name: format!("the card '{}'", c.name), at },
                None => PaperTouch::Whole(format!("the card '{}'", c.name)),
            });
        }
    }
    let order = |l: &[Arc<crate::papers::SceneCard>], o: &[Arc<crate::papers::SceneCard>]| l.iter().map(|c| c.id).filter(|c| o.iter().any(|x| x.id == *c)).collect::<Vec<_>>();
    if order(scenes, &a.scenes) != order(&a.scenes, scenes) {
        out.push(PaperTouch::Whole("the order of the scene cards".into()));
    }
    let rate = after.sequence(on).or(before.sequence(on)).map(|s| s.settings.rate).unwrap_or_default();
    for (x, y) in differ(findings, &a.findings, &forth.findings, &back.findings, |c| c.id) {
        for (f, of) in x.map(|x| (x, &b)).into_iter().chain(y.map(|y| (y, &a))) {
            let at = match f.card.and_then(|c| of.scene(c)) {
                Some(c) => place(c.scene),
                None => Some((on, rate.frames(f.from), rate.frames(f.to).max(rate.frames(f.from) + 1))),
            };
            let new = match at {
                Some(at) => PaperTouch::Card { id: f.id, name: "a finding".into(), at },
                None => PaperTouch::Whole("a finding".into()),
            };
            if out.last() != Some(&new) {
                out.push(new);
            }
        }
    }
    t.papers = out;
}

fn sequence(b: &Sequence, a: &Sequence, who: &str, ripple: bool, t: &mut Touch) {
    let id = b.id;
    let Sequence { id: _, name: _, settings: _, tracks: _, markers: _, mark_in: _, mark_out: _, master: _, chapters: _, scenes: _, title: _, notes: _, main } = b;
    if *main != a.main {
        t.whole.push("which film this one was made from".into());
    }
    if b.name != a.name {
        t.whole.push(format!("the name of the sequence '{}'", b.name));
    }
    if b.settings != a.settings || b.title != a.title {
        t.whole.push("the settings of the film".into());
    }
    if b.mark_in != a.mark_in || b.mark_out != a.mark_out {
        t.whole.push("the marked range".into());
    }
    if b.master != a.master {
        t.whole.push("the master sound".into());
    }
    if b.chapters != a.chapters {
        t.whole.push("the chapters".into());
    }
    if b.scenes != a.scenes {
        let place = |s: &Sequence| s.scenes.iter().map(|x| (x.id, x.start, x.duration)).collect::<Vec<_>>();
        if place(b) != place(a) {
            t.whole.push("the scenes".into());
        } else {
            t.frames.extend(b.scenes.iter().zip(&a.scenes).filter(|(x, y)| x != y).map(|(x, _)| (id, x.start, x.end())));
        }
    }
    if b.markers != a.markers {
        let at = |m: &Marker| (id, m.frame, m.frame + m.duration.max(1));
        for m in &b.markers {
            match a.markers.iter().find(|o| o.id == m.id) {
                Some(o) if o == m => {}
                Some(o) => t.frames.extend([at(m), at(o)]),
                None => t.frames.push(at(m)),
            }
        }
        t.frames.extend(a.markers.iter().filter(|m| !b.markers.iter().any(|o| o.id == m.id)).map(at));
    }
    if b.notes != a.notes {
        notes(b, a, who, t);
    }
    if b.tracks.len() == a.tracks.len() && b.tracks.iter().zip(&a.tracks).all(|(x, y)| Arc::ptr_eq(x, y)) {
        return;
    }
    let order = |s: &Sequence, o: &Sequence| s.tracks.iter().map(|x| x.id).filter(|x| o.track(*x).is_some()).collect::<Vec<_>>();
    if order(b, a) != order(a, b) {
        t.whole.push("the order of the tracks".into());
    }
    let rect = |track: Id, c: &Clip| Rect { sequence: id, track, start: c.start, end: c.end() };
    for x in &b.tracks {
        match a.track(x.id) {
            None => {
                t.tracks.push((id, x.id));
                t.rects.extend(x.clips.iter().map(|c| rect(x.id, c)));
            }
            Some(y) if Arc::ptr_eq(x, y) => {}
            Some(y) => track(id, x, y, ripple, t),
        }
    }
    for y in a.tracks.iter().filter(|y| b.track(y.id).is_none()) {
        t.new_tracks.push((id, y.id));
        t.rects.extend(y.clips.iter().map(|c| rect(y.id, c)));
        t.clips.extend(y.clips.iter().map(|c| c.id));
    }
}

/// A note is the author's own to write, change and remove. Under someone else's note they may only add an answer.
fn notes(b: &Sequence, a: &Sequence, who: &str, t: &mut Touch) {
    let id = b.id;
    let other = "a note that someone else wrote";
    for n in &a.notes {
        match b.note(n.id) {
            None if n.by == who => {
                t.said.push((id, n.frame));
                t.notes.push((id, n.id));
            }
            None => t.whole.push(other.into()),
            Some(o) if o == n => {}
            Some(o) => {
                let was = o.answers.len();
                let answered = (o.frame, &o.text, &o.by) == (n.frame, &n.text, &n.by) && n.answers.len() > was && n.answers[..was] == o.answers[..] && n.answers[was..].iter().all(|x| x.by == who);
                if answered || o.by == who && n.by == who && o.answers == n.answers {
                    t.said.extend([(id, o.frame), (id, n.frame)]);
                } else {
                    t.whole.push(other.into());
                }
            }
        }
    }
    for o in b.notes.iter().filter(|o| a.note(o.id).is_none()) {
        if o.by == who { t.said.push((id, o.frame)) } else { t.whole.push(other.into()) }
    }
}

fn track(sequence: Id, b: &Track, a: &Track, ripple: bool, t: &mut Touch) {
    let Track { id: _, kind, name: _, role: _, clips: _, transitions: _, locked: _, locked_by: _, muted: _, solo: _, hidden: _, sync: _, height: _, channel: _, style: _ } = b;
    let plain = *kind == a.kind
        && b.name == a.name
        && b.role == a.role
        && b.locked == a.locked
        && b.locked_by == a.locked_by
        && b.muted == a.muted
        && b.solo == a.solo
        && b.hidden == a.hidden
        && b.sync == a.sync
        && b.height == a.height
        && b.channel == a.channel
        && b.style == a.style;
    if !plain {
        t.tracks.push((sequence, b.id));
    }
    let rect = |c: &Clip| Rect { sequence, track: b.id, start: c.start, end: c.end() };
    if !(b.clips.len() == a.clips.len() && b.clips.iter().zip(&a.clips).all(|(x, y)| Arc::ptr_eq(x, y))) {
        let now: HashMap<Id, &Arc<Clip>> = a.clips.iter().map(|c| (c.id, c)).collect();
        let mut moved: Vec<(usize, i64)> = vec![];
        for (i, x) in b.clips.iter().enumerate() {
            match now.get(&x.id) {
                None => t.rects.push(rect(x)),
                Some(y) if Arc::ptr_eq(x, y) => {}
                Some(y) if x.start != y.start && same_but_place(x, y) => moved.push((i, y.start - x.start)),
                Some(y) if **x != ***y => {
                    t.rects.push(rect(x));
                    if (x.start, x.duration) != (y.start, y.duration) {
                        t.rects.push(rect(y));
                    }
                    t.clips.push(x.id);
                }
                _ => {}
            }
        }
        let old: HashSet<Id> = b.clips.iter().map(|c| c.id).collect();
        for y in a.clips.iter().filter(|y| !old.contains(&y.id)) {
            t.rects.push(rect(y));
            t.clips.push(y.id);
        }
        let mut tail = 0;
        if ripple && let Some(&(last, delta)) = moved.last().filter(|m| m.0 + 1 == b.clips.len()) {
            tail = 1;
            while tail < moved.len() && moved[moved.len() - 1 - tail] == (last - tail, delta) {
                tail += 1;
            }
            t.moved.push(Shift { sequence, track: b.id, from: b.clips[last + 1 - tail].start, end: b.clips[last].end(), delta });
        }
        for &(i, delta) in &moved[..moved.len() - tail] {
            let c = &b.clips[i];
            t.rects.extend([rect(c), Rect { sequence, track: b.id, start: c.start + delta, end: c.end() + delta }]);
            t.clips.push(c.id);
        }
    }
    if b.transitions != a.transitions {
        let mut span = |of: &Track, x: &Transition| match of.transition_span(x) {
            Some((start, end)) => t.rects.push(Rect { sequence, track: b.id, start, end }),
            None => t.tracks.push((sequence, b.id)),
        };
        for x in &b.transitions {
            match a.transitions.iter().find(|y| y.id == x.id) {
                Some(y) if y == x => {}
                Some(y) => {
                    span(b, x);
                    span(a, y);
                }
                None => span(b, x),
            }
        }
        for y in a.transitions.iter().filter(|y| !b.transitions.iter().any(|x| x.id == y.id)) {
            span(a, y);
        }
    }
}

/// Equal apart from where they begin. Every field is named here, so that a new one is not forgotten.
fn same_but_place(x: &Clip, y: &Clip) -> bool {
    let Clip { id, name, start: _, duration, content, src_in, speed, enabled, label, transform, params, blend, three_d, motion_blur, parent, effects, masks, graph, audio, link, group, note, cut_from, made } = x;
    (*id, *duration, *src_in, *enabled, *label, *blend, *three_d, *motion_blur) == (y.id, y.duration, y.src_in, y.enabled, y.label, y.blend, y.three_d, y.motion_blur)
        && (*parent, *link, *group, *cut_from) == (y.parent, y.link, y.group, y.cut_from)
        && *name == y.name
        && *content == y.content
        && *speed == y.speed
        && *transform == y.transform
        && *params == y.params
        && *effects == y.effects
        && *masks == y.masks
        && *graph == y.graph
        && *audio == y.audio
        && *note == y.note
        && *made == y.made
}
