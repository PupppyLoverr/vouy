//! What is done to the film and its captions from their words. Each act is one step of undo.

use std::ops::Range;
use std::sync::Arc;

use gpui::App;
use vv_core::edit::{CaptionLine, MediaPatch, NewClip, TrackPatch};
use vv_core::model::{Clip, Content, Sequence, Track, TrackKind, TrackRole, Transcript, Word, clip_role};
use vv_core::query::SpokenWord;
use vv_core::{Command, Id, Param, Project, captions};
use vv_engine::ai::planners::{self, CleanSpeech};
use vv_engine::ai::Plan;

use super::sheet;
use super::text::{by_media, caption_text, cut_frame, dress, join, replace_words};
use crate::commands::advise;
use crate::state::app;
use crate::ui::{Tone, toast, toast_with};

/// The caption tracks of a film, in the order of the timeline.
pub fn tracks(s: &Sequence) -> impl Iterator<Item = &Arc<Track>> {
    s.tracks.iter().filter(|t| t.kind == TrackKind::Caption)
}

/// The captions that are seen: the first shown track, or the first of all.
pub fn shown(s: &Sequence) -> Option<&Arc<Track>> {
    tracks(s).find(|t| !t.hidden).or_else(|| tracks(s).next())
}

/// Some words that go out of the film.
#[derive(Clone, Debug)]
pub struct Cut {
    pub from: i64,
    pub to: i64,
    /// Their places among the heard words, when all of them were heard.
    pub heard: Option<Vec<usize>>,
    /// Moves what follows up to it.
    pub close: bool,
    /// The captions the words were chosen in.
    pub track: Option<Id>,
    /// Their places among the words of those captions.
    pub said: Option<Range<usize>>,
}

/// The commands that cut some words, and what could not be done.
pub fn cut(p: &Project, sequence: Id, c: &Cut) -> Result<(Vec<Command>, Option<String>), String> {
    let s = p.sequence(sequence).ok_or("There is no open film")?;
    let mut say = None;
    let mut out = match &c.heard {
        Some(words) if c.close => {
            let plan = planners::delete_words(p, sequence, words).map_err(|e| e.to_string())?;
            say = plan.warnings.first().cloned();
            if plan.steps.is_empty() {
                return Err(say.unwrap_or(plan.summary));
            }
            plan.commands()
        }
        _ if c.close => vec![Command::Extract { sequence, from: c.from, to: c.to }],
        _ => {
            let tracks = lifted(s, c);
            if tracks.is_empty() {
                return Err("There is no voice at this place".into());
            }
            vec![Command::Lift { sequence, from: c.from, to: c.to, tracks }]
        }
    };
    out.extend(mended(p, sequence, &out, c.track.zip(c.said.clone()))?);
    Ok((out, say))
}

/// The tracks a cut that leaves a gap takes from: the captions, the voices, and the picture that is linked to a voice.
fn lifted(s: &Sequence, c: &Cut) -> Vec<Id> {
    let there = |x: &&Arc<Clip>| x.start < c.to && x.end() > c.from;
    let voices: Vec<&Arc<Clip>> = s.tracks.iter().filter(|t| !t.locked).flat_map(|t| t.clips.iter().filter(there).filter(|x| clip_role(t, x) == TrackRole::Voice)).collect();
    let own = |t: &Track| {
        Some(t.id) == c.track
            || t.clips.iter().filter(there).any(|x| voices.iter().any(|v| v.id == x.id || (v.link.is_some() && v.link == x.link)))
    };
    s.tracks.iter().filter(|t| !t.locked && own(t)).map(|t| t.id).collect()
}

