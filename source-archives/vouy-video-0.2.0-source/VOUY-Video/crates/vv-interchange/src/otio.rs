//! OpenTimelineIO JSON. Our own data travels in `metadata.vouy`, so a file that comes back loses nothing.

use crate::builder::{Builder, MAX_FRAMES, MAX_NESTING, Source, link_pairs, media_drop, media_start, trim_head};
use crate::notes::{self, Can, Notes, Tally, count, name_of};
use crate::path;
use crate::rat::Rat;
use crate::{InterchangeError, Report, Result};
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use vv_core::*;

const FORMAT: &str = "OpenTimelineIO";
const KEY: &str = "vouy";
/// Nested sequences are written out in full each time they are used, so a few levels can multiply.
const MAX_OBJECTS: usize = 2_000_000;
const MAX_ID: u64 = 1 << 53;

fn rational(value: f64, rate: Rate) -> Json {
    json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": rate.fps(), "value": value })
}

fn range(start: f64, duration: f64, rate: Rate) -> Json {
    json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": rational(start, rate), "duration": rational(duration, rate) })
}

fn own<T: serde::Serialize>(v: &T) -> Json {
    json!({ KEY: serde_json::to_value(v).unwrap_or(Json::Null) })
}

/// The first source second shown and the speed factor, as other programs see them.
fn timing(c: &Clip, rate: Rate) -> (f64, f64) {
    if c.speed.freeze {
        return (c.src_in, 0.0);
    }
    let span = c.source_span(rate);
    let steady = c.speed.ramp.as_ref().is_none_or(|r| r.keys.is_empty());
    let speed = if steady { c.speed.rate } else { span * rate.fps() / c.duration.max(1) as f64 };
    if c.speed.reverse { (c.src_in + span - speed / rate.fps(), -speed) } else { (c.src_in, speed) }
}

struct Writer<'a> {
    p: &'a Project,
    objects: usize,
    media: BTreeSet<Id>,
    multicams: BTreeSet<Id>,
    sequences: BTreeSet<Id>,
    tally: Tally,
}

