//! Finds what a person types into "Do or find anything" (`docs/design.md`, 4.5): commands, and everything in the film.
//! Nothing here touches the window.

use std::sync::Arc;

use gpui::SharedString;
use vv_core::model::{Content, MediaItem};
use vv_core::{Id, Project};
use vv_engine::moments::{Moment, MomentKind, Place};

use crate::names::length_name;
use crate::registry::Named;

/// The most rows the list shows, with the last one that asks the AI.
pub const ROWS: usize = 10;

/// The label lines of the list, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Begin,
    Lately,
    Commands,
    Things,
    Clips,
    Footage,
    Said,
    Seen,
    Marks,
    Scenes,
    Settings,
    /// The last row. It has no label line.
    Ask,
}

impl Group {
    pub fn label(self) -> Option<&'static str> {
        Some(match self {
            Group::Begin => "To begin",
            Group::Lately => "Used last",
            Group::Commands => "Commands",
            Group::Things => "Effects, titles and looks",
            Group::Clips => "Clips",
            Group::Footage => "Footage",
            Group::Said => "Said",
            Group::Seen => "Seen",
            Group::Marks => "Markers and notes",
            Group::Scenes => "Scenes and sequences",
            Group::Settings => "Settings",
            Group::Ask => return None,
        })
    }
}

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Run(&'static str),
    /// Uses a thing that a region offers by name: the place of the region and the id.
    Use(usize, SharedString),
    /// Goes to a frame of a sequence and selects what is there.
    Go { sequence: Id, frame: i64, pick: Pick },
    File(Id),
    /// Opens another sequence of the film.
    Open(Id),
    /// A stretch of a file that is not in the film, in seconds.
    Part { media: Id, from: f64, to: f64 },
    Page(&'static str),
    /// Turns the field to a request.
    Write,
    Ask,
    /// The same, and the AI gets the whole film.
    AskFilm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Clip(Id),
    Marker(Id),
    Scene(Id),
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub group: Group,
    pub name: SharedString,
    pub fact: SharedString,
    pub act: Act,
}

/// A command as the list sees it.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// The other words people say for it, with commas between them.
    pub also: &'static str,
    pub possible: bool,
}

/// One thing of the film with the words that find it, in small letters.
struct Thing {
    words: String,
    sequence: Id,
    frame: i64,
    pick: Pick,
}