/// Captions lose exactly the words that were cut. A caption that lost some from its middle is still one caption when
/// the gap was closed, and two when it was left. The ranges are frames of `p`, so the last cut has to come first.
///
/// `chosen` are the words of one caption track that were cut. In the other captions the time says which words go: that at
/// which a word is heard, because the words of a caption are often only spread over its length.
fn mended(p: &Project, sequence: Id, list: &[Command], chosen: Option<(Id, Range<usize>)>) -> Result<Vec<Command>, String> {
    let mut after = p.clone();
    // From, to, the tracks it is on, and how far what comes after it went to the front.
    let mut ranges: Vec<(i64, i64, Option<&[Id]>, i64)> = vec![];
    for x in list {
        let done = vv_core::ops::apply(&mut after, x).map_err(|e| e.to_string())?;
        match x {
            Command::Extract { from, to, .. } => {
                // Where something is in the way, the gap closes only in part or not at all.
                let less = done.blocked.iter().filter(|b| !b.went_on).map(|b| b.moved.abs()).min();
                ranges.push((*from, *to, None, less.unwrap_or(to - from)));
            }
            Command::Lift { from, to, tracks, .. } => ranges.push((*from, *to, Some(tracks), 0)),
            _ => {}
        }
    }
    let (Some(s), Some(q)) = (p.sequence(sequence), after.sequence(sequence)) else { return Ok(vec![]) };
    let rate = s.settings.rate;
    let heard = vv_core::query::spoken_words(p, s);
    let mut out = vec![];
    for (t, new) in tracks(s).filter_map(|t| Some((t, tracks(q).find(|x| x.id == t.id)?))) {
        if t.locked {
            continue;
        }
        let mine: Vec<_> = ranges.iter().filter(|r| r.2.is_none_or(|ids| ids.contains(&t.id))).collect();
        // How far a frame of the film moves to the front.
        let moved = |f: i64| f - mine.iter().map(|r| (f.min(r.1) - r.0).clamp(0, r.3)).sum::<i64>();
        let text = sheet::of_captions(s, t, &heard);
        let chosen = chosen.as_ref().filter(|c| c.0 == t.id).map(|c| &c.1);
        for old in &t.clips {
            let Some(line) = text.lines.iter().find(|l| l.clip == Some(old.id)) else { continue };
            let hit = chosen.is_some_and(|c| c.start < line.words.end && c.end > line.words.start);
            if !hit && !mine.iter().any(|r| r.0 < old.end() && r.1 > old.start) {
                continue;
            }
            let words: Vec<Word> = sheet::words_of(old, rate.seconds(old.duration)).into_iter().filter(|w| !w.text.trim().is_empty()).collect();
            let (from, to) = (moved(old.start), moved(old.end()));
            let left: Vec<&Arc<Clip>> = new.clips.iter().filter(|c| c.start >= from && c.end() <= to).collect();
            if left.is_empty() || !hit && left.iter().any(|c| c.id == old.id && c.duration == old.duration) {
                continue;
            }
            out.push(Command::RemoveClips { ids: left.iter().map(|c| c.id).collect(), ripple: false, linked: false });
            let one = [(from, to)];
            let parts: Vec<(i64, i64)> = left.iter().map(|c| (c.start, c.end())).collect();
            let closed = left.windows(2).all(|w| w[1].start - w[0].end() <= 2);
            let parts = if closed { &one[..] } else { &parts[..] };
            // Each word that stays, with its own middle and the part it belongs to.
            let stay: Vec<(&Word, i64, usize)> = words
                .iter()
                .zip(line.words.clone())
                .filter_map(|(w, i)| {
                    let own = old.start + (rate.frames(w.start) + rate.frames(w.end)) / 2;
                    let mut at = text.words[i].heard.map_or(own, |h| (heard[h].start + heard[h].end) / 2);
                    match chosen {
                        Some(c) if c.contains(&i) => return None,
                        Some(c) if i < c.start => at = at.min(mine.iter().map(|r| r.0 - 1).min().unwrap_or(at)),
                        Some(_) => {}
                        None if mine.iter().any(|r| at >= r.0 && at < r.1) => return None,
                        None => {}
                    }
                    Some((w, own, parts.iter().position(|p| moved(at) < p.1).unwrap_or(parts.len() - 1)))
                })
                .collect();
            for (n, (a, b)) in parts.iter().enumerate() {
                let long = rate.seconds(*b - *a);
                let stay: Vec<Word> = stay
                    .iter()
                    .filter(|w| w.2 == n)
                    .map(|(w, own, _)| {
                        let back = rate.seconds(*a - old.start) + rate.seconds(own - moved(*own));
                        let start = (w.start - back).clamp(0., (long - 0.02).max(0.));
                        Word { start, end: (w.end - back).clamp(start + 0.02, long.max(start + 0.02)), ..(*w).clone() }
                    })
                    .collect();
                if stay.is_empty() || b <= a {
                    continue;
                }
                let text = stay.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
                let mut new = NewClip::new(Content::Caption { words: stay }, *a);
                new.duration = Some(b - a);
                new.params = old.params.clone();
                new.params.insert("text".into(), Param::from(text));
                out.push(Command::AddClip { track: t.id, clip: Box::new(new), placement: Default::default() });
            }
        }
    }
    Ok(out)
}

