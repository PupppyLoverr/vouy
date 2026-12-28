//! Scenes and chapters: named ranges of a film, and runs of them.

use super::{invalid, near, seq};
use crate::edit::{Command, ScenePatch};
use crate::editor::{EditError, EditResult, Outcome};
use crate::model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A film is proposed with at most about this many scenes.
const MOST_PROPOSED: i64 = 120;

fn with_scene(p: &mut Project, id: Id) -> EditResult<&mut Sequence> {
    p.sequences.iter_mut().find(|s| s.scenes.iter().any(|x| x.id == id)).map(Arc::make_mut).ok_or(EditError::NotFound { what: "scene", id })
}

fn with_chapter(p: &mut Project, id: Id) -> EditResult<&mut Sequence> {
    p.sequences.iter_mut().find(|s| s.chapters.iter().any(|x| x.id == id)).map(Arc::make_mut).ok_or(EditError::NotFound { what: "chapter", id })
}

fn place(s: &Sequence, id: Id) -> usize {
    s.scenes.iter().position(|x| x.id == id).unwrap_or(0)
}

/// Puts scenes and chapters in order and refuses what breaks their rules.
fn settle(s: &mut Sequence) -> EditResult<()> {
    s.scenes.sort_by_key(|x| x.start);
    if let Some(x) = s.scenes.iter().find(|x| x.duration < 1 || x.start < 0 || x.end() > MAX_FRAMES) {
        return invalid(format!("Scene '{}' needs a start at or after 0 and a length of at least one frame.", x.name));
    }
    if let Some(w) = s.scenes.windows(2).find(|w| w[0].end() > w[1].start) {
        return invalid(format!("Scene '{}' (frames {} to {}) would overlap scene '{}' (frames {} to {}). Scenes never overlap.", w[0].name, w[0].start, w[0].end(), w[1].name, w[1].start, w[1].end()));
    }
    let mut runs: Vec<Id> = vec![];
    let mut last = None;
    for x in &s.scenes {
        if let Some(c) = x.chapter.filter(|_| x.chapter != last) {
            let Some(chapter) = s.chapters.iter().find(|o| o.id == c) else { return Err(EditError::NotFound { what: "chapter", id: c }) };
            if runs.contains(&c) {
                return invalid(format!("The scenes of chapter '{}' must be neighbours. Give a scene the chapter of a scene next to it, or start a new chapter there.", chapter.name));
            }
            runs.push(c);
        }
        last = x.chapter;
    }
    s.chapters.retain(|c| runs.contains(&c.id));
    s.chapters.sort_by_key(|c| runs.iter().position(|r| *r == c.id));
    Ok(())
}

/// The name of a scene that has none.
fn numbered(s: &mut Sequence) {
    for (i, x) in s.scenes.iter_mut().enumerate() {
        if x.name.trim().is_empty() {
            x.name = format!("Scene {}", i + 1);
        }
    }
}

/// "Harbour" gives "Harbour (2)", and that gives "Harbour (3)".
fn next_part(name: &str) -> String {
    let counted = name.strip_suffix(')').and_then(|n| n.rsplit_once(" (")).and_then(|(head, n)| Some((head, n.parse::<u32>().ok()?)));
    match counted {
        Some((head, n)) => format!("{head} ({})", n.saturating_add(1)),
        None => format!("{name} (2)"),
    }
}

