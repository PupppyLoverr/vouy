//! Collects what an export or import kept, changed and lost, in plain words.

use crate::Report;
use crate::builder::{REEL_TAG, TIMECODE_TAG};
use std::collections::BTreeMap;
use vv_core::registry;
use vv_core::*;

/// Messages with the names of the clips they are about. The same message is only listed once.
#[derive(Default)]
pub struct Group(Vec<(String, Vec<String>)>);

impl Group {
    pub fn say(&mut self, message: impl Into<String>) {
        self.about(message, "");
    }

    /// `message` has no full stop. Names are added after it.
    pub fn about(&mut self, message: impl Into<String>, who: &str) {
        let message = message.into();
        let i = self.0.iter().position(|(m, _)| *m == message).unwrap_or_else(|| {
            self.0.push((message, vec![]));
            self.0.len() - 1
        });
        if !who.is_empty() {
            self.0[i].1.push(who.chars().take(60).collect());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn extend(&mut self, other: Group) {
        for (m, who) in other.0 {
            if who.is_empty() {
                self.say(m);
            } else {
                who.iter().for_each(|w| self.about(m.clone(), w));
            }
        }
    }

    fn lines(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|(m, who)| {
                let mut names: Vec<(&str, usize)> = vec![];
                for w in who {
                    match names.iter_mut().find(|(n, _)| n == w) {
                        Some(n) => n.1 += 1,
                        None => names.push((w, 1)),
                    }
                }
                let show: Vec<String> = names.iter().take(4).map(|(n, k)| if *k > 1 { format!("{n} ({k})") } else { n.to_string() }).collect();
                let shown: usize = names.iter().take(4).map(|n| n.1).sum();
                match (show.is_empty(), who.len() - shown) {
                    (true, _) => format!("{m}."),
                    (_, 0) => format!("{m}: {}.", show.join(", ")),
                    (_, n) => format!("{m}: {} and {n} more.", show.join(", ")),
                }
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Notes {
    pub kept: Group,
    pub changed: Group,
    pub lost: Group,
}

impl Notes {
    pub fn report(&self) -> Report {
        Report { kept: self.kept.lines(), changed: self.changed.lines(), lost: self.lost.lines() }
    }
}

pub fn count(n: usize, one: &str) -> String {
    match (n, one) {
        (1, _) => format!("1 {one}"),
        (_, "mask" | "clip") => format!("{n} {one}s"),
        (_, s) if s.ends_with('y') => format!("{n} {}ies", &s[..s.len() - 1]),
        _ => format!("{n} {one}s"),
    }
}

/// What a format can hold for a clip. Anything a clip uses beyond this is reported as lost.
pub struct Can {
    pub blend: fn(Blend) -> bool,
    /// Keys of `registry::TRANSFORM` that are written, though perhaps not exactly.
    pub transform: &'static [&'static str],
    pub sound: bool,
    pub ramps: bool,
    pub labels: bool,
    pub notes: bool,
    pub optical_flow: bool,
}

pub const NOTHING: Can = Can { blend: |b| b == Blend::Normal, transform: &[], sound: false, ramps: false, labels: false, notes: false, optical_flow: false };

pub fn name_of(p: &Project, c: &Clip) -> String {
    if !c.name.is_empty() {
        return c.name.clone();
    }
    match &c.content {
        Content::Media { media } => p.media(*media).map(|m| m.name.clone()).unwrap_or_default(),
        Content::Generator { kind } => generator_name(kind),
        _ => format!("Clip {}", c.id),
    }
}

pub fn generator_name(kind: &str) -> String {
    registry::generator(kind).map_or_else(|| kind.to_string(), |d| d.name.to_string())
}

pub fn effect_name(kind: &str) -> String {
    registry::effect(kind).or_else(|| registry::audio_effect(kind)).map_or_else(|| kind.to_string(), |d| d.name.to_string())
}

pub fn transition_name(kind: &str) -> String {
    registry::transition(kind).map_or_else(|| kind.to_string(), |d| d.name.to_string())
}

fn is_default(def: &registry::Def, key: &str, q: &Param) -> bool {
    !q.animated() && def.param(key).is_some_and(|d| d.default_value() == q.value)
}

fn expressions(c: &Clip) -> usize {
    let n = |m: &ParamMap| m.values().filter(|q| q.expr.is_some()).count();
    n(&c.transform)
        + n(&c.params)
        + n(&c.audio.params)
        + c.effects.iter().chain(&c.audio.effects).map(|e| n(&e.params)).sum::<usize>()
        + c.masks.iter().map(|m| n(&m.params)).sum::<usize>()
}

/// Lists everything on a clip that the format cannot hold.
pub fn clip_losses(lost: &mut Group, p: &Project, kind: TrackKind, c: &Clip, can: &Can) {
    let who = name_of(p, c);
    for e in c.effects.iter().filter(|_| kind != TrackKind::Audio) {
        lost.about(format!("Effect '{}'{}", effect_name(&e.kind), if e.enabled { "" } else { " (off)" }), &who);
    }
    for e in &c.audio.effects {
        lost.about(format!("Sound effect '{}'{}", effect_name(&e.kind), if e.enabled { "" } else { " (off)" }), &who);
    }
    if !(can.blend)(c.blend) {
        lost.about(format!("Blend mode '{}'", c.blend.label()), &who);
    }
    if !c.masks.is_empty() {
        lost.about("Masks", &who);
    }
    if let Some(g) = &c.graph {
        lost.about(format!("Node graph with {}", count(g.nodes.len(), "node")), &who);
    }
    if expressions(c) > 0 {
        lost.about("Expressions. Moves they make are written as keyframes where the format has them", &who);
    }
    for (k, q) in &c.transform {
        if !can.transform.contains(&k.as_str()) && !is_default(&registry::TRANSFORM, k, q) {
            let name = registry::TRANSFORM.param(k).map_or(k.as_str(), |d| d.name);
            lost.about(format!("Setting '{name}'{}", if q.animated() { " and its keyframes" } else { "" }), &who);
        }
    }
    if c.three_d {
        lost.about("3D placement", &who);
    }
    if c.motion_blur {
        lost.about("Motion blur of moving layers", &who);
    }
    if c.parent.is_some() {
        lost.about("Parent links. The clip keeps its own motion only", &who);
    }
    if c.group.is_some() {
        lost.about("Clip groups", &who);
    }
    if !can.sound {
        for (k, q) in &c.audio.params {
            if !is_default(&registry::STRIP, k, q) {
                let name = registry::STRIP.param(k).map_or(k.as_str(), |d| d.name);
                lost.about(format!("{name} of the sound"), &who);
            }
        }
    }
    if c.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty()) && !can.ramps {
        lost.about("Speed ramps. The average speed is used", &who);
    }
    if c.speed.fill == FrameFill::OpticalFlow && !can.optical_flow {
        lost.about("Optical flow slow motion", &who);
    }
    if c.label != 0 && !can.labels {
        lost.about("Clip colour labels", &who);
    }
    if !c.note.is_empty() && !can.notes {
        lost.about("Notes on clips", &who);
    }
}

/// Losses that belong to the sequence and its tracks rather than to clips.
pub fn sequence_losses(n: &mut Notes, s: &Sequence, tracks: bool) {
    for t in &s.tracks {
        for e in &t.channel.effects {
            n.lost.about(format!("Sound effect '{}' on a track", effect_name(&e.kind)), &t.name);
        }
        if t.locked && !tracks {
            n.lost.about("Track locks", &t.name);
        }
    }
    for e in &s.master.effects {
        n.lost.say(format!("Sound effect '{}' on the master", effect_name(&e.kind)));
    }
    if s.master.params.iter().any(|(k, q)| !is_default(&registry::STRIP, k, q)) {
        n.lost.say("Master volume and pan");
    }
    if s.settings.linear_blending {
        n.lost.say("Linear light blending");
    }
    if !s.settings.background.eq_ignore_ascii_case("#000000") {
        n.lost.say(format!("Background colour {}", s.settings.background));
    }
    if s.mark_in.is_some() || s.mark_out.is_some() {
        n.lost.say("In and out marks of the sequence");
    }
}

/// What is known about a file besides its picture and sound. Call it once for each file that is written.
pub fn media_losses(lost: &mut Group, m: &MediaItem) {
    // These two tags are written as timecode and reel.
    if m.rating != 0 || m.label != 0 || m.tags.iter().any(|t| !t.starts_with(TIMECODE_TAG) && !t.starts_with(REEL_TAG)) {
        lost.about("Ratings, tags and labels of media", &m.name);
    }
    if m.transcript.is_some() {
        lost.about("Transcripts of media", &m.name);
    }
    if m.credit.is_some() {
        lost.about("Credits of media", &m.name);
    }
    if m.bin.is_some() {
        lost.about("Bins of media", &m.name);
    }
}

/// Counts of what was written, for the kept list.
#[derive(Default)]
pub struct Tally {
    counts: BTreeMap<&'static str, usize>,
}

impl Tally {
    pub fn add(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    pub fn get(&self, what: &str) -> usize {
        self.counts.get(what).copied().unwrap_or(0)
    }

    /// One line for each kind of thing, in the order given.
    pub fn keep(&self, kept: &mut Group, lines: &[(&'static str, &str, &str)]) {
        for (key, one, after) in lines {
            let n = self.get(key);
            if n > 0 {
                kept.say(format!("{}{after}", count(n, one)));
            }
        }
    }
}

const LABELS: [&str; 16] =
    ["Violet", "Iris", "Caribbean", "Lavender", "Cerulean", "Forest", "Rose", "Mango", "Purple", "Blue", "Teal", "Magenta", "Tan", "Green", "Brown", "Yellow"];

/// Premiere names its clip labels. Ours are numbers, so they are matched by position.
pub fn label_name(n: u8) -> Option<&'static str> {
    LABELS.get((n as usize).checked_sub(1)?).copied()
}

pub fn label_number(name: &str) -> u8 {
    LABELS.iter().position(|l| l.eq_ignore_ascii_case(name.trim())).map_or(0, |i| i as u8 + 1)
}

const COLORS: [&str; 9] = ["WHITE", "RED", "ORANGE", "YELLOW", "GREEN", "CYAN", "BLUE", "PURPLE", "PINK"];

pub fn color_name(n: u8) -> &'static str {
    COLORS.get(n as usize).copied().unwrap_or("WHITE")
}

pub fn color_number(name: &str) -> u8 {
    let n = name.trim().to_ascii_uppercase();
    match n.as_str() {
        "MAGENTA" | "FUCHSIA" | "ROSE" => 8,
        "LAVENDER" | "VIOLET" => 7,
        "SKY" | "TEAL" | "MINT" => 5,
        "LEMON" | "CREAM" | "SAND" => 3,
        "COCOA" => 2,
        _ => COLORS.iter().position(|c| *c == n).unwrap_or(0) as u8,
    }
}

/// Our transition for a name written by any editor.
pub fn transition_kind(name: &str) -> Option<(&'static str, ParamMap)> {
    let n = name.trim().to_lowercase().replace(['_', '-'], " ");
    let plain = |k: &'static str| Some((k, ParamMap::new()));
    if let Some(d) = registry::TRANSITIONS.iter().find(|d| d.name.to_lowercase() == n || d.kind.replace('_', " ") == n) {
        return plain(d.kind);
    }
    let color = |c: &str| Some(("dip_to_color", ParamMap::from([("color".to_string(), Param::from(c))])));
    let curve = |c: &str| Some(("crossfade", ParamMap::from([("curve".to_string(), Param::from(c))])));
    match n.as_str() {
        "smpte dissolve" | "dissolve" | "film dissolve" | "non additive dissolve" | "dither dissolve" | "cross fade" => plain("cross_dissolve"),
        "dip to black"
        | "fade to black"
        | "fade in fade out dissolve"
        | "fade in, fade out dissolve"
        | "fade to color"
        | "dip to color dissolve"
        | "dip to color" => color("#000000"),
        "dip to white" => color("#ffffff"),
        "constant power" | "audio crossfade" | "cross fade (+3db)" | "cross fade +3 db" | "exponential fade" => plain("crossfade"),
        "constant gain" | "cross fade (0db)" | "cross fade 0 db" => curve("linear"),
        "smooth cut" | "morph cut" | "flow" => plain("morph"),
        "page peel" | "page turn" => plain("page_curl"),
        "iris round" | "oval iris" | "iris circle" | "cross iris" => plain("circle"),
        "iris diamond" | "diamond iris" => plain("diamond"),
        "clock wipe" | "radial wipe" => plain("clock"),
        "edge wipe" | "linear wipe" | "wipe left" | "wipe right" | "venetian" => plain("wipe"),
        "venetian blinds" | "blinds wipe" => plain("blinds"),
        "barn doors" | "barn door wipe" | "center split" | "center wipe" => plain("split"),
        "checkerboard" | "checker wipe" | "checkerboard wipe" => plain("checker"),
        "cube spin" => plain("cube"),
        "flip over" => plain("flip"),
        "cross zoom" | "zoom" | "dive" => plain("zoom_in"),
        "band slide" | "slide" | "push slide" => plain("slide"),
        "blur" | "blur dissolve" | "gaussian blur" => plain("blur_dissolve"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_messages_are_joined() {
        let mut g = Group::default();
        for n in ["A", "B", "A", "C", "D", "E", "F"] {
            g.about("Effect 'Glow'", n);
        }
        g.say("Plain");
        g.say("Plain");
        assert_eq!(g.lines(), ["Effect 'Glow': A (2), B, C, D and 2 more.", "Plain."]);
    }

    #[test]
    fn names_go_both_ways() {
        for i in 0..9 {
            assert_eq!(color_number(color_name(i)), i);
        }
        for i in 1..=16 {
            assert_eq!(label_number(label_name(i).unwrap()), i);
        }
        assert_eq!((label_name(0), label_name(200), label_number("?")), (None, None, 0));
        for d in registry::TRANSITIONS.iter() {
            assert_eq!(transition_kind(d.name).map(|t| t.0), Some(d.kind));
        }
        for (name, kind) in [("Dip to Black", "dip_to_color"), ("SMPTE_Dissolve", "cross_dissolve"), ("Constant Power", "crossfade")] {
            assert_eq!(transition_kind(name).unwrap().0, kind);
        }
        assert!(transition_kind("Nonsense").is_none());
    }
}