/// The steps of a plan that are kept, and the captions without the words that were cut.
pub fn tidied(p: &Project, sequence: Id, plan: &Plan, keep: &[usize]) -> Result<Vec<Command>, String> {
    let kept = plan.steps.iter().enumerate().filter(|(i, s)| s.required || keep.contains(i));
    let mut out: Vec<Command> = kept.flat_map(|(_, s)| s.commands.clone()).collect();
    out.extend(mended(p, sequence, &out, None)?);
    Ok(out)
}

fn replaced(track: Id, ids: Vec<Id>, new: NewClip) -> Vec<Command> {
    vec![Command::RemoveClips { ids, ripple: false, linked: false }, Command::AddClip { track, clip: Box::new(new), placement: Default::default() }]
}

/// Cuts words from the film and says so, with a way back.
pub fn cut_words(c: Cut, n: usize, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let sequence = s.sequence().id;
        s.run(
            move |session| {
                let p = session.project();
                let (commands, say) = cut(&p, sequence, &c)?;
                let long = |p: &Project| p.sequence(sequence).map_or(0., |q| q.settings.rate.seconds(q.duration()));
                let was = long(&p);
                session.apply_all("user", if n == 1 { "Cut a word" } else { "Cut words" }, commands).map_err(|e| e.to_string())?;
                Ok::<_, String>((say, was - long(&session.project())))
            },
            move |_, r, cx| match r {
                Ok((Some(say), _)) => toast(Tone::Warn, say, cx),
                Ok((None, less)) => {
                    let what = if n == 1 { "One word was cut".to_string() } else { format!("{n} words were cut") };
                    let text = if less > 0.05 { format!("{what}. The film is {less:.1} s shorter.") } else { format!("{what}.") };
                    undoable(text, cx)
                }
                Err(e) => toast(Tone::Warn, e, cx),
            },
            cx,
        )
    });
}

/// Says what was done, with a button that takes it back.
pub fn undoable(text: impl Into<gpui::SharedString>, cx: &mut App) {
    toast_with(Tone::Info, text, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
}

/// Shortens a silence. Music that runs under it is kept whole where the planner can.
pub fn cut_pause(a: i64, b: i64, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let (id, pad) = (s.sequence().id, s.sequence().settings.rate.frames(0.1));
        let options = CleanSpeech { silences: true, fillers: false, retakes: false, ..Default::default() };
        s.run(
            move |session| {
                let plan = planners::clean_speech(&session.project(), id, &options, session.toolbox()).map_err(|e| e.to_string())?;
                let keep: Vec<usize> = plan.steps.iter().enumerate().filter(|(_, s)| s.at.is_some_and(|r| r[0] < b && r[1] > a)).map(|(i, _)| i).collect();
                if keep.is_empty() {
                    // The pause is not quiet, so the planner leaves it. The person asked for it all the same.
                    let r = session.apply("user", Command::Extract { sequence: id, from: a + pad, to: (b - pad).max(a + pad + 1) });
                    return r.map(|_| ()).map_err(|e| e.to_string());
                }
                session.apply_plan("user", &plan, Some(&keep)).map(|_| ()).map_err(|e| e.to_string())
            },
            |_, r, cx| match r {
                Ok(()) => undoable("The pause was cut.", cx),
                Err(e) => toast(Tone::Warn, e, cx),
            },
            cx,
        )
    });
}

