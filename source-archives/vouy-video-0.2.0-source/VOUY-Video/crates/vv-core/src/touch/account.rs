//! What an edit did to a film, short enough to hand to the one who made it, and exact: a reading of the film taken before the
//! edit can be brought up to date from it alone when nothing was left out. All places are sequence frames.
//!
//! How a reading is brought up to date, for each sequence:
//! 1. `moved`: every clip that lay on one of its `tracks` and began at `from` or later, and before `to`, begins `by` frames
//!    later. The same for markers, notes and scenes when their number is not 0.
//! 2. `cleared`: every clip chosen in the same way is gone.
//! 3. The lists: what is gone goes, with a track also the clips on it, and what was made or changed is as the list says.
//!    The lists win over the two steps before.
//!
//! Transitions keep their clips, so one that only moved along with them is not listed.

use super::{same, same_but_place};
use crate::model::*;
use crate::papers::Papers;
use crate::value::ParamMap;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// From this many on, things that moved by the same amount are one line.
const MANY: usize = 4;
/// Each list gets at least this many lines before the first ones take what is left.
const SHARE: usize = 3;

/// What is different about a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Where it begins.
    Place,
    Length,
    Track,
    /// What it shows, or which part of it.
    Source,
    Speed,
    Words,
    /// Settings with one value. `settings` names them.
    Settings,
    /// Keyframes and expressions. `settings` names what they belong to.
    Keyframes,
    Effects,
    Masks,
    Nodes,
    /// The layers of a title.
    Layers,
    /// What it is linked or grouped with.
    Links,
    Name,
    Note,
    Label,
    Enabled,
    Group,
    Locked,
    Muted,
    Solo,
    Hidden,
    Sync,
    Sound,
    Style,
    Height,
    Marks,
    Open,
    /// The library title it was drawn from.
    Made,
    /// The film it was made from.
    Main,
    Brand,
    /// Who gave a yes to a copy of their voice or face.
    People,
    Treatment,
    /// The order of the scene cards.
    Cards,
    /// Where the work on the film stands.
    Stage,
    Other,
}

impl What {
    /// One word or two for a sentence.
    pub fn name(self) -> &'static str {
        match self {
            What::Place => "place",
            What::Length => "length",
            What::Track => "track",
            What::Source => "source",
            What::Speed => "speed",
            What::Words => "words",
            What::Settings => "settings",
            What::Keyframes => "keyframes",
            What::Effects => "effects",
            What::Masks => "masks",
            What::Nodes => "nodes",
            What::Layers => "layers",
            What::Links => "links",
            What::Name => "name",
            What::Note => "note",
            What::Label => "label",
            What::Enabled => "on or off",
            What::Group => "group",
            What::Locked => "lock",
            What::Muted => "mute",
            What::Solo => "solo",
            What::Hidden => "hidden or shown",
            What::Sync => "moves with ripples",
            What::Sound => "sound",
            What::Style => "style",
            What::Height => "height",
            What::Marks => "marked range",
            What::Open => "which sequence is open",
            What::Made => "library title",
            What::Main => "main film",
            What::Brand => "brand",
            What::People => "people who gave a yes",
            What::Treatment => "treatment",
            What::Cards => "order of the scene cards",
            What::Stage => "stage of the work",
            What::Other => "other things",
        }
    }
}

/// Things of one kind that were made, changed or removed. `made` and `changed` hold them as they are now, `gone` as they were.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct List<T> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub made: Vec<T>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<T>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<T>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        List { made: vec![], changed: vec![], gone: vec![] }
    }
}

impl<T> List<T> {
    pub fn is_empty(&self) -> bool {
        self.made.is_empty() && self.changed.is_empty() && self.gone.is_empty()
    }

    pub fn len(&self) -> usize {
        self.made.len() + self.changed.len() + self.gone.len()
    }

    /// Keeps `n` entries, first what changed, then what is gone, then what was made, and gives the rest to `f`.
    fn keep(&mut self, n: usize, mut f: impl FnMut(T)) {
        let mut left = n;
        for v in [&mut self.changed, &mut self.gone, &mut self.made] {
            let k = left.min(v.len());
            v.drain(k..).for_each(&mut f);
            left -= k;
        }
    }
}

/// A clip as it is now, or as it was when it is gone.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClipEntry {
    pub id: Id,
    pub name: String,
    pub track: Id,
    pub start: i64,
    pub end: i64,
    /// Empty for clips that were made or are gone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<What>,
    /// Settings that are different, as `SetParam` names them: `transform.scale`, `fx.12.amount`, `audio.volume`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<String>,
    /// Source seconds of its first and last moment, for clips that have a source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<[f64; 2]>,
    /// The words of a caption, a text clip or a title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The whole clip, for values that are not above.
    #[serde(skip)]
    pub clip: Arc<Clip>,
}

/// A track without its clips, as it is now, or as it was when it is gone.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TrackEntry {
    pub id: Id,
    pub name: String,
    pub kind: TrackKind,
    pub group: TrackRole,
    /// Its place from the bottom, from 0.
    pub index: usize,
    pub clips: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<What>,
    pub locked: bool,
    pub muted: bool,
    pub solo: bool,
    pub hidden: bool,
    pub sync: bool,
    #[serde(skip)]
    pub track: Arc<Track>,
}

