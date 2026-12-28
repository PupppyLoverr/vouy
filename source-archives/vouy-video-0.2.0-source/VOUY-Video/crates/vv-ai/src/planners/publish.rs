//! What a film needs when it goes online: chapters, the words as text, frames for the cover, and the credits.
//! Names come from the film or are the first words said there. Titles and descriptions are left to who writes them.

use super::text::{capital, is_stop, norm, sentences, shorten, stem};
use crate::{Result, shots};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use vv_core::query::{merge_ranges, spoken_words};
use vv_core::*;
use vv_frame::Frame;
use vv_render::watch;

/// YouTube shows chapters from three on, and none shorter than this many seconds.
pub const SHORTEST: f64 = 10.0;
pub const FEWEST: usize = 3;
/// Covers that are looked for.
pub const COVERS: usize = 6;
/// The name of an opening that nothing names.
const START: &str = "Start";
/// Frames looked at for covers.
const LOOKS: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Markers,
    Chapters,
    Scenes,
    Talk,
    Nothing,
}

impl Source {
    pub fn word(self) -> &'static str {
        match self {
            Source::Markers => "markers",
            Source::Chapters => "chapters",
            Source::Scenes => "scenes",
            Source::Talk => "talk",
            Source::Nothing => "nothing",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub frame: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapters {
    pub from: Source,
    pub list: Vec<Mark>,
    /// What was repaired, and what does not hold.
    pub remarks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub frame: i64,
    /// Empty when only one person speaks, or nobody is named.
    pub speaker: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Credits {
    pub lines: Vec<String>,
    /// Files whose maker or licence nobody noted.
    pub open: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Cover {
    pub frame: i64,
    pub faces: usize,
    /// What speaks for it, such as "Sharp, well lit, one face".
    pub why: String,
}

/// `2:05`, or `1:02:03` in a film of an hour.
pub fn stamp(rate: Rate, frame: i64) -> String {
    let s = (rate.seconds(frame).max(0.0) + 1e-6).floor() as i64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn chapter_lines(rate: Rate, list: &[Mark]) -> String {
    list.iter().map(|m| format!("{} {}", stamp(rate, m.frame), m.name)).collect::<Vec<_>>().join("\n")
}

struct Said {
    start: i64,
    end: i64,
    text: String,
    speaker: String,
}

/// The words that are heard, or the captions when nobody wrote the words down.
fn said(p: &Project, s: &Sequence) -> Vec<Said> {
    let heard: Vec<Said> = spoken_words(p, s).into_iter().map(|w| Said { start: w.start, end: w.end, text: w.text, speaker: w.speaker }).collect();
    if !heard.is_empty() {
        return heard;
    }
    let Some(t) = s.tracks_of(TrackKind::Caption).find(|t| !t.hidden).or_else(|| s.tracks_of(TrackKind::Caption).next()) else { return vec![] };
    let lines = t.clips.iter().filter(|c| c.enabled).map(|c| Said { start: c.start, end: c.end(), text: c.params.get("text").map(|q| q.value.text()).unwrap_or_default(), speaker: String::new() });
    lines.filter(|w| !w.text.trim().is_empty()).collect()
}

fn lines_of(rate: Rate, said: &[Said]) -> Vec<std::ops::Range<usize>> {
    let spans: Vec<(f64, f64, &str, &str)> = said.iter().map(|w| (rate.seconds(w.start), rate.seconds(w.end), w.text.as_str(), w.speaker.as_str())).collect();
    sentences(&spans, 1.0)
}

fn joined(said: &[Said]) -> String {
    said.iter().flat_map(|w| w.text.split_whitespace()).collect::<Vec<_>>().join(" ")
}

/// The first words of a line as a name.
fn first_words(said: &[Said]) -> String {
    const LOOSE: &[&str] = &["um", "uh", "uhm", "erm", "so", "and", "but", "well", "okay", "ok", "now", "then", "yeah", "right"];
    let text = joined(said);
    let words: Vec<&str> = text.split(' ').collect();
    let at = words.iter().position(|w| !LOOSE.contains(&norm(w).as_str())).filter(|n| words.len() - n >= 2).unwrap_or(0);
    capital(shorten(&words[at..].join(" "), 48).trim_end_matches(['.', ',', ';', ':', '。', '，']))
}

/// The chapters of the film: from named markers, else from its chapters or scenes, else proposed from the talk.
pub fn chapters(p: &Project, sequence: Id) -> Result<Chapters> {
    let s = &*super::kit::sequence(p, sequence)?;
    let (rate, total) = (s.settings.rate, s.duration());
    let tidy = |frame: i64, name: &str| Some(Mark { frame, name: name.split_whitespace().collect::<Vec<_>>().join(" ") }).filter(|m| (0..total).contains(&m.frame) && !m.name.is_empty());
    // A marker named 'black' says that an empty picture is meant.
    let mut marks: Vec<Mark> = s.markers.iter().filter(|m| !matches!(m.name.trim().to_lowercase().as_str(), "black" | "blackout" | "blank")).filter_map(|m| tidy(m.frame, &m.name)).collect();
    marks.sort_by_key(|m| m.frame);
    let mut scenes: Vec<&Scene> = s.scenes.iter().collect();
    scenes.sort_by_key(|x| x.start);
    let mut seen = HashSet::new();
    let parts: Vec<Mark> = scenes
        .iter()
        .filter_map(|x| {
            let c = s.chapters.iter().find(|c| Some(c.id) == x.chapter)?;
            seen.insert(c.id).then(|| tidy(x.start, &c.name)).flatten()
        })
        .collect();
    let named: Vec<Mark> = scenes.iter().filter_map(|x| tidy(x.start, &x.name)).collect();
    let words = said(p, s);
    let (from, list) = if !marks.is_empty() {
        (Source::Markers, marks)
    } else if parts.len() >= FEWEST || !parts.is_empty() && named.len() < FEWEST {
        (Source::Chapters, parts)
    } else if !named.is_empty() {
        (Source::Scenes, named)
    } else {
        let list = proposed(rate, total, &words);
        (if list.is_empty() { Source::Nothing } else { Source::Talk }, list)
    };
    let mut remarks = vec![];
    if from == Source::Nothing {
        remarks.push(if total == 0 {
            "The film is empty, so it has no chapters.".to_string()
        } else if rate.seconds(total) < SHORTEST * FEWEST as f64 {
            "The film is shorter than 30 seconds, which is too short for chapters.".into()
        } else if words.is_empty() {
            "There is nothing to read chapters from: no named markers, no scenes, and no words that were written down.".into()
        } else {
            "Too little is said to propose chapters. Put named markers where they start.".into()
        });
        return Ok(Chapters { from, list, remarks });
    }
    let list = repaired(rate, total, list, &words, &mut remarks);
    if list.len() < FEWEST {
        remarks.push(format!("YouTube shows chapters from three on. Here {}.", if list.len() == 1 { "is only one".into() } else { format!("are only {}", list.len()) }));
    }
    Ok(Chapters { from, list, remarks })
}

/// The first at 0:00 and none shorter than ten seconds.
fn repaired(rate: Rate, total: i64, mut list: Vec<Mark>, words: &[Said], remarks: &mut Vec<String>) -> Vec<Mark> {
    let long = |a: i64, b: i64| rate.seconds(b - a) >= SHORTEST - 1e-6;
    let first = list[0].frame;
    if first > 0 && long(0, first) {
        let opening: Vec<_> = lines_of(rate, words).into_iter().filter(|l| words[l.start].start < first).take(1).collect();
        let name = opening.first().map_or_else(|| START.to_string(), |l| first_words(&words[l.clone()]));
        remarks.push(format!("Nothing names the film before {}. The first chapter has to be at 0:00, so '{name}' stands there. Give it a name of its own.", stamp(rate, first)));
        list.insert(0, Mark { frame: 0, name });
    } else if first > 0 {
        remarks.push(format!("'{}' starts at 0:00 and not at {}, as the first chapter has to.", list[0].name, stamp(rate, first)));
        list[0].frame = 0;
    }
    let mut gone = vec![];
    let mut i = 0;
    while i < list.len() && list.len() > 1 {
        let end = |i: usize| list.get(i + 1).map_or(total, |m| m.frame);
        if long(list[i].frame, end(i)) {
            i += 1;
        } else if i + 1 == list.len() || long(list[i + 1].frame, end(i + 1)) {
            gone.push(list.remove(i).name);
            list[0].frame = 0;
        } else {
            gone.push(list.remove(i + 1).name);
        }
    }
    if !gone.is_empty() {
        let names: Vec<String> = gone.iter().take(5).map(|n| format!("'{n}'")).collect();
        let more = if gone.len() > 5 { format!(" and {} more", gone.len() - 5) } else { String::new() };
        remarks.push(format!("A chapter has to be 10 seconds or longer. Joined with the one beside it: {}{more}.", names.join(", ")));
    }
    list
}

/// Places where the talk pauses, changes its subject or its speaker, well apart from each other.
fn proposed(rate: Rate, total: i64, words: &[Said]) -> Vec<Mark> {
    let seconds = rate.seconds(total);
    let lines = lines_of(rate, words);
    if seconds < SHORTEST * FEWEST as f64 || lines.len() < FEWEST {
        return vec![];
    }
    let want = ((seconds / 75.0).round() as usize).clamp(FEWEST, 12);
    let apart = (seconds / want as f64 / 2.5).max(SHORTEST);
    let keys: Vec<HashSet<String>> = lines.iter().map(|l| words[l.clone()].iter().flat_map(|w| w.text.split_whitespace()).map(norm).filter(|w| !w.is_empty() && !is_stop(w)).map(|w| stem(&w)).collect()).collect();
    let around = |r: std::ops::Range<usize>| keys[r].iter().flatten().collect::<HashSet<_>>();
    let mut places: Vec<(f64, usize)> = (1..lines.len())
        .map(|i| {
            let (last, next) = (&words[lines[i - 1].end - 1], &words[lines[i].start]);
            let pause = rate.seconds(next.start - last.end).clamp(0.0, 3.0) / 3.0;
            let (a, b) = (around(i.saturating_sub(4)..i), around(i..(i + 4).min(lines.len())));
            let least = a.len().min(b.len());
            let change = if least < 3 { 0.0 } else { 1.0 - a.intersection(&b).count() as f64 / least as f64 };
            (0.5 * pause + 0.35 * change + if last.speaker != next.speaker { 0.15 } else { 0.0 }, i)
        })
        .collect();
    places.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut list = vec![Mark { frame: 0, name: first_words(&words[lines[0].clone()]) }];
    for (_, i) in places {
        let at = words[lines[i].start].start;
        if list.len() < want && rate.seconds(total - at) >= apart && list.iter().all(|m| rate.seconds((m.frame - at).abs()) >= apart) {
            list.push(Mark { frame: at, name: first_words(&words[lines[i].clone()]) });
        }
    }
    list.sort_by_key(|m| m.frame);
    list
}

/// The commands that make the named markers say exactly these chapters. A marker that is no chapter stays where it is, and
/// its name goes into its note.
pub fn chapter_markers(s: &Sequence, list: &[Mark]) -> Vec<Command> {
    let mut out = vec![];
    let mut done = vec![false; list.len()];
    let named: Vec<&Marker> = s.markers.iter().filter(|m| !m.name.trim().is_empty()).collect();
    let mut rest = vec![];
    for m in named {
        match list.iter().position(|c| c.frame == m.frame && c.name == m.name).filter(|i| !done[*i]) {
            Some(i) => done[i] = true,
            None => rest.push(m),
        }
    }
    for m in rest {
        let note = if m.note.trim().is_empty() { m.name.clone() } else { format!("{}. {}", m.name, m.note) };
        out.push(Command::UpdateMarker { id: m.id, frame: None, name: Some(String::new()), note: Some(note), color: None, duration: None });
    }
    for (c, _) in list.iter().zip(done).filter(|(_, done)| !done) {
        out.push(Command::AddMarker { sequence: s.id, frame: c.frame, name: c.name.clone(), note: String::new(), color: 0, duration: 0 });
    }
    out
}

/// What is said, in paragraphs: a new one after a pause, for another speaker, and when one gets long.
pub fn transcript(p: &Project, sequence: Id) -> Result<Vec<Paragraph>> {
    let s = &*super::kit::sequence(p, sequence)?;
    let rate = s.settings.rate;
    let words = said(p, s);
    let several = words.iter().map(|w| w.speaker.as_str()).filter(|n| !n.is_empty()).collect::<HashSet<_>>().len() > 1;
    let mut out: Vec<Paragraph> = vec![];
    let mut last: Option<&Said> = None;
    for l in lines_of(rate, &words) {
        let (first, text) = (&words[l.start], joined(&words[l.clone()]));
        let goes_on = last.is_some_and(|w| w.speaker == first.speaker && rate.seconds(first.start - w.end) < 1.5) && out.last().is_some_and(|x| x.text.chars().count() + text.chars().count() < 520);
        match out.last_mut().filter(|_| goes_on) {
            Some(x) => x.text = format!("{} {text}", x.text),
            None => out.push(Paragraph { frame: first.start, speaker: if several { first.speaker.clone() } else { String::new() }, text }),
        }
        last = Some(&words[l.end - 1]);
    }
    Ok(out)
}

pub fn transcript_text(rate: Rate, list: &[Paragraph], times: bool) -> String {
    let line = |x: &Paragraph| {
        let who = if x.speaker.is_empty() { String::new() } else { format!("{}: ", x.speaker) };
        if times { format!("{} {who}{}", stamp(rate, x.frame), x.text) } else { format!("{who}{}", x.text) }
    };
    list.iter().map(line).collect::<Vec<_>>().join("\n\n")
}

/// Every file that a sequence shows or plays, also inside the sequences in it.
pub fn used_media(p: &Project, sequence: Id) -> BTreeSet<Id> {
    fn walk(p: &Project, sequence: Id, seen: &mut HashSet<Id>, out: &mut BTreeSet<Id>) {
        if !seen.insert(sequence) {
            return;
        }
        let Some(s) = p.sequence(sequence) else { return };
        for (_, c) in s.clips() {
            match &c.content {
                Content::Media { media } => {
                    out.insert(*media);
                }
                Content::Sequence { sequence } => walk(p, *sequence, seen, out),
                Content::Multicam { multicam, .. } => out.extend(p.multicam(*multicam).into_iter().flat_map(|m| m.angles.iter().map(|a| a.media))),
                _ => {}
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(p, sequence, &mut HashSet::new(), &mut out);
    out
}

/// The line that names who made a file. None for what the app made itself, and where no licence is noted.
pub fn credit_line(m: &MediaItem) -> Option<String> {
    let c = m.credit.as_ref().filter(|c| !c.license.trim().is_empty() && c.author != "V-O-U-Y VIDEO")?;
    let parts: Vec<&str> = [c.author.trim(), c.license.trim(), c.source.trim()].into_iter().filter(|t| !t.is_empty()).collect();
    Some(format!("{}: {}", m.name, parts.join(", ")))
}

pub fn credits(p: &Project, sequence: Id) -> Credits {
    let mut lines: BTreeMap<String, ()> = BTreeMap::new();
    let mut open = vec![];
    for m in used_media(p, sequence).iter().filter_map(|id| p.media(*id)) {
        if let Some(l) = credit_line(m) {
            lines.insert(l, ());
        } else if m.credit.as_ref().is_none_or(|c| c.license.trim().is_empty()) {
            open.push(m.name.clone());
        }
    }
    Credits { lines: lines.into_keys().collect(), open }
}

/// The film without its captions, which are no part of a cover.
pub fn without_captions(p: &Project, sequence: Id) -> Project {
    let mut p = p.clone();
    if let Some(s) = p.sequences.iter_mut().find(|s| s.id == sequence && s.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.hidden)) {
        for t in Arc::make_mut(s).tracks.iter_mut().filter(|t| t.kind == TrackKind::Caption) {
            Arc::make_mut(t).hidden = true;
        }
    }
    p
}

/// The scale at which frames are looked at for covers.
pub fn cover_scale(s: &SequenceSettings) -> f32 {
    (640.0 / s.width.max(s.height).max(1) as f32).min(1.0)
}

pub struct Glimpse {
    frame: i64,
    look: watch::Look,
    faces: usize,
    why: String,
    worth: f32,
}

/// Frames to look at, spread over the film, none in a transition or right at a cut.
fn places(p: &Project, s: &Sequence) -> Vec<i64> {
    let total = s.duration();
    let count = ((s.settings.rate.seconds(total) * 2.0).ceil() as usize).clamp(1, LOOKS) as i64;
    let mut shut: Vec<(i64, i64)> = watch::cuts(p, s).into_iter().map(|(c, _)| (c - 2, c + 2)).collect();
    shut.extend(s.visible_tracks().flat_map(|t| t.transitions.iter().filter_map(|x| t.transition_span(x))).map(|(a, b)| (a - 1, b + 1)));
    let shut = merge_ranges(shut, 0);
    let free = |f: i64| match shut.iter().find(|(a, b)| (*a..*b).contains(&f)) {
        None => f,
        Some((a, b)) if f - a < b - f && *a > 0 || *b >= total => a - 1,
        Some((_, b)) => *b,
    };
    let mut out: Vec<i64> = (0..count).map(|i| free((2 * i + 1) * total / (2 * count))).filter(|f| (0..total).contains(f)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// None for a frame that is black, blown out, blurred or nearly empty.
fn glimpse(frame: i64, f: Frame) -> Option<Glimpse> {
    let look = watch::Look::of(&f);
    let f = Arc::new(f);
    let sharp = shots::sharpness(&f).max(shots::edge(&f));
    let shot = shots::still(&f);
    if look.black() || look.top - look.low < 0.12 || !(0.05..0.95).contains(&shot.brightness) || sharp < 0.2 {
        return None;
    }
    let light = 1.0 - ((shot.brightness - 0.45).abs() / 0.45).min(1.0);
    // A face counts for its size, up to about a tenth of the picture.
    let face = shot.faces.iter().map(|b| b[2] * b[3]).fold(0.0, f32::max);
    let face = (face / 0.08).sqrt().min(1.0);
    let mut why = vec![];
    if sharp >= 0.5 {
        why.push("sharp".to_string());
    }
    if light >= 0.6 {
        why.push("well lit".into());
    }
    match shot.faces.len() {
        0 => {}
        1 => why.push("one face".into()),
        n => why.push(format!("{n} faces")),
    }
    Some(Glimpse { frame, look, faces: shot.faces.len(), why: capital(&why.join(", ")), worth: 0.4 * sharp + 0.25 * light + 0.1 * shot.colorfulness + 0.25 * face })
}

/// Up to `want` frames for a cover, the best one first, far apart and not alike. `render` draws a frame at [`cover_scale`], or
/// says None to stop. `spread` runs work for each number up to a count, on as many threads as it likes.
pub fn covers(p: &Project, sequence: Id, want: usize, render: &(dyn Fn(i64) -> Option<Frame> + Sync), spread: &dyn Fn(usize, &(dyn Fn(usize) -> Option<Glimpse> + Sync)) -> Vec<Glimpse>) -> Result<Vec<Cover>> {
    let s = &*super::kit::sequence(p, sequence)?;
    let total = s.duration();
    if total == 0 {
        return Ok(vec![]);
    }
    let at = places(p, s);
    let mut all = spread(at.len(), &|i| glimpse(at[i], render(at[i])?));
    all.sort_by(|a, b| b.worth.total_cmp(&a.worth).then(a.frame.cmp(&b.frame)));
    let apart = (total / (2 * want.max(1) as i64)).max(1);
    let mut out: Vec<Glimpse> = vec![];
    for g in all {
        if out.len() < want && out.iter().all(|o| (o.frame - g.frame).abs() >= apart && o.look.unlike(&g.look) > 0.015) {
            out.push(g);
        }
    }
    Ok(out.into_iter().map(|g| Cover { frame: g.frame, faces: g.faces, why: g.why }).collect())
}
