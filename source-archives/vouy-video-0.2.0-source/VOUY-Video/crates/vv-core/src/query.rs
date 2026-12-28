use crate::captions::{self, LineRules};
use crate::edit::CaptionLine;
use crate::model::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Places the playhead and clip edges stick to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Start,
    Playhead,
    ClipEdge,
    Marker,
    Mark,
    /// The first or the last border of a scene.
    Scene,
    /// A beat of a music clip.
    Beat,
}

/// What things stick to while a person drags: clip edges, markers, marks, scene borders and the playhead, one for each frame.
/// Where a scene border meets a clip edge or a marker, that is the one named. `snap_points_in` has the beats of the music too.
pub fn snap_points(s: &Sequence, playhead: Option<i64>, except: &[Id]) -> Vec<(i64, SnapKind)> {
    points(s, playhead, except, vec![])
}

/// `snap_points` with the beats of the music clips, which give way to everything else at the same frame.
pub fn snap_points_in(p: &Project, s: &Sequence, playhead: Option<i64>, except: &[Id]) -> Vec<(i64, SnapKind)> {
    let except_set: HashSet<Id> = except.iter().copied().collect();
    let mut v = vec![];
    for (_, c) in s.tracks_of(TrackKind::Audio).flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|(_, c)| c.enabled && !except_set.contains(&c.id)) {
        v.extend(beats(p, s, c).into_iter().map(|f| (f, SnapKind::Beat)));
    }
    points(s, playhead, except, v)
}

fn points(s: &Sequence, playhead: Option<i64>, except: &[Id], beats: Vec<(i64, SnapKind)>) -> Vec<(i64, SnapKind)> {
    let except: HashSet<Id> = except.iter().copied().collect();
    let mut v = vec![(0, SnapKind::Start)];
    v.extend(playhead.map(|p| (p, SnapKind::Playhead)));
    v.extend(s.markers.iter().map(|m| (m.frame, SnapKind::Marker)));
    v.extend([s.mark_in, s.mark_out].into_iter().flatten().map(|m| (m, SnapKind::Mark)));
    for (_, c) in s.clips().filter(|(_, c)| !except.contains(&c.id)) {
        v.push((c.start, SnapKind::ClipEdge));
        v.push((c.end(), SnapKind::ClipEdge));
    }
    v.extend(s.scenes.iter().flat_map(|x| [x.start, x.end()]).map(|f| (f, SnapKind::Scene)));
    v.extend(beats);
    v.sort_by_key(|p| p.0);
    v.dedup_by_key(|p| p.0);
    v
}

/// From this on, the beat that was found in a sound is one. Speech and ambience stay under it.
const CLEAR_BEAT: f64 = 0.3;

/// The frames of the sequence at which the beats of a clip are heard. Empty for sound without a clear beat.
pub fn beats(p: &Project, s: &Sequence, c: &Clip) -> Vec<i64> {
    let Content::Media { media } = c.content else { return vec![] };
    let Some(a) = p.media(media).and_then(|m| m.analysis.as_ref()).filter(|a| !a.beats.is_empty() && a.beat_confidence.is_none_or(|x| x >= CLEAR_BEAT)) else { return vec![] };
    if c.speed.freeze {
        return vec![];
    }
    let map = c.time_map(s.settings.rate);
    let (x, y) = (map.at(0.0), map.at(c.duration as f64));
    let (from, to) = (x.min(y), x.max(y));
    let i = a.beats.partition_point(|b| *b < from);
    let heard = a.beats[i..].iter().take_while(|b| **b <= to);
    let frame = |sec: f64| -> f64 {
        if c.speed.ramp.as_ref().is_none_or(|r| r.keys.is_empty()) {
            return (sec - x) / (y - x) * c.duration as f64;
        }
        let (mut lo, mut hi) = (0.0, c.duration as f64);
        for _ in 0..32 {
            let m = (lo + hi) / 2.0;
            if (map.at(m) < sec) == (x < y) { lo = m } else { hi = m }
        }
        (lo + hi) / 2.0
    };
    if x == y { vec![] } else { heard.map(|b| c.start + frame(*b).round() as i64).filter(|f| *f < c.end()).collect() }
}

