//! What the planners know about sound: beats, speech, silence, what a clip is for and how loud things are.

use crate::{Toolbox, speech};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use vv_audio::analysis::{self, SilenceRules};
use vv_core::query::{merge_ranges, spoken_words};
use vv_core::*;

pub(crate) const RATE: u32 = 16000;

/// Beats of a piece of music, in seconds of the file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Grid {
    pub bpm: f64,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
    pub sections: Vec<f64>,
    /// Loudness from 0 to 1 every half second.
    pub energy: Vec<f32>,
    /// A steady beat was found.
    pub steady: bool,
    pub seconds: f64,
}

pub(crate) const ENERGY_STEP: f64 = 0.5;

impl Grid {
    pub fn energy_at(&self, seconds: f64) -> f32 {
        if self.energy.is_empty() {
            return 0.5;
        }
        self.energy[((seconds / ENERGY_STEP).max(0.0) as usize).min(self.energy.len() - 1)]
    }

    /// The same grid when the file starts playing at `from` and is placed at `at`, for `seconds`.
    pub fn placed(&self, from: f64, at: f64, seconds: f64) -> Grid {
        let f = |v: &[f64]| v.iter().map(|b| b - from + at).filter(|b| *b >= at - 1e-6 && *b < at + seconds + 1e-6).collect::<Vec<_>>();
        let steps = (seconds / ENERGY_STEP).ceil().max(0.0) as usize;
        Grid {
            bpm: self.bpm,
            beats: f(&self.beats),
            downbeats: f(&self.downbeats),
            sections: f(&self.sections),
            energy: if self.energy.is_empty() { vec![] } else { (0..steps).map(|i| self.energy_at(from + i as f64 * ENERGY_STEP)).collect() },
            steady: self.steady,
            seconds,
        }
    }

    /// The moment where the music lifts most, such as a drop.
    pub fn lift(&self) -> Option<f64> {
        let mean = |a: f64, b: f64| {
            let (i, j) = ((a / ENERGY_STEP).max(0.0) as usize, (b / ENERGY_STEP).max(0.0) as usize);
            let s = &self.energy[i.min(self.energy.len())..j.min(self.energy.len())];
            if s.is_empty() { 0.0 } else { s.iter().sum::<f32>() / s.len() as f32 }
        };
        if self.energy.len() < 24 {
            return None;
        }
        let spots: Vec<f64> = if self.sections.is_empty() { self.downbeats.clone() } else { self.sections.clone() };
        spots
            .into_iter()
            .filter(|s| *s > 6.0 && *s < self.seconds - 6.0)
            .map(|s| (s, mean(s, s + 8.0) - mean(s - 8.0, s)))
            .filter(|(_, d)| *d > 0.06)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(s, _)| s)
    }
}

/// Root mean square of blocks of `step` seconds.
pub(crate) fn blocks(mono: &[f32], step: f64) -> Vec<f32> {
    let n = ((step * RATE as f64) as usize).max(1);
    mono.chunks(n).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect()
}