// Captions.

/// Starts a new caption at the word that is said at `frame`, or at the one nearest to it.
pub fn split(clip: Id, frame: i64, cx: &mut App) -> bool {
    let s = app(cx);
    let q = s.read(cx).sequence().clone();
    let (rate, sequence) = (q.settings.rate, q.id);
    let Some((_, c)) = q.find_clip(clip) else { return false };
    let Content::Caption { words } = &c.content else { return false };
    let Some(at) = cut_frame(words, frame - c.start, rate).filter(|f| *f > 0 && *f < c.duration) else {
        advise("This caption is one word long and cannot be split.", cx);
        return false;
    };
    let at = c.start + at;
    s.update(cx, |s, cx| s.edit_all("Start a new caption", vec![Command::Split { sequence, frame: at, ids: vec![clip] }], cx)).is_some()
}

/// Makes one caption of this one and the next.
pub fn merge(clip: Id, cx: &mut App) {
    let s = app(cx);
    let q = s.read(cx).sequence().clone();
    let Some((t, a)) = q.find_clip(clip) else { return };
    let Some(b) = t.clips.iter().find(|c| c.start >= a.end()) else { return advise("There is no caption after this one.", cx) };
    let Some(new) = join(a, b, |f| q.settings.rate.seconds(f)) else { return };
    let (commands, id) = (replaced(t.id, vec![a.id, b.id], new), s.read(cx).project.next_id);
    s.update(cx, |s, cx| {
        if s.edit_all("Merge captions", commands, cx).is_some() {
            s.set_clips(vec![id], cx);
        }
    });
}

/// A new caption at the playhead, two seconds long or as long as there is room. Behind a caption that is there.
pub fn add(track: Option<Id>, cx: &mut App) -> Option<Id> {
    let s = app(cx);
    let q = s.read(cx).sequence().clone();
    let (rate, text) = (q.settings.rate, "New caption");
    let mut start = s.read(cx).playhead();
    let t = track.and_then(|id| tracks(&q).find(|t| t.id == id));
    for c in t.iter().flat_map(|t| &t.clips) {
        if (c.start..c.end()).contains(&start) {
            start = c.end();
        }
    }
    let room = t.iter().flat_map(|t| &t.clips).map(|c| c.start).find(|s| *s > start).map_or(i64::MAX, |n| n - start);
    let duration = rate.frames(2.).min(room).max(1);
    let id = s.read(cx).project.next_id;
    let (command, made) = match t {
        Some(t) => {
            let mut clip = NewClip::new(Content::Caption { words: captions::fit_words(text, rate.seconds(duration)) }, start);
            (clip.duration, clip.name) = (Some(duration), text.into());
            clip.params.insert("text".into(), Param::from(text));
            (Command::AddClip { track: t.id, clip: Box::new(clip), placement: Default::default() }, id)
        }
        None => {
            let line = CaptionLine { start, duration, text: text.into(), words: Vec::<Word>::new() };
            (Command::SetCaptions { sequence: q.id, track: None, name: None, lines: vec![line], style: captions::style(false) }, id + 1)
        }
    };
    s.update(cx, |s, cx| {
        s.edit_all("Add a caption", vec![command], cx)?;
        s.set_clips(vec![made], cx);
        Some(made)
    })
}

/// The captions of a track as lines, as [`Command::SetCaptions`] wants them.
pub fn lines_of(t: &Track) -> Vec<CaptionLine> {
    let words = |c: &Clip| if let Content::Caption { words } = &c.content { words.clone() } else { vec![] };
    t.clips.iter().map(|c| CaptionLine { start: c.start, duration: c.duration, text: caption_text(c), words: words(c) }).collect()
}

fn hide(id: Id, hidden: bool) -> Command {
    Command::UpdateTrack { id, patch: TrackPatch { hidden: Some(hidden), ..Default::default() } }
}