/// A clip that is not in step with one it is linked to.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct OutOfStep {
    pub clip: Id,
    /// The clip it is measured against: the picture when there is one.
    pub other: Id,
    /// How many frames `clip` comes later than `other`. Negative is earlier.
    pub frames: i64,
    pub track: Id,
    pub start: i64,
}

/// Linked clips of one source that show or play its moments at different times, in the order of the film.
pub fn out_of_step(s: &Sequence) -> Vec<OutOfStep> {
    let mut groups: HashMap<Id, Vec<(&Track, &Clip)>> = HashMap::new();
    for t in &s.tracks {
        for c in &t.clips {
            if let Some(l) = c.link {
                groups.entry(l).or_default().push((&**t, &**c));
            }
        }
    }
    let mut out = vec![];
    for g in groups.into_values().filter(|g| g.len() > 1) {
        let lead = g.iter().min_by_key(|(t, c)| (t.kind == TrackKind::Audio, c.start, c.id)).unwrap();
        for (t, c) in g.iter().filter(|(_, c)| c.id != lead.1.id) {
            if let Some(frames) = frames_apart(c, lead.1, s.settings.rate).filter(|n| *n != 0) {
                out.push(OutOfStep { clip: c.id, other: lead.1.id, frames, track: t.id, start: c.start });
            }
        }
    }
    out.sort_by_key(|r| (r.start, r.clip));
    out
}

/// How many frames `a` comes later than `b` when both play the same source. None when they cannot be compared: other
/// sources, other speeds, a frozen picture, or two parts of a source that have no moment in common and do not meet.
pub fn frames_apart(a: &Clip, b: &Clip, rate: crate::time::Rate) -> Option<i64> {
    let one = match (&a.content, &b.content) {
        (Content::Media { media: x }, Content::Media { media: y }) => x == y,
        (Content::Sequence { sequence: x }, Content::Sequence { sequence: y }) => x == y,
        (Content::Multicam { multicam: x, .. }, Content::Multicam { multicam: y, .. }) => x == y,
        _ => false,
    };
    if !one || a.speed.freeze || b.speed.freeze || a.speed.reverse != b.speed.reverse {
        return None;
    }
    let ramp = |c: &Clip| c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty());
    let per = rate.fps();
    let late = if !ramp(a) && !ramp(b) {
        if (a.speed.rate - b.speed.rate).abs() > 1e-6 {
            return None;
        }
        // Where the clips would begin if each showed its source from the first moment on.
        let zero = |c: &Clip| {
            let ends = if c.speed.reverse { c.src_in + rate.seconds(c.duration) * c.speed.rate } else { -c.src_in };
            c.start as f64 + ends * per / c.speed.rate
        };
        // Reversed clips play from their far end, so both count from the same end of the source. Half a frame of very slow
        // footage lasts many frames, and nobody sees or hears it.
        let d = zero(a) - zero(b);
        if d.abs() > 1.5 && d.abs() * a.speed.rate <= 0.5 { 0.0 } else { d }
    } else {
        let f = a.start.max(b.start);
        let (x, y) = (a.time_map(rate), b.time_map(rate));
        let (fx, fy) = ((f - a.start) as f64, (f - b.start) as f64);
        let (rx, ry) = (x.rate_at(fx + 1.0), y.rate_at(fy + 1.0));
        if (rx - ry).abs() > 0.02 * rx.abs().max(0.05) || rx.abs() < 1e-3 {
            return None;
        }
        (y.at(fy) - x.at(fx)) / rx * per
    };
    let n = if late.abs() <= 0.6 { 0 } else { late.round() as i64 };
    if n == 0 {
        return Some(0);
    }
    let meet = a.start < b.end() && b.start < a.end();
    let part = |c: &Clip| (c.src_in, c.src_in + c.source_span(rate));
    let ((a0, a1), (b0, b1)) = (part(a), part(b));
    (meet || a0 < b1 && b0 < a1).then_some(n)
}

