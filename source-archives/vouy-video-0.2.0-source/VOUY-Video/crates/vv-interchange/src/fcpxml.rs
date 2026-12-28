//! FCPXML 1.10, for Final Cut Pro and DaVinci Resolve. Reads every version since 1.0.

use crate::builder::{Builder, Lanes, MAX_NESTING, Source, link_pairs, media_drop, media_reel, media_start};
use crate::curve::{self, Map};
use crate::notes::{self, Can, Group, Notes, Tally, name_of};
use crate::rat::Rat;
use crate::xml::El;
use crate::{InterchangeError, Report, Result, Target, look, path};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use vv_core::*;

const FORMAT: &str = "FCPXML";
const REEL: &str = "com.apple.proapps.studio.reel";
/// Stands above the first element, because Resolve counts some numbers in its own way.
pub const FOR_RESOLVE: &str = "<!-- For DaVinci Resolve -->";
/// Ids of compound clips that only hold one whole file.
const HALF: &str = "whole";
const DISSOLVE: &str = "FxPlug:4731E73A-8DAC-4113-9A30-AE85B1761265";
const CROSSFADE: &str = "FFAudioTransition";
const TITLE: &str = ".../Titles.localized/Bumper:Opener.localized/Basic Title.localized/Basic Title.moti";
const SOLID: &str = ".../Generators.localized/Solids.localized/Custom.localized/Custom.motn";
/// Title templates are drawn for a frame this high.
const TITLE_HEIGHT: f64 = 1080.0;

const BLENDS: [(u32, Blend); 23] = [
    (0, Blend::Normal),
    (2, Blend::Subtract),
    (3, Blend::Darken),
    (4, Blend::Multiply),
    (5, Blend::ColorBurn),
    (6, Blend::LinearBurn),
    (8, Blend::Add),
    (9, Blend::Lighten),
    (10, Blend::Screen),
    (11, Blend::ColorDodge),
    (12, Blend::Add),
    (14, Blend::Overlay),
    (15, Blend::SoftLight),
    (16, Blend::HardLight),
    (17, Blend::VividLight),
    (18, Blend::LinearLight),
    (19, Blend::PinLight),
    (20, Blend::HardMix),
    (22, Blend::Difference),
    (23, Blend::Exclusion),
    (25, Blend::StencilAlpha),
    (26, Blend::StencilLuma),
    (27, Blend::SilhouetteAlpha),
];

fn blend_mode(b: Blend) -> Option<u32> {
    if b == Blend::SilhouetteLuma { Some(28) } else { BLENDS.iter().find(|x| x.1 == b).map(|x| x.0) }
}

fn can_blend(b: Blend) -> bool {
    blend_mode(b).is_some()
}

const CAN: Can = Can {
    blend: can_blend,
    transform: &["position", "scale", "rotation", "anchor", "opacity", "crop_left", "crop_right", "crop_top", "crop_bottom", "fit", "spatial_curve"],
    sound: true,
    ramps: true,
    labels: false,
    notes: true,
    optical_flow: true,
};

#[derive(Default)]
struct Pairs<'a> {
    /// Sound clips that go into the element of their picture.
    of: HashMap<Id, (&'a Track, &'a Clip)>,
    taken: HashSet<Id>,
    /// Picture transitions that also cross fade the sound.
    fades: HashSet<Id>,
}

struct Writer<'a> {
    p: &'a Project,
    resolve: bool,
    n: Notes,
    tally: Tally,
    resources: Vec<El>,
    formats: HashMap<String, String>,
    assets: HashMap<Id, String>,
    effects: HashMap<&'static str, String>,
    media: HashMap<Id, String>,
    /// Files inside a compound clip, so that a clip can use their picture or their sound alone.
    halves: HashMap<Id, String>,
    /// How many clips share a link.
    links: HashMap<Id, usize>,
    styles: usize,
    depth: usize,
}

pub fn write(p: &Project, s: &Sequence, target: Target) -> Result<(String, Report)> {
    let mut w = Writer {
        p,
        resolve: target == Target::Resolve,
        n: Notes::default(),
        tally: Tally::default(),
        resources: vec![],
        formats: HashMap::new(),
        assets: HashMap::new(),
        effects: HashMap::new(),
        media: HashMap::new(),
        halves: HashMap::new(),
        links: HashMap::new(),
        styles: 0,
        depth: 0,
    };
    let el = w.sequence(s)?;
    let mut resources = El::new("resources");
    resources.children = std::mem::take(&mut w.resources);
    let project = El::new("project").set("name", &s.name).with(el);
    let event = El::new("event").set("name", &p.name).with(project);
    let doc = El::new("fcpxml").set("version", "1.10").with(resources).with(El::new("library").with(event));
    w.tally.keep(
        &mut w.n.kept,
        &[
            ("clip", "clip", " with exact places and source times"),
            ("nested", "nested sequence clip", " as compound clips"),
            ("multicam", "multicam clip", " with all angles"),
            ("title", "title", " as Basic Title"),
            ("solid", "solid colour", ""),
            ("caption", "caption", ""),
            ("transition", "transition", ""),
            ("speed", "speed change", ""),
            ("motion", "clip", " with position, scale, rotation, crop, blend or opacity"),
            ("sound", "clip", " with volume, pan or fades"),
            ("marker", "marker", ""),
        ],
    );
    let mut text = doc.document("fcpxml");
    if w.resolve {
        text = text.replacen("<fcpxml", &format!("{FOR_RESOLVE}\n<fcpxml"), 1);
    }
    Ok((text, w.n.report()))
}

fn flag(b: bool) -> &'static str {
    if b { "1" } else { "0" }
}

fn pair(x: f64, y: f64) -> String {
    format!("{} {}", look::short(x), look::short(y))
}

fn rgba(c: [f32; 4]) -> String {
    c.map(|v| look::short((v as f64 * 1e4).round() / 1e4)).join(" ")
}

/// Rates that Final Cut has a name for.
fn rate_name(r: Rate, short: bool) -> Option<&'static str> {
    [
        (23.976, "2398", "23.98"),
        (24.0, "24", "24"),
        (25.0, "25", "25"),
        (29.97, "2997", "29.97"),
        (30.0, "30", "30"),
        (50.0, "50", "50"),
        (59.94, "5994", "59.94"),
        (60.0, "60", "60"),
    ]
    .iter()
    .find(|x| (x.0 - r.fps()).abs() < 0.005)
    .map(|x| if short { x.1 } else { x.2 })
}

fn role(name: &str) -> String {
    let t: String = name.chars().map(|c| if matches!(c, '.' | '?') { ' ' } else { c }).collect();
    let t = t.trim();
    if t.is_empty() { "Audio".into() } else { t.into() }
}

fn writable(c: &Clip) -> bool {
    match &c.content {
        Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. } => true,
        Content::Generator { kind } => matches!(kind.as_str(), "solid" | "title" | "counter"),
        _ => false,
    }
}

/// Where a local timeline starts when the source has no time of its own.
fn hour(r: Rate) -> Rat {
    Rat::frame(r.frames(3600.0), r)
}

/// An element of the main storyline and its place.
struct Item {
    el: El,
    start: i64,
    end: i64,
    local: Rat,
    anchored: Vec<El>,
    markers: Vec<El>,
}

impl<'a> Writer<'a> {
    fn next_id(&self) -> String {
        format!("r{}", self.resources.len() + 1)
    }

    fn format(&mut self, w: u32, h: u32, rate: Option<Rate>, color: Option<ColorMode>) -> String {
        let space = color.map(|c| match c {
            ColorMode::Rec709 => "1-1-1 (Rec. 709)",
            ColorMode::Hdr10 => "9-16-9 (Rec. 2020 PQ)",
            ColorMode::Hlg => "9-18-9 (Rec. 2020 HLG)",
        });
        let size = match (w, h) {
            (1920, 1080) => Some("1080p".to_string()),
            (1280, 720) => Some("720p".into()),
            (3840, 2160) | (4096, 2160) => Some(format!("{w}x{h}p")),
            _ => None,
        };
        let name = match rate {
            None => Some("FFVideoFormatRateUndefined".to_string()),
            Some(r) => size.zip(rate_name(r, true)).map(|(s, r)| format!("FFVideoFormat{s}{r}")),
        };
        let mut e = El::new("format");
        let id = self.next_id();
        e = e.set("id", &id);
        if let Some(n) = name {
            e = e.set("name", n);
        }
        if let Some(r) = rate {
            e = e.set("frameDuration", Rat::frame(1, r).text());
        }
        if w > 0 && h > 0 {
            e = e.set("width", w).set("height", h);
        }
        if let Some(s) = space {
            e = e.set("colorSpace", s);
        }
        let key = format!("{:?}", &e.attrs[1..]);
        if let Some(id) = self.formats.get(&key) {
            return id.clone();
        }
        self.formats.insert(key, id.clone());
        self.resources.push(e);
        id
    }

    fn effect(&mut self, name: &str, uid: &'static str) -> String {
        if let Some(id) = self.effects.get(uid) {
            return id.clone();
        }
        let id = self.next_id();
        self.resources.push(El::new("effect").set("id", &id).set("name", name).set("uid", uid));
        self.effects.insert(uid, id.clone());
        id
    }

    fn asset(&mut self, m: &MediaItem, seq: Rate) -> String {
        if let Some(id) = self.assets.get(&m.id) {
            return id.clone();
        }
        notes::media_losses(&mut self.n.lost, m);
        let i = &m.info;
        let rate = own_rate(m, seq);
        let still = m.kind == MediaKind::Image;
        let picture = i.has_video || still;
        let format = picture.then(|| self.format(i.width, i.height, (!still).then_some(rate), None));
        let id = self.next_id();
        let sr = if i.sample_rate > 0 { i.sample_rate } else { 48000 };
        let length = if still { Rat::ZERO } else { Rat::seconds(i.duration, &[rate], sr) };
        let mut e = El::new("asset")
            .set("id", &id)
            // Resolve is said to look for files by their full name.
            .set("name", if self.resolve && !m.path.is_empty() { path::file_name(&m.path) } else { &m.name })
            .set("start", if still { Rat::ZERO } else { media_start(m) }.text())
            .set("duration", length.text());
        if let Some(f) = format {
            e = e.set("hasVideo", 1).set("format", f).set("videoSources", 1);
        }
        if i.has_audio {
            e = e.set("hasAudio", 1).set("audioSources", 1).set("audioChannels", i.channels.max(1)).set("audioRate", sr);
        }
        e.add(El::new("media-rep").set("kind", "original-media").set("src", path::to_url(&m.path, "file://")));
        if let Some(r) = media_reel(m) {
            e.add(El::new("metadata").with(El::new("md").set("key", REEL).set("value", r)));
        }
        self.resources.push(e);
        self.assets.insert(m.id, id.clone());
        id
    }

    /// The whole of a file as a compound clip that starts at zero.
    fn half(&mut self, m: &MediaItem, seq: Rate) -> String {
        if let Some(r) = self.halves.get(&m.id) {
            return r.clone();
        }
        let rate = own_rate(m, seq);
        let asset = self.asset(m, seq);
        let format = self.format(m.info.width, m.info.height, Some(rate), None);
        let length = Rat::frame(rate.frames(m.info.duration).max(1), rate).text();
        let whole = El::new("asset-clip").set("ref", asset).set("offset", "0s").set("name", &m.name).set("start", media_start(m).text());
        let whole = clocked(whole.set("duration", &length), m);
        let q = El::new("sequence").set("format", format).set("duration", &length).set("tcStart", "0s").set("tcFormat", "NDF");
        let r = format!("{HALF}{}", self.resources.len() + 1);
        self.resources.push(El::new("media").set("id", &r).set("name", &m.name).with(q.with(El::new("spine").with(whole))));
        self.halves.insert(m.id, r.clone());
        r
    }

