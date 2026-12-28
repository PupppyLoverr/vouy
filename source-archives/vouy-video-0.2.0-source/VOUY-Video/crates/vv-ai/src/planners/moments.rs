//! Finds the best passages of speech and the best shots, with a score that can be explained.

use super::kit::{Draft, clock, plural, whole};
use super::listen::{self, has_words};
use super::text::{capital, ends_sentence, is_stop, norm, sentences, shorten, stem};
use crate::{AiError, Plan, Result, Toolbox};
use std::collections::{HashMap, HashSet};
use vv_core::edit::NewClip;
use vv_core::query::spoken_words;
use vv_core::*;

/// Part of a recording that stands on its own. Times are seconds of whatever the words came from.
#[derive(Clone, Debug)]
pub(crate) struct Passage {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub speaker: String,
    /// 0 to 100.
    pub score: f32,
    pub reasons: Vec<String>,
    keys: HashSet<String>,
}

pub(crate) struct Heard<'a> {
    pub words: &'a [Word],
    /// Loudness of 100 ms blocks, empty when the sound is not known.
    pub level: Vec<f32>,
    pub shots: &'a [Shot],
}

const HOOKS: &[&str] = &["you", "never", "always", "secret", "mistake", "wrong", "best", "worst", "nobody", "everyone", "stop", "imagine", "why", "how", "but", "actually", "problem", "truth", "finally", "first", "biggest", "changed", "learned", "realized", "realised", "money", "free", "love", "hate", "crazy", "incredible", "impossible"];
const LOOSE: &[&str] = &["it", "that", "he", "she", "they", "so", "and", "but", "or", "because", "which", "this", "then", "also"];

const WEIGHTS: [f32; 7] = [0.25, 0.20, 0.15, 0.10, 0.15, 0.10, 0.05];