pub(super) fn run(p: &mut Project, command: &Command, out: &mut Outcome) -> EditResult<()> {
    use Command::*;
    match command {
        AddScene { sequence, start, duration, name, chapter } => {
            let id = p.new_id();
            let s = seq(p, *sequence)?;
            s.scenes.push(Scene { id, name: name.trim().to_string(), start: near(*start), duration: near(*duration), chapter: *chapter, note: String::new() });
            s.scenes.sort_by_key(|x| x.start);
            let i = place(s, id);
            let around = (i.checked_sub(1).and_then(|j| s.scenes[j].chapter), s.scenes.get(i + 1).and_then(|x| x.chapter));
            if let (None, (Some(a), Some(b))) = (chapter, around)
                && a == b
            {
                s.scenes[i].chapter = Some(a);
            }
            settle(s)?;
            numbered(s);
            out.created.push(id);
        }
        UpdateScene { id, patch } => {
            let s = with_scene(p, *id)?;
            let i = place(s, *id);
            let ScenePatch { name, start, duration, chapter, note } = patch;
            let x = &mut s.scenes[i];
            if let Some(n) = name.as_ref().filter(|n| !n.trim().is_empty()) {
                x.name = n.trim().to_string();
            }
            x.start = near(start.unwrap_or(x.start));
            x.duration = near(duration.unwrap_or(x.duration));
            x.chapter = chapter.unwrap_or(x.chapter);
            if let Some(n) = note {
                x.note = n.clone();
            }
            settle(s)?;
        }
        RemoveScene { id } => {
            let s = with_scene(p, *id)?;
            s.scenes.retain(|x| x.id != *id);
            settle(s)?;
        }
        SplitScene { id, frame } => {
            let new = p.new_id();
            let s = with_scene(p, *id)?;
            let i = place(s, *id);
            let x = &mut s.scenes[i];
            if *frame <= x.start || *frame >= x.end() {
                return invalid(format!("Scene '{}' runs from frame {} to {}. Cut it at a frame after its first one and before its end.", x.name, x.start, x.end()));
            }
            let second = Scene { id: new, name: next_part(&x.name), start: *frame, duration: x.end() - frame, chapter: x.chapter, note: String::new() };
            x.duration = frame - x.start;
            s.scenes.insert(i + 1, second);
            settle(s)?;
            out.created.push(new);
        }
        JoinScenes { first } => {
            let s = with_scene(p, *first)?;
            let i = place(s, *first);
            if i + 1 >= s.scenes.len() {
                return invalid(format!("Scene '{}' is the last one, so there is nothing to join it with.", s.scenes[i].name));
            }
            let next = s.scenes.remove(i + 1);
            let x = &mut s.scenes[i];
            x.duration = next.end() - x.start;
            if !next.note.trim().is_empty() {
                x.note = if x.note.trim().is_empty() { next.note } else { format!("{}\n{}", x.note, next.note) };
            }
            settle(s)?;
        }
        AddChapter { sequence, name, first_scene } => {
            let id = p.new_id();
            let s = seq(p, *sequence)?;
            let Some(i) = s.scenes.iter().position(|x| x.id == *first_scene) else { return Err(EditError::NotFound { what: "scene in this sequence", id: *first_scene }) };
            let was = s.scenes[i].chapter;
            let name = if name.trim().is_empty() { format!("Chapter {}", s.chapters.len() + 1) } else { name.trim().to_string() };
            s.chapters.push(Chapter { id, name });
            for x in s.scenes[i..].iter_mut().take_while(|x| x.chapter == was) {
                x.chapter = Some(id);
            }
            settle(s)?;
            out.created.push(id);
        }
        UpdateChapter { id, name } => {
            if name.trim().is_empty() {
                return invalid("A chapter needs a name.");
            }
            let s = with_chapter(p, *id)?;
            s.chapters.iter_mut().filter(|c| c.id == *id).for_each(|c| c.name = name.trim().to_string());
        }
        RemoveChapter { id } => {
            let s = with_chapter(p, *id)?;
            let before = s.scenes.iter().position(|x| x.chapter == Some(*id)).and_then(|i| i.checked_sub(1)).and_then(|i| s.scenes[i].chapter);
            s.scenes.iter_mut().filter(|x| x.chapter == Some(*id)).for_each(|x| x.chapter = before);
            s.chapters.retain(|c| c.id != *id);
            settle(s)?;
        }
        SetScenes { sequence, chapters, scenes } => {
            let old = seq(p, *sequence)?.clone();
            let mut chapter_ids: BTreeMap<Id, Id> = BTreeMap::new();
            let mut new_chapters = vec![];
            for c in chapters {
                let id = if old.chapters.iter().any(|o| o.id == c.id) { c.id } else { p.new_id() };
                if chapter_ids.insert(c.id, id).is_some() {
                    return invalid(format!("Two chapters have the id {}. Give each its own number.", c.id));
                }
                if id != c.id {
                    out.created.push(id);
                }
                new_chapters.push(Chapter { id, name: if c.name.trim().is_empty() { format!("Chapter {}", new_chapters.len() + 1) } else { c.name.trim().to_string() } });
            }
            let mut taken = BTreeSet::new();
            let mut new_scenes = vec![];
            for x in scenes {
                let keep = old.scenes.iter().any(|o| o.id == x.id) && taken.insert(x.id);
                let id = if keep { x.id } else { p.new_id() };
                if !keep {
                    out.created.push(id);
                }
                let chapter = match x.chapter {
                    Some(c) => Some(*chapter_ids.get(&c).ok_or(EditError::NotFound { what: "chapter in this list", id: c })?),
                    None => None,
                };
                new_scenes.push(Scene { id, name: x.name.trim().to_string(), start: near(x.start), duration: near(x.duration), chapter, note: x.note.clone() });
            }
            let s = seq(p, *sequence)?;
            (s.chapters, s.scenes) = (new_chapters, new_scenes);
            settle(s)?;
            numbered(s);
        }
        _ => unreachable!("not a scene command"),
    }
    Ok(())
}