/// The snap point nearest to any of `frames`, within `reach`. Returns the shift to apply and the point.
pub fn snap(points: &[(i64, SnapKind)], frames: &[i64], reach: i64) -> Option<(i64, (i64, SnapKind))> {
    frames
        .iter()
        .flat_map(|f| {
            let i = points.partition_point(|p| p.0 < *f);
            [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|i| points.get(i)).map(move |p| (p.0 - f, *p))
        })
        .filter(|(d, _)| d.abs() <= reach)
        .min_by_key(|(d, _)| d.abs())
}

/// Empty spaces before the last clip of a track.
pub fn gaps(t: &Track) -> Vec<(i64, i64)> {
    let mut at = 0;
    let mut v = vec![];
    for c in &t.clips {
        if c.start > at {
            v.push((at, c.start));
        }
        at = c.end();
    }
    v
}

/// The nearest edit before or after a frame, for jumping between cuts.
pub fn next_edit(s: &Sequence, frame: i64, forward: bool) -> i64 {
    let edges = s.clips().flat_map(|(_, c)| [c.start, c.end()]).chain(s.markers.iter().map(|m| m.frame)).chain([0]);
    if forward { edges.filter(|e| *e > frame).min().unwrap_or(s.duration()) } else { edges.filter(|e| *e < frame).max().unwrap_or(0) }
}

/// A transcript word where it is heard in a sequence.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SpokenWord {
    pub clip: Id,
    pub media: Id,
    /// Index in the transcript of the media item.
    pub index: usize,
    pub text: String,
    pub speaker: String,
    pub start: i64,
    pub end: i64,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub confidence: f32,
}

/// Every word heard in a sequence, in order. Reversed and frozen clips are left out.
pub fn spoken_words(p: &Project, s: &Sequence) -> Vec<SpokenWord> {
    let rate = s.settings.rate;
    let mut out = vec![];
    let mut seen = HashSet::new();
    for t in s.audible_tracks() {
        for c in &t.clips {
            if !c.enabled || c.speed.reverse || c.speed.freeze {
                continue;
            }
            let (media, offset) = match &c.content {
                Content::Media { media } => (*media, 0.0),
                Content::Multicam { multicam, angle } => match p.multicam(*multicam) {
                    Some(m) => match m.angles.get(m.audio_angle.unwrap_or(*angle)) {
                        Some(a) => (a.media, a.offset),
                        None => continue,
                    },
                    None => continue,
                },
                _ => continue,
            };
            let Some(tr) = p.media(media).and_then(|m| m.transcript.clone()) else { continue };
            let map = c.time_map(rate);
            let (a, b) = (map.at(0.0) + offset, map.at(c.duration as f64) + offset);
            let to_frame = |sec: f64| -> f64 {
                let (mut lo, mut hi) = (0.0, c.duration as f64);
                if c.speed.is_normal() {
                    return (sec - a) * rate.fps();
                }
                for _ in 0..32 {
                    let m = (lo + hi) / 2.0;
                    if map.at(m) + offset < sec { lo = m } else { hi = m }
                }
                (lo + hi) / 2.0
            };
            for (index, w) in tr.words.iter().enumerate() {
                let mid = (w.start + w.end) / 2.0;
                if mid < a || mid >= b || !seen.insert((media, index, c.start)) {
                    continue;
                }
                let f0 = to_frame(w.start.max(a)).max(0.0);
                let f1 = to_frame(w.end.min(b)).min(c.duration as f64).max(f0);
                let start = c.start + f0.round() as i64;
                out.push(SpokenWord {
                    clip: c.id,
                    media,
                    index,
                    text: w.text.clone(),
                    speaker: w.speaker.clone(),
                    start,
                    end: (c.start + f1.round() as i64).max(start + 1),
                    start_seconds: rate.seconds(c.start) + f0 / rate.fps(),
                    end_seconds: rate.seconds(c.start) + f1 / rate.fps(),
                    confidence: w.confidence,
                });
            }
        }
    }
    out.sort_by_key(|w| (w.start, w.end));
    out
}