pub(crate) fn passages(h: &Heard, min: f64, max: f64) -> Vec<Passage> {
    let w = h.words;
    if w.is_empty() || max <= 0.0 {
        return vec![];
    }
    let spans: Vec<(f64, f64, &str, &str)> = w.iter().map(|w| (w.start, w.end, w.text.as_str(), w.speaker.as_str())).collect();
    let mut lines = sentences(&spans, 0.6);
    // A line that is too long is split at its longest pauses.
    let mut i = 0;
    while i < lines.len() {
        let r = lines[i].clone();
        if w[r.end - 1].end - w[r.start].start > max && r.len() > 3 {
            let cut = (r.start + 1..r.end - 1)
                .max_by(|a, b| {
                    let v = |k: usize| w[k].start - w[k - 1].end - ((k - r.start) as f64 / r.len() as f64 - 0.5).abs() * 0.3;
                    v(*a).total_cmp(&v(*b))
                })
                .unwrap_or(r.start + r.len() / 2);
            lines[i] = r.start..cut;
            lines.insert(i + 1, cut..r.end);
        } else {
            i += 1;
        }
    }
    let stems: Vec<String> = w.iter().map(|w| stem(&norm(&w.text))).collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for l in &lines {
        for s in l.clone().map(|i| stems[i].as_str()).filter(|s| !is_stop(s)).collect::<HashSet<_>>() {
            *seen.entry(s).or_default() += 1;
        }
    }
    let mut often: HashMap<&str, usize> = HashMap::new();
    stems.iter().filter(|s| !is_stop(s)).for_each(|s| *often.entry(s).or_default() += 1);
    // A passage does not start with "um".
    for l in &mut lines {
        while l.len() > 2 && super::talk::is_filler(&w[l.start].text) {
            l.start += 1;
        }
    }
    let weight = |s: &str| {
        let (f, d) = (often.get(s).copied().unwrap_or(0) as f64, seen.get(s).copied().unwrap_or(1) as f64);
        if f < 1.5 { 0.3 } else { (1.0 + f).ln() * (1.0 + lines.len() as f64 / d).ln() }
    };
    let mean = |v: &[f32]| if v.is_empty() { 0.0 } else { v.iter().sum::<f32>() / v.len() as f32 };
    let voiced: Vec<f32> = h.level.iter().copied().filter(|l| *l > 0.004).collect();
    let usual = mean(&voiced).max(1e-5);
    let block = |a: f64, b: f64| {
        let n = h.level.len();
        &h.level[((a * 10.0).max(0.0) as usize).min(n)..((b * 10.0).max(0.0) as usize).min(n)]
    };
    let whole = (w[w.len() - 1].end - w[0].start).max(1.0);
    let usual_pace = w.len() as f64 / whole;

    let mut out: Vec<(Passage, [f32; 7])> = vec![];
    for a in 0..lines.len() {
        let first = lines[a].start;
        let start = w[first].start;
        let mut best: Option<(f32, Passage, [f32; 7])> = None;
        for b in a..lines.len() {
            let last = lines[b].end - 1;
            let end = w[last].end;
            let len = end - start;
            if len > max + 1e-6 {
                break;
            }
            if len < min {
                continue;
            }
            let run = first..last + 1;
            let mut why = vec![];
            // Opening words.
            let open: Vec<usize> = run.clone().take_while(|i| w[*i].start - start < 3.5).collect();
            let question = open.iter().any(|i| w[*i].text.contains('?')) || lines[a].clone().last().is_some_and(|i| w[i].text.contains('?'));
            let number = open.iter().any(|i| w[*i].text.chars().any(|c| c.is_ascii_digit()));
            let strong: Vec<&str> = open.iter().map(|i| w[*i].text.trim()).filter(|t| HOOKS.contains(&norm(t).as_str())).collect();
            let hook = (0.15 + 0.45 * question as u8 as f32 + 0.25 * number as u8 as f32 + 0.22 * strong.len().min(2) as f32).min(1.0);
            if question {
                why.push("opens with a question".to_string());
            } else if number {
                why.push("opens with a number".into());
            } else if let Some(s) = strong.first() {
                why.push(format!("opens strongly with '{}'", s.trim_matches([',', '.'])));
            }
            // Stands alone.
            let loose = LOOSE.contains(&norm(&w[first].text).as_str());
            let full = ends_sentence(&w[last].text);
            let rest = w.get(last + 1).map_or(2.0, |n| n.start - end);
            let alone = (0.55 - 0.35 * loose as u8 as f32 + 0.3 * full as u8 as f32 + 0.15 * (rest / 0.6).min(1.0) as f32).clamp(0.0, 1.0);
            if full {
                why.push("ends on a full sentence".into());
            }
            // Voice.
            let lv = block(start, end);
            let energy = if lv.is_empty() { 0.5 } else { (0.5 + (mean(lv) / usual - 1.0) * 1.2).clamp(0.0, 1.0) };
            if energy > 0.62 {
                why.push("louder than usual".into());
            }
            // Speed.
            let pace = run.len() as f64 / len.max(0.5);
            let fit = (1.0 - ((pace / (usual_pace * 1.15).max(0.5)) - 1.0).abs()).clamp(0.0, 1.0) as f32;
            // Main subjects.
            let mut keys: Vec<(&str, f64)> = run.clone().map(|i| stems[i].as_str()).filter(|s| !is_stop(s)).collect::<HashSet<_>>().into_iter().map(|s| (s, weight(s))).collect();
            keys.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
            let terms = keys.iter().take(6).map(|k| k.1).sum::<f64>() as f32 / 6.0;
            // Laughter or applause right after the words.
            let after = block(end + 0.1, (end + 1.6).min(w.get(last + 1).map_or(f64::MAX, |n| n.start)));
            let react = if after.len() >= 5 && mean(after) > usual * 0.7 { 1.0 } else { 0.0 };
            if react > 0.0 {
                why.push("the room reacts after it".into());
            }
            let cuts = h.shots.iter().filter(|s| s.start > start && s.start < end).count();
            let moving = h.shots.iter().filter(|s| s.end > start && s.start < end).map(|s| s.motion).fold(0.0, f32::max);
            let seen = (cuts as f32 / 4.0 + moving * 0.5).min(1.0);
            let f = [hook, alone, energy, fit, terms, react, seen];
            let rough = f.iter().zip(WEIGHTS).map(|(v, k)| v * k).sum::<f32>();
            if best.as_ref().is_none_or(|x| rough > x.0) {
                let said = |s: &str| run.clone().find(|i| stems[*i] == s).map_or_else(|| s.to_string(), |i| w[i].text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase());
                let top: Vec<String> = keys.iter().filter(|k| k.1 > 1.0).take(3).map(|k| said(k.0)).collect();
                if top.len() >= 2 {
                    why.push(format!("about {}", super::talk::list(&top)));
                }
                let p = Passage {
                    start,
                    end,
                    text: w[run.clone()].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "),
                    speaker: w[first].speaker.clone(),
                    score: 0.0,
                    reasons: why,
                    keys: keys.iter().take(12).map(|k| k.0.to_string()).collect(),
                };
                best = Some((rough, p, f));
            }
        }
        if let Some((_, p, f)) = best {
            out.push((p, f));
        }
    }
    let top = out.iter().map(|o| o.1[4]).fold(1e-3, f32::max);
    for (p, f) in &mut out {
        f[4] /= top;
        p.score = (f.iter().zip(WEIGHTS).map(|(v, k)| v * k).sum::<f32>() * 100.0).clamp(1.0, 99.0).round();
    }
    let mut v: Vec<Passage> = out.into_iter().map(|o| o.0).collect();
    v.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.start.total_cmp(&b.start)));
    v
}