impl Writer<'_> {
    fn reference(&mut self, id: Id, rate: Rate) -> Json {
        self.media.insert(id);
        let Some(m) = self.p.media(id) else { return missing("") };
        let r = if m.info.rate.den > 0 { m.info.rate } else { rate };
        let start = media_start(m).f64() * r.fps();
        let available = (m.kind != MediaKind::Image && m.info.duration > 0.0).then(|| range(start, m.info.duration * r.fps(), r));
        json!({
            "OTIO_SCHEMA": "ExternalReference.1",
            "name": m.name,
            "target_url": path::to_url(&m.path, "file://"),
            "available_range": available,
            "available_image_bounds": null,
            "metadata": { KEY: { "media": id } },
        })
    }

    fn sequence(&mut self, s: &Sequence, depth: usize) -> Result<Json> {
        self.sequences.insert(s.id);
        let rate = s.settings.rate;
        let mut bare = s.clone();
        bare.tracks.clear();
        let mut children = vec![];
        for t in &s.tracks {
            children.push(self.track(t, rate, depth)?);
        }
        let markers: Vec<Json> = s
            .markers
            .iter()
            .map(|m| {
                json!({
                    "OTIO_SCHEMA": "Marker.2",
                    "name": m.name,
                    "marked_range": range(m.frame as f64, m.duration as f64, rate),
                    "color": notes::color_name(m.color),
                    "comment": m.note,
                    "metadata": own(m),
                })
            })
            .collect();
        Ok(json!({
            "OTIO_SCHEMA": "Stack.1",
            "name": s.name,
            "source_range": null,
            "enabled": true,
            "effects": [],
            "markers": markers,
            "children": children,
            "metadata": { KEY: { "sequence": bare } },
        }))
    }

    fn track(&mut self, t: &Track, rate: Rate, depth: usize) -> Result<Json> {
        let mut bare = t.clone();
        bare.clips.clear();
        bare.transitions.clear();
        let mut children = vec![];
        let mut end = 0;
        let mut transitions: Vec<(i64, i64, &Transition)> = t
            .transitions
            .iter()
            .filter_map(|x| {
                let (a, _) = t.transition_span(x)?;
                let cut = match (x.left, x.right) {
                    (_, Some(r)) => t.clips.iter().find(|c| c.id == r)?.start,
                    (Some(l), None) => t.clips.iter().find(|c| c.id == l)?.end(),
                    _ => return None,
                };
                Some((cut, cut - a, x))
            })
            .collect();
        transitions.sort_by_key(|x| x.0);
        let mut next = transitions.into_iter().peekable();
        let mut fall = |at: i64, children: &mut Vec<Json>, tally: &mut Tally| {
            while let Some((_, before, x)) = next.next_if(|x| x.0 <= at) {
                tally.add("transition");
                children.push(json!({
                    "OTIO_SCHEMA": "Transition.1",
                    "name": notes::transition_name(&x.kind),
                    "transition_type": if x.kind == "cross_dissolve" { "SMPTE_Dissolve" } else { "Custom_Transition" },
                    "in_offset": rational(before as f64, rate),
                    "out_offset": rational((x.duration - before) as f64, rate),
                    "metadata": own(x),
                }));
            }
        };
        for c in &t.clips {
            self.objects += 1;
            if self.objects > MAX_OBJECTS {
                return Err(InterchangeError::Unsupported(
                    "Nested sequences repeat too often for an OTIO file. Export the inner sequences on their own.".into(),
                ));
            }
            // A fade out belongs to the end of the clip before, ahead of any gap.
            fall(end, &mut children, &mut self.tally);
            if c.start > end {
                children.push(gap(c.start - end, rate));
            }
            fall(c.start, &mut children, &mut self.tally);
            children.push(self.item(t, c, rate, depth)?);
            end = c.end();
        }
        fall(end, &mut children, &mut self.tally);
        self.tally.add("track");
        let mut data = own(&bare);
        // The file holds transitions in time order, the project in the order they were made.
        data[KEY]["transition_order"] = t.transitions.iter().map(|x| x.id).collect();
        Ok(json!({
            "OTIO_SCHEMA": "Track.1",
            "name": t.name,
            "kind": match t.kind { TrackKind::Video => "Video", TrackKind::Audio => "Audio", TrackKind::Caption => "Subtitle" },
            "source_range": null,
            "enabled": !(t.hidden || t.muted),
            "effects": [],
            "markers": [],
            "children": children,
            "metadata": data,
        }))
    }

    fn item(&mut self, t: &Track, c: &Clip, rate: Rate, depth: usize) -> Result<Json> {
        let (src, speed) = timing(c, rate);
        let mut start = src * rate.fps();
        let mut reference = missing("");
        let mut schema = "Clip.1";
        let mut stack = None;
        match &c.content {
            Content::Media { media } => {
                reference = self.reference(*media, rate);
                start += self.p.media(*media).map_or(0.0, |m| media_start(m).f64() * rate.fps());
                self.tally.add("clip");
            }
            Content::Multicam { multicam, angle } => {
                self.multicams.insert(*multicam);
                if let Some(m) = self.p.multicam(*multicam) {
                    m.angles.iter().for_each(|a| {
                        self.media.insert(a.media);
                    });
                    if let Some(a) = m.angles.get(*angle) {
                        reference = self.reference(a.media, rate);
                        start += (a.offset + self.p.media(a.media).map_or(0.0, |m| media_start(m).f64())) * rate.fps();
                    }
                }
                self.tally.add("clip");
            }
            Content::Sequence { sequence } => {
                if let Some(s) = self.p.sequence(*sequence).filter(|_| depth < MAX_NESTING) {
                    stack = Some(self.sequence(&s.clone(), depth + 1)?);
                }
                self.tally.add("nested");
            }
            Content::Generator { kind } => reference = generator(kind, c),
            Content::Caption { .. } => reference = generator("caption", c),
            // Nothing to see here for other programs, so they get a gap.
            Content::Adjustment | Content::Camera | Content::Null => schema = "Gap.1",
        }
        // Whole frames stay whole after the trip through seconds.
        if (start - start.round()).abs() < 1e-6 {
            start = start.round();
        }
        let mut effects = vec![];
        if c.speed.freeze {
            effects.push(json!({ "OTIO_SCHEMA": "FreezeFrame.1", "name": "", "effect_name": "FreezeFrame", "time_scalar": 0.0, "metadata": {} }));
            self.tally.add("speed");
        } else if !c.speed.is_normal() {
            effects.push(json!({ "OTIO_SCHEMA": "LinearTimeWarp.1", "name": "", "effect_name": "LinearTimeWarp", "time_scalar": speed, "metadata": {} }));
            self.tally.add("speed");
        }
        for e in c.effects.iter().chain(&c.audio.effects) {
            effects.push(json!({ "OTIO_SCHEMA": "Effect.1", "name": notes::effect_name(&e.kind), "effect_name": e.kind, "metadata": { KEY: { "id": e.id } } }));
        }
        let mut out = json!({
            "OTIO_SCHEMA": schema,
            "name": name_of(self.p, c),
            "source_range": range(if schema == "Gap.1" { 0.0 } else { start }, c.duration as f64, rate),
            "enabled": c.enabled,
            "effects": effects,
            "markers": [],
            "metadata": { KEY: { "clip": c, "kind": t.kind } },
        });
        if let Some(mut s) = stack {
            let o = out.as_object_mut().unwrap();
            o["OTIO_SCHEMA"] = "Stack.1".into();
            for k in ["children", "markers"] {
                o.insert(k.into(), s[k].take());
            }
            o["metadata"][KEY]["sequence"] = s["metadata"][KEY]["sequence"].take();
        } else if schema != "Gap.1" {
            out["media_reference"] = reference;
        }
        Ok(out)
    }
}

fn missing(name: &str) -> Json {
    json!({ "OTIO_SCHEMA": "MissingReference.1", "name": name, "available_range": null, "available_image_bounds": null, "metadata": {} })
}

fn gap(duration: i64, rate: Rate) -> Json {
    json!({ "OTIO_SCHEMA": "Gap.1", "name": "", "source_range": range(0.0, duration as f64, rate), "enabled": true, "effects": [], "markers": [], "metadata": {} })
}

fn generator(kind: &str, c: &Clip) -> Json {
    let parameters: Map<String, Json> = c.params.iter().map(|(k, v)| (k.clone(), serde_json::to_value(&v.value).unwrap_or(Json::Null))).collect();
    json!({ "OTIO_SCHEMA": "GeneratorReference.1", "name": notes::generator_name(kind), "generator_kind": kind, "parameters": parameters, "available_range": null, "available_image_bounds": null, "metadata": {} })
}

pub fn write(p: &Project, s: &Sequence) -> Result<(String, Report)> {
    let mut w = Writer { p, objects: 0, media: BTreeSet::new(), multicams: BTreeSet::new(), sequences: BTreeSet::new(), tally: Tally::default() };
    let mut stack = w.sequence(s, 0)?;
    let media: Vec<&Arc<MediaItem>> = p.media.iter().filter(|m| w.media.contains(&m.id)).collect();
    let mut bins: BTreeSet<Id> = media.iter().filter_map(|m| m.bin).collect();
    for _ in 0..p.bins.len() {
        let more: Vec<Id> = p.bins.iter().filter(|b| bins.contains(&b.id)).filter_map(|b| b.parent).filter(|b| !bins.contains(b)).collect();
        if more.is_empty() {
            break;
        }
        bins.extend(more);
    }
    let sequence = stack["metadata"][KEY]["sequence"].take();
    let project = json!({
        "version": p.version,
        "name": p.name,
        "next_id": p.next_id,
        "notes": p.notes,
        "media": media,
        "bins": p.bins.iter().filter(|b| bins.contains(&b.id)).collect::<Vec<_>>(),
        "multicams": p.multicams.iter().filter(|m| w.multicams.contains(&m.id)).collect::<Vec<_>>(),
        "sequence_order": p.sequences.iter().filter(|q| w.sequences.contains(&q.id)).map(|q| q.id).collect::<Vec<_>>(),
    });
    stack["metadata"] = json!({ KEY: { "sequence": sequence } });
    stack["name"] = "tracks".into();
    let doc = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": s.name,
        "global_start_time": null,
        "tracks": stack,
        "metadata": { KEY: { "project": project } },
    });
    let text = serde_json::to_string_pretty(&doc).map_err(|e| InterchangeError::Unsupported(format!("The timeline could not be written: {e}.")))?;
    Ok((text, report(p, s, &w)))
}