/// Copies the captions under the name of another language, to be written in it, and hides the first ones.
pub fn copy_for(track: Id, language: &str, cx: &mut App) -> Option<Id> {
    let s = app(cx);
    let q = s.read(cx).sequence().clone();
    let t = tracks(&q).find(|t| t.id == track)?;
    let id = s.read(cx).project.next_id;
    let copy = Command::SetCaptions { sequence: q.id, track: None, name: Some(language.into()), lines: lines_of(t), style: t.style.clone() };
    s.update(cx, |s, cx| s.edit_all("Copy captions", vec![copy, hide(track, true)], cx)).map(|_| id)
}

/// Shows one track of captions and no other.
pub fn show_only(track: Id, cx: &mut App) {
    let s = app(cx);
    let list: Vec<Command> = tracks(s.read(cx).sequence()).filter(|t| t.hidden == (t.id == track)).map(|t| hide(t.id, t.id != track)).collect();
    if !list.is_empty() {
        s.update(cx, |s, cx| _ = s.edit_all("Show other captions", list, cx));
    }
}

/// The switch of the time row: hides every caption, or shows the captions again.
pub fn turn(on: Option<Id>, cx: &mut App) {
    let s = app(cx);
    let q = s.read(cx).sequence().clone();
    let seen: Vec<Id> = tracks(&q).filter(|t| !t.hidden).map(|t| t.id).collect();
    let (label, list) = if seen.is_empty() {
        ("Show the captions", on.or_else(|| shown(&q).map(|t| t.id)).map(|id| hide(id, false)).into_iter().collect::<Vec<_>>())
    } else {
        ("Hide the captions", seen.into_iter().map(|id| hide(id, true)).collect())
    };
    if !list.is_empty() {
        s.update(cx, |s, cx| _ = s.edit_all(label, list, cx));
    }
}

// What was heard.

fn heard_changed(per: impl IntoIterator<Item = (Id, Vec<Word>)>, p: &Project) -> Vec<Command> {
    per.into_iter()
        .filter_map(|(id, words)| {
            let t = p.media(id)?.transcript.clone().filter(|t| t.words != words)?;
            let transcript = Some(Arc::new(Transcript { words, ..(*t).clone() }));
            Some(Command::UpdateMedia { id, patch: Box::new(MediaPatch { transcript, ..Default::default() }) })
        })
        .collect()
}

/// Changes what the words say, not the film. `keep` leaves the signs around a single word as they are.
pub fn write(heard: &[SpokenWord], places: &[Range<usize>], text: &str, keep: bool, p: &Project) -> Vec<Command> {
    // One file can be in the film several times, so places are collected for each file and changed from the end.
    let mut per: Vec<(Id, Vec<Range<usize>>)> = vec![];
    for r in places {
        for (media, idx) in by_media(heard, r.clone()) {
            let r = idx[0]..idx[idx.len() - 1] + 1;
            match per.iter_mut().find(|m| m.0 == media) {
                Some(m) if !m.1.contains(&r) => m.1.push(r),
                Some(_) => {}
                None => per.push((media, vec![r])),
            }
        }
    }
    let new = per.into_iter().filter_map(|(media, mut places)| {
        let t = p.media(media)?.transcript.clone()?;
        places.sort_by_key(|r| std::cmp::Reverse(r.start));
        let mut words = t.words.clone();
        for r in places {
            let old = || words[r.clone()].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
            let new = if keep { dress(&old(), text) } else { text.to_string() };
            words = replace_words(&words, r, &new);
        }
        Some((media, words))
    });
    heard_changed(new.collect::<Vec<_>>(), p)
}