    fn compound(&mut self, id: Id) -> Result<Option<String>> {
        if let Some(r) = self.media.get(&id) {
            return Ok(Some(r.clone()));
        }
        let Some(s) = self.p.sequence(id).cloned() else { return Ok(None) };
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(InterchangeError::Unsupported("Sequences are nested too deeply for this format. Render the inner ones first.".into()));
        }
        let el = self.sequence(&s)?;
        self.depth -= 1;
        let r = self.next_id();
        self.resources.push(El::new("media").set("id", &r).set("name", &s.name).with(el));
        self.media.insert(id, r.clone());
        Ok(Some(r))
    }

    fn multicam(&mut self, id: Id, s: &Sequence) -> Option<String> {
        if let Some(r) = self.media.get(&id) {
            return Some(r.clone());
        }
        let p = self.p;
        let m = p.multicam(id)?;
        let seq = s.settings.rate;
        let format = self.format(s.settings.width, s.settings.height, Some(seq), Some(s.settings.color));
        let mut el = El::new("multicam").set("format", format).set("tcStart", "0s").set("tcFormat", "NDF");
        for (i, a) in m.angles.iter().enumerate() {
            let mut e = El::new("mc-angle").set("name", &a.name).set("angleID", angle_id(m.id, i));
            if let Some(media) = p.media(a.media) {
                let asset = self.asset(media, seq);
                let rate = own_rate(media, seq);
                let shift = Rat::seconds(a.offset, &[rate, seq], 48000);
                let length = Rat::seconds(media.info.duration, &[rate, seq], 48000);
                if a.offset < 0.0 {
                    e.add(El::new("gap").set("name", "Gap").set("offset", "0s").set("duration", shift.neg().text()));
                }
                let (from, at) = (shift.max(Rat::ZERO), shift.neg().max(Rat::ZERO));
                let mut c = El::new("asset-clip").set("ref", asset).set("offset", at.text()).set("name", &media.name);
                c = c.set("start", (media_start(media) + from).text()).set("duration", (length - from).max(Rat::frame(1, seq)).text());
                e.add(clocked(c, media).with(El::new("conform-rate").set("scaleEnabled", 0)));
            }
            el.add(e);
        }
        let r = self.next_id();
        self.resources.push(El::new("media").set("id", &r).set("name", &m.name).with(el));
        self.media.insert(id, r.clone());
        Some(r)
    }

    fn sequence(&mut self, s: &Sequence) -> Result<El> {
        let rate = s.settings.rate;
        let format = self.format(s.settings.width, s.settings.height, Some(rate), Some(s.settings.color));
        let video: Vec<&Track> = s.tracks_of(TrackKind::Video).map(|t| &**t).collect();
        let audio: Vec<&Track> = s.tracks_of(TrackKind::Audio).map(|t| &**t).collect();
        let main = video.iter().position(|t| t.clips.iter().any(|c| writable(c)));
        let pairs = pair_up(&video, &audio, rate);
        s.clips().filter_map(|(_, c)| c.link).for_each(|l| *self.links.entry(l).or_default() += 1);
        let time = |f: i64| Rat::frame(f, rate);

        // The main storyline has no holes, so gaps fill them.
        let mut spine: Vec<Item> = vec![];
        let gap = |from: i64, to: i64| Item {
            el: El::new("gap").set("name", "Gap").set("offset", time(from).text()).set("start", hour(rate).text()).set("duration", time(to - from).text()),
            start: from,
            end: to,
            local: hour(rate),
            anchored: vec![],
            markers: vec![],
        };
        let mut end = 0;
        let total = s.markers.iter().map(|m| m.frame + 1).max().unwrap_or(0).max(s.duration());
        if let Some(t) = main.map(|i| video[i]) {
            for c in &t.clips {
                let sound = pairs.of.get(&c.id).copied();
                let Some((el, local)) = self.clip(s, t, c, sound, time(c.start), None)? else { continue };
                if c.start > end {
                    spine.push(gap(end, c.start));
                }
                spine.push(Item { el, start: c.start, end: c.end(), local, anchored: vec![], markers: vec![] });
                end = c.end();
            }
        }
        if end < total {
            spine.push(gap(end, total));
        }
        // Everything else hangs on the element that plays when it starts.
        let hang = |spine: &mut Vec<Item>, at: i64, el: El| {
            let i = spine.partition_point(|x| x.end <= at).min(spine.len() - 1);
            let offset = spine[i].local + time(at - spine[i].start);
            let el = if el.attr("offset").is_none() { place_attr(el, offset) } else { el };
            spine[i].anchored.push(el);
        };
        let mut lane = 0;
        for (i, t) in video.iter().enumerate().filter(|(i, _)| Some(*i) != main) {
            if main.is_none_or(|m| i > m) {
                lane += 1;
            }
            self.connected(s, t, lane, &pairs, |at, el| hang(&mut spine, at, el))?;
        }
        for (i, t) in audio.iter().enumerate() {
            self.connected(s, t, -(i as i32 + 1), &pairs, |at, el| hang(&mut spine, at, el))?;
        }
        for t in s.tracks_of(TrackKind::Caption) {
            lane += 1;
            for c in &t.clips {
                let el = self.caption(s, t, c, lane);
                hang(&mut spine, c.start, el);
            }
        }
        for m in &s.markers {
            self.tally.add("marker");
            if m.color != 0 {
                self.n.lost.say("Marker colours");
            }
            let i = spine.partition_point(|x| x.end <= m.frame).min(spine.len().saturating_sub(1));
            let Some(x) = spine.get_mut(i) else { continue };
            let mut e = El::new("marker").set("start", (x.local + time(m.frame - x.start)).text()).set("duration", time(m.duration.max(1)).text());
            e = e.set("value", if m.name.is_empty() { "Marker" } else { &m.name });
            x.markers.push(if m.note.is_empty() { e } else { e.set("note", &m.note) });
        }

        let mut out = El::new("spine");
        let mut transitions: Vec<(i64, El)> = vec![];
        if let Some(t) = main.map(|i| video[i]) {
            transitions = self.transitions(t, rate, &pairs, 0);
        }
        let mut next = transitions.into_iter().peekable();
        for x in spine {
            // A transition comes before the element that starts at its cut.
            while let Some((_, e)) = next.next_if(|t| t.0 <= x.start) {
                out.add(e);
            }
            let mut el = x.el;
            el.children.extend(x.anchored);
            el.children.extend(x.markers);
            out.add(el);
        }
        next.for_each(|(_, e)| {
            out.add(e);
        });

        let hidden: Vec<&str> = s.tracks.iter().filter(|t| (t.hidden || t.muted) && !t.clips.is_empty()).map(|t| t.name.as_str()).collect();
        hidden.iter().for_each(|t| self.n.changed.about("Hidden and muted tracks are written as disabled clips", t));
        if s.tracks.iter().any(|t| t.solo) {
            self.n.lost.say("Solo buttons on tracks");
        }
        if !video.is_empty() {
            self.n.changed.say("Picture tracks become storylines and lanes, which have no names. Sound tracks become roles");
        }
        notes::sequence_losses(&mut self.n, s, false);
        let khz = match s.settings.sample_rate {
            44100 => "44.1k",
            32000 => "32k",
            88200 => "88.2k",
            96000 => "96k",
            176_400 => "176.4k",
            192_000 => "192k",
            _ => "48k",
        };
        let drop = rate.timecode(0).contains(';');
        Ok(El::new("sequence")
            .set("format", format)
            .set("duration", time(total).text())
            .set("tcStart", "0s")
            .set("tcFormat", if drop { "DF" } else { "NDF" })
            .set("audioLayout", "stereo")
            .set("audioRate", khz)
            .with(out))
    }

    /// Clips of a track outside the main storyline. Runs with transitions become storylines of their own.
    fn connected(&mut self, s: &Sequence, t: &Track, lane: i32, pairs: &Pairs<'_>, mut hang: impl FnMut(i64, El)) -> Result<()> {
        let rate = s.settings.rate;
        let sound = t.kind == TrackKind::Audio;
        let mut transitions = self.transitions(t, rate, pairs, if sound { 1 } else { 0 });
        let joined: HashSet<i64> = transitions.iter().map(|x| x.0).collect();
        let clips: Vec<&Arc<Clip>> = t.clips.iter().filter(|c| !pairs.taken.contains(&c.id)).collect();
        let mut i = 0;
        while i < clips.len() {
            let mut j = i + 1;
            while j < clips.len() && clips[j].start == clips[j - 1].end() && joined.contains(&clips[j].start) {
                j += 1;
            }
            let run = &clips[i..j];
            let (from, to) = (run[0].start, run[run.len() - 1].end());
            i = j;
            let mut parts = vec![];
            let single = run.len() == 1 && !joined.contains(&from) && !joined.contains(&to);
            for c in run {
                let pair = pairs.of.get(&c.id).copied();
                let offset = Rat::frame(c.start - from, rate);
                match self.clip(s, t, c, pair, offset, single.then_some(lane))? {
                    Some((el, _)) => parts.push((c.start, el)),
                    None => continue,
                }
            }
            if single {
                if let Some((at, mut el)) = parts.pop() {
                    el.attrs.retain(|a| a.0 != "offset");
                    hang(at, el);
                }
                continue;
            }
            if parts.is_empty() {
                continue;
            }
            let mut spine = El::new("spine").set("lane", lane);
            for (at, el) in parts {
                while let Some(k) = transitions.iter().position(|x| x.0 >= from && x.0 <= at) {
                    spine.add(shifted(transitions.remove(k).1, from, rate));
                }
                spine.add(el);
            }
            while let Some(k) = transitions.iter().position(|x| x.0 >= from && x.0 <= to) {
                spine.add(shifted(transitions.remove(k).1, from, rate));
            }
            hang(from, spine);
        }
        Ok(())
    }

    /// Transitions of a track with the frame of their cut, in time order.
    fn transitions(&mut self, t: &Track, rate: Rate, pairs: &Pairs<'_>, sound: usize) -> Vec<(i64, El)> {
        let mut out = vec![];
        for x in &t.transitions {
            let find = |id: Option<Id>| id.and_then(|id| t.clips.iter().find(|c| c.id == id));
            let (l, r) = (find(x.left), find(x.right));
            if l.or(r).is_none_or(|c| pairs.taken.contains(&c.id)) || !l.into_iter().chain(r).all(|c| writable(c)) {
                continue;
            }
            let Some((a, b)) = t.transition_span(x) else { continue };
            let cut = r.map_or_else(|| l.map_or(a, |l| l.end()), |r| r.start);
            let mut name = notes::transition_name(&x.kind);
            let own = x.kind == "cross_dissolve" || sound > 0;
            if x.kind == "dip_to_color" {
                let c = x.params.get("color").map_or("#000000".into(), |c| look::hex(c.value.color()));
                name = match c.as_str() {
                    "#000000" => "Dip to Black".into(),
                    "#ffffff" => "Dip to White".into(),
                    _ => name,
                };
            }
            self.tally.add("transition");
            if !own {
                self.n.changed.say(format!("Transition '{name}' is written as a cross dissolve that carries its name"));
            }
            if x.ease != Ease::Linear {
                self.n.lost.say("Easing of transitions");
            }
            let mut e = El::new("transition").set("name", if sound > 0 { "Audio Crossfade" } else { &name });
            e = e.set("offset", Rat::frame(a, rate).text()).set("duration", Rat::frame(b - a, rate).text());
            if sound == 0 {
                let id = self.effect("Cross Dissolve", DISSOLVE);
                e.add(El::new("filter-video").set("ref", id).set("name", &name));
            }
            if sound > 0 || pairs.fades.contains(&x.id) {
                let id = self.effect("Audio Crossfade", CROSSFADE);
                e.add(El::new("filter-audio").set("ref", id).set("name", "Audio Crossfade"));
            }
            out.push((cut, e));
        }
        out.sort_by_key(|x| x.0);
        out
    }

    /// The element for a clip and the local time of its first frame. `pair` is sound that travels in the same element.
    fn clip(&mut self, s: &Sequence, t: &Track, c: &Clip, pair: Option<(&Track, &Clip)>, offset: Rat, lane: Option<i32>) -> Result<Option<(El, Rat)>> {
        let p = self.p;
        let seq = s.settings.rate;
        let sound = t.kind == TrackKind::Audio;
        let who = name_of(p, c);
        if !writable(c) || sound && matches!(c.content, Content::Generator { .. }) {
            let what = match &c.content {
                Content::Generator { kind } => format!("Generated clip '{}'. Render it to a file to take it along", notes::generator_name(kind)),
                Content::Adjustment => "Adjustment layers and their effects".into(),
                Content::Camera => "Cameras".into(),
                Content::Null => "Empty parent layers".into(),
                _ => "Clips of a kind this format does not have".into(),
            };
            self.n.lost.about(what, &who);
            return Ok(None);
        }
        // Resolve is said to obey `srcEnable` on compound clips alone.
        let half = self.resolve && pair.is_none();
        // What the element reads: its tag, resource, start of the source, length and frame rate.
        let (tag, resource, base, length, own, both) = match &c.content {
            Content::Media { media } if half && p.media(*media).is_some_and(|m| m.info.has_video && m.info.has_audio) => {
                let m = p.media(*media).unwrap();
                ("ref-clip", self.half(m, seq), Rat::ZERO, m.info.duration, own_rate(m, seq), true)
            }
            Content::Media { media } => match p.media(*media) {
                Some(m) => {
                    let r = own_rate(m, seq);
                    let still = m.kind == MediaKind::Image;
                    (
                        if still { "video" } else { "asset-clip" },
                        self.asset(m, seq),
                        if still { Rat::ZERO } else { media_start(m) },
                        m.info.duration,
                        r,
                        m.info.has_video && m.info.has_audio,
                    )
                }
                None => return Ok(None),
            },
            Content::Sequence { sequence } => {
                let Some(r) = self.compound(*sequence)? else { return Ok(None) };
                let q = p.sequence(*sequence).unwrap();
                let heard = q.tracks_of(TrackKind::Audio).any(|t| !t.clips.is_empty());
                ("ref-clip", r, Rat::ZERO, q.settings.rate.seconds(q.duration()), q.settings.rate, heard)
            }
            Content::Multicam { multicam, .. } => {
                let Some(r) = self.multicam(*multicam, s) else { return Ok(None) };
                let long = p.source_duration(&c.content).unwrap_or(0.0);
                ("mc-clip", r, Rat::ZERO, long, seq, true)
            }
            Content::Generator { kind } if kind == "solid" => ("video", self.effect("Custom", SOLID), Rat::ZERO, 0.0, seq, false),
            _ => ("title", self.effect("Basic Title", TITLE), Rat::ZERO, 0.0, seq, false),
        };
        let mut e = El::new(tag).set("ref", resource);
        if let Some(l) = lane {
            e = e.set("lane", l);
        }
        e = e.set("offset", offset.text()).set("name", &who);
        let moving = matches!(tag, "asset-clip" | "ref-clip" | "mc-clip");
        let (start, map) = if moving { self.timing(s, c, base, length, own) } else { (hour(seq), None) };
        e = e.set("start", start.text()).set("duration", Rat::frame(c.duration, seq).text());
        if !c.enabled || t.hidden || t.muted {
            e = e.set("enabled", 0);
        }
        if both && pair.is_none() {
            e = e.set("srcEnable", if sound { "audio" } else { "video" });
        }
        let file = if let Content::Media { media } = &c.content { p.media(*media) } else { None };
        if let Some(m) = file.filter(|_| tag == "asset-clip") {
            e = clocked(e, m);
        }
        let heard = if sound { Some((t, c)) } else { pair };
        if tag == "asset-clip"
            && let Some((t, _)) = heard
        {
            e = e.set("audioRole", role(&t.name));
        }
        match tag {
            "video" if matches!(c.content, Content::Generator { .. }) => {
                let color = look::fixed(&c.params, registry::generator("solid").unwrap(), "color").color();
                e.add(El::new("param").set("name", "Color").set("value", rgba(color)));
                self.tally.add("solid");
            }
            "title" => {
                self.title(s, c, &mut e);
                self.tally.add("title");
            }
            "ref-clip" if file.is_none() => self.tally.add("nested"),
            "mc-clip" => self.tally.add("multicam"),
            _ => self.tally.add("clip"),
        }
        if !c.note.is_empty() {
            e.add(El::leaf("note", &c.note));
        }
        if tag != "video" && (own.fps() - seq.fps()).abs() > 1e-6 && file.is_some_and(|m| m.info.has_video) {
            let mut r = El::new("conform-rate").set("scaleEnabled", 0);
            if let Some(n) = rate_name(own, false) {
                r = r.set("srcFrameRate", n);
            }
            e.add(r);
        }
        if let Some(m) = map {
            e.add(m);
            self.tally.add("speed");
        }
        let looks = if sound { vec![] } else { self.look(s, c, start) };
        let mut sound_start = start;
        if let Some((_, a)) = pair.filter(|(_, a)| (a.start, a.duration) != (c.start, c.duration)) {
            sound_start = start + Rat::frame(a.start - c.start, seq);
            e = e.set("audioStart", sound_start.text()).set("audioDuration", Rat::frame(a.duration, seq).text());
        }
        let levels = heard.map_or(vec![], |(t, c)| self.levels(t, c, sound_start, seq));
        if let Content::Multicam { multicam, angle } = &c.content {
            e.children.extend(levels);
            let m = p.multicam(*multicam).unwrap();
            let ear = m.audio_angle.unwrap_or(*angle);
            let source = |a: usize, what: &str| El::new("mc-source").set("angleID", angle_id(m.id, a)).set("srcEnable", what);
            if ear == *angle {
                let mut x = source(ear, "all");
                x.children = looks;
                e.add(x);
            } else {
                let mut x = source(*angle, "video");
                x.children = looks;
                e.add(x);
                e.add(source(ear, "audio"));
            }
        } else {
            e.children.extend(looks);
            e.children.extend(levels);
        }
        notes::clip_losses(&mut self.n.lost, p, t.kind, c, &CAN);
        if let Some((t, c)) = pair {
            notes::clip_losses(&mut self.n.lost, p, t.kind, c, &CAN);
        }
        // Clips that are linked without being the same range cannot say so here.
        let linked = c.link.map_or(1, |l| self.links[&l]);
        if linked > 1 + pair.is_some() as usize && !sound {
            self.n.lost.about("Links between picture and sound that do not cover the same range", &who);
        }
        Ok(Some((e, start)))
    }

    /// Local start time and the time map for clips that do not play at normal speed.
    fn timing(&mut self, s: &Sequence, c: &Clip, base: Rat, length: f64, own: Rate) -> (Rat, Option<El>) {
        let seq = s.settings.rate;
        let rates = [own, seq];
        let sr = s.settings.sample_rate;
        let src = Rat::seconds(c.src_in, &rates, sr);
        if c.speed.is_normal() && !c.speed.freeze {
            return (base + src, None);
        }
        let span = c.source_span(seq);
        let whole = Rat::seconds(length.max(c.src_in + span), &rates, sr);
        let long = Rat::frame(c.duration, seq);
        let point = |t: Rat, v: Rat| El::new("timept").set("time", t.text()).set("value", (base + v).text()).set("interp", "linear");
        // The format calls these times the new time of the clip and its old time. The new time may begin anywhere.
        // Resolve is said to want it from zero, so there the timecode of the file only stands in the old time.
        let top = if self.resolve { Rat::ZERO } else { base };
        let mut m = El::new("timeMap");
        m = match c.speed.fill {
            FrameFill::Nearest => m,
            FrameFill::Blend => m.set("frameSampling", "frame-blending"),
            FrameFill::OpticalFlow => m.set("frameSampling", "optical-flow"),
        };
        m = m.set("preservesPitch", flag(c.speed.keep_pitch));
        if c.speed.freeze {
            return (Rat::ZERO, Some(m.with(point(Rat::ZERO, src)).with(point(long, src))));
        }
        if c.speed.ramp.as_ref().is_none_or(|r| r.keys.is_empty()) {
            let r = Rat::approx(c.speed.rate, 100_000);
            let end = whole / r;
            return if c.speed.reverse {
                let start = (whole - src - long * r).max(Rat::ZERO) / r;
                (top + start, Some(m.with(point(top, whole)).with(point(top + end, Rat::ZERO))))
            } else {
                (top + src / r, Some(m.with(point(top, Rat::ZERO)).with(point(top + end, whole))))
            };
        }
        self.n.changed.about("Speed ramps are written as short pieces of constant speed", &name_of(self.p, c));
        let pts: Vec<(Rat, Rat)> = curve::speed_points(c, seq).iter().map(|(f, v)| (Rat::frame(*f, seq), Rat::approx(*v, 10_000_000))).collect();
        let (first, last) = (pts[0].1, pts[pts.len() - 1].1);
        let (before, after) = if c.speed.reverse { (whole - first, last) } else { (first, whole - last) };
        let whole_frames = |t: Rat| Rat::frame(t.max(Rat::ZERO).frames(seq), seq);
        let start = whole_frames(before);
        let (low, high) = if c.speed.reverse { (whole, Rat::ZERO) } else { (Rat::ZERO, whole) };
        if start.is_positive() {
            m.add(point(top, low));
        }
        pts.iter().for_each(|(t, v)| {
            m.add(point(top + start + *t, *v));
        });
        if whole_frames(after).is_positive() {
            m.add(point(top + start + long + whole_frames(after), high));
        }
        (top + start, Some(m))
    }

    fn title(&mut self, s: &Sequence, c: &Clip, e: &mut El) {
        let Content::Generator { kind } = &c.content else { return };
        let def = registry::generator(kind).unwrap();
        let get = |k: &str| look::fixed(&c.params, def, k);
        let who = name_of(self.p, c);
        for l in look::title_losses(c) {
            self.n.lost.about(l, &who);
        }
        if kind == "counter" {
            self.n.changed.about("Counters become text with their last number", &who);
        }
        let k = TITLE_HEIGHT / s.settings.height as f64;
        let size = get("size").num();
        let weight = get("weight").num();
        let italic = get("italic").bool();
        self.styles += 1;
        let id = format!("ts{}", self.styles);
        let face = look::face(weight);
        let mut style = El::new("text-style")
            .set("font", get("font").text())
            .set("fontSize", look::short(size * k))
            .set("fontFace", if italic { format!("{face} Italic") } else { face.into() })
            .set("fontColor", rgba(get("color").color()))
            .set_if(weight >= 700.0, "bold", 1)
            .set_if(italic, "italic", 1);
        if get("stroke").num() > 0.0 {
            style = style.set("strokeColor", rgba(get("stroke_color").color())).set("strokeWidth", look::short(-get("stroke").num() * k));
        }
        let shadow = get("shadow_offset").point();
        if get("shadow_blur").num() > 0.0 || shadow != [0.0, 0.0] {
            let far = (shadow[0].powi(2) + shadow[1].powi(2)).sqrt() * k;
            let angle = (-shadow[1]).atan2(shadow[0]).to_degrees().rem_euclid(360.0);
            style = style
                .set("shadowColor", rgba(get("shadow_color").color()))
                .set("shadowOffset", pair(far, angle))
                .set("shadowBlurRadius", look::short(get("shadow_blur").num() * k));
        }
        if get("tracking").num() != 0.0 {
            style = style.set("kerning", look::short(get("tracking").num() / 1000.0 * size * k));
        }
        style = style.set("alignment", get("align").text());
        let mut text = El::new("text");
        text.add(El::leaf("text-style", look::title_text(c)).set("ref", &id));
        e.add(text);
        e.add(El::new("text-style-def").set("id", &id).with(style));
    }

    fn caption(&mut self, s: &Sequence, t: &Track, c: &Clip, lane: i32) -> El {
        self.tally.add("caption");
        if !t.style.is_empty() || c.params.keys().any(|k| k != "text") {
            self.n.lost.about("Look of captions. The words and times are kept", &t.name);
        }
        let place = t.style.get("place").map_or(1.0, |p| p.value.point()[1]);
        let text = look::caption_text(c);
        let mut e = El::new("caption").set("lane", lane).set("name", text.replace('\n', " "));
        e = e.set("start", hour(s.settings.rate).text()).set("duration", Rat::frame(c.duration, s.settings.rate).text());
        e = e.set_if(!c.enabled || t.hidden, "enabled", 0).set("role", "iTT?captionFormat=ITT.en");
        e.with(El::leaf("text", text).set("placement", if place < 0.4 { "top" } else { "bottom" }))
    }

    fn look(&mut self, s: &Sequence, c: &Clip, start: Rat) -> Vec<El> {
        let seq = s.settings.rate;
        let (fps, h) = (seq.fps(), s.settings.height as f64);
        let who = name_of(self.p, c);
        let own = look::native_size(self.p, s, c);
        let get = |k: &str| look::fixed(&c.transform, &registry::TRANSFORM, k);
        let mut out = vec![];
        let mut easing = false;
        let mut read = |key: &str, tol: f64| {
            let keys = c.transform.get(key).and_then(|q| curve::bake(q, c.duration, fps, tol));
            easing |= keys.as_ref().is_some_and(|b| b.flattened);
            (get(key).list(), keys.map_or(vec![], |b| b.keys))
        };
        let param = |name: &str, keys: &[(i64, Vec<f64>)], f: &dyn Fn(&[f64]) -> String| {
            let mut a = El::new("keyframeAnimation");
            for (t, v) in keys {
                a.add(El::new("keyframe").set("time", (start + Rat::frame(*t, seq)).text()).set("value", f(v)).set("curve", "linear"));
            }
            El::new("param").set("name", name).with(a)
        };

        let units = units(self.resolve, &get("fit").text(), own, (s.settings.width as f64, h));
        // Sides are measured against the height of the picture.
        let [across, down] = units.crop;
        let sides = [("left", "crop_left", across), ("top", "crop_top", down), ("right", "crop_right", across), ("bottom", "crop_bottom", down)];
        let crops: Vec<_> = sides.iter().map(|(name, key, k)| (*name, *k, read(key, 0.1))).collect();
        if crops.iter().any(|(_, _, v)| v.0[0] != 0.0 || !v.1.is_empty()) {
            let mut r = El::new("trim-rect");
            for (name, k, v) in &crops {
                r = r.set(name, look::short(v.0[0] * k));
            }
            for (name, k, v) in crops.iter().filter(|c| !c.2.1.is_empty()) {
                r.add(param(name, &v.1, &|v| look::short(v[0] * k)));
            }
            out.push(El::new("adjust-crop").set("mode", "trim").with(r));
        }
        let mut fit = get("fit").text();
        if fit == "stretch" {
            if look::fit_scale("stretch", own, (s.settings.width as f64, h)).is_none() {
                self.n.lost.about("Stretch to fill the frame unevenly. The picture fits inside it instead", &who);
            }
            fit = "fit".into();
        }
        if fit != "fit" {
            out.push(El::new("adjust-conform").set("type", &fit));
        }

        let (position, scale, rotation, anchor) = (read("position", 0.25), read("scale", 0.1), read("rotation", 0.05), read("anchor", 0.25));
        let layer = own.1 * look::fit_scale(&fit, own, (s.settings.width as f64, h)).unwrap_or(1.0);
        let place = |v: &[f64]| pair(v[0] / units.place, -v[1] / units.place);
        let sized = |v: &[f64]| pair(v[0] / 100.0, v.get(1).unwrap_or(&v[0]) / 100.0);
        let turned = |v: &[f64]| look::short(-v[0]);
        let pinned = |v: &[f64]| pair(v[0] * 100.0 / layer, -v[1] * 100.0 / layer);
        let rest = |v: &(Vec<f64>, Vec<(i64, Vec<f64>)>), z: f64| v.1.is_empty() && v.0.iter().all(|x| *x == z);
        if !(rest(&position, 0.0) && rest(&scale, 100.0) && rest(&rotation, 0.0) && rest(&anchor, 0.0)) {
            let mut e = El::new("adjust-transform").set("position", place(&position.0)).set("scale", sized(&scale.0));
            e = e.set("rotation", turned(&rotation.0)).set("anchor", pinned(&anchor.0));
            for (name, v, f) in [
                ("position", &position, &place as &dyn Fn(&[f64]) -> String),
                ("scale", &scale, &sized),
                ("rotation", &rotation, &turned),
                ("anchor", &anchor, &pinned),
            ] {
                if !v.1.is_empty() {
                    e.add(param(name, &v.1, f));
                }
            }
            if position.1.len() > 2 && get("spatial_curve").bool() {
                self.n.changed.about("Curved motion paths become straight lines between keyframes", &who);
            }
            out.push(e);
        }
        let opacity = read("opacity", 0.25);
        let mode = blend_mode(c.blend).unwrap_or(0);
        if !rest(&opacity, 100.0) || mode != 0 {
            let mut e = El::new("adjust-blend").set("amount", look::short(opacity.0[0] / 100.0)).set_if(mode != 0, "mode", mode);
            if !opacity.1.is_empty() {
                e.add(param("amount", &opacity.1, &|v| look::short(v[0] / 100.0)));
            }
            out.push(e);
        }
        if easing {
            self.n.changed.about("Eased moves are written as straight keyframes that follow the same path", &who);
        }
        if !out.is_empty() {
            self.tally.add("motion");
        }
        out
    }

    fn levels(&mut self, t: &Track, c: &Clip, start: Rat, seq: Rate) -> Vec<El> {
        let fps = seq.fps();
        let (volume, pan) = (look::volume(c, t, fps), look::pan(c, t, fps));
        let (fade_in, fade_out) = (look::fade(c, "fade_in"), look::fade(c, "fade_out"));
        let who = name_of(self.p, c);
        if volume.track || pan.track {
            self.n.changed.about("Track volume and pan are written into the clips", &t.name);
        }
        if volume.keys.as_ref().is_some_and(|k| k.flattened) || pan.keys.as_ref().is_some_and(|k| k.flattened) {
            self.n.changed.about("Eased volume is written as straight keyframes that follow the same path", &who);
        }
        if self.resolve && (volume.keys.is_some() || pan.keys.is_some() || fade_in + fade_out > 0) {
            self.n.changed.about("DaVinci Resolve may leave out moving volume and sound fades", &who);
        }
        let keyed = |keys: &[(i64, Vec<f64>)], f: &dyn Fn(f64) -> String| {
            let mut a = El::new("keyframeAnimation");
            for (t, v) in keys {
                a.add(El::new("keyframe").set("time", (start + Rat::frame(*t, seq)).text()).set("value", f(v[0])).set("curve", "linear"));
            }
            a
        };
        let db = |v: f64| format!("{}dB", look::short(v));
        let mut out = vec![];
        if volume.base != 0.0 || volume.keys.is_some() || fade_in + fade_out > 0 {
            let mut e = El::new("adjust-volume").set("amount", db(volume.base));
            let mut q = El::new("param").set("name", "amount");
            for (name, f) in [("fadeIn", fade_in), ("fadeOut", fade_out)] {
                if f > 0 {
                    q.add(El::new(name).set("type", "linear").set("duration", Rat::frame(f, seq).text()));
                }
            }
            if let Some(k) = &volume.keys {
                q.add(keyed(&k.keys, &db));
            }
            if !q.children.is_empty() {
                e.add(q);
            }
            out.push(e);
        }
        if pan.base != 0.0 || pan.keys.is_some() {
            let mut e = El::new("adjust-panner").set("mode", 1).set("amount", look::short(pan.base * 100.0));
            if let Some(k) = &pan.keys {
                e.add(El::new("param").set("name", "amount").with(keyed(&k.keys, &|v| look::short(v * 100.0))));
            }
            out.push(e);
        }
        if !out.is_empty() {
            self.tally.add("sound");
        }
        out
    }
}

