//! Edits made through what is said: pauses, fillers, retakes, deleted and moved words.

use super::CleanSpeech;
use super::kit::{Draft, clock, place, plural};
use super::listen::{self, Role, has_words, on_timeline, role, source};
use super::text::{norm, sentences, shorten, similarity};
use crate::{AiError, Plan, Result, Toolbox};
use std::collections::HashSet;
use vv_core::edit::{Edge, TrackPatch};
use vv_core::query::{SpokenWord, merge_ranges, spoken_words};
use vv_core::*;

/// Sounds that carry no meaning in any sentence.
const FILLERS: &[&str] = &[
    "um", "umm", "ummm", "uh", "uhh", "uhhh", "uhm", "erm", "er", "err", "hmm", "hm", "mm", "mmm", "mhm", "eh", "ehm", "euh", "heu", "äh", "ähm", "öh", "öhm", "hum", "эм", "ээ", "ммм", "امم", "اممم", "آه", "えーと", "えっと",
];
/// Fillers that can also be real words. They are counted and left alone.
const RISKY: &[&str] = &["like", "basically", "actually", "literally", "right", "so", "well", "ah", "oh"];
/// Words people say twice on purpose.
const DOUBLED: &[&str] = &["very", "really", "no", "yes", "yeah", "so", "much", "many", "bye", "ha", "knock", "that", "had", "long", "far", "more", "again", "never", "please", "now", "go", "come", "ok", "okay", "big", "blah", "hey", "hello"];

pub(crate) fn is_filler(word: &str) -> bool {
    FILLERS.contains(&norm(word).as_str())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    Pause,
    Filler,
    Repeat,
    Retake,
}

struct Cut {
    from: i64,
    to: i64,
    why: Why,
    title: String,
    reason: String,
    confidence: f32,
}

/// Largest number of steps in one plan. Longer lists are grouped.
const MAX_STEPS: usize = 800;

const MUTE: &str = "There is no speech on this timeline.";

pub fn clean_speech(project: &Project, sequence: Id, options: &CleanSpeech, tools: &dyn Toolbox) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let mut d = Draft::new(project, "Clean up speech");
    if s.duration() == 0 {
        return Ok(d.finish("The timeline is empty, so there is nothing to clean up."));
    }
    let words = spoken_words(project, &s);
    let mut cuts: Vec<Cut> = vec![];
    if options.silences {
        pauses(project, &s, options, tools, &words, &mut cuts, &mut d);
    }
    let listens = options.fillers || options.retakes;
    let mute = d.plan.warnings.iter().any(|w| w == MUTE);
    // One sentence, the one that is so.
    if words.is_empty() && listens && cuts.is_empty() {
        d.plan.warnings.retain(|w| w != MUTE);
        return Ok(d.finish(match (mute, options.silences) {
            (true, _) => MUTE.into(),
            (_, true) => format!("No pauses longer than {} were found, and fillers and retakes need a transcript of the clips.", clock(options.rules.min_silence)),
            _ => "Fillers and retakes need a transcript of the clips.".into(),
        }));
    }
    if listens {
        if words.is_empty() {
            d.warn("Fillers and retakes are found in the transcript. Transcribe the clips first.");
        }
        if options.fillers {
            fillers(rate, &words, &mut cuts, &mut d);
        }
        if options.retakes {
            retakes(rate, &words, &mut cuts);
        }
    }
    let cuts = join(cuts, &words, rate);
    if cuts.is_empty() {
        if mute {
            d.plan.warnings.retain(|w| w != MUTE);
            return Ok(d.finish(MUTE));
        }
        let what = match (options.silences, options.fillers || options.retakes) {
            (true, false) => format!("No pauses longer than {} were found.", clock(options.rules.min_silence)),
            (false, true) => "No fillers or repeated lines were found.".into(),
            _ => "The speech is already tight, and nothing needs to be cut.".into(),
        };
        return Ok(d.finish(what));
    }
    let count = |w: Why| cuts.iter().filter(|c| c.why == w).count();
    let mut parts = vec![];
    for (n, one, many) in [(count(Why::Pause), "pause", "pauses"), (count(Why::Filler), "filler", "fillers"), (count(Why::Repeat), "repeated word", "repeated words"), (count(Why::Retake), "earlier take", "earlier takes")] {
        if n > 0 {
            parts.push(plural(n, one, many));
        }
    }
    let saved = rate.seconds(cuts.iter().map(|c| c.to - c.from).sum());
    let music = free_music(&mut d, s.id)?;
    let per = cuts.len().div_ceil(MAX_STEPS);
    for group in cuts.rchunks(per) {
        let (a, b) = (group[0].from, group[group.len() - 1].to);
        if let [c] = group {
            d.step(c.title.clone(), c.reason.clone(), c.confidence).at = Some([a, b]);
        } else {
            let len = rate.seconds(group.iter().map(|c| c.to - c.from).sum());
            let low = group.iter().map(|c| c.confidence).fold(1.0, f32::min);
            d.step(format!("Make {} between {} and {}", plural(group.len(), "cut", "cuts"), place(rate, a), place(rate, b)), format!("Saves {}.", clock(len)), low).at = Some([a, b]);
        }
        for c in group.iter().rev() {
            d.run(Command::Extract { sequence: s.id, from: c.from, to: c.to })?;
        }
    }
    hold_music(&mut d, s.id, &music)?;
    warn_locked(&mut d, &s);
    Ok(d.finish(format!("Cuts {}. The film gets {} shorter.", list(&parts), clock(saved))))
}