/// A transition with the time it covers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Joint {
    pub track: Id,
    pub start: i64,
    pub end: i64,
    #[serde(flatten)]
    pub transition: Transition,
}

/// A file, a folder or a set of cameras.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub id: Id,
    pub name: String,
}

/// Many things that had the same happen to them.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Run {
    /// Frames they went later, or earlier when negative. 0 for clips that are gone.
    pub by: i64,
    /// It holds for clips on these tracks only.
    pub tracks: Vec<Id>,
    /// The first of them began at this frame before the edit, or later.
    pub from: i64,
    /// All of them began before this frame. None means up to the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
    pub clips: usize,
    pub markers: usize,
    pub notes: usize,
    pub scenes: usize,
}

impl Run {
    /// Whether it holds for a clip, marker, note or scene that began at a frame before the edit.
    pub fn holds(&self, start: i64) -> bool {
        start >= self.from && self.to.is_none_or(|t| start < t)
    }

    fn things(&self) -> usize {
        self.clips + self.markers + self.notes + self.scenes
    }
}

/// What found no room. Reading the stretch again shows all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Rest {
    /// Entries that are not listed.
    pub entries: usize,
    /// Clips among what is not listed, with the ones that a line for many would have named.
    pub clips: usize,
    pub from: i64,
    pub to: i64,
}

impl Rest {
    fn add(&mut self, clips: usize, from: i64, to: i64) {
        (self.from, self.to) = if self.entries == 0 { (from, to) } else { (self.from.min(from), self.to.max(to)) };
        self.entries += 1;
        self.clips += clips;
    }
}

/// What changed in one sequence.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InSequence {
    pub sequence: Id,
    pub name: String,
    /// The sequence is new. Its content is not listed: `clips_now` says how much there is to read.
    pub made: bool,
    /// The layers of a title. The clip that shows it is listed in its own sequence too.
    pub title: bool,
    pub clips_now: usize,
    /// Its length now.
    pub end: i64,
    /// What is different about the sequence itself: name, settings, marked range, sound.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<What>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Run>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cleared: Vec<Run>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub clips: List<ClipEntry>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub tracks: List<TrackEntry>,
    /// All tracks from the bottom up, when their order is another than the list of tracks explains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<Id>>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub transitions: List<Joint>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub scenes: List<Scene>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub chapters: List<Chapter>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub markers: List<Marker>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub notes: List<Note>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<Rest>,
    /// The sequence as it is now, for values that are not above.
    #[serde(skip)]
    pub now: Arc<Sequence>,
}

/// What an edit did to a film.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Account {
    /// The open sequence first, titles last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sequences: Vec<InSequence>,
    /// Sequences that are gone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Named>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub media: List<Named>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub bins: List<Named>,
    #[serde(skip_serializing_if = "List::is_empty")]
    pub cameras: List<Named>,
    /// Cards of the papers: scenes, footage, cast and findings. The one of a file has the id of the file.
    #[serde(skip_serializing_if = "List::is_empty")]
    pub papers: List<Named>,
    /// What is different about the film itself: name, note, which sequence is open.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<What>,
    /// Entries that are not listed, over all sequences and lists. 0 means that the account is whole. When this is more than
    /// the sequences say, whole sequences found no room, and only a new reading of the film shows them.
    pub left_out: usize,
}

/// What differs between two states of a film, in at most `most` entries. Whatever finds no room is counted in `left_out`.
pub fn account(before: &Project, after: &Project, most: usize) -> Account {
    let mut out = Account::default();
    if std::ptr::eq(before, after) {
        return out;
    }
    for (what, differs) in [(What::Name, before.name != after.name), (What::Note, before.notes != after.notes), (What::Open, before.active_sequence != after.active_sequence)] {
        if differs {
            out.what.push(what);
        }
    }
    if before.brand != after.brand {
        out.what.push(What::Brand);
    }
    if before.consents != after.consents {
        out.what.push(What::People);
    }
    papers(before.papers.as_deref(), after.papers.as_deref(), &mut out);
    let mut room = most.saturating_sub(out.what.len().min(1));
    let inside = inside_titles(before, after);
    let mut order: Vec<&Arc<Sequence>> = after.sequences.iter().collect();
    order.sort_by_key(|s| (s.title, s.id != after.active_sequence));
    for a in order {
        let b = before.sequence(a.id);
        if b.is_some_and(|b| Arc::ptr_eq(a, b)) && !inside.contains_key(&a.id) {
            continue;
        }
        let Some(mut s) = in_sequence(before, after, b, a, inside.get(&a.id)) else { continue };
        if room == 0 {
            out.left_out += s.own() + s.lists().iter().sum::<usize>();
            continue;
        }
        s.limit(&mut room);
        out.left_out += s.left_out.map_or(0, |r| r.entries);
        out.sequences.push(s);
    }
    out.gone = before.sequences.iter().filter(|b| after.sequence(b.id).is_none()).map(|b| Named { id: b.id, name: b.name.clone() }).collect();
    out.left_out += out.gone.len().saturating_sub(room);
    out.gone.truncate(room);
    room -= out.gone.len();
    out.media = named(&before.media, &after.media, |x, y| same(x, y), |m| Named { id: m.id, name: m.name.clone() });
    out.bins = named(&before.bins, &after.bins, |x, y| x == y, |m| Named { id: m.id, name: m.name.clone() });
    out.cameras = named(&before.multicams, &after.multicams, |x, y| same(x, y), |m| Named { id: m.id, name: m.name.clone() });
    for l in [&mut out.media, &mut out.bins, &mut out.cameras, &mut out.papers] {
        let n = l.len().min(room);
        l.keep(n, |_| out.left_out += 1);
        room -= n;
    }
    out
}

