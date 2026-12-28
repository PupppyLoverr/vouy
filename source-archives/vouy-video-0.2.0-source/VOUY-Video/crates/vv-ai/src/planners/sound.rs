//! Sound design: whooshes, hits, risers and beds of air, wind or city.

use super::kit::{Draft, place, plural};
use super::listen::{self, Role};
use super::text::{related, stem, words_of};
use crate::{AssetRequest, Plan, Result, Toolbox};
use std::collections::HashMap;
use vv_audio::synth;
use vv_core::edit::{NewClip, Target};
use vv_core::*;

/// A sound that is ready to place, with the moment that should land on the cut.
#[derive(Clone, Debug)]
pub(crate) struct Sfx {
    pub item: MediaItem,
    pub name: String,
    pub hit: f64,
}

/// Where the loudest moment is. Tags such as `hit:0.35` and recipes come first, then the sound is measured.
pub(crate) fn hit_of(id: &str, item: &MediaItem, tools: &dyn Toolbox) -> f64 {
    let len = item.info.duration.max(0.0);
    if let Some(h) = item.tags.iter().find_map(|t| t.strip_prefix("hit:")).and_then(|v| v.trim().parse::<f64>().ok()).filter(|h| (0.0..=len).contains(h)) {
        return h;
    }
    let short = id.rsplit('/').next().unwrap_or(id);
    if let Some(r) = synth::sounds().iter().find(|r| r.id == short && (r.seconds - len).abs() < 0.1) {
        return r.hit.clamp(0.0, len);
    }
    let Ok(mono) = tools.sound(item) else { return 0.0 };
    let b = listen::blocks(&mono, 0.01);
    let top = b.iter().copied().fold(0.0, f32::max);
    b.iter().position(|v| *v >= top * 0.92).map_or(0.0, |i| i as f64 * 0.01).min(len)
}

/// Finds sounds once each and remembers them.
pub(crate) struct Shelf<'a> {
    tools: &'a dyn Toolbox,
    kept: HashMap<String, Option<Sfx>>,
    pub missing: usize,
}

impl<'a> Shelf<'a> {
    pub fn new(tools: &'a dyn Toolbox) -> Self {
        Shelf { tools, kept: HashMap::new(), missing: 0 }
    }

    /// A sound for one of several searches parted by `|`, taking turns so that repeated sounds vary. The name must share a word with the search.
    pub fn get(&mut self, searches: &str, turn: usize) -> Option<Sfx> {
        let list: Vec<&str> = searches.split('|').collect();
        let found = (0..list.len()).find_map(|k| self.find(list[(turn + k) % list.len()]));
        self.missing += usize::from(found.is_none());
        found
    }

    fn find(&mut self, words: &str) -> Option<Sfx> {
        let want: Vec<String> = words_of(words).iter().map(|w| stem(w)).collect();
        let (mut best, mut hits) = (None, 0);
        for (id, name) in self.tools.find("sound", words).into_iter().take(40) {
            let has: Vec<String> = words_of(&format!("{} {name}", id.replace(['-', '_', '/'], " "))).iter().map(|w| stem(w)).collect();
            let n = want.iter().filter(|w| has.contains(w)).count();
            if n > hits {
                (best, hits) = (Some((id, name)), n);
            }
        }
        let (id, name) = best?;
        let tools = self.tools;
        self.kept
            .entry(id.clone())
            .or_insert_with(|| {
                let item = tools.asset(&AssetRequest::Library { id: id.clone() }).ok()?;
                (item.info.has_audio && item.info.duration > 0.0).then(|| Sfx { hit: hit_of(&id, &item, tools), name, item })
            })
            .clone()
    }
}

/// What a sound does, which also decides its track and level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Whoosh,
    Hit,
    Riser,
    Bed,
}

/// A sound placed on the timeline.
#[derive(Clone, Debug)]
pub(crate) struct Cue {
    pub sfx: Sfx,
    pub start: i64,
    pub src_in: f64,
    pub frames: i64,
    pub purpose: Use,
    pub title: String,
    pub reason: String,
}