/// The best passages that do not overlap and are not all about one thing.
pub(crate) fn choose(mut from: Vec<Passage>, count: usize) -> Vec<Passage> {
    let mut out: Vec<Passage> = vec![];
    from.truncate(2000);
    while out.len() < count {
        let best = from
            .iter()
            .enumerate()
            .filter(|(_, p)| out.iter().all(|o| (p.end.min(o.end) - p.start.max(o.start)).max(0.0) <= 0.1 * (p.end - p.start).min(o.end - o.start) && !same_line(p, o)))
            .map(|(i, p)| {
                let same = out.iter().map(|o| p.keys.intersection(&o.keys).count() as f32 / p.keys.len().min(o.keys.len()).max(1) as f32).fold(0.0, f32::max);
                (i, p.score - 18.0 * same)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((i, _)) => out.push(from.swap_remove(i)),
            None => break,
        }
    }
    out
}

/// Two takes of one line.
pub(crate) fn same_line(a: &Passage, b: &Passage) -> bool {
    let head = |p: &Passage| super::text::words_of(&p.text).into_iter().take(8).collect::<Vec<_>>();
    let (x, y) = (head(a), head(b));
    x.len().min(y.len()) >= 4 && super::text::similarity(&x, &y) >= 0.7
}

pub(crate) fn heard<'a>(m: &'a MediaItem, tools: &dyn Toolbox) -> Heard<'a> {
    Heard {
        words: m.transcript.as_ref().map_or(&[], |t| &t.words),
        level: tools.sound(m).map(|s| listen::blocks(&s, 0.1)).unwrap_or_default(),
        shots: m.analysis.as_ref().map_or(&[], |a| &a.shots),
    }
}