fn report(p: &Project, s: &Sequence, w: &Writer) -> Report {
    let mut n = Notes::default();
    n.kept.say("Everything in this sequence comes back when the file is opened in VOUY");
    w.tally.keep(
        &mut n.kept,
        &[
            ("track", "track", ""),
            ("clip", "media clip", " with exact places and source times"),
            ("nested", "nested sequence", " as nested stacks"),
            ("transition", "transition", ""),
        ],
    );
    if !s.markers.is_empty() {
        n.kept.say(count(s.markers.len(), "marker"));
    }
    if w.tally.get("speed") > 0 {
        n.kept.say("Constant speed, reverse and freeze frames");
    }
    let mut lost = notes::Group::default();
    let can = Can { ramps: true, labels: false, ..notes::NOTHING };
    for t in &s.tracks {
        for c in &t.clips {
            notes::clip_losses(&mut lost, p, t.kind, c, &can);
            let who = name_of(p, c);
            if c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty()) {
                n.changed.about("Other programs see the average speed of a speed ramp", &who);
            }
            match &c.content {
                Content::Generator { kind } => {
                    lost.about(format!("Generated clip '{}', unless the program knows it by name", notes::generator_name(kind)), &who)
                }
                Content::Adjustment | Content::Camera | Content::Null => {
                    lost.about("Adjustment layers, cameras and empty parents, which are gaps in the file", &who)
                }
                Content::Multicam { .. } => n.changed.about("Other programs see a multicam clip as the camera that is shown", &who),
                _ => {}
            }
        }
        for x in t.transitions.iter().filter(|x| !matches!(x.kind.as_str(), "cross_dissolve" | "crossfade")) {
            n.changed.say(format!("Other programs may show transition '{}' as a dissolve or a cut", notes::transition_name(&x.kind)));
        }
        if t.kind == TrackKind::Caption {
            lost.about("Caption tracks, unless the program reads subtitle tracks", &t.name);
        }
        if t.channel.params.values().any(|q| q.animated() || q.value.num() != 0.0) {
            lost.about("Track volume and pan", &t.name);
        }
    }
    let mut inner = Notes::default();
    notes::sequence_losses(&mut inner, s, false);
    if !lost.is_empty() || !inner.lost.is_empty() {
        n.lost.say("The rest of this list is lost only in other programs. VOUY reads it back");
        n.lost.extend(lost);
        n.lost.extend(inner.lost);
    }
    let unused = (p.media.len() - w.media.len(), p.sequences.len() - w.sequences.len());
    if unused.0 > 0 {
        n.lost.say(format!("{} that this sequence does not use", count(unused.0, "media item")));
    }
    if unused.1 > 0 {
        n.lost.say(format!("{} that this sequence does not use", count(unused.1, "other sequence")));
    }
    n.report()
}

fn schema(v: &Json) -> &str {
    let s = v["OTIO_SCHEMA"].as_str().unwrap_or("");
    s.split_once('.').map_or(s, |(a, _)| a)
}

fn text<'a>(v: &'a Json, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v[key].as_array().map_or(&[], |a| a.as_slice())
}

/// A time in seconds with the rate it was written at.
fn time(v: &Json) -> Option<(Rat, Rate)> {
    let (value, rate) = (v["value"].as_f64()?, v["rate"].as_f64()?);
    if !(rate > 0.0 && rate <= 1e6 && value.abs() < 1e13) {
        return None;
    }
    let r = Rate::from_fps(rate);
    let value = if value.fract() == 0.0 { Rat::int(value as i64) } else { Rat::approx(value, 1 << 24) };
    Some((value / Rat::rate(r), r))
}

fn time_range(v: &Json) -> Option<(Rat, Rat, Rate)> {
    let (d, rate) = time(&v["duration"])?;
    let start = time(&v["start_time"]).map_or(Rat::ZERO, |s| s.0);
    Some((start, d.max(Rat::ZERO), rate))
}

fn reference(v: &Json) -> &Json {
    if let Some(all) = v["media_references"].as_object() {
        let key = v["active_media_reference_key"].as_str().unwrap_or("DEFAULT_MEDIA");
        return all.get(key).or_else(|| all.values().next()).unwrap_or(&Json::Null);
    }
    &v["media_reference"]
}

/// Length of an item on its track, in seconds.
fn length(v: &Json, depth: usize) -> Rat {
    if let Some((_, d, _)) = time_range(&v["source_range"]) {
        return d;
    }
    match schema(v) {
        "Clip" => time_range(&reference(v)["available_range"]).map_or(Rat::ZERO, |r| r.1),
        "Track" if depth < MAX_NESTING => list(v, "children").iter().filter(|c| schema(c) != "Transition").fold(Rat::ZERO, |a, c| a + length(c, depth + 1)),
        "Stack" if depth < MAX_NESTING => list(v, "children").iter().fold(Rat::ZERO, |a, c| a.max(length(c, depth + 1))),
        _ => Rat::ZERO,
    }
}