pub(crate) fn list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn warn_locked(d: &mut Draft, s: &Sequence) {
    for t in s.tracks.iter().filter(|t| t.locked && !t.clips.is_empty()) {
        d.warn(format!("Track '{}' is locked, so it does not move with the cuts. Unlock it to keep it in time.", t.name));
    }
}

/// Finds pauses that are quiet on every voice clip and touch no word.
fn pauses(p: &Project, s: &Sequence, options: &CleanSpeech, tools: &dyn Toolbox, words: &[SpokenWord], cuts: &mut Vec<Cut>, d: &mut Draft) {
    let rate = s.settings.rate;
    let fps = rate.fps();
    let mut voices: Vec<(&Track, &Clip)> = vec![];
    let mut other: Vec<(&Track, &Clip)> = vec![];
    for t in s.audible_tracks().filter(|t| !t.locked) {
        for c in t.clips.iter().filter(|c| c.enabled && !c.speed.freeze) {
            match role(p, t, c) {
                Role::Voice => voices.push((t, c)),
                Role::Natural if source(p, c, true).is_some() => other.push((t, c)),
                _ => {}
            }
        }
    }
    let alone = voices.is_empty();
    let mut heard: Vec<(Id, bool)> = vec![];
    let files = |clips: &[(&Track, &Clip)]| {
        let mut files: Vec<&MediaItem> = vec![];
        for (m, _) in clips.iter().filter_map(|(_, c)| source(p, c, true)) {
            if !files.iter().any(|f| f.id == m.id) {
                files.push(m);
            }
        }
        files
    };
    if !alone {
        listen::hear_speech(&files(&other), tools);
    }
    for (t, c) in other {
        let (m, _) = source(p, c, true).unwrap();
        let talks = match heard.iter().find(|h| h.0 == m.id) {
            Some(h) => h.1,
            None => {
                let v = alone || !listen::speech(m, tools).is_empty();
                heard.push((m.id, v));
                v
            }
        };
        if talks {
            voices.push((t, c));
        }
    }
    if voices.is_empty() {
        d.warn(MUTE);
        return;
    }
    listen::hear_silences(&files(&voices), &options.rules, tools);
    let mut quiet: Vec<(i64, i64)> = vec![];
    let mut loud: Vec<(i64, i64)> = vec![];
    let mut known: Vec<(Id, Option<Vec<[f64; 2]>>, bool)> = vec![];
    for (_, c) in &voices {
        let (m, offset) = source(p, c, true).unwrap();
        if !known.iter().any(|k| k.0 == m.id) {
            let mut found = listen::silences(m, &options.rules, tools);
            let mut guessed = false;
            if found.is_none() && has_words(m) {
                found = Some(word_gaps(m, options));
                guessed = true;
            }
            if found.is_none() {
                d.warn(format!("The sound of '{}' could not be read, so its pauses are not cut.", m.name));
            }
            known.push((m.id, found, guessed));
        }
        let Some(found) = &known.iter().find(|k| k.0 == m.id).unwrap().1 else {
            loud.push((c.start, c.end()));
            continue;
        };
        // Reversed sound has no frames here, so all of it counts as loud.
        let here: Vec<(i64, i64)> = merge_ranges(on_timeline(c, rate, offset, found).into_iter().map(|(a, b)| ((a - 1e-6).ceil() as i64, (b + 1e-6).floor() as i64)).collect(), 0);
        let mut at = c.start;
        for (a, b) in &here {
            if *a > at {
                loud.push((at, *a));
            }
            at = *b;
        }
        if at < c.end() {
            loud.push((at, c.end()));
        }
        quiet.extend(here);
    }
    let pad = options.rules.padding.max(0.0) * fps;
    loud.extend(words.iter().map(|w| ((w.start_seconds * fps - pad).floor() as i64, (w.end_seconds * fps + pad).ceil() as i64)));
    let least = (options.rules.min_silence * fps * 0.6).max(0.12 * fps).max(3.0) as i64;
    let guessed = known.iter().any(|k| k.2);
    for (a, b) in subtract(merge_ranges(quiet, 0), &merge_ranges(loud, 0)) {
        if b - a < least {
            continue;
        }
        let len = rate.seconds(b - a);
        cuts.push(Cut {
            from: a,
            to: b,
            why: Why::Pause,
            title: format!("Cut a pause of {} at {}", clock(len), place(rate, a)),
            reason: "Nobody talks here.".into(),
            confidence: if guessed { 0.65 } else { (0.75 + 0.1 * len).min(0.97) as f32 },
        });
    }
}