/// Writes the words of a line anew. Only those that changed are touched, so the others keep their times.
pub fn rewrite(heard: &[SpokenWord], line: Range<usize>, text: &str, p: &Project) -> Vec<Command> {
    let old: Vec<&str> = heard[line.clone()].iter().map(|w| w.text.trim()).collect();
    let new: Vec<&str> = text.split_whitespace().collect();
    if new.is_empty() || new == old {
        return vec![];
    }
    let mut a = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let most = old.len().min(new.len()) - a;
    let mut z = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    // Words that are only added share the time of the word before them, or of the one after.
    if a + z == old.len() {
        if a > 0 { a -= 1 } else { z -= 1 }
    }
    let mut text = new[a..new.len() - z].join(" ");
    let mut per: Vec<(Id, Vec<Word>)> = vec![];
    // The words of a line can come from several places. The first of them gets the text.
    let mut runs: Vec<Range<usize>> = vec![];
    for i in line.start + a..line.end - z {
        match runs.last_mut() {
            Some(r) if heard[i - 1].media == heard[i].media && heard[i - 1].index + 1 == heard[i].index => r.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    let mut jobs: Vec<(Id, Range<usize>, String)> =
        runs.iter().map(|r| (heard[r.start].media, heard[r.start].index..heard[r.end - 1].index + 1, std::mem::take(&mut text))).collect();
    jobs.sort_by_key(|j| std::cmp::Reverse(j.1.start));
    for (media, r, text) in jobs {
        let Some(t) = p.media(media).and_then(|m| m.transcript.clone()) else { continue };
        let i = per.iter().position(|x| x.0 == media).unwrap_or_else(|| {
            per.push((media, t.words.clone()));
            per.len() - 1
        });
        per[i].1 = replace_words(&per[i].1, r, &text);
    }
    heard_changed(per, p)
}

/// Gives words a speaker. With `only` just those that had this speaker before.
pub fn name_speaker(heard: &[SpokenWord], words: Range<usize>, name: &str, only: Option<&str>, p: &Project) -> Vec<Command> {
    let new = by_media(heard, words).into_iter().filter_map(|(media, idx)| {
        let mut words = p.media(media)?.transcript.as_ref()?.words.clone();
        for i in idx {
            if let Some(w) = words.get_mut(i).filter(|w| only.is_none_or(|o| w.speaker == o)) {
                w.speaker = name.into();
            }
        }
        Some((media, words))
    });
    heard_changed(new.collect::<Vec<_>>(), p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film with one caption of four words over a spoken sound of the same length.
    fn film() -> (Project, Id) {
        let mut p = Project::new("Film");
        let s = p.active_sequence;
        let line = CaptionLine { start: 100, duration: 100, text: "the old quiet pier".into(), words: vec![] };
        let after = CaptionLine { start: 200, duration: 50, text: "at night".into(), words: vec![] };
        vv_core::ops::apply(&mut p, &Command::SetCaptions { sequence: s, track: None, name: None, lines: vec![line, after], style: captions::style(false) }).unwrap();
        (p, s)
    }

    fn after(p: &Project, list: &[Command]) -> Project {
        let mut p = p.clone();
        for c in list {
            vv_core::ops::apply(&mut p, c).unwrap();
        }
        p
    }

    fn captions_of(p: &Project) -> Vec<(i64, i64, String)> {
        shown(p.active()).unwrap().clips.iter().map(|c| (c.start, c.end(), caption_text(c))).collect()
    }

    fn word(p: &Project, n: usize) -> (i64, i64) {
        let t = sheet::of_captions(p.active(), shown(p.active()).unwrap(), &[]);
        (t.words[n].start, t.words[n + 1].start)
    }

    #[test]
    fn a_caption_that_loses_a_word_stays_one_caption() {
        let (p, s) = film();
        let (from, to) = word(&p, 1);
        let track = shown(p.active()).map(|t| t.id);
        let (list, _) = cut(&p, s, &Cut { from, to, heard: None, close: true, track, said: None }).unwrap();
        let gone = to - from;
        assert_eq!(captions_of(&after(&p, &list)), [(100, 200 - gone, "the quiet pier".to_string()), (200 - gone, 250 - gone, "at night".to_string())]);
    }

    #[test]
    fn tidying_up_takes_the_words_out_of_the_captions() {
        let (p, id) = film();
        let (w1, w3) = (word(&p, 1), word(&p, 3));
        let step = |(from, to): (i64, i64)| vv_engine::ai::Step { commands: vec![Command::Extract { sequence: id, from, to }], ..Default::default() };
        let plan = Plan { steps: vec![step(w3), step(w1)], ..Default::default() };
        let words = |p: &Project| captions_of(p).iter().flat_map(|c| c.2.split(' ').map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
        for (keep, left) in [(vec![0, 1], vec!["the", "quiet", "at", "night"]), (vec![1], vec!["the", "quiet", "pier", "at", "night"])] {
            let q = after(&p, &tidied(&p, id, &plan, &keep).unwrap());
            assert_eq!((words(&q), captions_of(&q).len()), (left.iter().map(|w| w.to_string()).collect(), 2));
        }
    }

    #[test]
    fn a_caption_keeps_its_other_words_where_the_gap_cannot_close() {
        use vv_core::edit::Placement;
        for n in [1, 3] {
            let (mut p, s) = film();
            let two: Vec<Id> = p.active().tracks_of(TrackKind::Video).map(|t| t.id).collect();
            let ids: Vec<Id> = two
                .iter()
                .into_iter()
                .map(|track| {
                    let c = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, 300) };
                    vv_core::ops::apply(&mut p, &Command::AddClip { track: *track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
                })
                .collect();
            vv_core::ops::apply(&mut p, &Command::Link { ids }).unwrap();
            vv_core::ops::apply(&mut p, &Command::UpdateTrack { id: two[1], patch: TrackPatch { locked: Some(true), ..Default::default() } }).unwrap();
            let (from, to) = if n == 3 { (word(&p, 3).0, 200) } else { word(&p, 1) };
            let track = shown(p.active()).map(|t| t.id);
            let (list, _) = cut(&p, s, &Cut { from, to, heard: None, close: true, track, said: None }).unwrap();
            let q = after(&p, &list);
            assert_eq!(q.active().find_clip(p.active().tracks_of(TrackKind::Video).next().unwrap().clips[0].id).unwrap().1.start, 300, "nothing moved");
            let now: Vec<String> = captions_of(&q).into_iter().map(|c| c.2).collect();
            assert_eq!(now, if n == 3 { vec!["the old quiet", "at night"] } else { vec!["the", "quiet pier", "at night"] });
        }
    }

    #[test]
    fn a_caption_loses_the_word_that_was_chosen_whatever_its_time() {
        let (mut p, s) = film();
        // Captions of an older film have no times for their words.
        let id = shown(p.active()).unwrap().clips[0].id;
        for t in Arc::make_mut(p.sequences.iter_mut().find(|q| q.id == s).unwrap()).tracks.iter_mut().filter(|t| t.kind == TrackKind::Caption) {
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.id == id) {
                Arc::make_mut(c).content = Content::Caption { words: vec![] };
            }
        }
        let track = shown(p.active()).map(|t| t.id);
        let (from, to) = word(&p, 1);
        for close in [true, false] {
            // The voice says the last word where the caption would have its second.
            let (list, _) = cut(&p, s, &Cut { from, to, heard: None, close, track, said: Some(3..4) }).unwrap();
            let now = captions_of(&after(&p, &list)).into_iter().map(|c| c.2).collect::<Vec<_>>().join(" ");
            assert_eq!(now, "the old quiet at night");
        }
    }

    #[test]
    fn a_cut_that_leaves_the_gap_moves_nothing() {
        let (p, s) = film();
        let (from, to) = word(&p, 1);
        let track = shown(p.active()).map(|t| t.id);
        let (list, _) = cut(&p, s, &Cut { from, to, heard: None, close: false, track, said: None }).unwrap();
        let now = captions_of(&after(&p, &list));
        assert_eq!(now.iter().map(|c| c.2.as_str()).collect::<Vec<_>>(), ["the", "quiet pier", "at night"]);
        assert_eq!((now[0].1, now[1].0, now[2].0), (from, to, 200));
    }
}