/// Finds the beats of a music file from its analysis or its sound.
pub(crate) fn grid(item: &MediaItem, tools: &dyn Toolbox) -> Grid {
    let mono = tools.sound(item).unwrap_or_default();
    let found = if mono.is_empty() { Default::default() } else { analysis::beats(&mono, RATE) };
    let known = item.analysis.as_deref().filter(|a| a.beats.len() >= 4);
    let (beats, bpm) = match known {
        Some(a) => (a.beats.clone(), a.bpm.unwrap_or(0.0)),
        None => (found.beats.clone(), found.bpm),
    };
    let period = median(beats.windows(2).map(|w| w[1] - w[0]).collect());
    let steady = beats.len() >= 8 && period > 0.15 && {
        let off = beats.windows(2).filter(|w| (w[1] - w[0] - period).abs() > period * 0.2).count();
        off * 4 < beats.len()
    } && (known.is_some() || found.confidence >= 0.2);
    let downbeats = if known.is_none() && found.downbeats.len() >= 2 {
        found.downbeats.clone()
    } else {
        // Keep the beats we trust and take only the phase of the bar from the sound.
        let near = |b: f64| found.downbeats.iter().any(|d| (d - b).abs() < period * 0.25);
        let phase = (0..4usize).max_by_key(|p| (beats.iter().skip(*p).step_by(4).filter(|b| near(**b)).count(), 4 - p)).unwrap_or(0);
        beats.iter().skip(phase).step_by(4).copied().collect()
    };
    let mut energy = blocks(&mono, ENERGY_STEP);
    // Smooth over two seconds so that a single hit does not count as a loud part.
    let raw = energy.clone();
    for (i, e) in energy.iter_mut().enumerate() {
        let s = &raw[i.saturating_sub(2)..(i + 3).min(raw.len())];
        *e = s.iter().sum::<f32>() / s.len() as f32;
    }
    let top = energy.iter().copied().fold(0.0, f32::max);
    if top > 0.0 {
        energy.iter_mut().for_each(|e| *e = (*e / top).sqrt());
    }
    let seconds = if item.info.duration > 0.0 { item.info.duration } else { mono.len() as f64 / RATE as f64 };
    Grid { bpm: if bpm > 0.0 { bpm } else if period > 0.0 { 60.0 / period } else { 0.0 }, beats, downbeats, sections: found.sections, energy, steady, seconds }
}

/// The grid of music that is known by its score only: beats and bars as they were written, loudness as it was asked for.
pub(crate) fn grid_of_score(item: &MediaItem, asked: &[f32]) -> Grid {
    let seconds = item.info.duration;
    let (beats, mut downbeats, bpm) = item.analysis.as_deref().map_or((vec![], vec![], 0.0), |a| (a.beats.clone(), a.downbeats.clone(), a.bpm.unwrap_or(0.0)));
    if downbeats.len() < 2 {
        downbeats = beats.iter().step_by(4).copied().collect();
    }
    let steps = (seconds / ENERGY_STEP).ceil().max(0.0) as usize;
    let energy = if asked.is_empty() { vec![] } else { (0..steps).map(|i| asked[(((i as f64 + 0.5) / steps as f64) * asked.len() as f64) as usize % asked.len()]).collect() };
    Grid { bpm, steady: beats.len() >= 8, beats, downbeats, sections: vec![], energy, seconds }
}

pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Music,
    Voice,
    Effect,
    Natural,
}

/// The media behind a clip and the seconds to add to the clip's source time.
pub(crate) fn source<'a>(p: &'a Project, c: &Clip, sound: bool) -> Option<(&'a std::sync::Arc<MediaItem>, f64)> {
    match &c.content {
        Content::Media { media } => p.media(*media).map(|m| (m, 0.0)),
        Content::Multicam { multicam, angle } => {
            let m = p.multicam(*multicam)?;
            let a = m.angles.get(if sound { m.audio_angle.unwrap_or(*angle) } else { *angle })?;
            p.media(a.media).map(|x| (x, a.offset))
        }
        _ => None,
    }
}

fn hints(text: &str, role: Role) -> bool {
    let list: &[&str] = match role {
        Role::Music => &["music", "song", "soundtrack", "score", "instrumental", "lofi", "bgm", "theme"],
        Role::Effect => &["sfx", "whoosh", "effect", "effects", "ambience", "ambient", "riser", "impact", "atmosphere", "foley", "sound"],
        Role::Voice => &["voice", "voiceover", "narration", "narrator", "speech", "dialogue", "dialog", "interview", "vo", "podcast"],
        Role::Natural => &["natural"],
    };
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| list.contains(&w))
}

pub(crate) fn has_words(m: &MediaItem) -> bool {
    m.transcript.as_ref().is_some_and(|t| t.words.iter().any(|w| !w.text.trim().is_empty()))
}

/// What a sound clip is for, from its transcript, names, tags and length.
pub(crate) fn role(p: &Project, t: &Track, c: &Clip) -> Role {
    source(p, c, true).map_or(Role::Natural, |(m, _)| role_of(m, &c.name, &t.name))
}