/// The rate most items use. Sound often comes at its sample rate, which is not a frame rate.
fn find_rate(v: &Json) -> Option<Rate> {
    fn walk(v: &Json, found: &mut BTreeMap<(u32, u32), usize>, depth: usize) {
        if let Some((_, _, r)) = time_range(&v["source_range"]).filter(|_| matches!(schema(v), "Clip" | "Gap" | "Stack")) {
            if (10.0..=240.0).contains(&r.fps()) {
                *found.entry((r.num, r.den)).or_default() += if schema(v) == "Clip" { 3 } else { 1 };
            }
        } else if let Some((_, _, r)) = time_range(&reference(v)["available_range"]).filter(|r| (10.0..=240.0).contains(&r.2.fps())) {
            *found.entry((r.num, r.den)).or_default() += 1;
        }
        if depth < MAX_NESTING {
            list(v, "children").iter().for_each(|c| walk(c, found, depth + 1));
        }
    }
    let mut found = BTreeMap::new();
    walk(v, &mut found, 0);
    found.into_iter().max_by_key(|f| f.1).map(|((n, d), _)| Rate::new(n, d))
}

fn max_id(v: &Json) -> u64 {
    match v {
        Json::Object(m) => m
            .iter()
            .map(|(k, v)| if matches!(k.as_str(), "id" | "link" | "group") { v.as_u64().filter(|i| *i < MAX_ID).unwrap_or(0) } else { max_id(v) })
            .max()
            .unwrap_or(0),
        Json::Array(a) => a.iter().map(max_id).max().unwrap_or(0),
        _ => 0,
    }
}

/// Times far outside any timeline only come from a damaged file.
fn in_reach(c: &Clip) -> bool {
    let effects = c.effects.iter().chain(&c.audio.effects).map(|e| &e.params);
    let maps = [&c.transform, &c.params, &c.audio.params].into_iter().chain(effects).chain(c.masks.iter().map(|m| &m.params));
    let mut keys = maps.flat_map(|m| m.values()).chain(&c.speed.ramp).flat_map(|q| &q.keys);
    let near = |t: i64| t.unsigned_abs() <= MAX_FRAMES as u64;
    near(c.start) && near(c.duration) && keys.all(|k| near(k.t))
}

fn restore<T: serde::de::DeserializeOwned>(v: &Json) -> Option<T> {
    if v.is_null() { None } else { serde_json::from_value(v.clone()).ok() }
}

struct Reader {
    b: Builder,
    claimed: HashSet<Id>,
    /// Which copy of a clip this is, by its id.
    copies: HashMap<Id, usize>,
    links: HashMap<(Id, usize), Id>,
    foreign_links: HashMap<String, Id>,
    /// Nested sequences already read, with what they were read from.
    nested: Vec<(Json, Id)>,
    mine: bool,
    multi: bool,
}

pub fn read(input: &str, file: &Path) -> Result<(Project, Report)> {
    let bad = |reason: String| InterchangeError::Parse { format: FORMAT, reason };
    let doc: Json = serde_json::from_str(input).map_err(|e| bad(e.to_string()))?;
    if doc["OTIO_SCHEMA"].as_str().is_none() {
        return Err(bad("it is JSON, but it has no OTIO_SCHEMA".into()));
    }
    let mut roots: Vec<&Json> = vec![];
    collect(&doc, &mut roots, 0);
    if roots.is_empty() {
        return Err(bad(format!(
            "it holds {} and no timeline",
            if schema(&doc).is_empty() { "nothing" } else { schema(&doc) }.chars().take(40).collect::<String>()
        )));
    }
    let mut r = Reader {
        b: Builder::new(file),
        claimed: HashSet::new(),
        copies: HashMap::new(),
        links: HashMap::new(),
        foreign_links: HashMap::new(),
        nested: vec![],
        mine: false,
        multi: roots.len() > 1,
    };
    r.b.p.next_id = max_id(&doc) + 1;
    let mut order: Vec<Id> = vec![];
    let mut active = 0;
    for t in &roots {
        let project = &t["metadata"][KEY]["project"];
        if project.is_object() {
            r.project(project);
            order.extend(list(project, "sequence_order").iter().filter_map(Json::as_u64));
        }
        let name = text(t, "name");
        let id = match schema(t) {
            "Timeline" => r.composition(&t["tracks"], if name.is_empty() { None } else { Some(name) }, time(&t["global_start_time"]), 0),
            _ => r.composition(t, None, None, 0),
        };
        if active == 0 {
            active = id;
        }
    }
    let mut b = r.b;
    b.p.sequences.sort_by_key(|s| order.iter().position(|o| *o == s.id).unwrap_or(usize::MAX));
    b.tidy_links = !r.mine;
    if r.mine {
        b.notes.kept.say("This file was written by VOUY, so all settings are back");
    }
    b.tally.keep(&mut b.notes.kept, &[("clip", "clip", ""), ("nested", "nested sequence", ""), ("transition", "transition", ""), ("marker", "marker", "")]);
    b.finish(FORMAT, active)
}

fn collect<'a>(v: &'a Json, roots: &mut Vec<&'a Json>, depth: usize) {
    match schema(v) {
        "Timeline" if v["tracks"].is_object() => roots.push(v),
        "Stack" | "Track" => roots.push(v),
        "SerializableCollection" | "SerializeableCollection" if depth < MAX_NESTING => list(v, "children").iter().for_each(|c| collect(c, roots, depth + 1)),
        _ => {}
    }
}

impl Reader {
    /// The id itself when nothing else uses it, or a new one.
    fn claim(&mut self, id: Id) -> Id {
        if id > 0 && id < MAX_ID && self.claimed.insert(id) {
            return id;
        }
        let id = self.b.id();
        self.claimed.insert(id);
        id
    }

    fn fresh(&mut self) -> Id {
        self.claim(0)
    }