/// Adds how the timecode of a file is written, where there is a choice.
fn clocked(e: El, m: &MediaItem) -> El {
    e.set_if(m.info.rate.drop_frame() && media_start(m).is_positive(), "tcFormat", if media_drop(m) { "DF" } else { "NDF" })
}

/// What one hundredth means in positions and crops.
struct Units {
    /// Pixels of the timeline for a position of 1.
    place: f64,
    /// Numbers for one percent of the width and of the height of the picture.
    crop: [f64; 2],
}

/// The format measures both in hundredths of the height of the frame. Resolve is said to count them before it fits the
/// picture into the frame, so a picture that is made half as large needs twice the number.
fn units(resolve: bool, fit: &str, own: (f64, f64), frame: (f64, f64)) -> Units {
    if !resolve {
        return Units { place: frame.1 / 100.0, crop: [own.0 / own.1, 1.0] };
    }
    let scale = look::fit_scale(fit, own, frame).unwrap_or_else(|| (frame.0 / own.0).min(frame.1 / own.1));
    Units { place: frame.1 / 100.0 * scale, crop: [own.0 / frame.1, 1.0 / scale] }
}

fn own_rate(m: &MediaItem, seq: Rate) -> Rate {
    if m.info.has_video && m.info.rate.den > 0 && m.info.rate.num > 0 { m.info.rate } else { seq }
}

