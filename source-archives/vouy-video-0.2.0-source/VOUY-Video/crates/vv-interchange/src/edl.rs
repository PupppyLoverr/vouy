//! CMX3600 edit decision lists.

use crate::builder::{Builder, Source, link_pairs, media_drop, media_reel, media_start, write_timecode};
use crate::notes::{self, Notes, count, name_of};
use crate::path;
use crate::rat::Rat;
use crate::{InterchangeError, Report, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use vv_core::*;

const FORMAT: &str = "EDL";

/// A stretch of one clip that ends up in the list.
struct Seg<'a> {
    c: &'a Clip,
    start: i64,
    end: i64,
}

/// Source range at sequence rate, in frames, and the speed.
struct Range {
    from: i64,
    to: i64,
    speed: f64,
    freeze: bool,
    /// Whether the timecode of the source drops numbers.
    drop: bool,
}

struct Ctx<'a> {
    p: &'a Project,
    rate: Rate,
    base: i64,
    reels: HashMap<Id, String>,
    used: HashSet<String>,
    rounded: bool,
}

impl Ctx<'_> {
    fn tc(&self, f: i64) -> String {
        self.rate.timecode(f.max(0))
    }

    fn source_tc(&self, f: i64, drop: bool) -> String {
        write_timecode(f.max(0), self.rate, drop)
    }

    fn media(&self, c: &Clip) -> Option<(Id, f64)> {
        match &c.content {
            Content::Media { media } => Some((*media, 0.0)),
            Content::Multicam { multicam, angle } => self.p.multicam(*multicam)?.angles.get(*angle).map(|a| (a.media, a.offset)),
            _ => None,
        }
    }

    fn reel(&mut self, c: &Clip) -> String {
        let (id, name) = match (self.media(c).and_then(|(m, _)| self.p.media(m)), &c.content) {
            (Some(m), _) => {
                let own: String = media_reel(m).unwrap_or("").chars().filter(char::is_ascii_graphic).take(32).collect();
                if !own.is_empty() {
                    self.reels.insert(m.id, own.clone());
                    return own;
                }
                (m.id, path::stem(if m.path.is_empty() { &m.name } else { &m.path }).to_string())
            }
            (_, Content::Sequence { sequence }) => (*sequence, self.p.sequence(*sequence).map(|s| s.name.clone()).unwrap_or_default()),
            _ => return "AX".into(),
        };
        if let Some(r) = self.reels.get(&id) {
            return r.clone();
        }
        let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(8).collect::<String>().to_uppercase();
        let clean = if clean.is_empty() || ["BL", "AX", "BLACK"].contains(&clean.as_str()) { format!("R{clean}") } else { clean };
        let mut reel = clean.clone();
        let mut n = 2;
        while !self.used.insert(reel.clone()) {
            let tail = n.to_string();
            reel = format!("{}{tail}", &clean[..clean.len().min(8 - tail.len().min(7))]);
            n += 1;
        }
        self.reels.insert(id, reel.clone());
        reel
    }

    /// What a stretch of a clip reads from its source. `a` and `b` may lie outside the clip.
    fn range(&mut self, c: &Clip, a: i64, b: i64) -> Range {
        let (media, offset) = self.media(c).map_or((None, 0.0), |(m, o)| (self.p.media(m), o));
        let fps = self.rate.fps();
        let whole = c.source_span(self.rate);
        let speed = if c.speed.freeze { 0.0 } else { whole * fps / c.duration as f64 };
        let (from, to) = (a - c.start, b - c.start);
        let (lo, hi) = if c.speed.reverse { (c.duration - to, c.duration - from) } else { (from, to) };
        let start = media.map_or(Rat::ZERO, |m| media_start(m));
        let own = media.map(|m| m.info.rate);
        let at = |f: i64| {
            let t = c.src_in + offset + f as f64 / fps * speed;
            let rates: Vec<Rate> = [Some(self.rate), own].into_iter().flatten().collect();
            start + Rat::seconds(t, &rates, 48000)
        };
        let (x, y) = (at(lo), at(hi));
        let first = x.frames(self.rate);
        if (Rat::frame(first, self.rate) - x).f64().abs() > 1e-3 {
            self.rounded = true;
        }
        let normal = (speed - 1.0).abs() < 1e-9;
        let last = if normal { first + (b - a) } else { y.frames(self.rate).max(first + 1) };
        let drop = media.filter(|m| m.info.rate.drop_frame()).is_none_or(|m| media_drop(m));
        Range { from: first, to: last, speed, freeze: c.speed.freeze, drop }
    }
}

fn plain(m: &ParamMap, key: &str, want: f64) -> bool {
    m.get(key).is_none_or(|q| !q.animated() && q.value.list().iter().all(|v| (v - want).abs() < 1e-9))
}

/// Whether a clip hides everything below it.
fn covers(p: &Project, s: &Sequence, c: &Clip) -> bool {
    let (w, h) = crate::look::native_size(p, s, c);
    let same = (w / h - s.settings.width as f64 / s.settings.height as f64).abs() < 0.01;
    let alpha = matches!(&c.content, Content::Media { media } if p.media(*media).is_some_and(|m| m.info.has_alpha));
    let m = &c.transform;
    let scale = m.get("scale").is_none_or(|q| !q.animated() && q.value.point().iter().all(|v| *v >= 100.0));
    matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. })
        && same
        && !alpha
        && c.blend == Blend::Normal
        && c.masks.is_empty()
        && c.graph.is_none()
        && c.parent.is_none()
        && !c.three_d
        && scale
        && plain(m, "opacity", 100.0)
        && ["position", "anchor", "rotation", "skew", "crop_left", "crop_right", "crop_top", "crop_bottom", "corner_radius"].iter().all(|k| plain(m, k, 0.0))
        && !c.effects.iter().any(|e| e.enabled && registry::effect(&e.kind).is_some_and(|d| d.category == "Key and matte"))
}

struct Join {
    /// Frames of the transition before and after the cut.
    before: i64,
    after: i64,
    wipe: bool,
}