pub(crate) fn role_of(m: &MediaItem, clip: &str, track: &str) -> Role {
    if has_words(m) {
        return Role::Voice;
    }
    if m.kind != MediaKind::Audio {
        return Role::Natural;
    }
    let text = format!("{} {} {clip} {}", m.name, m.tags.join(" "), m.path.rsplit(['/', '\\']).nth(1).unwrap_or(""));
    for place in [text.as_str(), track] {
        if let Some(r) = [Role::Voice, Role::Music, Role::Effect].into_iter().find(|r| hints(place, *r)) {
            return r;
        }
    }
    let beat = m.analysis.as_ref().is_some_and(|a| a.bpm.is_some() || a.beats.len() > 16);
    if beat || m.info.duration >= 45.0 {
        Role::Music
    } else if m.info.duration < 8.0 {
        Role::Effect
    } else {
        Role::Natural
    }
}

/// Clips heard as music.
pub(crate) fn music_clips(p: &Project, s: &Sequence) -> Vec<(Id, std::sync::Arc<Clip>)> {
    s.audible_tracks().flat_map(|t| t.clips.iter().filter(|c| c.enabled && role(p, t, c) == Role::Music).map(|c| (t.id, c.clone()))).collect()
}

/// Maps source seconds to sequence frames, kept inside the clip. Empty for reversed and frozen clips.
pub(crate) fn on_timeline(c: &Clip, rate: Rate, offset: f64, spans: &[[f64; 2]]) -> Vec<(f64, f64)> {
    if c.speed.freeze || c.speed.reverse || spans.is_empty() {
        return vec![];
    }
    let map = c.time_map(rate);
    let (a, b) = (map.at(0.0) + offset, map.at(c.duration as f64) + offset);
    let normal = c.speed.is_normal();
    let frame = |sec: f64| {
        if normal {
            return (sec - a) * rate.fps();
        }
        let (mut lo, mut hi) = (0.0, c.duration as f64);
        for _ in 0..40 {
            let m = (lo + hi) / 2.0;
            if map.at(m) + offset < sec { lo = m } else { hi = m }
        }
        (lo + hi) / 2.0
    };
    spans.iter().filter(|s| s[1] > a && s[0] < b && s[1] > s[0]).map(|s| (c.start as f64 + frame(s[0].max(a)).max(0.0), c.start as f64 + frame(s[1].min(b)).min(c.duration as f64))).collect()
}

/// Beats of the music on the timeline, in sequence seconds.
pub(crate) fn timeline_grid(p: &Project, s: &Sequence, tools: &dyn Toolbox) -> Option<Grid> {
    let rate = s.settings.rate;
    let mut out: Option<Grid> = None;
    let mut seen: Vec<(Id, Grid)> = vec![];
    for (_, c) in music_clips(p, s) {
        let Some((m, offset)) = source(p, &c, true) else { continue };
        if !seen.iter().any(|(id, _)| *id == m.id) {
            seen.push((m.id, grid(m, tools)));
        }
        let g = &seen.iter().find(|(id, _)| *id == m.id).unwrap().1;
        let put = |v: &[f64]| on_timeline(&c, rate, offset, &v.iter().map(|b| [*b, b + 1e-3]).collect::<Vec<_>>()).into_iter().map(|f| f.0 / rate.fps()).collect::<Vec<_>>();
        let here = Grid { beats: put(&g.beats), downbeats: put(&g.downbeats), sections: put(&g.sections), energy: vec![], bpm: g.bpm, steady: g.steady, seconds: rate.seconds(s.duration()) };
        let o = out.get_or_insert_with(|| Grid { steady: true, ..Default::default() });
        o.beats.extend(here.beats);
        o.downbeats.extend(here.downbeats);
        o.sections.extend(here.sections);
        o.steady &= here.steady;
        o.bpm = if o.bpm > 0.0 { o.bpm } else { here.bpm };
        o.seconds = here.seconds;
    }
    let mut g = out?;
    for v in [&mut g.beats, &mut g.downbeats, &mut g.sections] {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    }
    Some(g)
}