fn papers(b: Option<&Papers>, a: Option<&Papers>, out: &mut Account) {
    if b == a {
        return;
    }
    let none = Papers::default();
    let (b, a) = (b.unwrap_or(&none), a.unwrap_or(&none));
    let order = |l: &Papers, o: &Papers| l.scenes.iter().map(|c| c.id).filter(|c| o.scene(*c).is_some()).collect::<Vec<_>>();
    for (what, differs) in [(What::Treatment, b.treatment != a.treatment), (What::Cards, order(b, a) != order(a, b)), (What::Stage, b.run != a.run)] {
        if differs {
            out.what.push(what);
        }
    }
    let all = [
        named(&b.scenes, &a.scenes, |x, y| same(x, y), |c| Named { id: c.id, name: c.name.clone() }),
        named(&b.footage, &a.footage, |x, y| same(x, y), |c| Named { id: c.media, name: "footage".into() }),
        named(&b.cast, &a.cast, |x, y| same(x, y), |c| Named { id: c.id, name: c.name.clone() }),
        named(&b.findings, &a.findings, |x, y| same(x, y), |c| Named { id: c.id, name: short_name(&c.text) }),
    ];
    for l in all {
        out.papers.made.extend(l.made);
        out.papers.changed.extend(l.changed);
        out.papers.gone.extend(l.gone);
    }
}

fn named<T>(b: &[T], a: &[T], equal: impl Fn(&T, &T) -> bool, entry: impl Fn(&T) -> Named) -> List<Named> {
    listed(b, a, |x| entry(x).id, equal, |x| entry(x))
}

/// Compares two lists by id.
fn listed<T, E>(b: &[T], a: &[T], id: impl Fn(&T) -> Id, equal: impl Fn(&T, &T) -> bool, entry: impl Fn(&T) -> E) -> List<E> {
    let mut l = List::default();
    if b.len() == a.len() && b.iter().zip(a).all(|(x, y)| id(x) == id(y) && equal(x, y)) {
        return l;
    }
    let mut old: HashMap<Id, &T> = b.iter().map(|x| (id(x), x)).collect();
    for y in a {
        match old.remove(&id(y)) {
            None => l.made.push(entry(y)),
            Some(x) if equal(x, y) => {}
            Some(_) => l.changed.push(entry(y)),
        }
    }
    l.gone = b.iter().filter(|x| old.contains_key(&id(x))).map(entry).collect();
    l
}

/// Clips that show a title in which something changed: by sequence, then by clip.
fn inside_titles(before: &Project, after: &Project) -> HashMap<Id, HashMap<Id, Vec<What>>> {
    let mut out: HashMap<Id, HashMap<Id, Vec<What>>> = HashMap::new();
    let words = |s: &Sequence| s.clips().find_map(|(_, c)| c.text());
    let mut todo: Vec<(Id, bool)> = after
        .sequences
        .iter()
        .filter(|a| a.title)
        .filter_map(|a| before.sequence(a.id).filter(|b| !Arc::ptr_eq(a, b) && a.tracks != b.tracks).map(|b| (a.id, words(a) != words(b))))
        .collect();
    let mut seen = 0;
    while let Some(&(id, new_words)) = todo.get(seen) {
        seen += 1;
        for s in &after.sequences {
            for (_, c) in s.clips().filter(|(_, c)| matches!(c.content, Content::Sequence { sequence } if sequence == id)) {
                out.entry(s.id).or_default().insert(c.id, if new_words { vec![What::Words, What::Layers] } else { vec![What::Layers] });
                if s.title && !todo.iter().any(|t| t.0 == s.id) {
                    todo.push((s.id, false));
                }
            }
        }
    }
    out
}

/// What happened to one thing of the older reading.
#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Same,
    Moved(i64),
    Gone,
    /// It is listed by itself.
    Listed,
}

/// Neighbours on one lane with the same fate.
struct Piece {
    by: i64,
    first: i64,
    last: i64,
    end: i64,
    /// Starts of the nearest things before and after that had another fate, and so must stay outside.
    lo: i64,
    next: i64,
    things: Vec<usize>,
}

/// Runs of things on one lane, sorted by start, that all have a fate `of` which gives a number.
fn pieces(lane: impl Iterator<Item = (i64, i64, Fate)>, of: impl Fn(Fate) -> Option<i64>) -> Vec<Piece> {
    let mut v: Vec<Piece> = vec![];
    let (mut open, mut lo) = (false, i64::MIN);
    for (i, (start, end, fate)) in lane.enumerate() {
        let by = of(fate);
        if by.is_none() && matches!(fate, Fate::Listed | Fate::Gone) {
            continue;
        }
        match by {
            Some(by) if open && v.last().is_some_and(|p| p.by == by) => {
                let p = v.last_mut().unwrap();
                (p.last, p.end) = (start, p.end.max(end));
                p.things.push(i);
            }
            _ => {
                if open && let Some(p) = v.last_mut() {
                    (p.next, lo) = (start, p.last);
                }
                open = by.is_some();
                match by {
                    Some(by) => v.push(Piece { by, first: start, last: start, end, lo, next: i64::MAX, things: vec![i] }),
                    None => lo = start,
                }
            }
        }
    }
    v
}

