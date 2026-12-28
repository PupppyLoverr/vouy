//! Narration from a script, and the best things people say in the footage.

use super::super::kit::plural;
use super::super::listen::has_words;
use super::super::moments::{choose, heard, passages, same_line};
use super::super::text::ends_sentence;
use super::pace::Act;
use super::style::{Part, Style};
use crate::{AiError, AssetRequest, Toolbox};
use std::collections::HashSet;
use vv_core::*;

/// A paragraph of the script on the timeline.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub text: String,
    /// A heading above the paragraph, shown as a chapter.
    pub chapter: Option<String>,
    pub item: Option<MediaItem>,
    pub from: i64,
    pub frames: i64,
    pub rate: f64,
}

/// Something a person says in the footage.
#[derive(Clone, Debug)]
pub(crate) struct Bite {
    pub media: Id,
    pub src: f64,
    pub seconds: f64,
    pub text: String,
    pub speaker: String,
    pub from: i64,
    pub frames: i64,
}

/// Paragraphs of a script with their headings.
pub(crate) fn paragraphs(script: &str) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = vec![];
    let mut head = None;
    for block in script.replace("\r\n", "\n").split("\n\n") {
        let mut text = vec![];
        for l in block.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let low = l.to_lowercase();
            let named = ["chapter ", "part ", "scene "].iter().any(|p| low.starts_with(p)) && l.split_whitespace().count() <= 9 && !ends_sentence(l);
            if l.starts_with('#') || named {
                let h = l.trim_start_matches('#').trim();
                // "Chapter 2: The river" is shown as "The river".
                let h = h.split_once(':').filter(|_| named).map_or(h, |(_, r)| r.trim());
                head = (!h.is_empty()).then(|| h.to_string());
            } else {
                text.push(l);
            }
        }
        if !text.is_empty() {
            out.push((head.take(), text.join(" ")));
        }
    }
    // One long block is easier to pace in groups of sentences.
    if out.len() == 1 && out[0].1.split_whitespace().count() > 45 {
        let (h, t) = out.remove(0);
        let (mut cur, mut head) = (String::new(), h);
        for w in t.split_whitespace() {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
            if ends_sentence(w) && cur.split_whitespace().count() >= 22 {
                out.push((head.take(), std::mem::take(&mut cur)));
            }
        }
        if !cur.is_empty() {
            out.push((head, cur));
        }
    }
    out
}

/// Seconds it takes to say or read some text.
pub(crate) fn reading(text: &str) -> f64 {
    let words = text.split_whitespace().count().max(text.chars().count() / 9);
    words as f64 / 2.5 + 0.5
}

/// Speaks every line, one sound for each, and drops nothing. Without a voice none has a sound, and the text says why.
pub(crate) fn speak(lines: &[String], voice: &str, shown: &str, tools: &dyn Toolbox) -> (Vec<Option<MediaItem>>, Option<String>) {
    let mut out = vec![];
    for text in lines {
        if text.trim().is_empty() {
            out.push(None);
            continue;
        }
        match tools.asset(&AssetRequest::Speech { text: text.clone(), voice: voice.into(), speed: None }) {
            Ok(m) if m.info.has_audio && m.info.duration > 0.0 => out.push(Some(m)),
            other => {
                let note = match other {
                    Err(AiError::ModelMissing { name, megabytes, .. }) => format!("No voice is installed, so the script is shown {shown}. Download '{name}' ({megabytes:.0} MB) to have it spoken."),
                    Err(e) => format!("The script could not be spoken, so it is shown {shown}. {e}"),
                    _ => format!("The voice made no sound, so the script is shown {shown}."),
                };
                return (vec![None; lines.len()], Some(note));
            }
        }
    }
    (out, None)
}

/// Speaks a script when a voice is there and spreads it over the film. Also returns what went wrong.
pub(crate) fn narrate(script: &str, acts: &[Act], total: i64, rate: Rate, tools: &dyn Toolbox) -> (Vec<Line>, Vec<String>) {
    let parts = paragraphs(script);
    if parts.is_empty() {
        return (vec![], vec![]);
    }
    let texts: Vec<String> = parts.iter().map(|p| p.1.clone()).collect();
    let (items, note) = speak(&texts, "", "as subtitles", tools);
    let lines = parts.into_iter().zip(items).map(|((chapter, text), item)| Line { text, chapter, item, from: 0, frames: 0, rate: 1.0 }).collect();
    let (lines, more) = fit(lines, start(acts, rate), total, rate);
    (lines, note.into_iter().chain(more).collect())
}