fn angle_id(multicam: Id, i: usize) -> String {
    format!("angle-{multicam}-{}", i + 1)
}

/// Attributes read best in the order Final Cut writes them, so `offset` goes after `lane`.
fn place_attr(mut el: El, offset: Rat) -> El {
    let i = el.attrs.iter().position(|a| a.0 == "lane").map_or(0, |i| i + 1);
    el.attrs.insert(i, ("offset".into(), offset.text()));
    el
}

/// A transition with its offset counted from the start of its own storyline.
fn shifted(mut el: El, from: i64, rate: Rate) -> El {
    if let Some(a) = el.attrs.iter_mut().find(|a| a.0 == "offset") {
        a.1 = (Rat::parse(&a.1).unwrap_or(Rat::ZERO) - Rat::frame(from, rate)).text();
    }
    el
}

/// Finds sound that covers exactly the range of its linked picture.
fn pair_up<'a>(video: &[&'a Track], audio: &[&'a Track], rate: Rate) -> Pairs<'a> {
    let mut sounds: HashMap<Id, Vec<(&'a Track, &'a Clip)>> = HashMap::new();
    for t in audio.iter().filter(|t| !t.muted) {
        for c in &t.clips {
            if let Some(l) = c.link {
                sounds.entry(l).or_default().push((t, c));
            }
        }
    }
    let mut p = Pairs::default();
    let mut picture: HashMap<Id, Id> = HashMap::new();
    let mut split: HashSet<Id> = HashSet::new();
    for t in video.iter().filter(|t| !t.hidden) {
        for c in &t.clips {
            let Some(list) = c.link.and_then(|l| sounds.get(&l)) else { continue };
            let same = |a: &Clip| {
                let alike = a.content == c.content && a.enabled == c.enabled && a.speed == c.speed;
                // Sound may start or end apart from its picture, as long as it stays in step.
                let split = c.speed.is_normal() && a.start < c.end() && c.start < a.end();
                let edges = (a.start, a.duration) == (c.start, c.duration) || split;
                alike && edges && (a.src_in - c.src_in - rate.seconds(a.start - c.start)).abs() < 1e-6
            };
            if let Some((t, a)) = list.iter().find(|(_, a)| same(a) && !picture.contains_key(&a.id)) {
                p.of.insert(c.id, (t, a));
                picture.insert(a.id, c.id);
                if (a.start, a.duration) != (c.start, c.duration) {
                    split.insert(a.id);
                }
            }
        }
    }
    // A cross fade can only travel with a picture transition over the same frames.
    let mut spans: HashMap<(Option<Id>, Option<Id>, i64, i64), Id> = HashMap::new();
    for t in video {
        for x in &t.transitions {
            if let Some((a, b)) = t.transition_span(x) {
                spans.insert((x.left, x.right, a, b), x.id);
            }
        }
    }
    loop {
        p.fades.clear();
        let mut wrong = vec![];
        for t in audio {
            for x in &t.transitions {
                let Some((a, b)) = t.transition_span(x) else { continue };
                let of = |s: Option<Id>| s.map(|s| picture.get(&s).copied().filter(|_| !split.contains(&s)));
                let (l, r) = (of(x.left), of(x.right));
                let found = if l == Some(None) || r == Some(None) { None } else { spans.get(&(l.flatten(), r.flatten(), a, b)) };
                match found {
                    Some(v) => {
                        p.fades.insert(*v);
                    }
                    None => wrong.extend([x.left, x.right].into_iter().flatten().filter(|s| picture.contains_key(s))),
                }
            }
        }
        if wrong.is_empty() {
            break;
        }
        for s in wrong {
            if let Some(v) = picture.remove(&s) {
                p.of.remove(&v);
            }
        }
    }
    p.taken = picture.into_keys().collect();
    p
}

fn time(e: &El, key: &str) -> Option<Rat> {
    e.attr(key).and_then(Rat::parse).filter(|t| t.f64().abs() < 1e8)
}

/// Text of a title. White space between its styled parts is only layout of the file.
fn styled(e: &El) -> String {
    if e.child("text-style").is_none() || !e.text.trim().is_empty() {
        return e.full_text().trim().into();
    }
    e.all("text-style").map(El::full_text).collect()
}

fn numbers(t: &str) -> Vec<f64> {
    t.split_whitespace().filter_map(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).collect()
}

fn lead(t: &str) -> Option<f64> {
    let t = t.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))).unwrap_or(t.len());
    t[..end].parse::<f64>().ok().filter(|v| v.is_finite())
}

fn level(t: &str) -> Option<f64> {
    if t.to_ascii_lowercase().contains("inf") { Some(-96.0) } else { lead(t).map(|v| v.clamp(-96.0, 24.0)) }
}

fn color(t: &str) -> Option<String> {
    let v = numbers(t);
    (v.len() >= 3).then(|| look::hex([v[0] as f32, v[1] as f32, v[2] as f32, v.get(3).copied().unwrap_or(1.0) as f32]))
}

/// Size and rate from names such as `FFVideoFormat1080p2997` or `FFVideoFormat3840x2160p24`.
fn named_format(name: &str) -> (Option<(u32, u32)>, Option<Rate>) {
    let Some(rest) = name.strip_prefix("FFVideoFormat") else { return (None, None) };
    let digits = |s: &str| s.chars().take_while(|c| c.is_ascii_digit()).collect::<String>();
    let start = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
    let rest = &rest[start..];
    let a = digits(rest);
    let mut tail = &rest[a.len()..];
    let mut size = match a.as_str() {
        "1080" => Some((1920, 1080)),
        "720" => Some((1280, 720)),
        _ => None,
    };
    if let Some(r) = tail.strip_prefix('x') {
        let b = digits(r);
        size = a.parse().ok().zip(b.parse().ok());
        tail = &r[b.len()..];
    }
    let fast = tail.starts_with('i');
    let rate = digits(tail.trim_start_matches(['p', 'i']));
    let rate = match rate.as_str() {
        "2398" => Some(Rate::new(24000, 1001)),
        "2997" => Some(Rate::new(30000, 1001)),
        // Interlaced formats are named by their fields.
        "5994" if fast => Some(Rate::new(30000, 1001)),
        "50" if fast => Some(Rate::new(25, 1)),
        "5994" => Some(Rate::new(60000, 1001)),
        r => r.parse::<u32>().ok().filter(|r| (10..=240).contains(r)).map(|r| Rate::new(r, 1)),
    };
    (size, rate)
}

/// The speed Final Cut plays a file at when its rate is close to the rate of the timeline.
fn conformed(media: f64, seq: f64) -> f64 {
    let near = |a: f64, b: f64| (a - b).abs() < 0.02;
    let ntsc = 1000.0 / 1001.0;
    let film = |r: f64| near(r, 24.0) || near(r, 24.0 * ntsc) || near(r, 25.0);
    if near(media, seq) {
        return 1.0;
    }
    if film(media) && film(seq) {
        return seq / media;
    }
    if near(media, 50.0) && (near(seq, 24.0) || near(seq, 24.0 * ntsc)) {
        return seq * 2.0 / media;
    }
    let (m, s) = (near(media, 30.0) || near(media, 60.0), near(seq, 30.0 * ntsc) || near(seq, 60.0 * ntsc));
    if m && s {
        return ntsc;
    }
    let (m, s) = (near(media, 30.0 * ntsc) || near(media, 60.0 * ntsc), near(seq, 30.0) || near(seq, 60.0));
    if m && s { 1.0 / ntsc } else { 1.0 }
}

struct Asset {
    media: Id,
    start: Rat,
    length: Option<Rat>,
    still: bool,
    video: bool,
    audio: bool,
    size: (f64, f64),
}

/// The timeline that is being filled.
struct Sheet {
    rate: Rate,
    size: (f64, f64),
    video: Lanes<i32>,
    audio: Lanes<String>,
    /// How close to the main storyline each sound track came.
    near: HashMap<String, i32>,
    captions: Lanes<String>,
    markers: Vec<Marker>,
}

/// Where an element sits: how its container's time relates to the sequence and what part of it shows.
#[derive(Clone)]
struct At<'a> {
    outer: Map,
    /// Set inside clips, which cut off what lies outside them.
    window: Option<(Rat, Rat)>,
    lane: i32,
    on: bool,
    group: Option<Id>,
    look: Look,
    /// Name of the clip around it, for parts that have none.
    name: &'a str,
    depth: usize,
}

/// Settings with keyframes in sequence frames, so clips inside clips can take them over.
#[derive(Clone, Default)]
struct Look {
    video: ParamMap,
    audio: ParamMap,
    blend: Option<Blend>,
}

/// A clip that was made from an element.
#[derive(Clone, Copy)]
struct Made {
    kind: TrackKind,
    track: usize,
    id: Id,
    start: i64,
    end: i64,
}