/// Quiet parts of a file in seconds. Uses what is already known when the rules are the usual ones.
pub(crate) fn silences(m: &MediaItem, rules: &SilenceRules, tools: &dyn Toolbox) -> Option<Vec<[f64; 2]>> {
    let known = m.analysis.as_ref().map(|a| a.silences.clone()).filter(|s| !s.is_empty());
    if *rules == SilenceRules::default() && known.is_some() {
        return known;
    }
    let found = heard(m, &format!("silences {rules:?}"), tools, &|mono| analysis::silences(mono, RATE, rules));
    found.or_else(|| Some(known?.into_iter().filter(|s| s[1] - s[0] >= rules.min_silence).collect()))
}

/// Parts with speech or silence in files that somebody listened to. Finding speech takes a second for two minutes of sound, and several planners ask.
static HEARD: Mutex<Vec<(String, Vec<[f64; 2]>)>> = Mutex::new(vec![]);

/// A name for what is in a file now.
fn stamp(m: &MediaItem) -> Option<String> {
    let i = std::fs::metadata(&m.path).ok()?;
    Some(format!("{} {} {:?}", m.path, i.len(), i.modified().ok()?))
}

/// What `find` says about the sound of a file, from memory when it is known. `None` when the file cannot be heard.
fn heard(m: &MediaItem, what: &str, tools: &dyn Toolbox, find: &dyn Fn(&[f32]) -> Vec<[f64; 2]>) -> Option<Vec<[f64; 2]>> {
    let key = stamp(m).map(|k| format!("{k} {what}"));
    if let Some(v) = key.as_ref().and_then(|k| HEARD.lock().iter().find(|h| h.0 == *k).map(|h| h.1.clone())) {
        return Some(v);
    }
    let found = match tools.heard(m, what) {
        Some(f) => f,
        None => {
            let mono = tools.sound(m).ok().filter(|s| !s.is_empty())?;
            let found = find(&mono);
            tools.keep_heard(m, what, &found);
            found
        }
    };
    if let Some(k) = key {
        let mut h = HEARD.lock();
        h.retain(|x| x.0 != k);
        h.push((k, found.clone()));
        if h.len() > 256 {
            h.remove(0);
        }
    }
    Some(found)
}

/// Listens to files side by side, so that [`speech`] knows them.
pub(crate) fn hear_speech(files: &[&MediaItem], tools: &dyn Toolbox) {
    let files: Vec<&MediaItem> = files.iter().filter(|m| !has_words(m)).copied().collect();
    side_by_side(&files, tools, &|m| drop(speech(m, tools)));
}

/// Listens to files side by side, so that [`silences`] knows them.
pub(crate) fn hear_silences(files: &[&MediaItem], rules: &SilenceRules, tools: &dyn Toolbox) {
    side_by_side(files, tools, &|m| drop(silences(m, rules, tools)));
}

/// Runs `each` for files that can be remembered, on as many threads as there is room for.
fn side_by_side(files: &[&MediaItem], tools: &dyn Toolbox, each: &(dyn Fn(&MediaItem) + Sync)) {
    let files: Vec<&MediaItem> = files.iter().filter(|m| stamp(m).is_some()).copied().collect();
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some(m) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            each(m);
        }
    };
    std::thread::scope(|s| {
        for _ in 1..tools.hands().clamp(1, 8).min(files.len().max(1)) {
            s.spawn(work);
        }
        work();
    });
}

/// Parts of a file with speech, from its transcript or its sound.
pub(crate) fn speech(m: &MediaItem, tools: &dyn Toolbox) -> Vec<[f64; 2]> {
    if let Some(t) = m.transcript.as_ref().filter(|_| has_words(m)) {
        let mut out: Vec<[f64; 2]> = vec![];
        for w in t.words.iter().filter(|w| w.end > w.start) {
            match out.last_mut() {
                Some(l) if w.start - l[1] < 0.4 => l[1] = l[1].max(w.end),
                _ => out.push([w.start, w.end]),
            }
        }
        return out;
    }
    if !m.info.has_audio {
        return vec![];
    }
    heard(m, "speech", tools, &speech::detect).unwrap_or_default()
}