/// The names in the film, ready to be searched with every letter. It belongs to one state of the project.
#[derive(Default)]
pub struct Index {
    clips: Vec<Thing>,
    files: Vec<(String, Id)>,
    marks: Vec<Thing>,
    scenes: Vec<Thing>,
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Index {
    pub fn of(project: &Project) -> Self {
        let mut all = Self { files: project.media.iter().map(|m| (m.name.to_lowercase(), m.id)).collect(), ..Default::default() };
        // The open sequence comes first, then the others. What a title is made of is no place in the film.
        let open = project.active_sequence;
        let mut sequences: Vec<_> = project.sequences.iter().filter(|s| !s.title).collect();
        sequences.sort_by_key(|s| s.id != open);
        for s in sequences {
            let from = all.clips.len();
            for (_, c) in s.clips() {
                all.clips.push(Thing { words: clip_name(project, c).to_lowercase(), sequence: s.id, frame: c.start, pick: Pick::Clip(c.id) });
            }
            all.clips[from..].sort_by_key(|t| t.frame);
            all.marks.extend(s.markers.iter().map(|m| Thing {
                words: format!("{} {}", m.name, m.note).to_lowercase(),
                sequence: s.id,
                frame: m.frame,
                pick: Pick::Marker(m.id),
            }));
            all.marks.extend(s.notes.iter().map(|n| Thing { words: n.text.to_lowercase(), sequence: s.id, frame: n.frame, pick: Pick::Nothing }));
            all.scenes.extend(s.scenes.iter().enumerate().map(|(i, x)| Thing {
                words: format!("scene {} {}", i + 1, x.name).to_lowercase(),
                sequence: s.id,
                frame: x.start,
                pick: Pick::Scene(x.id),
            }));
        }
        all
    }
}

/// The name of a clip: its own, the words of a title or a caption, or the name of its file.
pub fn clip_name(project: &Project, c: &vv_core::Clip) -> String {
    let words = match &c.content {
        Content::Caption { .. } => c.params.get("text").map(|p| p.value.text()),
        _ if c.name.is_empty() => project.title_text(c),
        _ => None,
    };
    match words.map(|w| clean(&w)).filter(|w| !w.is_empty()) {
        Some(w) => w,
        None if !c.name.is_empty() => crate::names::clip_name(project, c),
        None => match &c.content {
            Content::Media { media } => project.media(*media).map(|m| m.name.clone()).unwrap_or_default(),
            _ => String::new(),
        },
    }
}

/// How well some words fit a text in small letters: the text itself, its start, the start of a word in it, every word
/// at the start of a word, every word anywhere. `None` when a word is missing.
fn rank(query: &str, words: &[&str], text: &str) -> Option<u32> {
    let near = |from: usize| 40 - (text.len().saturating_sub(query.len()).min(40) as u32) + if from == 0 { 50 } else { 0 };
    let starts = |i: usize| text[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
    // A word typed whole counts more than the start of a longer one: "tall" is the tall copy and not "Taller tracks".
    let ends = |i: usize| text[i + query.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
    let at = || text.match_indices(query).map(|m| m.0).filter(|&i| starts(i));
    if let Some(i) = at().find(|&i| ends(i)).or_else(|| at().next()) {
        return Some(if text.len() == query.len() { 1000 } else { 800 + near(i) + if ends(i) { 80 } else { 0 } });
    }
    let mut at_starts = true;
    for w in words {
        let mut any = false;
        let start = text.match_indices(w).any(|(i, _)| {
            any = true;
            starts(i)
        });
        if !any {
            return None;
        }
        at_starts &= start;
    }
    Some(if at_starts { 600 } else { 400 } + near(1))
}

/// How well some words fit the other words for a thing. One of them typed whole comes before any name, so that "split"
/// finds the cut and not a view that is called Split.
fn rank_also(query: &str, words: &[&str], also: &str) -> Option<u32> {
    const SMALL: [&str; 13] = ["a", "an", "the", "to", "my", "i", "how", "do", "add", "make", "put", "use", "please"];
    if also.is_empty() {
        return None;
    }
    let bare = words.iter().filter(|w| !SMALL.contains(w)).copied().collect::<Vec<_>>().join(" ");
    let one = |phrase: &str| {
        if phrase == query {
            Some(1040)
        } else if phrase == bare {
            Some(980)
        } else {
            rank(query, words, phrase).filter(|r| *r >= 600).map(|r| r - 100)
        }
    };
    also.split(", ").filter_map(one).max()
}

/// How well `query` fits `text` when letters are left out, as in "exprt" or "ctph". A letter counts when it starts a word
/// or follows the one before it; at most one in four may stand elsewhere. `None` when it does not fit.
fn loose(query: &str, text: &str) -> Option<u32> {
    let letters: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    const NO: u32 = u32::MAX;
    // For every place in the text: how many letters stand elsewhere when the last one stands here.
    let mut row = vec![NO; text.len()];
    for (k, letter) in letters.iter().enumerate() {
        let (mut next, mut least) = (vec![NO; text.len()], if k == 0 { 0 } else { NO });
        for (i, c) in text.iter().enumerate() {
            let starts = i == 0 || !text[i - 1].is_alphanumeric();
            if c == letter {
                let follows = if k > 0 && i > 0 { row[i - 1] } else { NO };
                next[i] = follows.min(least.saturating_add(if starts { 0 } else { 1 }));
            }
            if k > 0 {
                least = least.min(row[i]);
            }
        }
        row = next;
    }
    let weak = row.into_iter().min().filter(|w| *w as usize <= letters.len() / 4)?;
    Some(300 - 60 * weak.min(4) - (text.len() as u32).min(50))
}

/// The best `most` of what fits, best first. What fits equally well keeps its order.
fn best<T>(all: impl Iterator<Item = (u32, T)>, most: usize) -> Vec<T> {
    let mut kept: Vec<(u32, T)> = Vec::with_capacity(most + 1);
    for (points, thing) in all {
        if kept.len() == most && kept.last().is_some_and(|k| k.0 >= points) {
            continue;
        }
        let at = kept.partition_point(|k| k.0 >= points);
        kept.insert(at, (points, thing));
        kept.truncate(most);
    }
    kept.into_iter().map(|k| k.1).collect()
}

/// The commands that fit. One that was used lately comes before its equals, one that is not possible now after all
/// others. Left out letters count only where nothing else fits, and never in a sentence.
fn commands(query: &str, words: &[&str], known: &[Known], lately: &[String]) -> Vec<Row> {
    let row = |c: &Known| Row { group: Group::Commands, name: c.name.into(), fact: "".into(), act: Act::Run(c.id) };
    let used = |c: &Known| lately.iter().any(|id| id == c.id) as u32 * 30;
    let ready = |points: u32, c: &Known| points + used(c) + if c.possible { 1000 } else { 0 };
    let found = best(
        known.iter().filter_map(|c| {
            let own = rank(query, words, &c.name.to_lowercase()).max(rank_also(query, words, c.also));
            // The heading finds a command for a word or two. A sentence that takes a word of it is a request.
            let wide = || (words.len() <= 2).then(|| rank(query, words, &format!("{} {}", c.group, c.name).to_lowercase()))?.map(|r| r / 2);
            Some((ready(own.or_else(wide)?, c), row(c)))
        }),
        ROWS,
    );
    if !found.is_empty() || words.len() > 2 || query.chars().count() < 2 {
        return found;
    }
    best(known.iter().filter_map(|c| Some((ready(loose(query, c.name)?, c), row(c)))), ROWS)
}

/// The effects, titles, transitions and looks that fit. What only stands in the description counts for a word or two.
fn named(query: &str, words: &[&str], all: &[(usize, Named)]) -> Vec<Row> {
    let fits = |n: &Named| {
        let own = rank(query, words, &n.name.to_lowercase());
        own.or_else(|| (words.len() <= 2 && query.chars().count() > 2).then(|| rank(query, words, &n.words).filter(|r| *r >= 600).map(|r| r / 2))?)
    };
    let row = |region: usize, n: &Named| Row { group: Group::Things, name: n.name.clone(), fact: n.kind.into(), act: Act::Use(region, n.id.clone()) };
    let mut found = best(all.iter().filter_map(|(region, n)| Some((fits(n)?, row(*region, n)))), ROWS);
    // Two of one kind with one name are one thing for the person.
    let mut seen = std::collections::HashSet::new();
    found.retain(|r| seen.insert((r.name.clone(), r.fact.clone())));
    found
}

/// A piece of what is said that shows the found words, however long it is.
fn around(text: &str, found: Option<&[usize; 2]>) -> String {
    const BEFORE: usize = 24;
    let from = found.map_or(0, |f| f[0]);
    if from <= BEFORE || !text.is_char_boundary(from) {
        return text.into();
    }
    let word = |i: &usize| from - i <= BEFORE && text[..*i].ends_with(' ');
    let start = text.char_indices().map(|c| c.0).take_while(|i| *i <= from).find(word).unwrap_or(from);
    format!("\u{2026}{}", &text[start..])
}

/// A moment as a row. Names and what stands in the film are found by their own groups.
fn moment(project: &Project, m: &Moment) -> Option<Row> {
    let (group, name) = match m.kind {
        MomentKind::Said => (Group::Said, format!("\u{201c}{}\u{201d}", around(&m.text, m.found.first()))),
        MomentKind::Seen => {
            let file = m.media.and_then(|id| project.media(id)).map(|f| f.name.clone()).unwrap_or_default();
            (Group::Seen, if m.why.is_empty() { file } else { format!("{file}: {}", m.why) })
        }
        _ => return None,
    };
    let (act, fact) = match (&m.place, m.media) {
        (Some(Place { sequence, start, clip, .. }), _) => {
            let rate = project.sequence(*sequence)?.settings.rate;
            (Act::Go { sequence: *sequence, frame: *start, pick: clip.map_or(Pick::Nothing, Pick::Clip) }, length_name(rate.seconds(*start)))
        }
        (None, Some(media)) => (Act::Part { media, from: m.from, to: m.to }, format!("not in the film, {}", length_name(m.from))),
        _ => return None,
    };
    Some(Row { group, name: name.into(), fact: fact.into(), act })
}

/// Everything the search looks through.
pub struct Places<'a> {
    pub known: &'a [Known],
    /// What the regions offer by name, each with the place of its region.
    pub named: &'a [(usize, Named)],
    /// The ids of the commands that were used last, newest first.
    pub lately: &'a [String],
    pub project: &'a Project,
    pub index: &'a Index,
    pub moments: &'a [Moment],
    /// The settings with their pages, and the name of each page.
    pub settings: &'a [(&'static str, &'static str)],
    pub pages: &'a [(&'static str, &'static str)],
}

/// The rows for what was typed. `ai` is the name of the built-in AI, which gets the last row.
pub fn find(query: &str, ai: &str, p: &Places) -> Vec<Row> {
    let typed = clean(query);
    if typed.is_empty() {
        return vec![];
    }
    let low = typed.to_lowercase();
    let words: Vec<&str> = low.split(' ').collect();
    let things = |all: &[Thing], group: Group| -> Vec<Row> {
        best(all.iter().filter_map(|t| Some((rank(&low, &words, &t.words)?, t))), ROWS).into_iter().filter_map(|t| thing_row(p.project, t, group)).collect()
    };
    let mut first = vec![commands(&low, &words, p.known, p.lately), named(&low, &words, p.named)];
    // An effect with exactly this name comes before a command that only has the word in it.
    let whole = |rows: &[Row]| rows.first().is_some_and(|r| r.name.to_lowercase() == low);
    let known_as = |r: &Row| matches!(r.act, Act::Run(id) if p.known.iter().any(|k| k.id == id && k.also.split(", ").any(|w| w == low)));
    if whole(&first[1]) && !whole(&first[0]) && !first[0].first().is_some_and(known_as) {
        first.swap(0, 1);
    }
    let mut groups = first;
    groups.extend([things(&p.index.clips, Group::Clips)]);
    let files = best(p.index.files.iter().filter_map(|(name, id)| Some((rank(&low, &words, name)?, *id))), ROWS);
    groups.push(files.into_iter().filter_map(|id| p.project.media(id)).map(|m| file_row(m)).collect());
    let moments: Vec<Row> = p.moments.iter().filter_map(|m| moment(p.project, m)).collect();
    for kind in [Group::Said, Group::Seen] {
        groups.push(moments.iter().filter(|r| r.group == kind).cloned().collect());
    }
    groups.push(things(&p.index.marks, Group::Marks));
    // The other sequences by their names, before the scenes: a tall copy, a first cut, the way back.
    let others = p.project.sequences.iter().filter(|s| !s.title && s.id != p.project.active_sequence);
    let others = best(others.filter_map(|s| Some((rank(&low, &words, &s.name.to_lowercase())?, s))), ROWS);
    let mut scenes: Vec<Row> = others.into_iter().map(|s| Row { group: Group::Scenes, name: s.name.clone().into(), fact: "Open it".into(), act: Act::Open(s.id) }).collect();
    scenes.extend(things(&p.index.scenes, Group::Scenes));
    groups.push(scenes);
    let page_name = |id: &str| p.pages.iter().find(|x| x.0 == id).map_or("", |x| x.1);
    let settings = p.settings.iter().map(|&(name, page)| (name, page_name(page), page)).chain(p.pages.iter().map(|&(id, name)| (name, "", id)));
    groups.push(best(
        settings.filter_map(|(name, fact, page)| Some((rank(&low, &words, &name.to_lowercase())?, Row { group: Group::Settings, name: name.into(), fact: fact.into(), act: Act::Page(page) }))),
        ROWS,
    ));
    let mut rows = share(groups, ROWS - 1);
    rows.push(Row { group: Group::Ask, name: format!("Ask {ai}: {typed}").into(), fact: "".into(), act: Act::Ask });
    rows
}

fn thing_row(project: &Project, t: &Thing, group: Group) -> Option<Row> {
    let s = project.sequence(t.sequence)?;
    let name = match t.pick {
        Pick::Clip(id) => clip_name(project, s.find_clip(id)?.1),
        Pick::Marker(id) => {
            let m = s.markers.iter().find(|m| m.id == id)?;
            [&m.name, &m.note].into_iter().filter(|w| !w.is_empty()).map(String::as_str).collect::<Vec<_>>().join(": ")
        }
        Pick::Scene(id) => format!("Scene {}, {}", s.scene_number(id)?, s.scene(id)?.name),
        Pick::Nothing => s.notes.iter().find(|n| n.frame == t.frame && n.text.to_lowercase() == t.words)?.text.clone(),
    };
    let at = length_name(s.settings.rate.seconds(t.frame));
    let fact = if s.id == project.active_sequence { at } else { format!("{}, {at}", s.name) };
    Some(Row { group, name: clean(&name).into(), fact: fact.into(), act: Act::Go { sequence: t.sequence, frame: t.frame, pick: t.pick } })
}

fn file_row(m: &Arc<MediaItem>) -> Row {
    let long = if m.info.duration > 0. { length_name(m.info.duration) } else { String::new() };
    Row { group: Group::Footage, name: m.name.clone().into(), fact: long.into(), act: Act::File(m.id) }
}

/// Gives every group with something in it a place among `room` rows, commands up to three, and then one more to each in
/// turn while there is room.
fn share(groups: Vec<Vec<Row>>, room: usize) -> Vec<Row> {
    let mut given = vec![0; groups.len()];
    let others = groups[1..].iter().filter(|g| !g.is_empty()).count();
    given[0] = groups[0].len().min(3).min(room.saturating_sub(others).max(1));
    let mut left = room - given[0];
    while left > 0 {
        let mut any = false;
        for (i, g) in groups.iter().enumerate() {
            if left > 0 && given[i] < g.len() {
                // The first round is for the groups that have nothing yet.
                if i == 0 && given[1..].iter().zip(&groups[1..]).any(|(n, g)| *n == 0 && !g.is_empty()) {
                    continue;
                }
                given[i] += 1;
                left -= 1;
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    groups.into_iter().zip(given).flat_map(|(g, n)| g.into_iter().take(n)).collect()
}

/// What the list shows before anything is typed: how to begin in an empty film, and what was used last. In a film where
/// nothing was used yet it is a few commands that a film needs.
pub fn before(begin: Vec<Row>, known: &[Known], lately: &[String]) -> Vec<Row> {
    const FIRST: [&str; 5] = ["clip.cut", "clip.title", "captions.make", "sound.record", "file.export"];
    let row = |id: &str, group: Group| {
        let c = known.iter().find(|c| c.id == id && c.possible)?;
        Some(Row { group, name: c.name.into(), fact: "".into(), act: Act::Run(c.id) })
    };
    let mut rows = begin;
    let begun: Vec<Act> = rows.iter().map(|r| r.act.clone()).collect();
    rows.extend(lately.iter().filter_map(|id| row(id, Group::Lately)).filter(|r| !begun.contains(&r.act)));
    if rows.is_empty() {
        rows.extend(FIRST.iter().filter_map(|id| row(id, Group::Commands)));
    }
    rows.truncate(ROWS);
    rows
}

/// The list of what was used last, with this one first.
pub fn remember(lately: Vec<String>, id: &str) -> Vec<String> {
    const KEPT: usize = 8;
    std::iter::once(id.to_string()).chain(lately.into_iter().filter(|l| l != id)).take(KEPT).collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use vv_core::Command;
    use vv_core::model::{Clip, Track, TrackKind};

    use super::*;

    fn known() -> Vec<Known> {
        let c = |id, name, group| Known { id, name, group, also: crate::commands::also(id), possible: true };
        vec![
            c("clip.cut", "Cut at the playhead", "Clip"),
            c("clip.cut_all", "Cut all tracks at the playhead", "Clip"),
            c("edit.cut", "Cut out to paste elsewhere", "Edit"),
            c("workspace.colour", "Colour", "Tools"),
            c("colour.bypass", "Bypass the grade", "Colour"),
            c("colour.match", "Match to the clip after", "Colour"),
            c("file.export", "Export", "File"),
            c("list.sound", "Sound, the list", "View"),
            Known { possible: false, ..c("clip.close_gaps", "Close all gaps", "Clip") },
        ]
    }

    fn offered() -> Vec<(usize, Named)> {
        let n = |id: &'static str, name: &'static str, kind, words: &'static str| (0, Named { id: id.into(), name: name.into(), kind, words: words.into() });
        vec![n("blur", "Gaussian blur", "Effect", "gaussian blur soft out of focus"), n("key", "Chroma key", "Effect", "chroma key green screen background")]
    }

    #[test]
    fn a_whole_word_comes_before_the_start_of_a_longer_one() {
        let points = |q: &str, name: &str| rank(q, &[q], name).unwrap();
        assert!(points("tall", "make a tall copy for phones") > points("tall", "taller tracks"));
        assert!(points("cut", "cut at the playhead") > points("cut", "make a rough cut"));
        assert!(points("ta", "taller tracks") > points("ta", "make a tall copy for phones"), "half a word says nothing yet");
    }

    #[test]
    fn a_thing_is_found_by_the_name_a_person_says() {
        let p = film(0);
        let first = |q: &str| look(q, &p, &[], &[])[0].clone();
        for (typed, act) in [("split", "clip.cut"), ("razor", "clip.cut"), ("add a split", "clip.cut"), ("rende", "file.export"), ("color", "workspace.colour"), ("remove gaps", "clip.close_gaps")] {
            assert_eq!(first(typed).act, Act::Run(act), "{typed}");
        }
        assert_eq!((first("blur").group, first("blur").act), (Group::Things, Act::Use(0, "blur".into())));
        assert_eq!(first("gaussian blur").group, Group::Things);
        assert_eq!(first("chroma key").act, Act::Use(0, "key".into()));
        assert_eq!(first("green screen").name, "Chroma key", "by its description");
        assert_eq!(first("green screen").fact, "Effect");
        assert_eq!(first("make the screen of the harbour green").act, Act::Ask, "a sentence is a request");
    }

    #[test]
    fn the_other_words_belong_to_commands_that_exist() {
        for (id, words) in crate::commands::ALSO {
            assert!(words.split(", ").all(|w| !w.is_empty() && w.trim() == w && w.to_lowercase() == w), "{id}: {words}");
        }
    }

    const NAMES: [&str; 8] = ["Osprey, turn", "Colosseum", "Courtyard", "Spices, bowl", "Wing", "The dune", "Harbour at night", "Stairs"];

    /// A film with this many clips, each called after its place, with two scenes, two markers and a note.
    fn film(clips: usize) -> Project {
        let mut p = Project::new("Borrowed light");
        let id = p.active_sequence;
        let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == id).unwrap());
        let mut t = Track::new(900_000, TrackKind::Video, "Pictures 1");
        let clip = |i: usize| Clip::new(1_000_000 + i as Id, format!("{} {i}", NAMES[i % NAMES.len()]), Content::Adjustment, i as i64 * 50, 50);
        t.clips = (0..clips).map(|i| Arc::new(clip(i))).collect();
        s.tracks = vec![Arc::new(t)];
        for c in [
            Command::AddScene { sequence: id, start: 0, duration: 100, name: "The harbour".into(), chapter: None },
            Command::AddScene { sequence: id, start: 100, duration: 100, name: "The dune".into(), chapter: None },
            Command::AddMarker { sequence: id, frame: 60, name: "Music begins".into(), note: String::new(), color: 0, duration: 0 },
            Command::AddMarker { sequence: id, frame: 90, name: String::new(), note: "Colour too cold".into(), color: 0, duration: 0 },
            Command::AddNote { sequence: id, frame: 30, text: "Start closer, on the walkers".into(), by: "user".into() },
        ] {
            vv_core::ops::apply(&mut p, &c).unwrap();
        }
        p
    }

    fn look(query: &str, p: &Project, moments: &[Moment], lately: &[&str]) -> Vec<Row> {
        let settings = [("Snapping", "editing"), ("Colours, dark or light", "general")];
        let pages = [("general", "General"), ("editing", "Editing")];
        let lately: Vec<String> = lately.iter().map(|s| s.to_string()).collect();
        let index = Index::of(p);
        find(query, "Claude", &Places { known: &known(), named: &offered(), lately: &lately, project: p, index: &index, moments, settings: &settings, pages: &pages })
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.name.as_ref()).collect()
    }

    fn said(kind: MomentKind, text: &str, why: &str, found: [usize; 2], place: Option<i64>, p: &Project) -> Moment {
        let place = place.map(|start| Place { sequence: p.active_sequence, start, end: start + 50, clip: Some(1_000_000) });
        Moment { kind, media: Some(1), from: 31., to: 33., score: 1., why: why.into(), text: text.into(), found: vec![found], still: 31., place }
    }

    #[test]
    fn the_groups_stand_in_their_order_and_the_request_is_last() {
        let p = film(16);
        let moments = [
            said(MomentKind::Said, "the colour of the harbour", "Says \"colour\"", [4, 10], Some(48), &p),
            said(MomentKind::Seen, "", "looks like strong colour", [0, 0], None, &p),
            said(MomentKind::Film, "Colour too cold", "", [0, 6], Some(90), &p),
        ];
        let rows = look("colo", &p, &moments, &[]);
        let groups: Vec<Group> = rows.iter().map(|r| r.group).collect();
        assert!(groups.is_sorted(), "{groups:?}");
        let mut kinds = groups.clone();
        kinds.dedup();
        assert_eq!(kinds, [Group::Commands, Group::Clips, Group::Said, Group::Seen, Group::Marks, Group::Settings, Group::Ask]);
        assert_eq!(rows.last().unwrap().name, "Ask Claude: colo");
        assert!(rows.len() <= ROWS);
        assert!(names(&rows).contains(&"\u{201c}the colour of the harbour\u{201d}"));
    }

    #[test]
    fn a_name_that_starts_with_the_words_comes_first() {
        let p = film(0);
        assert_eq!(names(&look("cut", &p, &[], &[]))[..3], ["Cut at the playhead", "Cut out to paste elsewhere", "Cut all tracks at the playhead"], "the shorter name first");
        // What was used last comes before its equals.
        assert_eq!(names(&look("playhead", &p, &[], &["clip.cut_all"]))[0], "Cut all tracks at the playhead");
        assert_eq!(names(&look("cut", &p, &[], &["clip.cut_all"]))[0], "Cut at the playhead", "but a word typed whole always gives the same");
        // The name before the heading: "Colour" is the tool, "Bypass the grade" only stands under Colour.
        assert_eq!(names(&look("colour", &p, &[], &[]))[..2], ["Colour", "Bypass the grade"]);
        // The words in any order, and one that is not possible now after those that are.
        assert_eq!(names(&look("playhead cut", &p, &[], &[]))[0], "Cut at the playhead");
        assert_eq!(names(&look("all", &p, &[], &[]))[..2], ["Cut all tracks at the playhead", "Close all gaps"]);
    }

    #[test]
    fn left_out_letters_find_a_command_but_never_in_a_sentence() {
        let p = film(0);
        assert_eq!(names(&look("ctph", &p, &[], &[]))[0], "Cut at the playhead");
        assert_eq!(names(&look("exprt", &p, &[], &[]))[0], "Export");
        assert_eq!(loose("osp", "Play or stop"), None, "letters that stand anywhere are no name");
        assert_eq!(names(&look("make the opening faster", &p, &[], &[])), ["Ask Claude: make the opening faster"], "only the request is left");
        assert_eq!(names(&look("match the colour", &p, &[], &[])), ["Ask Claude: match the colour"], "a word of the heading makes no command of a request");
        assert_eq!(names(&look("colour match", &p, &[], &[]))[0], "Match to the clip after");
    }

    #[test]
    fn clips_files_scenes_markers_and_notes_are_found_with_their_time() {
        let mut p = film(16);
        let rate = p.active().settings.rate;
        let row = |q: &str, p: &Project, g: Group| look(q, p, &[], &[]).into_iter().find(|r| r.group == g).unwrap_or_else(|| panic!("{q}"));
        let c = row("osprey", &p, Group::Clips);
        assert_eq!((c.name.as_ref(), c.act.clone()), ("Osprey, turn 0", Act::Go { sequence: p.active_sequence, frame: 0, pick: Pick::Clip(1_000_000) }));
        assert_eq!(row("dune", &p, Group::Scenes).name, "Scene 2, The dune");
        assert_eq!(row("scene 1", &p, Group::Scenes).name, "Scene 1, The harbour");
        assert_eq!(row("walkers", &p, Group::Marks).name, "Start closer, on the walkers");
        assert_eq!(row("too cold", &p, Group::Marks).name, "Colour too cold", "a marker without a name shows its note");
        assert_eq!(row("music", &p, Group::Marks).fact, length_name(rate.seconds(60)));
        assert_eq!(row("snap", &p, Group::Settings).act, Act::Page("editing"));
        // A clip in another sequence says where it is.
        let mut other = (*p.sequences[0]).clone();
        (other.id, other.name) = (77, "Trailer".into());
        other.tracks = other.tracks.iter().map(|t| Arc::new(Track { clips: t.clips.iter().take(1).map(|c| Arc::new(Clip { id: 5, name: "Lighthouse".into(), ..(**c).clone() })).collect(), ..(**t).clone() })).collect();
        p.sequences.push(Arc::new(other));
        assert_eq!(row("lighthouse", &p, Group::Clips).fact, "Trailer, 0:00");
        assert_eq!(row("trailer", &p, Group::Scenes).act, Act::Open(77), "and the sequence itself opens by its name");
    }

    #[test]
    fn a_moment_that_is_not_in_the_film_says_so() {
        let p = film(0);
        let rows = look("walk", &p, &[said(MomentKind::Said, "they walk home", "", [5, 9], None, &p)], &[]);
        let m = rows.iter().find(|r| r.group == Group::Said).unwrap();
        assert_eq!((m.fact.as_ref(), &m.act), ("not in the film, 0:31", &Act::Part { media: 1, from: 31., to: 33. }));
    }

    #[test]
    fn a_long_sentence_shows_the_words_that_were_found() {
        let text = "In the morning the boats come back one after the other and the osprey turns over the water";
        let at = text.find("osprey").unwrap();
        assert_eq!(around(text, Some(&[at, at + 6])), "\u{2026}after the other and the osprey turns over the water");
        assert_eq!(around("the osprey turns", Some(&[4, 10])), "the osprey turns");
        assert_eq!(around("", None), "");
    }

    #[test]
    fn every_group_gets_a_row_before_one_gets_a_fourth() {
        let row = |g: Group, i: usize| Row { group: g, name: i.to_string().into(), fact: "".into(), act: Act::Ask };
        let many = |g: Group, n: usize| (0..n).map(|i| row(g, i)).collect::<Vec<_>>();
        let count = |rows: &[Row], g: Group| rows.iter().filter(|r| r.group == g).count();
        let r = share(vec![many(Group::Commands, 9), many(Group::Clips, 9), many(Group::Scenes, 1)], 9);
        assert_eq!((r.len(), count(&r, Group::Commands), count(&r, Group::Clips), count(&r, Group::Scenes)), (9, 5, 3, 1));
        let r = share(vec![many(Group::Commands, 2), many(Group::Clips, 40)], 9);
        assert_eq!((count(&r, Group::Commands), count(&r, Group::Clips)), (2, 7));
        let all = [Group::Commands, Group::Things, Group::Clips, Group::Footage, Group::Said, Group::Seen, Group::Marks, Group::Scenes, Group::Settings];
        let r = share(all.into_iter().map(|g| many(g, 9)).collect(), 9);
        assert!(r.len() == 9 && all.iter().all(|g| count(&r, *g) > 0));
        assert!(share(vec![vec![], vec![]], 9).is_empty());
    }

    #[test]
    fn before_a_letter_is_typed_it_shows_what_was_used_last() {
        let lately: Vec<String> = ["file.export", "clip.close_gaps", "clip.cut_all"].map(String::from).into();
        assert_eq!(names(&before(vec![], &known(), &lately)), ["Export", "Cut all tracks at the playhead"], "what is not possible now is left out");
        assert_eq!(names(&before(vec![], &known(), &[])), ["Cut at the playhead", "Export"]);
        let begin = vec![Row { group: Group::Begin, name: "Open a finished film".into(), fact: "".into(), act: Act::Run("file.open") }];
        assert_eq!(names(&before(begin, &known(), &[])), ["Open a finished film"], "an empty film shows how to begin and nothing else");
        assert_eq!(remember(vec!["a".into(), "b".into()], "b"), ["b", "a"]);
        assert_eq!(remember((0..20).map(|i| i.to_string()).collect(), "x").len(), 8);
    }

    #[test]
    fn five_thousand_clips_are_searched_while_a_person_types() {
        let p = film(5000);
        let t = Instant::now();
        let index = Index::of(&p);
        let made = t.elapsed();
        let known = known();
        let places = Places { known: &known, named: &[], lately: &[], project: &p, index: &index, moments: &[], settings: &[], pages: &[] };
        let mut worst = std::time::Duration::ZERO;
        for q in ["o", "os", "osp", "osprey, turn 4992", "harbour night", "nothing like this at all"] {
            let t = Instant::now();
            assert!(!find(q, "Claude", &places).is_empty());
            worst = worst.max(t.elapsed());
        }
        eprintln!("5,000 clips: names read in {made:?}, the slowest letter {worst:?}");
        // The program is built with debug checks here. A frame has 16 ms.
        assert!(made.as_millis() < 120 && worst.as_millis() < 60, "names {made:?}, a letter {worst:?}");
    }
}