    fn project(&mut self, v: &Json) {
        self.mine = true;
        if let Some(n) = v["next_id"].as_u64().filter(|n| *n < MAX_ID) {
            self.b.p.next_id = self.b.p.next_id.max(n);
        }
        if !self.multi {
            if let Some(n) = v["name"].as_str() {
                self.b.p.name = n.into();
            }
            self.b.p.notes = text(v, "notes").into();
        }
        for m in list(v, "bins").iter().filter_map(restore::<Bin>) {
            if !self.b.p.bins.iter().any(|b| b.id == m.id) && self.claimed.insert(m.id) {
                self.b.p.bins.push(m);
            }
        }
        for m in list(v, "media").iter().filter_map(restore::<MediaItem>) {
            if m.id > 0 && m.id < MAX_ID && self.claimed.insert(m.id) {
                self.b.adopt(m);
            }
        }
        for m in list(v, "multicams").iter().filter_map(restore::<Multicam>) {
            if m.id > 0 && m.id < MAX_ID && m.angles.iter().all(|a| self.b.p.media(a.media).is_some()) && self.claimed.insert(m.id) {
                self.b.p.multicams.push(Arc::new(m));
            }
        }
    }

    fn composition(&mut self, v: &Json, name: Option<&str>, start: Option<(Rat, Rate)>, depth: usize) -> Id {
        let bare = restore::<Sequence>(&v["metadata"][KEY]["sequence"]);
        let rate = bare.as_ref().map(|s| s.settings.rate).filter(|r| r.den > 0 && (1.0..=240.0).contains(&r.fps()));
        let rate = rate.or_else(|| find_rate(v)).or(start.map(|s| s.1).filter(|r| (10.0..=240.0).contains(&r.fps())));
        if rate.is_none() {
            self.b.notes.changed.say("The file names no frame rate, so VOUY used 30");
        }
        let rate = rate.unwrap_or_default();
        if let Some(at) = start.filter(|s| s.0.is_positive()) {
            self.b.notes.changed.say(format!("The timeline starts at {}. In VOUY it starts at zero", rate.timecode(at.0.frames(rate))));
        }
        let id = self.claim(bare.as_ref().map_or(0, |s| s.id));
        let mut markers = vec![];
        self.markers(v, Rat::ZERO, None, rate, &mut markers);
        let mut tracks: Vec<Track> = vec![];
        // A bare track, or items straight in a stack, still make tracks.
        let one = [v.clone()];
        let children = if schema(v) == "Track" { &one[..] } else { list(v, "children") };
        let mut seen = [0; 3];
        for c in children {
            let is_track = schema(c) == "Track";
            let kind = match text(c, "kind").to_ascii_lowercase().as_str() {
                "audio" => TrackKind::Audio,
                "subtitle" | "caption" | "captions" | "subtitles" | "text" => TrackKind::Caption,
                _ => TrackKind::Video,
            };
            let kept = restore::<Track>(&with_clips(&c["metadata"][KEY]));
            let kind = kept.as_ref().map_or(kind, |t| t.kind);
            let tid = self.claim(kept.as_ref().map_or(0, |t| t.id));
            seen[kind as usize] += 1;
            let mut t = kept.unwrap_or_else(|| Track::new(tid, kind, format!("{}{}", ["V", "A", "C"][kind as usize], seen[kind as usize])));
            t.id = tid;
            if is_track && !text(c, "name").is_empty() {
                t.name = text(c, "name").into();
            }
            if c["enabled"] == json!(true) {
                (t.hidden, t.muted) = (false, false);
            } else if c["enabled"] == json!(false) && !t.hidden && !t.muted {
                if kind == TrackKind::Audio { t.muted = true } else { t.hidden = true }
            }
            let items = if is_track { list(c, "children") } else { std::slice::from_ref(c) };
            self.track(&mut t, items, rate, &mut markers, depth);
            let order: Vec<u64> = list(&c["metadata"][KEY], "transition_order").iter().filter_map(Json::as_u64).collect();
            if order.len() == t.transitions.len() {
                t.transitions.sort_by_key(|x| order.iter().position(|o| *o == x.id));
            }
            if is_track {
                let at = time_range(&c["source_range"]).map_or(Rat::ZERO, |r| r.0);
                if !at.is_zero() {
                    self.b.notes.changed.about("Trims on whole tracks were not applied", &t.name);
                }
                self.markers(c, Rat::ZERO, None, rate, &mut markers);
                self.foreign_effects(c, "", &t.name.clone());
            }
            tracks.push(t);
        }
        self.foreign_effects(v, "", "the whole timeline");
        if !self.mine {
            link_pairs(&mut self.b, &mut tracks);
        }
        self.mend(&mut tracks);
        let mut settings = bare.as_ref().map(|s| s.settings.clone()).unwrap_or_default();
        settings.rate = rate;
        if bare.is_none() {
            match self.frame_size(&tracks) {
                Some((w, h)) => (settings.width, settings.height) = (w, h),
                None => self.b.notes.changed.say("The file does not hold the frame size, so the sequence is 1920 by 1080"),
            }
        }
        if bare.is_none() {
            markers.sort_by_key(|m| m.frame);
        }
        let title = name.or(Some(text(v, "name")).filter(|n| !n.is_empty() && *n != "tracks")).map(str::to_string);
        let title = title.or(bare.as_ref().map(|s| s.name.clone())).unwrap_or_else(|| "Imported".into());
        self.b.sequence(id, &title, settings, tracks, markers);
        if let Some(mut kept) = bare {
            for e in &mut kept.master.effects {
                e.id = self.claim(e.id);
            }
            if let Some(s) = self.b.p.sequences.last_mut() {
                let s = Arc::make_mut(s);
                (s.mark_in, s.mark_out, s.master) = (kept.mark_in, kept.mark_out, kept.master);
                if name.is_none_or(|n| n == kept.name) {
                    s.name = kept.name;
                }
            }
        }
        id
    }