/// Starts a sound so that its hit lands on a frame.
pub(crate) fn cue(sfx: Sfx, frame: i64, end: i64, rate: Rate, purpose: Use, title: String, reason: String) -> Option<Cue> {
    let start = frame - rate.frames(sfx.hit);
    let src_in = if start < 0 { rate.seconds(-start) } else { 0.0 };
    let start = start.max(0);
    let frames = ((sfx.item.info.duration - src_in) * rate.fps() + 0.01).floor().min((end - start) as f64) as i64;
    (frames >= 1).then_some(Cue { sfx, start, src_in, frames, purpose, title, reason })
}

/// Words that describe the air of a place, by what is seen.
const AIRS: &[(&str, &str)] = &[
    ("sea ocean beach coast wave shore island surf", "sea waves"),
    ("underwater diving reef", "underwater"),
    ("rain storm", "rain"),
    ("snow winter mountain peak summit desert cliff aerial drone", "wind"),
    ("forest tree jungle park garden nature bird meadow", "forest"),
    ("city street traffic car road downtown building", "city"),
    ("night dark", "night"),
    ("office computer desk room interior classroom work meeting", "room tone"),
    ("fire flame", "fire"),
    ("space planet galaxy", "deep space"),
    ("factory machine workshop", "machine drone"),
];

/// The bed that suits some tags. Whole words count more than related ones.
pub(crate) fn air_for(tags: &[String]) -> Option<&'static str> {
    let t: Vec<String> = tags.iter().flat_map(|t| words_of(t)).map(|w| stem(&w)).collect();
    AIRS.iter()
        .map(|(k, bed)| (k.split(' ').flat_map(|k| t.iter().map(move |w| related(&stem(k), w))).filter(|r| *r > 0.9).sum::<f32>(), *bed))
        .rev()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(s, _)| *s > 0.0)
        .map(|(_, b)| b)
}

/// Transitions that move fast enough to be heard.
pub(crate) fn whoosh_for(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "whip" | "push" | "slide" | "elastic" | "roll" => "fast whoosh|whoosh whip|light swish",
        "zoom_in" | "zoom_out" | "spin" | "shake_cut" => "deep whoosh|air pass|whoosh flyby",
        "cube" | "flip" | "fold" | "page_curl" | "shape_blocks" | "split" | "blinds" => "light swish|soft whoosh",
        "glitch" | "rgb_split" | "static" | "data_mosh" | "pixelate" => "glitch burst|short glitch|glitch stutter",
        "flash" => "camera shutter",
        "burn" | "light_leak" | "lens_flare" => "soft whoosh|sparkle whoosh",
        _ => return None,
    })
}

/// Pieces of a bed that cover a span, each running a little into the next.
pub(crate) fn bed(sfx: &Sfx, from: i64, to: i64, rate: Rate, title: &str, reason: &str) -> Vec<Cue> {
    let len = rate.frames_floor(sfx.item.info.duration);
    let mut out = vec![];
    let mut at = from;
    while at < to && len >= 1 && out.len() < 400 {
        let n = len.min(to - at);
        out.push(Cue { sfx: sfx.clone(), start: at, src_in: 0.0, frames: n, purpose: Use::Bed, title: title.into(), reason: reason.into() });
        at += n;
    }
    out
}

pub(crate) fn sfx_clip(c: &Cue, media: Id) -> NewClip {
    NewClip { name: c.sfx.name.clone(), src_in: c.src_in, duration: Some(c.frames), note: c.reason.clone(), ..NewClip::new(Content::Media { media }, c.start) }
}

/// Places sounds without touching each other. Returns the lane of each.
pub(crate) fn lanes(cues: &[Cue]) -> Vec<usize> {
    let mut ends: Vec<i64> = vec![];
    let mut order: Vec<usize> = (0..cues.len()).collect();
    order.sort_by_key(|i| cues[*i].start);
    let mut out = vec![0; cues.len()];
    for i in order {
        let c = &cues[i];
        let lane = ends.iter().position(|e| *e <= c.start).unwrap_or_else(|| {
            ends.push(0);
            ends.len() - 1
        });
        ends[lane] = c.start + c.frames;
        out[i] = lane;
    }
    out
}

