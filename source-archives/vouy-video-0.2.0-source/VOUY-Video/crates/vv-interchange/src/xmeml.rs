//! Final Cut Pro 7 XML (xmeml 5), which Premiere and Resolve also read and write.

use crate::builder::{
    Builder, MAX_FRAMES, MAX_NESTING, Source, link_pairs, media_drop, media_reel, media_start, read_timecode, trim_head, trim_tail, write_timecode,
};
use crate::curve::{self, Map};
use crate::notes::{self, Can, Notes, Tally, count, name_of};
use crate::rat::Rat;
use crate::xml::El;
use crate::{InterchangeError, Report, Result, Target, look, path};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use vv_core::*;

const FORMAT: &str = "Final Cut Pro 7 XML";
/// Premiere counts time in these, which every frame rate divides.
const TICKS: i64 = 254_016_000_000;
/// The loudest level the format allows, +12 dB.
const LOUDEST: f64 = 3.98109;
const COLORS: [(u8, u8, u8); 9] =
    [(255, 255, 255), (230, 40, 40), (245, 140, 30), (240, 220, 40), (50, 180, 70), (50, 200, 220), (50, 100, 230), (140, 70, 210), (240, 100, 180)];

fn can_blend(b: Blend) -> bool {
    blend_name(b).is_some()
}

fn blend_name(b: Blend) -> Option<&'static str> {
    Some(match b {
        Blend::Normal => "normal",
        Blend::Add => "add",
        Blend::Subtract => "subtract",
        Blend::Difference => "difference",
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::HardLight => "hardlight",
        Blend::SoftLight => "softlight",
        Blend::Darken => "darken",
        Blend::Lighten => "lighten",
        _ => return None,
    })
}

const CAN: Can = Can {
    blend: can_blend,
    transform: &["position", "scale", "rotation", "anchor", "opacity", "crop_left", "crop_right", "crop_top", "crop_bottom", "fit", "spatial_curve"],
    sound: true,
    ramps: true,
    labels: true,
    notes: true,
    optical_flow: false,
};

fn yes(b: bool) -> &'static str {
    if b { "TRUE" } else { "FALSE" }
}

/// Whole frames a second and whether they run at 1000/1001 of that.
fn timebase(r: Rate) -> (i64, bool, bool) {
    let base = r.fps().round().max(1.0);
    let ntsc = (r.fps() - base * 1000.0 / 1001.0).abs() < 1e-3;
    (base as i64, ntsc, ntsc || (r.fps() - base).abs() < 1e-9)
}

fn rate_el(r: Rate) -> El {
    let (base, ntsc, _) = timebase(r);
    El::new("rate").with(El::leaf("timebase", base)).with(El::leaf("ntsc", yes(ntsc)))
}

fn timecode_el(frame: i64, r: Rate, drop: bool) -> El {
    let text = write_timecode(frame, r, drop);
    let form = if text.contains(';') { "DF" } else { "NDF" };
    El::new("timecode").with(rate_el(r)).with(El::leaf("string", text)).with(El::leaf("frame", frame)).with(El::leaf("displayformat", form))
}

fn picture_el(rate: Rate, w: u32, h: u32) -> El {
    El::new("samplecharacteristics")
        .with(rate_el(rate))
        .with(El::leaf("width", w))
        .with(El::leaf("height", h))
        .with(El::leaf("anamorphic", "FALSE"))
        .with(El::leaf("pixelaspectratio", "square"))
        .with(El::leaf("fielddominance", "none"))
}

fn effect_el(name: &str, id: &str, category: &str, kind: &str, media: &str) -> El {
    El::new("effect")
        .with(El::leaf("name", name))
        .with(El::leaf("effectid", id))
        .with(El::leaf("effectcategory", category))
        .with(El::leaf("effecttype", kind))
        .with(El::leaf("mediatype", media))
}

fn value_el(v: &[f64]) -> El {
    match v {
        [x, y, ..] => El::new("value").with(El::leaf("horiz", look::short(*x))).with(El::leaf("vert", look::short(*y))),
        _ => El::leaf("value", look::short(v.first().copied().unwrap_or(0.0))),
    }
}

struct Setting<'a> {
    id: &'a str,
    name: &'a str,
    limits: Option<(f64, f64)>,
    base: Vec<f64>,
    keys: Vec<(i64, Vec<f64>)>,
}

impl Setting<'_> {
    fn still(id: &'static str, name: &'static str, limits: Option<(f64, f64)>, v: f64) -> Setting<'static> {
        Setting { id, name, limits, base: vec![v], keys: vec![] }
    }

    /// `when` turns a clip frame into the time the format counts for this clip.
    fn el(&self, when: &dyn Fn(i64) -> i64) -> El {
        let mut e = El::new("parameter").with(El::leaf("parameterid", self.id)).with(El::leaf("name", self.name));
        if let Some((lo, hi)) = self.limits {
            e.add_leaf("valuemin", look::short(lo)).add_leaf("valuemax", look::short(hi));
        }
        let fit = |v: &[f64]| value_el(&v.iter().map(|x| self.limits.map_or(*x, |(lo, hi)| x.clamp(lo, hi))).collect::<Vec<_>>());
        e.add(fit(&self.base));
        let mut last = None;
        for (t, v) in &self.keys {
            let w = when(*t);
            if last != Some(w) {
                e.add(El::new("keyframe").with(El::leaf("when", w)).with(fit(v)));
            }
            last = Some(w);
        }
        e
    }
}

fn param_text(id: &str, name: &str, v: impl ToString) -> El {
    El::new("parameter").with(El::leaf("parameterid", id)).with(El::leaf("name", name)).with(El::leaf("value", v))
}

fn param_color(id: &str, name: &str, c: [f32; 4]) -> El {
    let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let v = El::new("value").with(El::leaf("alpha", b[3])).with(El::leaf("red", b[0])).with(El::leaf("green", b[1])).with(El::leaf("blue", b[2]));
    El::new("parameter").with(El::leaf("parameterid", id)).with(El::leaf("name", name)).with(v)
}

/// Where a clip reads its source, in the clip's own time after any speed change.
struct Place {
    rate: Rate,
    /// Time of the clip's first frame.
    at: Rat,
    /// Length of the whole source after the speed change, when it has one.
    total: Option<Rat>,
    remap: Option<El>,
}

#[derive(Clone)]
struct Item {
    id: String,
    media: &'static str,
    track: usize,
    index: usize,
}

struct Writer<'a> {
    p: &'a Project,
    target: Target,
    n: Notes,
    tally: Tally,
    files: HashSet<Id>,
    sequences: HashSet<Id>,
    items: usize,
}

/// Media a clip shows, with the offset of its angle.
fn source<'a>(p: &'a Project, c: &Clip, sound: bool) -> Option<(&'a MediaItem, f64)> {
    match &c.content {
        Content::Media { media } => p.media(*media).map(|m| (&**m, 0.0)),
        Content::Multicam { multicam, angle } => {
            let m = p.multicam(*multicam)?;
            let a = m.angles.get(if sound { m.audio_angle.unwrap_or(*angle) } else { *angle })?;
            p.media(a.media).map(|m| (&**m, a.offset))
        }
        _ => None,
    }
}

pub fn write(p: &Project, s: &Sequence, target: Target) -> Result<(String, Report)> {
    let mut w = Writer { p, target, n: Notes::default(), tally: Tally::default(), files: HashSet::new(), sequences: HashSet::new(), items: 0 };
    let el = w.sequence(s, 0)?;
    let doc = El::new("xmeml").set("version", 5).with(el);
    w.tally.keep(
        &mut w.n.kept,
        &[
            ("clip", "clip", " with place, source and links"),
            ("nested", "nested sequence clip", ""),
            ("title", "title", " as basic text"),
            ("solid", "solid colour", ""),
            ("transition", "transition", ""),
            ("speed", "speed change", ""),
            ("motion", "clip", " with position, scale, rotation, crop or opacity"),
            ("sound", "clip", " with volume, pan or fades"),
            ("marker", "marker", ""),
        ],
    );
    Ok((doc.document("xmeml"), w.n.report()))
}