    fn frame_size(&self, tracks: &[Track]) -> Option<(u32, u32)> {
        tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video)
            .flat_map(|t| &t.clips)
            .filter_map(|c| if let Content::Media { media } = c.content { self.b.p.media(media) } else { None })
            .map(|m| (m.info.width, m.info.height))
            .find(|(w, h)| *w >= 16 && *h >= 16)
    }

    /// Drops references between clips that no longer lead anywhere.
    fn mend(&mut self, tracks: &mut [Track]) {
        let ids: HashSet<Id> = tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
        for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
            if c.parent.is_some_and(|p| !ids.contains(&p) || p == c.id) {
                Arc::make_mut(c).parent = None;
            }
            if c.masks.iter().any(|m| matches!(m.shape, MaskShape::Matte { clip, .. } if !ids.contains(&clip))) {
                Arc::make_mut(c).masks.retain(|m| !matches!(m.shape, MaskShape::Matte { clip, .. } if !ids.contains(&clip)));
            }
        }
    }

    /// `shift` moves marks from the item's own time to the sequence. `window` hides marks outside the used range.
    fn markers(&mut self, v: &Json, shift: Rat, window: Option<(Rat, Rat)>, rate: Rate, out: &mut Vec<Marker>) {
        for m in list(v, "markers") {
            let Some((at, long, _)) = time_range(&m["marked_range"]) else { continue };
            if window.is_some_and(|(a, b)| at < a || at >= b) {
                self.b.notes.lost.about("Markers outside the used part of a clip", text(v, "name"));
                continue;
            }
            let kept = restore::<Marker>(&m["metadata"][KEY]);
            let id = self.claim(kept.as_ref().map_or(0, |k| k.id));
            let one = long.frames(rate) <= 1 && kept.as_ref().is_none_or(|k| k.duration != 1);
            let mut k = Marker {
                id,
                frame: (at + shift).frames(rate).clamp(0, MAX_FRAMES),
                duration: if one { 0 } else { long.frames(rate).clamp(0, MAX_FRAMES) },
                name: text(m, "name").into(),
                note: text(m, "comment").into(),
                color: notes::color_number(text(m, "color")),
            };
            if let Some(o) = kept {
                (k.name, k.note, k.color) = (o.name, o.note, o.color);
            }
            self.b.tally.add("marker");
            out.push(k);
        }
    }

    fn foreign_effects(&mut self, v: &Json, skip: &str, who: &str) {
        for e in list(v, "effects") {
            let s = schema(e);
            if !e["metadata"][KEY].is_null() || matches!(s, "LinearTimeWarp" | "FreezeFrame") && !skip.is_empty() {
                continue;
            }
            let name = [text(e, "name"), text(e, "effect_name"), s].into_iter().find(|n| !n.is_empty()).unwrap_or("unknown");
            self.b.notes.lost.about(format!("Effect '{}'", name.chars().take(60).collect::<String>()), who);
        }
    }

    fn track(&mut self, t: &mut Track, items: &[Json], rate: Rate, markers: &mut Vec<Marker>, depth: usize) {
        let mut at = Rat::ZERO;
        // Clips by position in the list, for transitions.
        let mut placed: Vec<(usize, Id, i64, i64)> = vec![];
        for (i, v) in items.iter().enumerate() {
            if schema(v) == "Transition" {
                continue;
            }
            let end = at + length(v, 0);
            let (start, stop) = (at.frames(rate), end.frames(rate));
            let shift = at - time_range(&v["source_range"]).map_or(Rat::ZERO, |r| r.0);
            if !matches!(schema(v), "Stack" | "Track") {
                let used = time_range(&v["source_range"]).map(|r| (r.0, r.0 + r.1));
                self.markers(v, shift, used, rate, markers);
            }
            at = end;
            if stop <= start {
                if schema(v) == "Clip" {
                    self.b.notes.lost.about("Clips with no length", text(v, "name"));
                }
                continue;
            }
            if let Some(c) = self.item(t.kind, v, start, stop - start, rate, depth) {
                placed.push((i, c.id, c.start, c.end()));
                self.b.tally.add("clip");
                t.clips.push(Arc::new(c));
            }
        }
        for (i, v) in items.iter().enumerate().filter(|(_, v)| schema(v) == "Transition") {
            let near = |step: isize| -> Option<Id> {
                let mut k = i as isize + step;
                while k >= 0 && (k as usize) < items.len() && schema(&items[k as usize]) == "Transition" {
                    k += step;
                }
                placed.iter().find(|p| p.0 as isize == k).map(|p| p.1)
            };
            let (left, right) = (near(-1), near(1));
            let offset = |k: &str| time(&v[k]).map_or(0, |t| t.0.frames(rate));
            let (before, after) = (offset("in_offset").max(0), offset("out_offset").max(0));
            let kept = restore::<Transition>(&v["metadata"][KEY]);
            let name = [text(v, "name"), text(v, "transition_type")].into_iter().find(|n| !n.is_empty()).unwrap_or("Dissolve").to_string();
            if left.is_none() && right.is_none() {
                self.b.notes.lost.about(format!("Transition '{name}'"), "");
                continue;
            }
            let id = self.claim(kept.as_ref().map_or(0, |k| k.id));
            let duration = before + after;
            let align = if before == 0 {
                Align::Start
            } else if after == 0 {
                Align::End
            } else {
                Align::Center
            };
            let (kind, params) = notes::transition_kind(&name).unwrap_or_else(|| {
                if kept.is_none() {
                    self.b.notes.changed.about(format!("Transition '{name}' becomes a dissolve"), "");
                }
                (if t.kind == TrackKind::Audio { "crossfade" } else { "cross_dissolve" }, ParamMap::new())
            });
            let kind = if t.kind == TrackKind::Audio && kind == "cross_dissolve" { "crossfade" } else { kind };
            let mut x = Transition { id, kind: kind.into(), left, right, duration, align, ease: Ease::Linear, params };
            if let Some(k) = kept {
                let whole = k.duration == duration;
                (x.kind, x.ease, x.params) = (k.kind, k.ease, k.params);
                if whole {
                    x.align = k.align;
                }
            }
            if duration > 0 {
                self.b.tally.add("transition");
                t.transitions.push(x);
            }
        }
    }

    fn item(&mut self, kind: TrackKind, v: &Json, start: i64, duration: i64, rate: Rate, depth: usize) -> Option<Clip> {
        let name = text(v, "name");
        let kept = self.kept(v, kind, start, duration);
        let what = schema(v);
        let source = time_range(&v["source_range"]);
        let mut c = match what {
            "Gap" => return kept,
            "Stack" | "Track" => {
                if depth >= MAX_NESTING {
                    self.b.notes.lost.about("Nested sequences that are nested too deeply", name);
                    return None;
                }
                let key = json!([v["children"], v["metadata"][KEY]["sequence"]]);
                let id = match self.nested.iter().find(|n| n.0 == key) {
                    Some(n) => n.1,
                    None => {
                        let id = self.composition(v, None, None, depth + 1);
                        self.b.tally.add("nested");
                        self.nested.push((key, id));
                        id
                    }
                };
                let mut c = kept.unwrap_or_else(|| Clip::new(0, name, Content::Null, start, duration));
                c.content = Content::Sequence { sequence: id };
                c
            }
            "Clip" => match kept {
                Some(c) => c,
                None => self.foreign(kind, v, start, duration, rate)?,
            },
            other => {
                self.b.notes.lost.about(format!("Items of type '{}'", other.chars().take(40).collect::<String>()), name);
                return None;
            }
        };
        if c.id == 0 {
            c.id = self.fresh();
        }
        c.enabled = v["enabled"].as_bool().unwrap_or(true);
        if !name.is_empty() {
            c.name = name.into();
        }
        let base = match &c.content {
            Content::Media { media } => self.b.p.media(*media).map_or(0.0, |m| media_start(m).f64()),
            Content::Multicam { multicam, angle } => {
                let a = self.b.p.multicam(*multicam).and_then(|m| m.angles.get(*angle));
                a.map_or(0.0, |a| a.offset + self.b.p.media(a.media).map_or(0.0, |m| media_start(m).f64()))
            }
            Content::Sequence { .. } => 0.0,
            _ => {
                self.foreign_effects(v, "", name);
                return Some(c);
            }
        };
        let (mut speed, mut freeze) = (1.0, false);
        for e in list(v, "effects") {
            match schema(e) {
                "FreezeFrame" => freeze = true,
                "LinearTimeWarp" => speed *= e["time_scalar"].as_f64().filter(|s| s.is_finite()).unwrap_or(1.0),
                _ => {}
            }
        }
        freeze |= speed.abs() < 1e-6;
        let first = source.map_or(base, |s| s.0.f64()) - base;
        let (was, scalar) = timing(&c, rate);
        let same_speed = if freeze { c.speed.freeze } else { !c.speed.freeze && (scalar - speed).abs() < 1e-6 * speed.abs().max(1.0) };
        if !same_speed {
            c.speed = Speed { rate: if freeze { 1.0 } else { speed.abs().clamp(1e-4, 100.0) }, reverse: speed < 0.0 && !freeze, freeze, ..Speed::default() };
        }
        if !same_speed || (first - was).abs() > 1e-6 {
            let span = c.source_span(rate);
            c.src_in = if c.speed.reverse { first + c.speed.rate / rate.fps() - span } else { first };
            if c.src_in < 0.0 && c.speed.reverse {
                // Some programs give the low end of a reversed range.
                c.src_in = first.max(0.0);
            }
        }
        self.foreign_effects(v, "time", name);
        Some(c)
    }

    /// The clip as VOUY wrote it, moved to where the file now has it.
    fn kept(&mut self, v: &Json, kind: TrackKind, start: i64, duration: i64) -> Option<Clip> {
        let mut c = restore::<Clip>(&v["metadata"][KEY]["clip"])?;
        let ok = match &c.content {
            Content::Media { media } => self.b.p.media(*media).is_some(),
            Content::Multicam { multicam, angle } => self.b.p.multicam(*multicam).is_some_and(|m| *angle < m.angles.len()),
            Content::Generator { kind } => registry::generator(kind).is_some(),
            Content::Caption { .. } => kind == TrackKind::Caption,
            _ => true,
        };
        if !ok || !in_reach(&c) {
            return None;
        }
        if let Content::Media { media } = &c.content {
            // Another program may have relinked the clip.
            let url = text(reference(v), "target_url");
            let m = self.b.p.media(*media).unwrap();
            if !url.is_empty()
                && path::from_url(url) != path::from_url(&path::to_url(&m.path, "file://"))
                && url != self.b.written.get(media).map_or("", |s| s.as_str())
            {
                let (name, info) = (text(reference(v), "name").to_string(), m.info.clone());
                let (kind, start, drop) = (m.kind, media_start(m), media_drop(m));
                let id = self.b.media(Source { name, path: url.into(), kind: Some(kind), start: Some(start), drop: Some(drop), info, ..Source::default() });
                self.claimed.insert(id);
                c.content = Content::Media { media: id };
            }
        }
        let copy = self.copies.entry(c.id).or_default();
        *copy += 1;
        let n = *copy;
        c.id = self.claim(c.id);
        if n > 1
            && let Some(l) = c.link
        {
            let id = match self.links.get(&(l, n)) {
                Some(id) => *id,
                None => self.fresh(),
            };
            self.links.insert((l, n), id);
            c.link = Some(id);
        }
        // Ids inside a copied clip must change too, along with what points at them.
        let mut moved: HashMap<Id, Id> = HashMap::new();
        for m in &mut c.masks {
            let id = self.claim(m.id);
            moved.insert(m.id, id);
            m.id = id;
        }
        for e in c.effects.iter_mut().chain(&mut c.audio.effects) {
            e.id = self.claim(e.id);
            e.masks.iter_mut().for_each(|m| *m = moved.get(m).copied().unwrap_or(*m));
        }
        let head = start - c.start;
        if duration < c.duration && head > 0 && start + duration <= c.end() {
            let rate = Rate::default();
            // Only the keys matter here. Source times come from the file.
            let src = c.src_in;
            trim_head(&mut c, rate, head);
            c.src_in = src;
        }
        (c.start, c.duration) = (start, duration);
        Some(c)
    }

    fn foreign(&mut self, kind: TrackKind, v: &Json, start: i64, duration: i64, rate: Rate) -> Option<Clip> {
        let name = text(v, "name");
        let r = reference(v);
        let available = time_range(&r["available_range"]);
        let mut info = MediaInfo { duration: available.map_or(0.0, |a| a.1.f64()), ..MediaInfo::default() };
        if let Some(b) = r["available_image_bounds"]["max"].as_object().and_then(|b| Some((b.get("x")?.as_f64()?, b.get("y")?.as_f64()?))) {
            let low = &r["available_image_bounds"]["min"];
            let (w, h) = (b.0 - low["x"].as_f64().unwrap_or(0.0), b.1 - low["y"].as_f64().unwrap_or(0.0));
            // Some programs give the shape and some give pixels.
            if w >= 64.0 && h >= 64.0 && w < 20000.0 && h < 20000.0 {
                (info.width, info.height) = (w as u32, h as u32);
            }
        }
        let media_rate = available.map(|a| a.2).filter(|r| (5.0..=240.0).contains(&r.fps())).unwrap_or(rate);
        let mut source = Source {
            name: text(r, "name").into(),
            info,
            rate: Some(media_rate),
            start: available.map(|a| a.0),
            drop: None,
            audio: (kind == TrackKind::Audio).then_some(true),
            kind: None,
            ..Source::default()
        };
        match schema(r) {
            "ExternalReference" => {
                source.path = text(r, "target_url").into();
                // Without a range, high source times mean the file carries its own timecode.
                if available.is_none()
                    && let Some(s) = time_range(&v["source_range"]).filter(|s| s.0 >= Rat::int(3600))
                {
                    source.start = Some(s.0);
                    self.b.notes.changed.about(
                        "Source timecode does not start at zero and the file does not say where it starts, so the first frame used was taken as the start",
                        name,
                    );
                }
            }
            "ImageSequenceReference" => {
                let pad = r["frame_zero_padding"].as_u64().unwrap_or(0).min(12) as usize;
                source.path = format!(
                    "{}{}{:0pad$}{}",
                    text(r, "target_url_base"),
                    text(r, "name_prefix"),
                    r["start_frame"].as_i64().unwrap_or(0),
                    text(r, "name_suffix")
                );
                source.kind = Some(MediaKind::Video);
                self.b.notes.changed.about("Image sequences point at their first image", name);
            }
            "GeneratorReference" => {
                let wanted = text(r, "generator_kind");
                let known = registry::generator(&wanted.to_ascii_lowercase()).map(|d| d.kind).or(match wanted.to_ascii_lowercase().as_str() {
                    "black" | "solidcolor" | "color" | "slug" => Some("solid"),
                    "text" => Some("title"),
                    _ => None,
                });
                let Some(def) = known.and_then(registry::generator).filter(|_| kind != TrackKind::Audio) else {
                    self.b.notes.lost.about(format!("Generated clip '{}'", wanted.chars().take(40).collect::<String>()), name);
                    return None;
                };
                let id = self.fresh();
                let content = if kind == TrackKind::Caption || def.kind == "caption" {
                    Content::Caption { words: vec![] }
                } else {
                    Content::Generator { kind: def.kind.into() }
                };
                if matches!(content, Content::Caption { .. }) != (kind == TrackKind::Caption) {
                    self.b.notes.lost.about("Captions on a picture track", name);
                    return None;
                }
                let mut c = Clip::new(id, if name.is_empty() { def.name } else { name }, content, start, duration);
                for (k, v) in r["parameters"].as_object().into_iter().flatten() {
                    if let Some(v) = restore::<Value>(v).and_then(|v| def.param(k)?.check(v).ok()) {
                        c.params.insert(k.clone(), Param::from(v));
                    }
                }
                if def.kind == "solid" && !c.params.contains_key("color") {
                    c.params.insert("color".into(), Param::from("#000000"));
                }
                return Some(c);
            }
            _ => {}
        }
        if kind == TrackKind::Caption {
            let id = self.fresh();
            let words = vv_core::captions::fit_words(name, rate.seconds(duration));
            let mut c = Clip::new(id, name, Content::Caption { words }, start, duration);
            c.params.insert("text".into(), Param::from(name));
            return Some(c);
        }
        if source.name.is_empty() {
            source.name = if source.path.is_empty() { name.into() } else { path::file_name(&path::from_url(&source.path)).into() };
        }
        let media = self.b.media(source);
        self.claimed.insert(media);
        let id = self.fresh();
        let mut c = Clip::new(id, name, Content::Media { media }, start, duration);
        let group = v["metadata"]["Resolve_OTIO"]["Link Group ID"].as_i64().map(|g| format!("resolve {g}"));
        if let Some(g) = group {
            let link = match self.foreign_links.get(&g) {
                Some(l) => *l,
                None => self.fresh(),
            };
            self.foreign_links.insert(g, link);
            c.link = Some(link);
        }
        if c.name.is_empty() {
            c.name = self.b.p.media(media).map(|m| m.name.clone()).unwrap_or_default();
        }
        Some(c)
    }
}

/// A track is stored without its clips, which its type requires.
fn with_clips(v: &Json) -> Json {
    let Some(o) = v.as_object().filter(|o| o.contains_key("kind") && o.contains_key("id")) else { return Json::Null };
    let mut o = o.clone();
    o.insert("clips".into(), json!([]));
    Json::Object(o)
}