/// Good moments of footage without words, built around its best shots.
fn by_picture(shots: &[Shot], level: &[f32], total: f64, min: f64, max: f64) -> Vec<Passage> {
    let peak = level.iter().copied().fold(1e-5, f32::max);
    let whole = [Shot { start: 0.0, end: total, score: 0.3, ..Default::default() }];
    let shots = if shots.is_empty() { &whole[..] } else { shots };
    let mut out = vec![];
    for i in 0..shots.len() {
        let start = shots[i].start.max(0.0);
        let mut end = shots[i].end.min(total);
        let mut j = i;
        while end - start < min && j + 1 < shots.len() {
            j += 1;
            end = shots[j].end.min(total);
        }
        end = end.min(start + max);
        if end - start < min.min(total) - 0.05 {
            continue;
        }
        let run = &shots[i..=j];
        let mean = |f: &dyn Fn(&Shot) -> f32| run.iter().map(f).sum::<f32>() / run.len() as f32;
        let (score, motion) = (mean(&|s| s.score), mean(&|s| s.motion));
        let n = level.len();
        let loud = level[((start * 10.0) as usize).min(n)..((end * 10.0) as usize).min(n)].iter().copied().fold(0.0, f32::max) / peak;
        let faces = run.iter().any(|s| !s.faces.is_empty());
        let mut why = vec![];
        if score > 0.55 {
            why.push("sharp, well lit shots".to_string());
        }
        if motion > 0.45 {
            why.push("a lot of movement".into());
        }
        if faces {
            why.push("people in the picture".into());
        }
        if !level.is_empty() && loud > 0.8 {
            why.push("a loud moment".into());
        }
        let tags: Vec<String> = run.iter().flat_map(|s| s.tags.clone()).collect::<HashSet<_>>().into_iter().collect();
        out.push(Passage {
            start,
            end,
            text: String::new(),
            speaker: String::new(),
            score: ((0.5 * score + 0.2 * motion.min(1.0) + 0.2 * if level.is_empty() { 0.5 } else { loud } + 0.1 * faces as u8 as f32) * 100.0).clamp(1.0, 99.0).round(),
            reasons: why,
            keys: tags.into_iter().collect(),
        });
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.start.total_cmp(&b.start)));
    out
}