/// Caption lines for everything spoken in a sequence.
pub fn caption_lines(p: &Project, s: &Sequence, rules: &LineRules) -> Vec<CaptionLine> {
    let words: Vec<Word> = spoken_words(p, s)
        .into_iter()
        .map(|w| Word { text: w.text, start: w.start_seconds, end: w.end_seconds, confidence: w.confidence, speaker: w.speaker })
        .collect();
    let rate = s.settings.rate;
    captions::lines(&words, rules)
        .into_iter()
        .map(|l| {
            let (start, end) = (rate.frames(l.start), rate.frames(l.end));
            CaptionLine {
                start,
                duration: (end - start).max(1),
                text: l.text(),
                words: l.words.iter().map(|w| Word { start: w.start - l.start, end: w.end - l.start, ..w.clone() }).collect(),
            }
        })
        .collect()
}

/// Joins frame ranges that touch or nearly touch.
pub fn merge_ranges(mut r: Vec<(i64, i64)>, join: i64) -> Vec<(i64, i64)> {
    r.retain(|(a, b)| b > a);
    r.sort();
    let mut out: Vec<(i64, i64)> = vec![];
    for (a, b) in r {
        match out.last_mut() {
            Some(l) if a <= l.1 + join => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Media ids that no clip uses.
pub fn unused_media(p: &Project) -> Vec<Id> {
    let mut used = HashSet::new();
    for (_, c) in p.sequences.iter().flat_map(|s| s.clips()) {
        match &c.content {
            Content::Media { media } => {
                used.insert(*media);
            }
            Content::Multicam { multicam, .. } => used.extend(p.multicam(*multicam).iter().flat_map(|m| m.angles.iter().map(|a| a.media))),
            _ => {}
        }
    }
    p.media.iter().map(|m| m.id).filter(|i| !used.contains(i)).collect()
}

/// Checks the rules every project must keep. An empty list means it is sound.
pub fn problems(p: &Project) -> Vec<String> {
    let mut v = faults(p);
    if !v.is_empty() {
        return v;
    }
    for s in &p.sequences {
        for (_, c) in s.clips().filter(|(_, c)| !c.speed.freeze) {
            let Some(total) = p.source_duration(&c.content) else { continue };
            if c.src_in < -0.05 || reads_past(c, total, s.settings.rate) {
                let last = c.src_in + c.source_span(s.settings.rate);
                v.push(format!("clip {} reads {:.3} to {last:.3} of a {total:.3} second source", c.id, c.src_in));
            }
        }
    }
    v
}

/// Whether a clip ends after its source, which is `total` seconds long. Lengths are whole frames, so it may pass the end by a
/// part of one, and that is more of the source at a high speed.
pub(crate) fn reads_past(c: &Clip, total: f64, rate: crate::time::Rate) -> bool {
    if c.duration < 2 {
        return false;
    }
    let over = c.src_in + c.source_span(rate) - total;
    over > (1.0 / rate.fps()).max(0.1) && over > c.time_map(rate).rate_at(if c.speed.reverse { 0.0 } else { (c.duration - 1) as f64 }).abs() / rate.fps()
}

/// An item that leads back to itself.
fn looped(next: &BTreeMap<Id, Vec<Id>>) -> Option<Id> {
    let mut done = HashSet::new();
    for start in next.keys().filter(|id| !done.contains(*id)).copied().collect::<Vec<_>>() {
        let (mut path, mut open) = (vec![(start, 0)], HashSet::from([start]));
        while let Some((id, i)) = path.last_mut() {
            let id = *id;
            *i += 1;
            match next.get(&id).filter(|_| !done.contains(&id)).and_then(|v| v.get(*i - 1)) {
                Some(c) if done.contains(c) => {}
                Some(c) if !open.insert(*c) => return Some(*c),
                Some(c) => path.push((*c, 0)),
                None => {
                    done.insert(id);
                    open.remove(&id);
                    path.pop();
                }
            }
        }
    }
    None
}

/// Damage that no edit can cause and that makes a project unusable. Clips that read past their source are not in it: that happens
/// when a file is replaced by a shorter one or a nested sequence gets shorter, and the clip shows nothing there.
pub fn faults(p: &Project) -> Vec<String> {
    let mut v = vec![];
    if p.next_id > 1 << 53 {
        v.push(format!("the next id {} is outside the id range", p.next_id));
    }
    let mut ids: BTreeMap<Id, &'static str> = BTreeMap::new();
    let mut add = |id: Id, what: &'static str, v: &mut Vec<String>| {
        if id == 0 || id >= p.next_id {
            v.push(format!("{what} {id} is outside the id range"));
        }
        if let Some(o) = ids.insert(id, what) {
            v.push(format!("id {id} is used by a {o} and a {what}"));
        }
    };
    p.media.iter().for_each(|m| add(m.id, "media item", &mut v));
    p.bins.iter().for_each(|m| add(m.id, "bin", &mut v));
    p.multicams.iter().for_each(|m| add(m.id, "multicam", &mut v));
    p.papers.iter().flat_map(|x| x.ids()).for_each(|id| add(id, "paper", &mut v));
    if p.sequence(p.active_sequence).is_none() {
        v.push("the active sequence does not exist".into());
    }
    if let Some(id) = looped(&p.sequences.iter().map(|s| (s.id, s.nested().collect())).collect()) {
        v.push(format!("sequence {id} contains itself"));
    }
    if let Some(id) = looped(&p.bins.iter().map(|b| (b.id, b.parent.into_iter().collect())).collect()) {
        v.push(format!("bin {id} lies in itself"));
    }
    for s in &p.sequences {
        add(s.id, "sequence", &mut v);
        s.chapters.iter().for_each(|c| add(c.id, "chapter", &mut v));
        s.scenes.iter().for_each(|x| add(x.id, "scene", &mut v));
        s.notes.iter().for_each(|x| add(x.id, "note", &mut v));
        if s.scenes.iter().any(|x| x.duration < 1 || x.start < 0) || s.scenes.windows(2).any(|w| w[0].end() > w[1].start) {
            v.push(format!("the scenes of sequence '{}' overlap or are out of order", s.name));
        }
        let runs = s.scenes.iter().enumerate().filter(|(i, x)| x.chapter.is_some() && (*i == 0 || s.scenes[i - 1].chapter != x.chapter)).count();
        if runs != s.chapters.len() || s.scenes.iter().any(|x| x.chapter.is_some_and(|c| s.chapter(c).is_none())) {
            v.push(format!("a chapter of sequence '{}' is not one run of scenes", s.name));
        }
        if let Err(e) = crate::ops::check_settings(&s.settings) {
            v.push(format!("sequence {} cannot be used: {e}", s.id));
        }
        if let Some(id) = looped(&s.clips().map(|(_, c)| (c.id, c.parent.into_iter().collect())).collect()) {
            v.push(format!("clip {id} follows itself"));
        }
        for t in &s.tracks {
            add(t.id, "track", &mut v);
            let mut end = 0;
            for c in &t.clips {
                add(c.id, "clip", &mut v);
                if c.duration < 1 {
                    v.push(format!("clip {} has length {}", c.id, c.duration));
                }
                if c.start < end {
                    v.push(format!("clip {} overlaps the one before it on '{}'", c.id, t.name));
                }
                if c.end() > MAX_FRAMES || c.speed.ramp.is_some() && c.duration > MAX_CURVE_FRAMES {
                    v.push(format!("clip {} is too long", c.id));
                }
                if !crate::ops::in_reach(c.src_in) || crate::ops::check_speed(&c.speed).is_err() {
                    v.push(format!("clip {} has a bad source time", c.id));
                }
                end = c.end();
                match &c.content {
                    Content::Media { media } if p.media(*media).is_none() => v.push(format!("clip {} uses missing media {media}", c.id)),
                    Content::Sequence { sequence } if p.sequence(*sequence).is_none() => v.push(format!("clip {} uses missing sequence {sequence}", c.id)),
                    Content::Multicam { multicam, .. } if p.multicam(*multicam).is_none() => v.push(format!("clip {} uses missing multicam {multicam}", c.id)),
                    _ => {}
                }
                c.effects.iter().chain(&c.audio.effects).for_each(|e| add(e.id, "effect", &mut v));
                c.masks.iter().for_each(|e| add(e.id, "mask", &mut v));
            }
            for x in &t.transitions {
                add(x.id, "transition", &mut v);
                if t.transition_span(x).is_none() {
                    v.push(format!("transition {} is not on a cut", x.id));
                }
            }
        }
    }
    v
}