/// What a lane holds: the clips of a track of the older film, or its markers, notes or scenes.
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Track(usize),
    Markers,
    Notes,
    Scenes,
}

/// Pieces of several lanes that one line can tell.
struct Joined {
    run: Run,
    first: i64,
    last: i64,
    end: i64,
    lo: i64,
    next: i64,
    things: Vec<(Lane, Vec<usize>)>,
}

fn join(pieces: Vec<(Lane, Piece)>) -> Vec<Joined> {
    let mut v: Vec<Joined> = vec![];
    let mut by: HashMap<i64, Vec<usize>> = HashMap::new();
    for (lane, p) in pieces {
        let fits = |j: &Joined| j.lo.max(p.lo) < j.first.min(p.first) && j.last.max(p.last) < j.next.min(p.next);
        let own = by.entry(p.by).or_default();
        // Two things at one frame with different fates cannot be told apart by a frame.
        let at = own.iter().rev().take(32).copied().find(|i| fits(&v[*i])).filter(|_| p.lo < p.first && p.last < p.next);
        let i = at.unwrap_or_else(|| {
            v.push(Joined { run: Run { by: p.by, ..Default::default() }, first: p.first, last: p.last, end: p.end, lo: p.lo, next: p.next, things: vec![] });
            own.push(v.len() - 1);
            v.len() - 1
        });
        let j = &mut v[i];
        (j.first, j.last, j.end, j.lo, j.next) = (j.first.min(p.first), j.last.max(p.last), j.end.max(p.end), j.lo.max(p.lo), j.next.min(p.next));
        match lane {
            Lane::Track(_) => j.run.clips += p.things.len(),
            Lane::Markers => j.run.markers += p.things.len(),
            Lane::Notes => j.run.notes += p.things.len(),
            Lane::Scenes => j.run.scenes += p.things.len(),
        }
        j.things.push((lane, p.things));
    }
    for j in &mut v {
        j.run.from = j.first;
        j.run.to = (j.next != i64::MAX).then(|| j.next.min(j.end));
    }
    v
}