/// Where somebody talks on the timeline, in frames, joined over short pauses.
pub(crate) fn talking(p: &Project, s: &Sequence, tools: &dyn Toolbox, join: f64) -> Vec<(i64, i64)> {
    let rate = s.settings.rate;
    let mut out: Vec<(i64, i64)> = spoken_words(p, s).into_iter().map(|w| (w.start, w.end)).collect();
    let clips = s.audible_tracks().flat_map(|t| t.clips.iter().filter(|c| c.enabled).map(move |c| (t, c)));
    let clips: Vec<_> = clips.filter(|(t, c)| !matches!(role(p, t, c), Role::Music | Role::Effect)).filter_map(|(_, c)| Some((c, source(p, c, true).filter(|(m, _)| !has_words(m))?))).collect();
    let mut files: Vec<&MediaItem> = vec![];
    for (_, (m, _)) in &clips {
        if !files.iter().any(|f| f.id == m.id) {
            files.push(m);
        }
    }
    hear_speech(&files, tools);
    let seen: Vec<(Id, Vec<[f64; 2]>)> = files.iter().map(|m| (m.id, speech(m, tools))).collect();
    for (c, (m, offset)) in &clips {
        let spans = &seen.iter().find(|(id, _)| *id == m.id).unwrap().1;
        out.extend(on_timeline(c, rate, *offset, spans).into_iter().map(|(a, b)| (a.floor() as i64, b.ceil() as i64)));
    }
    merge_ranges(out, rate.frames(join))
}

/// The mix: loudness in LUFS, and moments where the peaks go over full scale.
pub(crate) struct Mix {
    pub lufs: Option<f64>,
    pub over: Vec<(i64, f64)>,
    /// Sources recorded too loud, with the first sequence frame where that is heard.
    pub flat: Vec<(Id, i64)>,
}

const MIX_STEP: f64 = 0.1;