/// Pauses between words, for clips whose sound cannot be read.
fn word_gaps(m: &MediaItem, options: &CleanSpeech) -> Vec<[f64; 2]> {
    let Some(t) = &m.transcript else { return vec![] };
    let (mut at, mut v) = (0.0, vec![]);
    for w in &t.words {
        if w.start - at >= options.rules.min_silence {
            v.push([at, w.start]);
        }
        at = w.end.max(at);
    }
    if m.info.duration - at >= options.rules.min_silence {
        v.push([at, m.info.duration]);
    }
    v
}

/// Takes `b` out of `a`. Both must be sorted and joined.
pub(crate) fn subtract(a: Vec<(i64, i64)>, b: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = vec![];
    for (mut from, to) in a {
        for (x, y) in &b[b.partition_point(|r| r.1 <= from)..] {
            if *x >= to {
                break;
            }
            if *x > from {
                out.push((from, *x));
            }
            from = from.max(*y);
        }
        if from < to {
            out.push((from, to));
        }
    }
    out
}

/// Frames that can go when these words go, without touching the words around them. None when they run into each other.
fn word_range(words: &[SpokenWord], first: usize, last: usize, fps: f64) -> Option<(i64, i64)> {
    let (a, b) = (&words[first], &words[last]);
    let before = words[..first].iter().rev().take(8).map(|w| w.end_seconds).fold(0.0, f64::max);
    let mut from = (a.start_seconds * fps).round() as i64;
    if before > 0.0 {
        from = from.max((before * fps - 1e-6).ceil() as i64);
    }
    let to = match words.get(last + 1) {
        // The pause before the cut stays, so the rhythm is kept.
        Some(n) if n.start_seconds - b.end_seconds < 0.6 => (n.start_seconds * fps + 1e-6).floor() as i64,
        Some(n) => ((b.end_seconds + 0.08) * fps).round().min((n.start_seconds * fps).floor()) as i64,
        None => ((b.end_seconds + 0.08) * fps).round() as i64,
    };
    (to > from).then_some((from, to))
}