/// Writes a CMX3600 list. `track` picks one video track; without it the list follows what is seen, so clips that
/// fully cover the tracks below replace them.
pub fn export_edl(p: &Project, sequence: Id, track: Option<Id>) -> Result<(String, Report)> {
    let gone = || InterchangeError::Unsupported("That sequence is not in this project.".into());
    let s = p.sequence(sequence).ok_or_else(gone)?;
    let rate = s.settings.rate;
    let mut n = Notes::default();
    let can = notes::NOTHING;
    let base = if s.duration() < 22 * 3600 * rate.nominal() { rate.parse_timecode("01:00:00:00").unwrap_or(0) } else { 0 };
    let mut x = Ctx { p, rate, base, reels: HashMap::new(), used: HashSet::new(), rounded: false };

    let shown: Vec<&Track> = match track {
        Some(id) => {
            vec![s.track(id).filter(|t| t.kind == TrackKind::Video).ok_or_else(|| InterchangeError::Unsupported("Pick a video track for the EDL.".into()))?]
        }
        None => s.visible_tracks().filter(|t| t.kind == TrackKind::Video).map(|t| &**t).collect(),
    };
    for t in s.tracks_of(TrackKind::Video).filter(|t| !t.clips.is_empty() && !shown.iter().any(|v| v.id == t.id)) {
        n.lost.about(if track.is_some() { "Other video tracks" } else { "Hidden video tracks" }, &t.name);
    }
    for t in s.tracks_of(TrackKind::Caption).filter(|t| !t.clips.is_empty()) {
        n.lost.about("Caption tracks. Export them as SRT or ASS", &t.name);
    }
    let writable = |c: &Clip| matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. });
    let mut picture: Vec<Seg> = vec![];
    let mut base_found = false;
    for t in &shown {
        let covering = base_found;
        for c in &t.clips {
            let who = name_of(p, c);
            if !c.enabled {
                n.lost.about("Clips that are switched off", &who);
                continue;
            }
            if !writable(c) {
                let what = match &c.content {
                    Content::Generator { kind } => format!("Generated clip '{}'", notes::generator_name(kind)),
                    Content::Adjustment => "Adjustment layers".into(),
                    _ => "Cameras and empty parents".into(),
                };
                n.lost.about(what, &who);
                continue;
            }
            if covering && !covers(p, s, c) {
                n.lost.about("Clips laid over the main picture", &who);
                continue;
            }
            if covering {
                let mut kept = vec![];
                for g in picture {
                    if g.end <= c.start || g.start >= c.end() {
                        kept.push(g);
                        continue;
                    }
                    if g.start < c.start {
                        kept.push(Seg { c: g.c, start: g.start, end: c.start });
                    }
                    if g.end > c.end() {
                        kept.push(Seg { c: g.c, start: c.end(), end: g.end });
                    }
                }
                picture = kept;
                n.changed.about("Clips on upper tracks that fill the frame now sit on the single video track", &who);
            }
            base_found = true;
            picture.push(Seg { c, start: c.start, end: c.end() });
        }
    }
    picture.sort_by_key(|g| g.start);
    let video_joins = joins(&mut n, &picture, shown.iter().flat_map(|t| t.transitions.iter().map(move |x| (*t, x))));
    picture.iter().for_each(|g| notes::clip_losses(&mut n.lost, p, TrackKind::Video, g.c, &can));

    let audible: Vec<&Arc<Track>> = s.audible_tracks().filter(|t| t.clips.iter().any(|c| c.enabled)).collect();
    for t in s.tracks_of(TrackKind::Audio).filter(|t| !t.clips.is_empty() && !audible.iter().any(|a| a.id == t.id)) {
        n.lost.about("Muted sound tracks", &t.name);
    }
    for t in audible.iter().skip(4) {
        n.lost.about("Sound tracks after the fourth", &t.name);
    }

    let mut events = 0;
    let mut out = String::new();
    let drop = rate.drop_frame();
    out.push_str(&format!("TITLE: {}\nFCM: {}\n\n", line(&s.name, 70), if drop { "DROP FRAME" } else { "NON-DROP FRAME" }));
    let mut told: HashSet<Id> = HashSet::new();
    let mut markers: Vec<&Marker> = s.markers.iter().collect();
    markers.sort_by_key(|m| m.frame);
    let mut left: VecDeque<&Marker> = markers.into();
    let video_events = write_events(&mut x, &mut n, &mut out, "V", &picture, &video_joins, &mut events, &mut told, Some(&mut left));
    let mut audio_events = 0;
    for (i, t) in audible.iter().take(4).enumerate() {
        let segs: Vec<Seg> = t
            .clips
            .iter()
            .filter(|c| {
                if !c.enabled {
                    n.lost.about("Clips that are switched off", &name_of(p, c));
                }
                c.enabled && writable(c)
            })
            .map(|c| Seg { c, start: c.start, end: c.end() })
            .collect();
        segs.iter().for_each(|g| notes::clip_losses(&mut n.lost, p, TrackKind::Audio, g.c, &can));
        if t.channel.params.values().any(|q| q.animated() || q.value.num() != 0.0) {
            n.lost.about("Track volume and pan", &t.name);
        }
        let j = joins(&mut n, &segs, t.transitions.iter().map(|x| (&***t, x)));
        let name = if i == 0 { "A".to_string() } else { format!("A{}", i + 1) };
        audio_events += write_events(&mut x, &mut n, &mut out, &name, &segs, &j, &mut events, &mut told, None);
    }
    if events == 0 {
        return Err(InterchangeError::Unsupported("There is nothing an EDL can hold in this sequence. It needs at least one media clip.".into()));
    }
    // Markers outside every video event still need a home.
    for m in left {
        out.push_str(&locator(&x, m));
    }
    // For our own reader. Some programs refuse comments before the first event.
    out.push_str(&format!("* FRAME RATE: {}/{}\n* TIMELINE START: {}\n", rate.num, rate.den, x.tc(base)));

    if video_events > 0 {
        n.kept.say(format!("{} with source and record timecode", count(video_events, "picture event")));
    }
    if audio_events > 0 {
        n.kept.say(count(audio_events, "sound event"));
    }
    n.kept.say(format!("Clip names, file paths and reel names at {} fps{}", short_rate(rate), if drop { ", drop frame" } else { "" }));
    if !s.markers.is_empty() {
        n.kept.say(format!("{} as locators", count(s.markers.len(), "marker")));
        if s.markers.iter().any(|m| m.duration > 0) {
            n.lost.say("Length of markers");
        }
        if s.markers.iter().any(|m| !m.note.is_empty()) {
            n.lost.say("Notes on markers");
        }
    }
    if picture.iter().any(|g| matches!(g.c.content, Content::Sequence { .. })) {
        n.changed.say("Nested sequences are written as if they were files. Export them as video first to relink them");
    }
    if picture.iter().any(|g| matches!(g.c.content, Content::Multicam { .. })) {
        n.changed.say("Multicam clips are written as the camera that is shown");
    }
    if x.rounded {
        n.changed.say("Some source times fall between frames of the sequence and were moved to the nearest one");
    }
    notes::sequence_losses(&mut n, s, false);
    p.media.iter().filter(|m| x.reels.contains_key(&m.id)).for_each(|m| notes::media_losses(&mut n.lost, m));
    Ok((out, n.report()))
}