fn in_sequence(before: &Project, after: &Project, b: Option<&Arc<Sequence>>, a: &Arc<Sequence>, inside: Option<&HashMap<Id, Vec<What>>>) -> Option<InSequence> {
    let mut s = InSequence {
        sequence: a.id,
        name: a.name.clone(),
        made: b.is_none(),
        title: a.title,
        clips_now: a.tracks.iter().map(|t| t.clips.len()).sum(),
        end: a.duration(),
        what: vec![],
        moved: vec![],
        cleared: vec![],
        clips: List::default(),
        tracks: List::default(),
        order: None,
        transitions: List::default(),
        scenes: List::default(),
        chapters: List::default(),
        markers: List::default(),
        notes: List::default(),
        left_out: None,
        now: a.clone(),
    };
    let Some(b) = b else { return Some(s) };
    for (what, differs) in [
        (What::Name, a.name != b.name),
        (What::Settings, a.settings != b.settings || a.title != b.title),
        (What::Marks, (a.mark_in, a.mark_out) != (b.mark_in, b.mark_out)),
        (What::Sound, a.master != b.master),
        (What::Main, a.main != b.main),
    ] {
        if differs {
            s.what.push(what);
        }
    }
    s.chapters = listed(&b.chapters, &a.chapters, |c| c.id, |x, y| x == y, Clone::clone);
    let mut moved: Vec<(Lane, Piece)> = vec![];
    // Markers, notes and scenes in the order of time, each with what happened to it.
    let mut lane = |lane: Lane, v: Vec<(i64, i64, Fate)>| moved.extend(pieces(v.into_iter(), |f| if let Fate::Moved(d) = f { Some(d) } else { None }).into_iter().map(|p| (lane, p)));
    let mut old_markers: Vec<&Marker> = b.markers.iter().collect();
    old_markers.sort_by_key(|m| m.frame);
    let shifted = |m: &Marker, d: i64| Marker { frame: m.frame + d, ..m.clone() };
    if b.markers != a.markers {
        let fates = fates(&old_markers, &a.markers, |m| m.id, |x, y| (x.frame != y.frame && *y == shifted(x, y.frame - x.frame)).then(|| y.frame - x.frame), &mut s.markers);
        lane(Lane::Markers, old_markers.iter().zip(fates).map(|(m, f)| (m.frame, m.frame + m.duration.max(1), f)).collect());
    }
    let mut old_notes: Vec<&Note> = b.notes.iter().collect();
    old_notes.sort_by_key(|n| n.frame);
    if b.notes != a.notes {
        let fates = fates(&old_notes, &a.notes, |n| n.id, |x, y| (x.frame != y.frame && (&x.text, &x.by, &x.answers) == (&y.text, &y.by, &y.answers)).then(|| y.frame - x.frame), &mut s.notes);
        lane(Lane::Notes, old_notes.iter().zip(fates).map(|(n, f)| (n.frame, n.frame + 1, f)).collect());
    }
    let old_scenes: Vec<&Scene> = b.scenes.iter().collect();
    if b.scenes != a.scenes {
        let fates = fates(&old_scenes, &a.scenes, |x| x.id, |x, y| (x.start != y.start && *y == Scene { start: y.start, ..(*x).clone() }).then(|| y.start - x.start), &mut s.scenes);
        lane(Lane::Scenes, old_scenes.iter().zip(fates).map(|(x, f)| (x.start, x.end(), f)).collect());
    }

    let touched = |t: &Track, o: Option<&Arc<Track>>| o.is_none_or(|o| !std::ptr::eq(t, &**o)) || inside.is_some_and(|m| t.clips.iter().any(|c| m.contains_key(&c.id)));
    let old: Vec<(usize, &Arc<Track>)> = b.tracks.iter().enumerate().filter(|(_, t)| touched(t, a.track(t.id))).collect();
    let now: Vec<&Arc<Track>> = a.tracks.iter().filter(|t| touched(t, b.track(t.id))).collect();
    if !(old.is_empty() && now.is_empty()) {
        let places: HashMap<Id, (&Arc<Track>, &Arc<Clip>)> = now.iter().flat_map(|t| t.clips.iter().map(move |c| (c.id, (*t, c)))).collect();
        let mut known: HashMap<Id, (Id, &Arc<Clip>)> = HashMap::with_capacity(places.len());
        let mut gone: Vec<(Lane, Piece)> = vec![];
        for (i, t) in &old {
            let stays = a.track(t.id).is_some();
            let fates: Vec<Fate> = t
                .clips
                .iter()
                .map(|x| {
                    known.insert(x.id, (t.id, x));
                    let Some((on, y)) = places.get(&x.id) else { return if stays { Fate::Gone } else { Fate::Listed } };
                    let title = inside.and_then(|m| m.get(&x.id));
                    if on.id == t.id && title.is_none() {
                        if Arc::ptr_eq(x, y) {
                            return Fate::Same;
                        }
                        if same_but_place(x, y) {
                            return if x.start == y.start { Fate::Same } else { Fate::Moved(y.start - x.start) };
                        }
                    }
                    let (mut what, settings) = differences(x, y);
                    if on.id != t.id {
                        what.insert(what.iter().take_while(|w| **w < What::Track).count(), What::Track);
                    }
                    for w in title.into_iter().flatten() {
                        if !what.contains(w) {
                            what.push(*w);
                        }
                    }
                    s.clips.changed.push(ClipEntry { what, settings, ..entry(after, a, on.id, y) });
                    Fate::Listed
                })
                .collect();
            if stays {
                let lane = |of: &dyn Fn(Fate) -> Option<i64>| pieces(t.clips.iter().zip(&fates).map(|(c, f)| (c.start, c.end(), *f)), of).into_iter().map(|p| (Lane::Track(*i), p)).collect::<Vec<_>>();
                moved.extend(lane(&|f| if let Fate::Moved(d) = f { Some(d) } else { None }));
                gone.extend(lane(&|f| (f == Fate::Gone).then_some(0)));
            }
        }
        for t in &now {
            s.clips.made.extend(t.clips.iter().filter(|c| !known.contains_key(&c.id)).map(|c| entry(after, a, t.id, c)));
        }
        for mut j in join(gone) {
            if j.run.clips < MANY {
                for (l, v) in &j.things {
                    let Lane::Track(t) = l else { continue };
                    s.clips.gone.extend(v.iter().map(|i| entry(before, b, b.tracks[*t].id, &b.tracks[*t].clips[*i])));
                }
            } else {
                j.run.tracks = lanes(b, &j.things);
                s.cleared.push(j.run);
            }
        }
        // The track of a clip decides what it is good for, so its group can change with its clips.
        let index = |s: &Sequence, id: Id| s.tracks.iter().position(|t| t.id == id).unwrap_or(0);
        for y in &now {
            match b.track(y.id) {
                None => s.tracks.made.push(track(y, index(a, y.id), vec![])),
                Some(x) => {
                    let what = track_differences(x, y);
                    if !what.is_empty() {
                        s.tracks.changed.push(track(y, index(a, y.id), what));
                    }
                }
            }
        }
        s.tracks.gone = old.iter().filter(|(_, t)| a.track(t.id).is_none()).map(|(i, t)| track(t, *i, vec![])).collect();
        joints(b, a, &old, &now, &mut s.transitions);
    }
    let mut order: Vec<Id> = b.tracks.iter().map(|t| t.id).filter(|t| a.track(*t).is_some()).collect();
    for t in &s.tracks.made {
        order.insert(t.index.min(order.len()), t.id);
    }
    if !order.iter().eq(a.tracks.iter().map(|t| &t.id)) {
        s.order = Some(a.tracks.iter().map(|t| t.id).collect());
    }

    for mut j in join(moved) {
        if j.run.things() >= MANY && j.lo < j.first && j.last < j.next {
            j.run.tracks = lanes(b, &j.things);
            s.moved.push(j.run);
            continue;
        }
        for (l, v) in &j.things {
            for i in v {
                match l {
                    Lane::Track(t) => {
                        let x = &b.tracks[*t];
                        if let Some((on, c)) = a.find_clip(x.clips[*i].id) {
                            s.clips.changed.push(ClipEntry { what: vec![What::Place], ..entry(after, a, on.id, c) });
                        }
                    }
                    Lane::Markers => s.markers.changed.extend(a.markers.iter().find(|m| m.id == old_markers[*i].id).cloned()),
                    Lane::Notes => s.notes.changed.extend(a.note(old_notes[*i].id).cloned()),
                    Lane::Scenes => s.scenes.changed.extend(a.scene(old_scenes[*i].id).cloned()),
                }
            }
        }
    }
    s.moved.sort_by_key(|r| r.from);
    s.cleared.sort_by_key(|r| r.from);
    for v in [&mut s.clips.made, &mut s.clips.changed, &mut s.clips.gone] {
        v.sort_by_key(|c| (c.start, c.track));
    }
    s.markers.changed.sort_by_key(|m| m.frame);
    s.notes.changed.sort_by_key(|n| n.frame);
    s.scenes.changed.sort_by_key(|x| x.start);
    let nothing = s.lists().iter().all(|n| *n == 0) && s.what.is_empty() && s.order.is_none();
    (!nothing).then_some(s)
}