pub fn sound_design(project: &Project, sequence: Id, tools: &dyn Toolbox) -> Result<Plan> {
    let s = super::kit::sequence(project, sequence)?;
    let rate = s.settings.rate;
    let end = s.duration();
    let mut d = Draft::new(project, "Sound design");
    if end == 0 {
        return Ok(d.finish("The timeline is empty."));
    }
    let mut shelf = Shelf::new(tools);
    let mut cues: Vec<Cue> = vec![];
    // Do not repeat sounds that are already there.
    let taken: Vec<(i64, i64)> = s
        .tracks_of(TrackKind::Audio)
        .flat_map(|t| t.clips.iter().filter(|c| listen::role(project, t, c) == Role::Effect).map(|c| (c.start, c.end())))
        .collect();
    let free = |f: i64| !taken.iter().any(|(a, b)| f >= *a && f < *b);

    let mut n = 0;
    for t in s.visible_tracks().filter(|t| t.kind == TrackKind::Video) {
        for x in &t.transitions {
            let (Some(words), Some((a, b))) = (whoosh_for(&x.kind), t.transition_span(x)) else { continue };
            let mid = (a + b) / 2;
            if !free(mid) {
                continue;
            }
            let Some(sfx) = shelf.get(words, n) else { continue };
            n += 1;
            let name = registry::transition(&x.kind).map_or("transition", |d| d.name);
            cues.extend(cue(sfx, mid, end, rate, Use::Whoosh, format!("Add a whoosh at {}", place(rate, mid)), format!("It peaks in the middle of the {}.", name.to_lowercase())));
        }
        for c in t.clips.iter().filter(|c| c.enabled && matches!(&c.content, Content::Generator { kind } if kind == "title" || kind == "counter")) {
            let size = c.params.get("size").map_or(120.0, |p| p.value.num());
            // Small text such as a lower third does not need a hit.
            if size < 0.07 * s.settings.height.min(s.settings.width) as f64 || !free(c.start) || cues.iter().any(|q| q.purpose == Use::Hit && (q.start - c.start).abs() < rate.frames(1.0)) {
                continue;
            }
            let Some(sfx) = shelf.get("cinematic impact|deep impact|low boom", cues.len()) else { continue };
            let text = c.params.get("text").map(|p| p.value.text()).unwrap_or_default();
            cues.extend(cue(sfx, c.start + rate.frames(0.1), end, rate, Use::Hit, format!("Add a hit on '{}'", super::text::shorten(&text, 24)), "The title lands with a sound.".into()));
        }
    }
    // One bed for each run of shots from the same kind of place.
    let mut runs: Vec<(i64, i64, &'static str)> = vec![];
    if let Some(t) = super::music::main_track(&s) {
        for c in t.clips.iter().filter(|c| c.enabled) {
            let Some((m, offset)) = listen::source(project, c, false) else { continue };
            let mut tags = m.tags.clone();
            tags.extend(super::look::shot_at(m, c.src_in + offset + 0.05).map(|s| s.tags.clone()).unwrap_or_default());
            tags.push(m.name.replace(['_', '.', '-'], " "));
            let Some(bed) = air_for(&tags) else { continue };
            match runs.last_mut() {
                Some(r) if r.2 == bed && c.start - r.1 < rate.frames(6.0) => r.1 = c.end(),
                _ => runs.push((c.start, c.end(), bed)),
            }
        }
    }
    for (a, b, words) in runs.into_iter().filter(|r| r.1 - r.0 >= rate.frames(2.0)) {
        if !free((a + b) / 2) {
            continue;
        }
        let Some(sfx) = shelf.get(words, 0) else { continue };
        cues.extend(bed(&sfx, a, b, rate, &format!("Add the quiet sound '{}' from {}", sfx.name, place(rate, a)), "It fits what these shots show."));
    }
    if cues.is_empty() {
        if shelf.missing > 0 {
            d.warn("The sound library has nothing that fits, so no sounds were added.");
        }
        return Ok(d.finish("There is nothing here that needs a sound. Add moving transitions or titles first."));
    }
    let count = |u: Use| cues.iter().filter(|c| c.purpose == u).count();
    let summary = {
        let parts: Vec<String> = [(count(Use::Whoosh), "whoosh", "whooshes"), (count(Use::Hit), "hit", "hits"), (count(Use::Bed), "bed", "beds")].into_iter().filter(|p| p.0 > 0).map(|(n, a, b)| plural(n, a, b)).collect();
        format!("Adds {} on their own tracks.", super::talk::list(&parts))
    };
    place_cues(&mut d, s.id, None, cues)?;
    Ok(d.finish(summary))
}

/// Levels in dB for each kind of sound.
pub(crate) fn level(u: Use) -> f64 {
    match u {
        Use::Whoosh => -12.0,
        Use::Hit => -7.0,
        Use::Riser => -11.0,
        Use::Bed => -24.0,
    }
}

/// Makes tracks for the cues, then one step for each cue. The level sits on the track, so every step works alone.
pub(crate) fn place_cues(d: &mut Draft, sequence: Id, bin: Option<Id>, mut cues: Vec<Cue>) -> Result<()> {
    cues.sort_by_key(|c| (c.start, c.purpose as u8));
    let rate = d.sequence(sequence)?.settings.rate;
    d.step("Make tracks for the sounds", "Each kind of sound gets its own track and level.", 1.0).required = true;
    let mut media: HashMap<String, Id> = HashMap::new();
    for c in &cues {
        if !media.contains_key(&c.sfx.item.path) {
            let id = d.add_media(&c.sfx.item, bin)?;
            media.insert(c.sfx.item.path.clone(), id);
        }
    }
    let mut spots: Vec<(Id, Cue)> = vec![];
    for (kind, name) in [(Use::Whoosh, "Whooshes"), (Use::Hit, "Hits"), (Use::Riser, "Risers"), (Use::Bed, "Ambience")] {
        let some: Vec<Cue> = cues.iter().filter(|c| c.purpose == kind).cloned().collect();
        let lane = lanes(&some);
        let mut ids: Vec<Id> = vec![];
        for l in 0..lane.iter().max().map_or(0, |m| m + 1) {
            let label = if l == 0 { name.to_string() } else { format!("{name} {}", l + 1) };
            let id = d.run(Command::AddTrack { sequence, kind: TrackKind::Audio, name: Some(label), index: None, role: Some(TrackRole::Sound) })?.first();
            d.run(Command::SetStripParam { target: Target::Track { id }, path: "volume".into(), value: Value::Num(level(kind)), frame: None, ease: None })?;
            ids.push(id);
        }
        spots.extend(lane.into_iter().zip(some).map(|(l, c)| (ids[l], c)));
    }
    // The pieces of one bed stay together, so that they make one step.
    let mut first: HashMap<String, i64> = HashMap::new();
    for (_, c) in &spots {
        let at = first.entry(c.title.clone()).or_insert(c.start);
        *at = c.start.min(*at);
    }
    spots.sort_by_key(|(_, c)| (if c.purpose == Use::Bed { first[&c.title] } else { c.start }, c.purpose as u8, c.start));
    let mut last = String::new();
    for (track, c) in spots {
        if c.title != last || c.purpose != Use::Bed {
            d.step(c.title.clone(), format!("{} Sound: {}.", c.reason, c.sfx.name), 0.8).at = Some([c.start, c.start + c.frames]);
            last = c.title.clone();
        } else if let Some(a) = &mut d.last().at {
            a[1] = c.start + c.frames;
        }
        let clip = sfx_clip(&c, media[&c.sfx.item.path]);
        d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?;
        if c.purpose == Use::Bed {
            bed_edges(d, track, c.start, c.start + c.frames, rate)?;
        }
    }
    Ok(())
}

/// Fades a bed in and out on its track, where the bed starts or ends in silence.
pub(crate) fn bed_edges(d: &mut Draft, track: Id, a: i64, b: i64, rate: Rate) -> Result<()> {
    let fade = rate.frames(0.8).min((b - a) / 3).max(1);
    let full = level(Use::Bed);
    for (f, v) in [(a, -60.0), (a + fade, full), (b - fade, full), (b, -60.0)] {
        d.run(Command::SetStripParam { target: Target::Track { id: track }, path: "volume".into(), value: Value::Num(v), frame: Some(f), ease: Some(Ease::Linear) })?;
    }
    Ok(())
}