fn fillers(rate: Rate, words: &[SpokenWord], cuts: &mut Vec<Cut>, d: &mut Draft) {
    let fps = rate.fps();
    let n: Vec<String> = words.iter().map(|w| norm(&w.text)).collect();
    let (mut tight, mut risky) = (0, 0);
    let mut i = 0;
    while i < words.len() {
        if FILLERS.contains(&n[i].as_str()) {
            let mut j = i;
            while j + 1 < n.len() && FILLERS.contains(&n[j + 1].as_str()) && words[j + 1].start_seconds - words[j].end_seconds < 0.8 {
                j += 1;
            }
            let near = |k: Option<usize>, gap: &dyn Fn(&SpokenWord) -> f64| k.and_then(|k| words.get(k)).map_or(1.0, gap);
            let before = near(i.checked_sub(1), &|w| words[i].start_seconds - w.end_seconds);
            let after = near(Some(j + 1), &|w| w.start_seconds - words[j].end_seconds);
            let len = words[j].end_seconds - words[i].start_seconds;
            match word_range(words, i, j, fps) {
                Some((a, b)) if len >= 0.08 && (before > 0.02 || after > 0.02 || len >= 0.16) => {
                    let said = words[i..=j].iter().map(|w| w.text.trim().trim_matches([',', '.'])).collect::<Vec<_>>().join(" ");
                    let clear = before.min(after).clamp(0.0, 0.15) / 0.15;
                    cuts.push(Cut {
                        from: a,
                        to: b,
                        why: Why::Filler,
                        title: format!("Cut '{said}' at {}", place(rate, a)),
                        reason: if clear > 0.5 { "A filler with a pause around it.".into() } else { "A filler close to the next word. Listen to this one.".to_string() },
                        confidence: 0.62 + 0.33 * clear as f32,
                    });
                }
                _ => tight += 1,
            }
            i = j + 1;
            continue;
        }
        // Longest repeated run first: "we need we need".
        let mut skip = 0;
        for len in (1..=4usize).rev() {
            if i + 2 * len > n.len() || n[i].is_empty() || n[i..i + len] != n[i + len..i + 2 * len] {
                continue;
            }
            let gap = words[i + len].start_seconds - words[i + len - 1].end_seconds;
            let stop = words[i..i + len].iter().any(|w| super::text::ends_sentence(&w.text));
            if gap > 1.2 || stop || len == 1 && DOUBLED.contains(&n[i].as_str()) || n[i].chars().all(|c| c.is_numeric()) {
                continue;
            }
            if let Some((a, b)) = word_range(words, i, i + len - 1, fps) {
                let said = words[i..i + len].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
                cuts.push(Cut {
                    from: a,
                    to: b,
                    why: Why::Repeat,
                    title: format!("Cut the repeated '{}' at {}", said.trim_matches([',', '.']), place(rate, a)),
                    reason: "The same words follow at once.".into(),
                    confidence: if len > 1 { 0.85 } else { 0.72 },
                });
                skip = len;
            }
            break;
        }
        if skip == 0 && RISKY.contains(&n[i].as_str()) {
            let before = i.checked_sub(1).map_or(1.0, |k| words[i].start_seconds - words[k].end_seconds);
            let after = words.get(i + 1).map_or(1.0, |w| w.start_seconds - words[i].end_seconds);
            risky += usize::from(before >= 0.12 && after >= 0.12);
        }
        i += skip.max(1);
    }
    if tight > 0 {
        d.warn(format!("{} left in because the next word would be clipped.", plural(tight, "filler was", "fillers were")));
    }
    if risky > 0 {
        d.warn(format!("{} such as 'like' or 'actually' left alone. Delete them in the transcript if you want.", plural(risky, "possible filler was", "possible fillers were")));
    }
}

fn retakes(rate: Rate, words: &[SpokenWord], cuts: &mut Vec<Cut>) {
    let spans: Vec<(f64, f64, &str, &str)> = words.iter().map(|w| (w.start_seconds, w.end_seconds, w.text.as_str(), w.speaker.as_str())).collect();
    let lines = sentences(&spans, 0.5);
    let clean: Vec<Vec<String>> = lines.iter().map(|r| words[r.clone()].iter().map(|w| norm(&w.text)).filter(|w| !w.is_empty() && !FILLERS.contains(&w.as_str())).collect()).collect();
    for i in 0..lines.len() {
        let a = &clean[i];
        if a.len() < 3 {
            continue;
        }
        let found = (i + 1..(i + 7).min(lines.len())).filter_map(|j| {
            let b = &clean[j];
            let n = a.len().min(8);
            if b.len() < 3 {
                return None;
            }
            // A take that broke off is compared with the start of the full one.
            let head = similarity(&a[..n], &b[..b.len().min(n)]);
            let whole = similarity(a, b);
            let fits = head >= 0.75 && (a.len() <= b.len() + 2 || whole >= 0.6);
            fits.then_some((j, head.max(whole)))
        });
        let Some((j, score)) = found.max_by_key(|f| f.0) else { continue };
        let (first, last) = (lines[i].start, lines[i].end - 1);
        let Some((from, mut to)) = word_range(words, first, last, rate.fps()) else { continue };
        if let Some(n) = words.get(last + 1).filter(|n| n.start_seconds - words[last].end_seconds < 4.0) {
            to = to.max((n.start_seconds * rate.fps() + 1e-6).floor() as i64);
        }
        let said = words[first..=last].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
        cuts.push(Cut {
            from,
            to,
            why: Why::Retake,
            title: format!("Cut an earlier take: '{}'", shorten(&said, 42)),
            reason: format!("The line comes again at {}. The last take stays.", place(rate, words[lines[j].start].start)),
            confidence: (0.4 + 0.5 * score).min(0.95) as f32,
        });
    }
}