struct Reader<'a> {
    b: Builder,
    /// The file counts positions and crops as Resolve does.
    resolve: bool,
    resources: HashMap<&'a str, &'a El>,
    /// Whether the timecode of an asset drops numbers. Only the clips that use it say so.
    drops: HashMap<&'a str, bool>,
    assets: HashMap<String, Asset>,
    compounds: HashMap<String, Id>,
    /// Multicams that are read, with the ids the file gives their angles.
    multicams: HashMap<String, (Id, Vec<String>)>,
    open: Vec<String>,
}

/// Puts files back where they stood before `Writer::half` wrapped them.
fn unwrapped(root: &El) -> El {
    let mut wrapped: HashMap<&str, (&str, Rat, Option<&str>)> = HashMap::new();
    for m in root.all("resources").flat_map(|r| r.all("media")).filter(|m| m.attr("id").is_some_and(|i| i.starts_with(HALF))) {
        if let Some((c, id)) = m.at("sequence/spine/asset-clip").zip(m.attr("id")) {
            wrapped.insert(id, (c.attr("ref").unwrap_or(""), time(c, "start").unwrap_or(Rat::ZERO), c.attr("tcFormat")));
        }
    }
    fn walk(e: &mut El, wrapped: &HashMap<&str, (&str, Rat, Option<&str>)>) {
        if e.name == "ref-clip"
            && let Some((asset, start, clock)) = e.attr("ref").and_then(|r| wrapped.get(r)).copied()
        {
            e.attrs.extend(clock.map(|c| ("tcFormat".into(), c.into())));
            e.name = "asset-clip".into();
            let retimed = e.child("timeMap").is_some();
            let later = |v: &mut String| *v = (Rat::parse(v).unwrap_or(Rat::ZERO) + start).text();
            for (k, v) in &mut e.attrs {
                match k.as_str() {
                    "ref" => *v = asset.into(),
                    "start" if !retimed => later(v),
                    _ => {}
                }
            }
            for x in e.children.iter_mut().filter(|c| c.name == "timeMap").flat_map(|m| &mut m.children) {
                x.attrs.iter_mut().filter(|a| a.0 == "value").for_each(|a| later(&mut a.1));
            }
            if !retimed {
                // Everything that counts in the time of the clip moves with its start.
                shift(e, start);
            }
        }
        e.children.iter_mut().for_each(|c| walk(c, wrapped));
    }
    fn shift(e: &mut El, by: Rat) {
        for c in &mut e.children {
            let key = match c.name.as_str() {
                "keyframe" => "time",
                "marker" | "chapter-marker" => "start",
                n if n.starts_with("adjust-") || matches!(n, "param" | "keyframeAnimation" | "trim-rect") => {
                    shift(c, by);
                    continue;
                }
                _ if c.attr("lane").is_some() => "offset",
                _ => continue,
            };
            c.attrs.iter_mut().filter(|a| a.0 == key).for_each(|a| a.1 = (Rat::parse(&a.1).unwrap_or(Rat::ZERO) + by).text());
        }
    }
    let mut out = root.clone();
    walk(&mut out, &wrapped);
    out
}

pub fn read(root: &El, file: &Path, resolve: bool) -> Result<(Project, Report)> {
    let plain;
    let root = if resolve {
        plain = unwrapped(root);
        &plain
    } else {
        root
    };
    let mut resources = HashMap::new();
    for e in root.all("resources").flat_map(|r| &r.children) {
        if let Some(id) = e.attr("id") {
            resources.entry(id).or_insert(e);
        }
    }
    let mut drops = HashMap::new();
    root.walk(&mut |e| {
        if let (Some(id), Some(f)) = (e.attr("ref"), e.attr("tcFormat")) {
            drops.entry(id).or_insert(f == "DF");
        }
    });
    let mut r = Reader { b: Builder::new(file), resolve, resources, drops, assets: HashMap::new(), compounds: HashMap::new(), multicams: HashMap::new(), open: vec![] };
    let mut projects: Vec<(&str, &El)> = vec![];
    let mut loose: Vec<&El> = vec![];
    fn gather<'a>(e: &'a El, projects: &mut Vec<(&'a str, &'a El)>, loose: &mut Vec<&'a El>, depth: usize) {
        for c in e.children.iter().filter(|_| depth < MAX_NESTING) {
            match c.name.as_str() {
                "library" | "event" => gather(c, projects, loose, depth + 1),
                "project" => projects.extend(c.child("sequence").map(|s| (c.attr("name").unwrap_or(""), s))),
                "sequence" => projects.push((c.attr("name").unwrap_or(""), c)),
                "clip" | "asset-clip" | "ref-clip" | "mc-clip" | "sync-clip" | "audition" => loose.push(c),
                _ => {}
            }
        }
    }
    gather(root, &mut projects, &mut loose, 0);
    if let Some(n) = root.at("library/event").or_else(|| root.child("event")).and_then(|e| e.attr("name")).filter(|n| !n.trim().is_empty()) {
        r.b.p.name = n.trim().into();
    }
    let mut active = 0;
    for (name, s) in &projects {
        let id = r.sequence(name, s);
        if active == 0 {
            active = id;
        }
    }
    if projects.is_empty() && !loose.is_empty() {
        r.b.notes.changed.say("The file holds clips but no project, so they are placed one after another");
        active = r.clips(&loose);
    }
    if active == 0 {
        return Err(InterchangeError::Parse { format: FORMAT, reason: "it holds no project and no clips".into() });
    }
    let b = &mut r.b;
    let lines = [
        ("clip", "clip", ""),
        ("nested", "compound clip", ""),
        ("multicam", "multicam clip", ""),
        ("title", "title", ""),
        ("caption", "caption", ""),
        ("transition", "transition", ""),
        ("marker", "marker", ""),
    ];
    b.tally.keep(&mut b.notes.kept, &lines);
    r.b.finish(FORMAT, active)
}

impl<'a> Reader<'a> {
    fn format(&mut self, id: Option<&str>) -> (Option<(u32, u32)>, Option<Rate>, Option<ColorMode>) {
        let Some(f) = id.and_then(|i| self.resources.get(i)).filter(|f| f.name == "format") else { return (None, None, None) };
        let (size, rate) = named_format(f.attr("name").unwrap_or(""));
        let n = |k: &str| f.attr(k).and_then(|v| v.trim().parse::<u32>().ok()).filter(|v| (1..=32768).contains(v));
        let given =
            time(f, "frameDuration").filter(|t| t.is_positive()).map(|t| Rate::from_fps(t.inverse().f64())).filter(|r| (1.0..=1000.0).contains(&r.fps()));
        let color = f.attr("colorSpace").map(|c| match c {
            c if c.contains("PQ") => ColorMode::Hdr10,
            c if c.contains("HLG") => ColorMode::Hlg,
            _ => ColorMode::Rec709,
        });
        (n("width").zip(n("height")).or(size), given.or(rate), color)
    }

    fn asset(&mut self, id: &str, name: &str, seq: Rate) -> &Asset {
        if !self.assets.contains_key(id) {
            let e = self.resources.get(id).copied().filter(|e| e.name == "asset");
            let made = match e {
                Some(e) => {
                    let (size, rate, _) = self.format(e.attr("format"));
                    let still =
                        e.attr("format").is_some_and(|f| self.resources.get(f).and_then(|f| f.attr("name")).is_some_and(|n| n.ends_with("RateUndefined")));
                    let reps: Vec<&El> = e.all("media-rep").collect();
                    let rep = reps.iter().find(|r| r.attr("kind").is_none_or(|k| k == "original-media")).or(reps.first());
                    let src = rep.and_then(|r| r.attr("src")).or(e.attr("src")).unwrap_or("");
                    let has = |k: &str| e.attr(k).map(|v| v == "1");
                    let video = has("hasVideo").or(e.attr("format").map(|_| true));
                    let audio = has("hasAudio");
                    let known = video.is_some() || audio.is_some();
                    let start = time(e, "start").unwrap_or(Rat::ZERO);
                    let length = time(e, "duration").filter(|d| d.is_positive());
                    let still = still || path::kind(src) == Some(MediaKind::Image);
                    let sr = e.attr("audioRate").and_then(|r| lead(r).map(|v| if v < 1000.0 { v * 1000.0 } else { v })).unwrap_or(48000.0).clamp(0.0, 1e6);
                    let info = MediaInfo {
                        duration: if still { 0.0 } else { length.map_or(0.0, Rat::f64) },
                        width: size.map_or(0, |s| s.0),
                        height: size.map_or(0, |s| s.1),
                        channels: if audio == Some(true) { e.attr("audioChannels").and_then(|c| c.parse().ok()).unwrap_or(2u32).clamp(1, 64) } else { 0 },
                        sample_rate: if audio == Some(true) { sr as u32 } else { 0 },
                        ..MediaInfo::default()
                    };
                    let title = e.attr("name").unwrap_or("").to_string();
                    let media = self.b.media(Source {
                        name: title,
                        path: src.into(),
                        kind: still.then_some(MediaKind::Image),
                        video: known.then_some(video == Some(true)),
                        audio: known.then_some(audio == Some(true)),
                        info,
                        rate: rate.or(Some(seq)),
                        start: Some(start),
                        drop: self.drops.get(id).copied(),
                    });
                    if let Some(r) = e.child("metadata").and_then(|m| m.all("md").find(|m| m.attr("key") == Some(REEL))).and_then(|m| m.attr("value")) {
                        self.b.set_reel(media, r);
                    }
                    Asset {
                        media,
                        start,
                        length,
                        still,
                        video: video.unwrap_or(audio != Some(true)),
                        audio: audio == Some(true),
                        size: size.map_or((0.0, 0.0), |s| (s.0 as f64, s.1 as f64)),
                    }
                }
                None => {
                    let media = self.b.media(Source { name: name.into(), ..Source::default() });
                    Asset { media, start: Rat::ZERO, length: None, still: false, video: true, audio: false, size: (0.0, 0.0) }
                }
            };
            self.assets.insert(id.into(), made);
        }
        &self.assets[id]
    }

    fn sheet(&mut self, format: Option<&str>, name: &str) -> (Sheet, SequenceSettings) {
        let (size, rate, color) = self.format(format);
        let mut settings = SequenceSettings { color: color.unwrap_or_default(), ..SequenceSettings::default() };
        match size {
            Some(s) => (settings.width, settings.height) = s,
            None => self.b.notes.changed.about("Gives no frame size, so it is 1920 by 1080", name),
        }
        match rate.filter(|r| (5.0..=240.0).contains(&r.fps())) {
            Some(r) => settings.rate = r,
            None => self.b.notes.changed.about(format!("Gives no frame rate, so VOUY used {}", look::short(settings.rate.fps())), name),
        }
        let sheet = Sheet {
            rate: settings.rate,
            size: (settings.width as f64, settings.height as f64),
            video: Lanes::new(),
            audio: Lanes::new(),
            near: HashMap::new(),
            captions: Lanes::new(),
            markers: vec![],
        };
        (sheet, settings)
    }

    fn sequence(&mut self, name: &str, e: &'a El) -> Id {
        let (mut sheet, mut settings) = self.sheet(e.attr("format"), name);
        if let Some(r) = e.attr("audioRate").and_then(lead) {
            settings.sample_rate = if r < 1000.0 { r * 1000.0 } else { r } as u32;
        }
        let id = self.b.id();
        let begin = time(e, "tcStart").unwrap_or(Rat::ZERO);
        if begin.is_positive() && self.open.is_empty() {
            self.b
                .notes
                .changed
                .about(format!("The timeline starts at {}. In VOUY it starts at zero", settings.rate.timecode(begin.frames(settings.rate))), name);
        }
        if let Some(spine) = e.child("spine") {
            let first = spine.children.iter().find_map(|c| time(c, "offset")).unwrap_or(Rat::ZERO);
            let origin = if begin.is_positive() && first >= begin { begin } else { Rat::ZERO };
            let at = At { outer: Map::shift(Rat::ZERO, Rat::ZERO), window: None, lane: 0, on: true, group: None, look: Look::default(), name: "", depth: 0 };
            self.spine(&mut sheet, spine, &at, Rat::ZERO, origin);
        }
        self.fill(id, name, settings, sheet);
        id
    }