impl Writer<'_> {
    fn sequence(&mut self, s: &Sequence, depth: usize) -> Result<El> {
        let el = El::new("sequence").set("id", format!("sequence-{}", s.id));
        if !self.sequences.insert(s.id) {
            return Ok(el);
        }
        if depth > MAX_NESTING {
            return Err(InterchangeError::Unsupported("Sequences are nested too deeply for this format. Render the inner ones first.".into()));
        }
        let rate = s.settings.rate;
        if !timebase(rate).2 {
            self.n.changed.about(format!("This format has no {} frames a second, so {} is written", look::short(rate.fps()), timebase(rate).0), &s.name);
        }
        let video: Vec<&Track> = s.tracks_of(TrackKind::Video).map(|t| &**t).collect();
        let audio: Vec<&Track> = s.tracks_of(TrackKind::Audio).map(|t| &**t).collect();
        // Links name clips by id and by place, so all places come first.
        let mut items: HashMap<Id, Vec<Item>> = HashMap::new();
        let mut linked: BTreeMap<Id, Vec<Item>> = BTreeMap::new();
        let mut number = |c: &Clip, media: &'static str, track: usize, index: &mut usize| {
            self.items += 1;
            *index += 1;
            let i = Item { id: format!("clipitem-{}", self.items), media, track, index: *index };
            items.entry(c.id).or_default().push(i.clone());
            if let Some(l) = c.link {
                linked.entry(l).or_default().push(i);
            }
        };
        for (i, t) in video.iter().enumerate() {
            let mut index = 0;
            t.clips.iter().filter(|c| writable(c)).for_each(|c| number(c, "video", i + 1, &mut index));
        }
        for (i, t) in audio.iter().enumerate() {
            for half in 0..2 {
                let mut index = 0;
                t.clips.iter().filter(|c| writable(c) && half < channels(self.p, c)).for_each(|c| number(c, "audio", i * 2 + half + 1, &mut index));
            }
        }
        let mut picture = El::new("video");
        picture.add(El::new("format").with(picture_el(rate, s.settings.width, s.settings.height)));
        for t in &video {
            let mut e = El::new("track").set("MZ.TrackName", &t.name);
            self.track(s, t, 0, &items, &linked, &mut e, depth)?;
            picture.add(e);
        }
        let mut sound = El::new("audio").with(El::leaf("numOutputChannels", 2));
        let depth_el = El::new("samplecharacteristics").with(El::leaf("depth", 16)).with(El::leaf("samplerate", s.settings.sample_rate));
        sound.add(El::new("format").with(depth_el));
        for t in &audio {
            for half in 0..2 {
                let mut e = El::new("track")
                    .set("MZ.TrackName", &t.name)
                    .set("currentExplodedTrackIndex", half)
                    .set("totalExplodedTrackCount", 2)
                    .set("premiereTrackType", "Stereo");
                self.track(s, t, half, &items, &linked, &mut e, depth)?;
                e.add_leaf("outputchannelindex", half + 1);
                sound.add(e);
            }
        }
        for t in s.tracks_of(TrackKind::Caption).filter(|t| !t.clips.is_empty()) {
            self.n.lost.about(format!("Caption track with {}. Export it as SRT or VTT too", count(t.clips.len(), "caption")), &t.name);
        }
        if s.tracks.iter().any(|t| t.solo) {
            self.n.lost.say("Solo buttons on tracks");
        }
        notes::sequence_losses(&mut self.n, s, true);
        let mut el = el
            .with(El::leaf("name", &s.name))
            .with(El::leaf("duration", s.duration()))
            .with(rate_el(rate))
            .with(timecode_el(0, rate, true))
            .with(El::new("media").with(picture).with(sound));
        for m in &s.markers {
            self.tally.add("marker");
            let (r, g, b) = COLORS.get(m.color as usize).copied().unwrap_or(COLORS[0]);
            let color = El::new("color").with(El::leaf("alpha", 255)).with(El::leaf("red", r)).with(El::leaf("green", g)).with(El::leaf("blue", b));
            el.add(
                El::new("marker")
                    .with(El::leaf("comment", &m.note))
                    .with(El::leaf("name", &m.name))
                    .with(El::leaf("in", m.frame))
                    .with(El::leaf("out", if m.duration > 0 { m.frame + m.duration } else { -1 }))
                    .with(color),
            );
        }
        Ok(el)
    }

    #[allow(clippy::too_many_arguments)]
    fn track(
        &mut self,
        s: &Sequence,
        t: &Track,
        half: usize,
        items: &HashMap<Id, Vec<Item>>,
        linked: &BTreeMap<Id, Vec<Item>>,
        out: &mut El,
        depth: usize,
    ) -> Result<()> {
        let sound = t.kind == TrackKind::Audio;
        // One transition can start and one can end at the edge of each clip.
        let mut before: HashMap<Id, (&Transition, i64, i64)> = HashMap::new();
        let mut after: HashMap<Id, (&Transition, i64, i64)> = HashMap::new();
        for x in &t.transitions {
            let Some((a, b)) = t.transition_span(x) else { continue };
            if let Some(r) = x.right {
                before.insert(r, (x, a, b));
            }
            if let Some(l) = x.left {
                after.insert(l, (x, a, b));
            }
        }
        let mut done: HashSet<Id> = HashSet::new();
        for c in &t.clips {
            if !writable(c) {
                self.skip(c);
                continue;
            }
            if sound && half >= channels(self.p, c) {
                continue;
            }
            let (head, tail) = (before.get(&c.id).copied(), after.get(&c.id).copied());
            if let Some((x, a, b)) = head.filter(|h| done.insert(h.0.id)) {
                self.transition(x, a, b, s.settings.rate, sound, half, out);
            }
            let mine = &items[&c.id];
            let item = &mine[if sound { half.min(mine.len() - 1) } else { 0 }];
            // Room for the clip to run on under its transitions.
            let reach = (head.map_or(0, |h| c.start - h.1), tail.map_or(0, |h| h.2 - c.end()));
            let e = self.clip(s, t, c, half, item, (head.is_some(), tail.is_some()), reach, depth)?;
            let mut e = e;
            let mut group: Vec<Item> = c.link.and_then(|l| linked.get(&l)).cloned().unwrap_or_else(|| mine.clone());
            if group.len() > 1 {
                group.sort_by_key(|i| (i.media != "video", i.track, i.index));
                for i in &group {
                    let mut l = El::new("link")
                        .with(El::leaf("linkclipref", &i.id))
                        .with(El::leaf("mediatype", i.media))
                        .with(El::leaf("trackindex", i.track))
                        .with(El::leaf("clipindex", i.index));
                    if i.media == "audio" {
                        l.add_leaf("groupindex", 1);
                    }
                    e.add(l);
                }
            }
            out.add(e);
            if let Some((x, a, b)) = tail.filter(|h| done.insert(h.0.id)) {
                self.transition(x, a, b, s.settings.rate, sound, half, out);
            }
        }
        out.add_leaf("enabled", yes(!(t.hidden || t.muted))).add_leaf("locked", yes(t.locked));
        Ok(())
    }

    fn skip(&mut self, c: &Clip) {
        let what = match &c.content {
            Content::Generator { kind } => format!("Generated clip '{}'. Render it to a file to take it along", notes::generator_name(kind)),
            Content::Adjustment => "Adjustment layers and their effects".into(),
            Content::Camera => "Cameras".into(),
            Content::Null => "Empty parent layers".into(),
            _ => "Clips of a kind this format does not have".into(),
        };
        self.n.lost.about(what, &name_of(self.p, c));
    }

    #[allow(clippy::too_many_arguments)]
    fn transition(&mut self, x: &Transition, a: i64, b: i64, rate: Rate, sound: bool, half: usize, out: &mut El) {
        let cut = match (x.left.is_some(), x.right.is_some()) {
            (true, false) => "end-black",
            (false, true) => "start-black",
            _ => match x.align {
                Align::Start => "start",
                Align::End => "end",
                Align::Center => "center",
            },
        };
        let mut name = notes::transition_name(&x.kind);
        let color = x.params.get("color").map(|c| look::hex(c.value.color())).unwrap_or_else(|| "#000000".into());
        let own = if sound { x.kind == "crossfade" } else { x.kind == "cross_dissolve" };
        if x.kind == "dip_to_color" && (color == "#000000" || color == "#ffffff") {
            name = if color == "#000000" { "Dip to Black" } else { "Dip to White" }.into();
        }
        if half == 0 {
            self.tally.add("transition");
            if !own {
                self.n.changed.say(format!("Transition '{name}' is written as a cross dissolve that carries its name"));
            }
            if x.ease != Ease::Linear {
                self.n.lost.say("Easing of transitions");
            }
        }
        let effect = if sound {
            effect_el("Cross Fade (+3dB)", "KGAudioTransCrossFade3dB", "Dissolve", "transition", "audio")
        } else {
            let mut e = effect_el(if own { "Cross Dissolve" } else { &name }, "Cross Dissolve", "Dissolve", "transition", "video");
            e.add_leaf("wipecode", 0).add_leaf("wipeaccuracy", 100).add_leaf("startratio", 0).add_leaf("endratio", 1).add_leaf("reverse", "FALSE");
            e
        };
        out.add(
            El::new("transitionitem").with(El::leaf("start", a)).with(El::leaf("end", b)).with(El::leaf("alignment", cut)).with(rate_el(rate)).with(effect),
        );
    }

    fn place(&mut self, s: &Sequence, c: &Clip, sound: bool, head: i64) -> Place {
        let seq = s.settings.rate;
        let sr = s.settings.sample_rate;
        let resolve = self.target == Target::Resolve;
        let still = Place { rate: seq, at: Rat::frame(head.max(0), seq), total: None, remap: None };
        let (length, own, offset) = match &c.content {
            Content::Sequence { sequence } => (self.p.sequence(*sequence).map_or(0.0, |q| q.settings.rate.seconds(q.duration())), seq, 0.0),
            _ => match source(self.p, c, sound) {
                Some((m, _)) if m.kind == MediaKind::Image => return still,
                Some((m, offset)) => (m.info.duration, self.own_rate(m, seq), offset),
                None => return still,
            },
        };
        let rates = [own, seq];
        let src = Rat::seconds(c.src_in + offset, &rates, sr);
        let whole = Rat::seconds(length.max(c.src_in + offset + c.source_span(seq)), &rates, sr);
        // The format lets each clip name the rate its numbers count in. Resolve is said to count them at the rate of
        // the file all the same, so for it both are made equal.
        let clock = if resolve && timebase(own).2 { own } else { seq };
        if c.speed.freeze {
            return Place { rate: clock, at: src, total: None, remap: None };
        }
        if c.speed.is_normal() {
            // Moves are timed in frames of the sequence, so only plain clips can use the rate of their file.
            let moves = c.transform.values().chain(c.audio.params.values()).any(|q| q.animated());
            let fits = timebase(own).2 && !moves && !sound;
            return Place { rate: if fits { own } else { clock }, at: src, total: Some(whole), remap: None };
        }
        let blend = c.speed.fill == FrameFill::Blend;
        let fps = Rat::rate(clock);
        let key = |when: Rat, value: Rat, flags: &[&str]| {
            let mut k = El::new("keyframe").with(El::leaf("when", (when * fps).round())).with(El::leaf("value", look::short((value * fps).f64())));
            if !flags.is_empty() {
                k.add_leaf("speedvirtualkf", "TRUE");
                flags.iter().for_each(|f| {
                    k.add_leaf(f, "TRUE");
                });
            }
            k
        };
        let mut e = effect_el("Time Remap", "timeremap", "motion", "motion", "video");
        let long = Rat::frame(c.duration, seq);
        let (at, total, keys, percent) = if c.speed.ramp.as_ref().is_none_or(|r| r.keys.is_empty()) {
            let r = Rat::approx(c.speed.rate, 100_000);
            let (at, total) = (if c.speed.reverse { (whole - src - long * r).max(Rat::ZERO) / r } else { src / r }, whole / r);
            let v = |t: Rat| if c.speed.reverse { whole - t * r } else { t * r };
            let keys = vec![
                key(Rat::ZERO, v(Rat::ZERO), &["speedkfstart"]),
                key(at, v(at), &["speedkfin"]),
                key(at + long, v(at + long), &["speedkfout"]),
                key(total, v(total), &["speedkfend"]),
            ];
            (at, total, keys, r.f64() * 100.0)
        } else {
            let pts = curve::speed_points(c, seq);
            let lag = Rat::seconds(offset, &rates, sr);
            let pts: Vec<(Rat, Rat)> = pts.iter().map(|(f, v)| (Rat::frame(*f, seq), Rat::approx(*v, 10_000_000) + lag)).collect();
            // The source before and after the clip plays at normal speed, so handles exist.
            let (first, last) = (pts[0].1, pts[pts.len() - 1].1);
            let (before, after) = if c.speed.reverse { (whole - first, last) } else { (first, whole - last) };
            let at = Rat::int(before.max(Rat::ZERO).frames(clock)) / fps;
            let total = at + long + Rat::int(after.max(Rat::ZERO).frames(clock)) / fps;
            let (low, high) = if c.speed.reverse { (whole, Rat::ZERO) } else { (Rat::ZERO, whole) };
            let mut keys = vec![];
            if at.is_positive() {
                keys.push(key(Rat::ZERO, low, &["speedkfstart"]));
            }
            for (i, (t, v)) in pts.iter().enumerate() {
                let flags: &[&str] = if i == 0 {
                    &["speedkfin"]
                } else if i + 1 == pts.len() {
                    &["speedkfout"]
                } else {
                    &[]
                };
                keys.push(key(at + *t, *v, flags));
            }
            if total > at + long {
                keys.push(key(total, high, &["speedkfend"]));
            }
            self.n.changed.about("Speed ramps are written as short pieces of constant speed", &name_of(self.p, c));
            (at, total, keys, c.source_span(seq) * seq.fps() / c.duration as f64 * 100.0)
        };
        let varies = percent != c.speed.rate * 100.0 && c.speed.ramp.is_some();
        e.add(param_text("variablespeed", "variablespeed", varies as u8));
        e.add(Setting::still("speed", "speed", Some((-100_000.0, 100_000.0)), percent).el(&|t| t));
        e.add(param_text("reverse", "reverse", yes(c.speed.reverse)));
        e.add(param_text("frameblending", "frameblending", yes(blend)));
        let mut graph = El::new("parameter")
            .with(El::leaf("parameterid", "graphdict"))
            .with(El::leaf("name", "graphdict"))
            .with(El::leaf("valuemin", 0))
            .with(El::leaf("valuemax", (whole * fps).round()))
            .with(El::leaf("value", 0));
        graph.children.extend(keys);
        graph.add(El::new("interpolation").with(El::leaf("name", "FCPCurve")));
        e.add(graph);
        Place { rate: clock, at, total: Some(total), remap: Some(El::new("filter").with(e)) }
    }

    #[allow(clippy::too_many_arguments)]
    fn clip(&mut self, s: &Sequence, t: &Track, c: &Clip, half: usize, item: &Item, cuts: (bool, bool), reach: (i64, i64), depth: usize) -> Result<El> {
        let seq = s.settings.rate;
        let sound = t.kind == TrackKind::Audio;
        let who = name_of(self.p, c);
        let generator = matches!(c.content, Content::Generator { .. });
        let place = self.place(s, c, sound, reach.0);
        // -1 says the clip runs under the transition. Without enough source the real frame is written instead.
        let head = cuts.0 && !(place.at - Rat::frame(reach.0, seq)).neg().is_positive();
        let tail = cuts.1 && place.total.is_none_or(|d| place.at + Rat::frame(c.duration + reach.1, seq) <= d);
        let raw = if head { place.at - Rat::frame(reach.0, seq) } else { place.at };
        let long = Rat::frame(c.duration + if head { reach.0 } else { 0 } + if tail { reach.1 } else { 0 }, seq);
        let first = raw.frames(place.rate);
        let last = first + long.frames(place.rate).max(1);
        let whole = place.total.map_or(last, |d| d.frames(place.rate).max(last));
        let mut e = El::new(if generator { "generatoritem" } else { "clipitem" }).set("id", &item.id);
        if sound {
            e = e.set("premiereChannelType", if channels(self.p, c) == 2 { "stereo" } else { "mono" });
        }
        let media = source(self.p, c, sound).map(|m| m.0);
        if let Some(m) = media {
            e.add_leaf("masterclipid", format!("masterclip-{}", m.id));
        }
        e.add_leaf("name", &who).add_leaf("enabled", yes(c.enabled)).add_leaf("duration", whole).add(rate_el(place.rate));
        e.add_leaf("start", if head { -1 } else { c.start }).add_leaf("end", if tail { -1 } else { c.end() });
        e.add_leaf("in", first).add_leaf("out", last);
        if !generator {
            e.add_leaf("pproTicksIn", (raw * Rat::int(TICKS)).round()).add_leaf("pproTicksOut", ((raw + long) * Rat::int(TICKS)).round());
        }
        let shown = if half == 0 { &mut self.tally } else { &mut Tally::default() };
        match &c.content {
            Content::Sequence { .. } => shown.add("nested"),
            Content::Generator { kind } if kind == "solid" => shown.add("solid"),
            Content::Generator { .. } => shown.add("title"),
            _ => shown.add("clip"),
        }
        if !c.speed.is_normal() || c.speed.freeze {
            shown.add("speed");
        }
        if !sound {
            e.add_leaf("anamorphic", "FALSE");
            if !generator {
                e.add_leaf("alphatype", if media.is_some_and(|m| m.info.has_alpha) { "straight" } else { "none" });
            }
            if let Some(b) = blend_name(c.blend).filter(|_| c.blend != Blend::Normal) {
                e.add_leaf("compositemode", b);
            }
        }
        if c.speed.freeze {
            e.add_leaf("stillframe", "TRUE").add_leaf("stillframeoffset", place.at.frames(place.rate));
            if half == 0 {
                self.n.changed.about("Freeze frames are written as still frames, which some programs play as moving picture", &who);
            }
        }
        match &c.content {
            Content::Sequence { sequence } => {
                if let Some(q) = self.p.sequence(*sequence) {
                    let q = self.sequence(&q.clone(), depth + 1)?;
                    e.add(q);
                }
            }
            Content::Generator { .. } => self.generator(c, &mut e),
            _ => {
                if matches!(c.content, Content::Multicam { .. }) && half == 0 {
                    self.n.changed.about("Multicam clips become the camera that is shown", &who);
                }
                if let Some(m) = media {
                    let f = self.file(m, seq);
                    e.add(f);
                }
            }
        }
        if sound {
            e.add(El::new("sourcetrack").with(El::leaf("mediatype", "audio")).with(El::leaf("trackindex", half + 1)));
            if media.is_some_and(|m| m.info.channels > 2) && half == 0 {
                self.n.changed.about("Only the first two channels of files with more channels are used", &who);
            }
        }
        let when = |t: i64| (place.at * Rat::rate(place.rate)).round() + Rat::frame(t, seq).frames(place.rate);
        if let Some(r) = place.remap {
            e.add(r);
        }
        let filters = if sound { self.levels(t, c, seq.fps(), half == 0) } else { self.motion(s, c, seq.fps()) };
        for (name, id, category, settings) in filters {
            let mut f = effect_el(name, id, category, category, if sound { "audio" } else { "video" });
            settings.iter().for_each(|p| {
                f.add(p.el(&when));
            });
            e.add(El::new("filter").with(f));
        }
        if let Some(l) = notes::label_name(c.label) {
            e.add(El::new("labels").with(El::leaf("label2", l)));
        }
        if !c.note.is_empty() {
            e.add(El::new("comments").with(El::leaf("mastercomment1", &c.note)));
        }
        if half == 0 {
            notes::clip_losses(&mut self.n.lost, self.p, t.kind, c, &CAN);
        }
        Ok(e)
    }

    /// The rate a file counts in. A sound file has none, so for Resolve it takes the one of the timeline.
    fn own_rate(&self, m: &MediaItem, seq: Rate) -> Rate {
        let r = m.info.rate;
        if r.den == 0 || r.num == 0 || self.target == Target::Resolve && !m.info.has_video && m.kind == MediaKind::Audio { seq } else { r }
    }

    fn file(&mut self, m: &MediaItem, seq: Rate) -> El {
        let e = El::new("file").set("id", format!("file-{}", m.id));
        if !self.files.insert(m.id) {
            return e;
        }
        notes::media_losses(&mut self.n.lost, m);
        let i = &m.info;
        let rate = self.own_rate(m, seq);
        let resolve = self.target == Target::Resolve;
        // Resolve is said to look for files by their full name, and to want a second slash after the host.
        let name = if resolve && !m.path.is_empty() { path::file_name(&m.path) } else { &m.name };
        let url = path::to_url(&m.path, if resolve && m.path.starts_with('/') { "file://localhost/" } else { "file://localhost" });
        let mut e = e.with(El::leaf("name", name)).with(El::leaf("pathurl", url)).with(rate_el(rate));
        let still = m.kind == MediaKind::Image;
        if !still {
            e.add_leaf("duration", (i.duration * rate.fps()).round() as i64);
            let mut t = timecode_el(media_start(m).frames(rate), rate, media_drop(m));
            if let Some(r) = media_reel(m) {
                t.add(El::new("reel").with(El::leaf("name", r)));
            }
            e.add(t);
        }
        let mut media = El::new("media");
        if i.has_video || still {
            let mut v = El::new("video");
            if !still {
                v.add_leaf("duration", (i.duration * rate.fps()).round() as i64);
            } else {
                v.add_leaf("stillframe", "TRUE");
            }
            v.add(picture_el(rate, i.width, i.height));
            media.add(v);
        }
        if i.has_audio {
            let sr = if i.sample_rate > 0 { i.sample_rate } else { 48000 };
            let c = El::new("samplecharacteristics").with(El::leaf("depth", 16)).with(El::leaf("samplerate", sr));
            media.add(El::new("audio").with(c).with(El::leaf("channelcount", i.channels.max(1))));
        }
        e.add(media);
        e
    }

    fn generator(&mut self, c: &Clip, e: &mut El) {
        let Content::Generator { kind } = &c.content else { return };
        let Some(def) = registry::generator(kind) else { return };
        let get = |k: &str| look::fixed(&c.params, def, k);
        if kind == "solid" {
            let mut f = effect_el("Color", "Color", "Matte", "generator", "video");
            f.add(param_color("fillcolor", "Color", get("color").color()));
            e.add(f);
            return;
        }
        let who = name_of(self.p, c);
        for l in look::title_losses(c) {
            self.n.lost.about(l, &who);
        }
        for (k, what) in [
            ("stroke", "Outline of titles"),
            ("shadow_blur", "Shadow of titles"),
            ("letter_spacing", "Letter spacing of titles"),
            ("tracking", "Letter spacing of titles"),
        ] {
            if def.param(k).is_some() && get(k) != def.param(k).unwrap().default_value() {
                self.n.lost.about(what, &who);
            }
        }
        if kind == "counter" {
            self.n.changed.about("Counters become text with their last number", &who);
        }
        let bold = get("weight").num() >= 600.0;
        let style = 1 + bold as u8 + 2 * get("italic").bool() as u8;
        let align = match get("align").text().as_str() {
            "left" => 1,
            "right" => 3,
            _ => 2,
        };
        let mut f = effect_el("Text", "Text", "Text", "generator", "video");
        f.add(param_text("str", "Text", look::title_text(c).replace('\n', "\r")));
        f.add(param_text("fontname", "Font", get("font").text()));
        f.add(Setting::still("fontsize", "Size", Some((0.0, 1000.0)), get("size").num()).el(&|t| t));
        f.add(param_text("fontstyle", "Style", style)).add(param_text("fontalign", "Alignment", align));
        f.add(param_color("fontcolor", "Font Color", get("color").color()));
        f.add(Setting { id: "origin", name: "Origin", limits: None, base: vec![0.0, 0.0], keys: vec![] }.el(&|t| t));
        e.add(f);
    }

    fn motion(&mut self, s: &Sequence, c: &Clip, fps: f64) -> Vec<(&'static str, &'static str, &'static str, Vec<Setting<'static>>)> {
        let who = name_of(self.p, c);
        let (w, h) = (s.settings.width as f64, s.settings.height as f64);
        let own = look::native_size(self.p, s, c);
        let get = |k: &str| look::fixed(&c.transform, &registry::TRANSFORM, k);
        let fit = get("fit").text();
        let k = look::fit_scale(&fit, own, (w, h)).unwrap_or_else(|| {
            self.n.lost.about("Stretch to fill the frame unevenly. The picture fits inside it instead", &who);
            (w / own.0).min(h / own.1)
        });
        let mut easing = false;
        let mut read = |key: &str, tol: f64, f: &dyn Fn(&[f64]) -> Vec<f64>| -> (Vec<f64>, Vec<(i64, Vec<f64>)>) {
            let base = f(&get(key).list());
            let keys = c.transform.get(key).and_then(|q| curve::bake(q, c.duration, fps, tol));
            easing |= keys.as_ref().is_some_and(|b| b.flattened);
            (base, keys.map_or(vec![], |b| b.keys.iter().map(|(t, v)| (*t, f(v))).collect()))
        };
        let scale = read("scale", 0.1, &|v| vec![v.get(1).copied().unwrap_or(v[0]) * k]);
        let rotation = read("rotation", 0.05, &|v| v.to_vec());
        let center = read("position", 0.25, &|v| vec![v[0] / w, v[1] / h]);
        let anchor = read("anchor", 0.25, &|v| vec![v[0] / k / w, v[1] / k / h]);
        let opacity = read("opacity", 0.25, &|v| v.to_vec());
        let crop: Vec<_> = [("crop_left", "left", "Left"), ("crop_right", "right", "Right"), ("crop_top", "top", "Top"), ("crop_bottom", "bottom", "Bottom")]
            .map(|(key, id, name)| (id, name, read(key, 0.1, &|v| v.to_vec())))
            .into();
        let uneven = |v: &[f64]| v.len() > 1 && (v[0] - v[1]).abs() > 1e-6;
        if uneven(&get("scale").list()) || c.transform.get("scale").is_some_and(|q| q.keys.iter().any(|k| uneven(&k.v.list()))) {
            self.n.lost.about("Different scale for width and height. The height is used for both", &who);
        }
        if easing {
            self.n.changed.about("Eased moves are written as straight keyframes that follow the same path", &who);
        }
        if center.1.len() > 2 && get("spatial_curve").bool() {
            self.n.changed.about("Curved motion paths become straight lines between keyframes", &who);
        }
        let one = |id, name, limits, v: (Vec<f64>, Vec<(i64, Vec<f64>)>)| Setting { id, name, limits, base: v.0, keys: v.1 };
        let mut out = vec![];
        let moved = |v: &(Vec<f64>, Vec<(i64, Vec<f64>)>), rest: f64| !v.1.is_empty() || v.0.iter().any(|x| (x - rest).abs() > 1e-9);
        if moved(&scale, 100.0) || moved(&rotation, 0.0) || moved(&center, 0.0) || moved(&anchor, 0.0) {
            out.push((
                "Basic Motion",
                "basic",
                "motion",
                vec![
                    one("scale", "Scale", Some((0.0, 1000.0)), scale),
                    one("rotation", "Rotation", Some((-8640.0, 8640.0)), rotation),
                    one("center", "Center", None, center),
                    one("centerOffset", "Anchor Point", None, anchor),
                ],
            ));
        }
        if crop.iter().any(|c| moved(&c.2, 0.0)) {
            out.push(("Crop", "crop", "motion", crop.into_iter().map(|(id, name, v)| one(id, name, Some((0.0, 100.0)), v)).collect()));
        }
        if moved(&opacity, 100.0) {
            out.push(("Opacity", "opacity", "motion", vec![one("opacity", "opacity", Some((0.0, 100.0)), opacity)]));
        }
        if !out.is_empty() {
            self.tally.add("motion");
        }
        out
    }

    fn levels(&mut self, t: &Track, c: &Clip, fps: f64, say: bool) -> Vec<(&'static str, &'static str, &'static str, Vec<Setting<'static>>)> {
        let (volume, pan) = (look::volume(c, t, fps), look::pan(c, t, fps));
        let (fade_in, fade_out) = (look::fade(c, "fade_in"), look::fade(c, "fade_out"));
        let level = |f: i64| match &volume.keys {
            Some(k) => curve::keyed(k.keys.iter().map(|(t, v)| (*t, Value::Num(v[0]))).collect()).at(f as f64, fps).num(),
            None => volume.base,
        };
        let mut keys: Vec<(i64, Vec<f64>)> = volume.keys.iter().flat_map(|k| &k.keys).map(|(t, v)| (*t, vec![look::gain(v[0])])).collect();
        if fade_in + fade_out > 0 {
            let (a, b) = (fade_in, (c.duration - fade_out).max(fade_in));
            let held = keys.len();
            keys.retain(|k| (fade_in == 0 || k.0 > a) && (fade_out == 0 || k.0 < b));
            if held > keys.len() && say {
                self.n.changed.about("Volume keyframes inside a fade are left out", &name_of(self.p, c));
            }
            if fade_in > 0 {
                keys.extend([(0, vec![0.0]), (a, vec![look::gain(level(a))])]);
            }
            if fade_out > 0 {
                keys.extend([(b, vec![look::gain(level(b))]), (c.duration, vec![0.0])]);
            }
            keys.sort_by_key(|k| k.0);
            keys.dedup_by_key(|k| k.0);
        }
        if say {
            let who = name_of(self.p, c);
            if volume.track || pan.track {
                self.n.changed.about("Track volume and pan are written into the clips", &t.name);
            }
            if volume.keys.as_ref().is_some_and(|k| k.flattened) || pan.keys.as_ref().is_some_and(|k| k.flattened) {
                self.n.changed.about("Eased volume is written as straight keyframes that follow the same path", &who);
            }
            if volume.base > 12.0 || volume.keys.as_ref().is_some_and(|k| k.keys.iter().any(|v| v.1[0] > 12.0)) {
                self.n.changed.about("Volume above +12 dB is limited to +12 dB", &who);
            }
        }
        let mut out = vec![];
        if !keys.is_empty() || volume.base != 0.0 {
            let base = vec![look::gain(volume.base)];
            out.push(("Audio Levels", "audiolevels", "audiolevels", vec![Setting { id: "level", name: "Level", limits: Some((0.0, LOUDEST)), base, keys }]));
        }
        if pan.keys.is_some() || pan.base != 0.0 {
            let keys = pan.keys.map_or(vec![], |k| k.keys);
            out.push(("Audio Pan", "audiopan", "audiopan", vec![Setting { id: "pan", name: "Pan", limits: Some((-1.0, 1.0)), base: vec![pan.base], keys }]));
        }
        if !out.is_empty() && say {
            self.tally.add("sound");
        }
        out
    }
}