/// Spreads lines over a film of a fixed length. The last ones are left out when there is no room, and that is said.
pub(crate) fn fit(mut lines: Vec<Line>, from: i64, total: i64, rate: Rate) -> (Vec<Line>, Vec<String>) {
    let mut notes = vec![];
    if lines.is_empty() {
        return (lines, notes);
    }
    let spoken = lines.iter().any(|l| l.item.is_some());
    let end = total - rate.frames((rate.seconds(total) * 0.05).clamp(0.4, 3.0));
    let room = rate.seconds(end - from).max(0.0);
    let len = |l: &Line| l.item.as_ref().map_or_else(|| reading(&l.text), |m| m.info.duration);
    let air = if spoken { 0.35 } else { 0.1 };
    let need = |v: &[Line]| v.iter().map(len).sum::<f64>() + air * v.len() as f64;
    // Up to a tenth faster still sounds natural.
    let most = if spoken { 1.1 } else { 1.25 };
    let before = lines.len();
    while lines.len() > 1 && need(&lines) / most > room {
        lines.pop();
    }
    if lines.len() < before {
        notes.push(format!("The script is longer than the film. The last {} left out.", plural(before - lines.len(), "paragraph was", "paragraphs were")));
    }
    let speed = (need(&lines) / room.max(0.1)).clamp(1.0, most);
    if need(&lines) / most > room {
        notes.push("The first paragraph is longer than the film, so it is cut off at the end.".into());
    }
    let said: f64 = lines.iter().map(|l| len(l) / speed).sum();
    // Pauses share what is left, but the voice never goes away for too long.
    let gap = ((room - said) / lines.len() as f64).clamp(0.0, 7.0);
    let mut at = rate.seconds(from) + gap * 0.25;
    for l in &mut lines {
        let n = (len(l) / speed).min(rate.seconds(end) - at).max(0.0);
        l.from = rate.frames(at);
        l.frames = (n * rate.fps() + 1e-6).floor() as i64;
        l.rate = if l.item.is_some() { speed } else { 1.0 };
        at += n + gap;
    }
    lines.retain(|l| l.frames >= 2);
    (lines, notes)
}

/// Where somebody may start to talk: after the title, or a moment after the first picture.
fn start(acts: &[Act], rate: Rate) -> i64 {
    acts.iter().find(|a| a.part == Part::Title).map_or(rate.frames(0.6), |a| a.to + rate.frames(0.3))
}

/// Chooses what people say, in the order it was recorded, and spreads it over the film.
pub(crate) fn bites(p: &Project, media: &[Id], style: &Style, acts: &[Act], total: i64, rate: Rate, tools: &dyn Toolbox) -> Vec<Bite> {
    let film = rate.seconds(total);
    if style.talk <= 0.0 || film < 8.0 {
        return vec![];
    }
    let from = start(acts, rate);
    let end = acts.iter().find(|a| a.part == Part::Close && acts.len() > 1).map_or(total, |a| a.from + a.to.saturating_sub(a.from) / 3).min(total - rate.frames(1.0));
    let room = rate.seconds(end - from);
    let max = style.bite[1].min(room * 0.8);
    if max < style.bite[0] {
        return vec![];
    }
    let mut all: Vec<(Id, super::super::moments::Passage)> = vec![];
    for id in media {
        let Some(m) = p.media(*id).filter(|m| has_words(m) && m.info.has_audio) else { continue };
        let found = passages(&heard(m, tools), style.bite[0], max);
        all.extend(choose(found, 40).into_iter().filter(|b| b.text.split_whitespace().count() >= 4).map(|b| (*id, b)));
    }
    all.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then(a.0.cmp(&b.0)).then(a.1.start.total_cmp(&b.1.start)));
    let want = (film * style.talk).min(room);
    let least_gap = style.gap;
    let mut out: Vec<(Id, super::super::moments::Passage)> = vec![];
    let mut sum = 0.0;
    let mut speakers: HashSet<(Id, String)> = HashSet::new();
    // Everybody gets a turn before anybody gets a second one.
    for fresh in [true, false] {
        for (id, b) in &all {
            let len = b.end - b.start;
            if out.iter().any(|o| o.0 == *id && o.1.start < b.end && o.1.end > b.start || same_line(&o.1, b)) || fresh && speakers.contains(&(*id, b.speaker.clone())) {
                continue;
            }
            if sum + len <= want * 1.1 && sum + len + least_gap * (out.len() + 1) as f64 <= room {
                sum += len;
                speakers.insert((*id, b.speaker.clone()));
                out.push((*id, b.clone()));
            }
        }
    }
    let place = |id: Id| media.iter().position(|m| *m == id).unwrap_or(0);
    out.sort_by(|a, b| place(a.0).cmp(&place(b.0)).then(a.1.start.total_cmp(&b.1.start)));
    let gap = ((room - sum) / out.len().max(1) as f64).max(least_gap);
    let mut at = rate.seconds(from) + gap * 0.4;
    let mut v = vec![];
    for (id, b) in out {
        let total_src = p.media(id).map_or(0.0, |m| m.info.duration);
        // A breath before and after, so no word is clipped.
        let src = (b.start - 0.1).max(0.0);
        let seconds = (b.end + 0.2).min(total_src) - src;
        let frames = (seconds * rate.fps() + 1e-6).floor() as i64;
        let start = rate.frames(at);
        if start + frames > end + rate.frames(1.0) || frames < 2 {
            break;
        }
        v.push(Bite { media: id, src, seconds, text: b.text, speaker: b.speaker, from: start, frames });
        at = rate.seconds(start + frames) + gap;
    }
    v
}