fn lanes(b: &Sequence, things: &[(Lane, Vec<usize>)]) -> Vec<Id> {
    things.iter().filter_map(|(l, _)| if let Lane::Track(i) = l { Some(b.tracks[*i].id) } else { None }).collect()
}

/// What happened to each thing of a list, with what only moved left to the caller and the rest put on the list.
fn fates<T: Clone + PartialEq>(b: &[&T], a: &[T], id: impl Fn(&T) -> Id, moved: impl Fn(&T, &T) -> Option<i64>, l: &mut List<T>) -> Vec<Fate> {
    let mut now: BTreeMap<Id, &T> = a.iter().map(|x| (id(x), x)).collect();
    let v = b
        .iter()
        .map(|x| match now.remove(&id(x)) {
            None => {
                l.gone.push((*x).clone());
                Fate::Listed
            }
            Some(y) if y == *x => Fate::Same,
            Some(y) => match moved(x, y) {
                Some(d) => Fate::Moved(d),
                None => {
                    l.changed.push(y.clone());
                    Fate::Listed
                }
            },
        })
        .collect();
    l.made = a.iter().filter(|x| now.contains_key(&id(x))).cloned().collect();
    v
}

/// Settles which transitions were made, changed or removed. One that only moved with its clips is none of these.
fn joints(b: &Sequence, a: &Sequence, old: &[(usize, &Arc<Track>)], now: &[&Arc<Track>], l: &mut List<Joint>) {
    let joint = |t: &Track, x: &Transition| {
        let (start, end) = t.transition_span(x).unwrap_or_default();
        Joint { track: t.id, start, end, transition: x.clone() }
    };
    for y in now {
        let was = b.track(y.id);
        if was.is_some_and(|x| x.transitions == y.transitions) {
            continue;
        }
        for x in &y.transitions {
            match b.tracks.iter().find_map(|t| t.transitions.iter().find(|o| o.id == x.id).map(|o| (t.id, o))) {
                None => l.made.push(joint(y, x)),
                Some((t, o)) if t == y.id && o == x => {}
                Some(_) => l.changed.push(joint(y, x)),
            }
        }
    }
    for (_, t) in old {
        l.gone.extend(t.transitions.iter().filter(|x| !a.tracks.iter().any(|y| y.transitions.iter().any(|o| o.id == x.id))).map(|x| joint(t, x)));
    }
}

fn track(t: &Arc<Track>, index: usize, what: Vec<What>) -> TrackEntry {
    TrackEntry { id: t.id, name: t.name.clone(), kind: t.kind, group: t.group(), index, clips: t.clips.len(), what, locked: t.locked, muted: t.muted, solo: t.solo, hidden: t.hidden, sync: t.sync, track: t.clone() }
}

fn track_differences(b: &Track, a: &Track) -> Vec<What> {
    [
        (What::Name, a.name != b.name),
        (What::Group, a.role != b.role || a.kind != b.kind || a.group() != b.group()),
        (What::Locked, (a.locked, &a.locked_by) != (b.locked, &b.locked_by)),
        (What::Muted, a.muted != b.muted),
        (What::Solo, a.solo != b.solo),
        (What::Hidden, a.hidden != b.hidden),
        (What::Sync, a.sync != b.sync),
        (What::Sound, a.channel != b.channel),
        (What::Style, a.style != b.style),
        (What::Height, a.height != b.height),
    ]
    .into_iter()
    .filter_map(|(w, differs)| differs.then_some(w))
    .collect()
}

fn entry(p: &Project, s: &Sequence, track: Id, c: &Arc<Clip>) -> ClipEntry {
    let source = matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }).then(|| [c.src_in, c.src_in + c.source_span(s.settings.rate)]);
    let words = c.params.get("text").map(|t| t.value.text()).or_else(|| p.title_of(c).and_then(|_| p.title_text(c)));
    ClipEntry { id: c.id, name: c.name.clone(), track, start: c.start, end: c.end(), what: vec![], settings: vec![], source, words, clip: c.clone() }
}