pub fn highlights(project: &Project, source: Id, count: usize, seconds: [f64; 2], tools: &dyn Toolbox) -> Result<Plan> {
    let mut d = Draft::new(project, "Find the best moments");
    if count == 0 {
        return Ok(d.finish("No clips were asked for."));
    }
    let (min, max) = (seconds[0].min(seconds[1]).max(0.5), seconds[0].max(seconds[1]).max(1.0));
    let settings = project.active().settings.clone();
    let rate = settings.rate;
    let media = project.media(source).cloned();
    let timeline = if media.is_none() { Some(super::kit::sequence(project, source).map_err(|_| AiError::Invalid("Choose a clip from the browser or a sequence.".into()))?) } else { None };
    let (name, total, found) = match (&media, &timeline) {
        (Some(m), _) => {
            if m.kind == MediaKind::Image {
                return Err(AiError::Invalid(format!("'{}' is a still picture. Choose a video or a sound.", m.name)));
            }
            let h = heard(m, tools);
            let mut v = passages(&h, min.min(m.info.duration), max);
            if v.is_empty() {
                if !has_words(m) && m.info.has_audio {
                    d.warn(format!("'{}' has no transcript, so moments are picked by picture and sound only. Transcribe it for better results.", m.name));
                }
                v = by_picture(h.shots, &h.level, m.info.duration, min.min(m.info.duration), max);
            }
            (m.name.clone(), m.info.duration, v)
        }
        (_, Some(s)) => {
            let r = s.settings.rate;
            let words: Vec<Word> = spoken_words(project, s).into_iter().map(|w| Word { text: w.text, start: w.start_seconds, end: w.end_seconds, confidence: w.confidence, speaker: w.speaker }).collect();
            let shots: Vec<Shot> = s
                .visible_tracks()
                .find(|t| !t.clips.is_empty())
                .map(|t| t.clips.iter().map(|c| Shot { start: r.seconds(c.start), end: r.seconds(c.end()), ..project_shot(project, c) }).collect())
                .unwrap_or_default();
            let total = r.seconds(s.duration());
            let h = Heard { words: &words, level: vec![], shots: &shots };
            let mut v = passages(&h, min.min(total), max);
            if v.is_empty() && total > 0.0 {
                v = by_picture(&shots, &[], total, min.min(total), max);
            }
            (s.name.clone(), total, v)
        }
        _ => unreachable!(),
    };
    let mut best = choose(found, count);
    best.retain(|p| p.end - p.start >= 1.0 / rate.fps());
    if best.is_empty() {
        return Ok(d.finish(format!("No moment between {} and {} was found in '{name}'.", clock(min), clock(max))));
    }
    if best.len() < count {
        d.warn(format!("Only {} found that {} not overlap.", plural(best.len(), "moment was", "moments were"), if best.len() == 1 { "does" } else { "do" }));
    }
    let spare: Vec<Id> = best.iter().map(|_| 0).collect();
    let mut made = spare;
    d.step(format!("Make {}", plural(best.len(), "sequence", "sequences")), "One for each moment, with the settings of the open sequence.", 1.0).required = true;
    for (i, p) in best.iter().enumerate() {
        let label = if p.text.is_empty() { format!("{name} at {}", clock(p.start)) } else { shorten(&p.text, 36) };
        made[i] = d.run(Command::AddSequence { name: format!("Clip {}: {label}", i + 1), settings: Some(settings.clone()) })?.first();
    }
    for (i, p) in best.iter().enumerate() {
        let s = d.sequence(made[i])?;
        let (vt, at) = (s.tracks_of(TrackKind::Video).next().map(|t| t.id), s.tracks_of(TrackKind::Audio).next().map(|t| t.id));
        // A little air around the words, without reaching the next ones.
        let (from, to) = ((p.start - 0.12).max(0.0), (p.end + 0.25).min(total));
        let why = if p.reasons.is_empty() { "The best part that fits this length.".to_string() } else { capital(&super::talk::list(&p.reasons)) + "." };
        let title = if p.text.is_empty() { format!("Clip {} from {} to {}", i + 1, clock(from), clock(to)) } else { format!("Clip {}: '{}'", i + 1, shorten(&p.text, 48)) };
        d.step(title, format!("Clip score {}. {why} {} long.", p.score, whole(to - from)), p.score / 100.0);
        match &media {
            Some(m) => {
                d.run(Command::AddMediaClip { media: m.id, video_track: vt.filter(|_| m.kind != MediaKind::Audio), audio_track: at.filter(|_| m.info.has_audio), start: 0, src_in: from, src_out: Some(to), placement: Placement::Overwrite })?;
            }
            None => {
                for t in [vt, at].into_iter().flatten() {
                    let clip = NewClip { src_in: from, duration: Some(rate.frames(to - from).max(1)), note: why.clone(), ..NewClip::new(Content::Sequence { sequence: source_id(project, source) }, 0) };
                    d.run(Command::AddClip { track: t, clip: Box::new(clip), placement: Placement::Overwrite })?;
                }
            }
        }
        d.run(Command::AddMarker { sequence: made[i], frame: 0, name: format!("Clip score {}", p.score), note: why, color: 2, duration: 0 })?;
    }
    let sum = best.iter().map(|p| p.end - p.start).sum::<f64>();
    Ok(d.finish(format!("{} from '{name}', {} in total. The score only compares moments inside this footage.", capital(&plural(best.len(), "clip", "clips")), clock(sum))))
}

fn source_id(p: &Project, id: Id) -> Id {
    if id == 0 { p.active_sequence } else { id }
}

fn project_shot(p: &Project, c: &Clip) -> Shot {
    match listen::source(p, c, false) {
        Some((m, offset)) => super::look::shot_at(m, c.src_in + offset + 0.05).cloned().unwrap_or_default(),
        None => Shot::default(),
    }
}