/// Joins cuts that overlap or leave a sliver between them that holds no word.
fn join(mut cuts: Vec<Cut>, words: &[SpokenWord], rate: Rate) -> Vec<Cut> {
    cuts.retain(|c| c.to > c.from);
    cuts.sort_by_key(|c| (c.from, c.to));
    let sliver = rate.frames(0.12).max(1);
    let mut out: Vec<Cut> = vec![];
    for c in cuts {
        if let Some(l) = out.last_mut() {
            let quiet = || {
                let i = words.partition_point(|w| w.start < l.to);
                !words[i.saturating_sub(1)..].iter().take_while(|w| w.start < c.from).any(|w| w.start < c.from && w.end > l.to)
            };
            if c.from <= l.to || c.from - l.to <= sliver && quiet() {
                if l.why == Why::Pause && c.why != Why::Pause {
                    (l.why, l.title) = (c.why, c.title);
                    l.reason = format!("{} There is a pause too.", c.reason);
                } else if c.why == Why::Pause && l.why != Why::Pause && !l.reason.ends_with("too.") {
                    l.reason += " There is a pause too.";
                }
                l.confidence = l.confidence.min(c.confidence);
                l.to = l.to.max(c.to);
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Takes tracks that only hold music out of ripple edits, so that a song is not chopped up. Returns them with their clips.
pub(crate) fn free_music(d: &mut Draft, sequence: Id) -> Result<Vec<Id>> {
    let s = d.sequence(sequence)?;
    let p = d.project.clone();
    let tracks: Vec<Id> = s
        .audible_tracks()
        .filter(|t| t.sync && !t.locked && !t.clips.is_empty() && t.clips.iter().all(|c| matches!(role(&p, t, c), Role::Music)))
        .map(|t| t.id)
        .collect();
    if !tracks.is_empty() {
        d.step("Keep the music in one piece", "The cuts leave the music track alone.", 1.0).required = true;
        for t in &tracks {
            d.run(Command::UpdateTrack { id: *t, patch: TrackPatch { sync: Some(false), ..Default::default() } })?;
        }
    }
    Ok(tracks)
}

/// Undoes `free_music` and ends the music with the picture.
pub(crate) fn hold_music(d: &mut Draft, sequence: Id, tracks: &[Id]) -> Result<()> {
    if tracks.is_empty() {
        return Ok(());
    }
    d.step("Move the music with other edits again", "Restores the track setting.", 1.0).required = true;
    for t in tracks {
        d.run(Command::UpdateTrack { id: *t, patch: TrackPatch { sync: Some(true), ..Default::default() } })?;
    }
    let s = d.sequence(sequence)?;
    let end = s.tracks.iter().filter(|t| !tracks.contains(&t.id)).filter_map(|t| t.clips.last()).map(|c| c.end()).max().unwrap_or(0);
    let long: Vec<(Id, i64, i64)> = tracks.iter().filter_map(|t| s.track(*t)).flat_map(|t| &t.clips).filter(|c| c.end() > end && c.start < end).map(|c| (c.id, c.start, c.end())).collect();
    if end > 0 && !long.is_empty() {
        d.step("End the music with the picture", "The film is shorter now. The music fades out at the new end.", 0.85).at = Some([end, long.iter().map(|l| l.2).max().unwrap_or(end)]);
        for (id, start, _) in long {
            d.run(Command::Trim { id, edge: Edge::End, to: end, ripple: false, linked: true })?;
            let fade = s.settings.rate.frames(1.5).min((end - start) / 2).max(1);
            d.run(Command::SetParam { clip: id, path: "audio.fade_out".into(), value: Value::Num(fade as f64) })?;
        }
    }
    Ok(())
}

pub fn delete_words(project: &Project, sequence: Id, words: &[usize]) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let all = spoken_words(project, &s);
    let mut pick: Vec<usize> = words.to_vec();
    pick.sort_unstable();
    pick.dedup();
    if let Some(w) = pick.iter().find(|w| **w >= all.len()) {
        return Err(AiError::Invalid(format!("There is no word {w}. The timeline has {}.", plural(all.len(), "word", "words"))));
    }
    let mut d = Draft::new(project, "Delete words");
    let mut runs: Vec<(usize, usize)> = vec![];
    for w in &pick {
        match runs.last_mut() {
            Some(r) if r.1 + 1 == *w => r.1 = *w,
            _ => runs.push((*w, *w)),
        }
    }
    let gone: HashSet<usize> = pick.iter().copied().collect();
    let mut cuts = vec![];
    for (a, b) in runs {
        let said = shorten(&all[a..=b].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "), 50);
        let Some((from, to)) = word_range(&all, a, b, rate.fps()) else {
            d.warn(format!("'{said}' runs into the words around it, so it was left in."));
            continue;
        };
        // Another person may talk at the same time on another track.
        let near = a.saturating_sub(12)..(b + 13).min(all.len());
        if let Some(o) = near.filter(|i| !gone.contains(i)).map(|i| &all[i]).find(|w| w.start.max(from) + 1 < w.end.min(to)) {
            d.warn(format!("'{said}' was left in because '{}' is said at the same time.", o.text.trim()));
            continue;
        }
        cuts.push((from, to, said, b - a + 1));
    }
    if cuts.is_empty() {
        return Ok(d.finish("No words were deleted."));
    }
    let saved = rate.seconds(cuts.iter().map(|c| c.1 - c.0).sum());
    let n = cuts.iter().map(|c| c.3).sum::<usize>();
    let music = free_music(&mut d, s.id)?;
    for (from, to, said, _) in cuts.iter().rev() {
        d.step(format!("Delete '{said}'"), format!("Cuts {} at {}.", clock(rate.seconds(to - from)), place(rate, *from)), 0.95).at = Some([*from, *to]);
        d.run(Command::Extract { sequence: s.id, from: *from, to: *to })?;
    }
    hold_music(&mut d, s.id, &music)?;
    warn_locked(&mut d, &s);
    Ok(d.finish(format!("Deletes {} and saves {}.", plural(n, "word", "words"), clock(saved))))
}

pub fn move_words(project: &Project, sequence: Id, words: std::ops::Range<usize>, to: usize) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let fps = rate.fps();
    let all = spoken_words(project, &s);
    if words.is_empty() || words.end > all.len() || to > all.len() {
        return Err(AiError::Invalid(format!("Choose words from the {} on the timeline.", all.len())));
    }
    let mut d = Draft::new(project, "Move words");
    if to >= words.start && to <= words.end {
        return Ok(d.finish("The words are already there."));
    }
    let Some((a, b)) = word_range(&all, words.start, words.end - 1, fps) else {
        return Err(AiError::Invalid("These words run into the ones around them. Choose a longer part.".into()));
    };
    let before = all[..to].iter().rev().take(8).map(|w| w.end_seconds).fold(0.0, f64::max);
    let at = match all.get(to) {
        Some(w) => ((w.start_seconds * fps).round() as i64).max((before * fps - 1e-6).ceil() as i64),
        None => ((before + 0.08) * fps).round() as i64,
    }
    .clamp(0, s.duration());
    if at > a && at < b {
        return Err(AiError::Invalid("The new place is inside the words being moved.".into()));
    }
    let said = shorten(&all[words.clone()].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "), 50);
    let music = free_music(&mut d, s.id)?;
    d.step(format!("Move '{said}' to {}", place(rate, at)), "Picture, sound and captions move together.", 0.9).at = Some([a.min(at), b.max(at)]);
    move_span(&mut d, s.id, a, b, at)?;
    d.last().required = true;
    hold_music(&mut d, s.id, &music)?;
    warn_locked(&mut d, &s);
    Ok(d.finish(format!("Moves {} from {} to {}.", plural(words.len(), "word", "words"), place(rate, a), place(rate, at))))
}

/// Moves everything in `[a, b)` on sync tracks to `at` and closes the space it leaves.
pub(crate) fn move_span(d: &mut Draft, sequence: Id, a: i64, b: i64, at: i64) -> Result<()> {
    let n = b - a;
    let free = |s: &Sequence| s.tracks.iter().filter(|t| t.sync && !t.locked).cloned().collect::<Vec<_>>();
    let end = d.sequence(sequence)?.duration();
    if at < end {
        d.run(Command::InsertSpace { sequence, at, frames: n })?;
    }
    let (a, b) = if at <= a { (a + n, b + n) } else { (a, b) };
    for f in [a, b] {
        let s = d.sequence(sequence)?;
        let ids: Vec<Id> = free(&s).iter().filter_map(|t| t.clip_at(f).filter(|c| c.start < f).map(|c| c.id)).collect();
        if !ids.is_empty() {
            d.run(Command::Split { sequence, frame: f, ids })?;
        }
    }
    let s = d.sequence(sequence)?;
    let ids: Vec<Id> = free(&s).iter().flat_map(|t| t.clips.iter().filter(|c| c.start >= a && c.end() <= b).map(|c| c.id)).collect();
    if !ids.is_empty() {
        d.run(Command::MoveClips { ids, delta: at - a, track_delta: 0, placement: Placement::Strict, linked: false })?;
    }
    if a < d.sequence(sequence)?.duration() {
        d.run(Command::Extract { sequence, from: a, to: b })?;
    }
    Ok(())
}

/// Hides jump cuts by showing every second part a little closer.
pub fn hide_jump_cuts(project: &Project, sequence: Id) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let mut d = Draft::new(project, "Hide jump cuts");
    let mut n = 0;
    for t in s.visible_tracks().filter(|t| t.kind == TrackKind::Video && !t.locked) {
        let mut near = false;
        for w in t.clips.windows(2) {
            if !is_jump(project, t, &w[0], &w[1], s.settings.rate) {
                near = false;
                continue;
            }
            near = !near;
            if !near || w[1].transform.get("scale").is_some_and(|q| q.animated()) {
                continue;
            }
            n += 1;
            let c = &w[1];
            let now = c.transform.get("scale").map_or([100.0, 100.0], |q| q.value.point());
            let (scale, position) = super::look::closer(project, &s.settings, c, 1.12);
            d.step(format!("Show the shot closer from {}", place(s.settings.rate, c.start)), "The size change hides the jump.", 0.85).at = Some([c.start, c.end()]);
            d.run(Command::SetParam { clip: c.id, path: "transform.scale".into(), value: Value::from([now[0] * scale, now[1] * scale]) })?;
            d.run(Command::SetParam { clip: c.id, path: "transform.position".into(), value: Value::from(position) })?;
        }
    }
    Ok(d.finish(if n == 0 { "There are no jump cuts to hide.".into() } else { format!("Hides {} with a small change of size.", plural(n, "jump cut", "jump cuts")) }))
}

/// Two touching clips of the same shot with a small step in time between them.
pub(crate) fn is_jump(p: &Project, t: &Track, a: &Clip, b: &Clip, rate: Rate) -> bool {
    if a.end() != b.start || t.transitions.iter().any(|x| x.right == Some(b.id)) || a.speed.freeze || b.speed.freeze {
        return false;
    }
    let (Content::Media { media: x }, Content::Media { media: y }) = (&a.content, &b.content) else { return false };
    if x != y || p.media(*x).is_none_or(|m| m.kind != MediaKind::Video) {
        return false;
    }
    let size = |c: &Clip| c.transform.get("scale").map_or(100.0, |q| q.at(0.0, rate.fps()).num());
    let step = b.src_in - (a.src_in + a.source_span(rate));
    if step.abs() < 1.5 / rate.fps() || step.abs() > 60.0 || (size(a) - size(b)).abs() >= 7.0 {
        return false;
    }
    let shot = |c: &Clip| p.media(*x).and_then(|m| m.analysis.as_ref()).map(|n| n.shots.partition_point(|s| s.start <= c.src_in + 0.05));
    shot(a) == shot(b)
}