fn writable(c: &Clip) -> bool {
    match &c.content {
        Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. } => true,
        Content::Generator { kind } => matches!(kind.as_str(), "solid" | "title" | "counter"),
        _ => false,
    }
}

fn channels(p: &Project, c: &Clip) -> usize {
    source(p, c, true).map_or(2, |(m, _)| if m.info.channels == 1 { 1 } else { 2 })
}

fn truth(e: &El, path: &str) -> Option<bool> {
    e.value(path).map(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

fn number(t: &str) -> Option<f64> {
    // The documentation itself shows values such as `--0.27`.
    let t = t.trim();
    let t = if t.starts_with("--") { &t[1..] } else { t };
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn num(e: &El, path: &str) -> Option<f64> {
    e.value(path).and_then(number)
}

fn frame(e: &El, path: &str) -> Option<i64> {
    num(e, path).filter(|v| v.abs() < 1e12).map(|v| v.round() as i64)
}

fn rate_of(e: &El) -> Option<Rate> {
    let r = e.child("rate")?;
    let base = num(r, "timebase").filter(|b| (1.0..=1000.0).contains(b))?;
    if base.fract() != 0.0 {
        return Some(Rate::from_fps(base));
    }
    Some(if truth(r, "ntsc") == Some(true) { Rate::new(base as u32 * 1000, 1001) } else { Rate::new(base as u32, 1) })
}

fn color_of(v: &El) -> Option<[f64; 4]> {
    let g = |k: &str| num(v, k);
    Some([g("red")?, g("green")?, g("blue")?, g("alpha").unwrap_or(255.0)])
}

fn near_color(r: f64, g: f64, b: f64) -> u8 {
    let far = |c: &(u8, u8, u8)| (c.0 as f64 - r).powi(2) + (c.1 as f64 - g).powi(2) + (c.2 as f64 - b).powi(2);
    (0..COLORS.len()).min_by(|x, y| far(&COLORS[*x]).total_cmp(&far(&COLORS[*y]))).unwrap_or(0) as u8
}

struct Reader<'a> {
    b: Builder,
    /// The fullest element for each name and id. Later ones may only point at it.
    whole: HashMap<(&'a str, &'a str), &'a El>,
    done: HashMap<String, Id>,
    open: Vec<String>,
    linked: bool,
}

/// What links and stereo pairs need to know about a clip that was read.
struct Seen {
    clip: Clip,
    ids: Vec<String>,
    refs: Vec<String>,
    places: Vec<(char, usize, usize)>,
    here: (char, usize, usize),
    channel: Option<i64>,
}

pub fn read(root: &El, file: &Path) -> Result<(Project, Report)> {
    let bad = |reason: &str| InterchangeError::Parse { format: FORMAT, reason: reason.into() };
    let mut whole: HashMap<(&str, &str), &El> = HashMap::new();
    let mut linked = false;
    root.walk(&mut |e| {
        linked |= e.name == "link";
        if let Some(id) = e.attr("id") {
            let best = whole.entry((&e.name, id)).or_insert(e);
            if e.children.len() > best.children.len() {
                *best = e;
            }
        }
    });
    let mut r = Reader { b: Builder::new(file), whole, done: HashMap::new(), open: vec![], linked };
    let mut found: Vec<Id> = vec![];
    if let Some(n) = root.value("project/name") {
        r.b.p.name = n.into();
    }
    r.container(root, None, &mut found, 0);
    let Some(active) = found.first().copied() else {
        let clips = root.children.iter().any(|c| c.name == "clip") || root.at("bin").is_some();
        return Err(bad(if clips { "it holds clips but no sequence" } else { "it holds no sequence" }));
    };
    let b = &mut r.b;
    let lines =
        [("clip", "clip", ""), ("nested", "nested sequence clip", ""), ("title", "title", ""), ("transition", "transition", ""), ("marker", "marker", "")];
    b.tally.keep(&mut b.notes.kept, &lines);
    r.b.finish(FORMAT, active)
}

impl<'a> Reader<'a> {
    /// The full element when this one only points at it.
    fn full(&self, e: &'a El) -> &'a El {
        match e.attr("id").and_then(|id| self.whole.get(&(e.name.as_str(), id))) {
            Some(w) if w.children.len() > e.children.len() => w,
            _ => e,
        }
    }

    /// A child of this element, or of the full element with the same id.
    fn part(&self, e: &'a El, name: &str) -> Option<&'a El> {
        e.child(name).or_else(|| self.full(e).child(name))
    }

    fn container(&mut self, e: &'a El, bin: Option<Id>, found: &mut Vec<Id>, depth: usize) {
        if depth > MAX_NESTING {
            return;
        }
        for c in &e.children {
            match c.name.as_str() {
                "project" | "children" => self.container(c, bin, found, depth + 1),
                "bin" => {
                    let id = self.b.id();
                    let name = c.value("name").unwrap_or("Bin").to_string();
                    self.b.p.bins.push(Bin { id, name, parent: bin });
                    self.container(c, Some(id), found, depth + 1);
                }
                "sequence" => {
                    if let Some(id) = self.sequence(c)
                        && !found.contains(&id)
                    {
                        found.push(id);
                    }
                }
                "clip" => {
                    let mut file = c.child("file");
                    c.walk(&mut |e| {
                        if file.is_none() && e.name == "file" {
                            file = Some(e);
                        }
                    });
                    if let Some(f) = file.map(|f| self.full(f)).filter(|f| f.value("pathurl").is_some()) {
                        let media = self.media(f, c.value("name").unwrap_or(""));
                        if let Some(m) = self.b.media_mut(media) {
                            m.bin = m.bin.or(bin);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn sequence(&mut self, e: &'a El) -> Option<Id> {
        let e = self.full(e);
        // Without an id the address tells sequences apart.
        let key = e.attr("id").map_or_else(|| format!("\0{:p}", e), str::to_string);
        if let Some(id) = self.done.get(&key) {
            return Some(*id);
        }
        if self.open.contains(&key) || self.open.len() >= MAX_NESTING {
            self.b.notes.lost.say("Nested sequences that contain themselves or are nested too deeply");
            return None;
        }
        self.open.push(key.clone());
        let id = self.read_sequence(e);
        self.open.pop();
        self.done.insert(key, id);
        Some(id)
    }

    fn read_sequence(&mut self, e: &'a El) -> Id {
        let id = self.b.id();
        let name = e.value("name").unwrap_or("").to_string();
        let rate = rate_of(e).or_else(|| e.at("media/video/format/samplecharacteristics").and_then(rate_of)).filter(|r| (5.0..=240.0).contains(&r.fps()));
        if rate.is_none() {
            self.b.notes.changed.about("Gives no usable frame rate, so VOUY used 30", &name);
        }
        let rate = rate.unwrap_or_default();
        let mut settings = SequenceSettings { rate, ..SequenceSettings::default() };
        match e.at("media/video/format/samplecharacteristics").and_then(|c| Some((num(c, "width")?, num(c, "height")?))) {
            Some((w, h)) => (settings.width, settings.height) = (w as u32, h as u32),
            None => self.b.notes.changed.about("Gives no frame size, so it is 1920 by 1080", &name),
        }
        if let Some(r) = e.at("media/audio/format/samplecharacteristics").and_then(|c| num(c, "samplerate")) {
            settings.sample_rate = if r < 1000.0 { r * 1000.0 } else { r } as u32;
        }
        if let Some(f) = e.child("timecode").and_then(|t| frame(t, "frame").or_else(|| rate.parse_timecode(t.value("string")?))).filter(|f| *f > 0) {
            self.b.notes.changed.about(format!("The timeline starts at {}. In VOUY it starts at zero", rate.timecode(f)), &name);
        }
        let frame_size = (settings.width as f64, settings.height as f64);
        let mut markers = vec![];
        let mut tracks: Vec<(Track, Vec<Seen>)> = vec![];
        for (path, kind, mark) in [("media/video", TrackKind::Video, 'V'), ("media/audio", TrackKind::Audio, 'A')] {
            let list: Vec<&'a El> = e.at(path).into_iter().flat_map(|m| m.children.iter().filter(|c| c.name == "track")).collect();
            for (i, t) in list.into_iter().enumerate() {
                let tid = self.b.id();
                let given = t.attr("MZ.TrackName").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
                let shown = tracks.iter().filter(|x| x.0.kind == kind).count() + 1;
                let mut track = Track::new(tid, kind, given.unwrap_or_else(|| format!("{mark}{shown}")));
                let off = truth(t, "enabled") == Some(false);
                (track.hidden, track.muted) = (off && kind == TrackKind::Video, off && kind == TrackKind::Audio);
                track.locked = truth(t, "locked") == Some(true);
                let seen = self.track(t, &mut track, rate, (mark, i + 1), frame_size, &mut markers);
                let twin = t.attr("currentExplodedTrackIndex").and_then(number).is_some_and(|i| i > 0.0);
                let last = tracks.len().checked_sub(1).filter(|l| tracks[*l].0.kind == TrackKind::Audio && kind == TrackKind::Audio);
                let left = match last {
                    Some(l) => join_channels(&mut tracks[l].1, seen, twin),
                    None => seen,
                };
                // The second half of a stereo track has nothing left once it is joined.
                if !(left.is_empty() && last.is_some() && (twin || !t.children.iter().all(|c| c.name != "clipitem"))) {
                    tracks.push((track, left));
                }
            }
        }
        self.links(&mut tracks);
        let mut ready: Vec<Track> = vec![];
        for (mut t, seen) in tracks {
            for s in &seen {
                let channel = s.channel.unwrap_or(1);
                if channel > 1 {
                    self.b.notes.changed.about(format!("Plays only channel {channel} of its file there. VOUY plays all channels"), &s.clip.name);
                }
            }
            t.clips = seen.into_iter().map(|s| Arc::new(s.clip)).collect();
            ready.push(t);
        }
        if !self.linked {
            link_pairs(&mut self.b, &mut ready);
        }
        for m in e.all("marker") {
            self.marker(m, |f| Some(Rat::frame(f, rate).frames(rate)), &mut markers);
        }
        markers.sort_by_key(|m| m.frame);
        self.b.sequence(id, &name, settings, ready, markers);
        id
    }

    fn marker(&mut self, m: &El, place: impl Fn(i64) -> Option<i64>, out: &mut Vec<Marker>) {
        let Some(at) = frame(m, "in").filter(|f| *f >= 0).and_then(&place) else { return };
        let end = frame(m, "out").filter(|f| *f >= 0).and_then(&place).unwrap_or(at);
        let rgb = m.child("color").and_then(color_of).map(|c| (c[0], c[1], c[2])).or_else(|| {
            let c = num(m, "pproColor")? as u32;
            Some(((c & 255) as f64, (c >> 8 & 255) as f64, (c >> 16 & 255) as f64))
        });
        let color = rgb.map_or(0, |(r, g, b)| near_color(r, g, b));
        let k = self.b.marker(at, (end - at).max(0), m.value("name").unwrap_or(""), m.value("comment").unwrap_or(""), color);
        self.b.tally.add("marker");
        out.push(k);
    }

    fn track(&mut self, t: &'a El, track: &mut Track, rate: Rate, at: (char, usize), size: (f64, f64), markers: &mut Vec<Marker>) -> Vec<Seen> {
        let items: Vec<&'a El> = t.children.iter().filter(|c| matches!(c.name.as_str(), "clipitem" | "generatoritem" | "transitionitem")).collect();
        let span = |e: &El| Some((frame(e, "start")?, frame(e, "end")?));
        let mut out: Vec<Seen> = vec![];
        // Item number, clip id and the edges as written.
        let mut placed: Vec<(usize, Id, Option<i64>, Option<i64>)> = vec![];
        let mut index = 0;
        for (i, e) in items.iter().enumerate().filter(|(_, e)| e.name != "transitionitem") {
            index += 1;
            let near = |j: Option<usize>| j.and_then(|j| items.get(j)).filter(|x| x.name == "transitionitem").and_then(|x| span(x));
            let own = rate_of(self.full(e)).unwrap_or(rate);
            let (given_start, given_end) = (frame(e, "start").filter(|f| *f >= 0), frame(e, "end").filter(|f| *f >= 0));
            let (from, to) = (self.part(e, "in").and_then(|v| number(&v.text)), self.part(e, "out").and_then(|v| number(&v.text)));
            let used =
                from.filter(|f| *f >= 0.0).zip(to.filter(|f| *f >= 0.0)).map(|(a, b)| Rat::approx(b - a, 1000) / Rat::rate(own)).filter(|d| d.is_positive());
            let before = near(i.checked_sub(1)).map(|x| x.0);
            let after = near(Some(i + 1)).map(|x| x.1);
            let end = given_end.or(after);
            let start = given_start.or(before).or_else(|| Some(end? - used?.frames(rate))).or_else(|| out.last().map(|s: &Seen| s.clip.end())).unwrap_or(0);
            let end = end.unwrap_or_else(|| start + used.map_or(0, |d| d.frames(rate)));
            if end <= start || end - start > MAX_FRAMES || start.abs() > MAX_FRAMES {
                self.b.notes.lost.about("Clips with no length or an impossible place", e.value("name").unwrap_or(""));
                continue;
            }
            let Some(clip) = self.clip(e, track.kind, start, end - start, own, rate, size, markers) else { continue };
            placed.push((i, clip.id, given_start, given_end));
            let refs = e.all("link").filter_map(|l| l.value("linkclipref")).map(str::to_string).collect();
            let places = e
                .all("link")
                .filter_map(|l| {
                    let kind = if l.value("mediatype")?.eq_ignore_ascii_case("audio") { 'A' } else { 'V' };
                    Some((kind, frame(l, "trackindex")? as usize, frame(l, "clipindex")? as usize))
                })
                .collect();
            let channel = e.child("sourcetrack").filter(|s| s.value("mediatype") != Some("video")).and_then(|s| frame(s, "trackindex"));
            out.push(Seen { clip, ids: e.attr("id").map(str::to_string).into_iter().collect(), refs, places, here: (at.0, at.1, index), channel });
        }
        for (i, x) in items.iter().enumerate().filter(|(_, e)| e.name == "transitionitem") {
            self.transition(x, i, track, rate, &placed, &mut out);
        }
        out
    }

    fn transition(&mut self, x: &El, i: usize, track: &mut Track, rate: Rate, placed: &[(usize, Id, Option<i64>, Option<i64>)], clips: &mut [Seen]) {
        let name = x.value("effect/name").or(x.value("name")).unwrap_or("Cross Dissolve").to_string();
        let Some((a, b)) = frame(x, "start").zip(frame(x, "end")).filter(|(a, b)| b > a && b - a < MAX_FRAMES) else { return };
        let side = |j: Option<usize>| placed.iter().find(|p| Some(p.0) == j);
        let align = x.value("alignment").unwrap_or("center").to_ascii_lowercase();
        let (mut left, mut right) = (side(i.checked_sub(1)), side(Some(i + 1)));
        if align == "start-black" {
            left = None;
        }
        if align == "end-black" {
            right = None;
        }
        let middle = match align.as_str() {
            "start" | "start-black" => a,
            "end" | "end-black" => b,
            _ => a + (b - a) / 2,
        };
        // A frame that is written out says where the cut is better than the alignment does.
        let cut = match (left.and_then(|l| l.3), right.and_then(|r| r.2)) {
            (Some(l), Some(r)) if l == r => l,
            (Some(_), Some(_)) => middle,
            (Some(l), None) if right.is_some() => l,
            (None, Some(r)) if left.is_some() => r,
            _ => middle,
        };
        let mut touch = [None, None];
        for (k, who) in [left, right].into_iter().enumerate() {
            let Some(s) = who.and_then(|w| clips.iter_mut().find(|c| c.clip.id == w.1)) else { continue };
            let (from, to) = (s.clip.start, s.clip.end());
            // The clip runs under the whole transition. Only the part on its side of the cut is its own.
            if k == 0 && right.is_some() && to > cut && cut > from {
                trim_tail(&mut s.clip, rate, to - cut);
            }
            if k == 1 && left.is_some() && from < cut && cut < to {
                trim_head(&mut s.clip, rate, cut - from);
            }
            let edge = if k == 0 { s.clip.end() } else { s.clip.start };
            let meets = if left.is_some() && right.is_some() { edge == cut } else { edge >= a && edge <= b };
            touch[k] = meets.then_some(s.clip.id);
        }
        let sound = track.kind == TrackKind::Audio;
        if touch == [None, None] {
            if left.is_some() || right.is_some() {
                self.b.notes.lost.about("Transitions that touch no clip", &name);
            }
            return;
        }
        let (kind, params) = notes::transition_kind(&name).filter(|k| !sound || k.0 == "crossfade" || k.0 == "cross_dissolve").unwrap_or_else(|| {
            self.b.notes.changed.say(format!("Transition '{}' becomes a dissolve", name.chars().take(60).collect::<String>()));
            ("cross_dissolve", ParamMap::new())
        });
        let kind = if sound {
            "crossfade"
        } else if kind == "crossfade" {
            "cross_dissolve"
        } else {
            kind
        };
        let align = match (cut - a, b - cut) {
            (0, _) => Align::Start,
            (_, 0) => Align::End,
            _ => Align::Center,
        };
        let align = if touch[0].is_none() || touch[1].is_none() { Align::Center } else { align };
        let id = self.b.id();
        if track.kind == TrackKind::Video {
            self.b.tally.add("transition");
        }
        track.transitions.push(Transition { id, kind: kind.into(), left: touch[0], right: touch[1], duration: b - a, align, ease: Ease::Linear, params });
    }

    fn media(&mut self, f: &El, name: &str) -> Id {
        let rate = rate_of(f);
        let clock = f.child("timecode");
        let own = clock.and_then(rate_of).or(rate).unwrap_or_default();
        let text = clock.and_then(|t| t.value("string"));
        let drop = clock.and_then(|t| t.value("displayformat")).map(|d| !d.eq_ignore_ascii_case("NDF"));
        let read = text.and_then(|t| read_timecode(t, own, drop));
        let start = clock.and_then(|t| frame(t, "frame")).or(read.map(|r| r.0)).filter(|f| *f > 0).map(|f| Rat::frame(f, own));
        let drop = drop.or(read.map(|r| r.1));
        let mut info = MediaInfo { duration: rate.zip(num(f, "duration")).map_or(0.0, |(r, d)| d.max(0.0) / r.fps()), ..MediaInfo::default() };
        let (video, audio) = (f.at("media/video"), f.at("media/audio"));
        if let Some(c) = video.and_then(|v| v.child("samplecharacteristics")) {
            let size = |k: &str| num(c, k).filter(|v| (1.0..=32768.0).contains(v)).unwrap_or(0.0) as u32;
            (info.width, info.height) = (size("width"), size("height"));
        }
        if let Some(a) = audio {
            info.channels = num(a, "channelcount").filter(|c| (1.0..=64.0).contains(c)).unwrap_or(2.0) as u32;
            let r = num(a, "samplecharacteristics/samplerate").unwrap_or(48000.0);
            info.sample_rate = if r < 1000.0 { r * 1000.0 } else { r }.clamp(0.0, 1e6) as u32;
        }
        let known = f.child("media").is_some_and(|m| !m.children.is_empty());
        let url = f.value("pathurl").unwrap_or("");
        let still = video.and_then(|v| truth(v, "stillframe")) == Some(true) || truth(f, "stillframe") == Some(true);
        let given = f.value("name").unwrap_or(if url.is_empty() { name } else { "" }).to_string();
        let id = self.b.media(Source {
            name: given,
            path: url.into(),
            kind: still.then_some(MediaKind::Image),
            video: known.then_some(video.is_some()),
            audio: known.then_some(audio.is_some()),
            info,
            rate: rate.filter(|r| r.fps() <= 1000.0),
            start,
            drop,
        });
        if let Some(r) = clock.and_then(|t| t.value("reel/name")) {
            self.b.set_reel(id, r);
        }
        id
    }

    #[allow(clippy::too_many_arguments)]
    fn clip(
        &mut self,
        e: &'a El,
        kind: TrackKind,
        start: i64,
        duration: i64,
        own: Rate,
        seq: Rate,
        size: (f64, f64),
        markers: &mut Vec<Marker>,
    ) -> Option<Clip> {
        let sound = kind == TrackKind::Audio;
        let name = self.part(e, "name").map(|n| n.text.trim().to_string()).unwrap_or_default();
        let file = self.part(e, "file").map(|f| self.full(f));
        let nested = self.part(e, "sequence");
        let mut native = size;
        let mut length = None;
        let mut params = ParamMap::new();
        let content = if let Some(s) = nested {
            let id = self.sequence(s)?;
            if let Some(q) = self.b.p.sequence(id) {
                native = (q.settings.width as f64, q.settings.height as f64);
                length = Some(q.settings.rate.seconds(q.duration()));
            }
            self.b.tally.add(if sound { "heard" } else { "nested" });
            Content::Sequence { sequence: id }
        } else if e.name == "generatoritem" || file.is_some_and(|f| f.value("pathurl").is_none() && f.value("mediaSource").is_some()) {
            let (content, p) = self.generator(e, file, &name, sound)?;
            params = p;
            content
        } else if let Some(f) = file.or_else(|| self.angle(e, &name)) {
            let media = self.media(f, &name);
            if let Some(m) = self.b.p.media(media) {
                if m.info.width > 0 && m.info.height > 0 {
                    native = (m.info.width as f64, m.info.height as f64);
                }
                length = (m.info.duration > 0.0).then_some(m.info.duration);
            }
            self.b.tally.add(if sound { "heard" } else { "clip" });
            Content::Media { media }
        } else {
            let media = self.b.media(Source { name: name.clone(), audio: sound.then_some(true), ..Source::default() });
            self.b.tally.add(if sound { "heard" } else { "clip" });
            Content::Media { media }
        };
        let image = matches!(content, Content::Media { media } if self.b.p.media(media).is_some_and(|m| m.kind == MediaKind::Image));
        let id = self.b.id();
        let title = if name.is_empty() {
            match content {
                Content::Media { media } => self.b.p.media(media).map(|m| m.name.clone()).unwrap_or_default(),
                _ => name.clone(),
            }
        } else {
            name.clone()
        };
        let mut c = Clip::new(id, title, content, start, duration);
        c.params = params;
        c.enabled = truth(e, "enabled").unwrap_or(true);
        // Time of the first frame in the clip's own time, after any speed change.
        let from = self.part(e, "in").and_then(|v| number(&v.text)).filter(|f| *f >= 0.0).unwrap_or(0.0);
        let to = self.part(e, "out").and_then(|v| number(&v.text)).filter(|f| *f >= 0.0);
        let mut at = Rat::approx(from, 1000) / Rat::rate(own);
        if let Some(t) = num(e, "pproTicksIn").filter(|t| *t >= 0.0 && *t < 9e15) {
            let t = Rat::new(t as i128, TICKS as i128);
            if (t - at).f64().abs() <= 1.01 / own.fps() {
                at = t;
            }
        }
        if !image && !matches!(c.content, Content::Generator { .. } | Content::Adjustment) {
            c.src_in = at.f64();
            self.speed(e, &mut c, at, to.map(|t| t - from), own, seq, length);
        }
        self.filters(e, &mut c, sound, at, own, seq, size, native);
        if let Some(m) = self.part(e, "compositemode").map(|m| m.text.trim().to_ascii_lowercase()).filter(|m| !m.is_empty() && !sound) {
            let plain = |b: Blend| b.key().replace('_', "");
            match Blend::ALL.iter().find(|b| blend_name(**b) == Some(&m) || plain(**b) == m.replace([' ', '_'], "")) {
                Some(b) => c.blend = *b,
                None => self.b.notes.lost.about(format!("Composite mode '{}'", m.chars().take(40).collect::<String>()), &c.name),
            }
        }
        c.label = e.value("labels/label2").or(e.value("labels/label")).map_or(0, notes::label_number);
        c.note = e.value("comments/mastercomment1").or(e.value("logginginfo/lognote")).unwrap_or("").into();
        for m in e.all("marker") {
            let last = c.end();
            let put = |f: i64| Some(start + (Rat::frame(f, own) - at).frames(seq)).filter(|f| *f >= start && *f < last);
            self.marker(m, put, markers);
        }
        Some(c)
    }

    /// The shown camera of a multiclip.
    fn angle(&mut self, e: &'a El, name: &str) -> Option<&'a El> {
        let m = self.full(self.part(e, "multiclip")?);
        let mut files = vec![];
        let mut chosen = None;
        for a in m.all("angle") {
            let mut f = None;
            a.walk(&mut |x| {
                if f.is_none() && x.name == "file" {
                    f = Some(x);
                }
            });
            if truth(a, "activevideoangle") == Some(true) && f.is_some() {
                chosen = f;
            }
            files.extend(f);
        }
        self.b.notes.changed.about("Multiclips become the camera that is shown", name);
        chosen.or(files.first().copied()).map(|f| self.full(f))
    }

    fn generator(&mut self, e: &'a El, file: Option<&'a El>, name: &str, sound: bool) -> Option<(Content, ParamMap)> {
        let kind = file.and_then(|f| f.value("mediaSource")).unwrap_or("");
        let full = self.full(e);
        let effect = e.child("effect").or_else(|| full.child("effect"));
        let what = effect.and_then(|x| x.value("effectid").or(x.value("name"))).unwrap_or(if name.is_empty() { kind } else { name }).to_string();
        let low = what.to_lowercase();
        let title = file.and_then(|f| f.value("name")).unwrap_or(name).to_lowercase();
        let make = |k: &str| Content::Generator { kind: k.into() };
        let mut p = ParamMap::new();
        if sound {
            self.b.notes.lost.about(format!("Generated sound '{what}'"), name);
            return None;
        }
        if title.contains("adjustment layer") {
            return Some((Content::Adjustment, p));
        }
        if title.contains("transparent video") {
            self.b.notes.lost.about("Transparent placeholder clips, which show nothing", name);
            return None;
        }
        if kind.eq_ignore_ascii_case("GraphicAndType") {
            let mut lines = vec![];
            for f in e.all("filter").filter_map(|f| f.child("effect")) {
                if f.value("effectid").is_some_and(|i| i.eq_ignore_ascii_case("GraphicAndType")) {
                    lines.extend(f.child("name").map(|n| n.text.replace("\r\n", "\n").replace('\r', "\n").trim().to_string()).filter(|t| !t.is_empty()));
                }
            }
            if lines.is_empty() {
                self.b.notes.lost.about("Graphics without text", name);
                return None;
            }
            self.b.notes.changed.about("The file holds the words of a graphic but not its look, so it has a plain style", name);
            p.insert("text".into(), Param::from(lines.join("\n")));
            self.b.tally.add("title");
            return Some((make("title"), p));
        }
        let get = |id: &str| {
            let find = |x: Option<&'a El>| {
                x.and_then(|x| x.all("parameter").find(|q| q.value("parameterid").is_some_and(|i| i.eq_ignore_ascii_case(id)))).and_then(|q| q.child("value"))
            };
            // A later effect with the same id only lists what differs.
            find(effect).or_else(|| find(effect.map(|x| self.full(x))))
        };
        if low.contains("text") || low.contains("lower 3rd") || low.contains("title") || low.contains("typewriter") || low == "crawl" || get("str").is_some() {
            let mut text = vec![];
            for k in ["str", "text1", "str1", "text2", "str2"] {
                text.extend(get(k).map(|v| v.text.replace("\r\n", "\n").replace('\r', "\n")).filter(|t| !t.trim().is_empty()));
            }
            if text.is_empty() {
                self.b.notes.lost.about(format!("Text generator '{what}' without text"), name);
                return None;
            }
            p.insert("text".into(), Param::from(text.join("\n")));
            if let Some(f) = get("fontname").or(get("font")).map(|v| v.text.trim()).filter(|f| !f.is_empty()) {
                p.insert("font".into(), Param::from(f));
            }
            if let Some(v) = get("fontsize").or(get("size")).and_then(|v| number(&v.text)).filter(|v| *v > 0.0) {
                p.insert("size".into(), Param::from(v.min(4000.0)));
            }
            if let Some(v) = get("fontstyle").and_then(|v| number(&v.text)) {
                p.insert("weight".into(), Param::from(if v == 2.0 || v == 4.0 { 700.0 } else { 400.0 }));
                p.insert("italic".into(), Param::from(Value::Bool(v == 3.0 || v == 4.0)));
            }
            if let Some(v) = get("fontalign").and_then(|v| number(&v.text)) {
                p.insert(
                    "align".into(),
                    Param::from(if v == 1.0 {
                        "left"
                    } else if v == 3.0 {
                        "right"
                    } else {
                        "center"
                    }),
                );
            }
            if let Some(v) = get("fontcolor").and_then(color_of) {
                p.insert("color".into(), Param::from(paint(v).as_str()));
            }
            if !matches!(low.as_str(), "text") {
                self.b.notes.changed.about(format!("Text generator '{what}' becomes a plain title"), name);
            }
            self.b.tally.add("title");
            return Some((make("title"), p));
        }
        if let Some(v) = get("fillcolor").and_then(color_of) {
            let mut v = v;
            v[3] = 255.0;
            p.insert("color".into(), Param::from(paint(v).as_str()));
            return Some((make("solid"), p));
        }
        if title.contains("black") || title.contains("slug") || low.contains("slug") {
            p.insert("color".into(), Param::from("#000000"));
            return Some((make("solid"), p));
        }
        self.b.notes.lost.about(format!("Generated clip '{}'", what.chars().take(60).collect::<String>()), name);
        None
    }

    fn effects(&self, e: &'a El) -> Vec<&'a El> {
        let own: Vec<&El> = e.all("filter").collect();
        let list = if own.is_empty() { self.full(e).all("filter").collect() } else { own };
        list.into_iter().filter(|f| truth(f, "enabled") != Some(false)).filter_map(|f| f.child("effect")).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn speed(&mut self, e: &'a El, c: &mut Clip, at: Rat, used: Option<f64>, own: Rate, seq: Rate, length: Option<f64>) {
        if truth(e, "stillframe") == Some(true) {
            c.speed.freeze = true;
            c.src_in = frame(e, "stillframeoffset").filter(|f| *f >= 0).map_or(at.f64(), |f| own.seconds(f));
            return;
        }
        let Some(x) = self.effects(e).into_iter().find(|x| x.value("effectid").is_some_and(|i| i.eq_ignore_ascii_case("timeremap"))) else { return };
        let find = |id: &str| x.all("parameter").find(|q| q.value("parameterid").is_some_and(|i| i.eq_ignore_ascii_case(id)));
        let percent = find("speed").and_then(|q| num(q, "value")).unwrap_or(100.0);
        let reverse = find("reverse").and_then(|q| truth(q, "value")).unwrap_or(false) != (percent < 0.0);
        if find("frameblending").and_then(|q| truth(q, "value")) == Some(true) {
            c.speed.fill = FrameFill::Blend;
        }
        let graph: Vec<(Rat, Rat)> = find("graphdict")
            .into_iter()
            .flat_map(|g| g.all("keyframe"))
            .filter_map(|k| {
                Some((Rat::approx(num(k, "when")?, 1000) / Rat::rate(own), Rat::approx(num(k, "value")?.clamp(0.0, 1e10), 1_000_000) / Rat::rate(own)))
            })
            .collect();
        let varies = find("variablespeed").and_then(|q| truth(q, "value")) == Some(true);
        let fill = c.speed.fill;
        if varies && graph.len() > 1 {
            // The graph runs in the clip's own time, so it is moved to where the clip sits.
            let shift = Rat::frame(c.start, seq) - at;
            if let Some(m) = Map::new(graph.iter().map(|(t, v)| (*t + shift, *v)).collect()) {
                let t = curve::timing(&m, c.start, c.duration, seq);
                if t.mixed {
                    self.b.notes.changed.about("Plays forwards and backwards in one clip, which VOUY cannot do. Only the main direction is kept", &c.name);
                }
                (c.src_in, c.speed) = (t.src_in, Speed { fill, ..t.speed });
                return;
            }
        }
        let rate = percent.abs() / 100.0;
        if rate < 1e-6 {
            c.speed.freeze = true;
            c.src_in = graph.first().map_or(at.f64(), |g| g.1.f64());
            return;
        }
        let rate = (rate * 1e9).round() / 1e9;
        c.speed.rate = rate.clamp(1e-4, 100.0);
        c.speed.reverse = reverse;
        let long = seq.seconds(c.duration);
        // Some programs give in and out as places in the file instead of in the slowed or sped up clip.
        let in_file = used.is_some_and(|u| {
            let (here, there) = (long * own.fps(), long * own.fps() * rate);
            (u - here).abs() > 1.5 && (u - there).abs() <= 1.5
        });
        // Speed graphs name the exact source time of the first frame, at a key that is itself rounded to a frame.
        let gap = |k: &(Rat, Rat)| (k.0 - at).f64().abs();
        let near = graph.iter().min_by(|a, b| gap(a).total_cmp(&gap(b))).filter(|k| gap(k) * own.fps() < 1.0).map(|k| k.1);
        let first = near.or_else(|| Some(Map::new(graph.clone())?.at(at))).map(|v| v.f64()).filter(|_| !in_file);
        c.src_in = if in_file {
            at.f64()
        } else if reverse {
            let whole = length.or(graph.first().map(|g| g.1.f64())).unwrap_or((at.f64() + long) * rate);
            (whole - (at.f64() + long) * rate).max(0.0)
        } else {
            at.f64() * rate
        };
        if let Some(v) = first.map(|v| if reverse { v - long * rate } else { v }).filter(|v| (v - c.src_in).abs() * own.fps() <= rate + 1.0) {
            c.src_in = v.max(0.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn filters(&mut self, e: &'a El, c: &mut Clip, sound: bool, at: Rat, own: Rate, seq: Rate, size: (f64, f64), native: (f64, f64)) {
        let place = |w: f64| (Rat::approx(w, 1000) / Rat::rate(own) - at).frames(seq);
        // A setting as its fixed value and its keyframes in clip frames.
        let read = |x: &El, id: &str| -> Option<(Vec<f64>, Vec<(i64, Vec<f64>)>)> {
            let q = x.all("parameter").find(|q| q.value("parameterid").is_some_and(|i| i.eq_ignore_ascii_case(id)))?;
            let value = |v: &El| match (num(v, "horiz"), num(v, "vert")) {
                (Some(x), Some(y)) => Some(vec![x, y]),
                _ => number(&v.text).map(|n| vec![n]),
            };
            let mut keys: Vec<(i64, Vec<f64>)> = q.all("keyframe").filter_map(|k| Some((place(num(k, "when")?), value(k.child("value")?)?))).collect();
            keys.sort_by_key(|k| k.0);
            keys.dedup_by_key(|k| k.0);
            let base = q.child("value").and_then(value).or_else(|| keys.first().map(|k| k.1.clone()))?;
            if keys.len() == 1 { Some((keys[0].1.clone(), vec![])) } else { Some((base, keys)) }
        };
        let make = |v: (Vec<f64>, Vec<(i64, Vec<f64>)>), f: &dyn Fn(&[f64]) -> Value| -> Param {
            if v.1.is_empty() { Param::from(f(&v.0)) } else { curve::keyed(v.1.iter().map(|(t, v)| (*t, f(v))).collect()) }
        };
        let plain = |v: &[f64]| Value::Num(v[0]);
        let fit = look::fit_scale("fit", native, size).unwrap_or(1.0);
        let mut native_scale = (vec![100.0], vec![]);
        for x in self.effects(e) {
            if truth(x, "pproBypass") == Some(true) {
                continue;
            }
            let id = x.value("effectid").unwrap_or("").to_ascii_lowercase();
            let mut put = |key: &str, q: Param, sound: bool| {
                let def: &registry::Def = if sound { &registry::STRIP } else { &registry::TRANSFORM };
                let rest = def.param(key).map(|d| d.default_value());
                let map = if sound { &mut c.audio.params } else { &mut c.transform };
                if q.animated() || Some(&q.value) != rest.as_ref() {
                    map.insert(key.into(), q);
                }
            };
            match id.as_str() {
                "timeremap" => {}
                "basic" if !sound => {
                    if let Some(v) = read(x, "scale") {
                        native_scale = v;
                    }
                    if let Some(v) = read(x, "rotation") {
                        put("rotation", make(v, &plain), false);
                    }
                    let point = |v: &[f64], k: f64| Value::from([look::tidy(v[0] * size.0 * k), look::tidy(v.get(1).copied().unwrap_or(0.0) * size.1 * k)]);
                    if let Some(v) = read(x, "center").filter(|v| v.0.len() > 1) {
                        if v.1.len() > 2 {
                            put("spatial_curve", Param::from(Value::Bool(false)), false);
                        }
                        put("position", make(v, &|v| point(v, 1.0)), false);
                    }
                    if let Some(v) = read(x, "centerOffset").filter(|v| v.0.len() > 1) {
                        put("anchor", make(v, &|v| point(v, fit)), false);
                    }
                }
                "opacity" if !sound => {
                    if let Some(v) = read(x, "opacity") {
                        put("opacity", make(v, &|v| Value::Num(v[0].clamp(0.0, 100.0))), false);
                    }
                }
                "crop" if !sound => {
                    for k in ["left", "right", "top", "bottom"] {
                        if let Some(v) = read(x, k) {
                            put(&format!("crop_{k}"), make(v, &|v| Value::Num(v[0].clamp(0.0, 100.0))), false);
                        }
                    }
                }
                "audiolevels" => {
                    if let Some((base, mut keys)) = read(x, "level") {
                        // A level that starts or ends at nothing is a fade.
                        if keys.len() > 1 && keys[0].1[0] <= 0.0 && keys[0].0 <= 0 && keys[1].0 > 0 && keys[1].1[0] > 0.0 {
                            put("fade_in", Param::from(keys[1].0.min(c.duration) as f64), true);
                            keys.remove(0);
                        }
                        let n = keys.len();
                        if n > 1 && keys[n - 1].1[0] <= 0.0 && keys[n - 1].0 >= c.duration - 1 && keys[n - 2].0 < c.duration && keys[n - 2].1[0] > 0.0 {
                            put("fade_out", Param::from((c.duration - keys[n - 2].0.max(0)) as f64), true);
                            keys.pop();
                        }
                        let same = keys.windows(2).all(|w| w[0].1 == w[1].1);
                        let v = if same && !keys.is_empty() { (keys[0].1.clone(), vec![]) } else { (base, keys) };
                        put("volume", make(v, &|v| Value::Num((look::decibels(v[0]) * 1e4).round() / 1e4)), true);
                    }
                }
                "audiopan" => {
                    if let Some(v) = read(x, "pan") {
                        put("pan", make(v, &|v| Value::Num(v[0].clamp(-1.0, 1.0))), true);
                    }
                }
                "graphicandtype" => {}
                _ => {
                    let name = x.value("name").unwrap_or(&id).chars().take(60).collect::<String>();
                    // Final Cut lists this one on every clip, mostly at rest.
                    let resting = id == "deformation" && x.all("parameter").all(|q| q.child("keyframe").is_none() && num(q, "value").is_none_or(|v| v == 0.0));
                    if !resting {
                        self.b.notes.lost.about(format!("{} '{name}'", if sound { "Sound effect" } else { "Effect" }), &c.name);
                    }
                }
            }
        }
        if !sound && matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Generator { .. }) {
            // The format counts from the picture's own pixels and we count from the picture fitted to the frame.
            let same = |v: &[f64]| (v[0] / fit - 100.0).abs() < 1e-3;
            if native_scale.1.is_empty() && native_scale.0[0] == 100.0 && !same(&native_scale.0) {
                c.transform.insert("fit".into(), Param::from("none"));
                if let Some(a) = c.transform.get_mut("anchor") {
                    a.keys.iter_mut().map(|k| &mut k.v).chain([&mut a.value]).for_each(|v| {
                        let l = v.list();
                        *v = Value::from([l[0] / fit, l[1] / fit]);
                    });
                }
            } else if !native_scale.1.is_empty() || !same(&native_scale.0) {
                let whole = |v: f64| if (v - v.round()).abs() < 1e-3 { v.round() } else { v };
                c.transform.insert("scale".into(), make(native_scale, &|v| Value::from([whole(v[0] / fit), whole(v[0] / fit)])));
            }
        }
    }

    /// Clips that name each other become linked.
    fn links(&mut self, tracks: &mut [(Track, Vec<Seen>)]) {
        let mut by_id: HashMap<&str, usize> = HashMap::new();
        let mut by_place: HashMap<(char, usize, usize), usize> = HashMap::new();
        let all: Vec<&Seen> = tracks.iter().flat_map(|t| &t.1).collect();
        for (i, s) in all.iter().enumerate() {
            s.ids.iter().for_each(|id| {
                by_id.entry(id).or_insert(i);
            });
            by_place.insert(s.here, i);
        }
        let mut root: Vec<usize> = (0..all.len()).collect();
        fn top(root: &mut [usize], mut i: usize) -> usize {
            while root[i] != i {
                root[i] = root[root[i]];
                i = root[i];
            }
            i
        }
        for (i, s) in all.iter().enumerate() {
            let named = s.refs.iter().filter_map(|r| by_id.get(r.as_str()));
            let placed = s.places.iter().filter_map(|p| by_place.get(p)).filter(|_| s.refs.is_empty());
            for j in named.chain(placed) {
                let (a, b) = (top(&mut root, i), top(&mut root, *j));
                root[b] = a;
            }
        }
        let group: Vec<usize> = (0..all.len()).map(|i| top(&mut root, i)).collect();
        let mut size: HashMap<usize, usize> = HashMap::new();
        group.iter().for_each(|g| *size.entry(*g).or_default() += 1);
        let mut ids: HashMap<usize, Id> = HashMap::new();
        for (s, g) in tracks.iter_mut().flat_map(|t| &mut t.1).zip(&group) {
            if size[g] > 1 {
                s.clip.link = Some(*ids.entry(*g).or_insert_with(|| self.b.id()));
            }
        }
    }
}

fn paint(c: [f64; 4]) -> String {
    look::hex(c.map(|v| (v / 255.0) as f32))
}

/// Puts the second channel of stereo clips back with the first. Returns the clips that have no partner.
fn join_channels(first: &mut [Seen], second: Vec<Seen>, sure: bool) -> Vec<Seen> {
    let partner = |s: &Seen, list: &[Seen]| {
        let i = list.partition_point(|x| x.clip.start < s.clip.start);
        list[i..]
            .iter()
            .take_while(|x| x.clip.start == s.clip.start)
            .position(|x| {
                x.clip.duration == s.clip.duration
                    && x.clip.content == s.clip.content
                    && (x.clip.src_in - s.clip.src_in).abs() < 1e-3
                    && (sure || x.channel.zip(s.channel).is_some_and(|(a, b)| a % 2 == 1 && b == a + 1))
            })
            .map(|k| i + k)
    };
    if !first.is_sorted_by_key(|s| s.clip.start) || !sure && !second.iter().all(|s| partner(s, first).is_some()) {
        return second;
    }
    let mut left = vec![];
    for s in second {
        let Some(i) = partner(&s, first) else {
            left.push(s);
            continue;
        };
        let a = &mut first[i];
        a.ids.extend(s.ids);
        a.refs.extend(s.refs);
        a.places.extend(s.places);
        // Hard left and hard right together are plain stereo.
        let pan = |c: &Clip| c.audio.params.get("pan").filter(|q| !q.animated()).map(|q| q.value.num());
        if pan(&a.clip) == Some(-1.0) && pan(&s.clip) == Some(1.0) {
            a.clip.audio.params.remove("pan");
        }
    }
    left
}