/// Moves and resizes scenes when time is put in or taken out at `at`, the way markers move. New time inside a scene or at its
/// end makes it longer. A scene that loses all its frames is gone.
pub(super) fn shift(s: &mut Sequence, at: i64, delta: i64) {
    if s.scenes.is_empty() || delta == 0 {
        return;
    }
    let from = at.saturating_add(delta.min(0)).max(0);
    let map = |x: i64| if x >= at { x.saturating_add(delta).clamp(from, MAX_FRAMES) } else { x.min(from) };
    s.scenes.retain_mut(|x| {
        let (a, b) = (map(x.start), map(x.end()));
        (x.start, x.duration) = (a, b - a);
        x.duration >= 1
    });
    s.chapters.retain(|c| s.scenes.iter().any(|x| x.chapter == Some(c.id)));
}

/// Keeps every border at the same time in seconds after a change of the frame rate.
pub(super) fn retime(s: &mut Sequence, f: impl Fn(i64) -> i64) {
    let mut last = 0;
    s.scenes.retain_mut(|x| {
        let a = f(x.start).clamp(last, MAX_FRAMES);
        let b = f(x.end()).clamp(a, MAX_FRAMES).max((a + 1).min(MAX_FRAMES));
        (x.start, x.duration) = (a, b - a);
        last = b;
        x.duration >= 1
    });
    s.chapters.retain(|c| s.scenes.iter().any(|x| x.chapter == Some(c.id)));
}

/// Gives the scenes and chapters of a copied sequence ids of their own.
pub(super) fn fresh_ids(p: &mut Project, s: &mut Sequence) {
    let ids: BTreeMap<Id, Id> = s.chapters.iter().map(|c| (c.id, p.new_id())).collect();
    s.chapters.iter_mut().for_each(|c| c.id = ids[&c.id]);
    for x in &mut s.scenes {
        x.id = p.new_id();
        x.chapter = x.chapter.and_then(|c| ids.get(&c).copied());
    }
}

/// Puts right what a damaged file can hold: scenes out of order or on top of each other, and chapters that are gone.
pub(super) fn mend(s: &mut Sequence) {
    if s.scenes.is_empty() && s.chapters.is_empty() {
        return;
    }
    s.scenes.sort_by_key(|x| x.start);
    let mut last = 0;
    s.scenes.retain_mut(|x| {
        let end = x.end().min(MAX_FRAMES);
        x.start = x.start.max(last);
        x.duration = end - x.start;
        if x.duration >= 1 {
            last = end;
        }
        x.duration >= 1
    });
    let mut runs: Vec<Id> = vec![];
    let mut before = None;
    for x in &mut s.scenes {
        let known = x.chapter.filter(|c| s.chapters.iter().any(|o| o.id == *c));
        x.chapter = known.filter(|c| before == Some(*c) || !runs.contains(c));
        if let Some(c) = x.chapter.filter(|c| before != Some(*c)) {
            runs.push(c);
        }
        before = x.chapter;
    }
    s.chapters.retain(|c| runs.contains(&c.id));
    s.chapters.sort_by_key(|c| runs.iter().position(|r| *r == c.id));
}