fn short_rate(r: Rate) -> String {
    let f = format!("{:.3}", r.fps());
    f.trim_end_matches('0').trim_end_matches('.').into()
}

fn line(t: &str, max: usize) -> String {
    t.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max).collect::<String>().trim().to_string()
}

fn locator(x: &Ctx, m: &Marker) -> String {
    format!("* LOC: {} {:<7} {}\n", x.tc(x.base + m.frame), notes::color_name(m.color), line(&m.name, 60))
}

/// Transitions by the segment they lead into, plus fades out by the segment they end.
#[derive(Default)]
struct Joins {
    into: HashMap<usize, Join>,
    out: HashMap<usize, i64>,
}

fn joins<'a>(n: &mut Notes, segs: &[Seg], list: impl Iterator<Item = (&'a Track, &'a Transition)>) -> Joins {
    let mut j = Joins::default();
    let mut all: Vec<(&Track, &Transition)> = list.collect();
    all.sort_by_key(|(t, x)| t.transition_span(x).map(|s| s.0));
    // Frames of each segment already taken by transitions, at its head and tail.
    let mut taken: HashMap<(usize, bool), i64> = HashMap::new();
    for (t, x) in all {
        let Some((a, b)) = t.transition_span(x) else { continue };
        let name = notes::transition_name(&x.kind);
        let right = x.right.and_then(|r| segs.iter().position(|g| g.c.id == r && g.start == g.c.start));
        let left = x.left.and_then(|l| segs.iter().position(|g| g.c.id == l && g.end == g.c.end()));
        let len = |i: usize| segs[i].end - segs[i].start;
        let free = |i: usize, tail: bool| len(i) - taken.get(&(i, !tail)).copied().unwrap_or(0);
        match (x.left, x.right, left, right) {
            (Some(_), Some(_), Some(l), Some(r)) => {
                let cut = segs[r].start;
                let before = (cut - a).clamp(0, free(l, true) - 1).max(0);
                let after = (b - cut).clamp(0, free(r, false) - 1).max(0);
                if before + after == 0 {
                    n.lost.about(format!("Transition '{name}'"), &name_of_seg(&segs[r]));
                    continue;
                }
                taken.insert((l, true), before);
                taken.insert((r, false), after);
                let wipe = matches!(x.kind.as_str(), "wipe" | "circle" | "diamond" | "clock" | "blinds" | "checker" | "split");
                match x.kind.as_str() {
                    "cross_dissolve" | "crossfade" => {}
                    _ if wipe => n.changed.about(format!("Transition '{name}' becomes a plain wipe"), &name_of_seg(&segs[r])),
                    _ => n.changed.about(format!("Transition '{name}' becomes a dissolve"), &name_of_seg(&segs[r])),
                }
                j.into.insert(r, Join { before, after, wipe });
            }
            (None, Some(_), _, Some(r)) if !segs.iter().any(|g| g.end == segs[r].start) => {
                let after = (b - a).clamp(1, free(r, false).max(1));
                taken.insert((r, false), after);
                j.into.insert(r, Join { before: 0, after, wipe: false });
            }
            (Some(_), None, Some(l), _) if !segs.iter().any(|g| g.start == segs[l].end) => {
                let d = (b - a).clamp(1, free(l, true).max(1));
                taken.insert((l, true), d);
                j.out.insert(l, d);
            }
            // Without either clip there is nothing left to report about the transition.
            (_, _, None, None) => {}
            (_, _, l, r) => n.lost.about(format!("Transition '{name}'"), &r.or(l).map(|i| name_of_seg(&segs[i])).unwrap_or_default()),
        }
    }
    j
}

fn name_of_seg(g: &Seg) -> String {
    g.c.name.clone()
}