/// What differs between two states of a clip, apart from its track, and the settings that differ by their paths.
pub fn differences(b: &Clip, a: &Clip) -> (Vec<What>, Vec<String>) {
    let mut d = Differences::default();
    d.when(What::Place, a.start != b.start);
    d.when(What::Length, a.duration != b.duration);
    match (&b.content, &a.content) {
        (Content::Caption { words: x }, Content::Caption { words: y }) => d.when(What::Words, x != y),
        (x, y) => d.when(What::Source, x != y),
    }
    d.when(What::Source, a.src_in != b.src_in);
    d.when(What::Speed, a.speed != b.speed);
    d.params("transform", &b.transform, &a.transform);
    d.params("content", &b.params, &a.params);
    d.params("audio", &b.audio.params, &a.audio.params);
    for (name, differs) in [("blend", a.blend != b.blend), ("three_d", a.three_d != b.three_d), ("motion_blur", a.motion_blur != b.motion_blur), ("parent", a.parent != b.parent)] {
        if differs {
            d.what.push(What::Settings);
            d.paths.push(name.into());
        }
    }
    for (group, x, y) in [("fx", &b.effects, &a.effects), ("audiofx", &b.audio.effects, &a.audio.effects)] {
        if x == y {
            continue;
        }
        d.what.push(What::Effects);
        for e in y {
            if let Some(o) = x.iter().find(|o| o.id == e.id) {
                d.inside(&format!("{group}.{}", e.id), &o.params, &e.params);
            }
        }
    }
    if a.masks != b.masks {
        d.what.push(What::Masks);
        for m in &a.masks {
            if let Some(o) = b.masks.iter().find(|o| o.id == m.id) {
                d.inside(&format!("mask.{}", m.id), &o.params, &m.params);
            }
        }
    }
    d.when(What::Nodes, a.graph != b.graph);
    d.when(What::Links, (a.link, a.group) != (b.link, b.group));
    d.when(What::Name, a.name != b.name);
    d.when(What::Note, a.note != b.note);
    d.when(What::Label, a.label != b.label);
    d.when(What::Enabled, a.enabled != b.enabled);
    d.when(What::Made, a.made != b.made);
    d.what.sort_unstable();
    d.what.dedup();
    if d.what.is_empty() && a != b {
        d.what.push(What::Other);
    }
    (d.what, d.paths)
}

#[derive(Default)]
struct Differences {
    what: Vec<What>,
    paths: Vec<String>,
}

impl Differences {
    fn when(&mut self, what: What, differs: bool) {
        if differs {
            self.what.push(what);
        }
    }

    fn params(&mut self, group: &str, b: &ParamMap, a: &ParamMap) {
        self.each(group, b, a, true);
    }

    /// Settings of an effect or a mask: the kind of thing they belong to is told already.
    fn inside(&mut self, group: &str, b: &ParamMap, a: &ParamMap) {
        self.each(group, b, a, false);
    }

    fn each(&mut self, group: &str, b: &ParamMap, a: &ParamMap, own: bool) {
        if b == a {
            return;
        }
        for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
            let (x, y) = (b.get(k), a.get(k));
            if x == y {
                continue;
            }
            let keys = x.map(|p| (&p.keys[..], &p.expr)).unwrap_or((&[], &None)) != y.map(|p| (&p.keys[..], &p.expr)).unwrap_or((&[], &None));
            if keys {
                self.what.push(What::Keyframes);
            } else if own {
                self.what.push(if group == "content" && k == "text" { What::Words } else { What::Settings });
            }
            self.paths.push(format!("{group}.{k}"));
        }
    }
}

impl InSequence {
    fn lists(&self) -> [usize; 9] {
        [self.moved.len(), self.cleared.len(), self.clips.len(), self.tracks.len(), self.transitions.len(), self.scenes.len(), self.chapters.len(), self.markers.len(), self.notes.len()]
    }

    /// One entry when the sequence itself is new or different.
    fn own(&self) -> usize {
        (self.made || !self.what.is_empty() || self.order.is_some()) as usize
    }

    /// Keeps what there is room for and counts the rest.
    fn limit(&mut self, room: &mut usize) {
        *room -= self.own();
        let sizes = self.lists();
        let mut keep = [0; 9];
        for most in [SHARE, usize::MAX] {
            for (k, n) in keep.iter_mut().zip(sizes) {
                let more = n.min(most).saturating_sub(*k).min(*room);
                *k += more;
                *room -= more;
            }
        }
        if keep == sizes {
            return;
        }
        let mut rest = Rest::default();
        let end = self.end;
        for (v, k) in [(&mut self.moved, keep[0]), (&mut self.cleared, keep[1])] {
            v.drain(k.min(v.len())..).for_each(|r| {
                let to = r.to.unwrap_or(end.max(r.from)).max(end);
                rest.add(r.clips, r.from.min(r.from.saturating_add(r.by)), to)
            });
        }
        let now = self.now.clone();
        self.clips.keep(keep[2], |c| rest.add(1, c.start, c.end));
        self.tracks.keep(keep[3], |_| rest.add(0, 0, end));
        self.transitions.keep(keep[4], |x| rest.add(0, x.start, x.end));
        self.scenes.keep(keep[5], |x| rest.add(0, x.start, x.end()));
        self.chapters.keep(keep[6], |x| {
            let (from, to) = now.chapter_range(x.id).unwrap_or_default();
            rest.add(0, from, to)
        });
        self.markers.keep(keep[7], |m| rest.add(0, m.frame, m.frame + m.duration.max(1)));
        self.notes.keep(keep[8], |n| rest.add(0, n.frame, n.frame + 1));
        self.left_out = Some(rest);
    }
}