/// Ids used by scenes and chapters.
pub(super) fn ids(s: &Sequence) -> impl Iterator<Item = Id> + '_ {
    s.scenes.iter().map(|x| x.id).chain(s.chapters.iter().map(|c| c.id))
}

/// What a shot is cut from. Shots that follow each other from one source are one scene.
fn source(c: &Clip) -> (u8, Id) {
    match c.content {
        Content::Media { media } => (0, media),
        Content::Sequence { sequence } => (1, sequence),
        Content::Multicam { multicam, .. } => (2, multicam),
        _ => (3, c.pattern()),
    }
}

fn plain_name(name: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && (1..=4).contains(&ending.len()) && ending.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => name,
    };
    short_name(stem)
}

/// Scenes for a film that has none, read from its cut: every marker that has a length is a scene with the name of the marker,
/// and between them a scene begins where the lowest picture track goes on to another source. Scenes cover the whole film.
/// Returns one command, or nothing when the film has scenes already or has nothing to read them from.
pub fn propose_scenes(project: &Project, sequence: Id) -> Vec<Command> {
    let Some(s) = project.sequence(sequence) else { return vec![] };
    let total = s.duration();
    if !s.scenes.is_empty() || total < 1 {
        return vec![];
    }
    let scene = |name: String, start: i64, end: i64| Scene { id: 0, name, start, duration: end - start, chapter: None, note: String::new() };
    let mut marked: Vec<Scene> = vec![];
    for m in s.markers.iter().filter(|m| m.duration > 0) {
        let start = m.frame.max(marked.last().map_or(0, |x| x.end()));
        let end = (m.frame + m.duration).min(total);
        if end > start {
            marked.push(scene(m.name.trim().to_string(), start, end));
        }
    }
    let shots = s.tracks_of(TrackKind::Video).find(|t| !t.clips.is_empty() && t.group() == TrackRole::Picture).or_else(|| s.tracks_of(TrackKind::Video).find(|t| !t.clips.is_empty()));
    if shots.is_none() && marked.is_empty() {
        return vec![];
    }
    let least = s.settings.rate.frames(5.0).max((total + MOST_PROPOSED - 1) / MOST_PROPOSED).max(1);
    let mut found: Vec<Scene> = vec![];
    let mut at = 0;
    let ends = marked.iter().map(|m| (m.start, m.end())).chain([(total, total)]).collect::<Vec<_>>();
    for (stop, next) in ends {
        // The stretch from `at` to `stop` has no marker: its scenes come from the shots.
        if stop > at {
            let mut runs: Vec<((u8, Id), Scene)> = vec![];
            for c in shots.iter().flat_map(|t| &t.clips).filter(|c| c.start < stop && c.end() > at) {
                let (from, to) = (c.start.max(at), c.end().min(stop));
                match runs.last_mut() {
                    Some((s, x)) if *s == source(c) => x.duration = to - x.start,
                    _ => runs.push((source(c), scene(plain_name(&c.name), from, to))),
                }
            }
            // A run that is too short to be a scene goes to its neighbour.
            let mut own: Vec<((u8, Id), Scene)> = vec![];
            for (src, x) in runs {
                match own.last_mut() {
                    Some((s, last)) if *s == src || x.duration < least || last.duration < least => {
                        if *s != src && last.duration < x.duration {
                            (*s, last.name) = (src, x.name.clone());
                        }
                        last.duration = x.end() - last.start;
                    }
                    _ => own.push((src, x)),
                }
            }
            let mut own: Vec<Scene> = own.into_iter().map(|x| x.1).collect();
            if own.is_empty() {
                own.push(scene(String::new(), at, stop));
            }
            own[0].start = at;
            let starts: Vec<i64> = own.iter().skip(1).map(|x| x.start).chain([stop]).collect();
            for (x, end) in own.iter_mut().zip(starts) {
                x.duration = end - x.start;
            }
            found.extend(own);
        }
        at = next;
    }
    found.extend(marked);
    found.sort_by_key(|x| x.start);
    vec![Command::SetScenes { sequence, chapters: vec![], scenes: found }]
}