/// Listens to the finished mix. Without a mixer it adds up block levels of every clip with its volume, which is close enough to plan with.
pub(crate) fn mix(p: &Project, s: &Sequence, tools: &dyn Toolbox) -> Mix {
    let rate = s.settings.rate;
    let fps = rate.fps();
    let total = (rate.seconds(s.duration()) / MIX_STEP).ceil() as usize;
    let mut power = vec![0f64; total.min(4 * 36_000 * 10)];
    let mut peaks = vec![0f64; power.len()];
    let mut flat = vec![];
    let mut seen: Vec<(Id, Vec<f32>, Vec<f32>, Vec<f64>)> = vec![];
    let db = |v: f64| 10f64.powf(v / 20.0);
    let level = |m: &ParamMap, f: f64| m.get("volume").map_or(0.0, |q| q.at(f, fps).num());
    for t in s.audible_tracks() {
        for c in t.clips.iter().filter(|c| c.enabled) {
            let Some((m, offset)) = source(p, c, true) else { continue };
            if !seen.iter().any(|x| x.0 == m.id) {
                let mono = tools.sound(m).unwrap_or_default();
                let n = (MIX_STEP * RATE as f64) as usize;
                let top = mono.chunks(n).map(|b| b.iter().fold(0f32, |a, v| a.max(v.abs()))).collect();
                let mut clipped = vec![];
                let mut run = 0;
                for (i, v) in mono.iter().enumerate() {
                    run = if v.abs() >= 0.985 { run + 1 } else { 0 };
                    if run == 4 {
                        clipped.push(i as f64 / RATE as f64);
                    }
                }
                seen.push((m.id, blocks(&mono, MIX_STEP), top, clipped));
            }
            let (_, rms, top, clipped) = seen.iter().find(|x| x.0 == m.id).unwrap();
            if rms.is_empty() {
                continue;
            }
            let map = c.time_map(rate);
            if clipped.len() > 3
                && !flat.iter().any(|(id, _)| *id == m.id)
                && let Some(f) = on_timeline(c, rate, offset, &clipped.iter().map(|b| [*b, b + 1e-3]).collect::<Vec<_>>()).first()
            {
                flat.push((m.id, f.0 as i64));
            }
            let (fade_in, fade_out) = (c.audio.params.get("fade_in").map_or(0.0, |q| q.value.num()), c.audio.params.get("fade_out").map_or(0.0, |q| q.value.num()));
            let (a, b) = ((rate.seconds(c.start) / MIX_STEP) as usize, (rate.seconds(c.end()) / MIX_STEP).ceil() as usize);
            for i in a..b.min(power.len()) {
                let at = ((i as f64 + 0.5) * MIX_STEP * fps - c.start as f64).clamp(0.0, c.duration as f64);
                let src = ((map.at(at) + offset) / MIX_STEP).max(0.0) as usize;
                let (Some(r), Some(k)) = (rms.get(src), top.get(src)) else { continue };
                let mut g = db(level(&c.audio.params, at) + level(&t.channel.params, at + c.start as f64));
                if fade_in > 0.0 {
                    g *= (at / fade_in).min(1.0);
                }
                if fade_out > 0.0 {
                    g *= ((c.duration as f64 - at) / fade_out).clamp(0.0, 1.0);
                }
                power[i] += (*r as f64 * g).powi(2);
                peaks[i] += *k as f64 * g;
            }
        }
    }
    let master = |i: usize| db(level(&s.master.params, i as f64 * MIX_STEP * fps));
    let lift: f64 = s.master.effects.iter().filter(|e| e.enabled && matches!(e.kind.as_str(), "loudness" | "limiter")).map(|e| e.params.get("gain").map_or(0.0, |g| g.value.num())).sum();
    let limited = s.master.effects.iter().any(|e| e.enabled && e.kind == "limiter");
    let gain = db(lift);
    // 0.4 s windows with the gates of BS.1770. Mono at full level counts for both channels.
    let win: Vec<f64> = (0..power.len().saturating_sub(3)).map(|i| (0..4).map(|k| power[i + k] * (master(i + k) * gain).powi(2)).sum::<f64>() / 4.0 * 2.0).collect();
    let lufs = |x: f64| -0.691 + 10.0 * x.max(1e-12).log10();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let loud: Vec<f64> = win.iter().copied().filter(|x| lufs(*x) > -70.0).collect();
    let gate = lufs(mean(&loud)) - 10.0;
    let kept: Vec<f64> = loud.iter().copied().filter(|x| lufs(*x) > gate).collect();
    let mut over: Vec<(i64, f64)> = vec![];
    if !limited {
        for (i, k) in peaks.iter().enumerate() {
            let v = k * master(i) * gain;
            if v > 1.12 {
                let f = rate.frames(i as f64 * MIX_STEP);
                match over.last_mut() {
                    Some(o) if f - o.0 < rate.frames(2.0) => o.1 = o.1.max(v),
                    _ => over.push((f, v)),
                }
            }
        }
    }
    let mut meter = vv_audio::loudness::Meter::new(s.settings.sample_rate);
    let mut at = 0i64;
    let mut loud = vec![];
    let real = tools.hear(p, s.id, &mut |b| {
        meter.push(b);
        for (i, x) in b.chunks(256).enumerate() {
            let v = x.iter().fold(0f32, |a, v| a.max(v.abs())) as f64;
            if v > 1.06 {
                loud.push((rate.frames((at + i as i64 * 128) as f64 / s.settings.sample_rate as f64), v));
            }
        }
        at += b.len() as i64 / 2;
    });
    if !real {
        return Mix { lufs: (!kept.is_empty()).then(|| lufs(mean(&kept))), over, flat };
    }
    over.clear();
    for (f, v) in loud {
        match over.last_mut() {
            Some(o) if f - o.0 < rate.frames(2.0) => o.1 = o.1.max(v),
            _ => over.push((f, v)),
        }
    }
    let l = meter.result().integrated;
    Mix { lufs: (l.is_finite() && l > -69.0).then_some(l), over, flat }
}