impl Account {
    pub fn is_empty(&self) -> bool {
        *self == Account::default()
    }

    /// The account in sentences, one for each entry and one more when something was left out. Places are frames.
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![];
        let words = |w: &[What]| w.iter().map(|w| w.name()).collect::<Vec<_>>().join(", ");
        if !self.what.is_empty() {
            v.push(format!("The film changed: {}.", words(&self.what)));
        }
        let several = self.sequences.len() > 1;
        for s in &self.sequences {
            let at = if several && !s.made { format!(" In '{}'.", s.name) } else { String::new() };
            if s.made {
                v.push(format!("{} {} '{}' is new, with {} and {} frames.", if s.title { "Title" } else { "Sequence" }, s.sequence, s.name, count(s.clips_now, "clip"), s.end));
            } else if !s.what.is_empty() || s.order.is_some() {
                let mut w = words(&s.what);
                if s.order.is_some() {
                    w += if w.is_empty() { "order of the tracks" } else { ", order of the tracks" };
                }
                v.push(format!("Sequence {} '{}' changed: {w}.", s.sequence, s.name));
            }
            v.extend(s.moved.iter().map(|r| format!("{} moved by {}.{at}", r.said(), r.by)));
            v.extend(s.cleared.iter().map(|r| format!("{} went.{at}", r.said())));
            for c in &s.clips.changed {
                v.push(format!("Clip {} '{}' changed: {}. It is on track {}, {} to {}.{at}", c.id, c.name, words(&c.what), c.track, c.start, c.end));
            }
            v.extend(s.clips.gone.iter().map(|c| format!("Clip {} '{}' is gone. It was on track {}, {} to {}.{at}", c.id, c.name, c.track, c.start, c.end)));
            v.extend(s.clips.made.iter().map(|c| format!("Clip {} '{}' is new on track {}, {} to {}.{at}", c.id, c.name, c.track, c.start, c.end)));
            v.extend(s.tracks.changed.iter().map(|t| format!("Track {} '{}' changed: {}.{at}", t.id, t.name, words(&t.what))));
            v.extend(s.tracks.gone.iter().map(|t| format!("Track {} '{}' is gone with {}.{at}", t.id, t.name, count(t.clips, "clip"))));
            v.extend(s.tracks.made.iter().map(|t| format!("Track {} '{}' is new.{at}", t.id, t.name)));
            told(&mut v, &s.transitions, |x| format!("Transition {}", x.transition.id), |x| format!("{} to {}", x.start, x.end), &at);
            told(&mut v, &s.scenes, |x| format!("Scene {} '{}'", x.id, x.name), |x| format!("{} to {}", x.start, x.end()), &at);
            told(&mut v, &s.chapters, |x| format!("Chapter {} '{}'", x.id, x.name), |_| String::new(), &at);
            told(&mut v, &s.markers, |x| format!("Marker {} '{}'", x.id, x.name), |x| format!("frame {}", x.frame), &at);
            told(&mut v, &s.notes, |x| format!("Note {}", x.id), |x| format!("frame {}", x.frame), &at);
        }
        v.extend(self.gone.iter().map(|s| format!("Sequence {} '{}' is gone.", s.id, s.name)));
        for (what, l) in [("File", &self.media), ("Folder", &self.bins), ("Cameras", &self.cameras), ("Card", &self.papers)] {
            told(&mut v, l, |x| format!("{what} {} '{}'", x.id, x.name), |_| String::new(), "");
        }
        if self.left_out > 0 {
            let from = self.sequences.iter().filter_map(|s| s.left_out.map(|r| format!("'{}' from {} to {}", s.name, r.from, r.to))).collect::<Vec<_>>().join(", ");
            let more = if self.left_out == 1 { "1 more change is".to_string() } else { format!("{} more changes are", self.left_out) };
            v.push(if from.is_empty() { format!("{more} not listed.") } else { format!("{more} not listed. Read again: {from}.") });
        }
        v
    }
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn told<T>(v: &mut Vec<String>, l: &List<T>, name: impl Fn(&T) -> String, place: impl Fn(&T) -> String, at: &str) {
    for (how, list) in [("changed", &l.changed), ("is gone", &l.gone), ("is new", &l.made)] {
        v.extend(list.iter().map(|x| match place(x) {
            p if p.is_empty() => format!("{} {how}.{at}", name(x)),
            p => format!("{} {how}: {p}.{at}", name(x)),
        }));
    }
}

impl Run {
    /// "41 clips and 2 scenes from frame 900 on"
    fn said(&self) -> String {
        let all: Vec<String> = [(self.clips, "clip"), (self.scenes, "scene"), (self.markers, "marker"), (self.notes, "note")].into_iter().filter(|x| x.0 > 0).map(|(n, w)| count(n, w)).collect();
        let what = match &all[..] {
            [a] => a.clone(),
            [a @ .., b] => format!("{} and {b}", a.join(", ")),
            [] => String::new(),
        };
        match self.to {
            Some(to) => format!("{what} between frame {} and {to}", self.from),
            None => format!("{what} from frame {} on", self.from),
        }
    }
}