impl Ctx<'_> {
    #[allow(clippy::too_many_arguments)]
    fn row(&self, number: usize, reel: &str, channel: &str, kind: &str, source: (i64, i64, bool), record: (i64, i64)) -> String {
        let (a, b) = (self.source_tc(source.0, source.2), self.source_tc(source.1, source.2));
        let (c, d) = (self.tc(self.base + record.0), self.tc(self.base + record.1));
        format!("{number:03}  {reel:<8} {channel:<5} {kind:<8} {a} {b} {c} {d}\n")
    }

    /// Frames of the incoming clip that exist before its cut, up to `want`.
    fn handle(&mut self, g: &Seg, want: i64) -> i64 {
        if g.c.speed.freeze || g.c.speed.reverse {
            return want;
        }
        let step = self.range(g.c, g.start, g.end).speed / self.rate.fps();
        let have = g.c.src_in / step + (g.start - g.c.start) as f64;
        if have >= want as f64 { want } else { (have + 1e-6).floor().max(0.0) as i64 }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_events(
    x: &mut Ctx,
    n: &mut Notes,
    out: &mut String,
    channel: &str,
    segs: &[Seg],
    joins: &Joins,
    number: &mut usize,
    told: &mut HashSet<Id>,
    mut markers: Option<&mut VecDeque<&Marker>>,
) -> usize {
    let first = *number;
    // The dissolve starts before the cut, so the incoming clip needs that much earlier material.
    let mut before = vec![0; segs.len()];
    for (i, j) in &joins.into {
        before[*i] = x.handle(&segs[*i], j.before);
        if before[*i] != j.before {
            n.changed.about("Dissolve is shorter, because the clip has no frames before its start", &name_of(x.p, segs[*i].c));
        }
    }
    for (i, g) in segs.iter().enumerate() {
        let join = joins.into.get(&i);
        let length = before[i] + join.map_or(0, |j| j.after);
        let tail = if segs.get(i + 1).is_some_and(|q| q.start == g.end) { before[i + 1] } else { 0 };
        let fade_out = joins.out.get(&i).copied().unwrap_or(0);
        let start = g.start - before[i];
        let end = (g.end - tail - fade_out).max(start + 1);
        *number += 1;
        let reel = x.reel(g.c);
        let r = x.range(g.c, start, end);
        let name = line(&name_of(x.p, g.c), 200);
        if length > 0 {
            let kind = format!("{} {length:03}", if join.is_some_and(|j| j.wipe) { "W001" } else { "D   " });
            let from = match i.checked_sub(1).map(|k| &segs[k]).filter(|q| q.end == g.start) {
                Some(q) => {
                    let (reel, at) = (x.reel(q.c), x.range(q.c, start, start + 1));
                    out.push_str(&x.row(*number, &reel, channel, "C", (at.from, at.from, at.drop), (start, start)));
                    format!("* FROM CLIP NAME: {}\n", line(&name_of(x.p, q.c), 200))
                }
                None => {
                    out.push_str(&x.row(*number, "BL", channel, "C", (0, 0, true), (start, start)));
                    String::new()
                }
            };
            out.push_str(&x.row(*number, &reel, channel, &kind, (r.from, r.to, r.drop), (start, end)));
            out.push_str(&format!("{from}* TO CLIP NAME: {name}\n"));
            if before[i] > 0 {
                out.push_str(&format!("* CUT AT: {}\n", x.tc(x.base + g.start)));
            }
        } else {
            out.push_str(&x.row(*number, &reel, channel, "C", (r.from, r.to, r.drop), (start, end)));
            out.push_str(&format!("* FROM CLIP NAME: {name}\n"));
        }
        if r.freeze {
            out.push_str(&format!("M2   {reel:<8}       000.0                {}\n* * FREEZE FRAME\n", x.source_tc(r.from, r.drop)));
        } else if (r.speed - 1.0).abs() >= 1e-9 || g.c.speed.reverse {
            let fps = r.speed * x.rate.fps() * if g.c.speed.reverse { -1.0 } else { 1.0 };
            out.push_str(&format!("M2   {reel:<8}       {fps:05.1}                {}\n", x.source_tc(r.from, r.drop)));
        }
        if let Some(m) = x.media(g.c).and_then(|(m, _)| x.p.media(m)) {
            if !m.path.is_empty() {
                out.push_str(&format!("* SOURCE FILE: {}\n", line(&m.path, 1000)));
            }
            let start = media_start(m);
            if start.is_positive() && told.insert(m.id) {
                out.push_str(&format!("* SOURCE START: {}\n", x.source_tc(start.frames(x.rate), r.drop)));
            }
        }
        if let Some(m) = &mut markers {
            while let Some(k) = m.pop_front_if(|k| k.frame < g.end) {
                out.push_str(&locator(x, k));
            }
        }
        if fade_out > 0 {
            *number += 1;
            let at = x.range(g.c, end, end + 1);
            out.push_str(&x.row(*number, &reel, channel, "C", (at.from, at.from, at.drop), (end, end)));
            out.push_str(&x.row(*number, "BL", channel, &format!("D    {fade_out:03}"), (0, fade_out, true), (end, end + fade_out)));
            out.push_str(&format!("* FROM CLIP NAME: {name}\n"));
        }
        out.push('\n');
    }
    *number - first
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
enum Chan {
    Video(u8),
    Audio(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edit {
    Cut,
    Dissolve,
    Wipe,
    Key,
}

type Tc = [i64; 4];

#[derive(Clone, Debug)]
struct Event {
    number: String,
    reel: String,
    channels: Vec<Chan>,
    edit: Edit,
    length: i64,
    times: [Tc; 4],
    /// Whether the record and the source times drop numbers.
    drop: bool,
    source_drop: bool,
    from: String,
    to: String,
    file: String,
    source_start: Option<(Tc, bool)>,
    cut_at: Option<Tc>,
    /// Signed frames a second from an M2 line.
    motion: Option<f64>,
    freeze: bool,
}

fn timecode(t: &str) -> Option<Tc> {
    let mut v = [0; 4];
    let mut n = 0;
    for part in t.split([':', ';', '.', ',']) {
        if n == 4 || part.is_empty() || part.len() > 3 {
            return None;
        }
        v[n] = part.parse::<u16>().ok()? as i64;
        n += 1;
    }
    (n == 4 && v[1] < 60 && v[2] < 60).then_some(v)
}

fn frames(t: Tc, nominal: i64, drop: bool) -> i64 {
    let [h, m, s, f] = t;
    let total = (h * 3600 + m * 60 + s) * nominal + f;
    let minutes = h * 60 + m;
    if drop { total - (nominal / 15) * (minutes - minutes / 10) } else { total }
}

fn channels(t: &str) -> Vec<Chan> {
    let mut v: Vec<Chan> = vec![];
    let up = t.to_ascii_uppercase();
    if up == "NONE" {
        return v;
    }
    if !up.is_ascii() {
        return v;
    }
    let b = up.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let mut k = i + 1;
        while k < b.len() && b[k].is_ascii_digit() {
            k += 1;
        }
        let number = up[i + 1..k].parse::<u8>().ok().filter(|n| (1..=64).contains(n));
        match b[i] {
            b'V' => v.push(Chan::Video(number.unwrap_or(1))),
            b'A' => v.push(Chan::Audio(number.unwrap_or(if v.contains(&Chan::Audio(1)) { 2 } else { 1 }))),
            b'B' => v.extend([Chan::Video(1), Chan::Audio(1)]),
            b'/' | b',' | b'+' => {}
            _ => return vec![],
        }
        i = k;
    }
    v.sort();
    v.dedup();
    v
}

/// Reads one event line. None when it is something else.
fn event(l: &str, drop: Option<bool>) -> Option<Event> {
    let tokens: Vec<&str> = l.split_whitespace().collect();
    if tokens.len() < 6 || !tokens[0].starts_with(|c: char| c.is_ascii_digit()) || tokens[0].len() > 8 {
        return None;
    }
    let at = tokens.len() - 4;
    let mut times = [[0; 4]; 4];
    for (t, s) in times.iter_mut().zip(&tokens[at..]) {
        *t = timecode(s)?;
    }
    let mut mid = &tokens[1..at];
    let mut length = 0;
    if let [rest @ .., last] = mid
        && rest.len() >= 2
        && let Ok(n) = last.parse::<u32>()
    {
        (length, mid) = (n.min(100_000) as i64, rest);
    }
    let [rest @ .., kind] = mid else { return None };
    let kind = kind.to_ascii_uppercase();
    let (letter, tail) = kind.split_at_checked(1)?;
    let edit = match letter {
        "C" => Edit::Cut,
        "D" => Edit::Dissolve,
        "W" => Edit::Wipe,
        "K" => Edit::Key,
        _ => return None,
    };
    if edit == Edit::Dissolve && length == 0 {
        length = tail.parse::<u32>().map_or(0, |n| n.min(100_000) as i64);
    }
    let [reel @ .., chan] = rest else { return None };
    // One list may hold sources of both kinds. Then the sign before the frames tells them apart.
    let signs = [&tokens[at..at + 2], &tokens[at + 2..]].map(|t| t.iter().any(|t| t.contains(';')));
    let [source_drop, record_drop] = if drop != Some(false) && signs.contains(&true) { signs } else { [drop.unwrap_or(false); 2] };
    Some(Event {
        number: tokens[0].into(),
        reel: reel.join(" "),
        channels: channels(chan),
        edit,
        length: if edit == Edit::Cut { 0 } else { length },
        times,
        drop: record_drop,
        source_drop,
        from: String::new(),
        to: String::new(),
        file: String::new(),
        source_start: None,
        cut_at: None,
        motion: None,
        freeze: false,
    })
}

pub fn looks_like(t: &str) -> bool {
    t.lines().take(400).any(|l| {
        let l = l.trim();
        l.get(..6).is_some_and(|h| h.eq_ignore_ascii_case("TITLE:")) || l.starts_with("FCM:") || event(l, None).is_some()
    })
}

struct Mark {
    at: Tc,
    drop: bool,
    color: u8,
    name: String,
    length: i64,
}

#[derive(Default)]
struct List {
    title: String,
    events: Vec<Event>,
    marks: Vec<Mark>,
    rate: Option<Rate>,
    start: Option<Tc>,
    unread: usize,
}

/// The text after a comment key such as `FROM CLIP NAME:`.
fn note<'a>(l: &'a str, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| l.get(..k.len()).filter(|h| h.eq_ignore_ascii_case(k)).map(|_| l[k.len()..].trim_start_matches([':', ' ', '\t']).trim()))
}

fn scan(text: &str) -> List {
    let mut list = List::default();
    let mut drop: Option<bool> = None;
    for raw in text.lines() {
        let l = raw.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(t) = note(l, &["TITLE"]).filter(|_| list.events.is_empty()) {
            list.title = t.into();
            continue;
        }
        if let Some(t) = note(l, &["FCM"]) {
            let t = t.to_ascii_uppercase();
            drop = Some(t.contains("DROP") && !t.contains("NON"));
            continue;
        }
        if let Some(e) = event(l, drop) {
            list.events.push(e);
            continue;
        }
        let words: Vec<&str> = l.split_whitespace().collect();
        if words[0].eq_ignore_ascii_case("AUD") {
            if let Some(e) = list.events.last_mut() {
                e.channels.extend(words[1..].iter().filter_map(|w| w.parse::<u8>().ok()).filter(|n| (1..=64).contains(n)).map(Chan::Audio));
                e.channels.sort();
                e.channels.dedup();
            }
            continue;
        }
        if words[0].eq_ignore_ascii_case("M2") {
            let k = words.len() - usize::from(timecode(words[words.len() - 1]).is_some());
            let Some(fps) = words[1..k.max(1)].last().and_then(|w| w.parse::<f64>().ok()).filter(|v| v.is_finite()) else { continue };
            let reel = words[1..k - 1].join(" ");
            let last = list.events.last().map(|e| e.number.clone()).unwrap_or_default();
            let same = list.events.iter().rposition(|e| e.number == last && e.reel == reel && !(e.times[2] == e.times[3]));
            let i = same.or(list.events.len().checked_sub(1));
            if let Some(i) = i {
                list.events[i].motion = Some(fps);
            }
            continue;
        }
        if words[0].eq_ignore_ascii_case("SPLIT:") {
            continue;
        }
        let Some(body) = l.strip_prefix(['*', '>', '|']) else {
            list.unread += usize::from(words[0].starts_with(|c: char| c.is_ascii_digit()));
            continue;
        };
        let body = body.trim_start_matches(['*', ' ', '\t']);
        if let Some(t) = note(body, &["FRAME RATE"]) {
            let r = t.split_once('/').and_then(|(a, b)| Some(Rate::new(a.trim().parse().ok()?, b.trim().parse().ok()?)));
            list.rate = r.or_else(|| t.parse::<f64>().ok().map(Rate::from_fps)).filter(|r| r.den > 0 && (1.0..=240.0).contains(&r.fps()));
        } else if let Some(t) = note(body, &["TIMELINE START"]) {
            list.start = timecode(t);
        } else if let Some(t) = note(body, &["LOC"]) {
            let mut w = t.splitn(3, char::is_whitespace).map(str::trim);
            let (at, color, name) = (w.next().and_then(timecode), w.next().unwrap_or(""), w.next().unwrap_or(""));
            if let Some(at) = at {
                list.marks.push(Mark { at, drop: drop.unwrap_or(t.contains(';')), color: notes::color_number(color), name: name.into(), length: 0 });
            }
        } else if l.starts_with('|') || body.starts_with("|C:") || body.starts_with("|M:") || body.starts_with("C:ResolveColor") {
            // Resolve writes its markers after the event they sit on.
            let mut m = Mark {
                at: list.events.last().map_or([0; 4], |e| e.times[2]),
                drop: list.events.last().is_some_and(|e| e.drop),
                color: 0,
                name: String::new(),
                length: 0,
            };
            for part in body.split('|').map(str::trim) {
                if let Some(c) = part.strip_prefix("C:") {
                    m.color = notes::color_number(c.trim().trim_start_matches("ResolveColor"));
                } else if let Some(t) = part.strip_prefix("M:") {
                    m.name = t.trim().into();
                } else if let Some(d) = part.strip_prefix("D:") {
                    m.length = d.trim().parse::<u32>().map_or(0, |d| d.min(1_000_000) as i64);
                }
            }
            list.marks.push(m);
        } else if let Some(e) = list.events.last_mut() {
            if let Some(t) = note(body, &["FROM CLIP NAME", "FROM CLIP IS", "FROM CLIP", "CLIP NAME"]) {
                e.from = t.into();
            } else if let Some(t) = note(body, &["TO CLIP NAME", "TO CLIP IS", "TO CLIP"]) {
                e.to = t.into();
            } else if let Some(t) = note(body, &["SOURCE FILE", "FROM FILE", "FROM CLIP FILE", "MEDIA FILE", "TO FILE"]) {
                e.file = t.into();
            } else if let Some(t) = note(body, &["SOURCE START"]) {
                e.source_start = timecode(t).map(|v| (v, t.contains(';') || e.source_drop));
            } else if let Some(t) = note(body, &["CUT AT"]) {
                e.cut_at = timecode(t);
            } else if note(body, &["FREEZE FRAME", "FREEZE"]).is_some() {
                e.freeze = true;
            }
        }
    }
    list
}

/// The most likely rate, and whether the list proves it.
fn guess(list: &List) -> Rate {
    let top = list.events.iter().flat_map(|e| e.times.iter().map(|t| t[3])).max().unwrap_or(0);
    let drop = list.events.iter().any(|e| e.drop || e.source_drop);
    match (drop, top) {
        (true, ..30) => Rate::new(30000, 1001),
        (true, _) => Rate::new(60000, 1001),
        (_, ..24) => Rate::new(24, 1),
        (_, 24) => Rate::new(25, 1),
        (_, ..30) => Rate::new(30, 1),
        (_, ..50) => Rate::new(50, 1),
        _ => Rate::new(60, 1),
    }
}

/// Reads a list. An EDL does not name its frame rate, so pass it when it is known.
pub fn import_edl(text: &str, file: &Path, rate: Option<Rate>) -> Result<(Project, Report)> {
    let mut list = scan(text.trim_start_matches('\u{feff}'));
    if list.events.is_empty() {
        return Err(InterchangeError::Parse { format: FORMAT, reason: "it has no events with four timecodes".into() });
    }
    let known = rate.or(list.rate).filter(|r| r.den > 0 && (1.0..=240.0).contains(&r.fps()));
    let rate = known.unwrap_or_else(|| guess(&list));
    let mut b = Builder::new(file);
    if known.is_none() {
        b.notes.changed.say(format!("An EDL does not name its frame rate. VOUY read it as {} fps, from the frame numbers", short_rate(rate)));
    }
    if list.unread > 0 {
        b.notes.lost.say(format!("{} that VOUY could not read", count(list.unread, "line")));
    }
    let nominal = rate.nominal();
    // Drop counting only exists at these rates.
    let dropping = matches!(nominal, 30 | 60);
    let at = |t: Tc, drop: bool| frames(t, nominal, drop && dropping);
    let day = 24 * 3600 * nominal;

    let first = list.events.iter().map(|e| at(e.times[2], e.drop)).min().unwrap_or(0);
    let base = list.start.map(|t| at(t, list.events[0].drop)).filter(|t| *t <= first).unwrap_or_else(|| {
        let hour = at([first / (3600 * nominal), 0, 0, 0], list.events[0].drop);
        if first >= hour && hour > 0 {
            hour
        } else if first > 300 * nominal {
            first
        } else {
            0
        }
    });
    if base > 0 {
        b.notes.changed.say(format!("The list starts at {}. The timeline in VOUY starts at zero", rate.timecode(base)));
    }

    // Names on the second line of a dissolve belong to both clips.
    for i in 1..list.events.len() {
        if list.events[i].number == list.events[i - 1].number && list.events[i].edit != Edit::Cut && list.events[i - 1].edit == Edit::Cut {
            let from = list.events[i].from.clone();
            let e = &mut list.events[i - 1];
            if e.from.is_empty() && !black(&e.reel) {
                e.from = from.clone();
            }
            if list.events[i].to.is_empty() && !black(&list.events[i - 1].reel) && list.events[i].reel != list.events[i - 1].reel {
                list.events[i].from.clear();
            }
        }
    }

    // Where each source's timecode starts.
    let mut starts: HashMap<String, (i64, bool, bool)> = HashMap::new();
    for e in &list.events {
        if black(&e.reel) {
            continue;
        }
        let low = at(e.times[0], e.source_drop).min(at(e.times[1], e.source_drop));
        let s = starts.entry(source_key(e)).or_insert((low, false, e.source_drop));
        match e.source_start {
            Some((t, drop)) => *s = (at(t, drop), true, drop),
            None if !s.1 => s.0 = s.0.min(low),
            None => {}
        }
    }
    for (low, told, drop) in starts.values_mut() {
        if !*told && *low < at([1, 0, 0, 0], *drop) {
            *low = 0;
        }
    }

    let mut tracks: Vec<(Chan, Track)> = vec![];
    let mut order: Vec<usize> = (0..list.events.len()).collect();
    order.sort_by_key(|i| at(list.events[*i].times[2], list.events[*i].drop));
    let seq = b.id();
    for i in order {
        let e = &list.events[i];
        let [src_a, src_b] = [e.times[0], e.times[1]].map(|t| at(t, e.source_drop));
        let [rec_a, rec_b] = [e.times[2], e.times[3]].map(|t| at(t, e.drop));
        let start = rec_a - base;
        let rec = if rec_b < rec_a { rec_b + day - rec_a } else { rec_b - rec_a };
        if rec == 0 || start < 0 {
            continue;
        }
        if e.channels.is_empty() {
            b.notes.lost.about("Events without a picture or sound track", &e.number);
            continue;
        }
        let (mut lo, mut hi) = (src_a, src_b);
        let mut reverse = e.motion.is_some_and(|m| m < 0.0);
        if hi < lo {
            if lo - hi > day / 2 {
                hi += day;
            } else {
                (lo, hi, reverse) = (hi, lo, true);
            }
        }
        let freeze = e.freeze || e.motion == Some(0.0);
        for chan in &e.channels {
            let k = match tracks.iter().position(|t| t.0 == *chan) {
                Some(k) => k,
                None => {
                    let id = b.id();
                    let (kind, name) = match chan {
                        Chan::Video(n) => (TrackKind::Video, format!("V{n}")),
                        Chan::Audio(n) => (TrackKind::Audio, format!("A{n}")),
                    };
                    tracks.push((*chan, Track::new(id, kind, name)));
                    tracks.len() - 1
                }
            };
            if e.edit == Edit::Key {
                b.notes.lost.about("Keys. The clip is placed as a cut", &e.number);
            }
            let length = if e.edit == Edit::Key { 0 } else { e.length.min(rec) };
            let kind = match (chan, e.edit) {
                (Chan::Audio(_), _) => "crossfade",
                (_, Edit::Wipe) => "wipe",
                _ => "cross_dissolve",
            };
            if black(&e.reel) {
                // A dissolve to black is a fade at the end of the clip before it.
                if length > 0 && tracks[k].1.clips.last().is_some_and(|c| c.end() == start) {
                    let id = b.id();
                    let t = &mut tracks[k].1;
                    let c = Arc::make_mut(t.clips.last_mut().unwrap());
                    c.duration += length;
                    let left = Some(c.id);
                    t.transitions.push(Transition {
                        id,
                        kind: kind.into(),
                        left,
                        right: None,
                        duration: length,
                        align: Align::Center,
                        ease: Ease::Linear,
                        params: ParamMap::new(),
                    });
                }
                continue;
            }
            let (base_tc, _, dropped) = starts[&source_key(e)];
            let name = if e.edit != Edit::Cut && !e.to.is_empty() { &e.to } else { &e.from };
            let media = b.media(source(e, name, rate, (base_tc, dropped), matches!(chan, Chan::Video(_))));
            if !["AX", "BL", "BLACK"].contains(&e.reel.to_uppercase().as_str()) {
                b.set_reel(media, &e.reel);
            }
            let label = if name.is_empty() { b.p.media(media).map(|m| m.name.clone()).unwrap_or_default() } else { name.clone() };
            let id = b.id();
            let mut c = Clip::new(id, label, Content::Media { media }, start, rec);
            c.src_in = rate.seconds(lo - base_tc);
            let used = hi - lo;
            if freeze {
                c.speed.freeze = true;
            } else if let Some(m) = e.motion.filter(|m| *m != 0.0) {
                // The timecodes are finer than the one decimal of an M2 line, when they agree.
                let (told, measured) = (m.abs() / rate.fps(), used as f64 / rec as f64);
                let close = (told - measured).abs() <= 0.06 / rate.fps() + 1.0 / rec as f64;
                c.speed.rate = if close { measured } else { told }.clamp(0.0001, 100.0);
                if (c.speed.rate - 1.0).abs() < 1e-9 {
                    c.speed.rate = 1.0;
                }
            } else if (used - rec).abs() > 1 && used > 0 && b.p.media(media).is_some_and(|m| m.kind != MediaKind::Image) {
                c.speed.rate = (used as f64 / rec as f64).clamp(0.0001, 100.0);
                b.notes.changed.about("Source and record lengths differ without a speed line, so the speed was worked out from them", &c.name);
            }
            c.speed.reverse = reverse && !freeze;
            let t = &mut tracks[k].1;
            let prev = t.clips.last().filter(|p| p.end() == start).map(|p| p.id);
            if length > 0 {
                let cut = e
                    .cut_at
                    .map(|t| at(t, e.drop) - base)
                    .filter(|c| *c > start && *c <= start + length && *c < start + rec && prev.is_some())
                    .unwrap_or(start);
                let k = cut - start;
                let align = if k == 0 {
                    Align::Start
                } else if k == length {
                    Align::End
                } else {
                    Align::Center
                };
                if k > 0 {
                    crate::builder::trim_head(&mut c, rate, k);
                    let p = Arc::make_mut(t.clips.last_mut().unwrap());
                    if p.speed.reverse {
                        p.src_in = (p.src_in - rate.seconds(k) * p.speed.rate).max(0.0);
                    }
                    p.duration += k;
                }
                let id = b.id();
                t.transitions.push(Transition {
                    id,
                    kind: kind.into(),
                    left: prev,
                    right: Some(c.id),
                    duration: length,
                    align,
                    ease: Ease::Linear,
                    params: ParamMap::new(),
                });
                b.tally.add("transition");
            }
            b.tally.add(if matches!(chan, Chan::Video(_)) { "picture" } else { "sound" });
            t.clips.push(Arc::new(c));
        }
    }
    if tracks.iter().all(|t| t.1.clips.is_empty()) {
        return Err(InterchangeError::Parse { format: FORMAT, reason: "its events have no length".into() });
    }
    tracks.sort_by_key(|t| t.0);
    let mut tracks: Vec<Track> = tracks.into_iter().map(|t| t.1).collect();
    link_pairs(&mut b, &mut tracks);
    let mut markers: Vec<Marker> = vec![];
    for m in &list.marks {
        let f = at(m.at, m.drop) - base;
        if f >= 0 {
            markers.push(b.marker(f, if m.length > 1 { m.length } else { 0 }, &m.name, "", m.color));
        }
    }
    markers.sort_by_key(|m| m.frame);
    if !markers.is_empty() {
        b.notes.kept.say(count(markers.len(), "marker"));
    }
    b.tally.keep(&mut b.notes.kept, &[("picture", "picture clip", ""), ("sound", "sound clip", ""), ("transition", "transition", "")]);
    b.notes.changed.say("An EDL does not hold the frame size, so the sequence is 1920 by 1080");
    let title = if list.title.is_empty() { b.p.name.clone() } else { list.title.clone() };
    b.sequence(seq, &title, SequenceSettings { rate, ..SequenceSettings::default() }, tracks, markers);
    b.finish(FORMAT, seq)
}

fn black(reel: &str) -> bool {
    matches!(reel.to_ascii_uppercase().as_str(), "BL" | "BLACK" | "BLK")
}

/// Reels such as AX say only that the source is a file.
fn generic(reel: &str) -> bool {
    reel.is_empty() || matches!(reel.to_ascii_uppercase().as_str(), "AX" | "AUX" | "GEN" | "NONE" | "UNKNOWN" | "001")
}

fn own_name(e: &Event) -> &str {
    if e.edit != Edit::Cut && !e.to.is_empty() { &e.to } else { &e.from }
}

fn source_key(e: &Event) -> String {
    let name = own_name(e);
    if !e.file.is_empty() {
        e.file.clone()
    } else if path::kind(name).is_some() {
        name.into()
    } else if !generic(&e.reel) {
        format!("reel {}", e.reel)
    } else {
        format!("clip {name}")
    }
}

fn source(e: &Event, name: &str, rate: Rate, start: (i64, bool), video: bool) -> Source {
    let is_file = path::kind(name).is_some();
    let (title, at) = if !e.file.is_empty() {
        (path::file_name(&path::from_url(&e.file)).to_string(), e.file.clone())
    } else if is_file {
        (name.to_string(), name.to_string())
    } else if !generic(&e.reel) {
        (e.reel.clone(), String::new())
    } else {
        (name.to_string(), String::new())
    };
    let kind = path::kind(&at);
    Source {
        name: title,
        path: at,
        kind: kind.or((!video).then_some(MediaKind::Audio)),
        video: (kind.is_none() && video).then_some(true),
        audio: (!video).then_some(true),
        rate: Some(rate),
        start: Some(Rat::frame(start.0, rate)),
        drop: Some(start.1),
        ..Source::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_lines() {
        let e = event("001  AX       V     C        00:00:04:05 00:00:05:12 00:00:00:00 00:00:01:07", None).unwrap();
        assert_eq!((e.reel.as_str(), e.edit, e.channels.clone(), e.drop), ("AX", Edit::Cut, vec![Chan::Video(1)], false));
        let e = event("0002 MY TAPE 7 AA/V D 024 01:00:04;05 01:00:05;12 00:00:00;00 00:00:01;07", None).unwrap();
        assert_eq!((e.reel.as_str(), e.edit, e.length, e.drop), ("MY TAPE 7", Edit::Dissolve, 24, true));
        assert_eq!(e.channels, [Chan::Video(1), Chan::Audio(1), Chan::Audio(2)]);
        assert_eq!(event("3 A B D012 00:00:04:05 00:00:05:12 00:00:00:00 00:00:01:07", None).unwrap().length, 12);
        assert_eq!(event("3 A V W001 012 00:00:04:05 00:00:05:12 00:00:00:00 00:00:01:07", None).unwrap().edit, Edit::Wipe);
        for bad in
            ["", "001 AX V C 00:00:04:05 00:00:05:12 00:00:00:00", "x AX V C 0:0:4:5 0:0:5:1 0:0:0:0 0:0:1:7", "001 é V ü 0:0:4:5 0:0:5:1 0:0:0:0 0:0:1:7"]
        {
            assert!(event(bad, None).is_none(), "{bad}");
        }
    }

    #[test]
    fn channel_names() {
        let (v, a) = (Chan::Video, Chan::Audio);
        for (t, want) in [
            ("V", vec![v(1)]),
            ("B", vec![v(1), a(1)]),
            ("AA", vec![a(1), a(2)]),
            ("A2/V", vec![v(1), a(2)]),
            ("VA1A2", vec![v(1), a(1), a(2)]),
            ("NONE", vec![]),
            ("Q", vec![]),
        ] {
            assert_eq!(channels(t), want, "{t}");
        }
    }

    #[test]
    fn drop_counting_matches_the_model() {
        for rate in [Rate::new(30000, 1001), Rate::new(60000, 1001)] {
            for f in [0, 1799, 1800, 17981, 17982, 107_892, 2_589_407] {
                assert_eq!(frames(timecode(&rate.timecode(f)).unwrap(), rate.nominal(), true), f);
            }
        }
        assert_eq!(frames([1, 0, 0, 0], 30, false), 108_000);
    }
}