    /// Clips without a project, one after another.
    fn clips(&mut self, list: &[&'a El]) -> Id {
        let format = list.iter().find_map(|c| c.attr("format").or_else(|| self.resources.get(c.attr("ref")?)?.attr("format")));
        let format = format.or_else(|| {
            let mut found = None;
            list.iter().for_each(|c| c.walk(&mut |e| found = found.or_else(|| self.resources.get(e.attr("ref")?)?.attr("format"))));
            found
        });
        let (mut sheet, settings) = self.sheet(format, "Clips");
        let id = self.b.id();
        let mut pos = Rat::ZERO;
        for c in list {
            let at = At { outer: Map::shift(Rat::ZERO, Rat::ZERO), window: None, lane: 0, on: true, group: None, look: Look::default(), name: "", depth: 0 };
            self.place(&mut sheet, c, &at, pos);
            pos = pos + Rat::frame(self.length(c, sheet.rate, 0).frames(sheet.rate), sheet.rate);
        }
        self.fill(id, "Clips", settings, sheet);
        id
    }

    fn fill(&mut self, id: Id, name: &str, settings: SequenceSettings, sheet: Sheet) {
        let mut tracks = vec![];
        let mut video = sheet.video.tracks;
        video.sort_by_key(|t| (t.0, t.1));
        for (i, (_, _, mut t)) in video.into_iter().enumerate() {
            t.name = format!("V{}", i + 1);
            tracks.push(t);
        }
        tracks.extend(sheet.captions.tracks.into_iter().map(|t| t.2));
        let mut audio = sheet.audio.tracks;
        audio.sort_by(|a, b| {
            let near = |k: &String| -sheet.near.get(k).copied().unwrap_or(0);
            near(&a.0).cmp(&near(&b.0)).then_with(|| a.0.cmp(&b.0)).then(a.1.cmp(&b.1))
        });
        tracks.extend(audio.into_iter().map(|t| t.2));
        let mut n: HashMap<Id, usize> = HashMap::new();
        tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.link).for_each(|l| *n.entry(l).or_default() += 1);
        for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
            if c.link.is_some_and(|l| n[&l] < 2) {
                Arc::make_mut(c).link = None;
            }
        }
        link_pairs(&mut self.b, &mut tracks);
        let mut markers = sheet.markers;
        markers.sort_by_key(|m| m.frame);
        self.b.sequence(id, name, settings, tracks, markers);
    }

    /// How long an element is on its parent's timeline.
    fn length(&mut self, e: &'a El, seq: Rate, depth: usize) -> Rat {
        if let Some(d) = time(e, "duration") {
            return d.max(Rat::ZERO);
        }
        if depth > MAX_NESTING {
            return Rat::ZERO;
        }
        match e.name.as_str() {
            "audition" => e.children.first().map_or(Rat::ZERO, |c| self.length(c, seq, depth + 1)),
            "spine" => e.children.iter().filter(|c| c.name != "transition").fold(Rat::ZERO, |a, c| a + self.length(c, seq, depth + 1)),
            "asset-clip" | "video" | "audio" => {
                let a = self.asset(e.attr("ref").unwrap_or(""), e.attr("name").unwrap_or(""), seq);
                let left = a.length.map(|l| l - time(e, "start").map_or(Rat::ZERO, |s| s - a.start));
                left.unwrap_or(Rat::ZERO).max(Rat::ZERO)
            }
            _ => Rat::ZERO,
        }
    }

    /// Elements one after another from `base` in the time of the container. `origin` is what the first offset counts from.
    fn spine(&mut self, sh: &mut Sheet, e: &'a El, at: &At<'a>, base: Rat, origin: Rat) -> Vec<Made> {
        let mut pos = Rat::ZERO;
        let mut all = vec![];
        // Place in the list, start, end and the clips each element became.
        let mut items: Vec<(usize, Rat, Rat, Vec<Made>)> = vec![];
        for (i, c) in e.children.iter().enumerate() {
            if matches!(c.name.as_str(), "transition" | "note" | "metadata") {
                continue;
            }
            let long = self.length(c, sh.rate, 0);
            let start = time(c, "offset").map_or(pos, |o| (o - origin).max(pos));
            let made = self.place(sh, c, at, base + start);
            pos = start + long;
            all.extend(&made);
            items.push((i, start, pos, made));
        }
        for (i, x) in e.children.iter().enumerate().filter(|(_, c)| c.name == "transition") {
            let name = x.child("filter-video").or_else(|| x.child("filter-audio")).and_then(|f| f.attr("name")).or(x.attr("name")).unwrap_or("Cross Dissolve");
            let title = x.attr("name").filter(|n| !n.eq_ignore_ascii_case("cross dissolve") && x.child("filter-video").is_some()).unwrap_or(name);
            if at.window.is_some() {
                self.b.notes.lost.about("Transitions inside a clip that is opened up", title);
                continue;
            }
            let next = items.partition_point(|x| x.0 < i);
            let (l, r) = (next.checked_sub(1).map(|k| &items[k]), items.get(next));
            let (l, r) = (l.cloned(), r.cloned());
            let Some(cut) = r.as_ref().map(|r| r.1).or(l.as_ref().map(|l| l.2)) else { continue };
            let long = time(x, "duration").unwrap_or(Rat::ZERO);
            let begin = time(x, "offset").map_or(cut - long / Rat::int(2), |o| o - origin);
            let frame = |t: Rat| at.outer.find(base + t).frames(sh.rate);
            let (cut, a, b) = (frame(cut), frame(begin), frame(begin + long));
            if b <= a {
                continue;
            }
            let mut used = false;
            let sounds = x.child("filter-audio").is_some();
            let shows = x.child("filter-video").is_some() || !sounds;
            for kind in [TrackKind::Video, TrackKind::Audio] {
                if !(if kind == TrackKind::Video { shows } else { sounds }) {
                    continue;
                }
                let side = |x: &Option<(usize, Rat, Rat, Vec<Made>)>, start: bool| {
                    x.iter().flat_map(|x| &x.3).filter(|m| m.kind == kind && if start { m.start == cut } else { m.end == cut }).copied().collect::<Vec<Made>>()
                };
                let (left, mut right) = (side(&l, false), side(&r, true));
                let mut joins: Vec<(Option<Made>, Option<Made>)> = vec![];
                for m in left {
                    let k = right.iter().position(|r| r.track == m.track);
                    joins.push((Some(m), k.map(|k| right.remove(k))));
                }
                joins.extend(right.into_iter().map(|r| (None, Some(r))));
                for (l, r) in joins {
                    let track = l.or(r).unwrap().track;
                    let (known, params) = notes::transition_kind(title).unwrap_or_else(|| {
                        if kind == TrackKind::Video {
                            self.b.notes.changed.say(format!("Transition '{}' becomes a dissolve", title.chars().take(60).collect::<String>()));
                        }
                        ("cross_dissolve", ParamMap::new())
                    });
                    let (known, params) = match kind {
                        TrackKind::Audio => ("crossfade", ParamMap::new()),
                        _ if known == "crossfade" => ("cross_dissolve", ParamMap::new()),
                        _ => (known, params),
                    };
                    let align = match (l.is_some() && r.is_some(), cut - a, b - cut) {
                        (true, 0, _) => Align::Start,
                        (true, _, 0) => Align::End,
                        _ => Align::Center,
                    };
                    let id = self.b.id();
                    let list = if kind == TrackKind::Video { &mut sh.video.tracks[track].2 } else { &mut sh.audio.tracks[track].2 };
                    list.transitions.push(Transition {
                        id,
                        kind: known.into(),
                        left: l.map(|m| m.id),
                        right: r.map(|m| m.id),
                        duration: b - a,
                        align,
                        ease: Ease::Linear,
                        params,
                    });
                    used = true;
                }
            }
            if used {
                self.b.tally.add("transition");
            } else {
                self.b.notes.lost.about("Transitions that touch no clip", title);
            }
        }
        all
    }

    /// Puts an element at `o` in the time of its container, with everything inside and connected to it.
    fn place(&mut self, sh: &mut Sheet, e: &'a El, at: &At<'a>, o: Rat) -> Vec<Made> {
        if at.depth > 60 {
            self.b.notes.lost.say("Clips that are nested too deeply");
            return vec![];
        }
        let name = Some(e.attr("name").unwrap_or("").trim()).filter(|n| !n.is_empty()).unwrap_or(at.name);
        let lane = at.lane + e.attr("lane").and_then(|l| l.trim().parse::<i32>().ok()).unwrap_or(0).clamp(-9999, 9999);
        match e.name.as_str() {
            "audition" => {
                let Some(c) = e.children.first() else { return vec![] };
                if e.children.len() > 1 {
                    self.b.notes.changed.about("Only the picked clip of an audition is kept", c.attr("name").unwrap_or(""));
                }
                return self.place(sh, c, &At { lane, depth: at.depth + 1, ..at.clone() }, o);
            }
            "spine" => {
                let origin = e.children.iter().find_map(|c| time(c, "offset")).unwrap_or(Rat::ZERO);
                return self.spine(sh, e, &At { lane, depth: at.depth + 1, ..at.clone() }, o, origin);
            }
            "asset-clip" | "video" | "audio" | "title" | "caption" | "ref-clip" | "mc-clip" | "gap" | "clip" | "sync-clip" => {}
            other => {
                self.b.notes.lost.about(format!("Elements of type '{}'", other.chars().take(40).collect::<String>()), name);
                return vec![];
            }
        }
        let long = self.length(e, sh.rate, 0);
        let shown = match at.window {
            Some((from, to)) => at.outer.window(from, to, o, o + long),
            None => {
                let x = at.outer.find(o);
                Some((x, x + long))
            }
        };
        let Some((a, b)) = shown.filter(|(a, b)| b > a) else {
            if e.name != "gap" && at.window.is_none() {
                self.b.notes.lost.about("Clips with no length", name);
            }
            return vec![];
        };
        // Local start of the element. Files leave it out when it is the start of the source.
        let source = e.attr("ref").unwrap_or("");
        let is_asset = self.resources.get(source).is_none_or(|r| r.name == "asset");
        let base = match e.name.as_str() {
            "asset-clip" | "video" | "audio" if is_asset => self.asset(source, name, sh.rate).start,
            "ref-clip" | "mc-clip" => {
                self.resources.get(source).and_then(|m| m.child("sequence").or(m.child("multicam"))).and_then(|s| time(s, "tcStart")).unwrap_or(Rat::ZERO)
            }
            _ => Rat::ZERO,
        };
        let holds = matches!(e.name.as_str(), "clip" | "sync-clip");
        let start = time(e, "start").unwrap_or_else(|| {
            if holds {
                time(e, "tcStart")
                    .or_else(|| e.children.iter().filter(|c| c.attr("lane").is_none_or(|l| l == "0")).find_map(|c| time(c, "offset")))
                    .unwrap_or(Rat::ZERO)
            } else {
                base
            }
        });
        let local = at.outer.then(&Map::shift(o, start), a, b);
        let (fa, fb) = (a.frames(sh.rate), b.frames(sh.rate));
        let on = at.on && e.attr("enabled") != Some("0");

        // Split edits give the sound its own start and length.
        let sound = time(e, "audioStart").zip(time(e, "audioDuration").filter(|d| d.is_positive())).filter(|_| at.window.is_none()).map(|(s, d)| {
            let s = local.find(s).max(Rat::ZERO);
            (s, s + d)
        });
        if holds && sound.is_some_and(|s| s != (a, b)) {
            self.b.notes.lost.about("Split edits of clips with several parts. Their sound is cut with the picture", name);
        }
        let (lo, hi) = sound.map_or((a, b), |s| (a.min(s.0), b.max(s.1)));

        // From local time to the time of what is inside or behind the element.
        let mut inner = local.clone();
        if let Some(m) = self.time_map(e, base, start) {
            inner = inner.then(&m, lo, hi);
        }
        let speed = e.child("conform-rate").filter(|c| c.attr("scaleEnabled") != Some("0")).and_then(|c| lead(c.attr("srcFrameRate")?)).map_or(1.0, |r| {
            // Rates are named with two decimals, as in 23.98 for 24000/1001.
            let exact = r.ceil() * 1000.0 / 1001.0;
            conformed(if (r - exact).abs() < 0.006 { exact } else { r }, sh.rate.fps())
        });
        if speed != 1.0 {
            inner = inner.then(&Map::line(base, base, Rat::approx(speed, 100_000)), lo, hi);
        }

        let mut made = vec![];
        let group = match at.group {
            Some(g) => Some(g),
            None if e.name != "gap" => Some(self.b.id()),
            None => None,
        };
        let native = match e.name.as_str() {
            "asset-clip" | "video" if is_asset => Some(self.asset(source, name, sh.rate).size).filter(|s| s.0 > 0.0 && s.1 > 0.0),
            _ => None,
        };
        let mut look = self.adjust(sh, e, &local, native.unwrap_or(sh.size));
        for (k, v) in &at.look.video {
            look.video.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for (k, v) in &at.look.audio {
            look.audio.entry(k.clone()).or_insert_with(|| v.clone());
        }
        look.blend = look.blend.or(at.look.blend);

        if fb > fa && e.name != "gap" {
            let sound = sound.map_or((fa, fb), |s| (s.0.frames(sh.rate), s.1.frames(sh.rate)));
            let m = Leaf { e, name, lane, on, group, look: &look, a: fa, b: fb, sound, map: &inner, base };
            self.leaf(sh, &m, source, is_asset, &mut made);
        }
        for m in e.children.iter().filter(|c| matches!(c.name.as_str(), "marker" | "chapter-marker")) {
            let Some(t) = time(m, "start") else { continue };
            let f = local.find(t).frames(sh.rate);
            if f < fa || f >= fb {
                self.b.notes.lost.about("Markers outside the used part of a clip", name);
                continue;
            }
            let long = time(m, "duration").map_or(0, |d| d.frames(sh.rate));
            let color = match (m.name.as_str(), m.attr("completed")) {
                ("chapter-marker", _) => 2,
                (_, Some("0")) => 1,
                (_, Some(_)) => 4,
                _ => 0,
            };
            let k = self.b.marker(f, if long > 1 { long } else { 0 }, m.attr("value").unwrap_or(""), m.attr("note").unwrap_or(""), color);
            self.b.tally.add("marker");
            sh.markers.push(k);
        }
        if e.child("keyword").is_some() {
            self.b.notes.lost.about("Keywords", name);
        }
        // Sound that was synchronised is part of the clip. In other clips what has a lane is connected to them.
        let synced = e.all("sync-source").any(|s| s.attr("sourceID") == Some("connected"));
        for c in &e.children {
            let connected = c.attr("lane").is_some_and(|l| l.trim() != "0");
            match c.name.as_str() {
                "audio" | "video" | "clip" | "title" | "caption" | "mc-clip" | "ref-clip" | "sync-clip" | "asset-clip" | "audition" | "spine" | "gap" => {}
                _ => continue,
            }
            let offset = time(c, "offset");
            let inside = !connected || e.name == "sync-clip" && (synced || offset.is_some_and(|o| o < start));
            if holds && inside {
                let at = At { outer: inner.clone(), window: Some((a, b)), lane, on, group, look: look.clone(), name, depth: at.depth + 1 };
                let got = self.place(sh, c, &at, offset.unwrap_or(Rat::ZERO));
                made.extend(got);
            } else {
                // Connected clips count in the time of their parent after any speed change, and may reach past it.
                let at = At {
                    outer: local.clone(),
                    window: at.window.map(|_| (a, b)),
                    lane,
                    on: if at.window.is_some() { on } else { at.on },
                    group: at.window.and(group),
                    look: if at.window.is_some() { look.clone() } else { Look::default() },
                    name: if at.window.is_some() { name } else { "" },
                    depth: at.depth + 1,
                };
                let got = self.place(sh, c, &at, offset.unwrap_or(start));
                if at.window.is_some() {
                    made.extend(got);
                }
            }
        }
        made
    }

    fn time_map(&mut self, e: &El, base: Rat, start: Rat) -> Option<Map> {
        let m = e.child("timeMap")?;
        let mut pts: Vec<(Rat, Rat)> = m.all("timept").filter_map(|p| Some((time(p, "time")?, time(p, "value")?))).collect();
        if pts.len() > 2 && m.all("timept").any(|p| p.attr("interp") != Some("linear")) {
            self.b.notes.changed.about("Smooth speed changes are read as steps between their points", e.attr("name").unwrap_or(""));
        }
        // Some programs count both from the start of the file instead of its timecode.
        let top = |f: fn(&(Rat, Rat)) -> Rat, p: &[(Rat, Rat)]| p.iter().map(f).fold(Rat::ZERO, Rat::max);
        if base.is_positive() && !pts.is_empty() {
            if top(|p| p.1, &pts) < base {
                pts.iter_mut().for_each(|p| p.1 = p.1 + base);
            }
            if top(|p| p.0, &pts) < base && start >= base {
                pts.iter_mut().for_each(|p| p.0 = p.0 + base);
            }
        }
        Map::new(pts)
    }

    fn leaf(&mut self, sh: &mut Sheet, l: &Leaf<'a, '_>, source: &str, is_asset: bool, made: &mut Vec<Made>) {
        let e = l.e;
        let rate = sh.rate;
        let sampling = e.child("timeMap").or(e.child("conform-rate")).and_then(|t| t.attr("frameSampling")).unwrap_or("floor");
        let fill = match sampling {
            "frame-blending" => FrameFill::Blend,
            s if s.starts_with("optical-flow") => FrameFill::OpticalFlow,
            _ => FrameFill::Nearest,
        };
        let enable = e.attr("srcEnable").unwrap_or("all");
        let (mut sees, mut hears) = (enable != "audio" && e.name != "audio", enable != "video" && e.name != "video");
        let mut still = false;
        let mut params = ParamMap::new();
        let content = match e.name.as_str() {
            "asset-clip" | "video" | "audio" if is_asset => {
                let a = self.asset(source, l.name, rate);
                (sees, hears, still) = (sees && a.video, hears && (a.audio || e.name == "audio"), a.still);
                Content::Media { media: a.media }
            }
            "ref-clip" => {
                let Some(id) = self.compound(source, l.name) else { return };
                hears &= self.b.p.sequence(id).is_some_and(|q| q.tracks_of(TrackKind::Audio).any(|t| !t.clips.is_empty()));
                self.b.tally.add("nested");
                Content::Sequence { sequence: id }
            }
            "mc-clip" => {
                let Some((id, angles)) = self.multicam(source, l.name, rate) else { return };
                let find = |what: &str| {
                    let s = e.all("mc-source").find(|s| s.attr("srcEnable").unwrap_or("all") == what || s.attr("srcEnable").unwrap_or("all") == "all")?;
                    angles.iter().position(|a| Some(a.as_str()) == s.attr("angleID"))
                };
                let angle = find("video").unwrap_or(0);
                let voice = find("audio").filter(|a| *a != angle);
                if let (Some(v), Some(m)) = (voice, self.b.p.multicams.iter_mut().find(|m| m.id == id)) {
                    let m = Arc::make_mut(m);
                    if m.audio_angle.is_some_and(|a| a != v) {
                        self.b.notes.changed.about("One multicam uses the sound of several angles. VOUY keeps the last one", l.name);
                    }
                    m.audio_angle = Some(v);
                }
                self.b.tally.add("multicam");
                Content::Multicam { multicam: id, angle }
            }
            "title" => {
                params = self.title(sh, e, l.name);
                self.b.tally.add("title");
                hears = false;
                Content::Generator { kind: "title".into() }
            }
            "caption" => {
                let text = e.all("text").map(styled).collect::<Vec<_>>().join("\n");
                let text = text.trim().to_string();
                if text.is_empty() {
                    return;
                }
                let role = e.attr("role").unwrap_or("Captions");
                let language = role.rsplit_once('.').map(|r| r.1).filter(|r| r.len() < 12).unwrap_or("");
                let title = if language.is_empty() || role == language { "Captions".to_string() } else { format!("Captions {language}") };
                let i = sh.captions.find(&mut self.b, &role.to_string(), TrackKind::Caption, &title, l.a, l.b);
                let id = self.b.id();
                let words = vv_core::captions::fit_words(&text, rate.seconds(l.b - l.a));
                let mut c = Clip::new(id, text.replace('\n', " "), Content::Caption { words }, l.a, l.b - l.a);
                c.params.insert("text".into(), Param::from(text));
                c.enabled = l.on;
                sh.captions.tracks[i].2.clips.push(Arc::new(c));
                self.b.tally.add("caption");
                return;
            }
            "clip" | "sync-clip" => return,
            _ => {
                let Some(p) = self.solid(source, e, l.name) else { return };
                params = p;
                hears = false;
                still = true;
                Content::Generator { kind: "solid".into() }
            }
        };
        // In newer files the sound settings sit on the parts of the sound.
        let parts: Vec<&El> = e.children.iter().filter(|c| matches!(c.name.as_str(), "audio-channel-source" | "audio-role-source")).collect();
        let playing = |c: &&&El| c.attr("active") != Some("0") && c.attr("enabled") != Some("0");
        let part = parts.iter().find(playing).copied();
        hears &= parts.is_empty() || part.is_some();
        let timed = matches!(content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }) && !still;
        let shift = Rat::ZERO - l.base;
        let mut base_clip = Clip::new(0, l.name, content, l.a, l.b - l.a);
        base_clip.params = params;
        base_clip.enabled = l.on;
        base_clip.link = l.group;
        base_clip.note = e.value("note").unwrap_or("").into();
        let map = l.map.moved(shift);
        let pitch = e.child("timeMap").and_then(|m| m.attr("preservesPitch")).map(|k| k == "1");
        let set_time = |c: &mut Clip| {
            let t = curve::timing(&map, c.start, c.duration, rate);
            (c.src_in, c.speed) = (t.src_in, Speed { fill, ..t.speed });
            c.speed.keep_pitch = pitch.unwrap_or(c.speed.keep_pitch);
            t.mixed
        };
        if timed && set_time(&mut base_clip) {
            self.b.notes.changed.about("Plays forwards and backwards in one clip, which VOUY cannot do. Only the main direction is kept", l.name);
        }
        if base_clip.name.is_empty() {
            let p = &self.b.p;
            base_clip.name = match &base_clip.content {
                Content::Media { media } => p.media(*media).map(|m| m.name.clone()),
                Content::Sequence { sequence } => p.sequence(*sequence).map(|s| s.name.clone()),
                Content::Multicam { multicam, .. } => p.multicam(*multicam).map(|m| m.name.clone()),
                _ => self.resources.get(source).and_then(|r| r.attr("name")).map(str::to_string),
            }
            .unwrap_or_default();
        }
        // Keyframes were read against the sequence, so they move to the clip.
        if sees {
            let mut c = base_clip.clone();
            c.id = self.b.id();
            c.transform = l.look.video.clone();
            c.transform.values_mut().flat_map(|q| &mut q.keys).for_each(|k| k.t -= l.a);
            if let Some(p) = c.params.remove("\0position") {
                let by = p.value.point();
                let q = c.transform.entry("position".into()).or_insert_with(|| Param::from([0.0, 0.0]));
                let add = |v: &mut Value| *v = Value::from([v.point()[0] + by[0], v.point()[1] + by[1]]);
                add(&mut q.value);
                q.keys.iter_mut().for_each(|k| add(&mut k.v));
            }
            c.blend = l.look.blend.unwrap_or_default();
            if matches!(c.content, Content::Media { .. }) {
                self.b.tally.add("clip");
            }
            let i = sh.video.find(&mut self.b, &l.lane, TrackKind::Video, "V", l.a, l.b);
            made.push(Made { kind: TrackKind::Video, track: i, id: c.id, start: l.a, end: l.b });
            sh.video.tracks[i].2.clips.push(Arc::new(c));
        }
        if hears {
            let mut c = base_clip;
            c.id = self.b.id();
            if l.sound != (l.a, l.b) && l.sound.1 > l.sound.0 {
                (c.start, c.duration) = (l.sound.0, l.sound.1 - l.sound.0);
                if timed {
                    set_time(&mut c);
                }
            }
            let (a, b) = (c.start, c.end());
            let settle = |m: &ParamMap| {
                let mut m = m.clone();
                m.values_mut().flat_map(|q| &mut q.keys).for_each(|k| k.t -= a);
                m
            };
            c.audio.params = settle(&l.look.audio);
            if let Some(p) = part {
                let local = Map::shift(Rat::frame(l.a, rate), time(e, "start").unwrap_or(l.base));
                let own = self.adjust(sh, p, &local, sh.size);
                c.audio.params.extend(settle(&own.audio));
            }
            let named = part.and_then(|p| p.attr("role")).or(e.attr("audioRole")).or(e.attr("role")).unwrap_or("dialogue");
            let main = named.split('.').next().unwrap_or(named).trim();
            let title = match main {
                "dialogue" => "Dialogue",
                "music" => "Music",
                "effects" => "Effects",
                "" => "Audio",
                m => m,
            };
            if !sees && matches!(c.content, Content::Media { .. }) {
                self.b.tally.add("clip");
            }
            let key = title.to_string();
            let near = sh.near.entry(key.clone()).or_insert(i32::MIN);
            *near = (*near).max(l.lane.min(0));
            let i = sh.audio.find(&mut self.b, &key, TrackKind::Audio, title, a, b);
            made.push(Made { kind: TrackKind::Audio, track: i, id: c.id, start: a, end: b });
            sh.audio.tracks[i].2.clips.push(Arc::new(c));
        }
    }

    fn compound(&mut self, id: &str, name: &str) -> Option<Id> {
        if let Some(c) = self.compounds.get(id) {
            return Some(*c);
        }
        let m = self.resources.get(id).copied();
        let Some(s) = m.and_then(|m| m.child("sequence")) else {
            self.b.notes.lost.about("Compound clips whose content is not in the file", name);
            return None;
        };
        if self.open.iter().any(|o| o == id) || self.open.len() >= MAX_NESTING {
            self.b.notes.lost.say("Compound clips that contain themselves or are nested too deeply");
            return None;
        }
        self.open.push(id.into());
        let title = m.and_then(|m| m.attr("name")).unwrap_or(name);
        let made = self.sequence(title, s);
        self.open.pop();
        self.compounds.insert(id.into(), made);
        Some(made)
    }

    fn multicam(&mut self, id: &str, name: &str, seq: Rate) -> Option<(Id, Vec<String>)> {
        if let Some(m) = self.multicams.get(id) {
            return Some(m.clone());
        }
        let m = self.resources.get(id).copied();
        let Some(x) = m.and_then(|m| m.child("multicam")) else {
            self.b.notes.lost.about("Multicam clips whose content is not in the file", name);
            return None;
        };
        let begin = time(x, "tcStart").unwrap_or(Rat::ZERO);
        let (mut angles, mut ids) = (vec![], vec![]);
        for a in x.all("mc-angle") {
            let title = a.attr("name").unwrap_or("Angle").to_string();
            let mut pos = Rat::ZERO;
            let mut found = None;
            let mut clips = 0;
            for c in a.children.iter().filter(|c| c.name != "transition") {
                let at = time(c, "offset").map_or(pos, |o| if begin.is_positive() && o >= begin { o - begin } else { o });
                pos = at + self.length(c, seq, 0);
                // The media may sit inside a clip element, with its own offset.
                let (leaf, shift) = match c.name.as_str() {
                    "asset-clip" | "video" | "audio" => (Some(c), Rat::ZERO),
                    "clip" | "sync-clip" => {
                        let inner = c.children.iter().find(|x| matches!(x.name.as_str(), "video" | "audio" | "asset-clip"));
                        let from = time(c, "start").or_else(|| time(inner?, "offset")).unwrap_or(Rat::ZERO);
                        (inner, inner.map_or(Rat::ZERO, |i| from - time(i, "offset").unwrap_or(Rat::ZERO)))
                    }
                    _ => (None, Rat::ZERO),
                };
                let Some(leaf) = leaf else { continue };
                clips += 1;
                if found.is_none() {
                    let s = self.asset(leaf.attr("ref").unwrap_or(""), leaf.attr("name").unwrap_or(&title), seq);
                    let from = time(leaf, "start").map_or(Rat::ZERO, |t| t - s.start) + shift;
                    found = Some(Angle { name: title.clone(), media: s.media, offset: (from - at).f64(), sure: None });
                }
            }
            if clips > 1 {
                self.b.notes.lost.about("Later clips in a multicam angle. VOUY keeps one file for each angle", &title);
            }
            if let Some(f) = found {
                angles.push(f);
                ids.push(a.attr("angleID").unwrap_or("").to_string());
            }
        }
        if angles.is_empty() {
            self.b.notes.lost.about("Multicam clips without media", name);
            return None;
        }
        let made = self.b.id();
        let title = m.and_then(|m| m.attr("name")).unwrap_or(name).to_string();
        self.b.p.multicams.push(Arc::new(Multicam { id: made, name: title, angles, audio_angle: None }));
        self.multicams.insert(id.into(), (made, ids.clone()));
        Some((made, ids))
    }

    fn solid(&mut self, source: &str, e: &El, name: &str) -> Option<ParamMap> {
        let effect = self.resources.get(source).copied();
        let title = effect.and_then(|x| x.attr("name")).unwrap_or(name).to_string();
        let uid = effect.and_then(|x| x.attr("uid")).unwrap_or("");
        let given = e.all("param").find(|p| p.attr("name") == Some("Color")).and_then(|p| color(p.attr("value")?));
        let plain = match title.to_lowercase().as_str() {
            "black" => Some("#000000"),
            "white" => Some("#ffffff"),
            "gray" | "grey" | "neutral" => Some("#808080"),
            "red" => Some("#ff0000"),
            "green" => Some("#00ff00"),
            "blue" => Some("#0000ff"),
            _ => None,
        };
        let fill = given.or(plain.map(str::to_string)).or_else(|| uid.contains("Solids").then(|| "#808080".to_string()));
        let Some(fill) = fill else {
            self.b.notes.lost.about(format!("Generated clip '{}'", title.chars().take(60).collect::<String>()), name);
            return None;
        };
        Some(ParamMap::from([("color".to_string(), Param::from(fill.as_str()))]))
    }

    fn title(&mut self, sh: &Sheet, e: &'a El, name: &str) -> ParamMap {
        let mut p = ParamMap::new();
        let text = e.all("text").map(styled).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
        p.insert("text".into(), Param::from(if text.is_empty() { name.to_string() } else { text }));
        let template = e.attr("ref").and_then(|r| self.resources.get(r)).and_then(|r| r.attr("name")).unwrap_or("");
        if !template.is_empty() && !matches!(template, "Basic Title" | "Custom" | "Text") {
            self.b.notes.changed.about(format!("Title template '{}' becomes a plain title", template.chars().take(60).collect::<String>()), name);
        }
        let k = sh.size.1 / TITLE_HEIGHT;
        let used: Vec<&str> = e.all("text").flat_map(|t| t.all("text-style")).filter_map(|s| s.attr("ref")).collect();
        if used.iter().any(|u| Some(u) != used.first()) {
            self.b.notes.changed.about("Titles with several styles take the first one", name);
        }
        // A style can be defined on an earlier title.
        let wanted = used.first().copied();
        let def = e.all("text-style-def").find(|d| wanted.is_none() || d.attr("id") == wanted).or_else(|| e.child("text-style-def"));
        let Some(s) = def.and_then(|d| d.child("text-style")) else { return p };
        let num = |k: &str| s.attr(k).and_then(lead);
        let mut put = |k: &str, v: Value| {
            p.insert(k.into(), Param::from(v));
        };
        let size = num("fontSize").filter(|v| *v > 0.0).map(|v| (v * k).clamp(1.0, 4000.0));
        if let Some(f) = s.attr("font").filter(|f| !f.is_empty()) {
            put("font", f.into());
        }
        if let Some(v) = size {
            put("size", ((v * 1e4).round() / 1e4).into());
        }
        let (mut weight, mut italic) = look::weight(s.attr("fontFace").unwrap_or("Regular"));
        if s.attr("bold") == Some("1") {
            weight = weight.max(700.0);
        }
        italic |= s.attr("italic") == Some("1");
        put("weight", weight.into());
        if italic {
            put("italic", Value::Bool(true));
        }
        if let Some(c) = s.attr("fontColor").and_then(color) {
            put("color", c.as_str().into());
        }
        if let Some(w) = num("strokeWidth").filter(|w| *w != 0.0) {
            put("stroke", (w.abs() * k).into());
            if let Some(c) = s.attr("strokeColor").and_then(color) {
                put("stroke_color", c.as_str().into());
            }
        }
        if let Some(c) = s.attr("shadowColor").and_then(color) {
            put("shadow_color", c.as_str().into());
            put("shadow_blur", (num("shadowBlurRadius").unwrap_or(0.0).abs() * k).into());
            let o = s.attr("shadowOffset").map(numbers).unwrap_or_default();
            if o.len() > 1 {
                let r = o[1].to_radians();
                put("shadow_offset", Value::from([o[0] * k * r.cos(), -o[0] * k * r.sin()]));
            }
        }
        if let Some(v) = num("kerning").zip(size).filter(|v| v.0 != 0.0) {
            put("tracking", (v.0 * k / v.1 * 1000.0).clamp(-200.0, 1000.0).into());
        }
        if let Some(a) = s.attr("alignment") {
            put("align", if matches!(a, "left" | "right") { a } else { "center" }.into());
        }
        // Templates keep the place of their text apart from the place of the clip.
        if let Some(v) = e.all("param").find(|q| q.attr("name") == Some("Position")).and_then(|q| q.attr("value")).map(numbers).filter(|v| v.len() > 1) {
            put("\0position", Value::from([v[0] * k, -v[1] * k]));
        }
        p
    }

    /// Reads the adjustments of an element. Keyframes come out in sequence frames.
    fn adjust(&mut self, sh: &Sheet, e: &'a El, local: &Map, native: (f64, f64)) -> Look {
        let rate = sh.rate;
        let name = e.attr("name").unwrap_or("");
        let mut out = Look::default();
        let frame = |t: Rat| local.find(t).frames(rate);
        // Fixed value and keyframes of a setting that is an attribute, a child `param`, or both.
        let read = |x: &El, key: &str, fall: &str, f: &dyn Fn(&str) -> Option<Value>| -> Option<Param> {
            let q = x.all("param").find(|q| q.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(key)));
            let keys: Vec<Key> = q
                .and_then(|q| q.child("keyframeAnimation"))
                .into_iter()
                .flat_map(|k| k.all("keyframe"))
                .filter_map(|k| {
                    let ease = match k.attr("interp") {
                        Some("ease") => Ease::EaseInOut,
                        Some("easeIn") => Ease::EaseIn,
                        Some("easeOut") => Ease::EaseOut,
                        _ => Ease::Linear,
                    };
                    Some(Key { t: frame(time(k, "time")?), v: f(k.attr("value")?)?, ease })
                })
                .collect();
            let base = x.attr(key).or(q.and_then(|q| q.attr("value"))).and_then(f).or_else(|| keys.first().map(|k| k.v.clone())).or_else(|| f(fall))?;
            let mut p = Param::from(base);
            let mut keys = keys;
            keys.sort_by_key(|k| k.t);
            keys.dedup_by_key(|k| k.t);
            match keys.len() {
                0 => {}
                1 => p.value = keys[0].v.clone(),
                _ => p.keys = keys,
            }
            Some(p)
        };
        let two = |t: &str, x: f64, y: f64| {
            let v = numbers(t);
            v.first().map(|a| Value::from([look::tidy(a * x), look::tidy(v.get(1).unwrap_or(a) * y)]))
        };
        let put = |m: &mut ParamMap, def: &registry::Def, k: &str, q: Option<Param>| {
            if let Some(q) = q
                && (q.animated() || def.param(k).is_none_or(|d| d.default_value() != q.value))
            {
                m.insert(k.into(), q);
            }
        };
        let lost: &mut Group = &mut self.b.notes.lost;
        let mut children: Vec<&El> = e.children.iter().collect();
        // The picture settings of a multicam clip sit on the angle that is shown.
        for s in e.all("mc-source").filter(|s| s.attr("srcEnable").is_none_or(|x| x == "all" || x == "video")) {
            children.extend(&s.children);
        }
        let fit = children.iter().find(|x| x.name == "adjust-conform").and_then(|x| x.attr("type")).unwrap_or("fit").to_string();
        if matches!(fit.as_str(), "fill" | "none") {
            out.video.insert("fit".into(), Param::from(fit.as_str()));
        }
        let layer = native.1 * look::fit_scale(&fit, native, sh.size).unwrap_or(1.0);
        let units = units(self.resolve, &fit, native, sh.size);
        for x in children {
            let off = x.attr("enabled") == Some("0");
            match x.name.as_str() {
                n if off && n.starts_with("adjust-") => {}
                "adjust-transform" => {
                    let t = &registry::TRANSFORM;
                    let position = read(x, "position", "0 0", &|v| two(v, units.place, -units.place));
                    if let Some(q) = &position
                        && q.keys.len() > 2
                    {
                        let bent = x
                            .all("param")
                            .filter(|q| q.attr("name") == Some("position"))
                            .flat_map(|q| q.children.iter().flat_map(|a| a.all("keyframe")))
                            .any(|k| k.attr("curve") != Some("linear"));
                        put(&mut out.video, t, "spatial_curve", Some(Param::from(Value::Bool(bent))));
                    }
                    put(&mut out.video, t, "position", position);
                    put(&mut out.video, t, "scale", read(x, "scale", "1 1", &|v| two(v, 100.0, 100.0)));
                    put(&mut out.video, t, "rotation", read(x, "rotation", "0", &|v| lead(v).map(|v| Value::Num(if v == 0.0 { 0.0 } else { -v }))));
                    put(&mut out.video, t, "anchor", read(x, "anchor", "0 0", &|v| two(v, layer / 100.0, -layer / 100.0)));
                }
                "adjust-crop" => match (x.attr("mode"), x.child("trim-rect")) {
                    (Some("trim") | None, Some(r)) => {
                        let [across, down] = units.crop;
                        for (k, by) in [("left", across), ("right", across), ("top", down), ("bottom", down)] {
                            let q = read(r, k, "0", &|v| lead(v).map(|v| Value::Num(look::tidy(v / by).clamp(0.0, 100.0))));
                            put(&mut out.video, &registry::TRANSFORM, &format!("crop_{k}"), q);
                        }
                    }
                    (Some("pan"), _) => lost.about("Ken Burns moves", name),
                    (Some("trim"), None) => {}
                    _ => lost.about("Crops that fill the frame", name),
                },
                "adjust-conform" => {}
                "adjust-blend" => {
                    let q = read(x, "amount", "1", &|v| lead(v).map(|v| Value::Num((v * 100.0).clamp(0.0, 100.0))));
                    put(&mut out.video, &registry::TRANSFORM, "opacity", q);
                    if let Some(m) = x.attr("mode").and_then(lead).map(|m| m as u32) {
                        let found = if m == 28 { Some(Blend::SilhouetteLuma) } else { BLENDS.iter().find(|b| b.0 == m).map(|b| b.1) };
                        match found {
                            Some(b) => out.blend = Some(b),
                            None => lost.about(format!("Blend mode {m} of Final Cut"), name),
                        }
                    }
                }
                "adjust-volume" => {
                    put(&mut out.audio, &registry::STRIP, "volume", read(x, "amount", "0dB", &|v| level(v).map(Value::Num)));
                    for q in x.all("param").filter(|q| q.attr("name") == Some("amount")) {
                        for (tag, key) in [("fadeIn", "fade_in"), ("fadeOut", "fade_out")] {
                            if let Some(d) = q.child(tag).and_then(|f| time(f, "duration")).filter(|d| d.is_positive()) {
                                out.audio.insert(key.into(), Param::from(d.frames(rate) as f64));
                            }
                        }
                    }
                }
                "adjust-panner" => {
                    if x.attr("mode").and_then(lead).is_none_or(|m| m == 1.0 || m == 0.0) {
                        put(&mut out.audio, &registry::STRIP, "pan", read(x, "amount", "0", &|v| lead(v).map(|v| Value::Num((v / 100.0).clamp(-1.0, 1.0)))));
                    } else {
                        lost.about("Surround panning", name);
                    }
                }
                "filter-video" | "filter-audio" => {
                    let id = x.attr("ref").and_then(|r| self.resources.get(r)).and_then(|r| r.attr("name"));
                    let title = x.attr("name").or(id).unwrap_or("unknown").chars().take(60).collect::<String>();
                    lost.about(
                        format!("{} '{title}'{}", if x.name == "filter-audio" { "Sound effect" } else { "Effect" }, if off { " (off)" } else { "" }),
                        name,
                    );
                }
                "filter-video-mask" => {
                    let title = x.child("filter-video").and_then(|f| f.attr("name")).unwrap_or("unknown").chars().take(60).collect::<String>();
                    lost.about(format!("Effect '{title}' and its mask"), name);
                }
                n if n.starts_with("adjust-") => lost.about(format!("Adjustment '{}'", n[7..].chars().take(40).collect::<String>()), name),
                "object-tracker" => lost.about("Tracked motion", name),
                _ => {}
            }
        }
        out
    }
}

/// An element that shows or plays something, with all that is known about its place.
struct Leaf<'a, 'b> {
    e: &'a El,
    name: &'a str,
    lane: i32,
    on: bool,
    group: Option<Id>,
    look: &'b Look,
    a: i64,
    b: i64,
    /// Where its sound starts and ends.
    sound: (i64, i64),
    map: &'b Map,
    base: Rat,
}
