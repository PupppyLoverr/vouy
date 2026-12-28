//! Transitions, colour, effects, looks, backgrounds, movement and sounds from the library.

use super::edits::{ask, need, say};
use super::names::{self, Named, strength};
use super::scope::{Did, Talk, Want, is_still, is_text};
use super::words::{Kind, Phrase};
use crate::Result;
use crate::planners::kit::{clock, keyed, map, place, plural};
use crate::planners::listen::{Role, role};
use crate::planners::look::{Tone, find_look, tone_of, transfer};
use crate::planners::presets::presets;
use crate::planners::rough::goal;
use crate::planners::sound::Shelf;
use crate::planners::text::capital;
use crate::planners::titles;
use vv_core::edit::{MaskPatch, NewClip, Target};
use vv_core::*;

const REMOVE: &str = "remove|delete|clear|get rid of|take off|take away|no more|without|undo|strip|disable|turn off|drop";

pub(super) fn transition(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let word = p.has("transition|transitions");
    let found = names::transitions(p);
    let between = p.has("between|from clip|joining|join|across the cut|at the cut|on the cut|every cut|each cut|all cuts|at every cut|at each cut|on every cut");
    // Some names are also effects or movements, so those need a hint that a cut is meant.
    let sure = found.iter().any(|f| matches!(f.kind, "cross_dissolve" | "dip_to_color" | "additive_dissolve" | "blur_dissolve" | "whip" | "wipe" | "page_curl" | "cube" | "clock" | "blinds" | "burn" | "morph" | "defocus"));
    // "Wipe from the interview to the holiday clip"
    let two = !found.is_empty() && p.has("from") && p.has("to|into") && { let f = t.clips(p, Want::Picture); f.named && f.ids.len() >= 2 };
    let between = between || two;
    if !(word || between && !found.is_empty() || sure && p.toks.len() <= 3 || sure && p.has("add|put|insert|use|apply|cross dissolve|dissolve|crossfade") && !p.has("fade in|fade out|zoom|title|text|pan and zoom")) || p.has("sound|whoosh|music") && !word {
        return Ok(None);
    }
    // "A flowing gradient" is a background, not the transition "Flow morph".
    if !word && !between && names::generators(p).iter().any(|g| found.iter().all(|f| g.span.len() > f.span.len())) {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let Some(main) = crate::planners::music::main_track(&s) else { return Ok(say("Transitions go between clips. Add some clips first.")) };
    if p.has(REMOVE) && !p.has("replace") {
        let ids: Vec<Id> = s.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.transitions).filter(|x| found.is_empty() || found.iter().any(|f| f.kind == x.kind)).map(|x| x.id).collect();
        if ids.is_empty() {
            return Ok(say("There are no transitions to remove."));
        }
        t.d.step(format!("Remove {}", plural(ids.len(), "transition", "transitions")), "The cuts stay.", 0.94);
        for id in ids {
            t.d.run(Command::RemoveTransition { id })?;
        }
        return t.done(&[]);
    }
    let shorter = p.has("shorter|faster|quicker");
    let longer = p.has("longer|slower");
    let len = p.length(rate.fps());
    let mut have: Vec<Transition> = main.transitions.iter().filter(|x| x.left.is_some() && x.right.is_some()).cloned().collect();
    let two = t.clips(p, Want::Picture);
    if two.named && two.ids.len() >= 2 && p.has("between") {
        have.retain(|x| [x.left, x.right].iter().flatten().all(|c| two.ids.contains(c)));
    }
    let add = p.has("add|insert|make a|make an|make me a|put a|put in");
    let change = p.has("replace|change|turn|swap|make|set|switch") && !have.is_empty() && !add;
    if have.is_empty() && !add && found.is_empty() && p.has("make|set|change|turn|should") && (shorter || longer || len.is_some()) {
        return Ok(ask("There is no transition there yet. Should some be added?", &["Add a cross dissolve between all clips", "Add a dip to black between all clips"]));
    }
    if change && (shorter || longer || len.is_some()) && found.is_empty() {
        t.d.step(format!("Make {} {}", plural(have.len(), "transition", "transitions"), len.map_or_else(|| if shorter { "shorter".into() } else { "longer".into() }, |l| format!("{} long", clock(l)))), "", 0.93);
        for x in &have {
            let n = len.map_or((x.duration as f64 * if shorter { 0.6 } else { 1.6 }).round() as i64, |l| rate.frames(l)).max(2);
            t.d.run(Command::UpdateTransition { id: x.id, kind: None, duration: Some(n), align: None, ease: None, params: None })?;
        }
        return t.done(&[]);
    }
    // The library knows more names. The word itself says nothing.
    let mut kind: Option<(String, ParamMap, i64, String)> = found.iter().max_by_key(|f| f.span.len()).map(|f| (f.kind.to_string(), f.params.clone(), 0, f.name.to_string()));
    if kind.is_none()
        && let Some(set) = presets()
    {
        let words: Vec<&str> = p.toks.iter().filter(|k| k.kind == Kind::Word && !k.is("add|transition|transitions|a|the|to|between|all|clips|clip|every|some|nice|cool|use|make|put")).map(|k| k.low.as_str()).collect();
        if !words.is_empty() {
            kind = t.tools.find("transition", &words.join(" ")).into_iter().take(3).find_map(|(id, name)| (set.transition)(&id).map(|(k, m, n)| (k, m, n, name)));
        }
    }
    let (kind, mut params, usual, name) = kind.unwrap_or_else(|| ("cross_dissolve".into(), ParamMap::new(), 0, "Cross dissolve".into()));
    let def = registry::transition(&kind);
    if let Some(way) = ["left", "right", "up", "down"].iter().find(|w| p.has(w)).filter(|_| def.is_some_and(|d| d.param("direction").is_some())) {
        params.insert("direction".into(), (*way).into());
    }
    if let Some((_, c, _)) = names::color(p).filter(|_| def.is_some_and(|d| d.param("color").is_some())) {
        params.insert("color".into(), c.into());
    }
    if change {
        t.d.step(format!("Change {} to {}", plural(have.len(), "transition", "transitions"), name.to_lowercase()), "Their lengths stay.", 0.92);
        for x in &have {
            t.d.run(Command::UpdateTransition { id: x.id, kind: Some(kind.clone()), duration: len.map(|l| rate.frames(l).max(2)), align: None, ease: None, params: Some(params.clone()) })?;
        }
        return t.done(&[]);
    }
    let clips = &main.clips;
    let cuts: Vec<usize> = (1..clips.len()).filter(|i| clips[i - 1].end() == clips[*i].start).collect();
    if cuts.is_empty() {
        return Ok(say("There is no cut between two clips yet. Transitions go where two clips touch."));
    }
    // Which cuts: named clips, the one at a time, or all.
    let f = t.clips(p, Want::Picture);
    if let Some(m) = f.missing {
        return Ok(Some(Did::Say(m)));
    }
    let index = |id: Id| clips.iter().position(|c| c.id == id);
    let all = (p.has("all|every|each|everywhere|whole|entire") || p.word("transitions|dissolves|wipes|cuts|clips|shots|scenes")) && !p.has("here|playhead") && !(f.named && f.ids.len() < clips.len());
    let mut chosen: Vec<usize> = if f.named && f.ids.len() < clips.len() && !p.has("all clips|every clip|each clip") {
        let mut at: Vec<usize> = f.ids.iter().filter_map(|i| index(*i)).collect();
        at.sort_unstable();
        if at.len() >= 2 {
            at.windows(2).filter(|w| w[1] == w[0] + 1).map(|w| w[1]).collect()
        } else if p.has("before|start of|at the start|into") {
            at
        } else {
            // One clip means the cut after it, or before it when it is the last.
            at.into_iter().map(|i| if i + 1 < clips.len() { i + 1 } else { i }).collect()
        }
    } else if all {
        cuts.clone()
    } else if let Some(f) = t.point(p).filter(|_| p.has("at|here|playhead|now")) {
        cuts.iter().copied().min_by_key(|i| (clips[*i].start - f).abs()).into_iter().collect()
    } else if f.selected {
        f.ids.iter().filter_map(|i| index(*i)).map(|i| if i + 1 < clips.len() { i + 1 } else { i }).collect()
    } else if p.has("a|an|one|this|the") && !p.has("clips|cuts") {
        let at = t.focus.playhead;
        cuts.iter().copied().min_by_key(|i| (clips[*i].start - at).abs()).into_iter().collect()
    } else {
        cuts.clone()
    };
    chosen.retain(|i| cuts.contains(i));
    chosen.dedup();
    if chosen.is_empty() {
        return Ok(say("These clips do not touch, so there is no cut for a transition. Close the gap first."));
    }
    let want = len.map(|l| rate.frames(l)).filter(|n| *n > 0).unwrap_or(if usual > 0 { usual } else { rate.frames(0.6) }).max(2);
    let one = chosen.len() == 1;
    let title = if one { format!("{} at {}", capital(&name), place(rate, clips[chosen[0]].start)) } else { format!("{} at {} cuts", capital(&name), chosen.len()) };
    t.d.step(title, if one { "" } else { "One at every cut of the main track." }, 0.92).at = Some([clips[chosen[0]].start - want / 2, clips[*chosen.last().unwrap()].start + want / 2]);
    if chosen.len() > 8 && kind != "cross_dissolve" {
        t.d.warn(format!("{} strong transitions in a row can tire the eye. A few at section changes often work better.", chosen.len()));
    }
    let mut short = 0;
    for i in chosen {
        let (a, b) = (&clips[i - 1], &clips[i]);
        let n = want.min(a.duration.min(b.duration) * 2 / 3).max(2);
        short += usize::from(n < want);
        if let Some(old) = main.transitions.iter().find(|x| x.left == Some(a.id) && x.right == Some(b.id)) {
            t.d.run(Command::UpdateTransition { id: old.id, kind: Some(kind.clone()), duration: Some(n), align: None, ease: None, params: Some(params.clone()) })?;
        } else {
            t.d.run(Command::AddTransition { track: main.id, kind: kind.clone(), left: Some(a.id), right: Some(b.id), duration: n, align: Align::Center, ease: None, params: params.clone() })?;
        }
    }
    if short > 0 {
        t.d.warn(format!("{} shorter than asked, because the clips next to them are short.", if short == 1 { "1 transition is".into() } else { format!("{short} transitions are") }));
    }
    t.done(&[])
}

/// "Remove the blur", "remove all effects", "undo the colour grade".
pub(super) fn strip(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    // A drop shadow is not something to drop.
    let reset = p.has("reset|back to normal|original") && p.has("color|colors|look|grade|effects|filter|filters");
    let named = reset || p.has("effect|effects|color|colors|grade|grading|look|lut|filter|filters");
    let remove = reset || if p.has("drop shadow") { p.skip("drop").has(REMOVE) } else { p.has(REMOVE) };
    if !remove || p.has("background|noise|hum|hiss|flicker|clip|shake from|shaky") && !named {
        return Ok(None);
    }
    let every = p.has("effect|effects|all effects|filter|filters");
    let grade = p.has("color|colors|grade|grading|look|lut|color correction|filter|filters");
    let fx: Vec<Named> = names::effects(p);
    let sound: Vec<Named> = names::sound_effects(p);
    if !(every || grade || !fx.is_empty() || !sound.is_empty()) || p.has("title|titles|text|caption|captions|music") {
        return Ok(None);
    }
    let s = t.seq()?;
    let there = |kind: &str| s.clips().any(|(_, c)| c.effects.iter().chain(&c.audio.effects).any(|e| e.kind == kind));
    // "Remove the green tint" is about the picture when no effect made it.
    if names::cast(p).is_some() && !fx.iter().any(|n| there(n.kind)) {
        return Ok(None);
    }
    if let Some(n) = room_echo(t, p)? {
        return put_sound_effects(t, p, vec![n]);
    }
    let f = t.clips(p, Want::Any);
    let scope: Vec<Id> = if f.ids.is_empty() { s.clips().map(|(_, c)| c.id).collect() } else { let mut v = f.ids.clone(); v.extend(t.sound_of(&f.ids)); v };
    let color = |k: &str| registry::effect(k).is_some_and(|d| d.category.to_lowercase().contains("colo"));
    let mut ids = vec![];
    let mut empty = vec![];
    for (_, c) in s.clips().filter(|(_, c)| scope.contains(&c.id)) {
        let before = ids.len();
        ids.extend(c.effects.iter().filter(|e| fx.iter().any(|n| n.kind == e.kind) || fx.is_empty() && sound.is_empty() && (every && !grade || grade && color(&e.kind) || every && grade)).map(|e| e.id));
        ids.extend(c.audio.effects.iter().filter(|e| sound.iter().any(|n| n.kind == e.kind) || fx.is_empty() && sound.is_empty() && every).map(|e| e.id));
        if c.content == Content::Adjustment && ids.len() - before == c.effects.len() {
            empty.push(c.id);
        }
    }
    if ids.is_empty() {
        let what = fx.first().or(sound.first()).map(|n| n.name.to_lowercase());
        return Ok(say(match what {
            Some(w) => format!("There is no {w} effect {}.", if f.ids.is_empty() { "on the timeline".into() } else { format!("on {}", t.label(&f.ids)) }),
            None if every && !grade => "There are no effects to remove.".into(),
            None => "There are no colour changes to remove.".into(),
        }));
    }
    let what = match (&fx[..], every) {
        ([one], _) => one.name.to_lowercase(),
        (_, true) => plural(ids.len(), "effect", "effects"),
        _ if grade => "the colour changes".into(),
        _ => plural(ids.len(), "effect", "effects"),
    };
    t.d.step(format!("Remove {what}"), if scope.len() == s.clips().count() { "From every clip." } else { "" }, 0.92);
    for id in ids {
        t.d.run(Command::RemoveEffect { effect: id })?;
    }
    if !empty.is_empty() {
        t.d.run(Command::RemoveClips { ids: empty, ripple: false, linked: false })?;
    }
    t.done(&f.ids)
}

impl Talk<'_> {
    /// The clip that changes everything below it in a span. Made when it is not there.
    pub fn over_all(&mut self, a: i64, b: i64) -> Result<Id> {
        let s = self.seq()?;
        let top = |id: Id| s.tracks_of(TrackKind::Video).position(|t| t.id == id);
        let covers = |c: &Clip| c.content == Content::Adjustment && c.start <= a && c.end() >= b && (c.start == a && c.end() == b || a == 0 && b >= s.duration());
        if let Some((_, c)) = s.clips().filter(|(t, c)| t.kind == TrackKind::Video && !t.locked && c.enabled && covers(c)).max_by_key(|(t, _)| top(t.id)) {
            return Ok(c.id);
        }
        // It lies over the picture and under titles.
        let titles: Vec<usize> = s.tracks_of(TrackKind::Video).enumerate().filter(|(_, t)| !t.clips.is_empty() && t.clips.iter().all(|c| is_text(c) || matches!(&c.content, Content::Generator { kind } if kind == "solid"))).map(|(i, _)| i).collect();
        let tracks: Vec<_> = s.tracks_of(TrackKind::Video).cloned().collect();
        let picture = tracks.iter().enumerate().filter(|(i, t)| !titles.contains(i) && !t.is_free(a, b, &[])).map(|(i, _)| i).max().unwrap_or(0);
        let free = tracks.iter().enumerate().skip(picture + 1).find(|(_, t)| !t.locked && !t.hidden && t.is_free(a, b, &[])).filter(|(i, _)| titles.iter().all(|x| x > i));
        let track = match free {
            Some((_, t)) => t.id,
            None => self.d.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: Some("Adjustments".into()), index: Some(picture + 1), role: Some(TrackRole::Look) })?.first(),
        };
        let clip = NewClip { name: "Adjustment".into(), duration: Some((b - a).max(1)), ..NewClip::new(Content::Adjustment, a) };
        Ok(self.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first())
    }

    /// Where a colour or a filter goes: named or chosen clips, a part of the film, or everything.
    fn looks_go(&self, p: &Phrase) -> std::result::Result<Place, Did> {
        let f = self.clips(p, Want::Picture);
        if let Some(m) = f.missing {
            return Err(Did::Say(m));
        }
        let Ok(s) = self.seq() else { return Err(Did::Say("There is no timeline.".into())) };
        if s.clips().next().is_none() {
            return Err(Did::Say("There is nothing on the timeline yet. Add some clips first.".into()));
        }
        let end = s.duration();
        if let Some((a, b)) = self.range(p, None) {
            return Ok(Place::Part(a, b, format!("{} to {}", place(s.settings.rate, a), place(s.settings.rate, b))));
        }
        let main = self.main();
        // "Too dark at the beginning" is about the clip that is there.
        if f.ids.is_empty()
            && p.has("at|here|beginning|middle|playhead")
            && let Some(x) = self.point(p)
            && let Some(c) = main.iter().find(|c| c.contains(x.clamp(0, (end - 1).max(0))))
        {
            return Ok(Place::Clips(vec![c.id]));
        }
        if !f.ids.is_empty() && !(f.named && f.ids.len() >= main.len() && main.len() > 3) {
            let v = self.picture_of(&f.ids);
            return Ok(Place::Clips(if v.is_empty() { f.ids } else { v }));
        }
        if main.len() == 1 && end == main[0].end() {
            return Ok(Place::Clips(vec![main[0].id]));
        }
        Ok(Place::Part(0, end, "the whole film".into()))
    }
}

enum Place {
    Clips(Vec<Id>),
    Part(i64, i64, String),
}

/// Effects that need the clip itself. On an adjustment clip they do nothing useful.
fn needs_clip(kind: &str) -> bool {
    matches!(kind, "chroma_key" | "luma_key" | "difference_key" | "remove_background" | "matte_choke" | "drop_shadow" | "outline" | "stabilize" | "lens_correct" | "denoise" | "deflicker" | "corner_pin" | "reflection" | "echo" | "posterize_time" | "match" | "tonemap" | "repeat")
}

impl Talk<'_> {
    /// Puts effects on a place, in the step that is open.
    fn put(&mut self, to: &Place, fx: &[(String, ParamMap)]) -> Result<Vec<Id>> {
        let ids = match to {
            Place::Clips(v) => v.clone(),
            Place::Part(a, b, _) => vec![self.over_all(*a, *b)?],
        };
        for id in &ids {
            for (kind, params) in fx {
                let c = self.clip(*id);
                let old = c.as_ref().and_then(|c| c.effects.iter().find(|e| e.kind == *kind)).cloned();
                match old {
                    // The basic colour effect adds up, the others are set.
                    Some(e) => {
                        for (k, v) in params {
                            let def = registry::effect(kind).and_then(|d| d.param(k));
                            let now = e.params.get(k).map(|x| x.value.clone()).or_else(|| def.map(|d| d.default_value()));
                            let v = match (&now, &v.value) {
                                (Some(Value::Num(a)), Value::Num(b)) if kind == "color" => Value::Num(a + b),
                                _ => v.value.clone(),
                            };
                            self.d.run(Command::SetParam { clip: *id, path: format!("fx.{}.{k}", e.id), value: v })?;
                        }
                    }
                    None => {
                        self.d.run(Command::AddEffect { target: Target::Clip { id: *id }, kind: kind.clone(), params: params.clone(), index: None })?;
                    }
                }
            }
        }
        Ok(ids)
    }

    fn place_label(&self, to: &Place) -> String {
        match to {
            Place::Clips(v) => self.label(v),
            Place::Part(.., l) => l.clone(),
        }
    }

    fn place_span(&self, to: &Place) -> Option<[i64; 2]> {
        match to {
            Place::Clips(v) => self.span(v),
            Place::Part(a, b, _) => Some([*a, *b]),
        }
    }
}

/// "Warmer", "more contrast", "less saturated".
pub(super) fn color(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let change = names::color_change(p);
    if change.is_empty() || !names::fault(p) && p.has("title|titles|text|caption|captions|background|sound|audio|voice|music|look|style|mood|title color|font|filter|lut") || p.has("light leak|light rays|drop shadow|flash") {
        return Ok(None);
    }
    if p.has("pop") && (t.last.iter().chain(&t.focus.clips).any(|i| t.clip(*i).is_some_and(|c| is_text(&c))) || p.has("photo|photos|picture|sticker|logo")) {
        return Ok(None);
    }
    // "Bright music" was dealt with before. A plain "light" says nothing without a verb.
    if change.iter().all(|c| c.0 == "exposure") && !p.has("make|bit|too|more|less|exposure|brightness|brighter|darker|brighten|darken|lighter|increase|reduce|lighten|raise|lower|dim") {
        return Ok(None);
    }
    let to = need!(t.looks_go(p));
    let (mut looks, mut parts): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for (k, v) in &change {
        let up = *v > 0.0;
        match *k {
            "temperature" => looks.push(if up { "warmer" } else { "cooler" }.into()),
            "exposure" => looks.push(if up { "brighter" } else { "darker" }.into()),
            "tint" => looks.push(if up { "pinker" } else { "greener" }.into()),
            "saturation" | "vibrance" => looks.push(if up { "more colourful" } else { "less colourful" }.into()),
            k => parts.push(format!("{} the {k}", if up { "raise" } else { "lower" })),
        }
    }
    let detail: Vec<String> = change.iter().map(|(k, v)| if *k == "exposure" { format!("{k} {v:+.2}") } else { format!("{k} {v:+.0}") }).collect();
    let label = t.place_label(&to);
    use crate::planners::talk::list;
    let title = match (looks.is_empty(), parts.is_empty()) {
        (true, _) => capital(&format!("{} of {label}", list(&parts))),
        (_, true) => format!("Make {label} {}", list(&looks)),
        _ => format!("Make {label} {}, {}", list(&looks), list(&parts)),
    };
    t.d.step(title, format!("{}.", capital(&detail.join(", "))), 0.9).at = t.place_span(&to);
    let params: ParamMap = change.iter().map(|(k, v)| (k.to_string(), Param::from((*v * 100.0).round() / 100.0))).collect();
    let ids = t.put(&to, &[("color".into(), params)])?;
    t.done(&ids)
}

/// "Black and white except red", "make the sky bluer": a change of one colour only, or of all others.
pub(super) fn selective(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let grey = p.has("black and white|monochrome|grayscale|desaturate|gray");
    let but = p.find("except|except for|apart from|other than|only|keep");
    let parts: &[(&str, &str, &str, &str)] = &[
        ("sky", "bluer|blue|deeper|vivid|more color|richer", "#7aaee0", "sky"),
        ("grass|trees|leaves|forest|plants", "greener|green|vivid|more color|richer", "#6d9a48", "green"),
        ("sea|ocean|water|lake", "bluer|blue|vivid|more color|richer", "#4f93b5", "water"),
    ];
    if grey && let Some(r) = but {
        let rest = Phrase { toks: p.toks.iter().enumerate().filter(|(i, k)| *i >= r.end && !k.is("black|white|gray")).map(|k| k.1.clone()).collect(), inherited: false };
        let Some((name, hex, _)) = names::color(&rest) else { return Ok(None) };
        let to = need!(t.looks_go(p));
        t.d.step(format!("Make {} black and white except {name}", t.place_label(&to)), "Everything outside this range of colours loses its colour. Hue range and softness can be changed.", 0.8).at = t.place_span(&to);
        let ids = t.put(&to, &[("qualifier".into(), map([("target", hex.into()), ("invert", true.into()), ("saturation", (-100.0).into()), ("hue_range", 32.0.into())]))])?;
        return t.done(&ids);
    }
    let Some((_, _, hex, name)) = parts.iter().find(|x| p.has(x.0) && p.has(x.1)).filter(|_| p.has("make|more|turn|give|should|want") && !p.has("add|clip|shot|look like|title|text|background|music|screen")) else { return Ok(None) };
    let to = need!(t.looks_go(p));
    t.d.step(format!("Make the {name} stronger in {}", t.place_label(&to)), "Changes only this range of colours. Pick another colour in the effect when it misses.", 0.7).at = t.place_span(&to);
    let k = strength(p);
    let ids = t.put(&to, &[("qualifier".into(), map([("target", (*hex).into()), ("saturation", (35.0 * k).min(100.0).round().into()), ("exposure", (-0.15).into()), ("hue_range", 28.0.into())]))])?;
    t.done(&ids)
}

/// Things to hide that are not found by a filter alone.
pub(super) fn hide(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("hide|censor|cover|anonymize|obscure|blur|pixelate|mask") || p.has("title|titles|caption|captions|text|unblur") {
        return Ok(None);
    }
    for (words, name) in [("license plate|licence plate|number plate|plate|plates", "Number plates"), ("logo|logos|watermark|brand|sign", "Logos and signs")] {
        if p.has(words) {
            return Ok(say(format!("{name} are not found by themselves. Add the Mosaic effect to the clip, draw a mask over the place and track the mask.")));
        }
    }
    if p.has("face|faces|identity") && p.has("hide|censor|cover|anonymize|obscure") {
        return hide_face(t, p, p.has("pixelate|mosaic|censor"));
    }
    Ok(None)
}

/// Balances every shot, for "fix the colours" and "make it look better".
pub(super) fn correct(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let asked = p.has("color correct|color correction|fix the color|fix the colors|fix colors|auto color|balance the color|balance the colors|white balance|color balance|correct the colors|correct the color|correct colors|even out the color|even out the colors|fix the lighting|fix the exposure|auto enhance|enhance the video|enhance the picture|enhance the colors|make it look better|look better|look good|make it pretty|look professional|more professional|look nicer|improve the picture|improve the look|improve the colors|improve the video|better colors");
    if !asked || p.has("sound better|audio|voice") {
        return Ok(None);
    }
    let f = t.clips(p, Want::Picture);
    if let Some(m) = f.missing {
        return Ok(Some(Did::Say(m)));
    }
    let ids = if f.ids.is_empty() { t.main_ids() } else { t.picture_of(&f.ids) };
    let tone = |t: &Talk, id: Id| -> Option<Tone> {
        let c = t.clip(id)?;
        let Content::Media { media } = &c.content else { return None };
        let m = t.d.project.media(*media)?;
        crate::planners::look::shot_at(m, c.src_in + 0.1).filter(|s| s.brightness > 0.03).and_then(tone_of)
    };
    let tones: Vec<(Id, Tone)> = ids.iter().filter_map(|i| Some((*i, tone(t, *i)?))).collect();
    if tones.is_empty() {
        return Ok(say(if ids.is_empty() { "There is no picture on the timeline yet." } else { "The footage has not been analysed, so its colours are not known. Analyse it first, or ask for a look such as 'Make it warmer'." }));
    }
    let Some((color, colorful)) = goal(&tones.iter().map(|t| (t.1.color, t.1.colorful)).collect::<Vec<_>>()) else { return Ok(None) };
    // Half way to neutral grey takes out a cast without losing the mood.
    let grey = (color[0] + color[1] + color[2]) / 3.0;
    let light = grey.clamp(0.32, 0.55) / grey.max(0.01);
    let aim = Tone { color: color.map(|c| (c * 0.5 + grey * 0.5) * light), colorful };
    t.d.step(format!("Balance the colour of {}", t.label(&ids)), "Light and colour move toward a neutral middle, measured from each shot.", 0.78).at = t.span(&ids);
    let mut n = 0;
    for (id, tone) in &tones {
        for (kind, params) in transfer(*tone, aim, 0.7) {
            t.d.run(Command::AddEffect { target: Target::Clip { id: *id }, kind: kind.into(), params, index: None })?;
            n += 1;
        }
    }
    if n == 0 {
        t.d.plan.steps.pop();
        return Ok(say("The colours are balanced already."));
    }
    t.done(&ids)
}

/// "Give it a vintage look", "make it look cinematic", "teal and orange".
pub(super) fn look(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let word = p.has("look|looks|grade|grading|color grade|color grading|style|filter|lut|vibe|feel|aesthetic|tone|like a|like an|colors") || p.starts("make");
    if p.has("caption|captions|title|titles|text|music|song|sound|transition|transitions|trailer|documentary film|montage|sharper|blur|blurry") {
        return Ok(None);
    }
    let named = find_look(&p.toks.iter().filter(|k| k.kind == Kind::Word).map(|k| k.low.as_str()).collect::<Vec<_>>().join(" "), t.tools);
    let asked = p.has("color grade|color grading|grade|grading|look|filter|lut|color it|grade it");
    let (name, fx) = match named {
        Some(l) if word || p.has("teal and orange|noir|film look") => l,
        None if asked && p.has("add|apply|give|do|make|grade|color") && !p.has("like") => match find_look("cinematic", t.tools) {
            Some(l) => l,
            None => return Ok(None),
        },
        None if p.has("look like|looks like|feel like|look|filter") && p.has("like") => {
            return Ok(ask("Which look do you want?", &["Make it look cinematic", "Make it look vintage", "Make it black and white", "Make it look dreamy", "Make it look moody"]));
        }
        _ => return Ok(None),
    };
    let to = need!(t.looks_go(p));
    t.d.step(format!("Give {} the look '{name}'", t.place_label(&to)), if matches!(to, Place::Part(..)) { "On one adjustment clip, so it can be changed in one place." } else { "" }, 0.88).at = t.place_span(&to);
    let k = strength(p);
    let fx: Vec<(String, ParamMap)> = fx
        .into_iter()
        .map(|(kind, mut m)| {
            if k != 1.0 && kind == "color" {
                m.values_mut().filter(|v| matches!(v.value, Value::Num(_))).for_each(|v| v.value = Value::Num((v.value.num() * k.min(1.5)).clamp(-100.0, 100.0)));
            }
            (kind, m)
        })
        .collect();
    let ids = t.put(&to, &fx)?;
    t.done(&ids)
}

pub(super) fn effect(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let mut found = names::effects(p);
    if found.is_empty() || p.has("transition|transitions") {
        return Ok(None);
    }
    // Words that are also ordinary speech need a sign that an effect is meant.
    found.retain(|n| !matches!(n.kind, "color" | "match" | "tint" | "curves" | "wheels" | "repeat" | "echo" | "mirror" | "edges" | "wave" | "lut" | "threshold") || p.has("effect|filter|add|apply|sepia|night vision|duotone|curves|duo tone"));
    if p.has("title|titles|text|caption|captions") {
        found.retain(|n| matches!(n.kind, "glow" | "drop_shadow" | "outline" | "glitch" | "gaussian_blur" | "chromatic"));
    }
    if p.has("sound|audio|voice|music") {
        found.retain(|n| !matches!(n.kind, "echo" | "denoise" | "wave"));
    }
    if p.has("grade|grading|color correction") {
        found.retain(|n| n.kind != "color");
    }
    if p.has("shadows") && !p.has("drop shadow") {
        found.retain(|n| n.kind != "drop_shadow");
    }
    if found.is_empty() {
        return Ok(None);
    }
    put_effects(t, p, found)
}

/// "Add the drop shadow effect to this clip": the name of an effect is surer than anything else the words could mean.
pub(super) fn named(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let Some(e) = p.find("effect|effects|filter").filter(|_| p.has("add|apply|put|use|give|insert|try")) else { return Ok(None) };
    let before = |v: Vec<Named>| v.into_iter().find(|n| n.span.end == e.start || n.span.end == e.end);
    let rest = |n: &Named| Phrase { toks: p.toks.iter().enumerate().filter(|(i, _)| !n.span.contains(i) && *i != e.start).map(|t| t.1.clone()).collect(), inherited: p.inherited };
    let plain = |r: &Phrase| !r.has(REMOVE) && !r.has("title|titles|text|caption|captions|subtitles|transition|transitions|background|face|faces|license plate");
    let heard = |r: &Phrase| r.has("voice|sound|audio|music|speech|song|narration");
    let (picture, sound) = (before(names::effects(p)), before(names::sound_effects(p)));
    if let Some(n) = sound.filter(|n| plain(&rest(n)) && (picture.as_ref().is_none_or(|x| x.span.start > n.span.start) || heard(&rest(n)))) {
        return put_sound_effects(t, &rest(&n), vec![n]);
    }
    match picture {
        Some(n) if plain(&rest(&n)) => put_effects(t, &rest(&n), vec![n]),
        _ => Ok(None),
    }
}

fn put_effects(t: &mut Talk, p: &Phrase, found: Vec<Named>) -> Result<Option<Did>> {
    if p.has("face|faces") && found.iter().any(|n| matches!(n.kind, "gaussian_blur" | "pixelate")) {
        return hide_face(t, p, found[0].kind == "pixelate" || p.has("pixelate|mosaic|censor"));
    }
    let special = found.iter().any(|n| needs_clip(n.kind));
    let to = if special {
        let f = t.clips(p, Want::Picture);
        let every = p.has("video|film|footage|everything|whole|all") && f.ids.is_empty();
        let ids = if every { t.main_ids() } else { need!(t.settle(f)) };
        let v = t.picture_of(&ids);
        Place::Clips(if v.is_empty() { ids } else { v })
    } else {
        let to = need!(t.looks_go(p));
        // Strong effects on a whole film are rarely meant.
        match to {
            Place::Part(0, b, _) if b >= t.seq()?.duration() && !p.has("all|everything|whole|entire|film|movie|video|it|every|each|throughout") && matches!(registry::effect(found[0].kind).map(|d| d.category), Some("Distort" | "Stylise" | "Stylize")) && !matches!(found[0].kind, "film_grain" | "old_film" | "vhs") => {
                Place::Clips(t.here().into_iter().collect())
            }
            to => to,
        }
    };
    let mut fx: Vec<(String, ParamMap)> = vec![];
    for n in &found {
        let Some(d) = registry::effect(n.kind) else { continue };
        let mut params = names::tuned(d, p, n.params.clone());
        if let Some((_, c, _)) = names::color(p).filter(|_| d.param("color").is_some() && !params.contains_key("color") && !matches!(n.kind, "chroma_key")) {
            params.insert("color".into(), c.into());
        }
        fx.push((n.kind.to_string(), params));
    }
    let list = crate::planners::talk::list(&found.iter().map(|n| n.name.to_lowercase()).collect::<Vec<_>>());
    let about = registry::effect(found[0].kind).map_or("", |d| d.about);
    let behind = fx.iter().any(|f| f.0 == "remove_background" && f.1.get("output").is_some_and(|v| v.value.text() == "blur"));
    let title = match (&found[..], behind) {
        ([_], true) => format!("Blur the background of {}", t.place_label(&to)),
        ([n], false) if n.kind == "remove_background" => format!("Remove the background of {}", t.place_label(&to)),
        _ => format!("Add {list} to {}", t.place_label(&to)),
    };
    let about = if behind { "The subject stays sharp. Uses the local model when it is installed, and motion and colour when it is not." } else { about };
    t.d.step(title, about, 0.9).at = t.place_span(&to);
    let ids = t.put(&to, &fx)?;
    if found.iter().any(|n| n.kind == "remove_background") && ids.iter().any(|i| t.main_ids().contains(i)) && !behind {
        t.d.warn("Nothing is below this clip yet, so the background turns black. Put a picture or a colour on the track below.");
    }
    if found.iter().any(|n| n.kind == "stabilize") {
        t.d.warn("The movement is measured the first time the clip plays or is exported.");
    }
    t.done(&ids)
}

/// Blurs the largest face with a soft oval.
fn hide_face(t: &mut Talk, p: &Phrase, pixels: bool) -> Result<Option<Did>> {
    let ids = need!(t.picture_or(p));
    let around = p.has("except|except for|but|apart from|around|other than|everything else");
    let mut done = vec![];
    for id in ids {
        let Some(f) = t.face(id) else { continue };
        let title = if around { format!("{} everything but the face in {}", if pixels { "Pixelate" } else { "Blur" }, t.label(&[id])) } else { format!("Hide the face in {}", t.label(&[id])) };
        t.d.step(title, "A soft oval over the largest face.", 0.72).at = t.span(&[id]);
        let kind = if pixels { "pixelate" } else { "gaussian_blur" };
        let params = if pixels { map([("size", 34.0.into())]) } else { map([("radius", 45.0.into())]) };
        let mask = map([("center", Value::from([(f[0] + f[2] / 2.0) as f64, (f[1] + f[3] / 2.0) as f64])), ("size", Value::from([(f[2] * 1.35) as f64, (f[3] * 1.4) as f64])), ("feather", 24.0.into())]);
        let mask = t.d.run(Command::AddMask { clip: id, shape: MaskShape::Ellipse, params: mask, patch: MaskPatch { name: Some("Face".into()), cuts_layer: Some(false), invert: around.then_some(true), ..Default::default() } })?.first();
        if let Some(e) = t.add_effect(Target::Clip { id }, kind, params)? {
            t.d.run(Command::SetEffectMasks { effect: e, masks: vec![mask] })?;
        }
        done.push(id);
    }
    if done.is_empty() {
        return Ok(say("No face was found in this clip. Analyse the footage first, or add a blur with a mask."));
    }
    t.d.warn("The oval stays in place. Track it in the mask settings when the person moves.");
    t.done(&done)
}

pub(super) fn sound_effect(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let mut found: Vec<Named> = names::sound_effects(p);
    // "Slower without changing the pitch"
    if p.has("without|keep the pitch|same pitch|keep pitch|not change the pitch") && p.has("slow|slower|fast|faster|speed") {
        found.retain(|n| n.kind != "pitch");
    }
    let target = p.has("echo effect|motion trails") || p.has("picture|image|video|footage|grain|grainy|shot|clip") && p.has("noise|denoise|noisy") && !p.has("background|audio|sound|voice|hiss|wind|room|speech");
    if let Some(n) = room_echo(t, p)? {
        found.retain(|n| !matches!(n.kind, "delay" | "reverb" | "dereverb"));
        found.push(n);
    }
    if found.is_empty() || target {
        return Ok(None);
    }
    if p.has("enhance") && !p.has("voice|speech|audio|sound|dialogue|clearer") && found.iter().all(|n| n.kind == "voice") {
        return Ok(None);
    }
    put_sound_effects(t, p, found)
}

/// "Remove the echo" means the room in the recording, unless an effect made the echo.
fn room_echo(t: &Talk, p: &Phrase) -> Result<Option<Named>> {
    let less = p.has(REMOVE) || p.has("reduce|less|lower|tame|fix|clean|clean up|take out|too|too much|suppress");
    if !less || !p.has("echo|echoes|echoey|reverb|reverberation|dereverb") || p.has("add|effect|effects") {
        return Ok(None);
    }
    let made = t.seq()?.clips().any(|(_, c)| c.effects.iter().chain(&c.audio.effects).any(|e| matches!(e.kind.as_str(), "echo" | "delay" | "reverb")));
    if made && !p.has("room") {
        return Ok(None);
    }
    Ok(registry::audio_effect("dereverb").map(|d| Named { span: 0..0, kind: d.kind, name: d.name, params: ParamMap::new() }))
}

/// Clicks and pops are single moments, which no filter here finds.
pub(super) fn clicks(_: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.word("clicks|clicking|pops|crackle|crackles|crackling|plosives|thumps") || !p.has("remove|reduce|get rid of|fix|clean|less|filter|there are|delete") {
        return Ok(None);
    }
    Ok(ask("Single clicks and pops are not found by themselves. Mute them with two volume keyframes, or try one of these.", &["Reduce the background noise", "Cut the low frequencies of the voice"]))
}

fn put_sound_effects(t: &mut Talk, p: &Phrase, found: Vec<Named>) -> Result<Option<Did>> {
    let s = t.seq()?;
    if s.audible_tracks().all(|t| t.clips.is_empty()) {
        return Ok(say("There is no sound on the timeline yet."));
    }
    let f = t.clips(p, Want::Sound);
    if let Some(m) = f.missing {
        return Ok(Some(Did::Say(m)));
    }
    let mut ids = t.sound_of(&f.ids);
    if f.ids.is_empty() {
        // Voice treatment goes to clips where somebody talks, everything else to all but the music.
        let pick = |r: &dyn Fn(Role) -> bool| s.clips().filter(|(x, _)| x.kind == TrackKind::Audio).filter(|(x, c)| r(role(&t.d.project, x, c))).map(|(_, c)| c.id).collect::<Vec<_>>();
        ids = pick(&|r| r == Role::Voice);
        if ids.is_empty() {
            ids = pick(&|r| r != Role::Music && r != Role::Effect);
        }
        if ids.is_empty() {
            ids = pick(&|_| true);
        }
    }
    if ids.is_empty() {
        return Ok(say("That clip has no sound."));
    }
    let list = crate::planners::talk::list(&found.iter().map(|n| n.name.to_lowercase()).collect::<Vec<_>>());
    let act = if found.iter().all(|n| n.kind == "dereverb") { "Lower the room echo in".into() } else { format!("Add {list} to") };
    t.d.step(format!("{act} {}", if f.ids.is_empty() { format!("the sound of {}", plural(ids.len(), "clip", "clips")) } else { t.label(&f.ids) }), registry::audio_effect(found[0].kind).map_or("", |d| d.about), 0.88).at = t.span(&ids);
    for id in &ids {
        for n in &found {
            let params = registry::audio_effect(n.kind).map_or_else(ParamMap::new, |d| names::tuned(d, p, n.params.clone()));
            let old = t.clip(*id).and_then(|c| c.audio.effects.iter().find(|e| e.kind == n.kind).map(|e| e.id));
            match old {
                Some(e) => {
                    for (k, v) in params {
                        t.d.run(Command::SetParam { clip: *id, path: format!("audiofx.{e}.{k}"), value: v.value })?;
                    }
                }
                None => {
                    t.add_effect(Target::ClipAudio { id: *id }, n.kind, params)?;
                }
            }
        }
    }
    if t.d.last().commands.is_empty() {
        t.d.plan.steps.pop();
        return Ok(say(format!("{} is on these clips already.", capital(&list))));
    }
    t.done(&f.ids)
}

pub(super) fn loudness(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("loudness|normalize|lufs|master the audio|master the sound|mix the audio|mix the sound|even loudness|same volume|same loudness|consistent volume|level the audio|balance the audio|balance the sound|sound levels|audio levels|mix it") {
        return Ok(None);
    }
    let s = t.seq()?;
    if s.audible_tracks().all(|t| t.clips.is_empty()) {
        return Ok(say("There is no sound on the timeline yet."));
    }
    let target = p.number().map(|n| -n.abs()).filter(|n| (-40.0..=-5.0).contains(n)).unwrap_or(if p.has("tv|broadcast|television") { -23.0 } else if p.has("podcast|apple") { -16.0 } else { crate::planners::check::TARGET });
    set_loudness(t, target)?;
    t.done(&[])
}

/// Gain and a limiter on the whole mix.
pub(super) fn set_loudness(t: &mut Talk, target: f64) -> Result<()> {
    let s = t.seq()?;
    let now = crate::planners::listen::mix(&t.d.project, &s, t.tools).lufs;
    let gain = now.map_or(0.0, |l| ((target - l) * 10.0).round() / 10.0).clamp(-24.0, 24.0);
    t.d.step(format!("Set the loudness to {target:.0} LUFS"), now.map_or_else(|| "With a limiter against peaks.".into(), |l| format!("The film is about {l:.0} LUFS now. A limiter stops peaks.")), 0.87).at = Some([0, s.duration()]);
    for (kind, params) in [("loudness", map([("target", target.into()), ("gain", gain.into())])), ("limiter", map([("ceiling", (-1.0).into())]))] {
        match s.master.effects.iter().find(|e| e.kind == kind) {
            Some(e) => {
                for (k, v) in params {
                    t.d.run(Command::SetStripParam { target: Target::Master { id: s.id }, path: format!("fx.{}.{k}", e.id), value: v.value, frame: None, ease: None })?;
                }
            }
            None => {
                t.add_effect(Target::Master { id: s.id }, kind, params)?;
            }
        }
    }
    Ok(())
}

/// Backgrounds, shapes, particles and charts.
pub(super) fn generator(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let found = names::generators(p);
    let letterbox = p.has("letterbox|black bars|cinematic bars|cinema bars|movie bars|widescreen bars|film bars|cinemascope bars");
    let color = names::color(p);
    let plain = p.has("background") && color.is_some() && p.has("add|make|put|create|set");
    let countdown = p.has("countdown|count down|timer");
    if found.is_empty() && !letterbox && !plain && !countdown || p.has("sound|noise of|ambience") || !p.has("add|make|put|create|insert|draw|show|give|generate|overlay|with|place|start") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let u = titles::unit(&s.settings);
    let end = s.duration();
    let range = t.range(p, None);
    let picked = t.clips(p, Want::Picture);
    let behind = p.has("background|behind|below|under") && (plain || found.first().and_then(|f| registry::generator(f.kind)).is_some_and(|d| d.category == "Backgrounds"));
    let whole = letterbox || behind && end > 0 || p.has("whole|entire|everything|all|throughout|film|movie|video") || !countdown && end > 0 && matches!(found.first().map(|f| f.kind), Some("particles" | "waveform" | "progress"));
    let len = p.length(rate.fps()).map(|l| rate.frames(l).max(1));
    let counted = p.toks.iter().find_map(|k| match k.kind { Kind::Num(n) | Kind::Time(n) => Some(n), _ => None }).filter(|_| countdown).unwrap_or(if countdown { 5.0 } else { 0.0 });
    let (a, b) = range.unwrap_or_else(|| {
        if countdown {
            let a = t.point(p).unwrap_or(0);
            (a, a + rate.frames(counted).max(1))
        } else if let Some(at) = t.point(p).filter(|_| !picked.named && !letterbox) {
            let n = len.unwrap_or_else(|| rate.frames(5.0)).max(1);
            if at >= end && end > 0 { ((end - n).max(0), end) } else { (at, at + n) }
        } else if (picked.named || picked.selected) && !picked.ids.is_empty() {
            t.span(&picked.ids).map_or((0, end.max(1)), |s| (s[0], s[1]))
        } else if whole && end > 0 {
            (0, end)
        } else {
            let a = t.point(p).unwrap_or(t.focus.playhead);
            (a, a + len.unwrap_or_else(|| rate.frames(5.0)).max(1))
        }
    });
    let gen_clip = |kind: &str, name: &str, params: ParamMap, transform: ParamMap| NewClip { name: name.into(), duration: Some(b - a), params, transform, ..NewClip::new(Content::Generator { kind: kind.into() }, a) };
    let mut made = vec![];
    if letterbox {
        let shape = p.first(|k| if let Kind::Ratio(x, y) = k { Some(x / y) } else { None }).unwrap_or(2.39);
        let bar = ((h - w / shape) / 2.0).round();
        if bar < 2.0 {
            return Ok(say("The frame is already that wide, so there is no room for bars."));
        }
        t.d.step("Add cinema bars", format!("Black above and below, so the picture is {shape:.2} to 1."), 0.92).at = Some([a, b]);
        for (name, y) in [("Top bar", -1.0), ("Bottom bar", 1.0)] {
            let track = t.top_track(a, b, Some("Bars"))?;
            let clip = gen_clip("rectangle", name, map([("color", "#000000".into()), ("size", Value::from([w + 4.0, bar]))]), map([("position", Value::from([0.0, y * (h - bar) / 2.0]))]));
            made.push(t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first());
        }
        return t.done(&made);
    }
    if countdown {
        t.d.step(format!("Add a countdown from {counted:.0}"), format!("{} to {}.", place(rate, a), place(rate, b)), 0.92).at = Some([a, b]);
        let track = t.top_track(a, b, Some("Countdown"))?;
        let mut params = map([("from", counted.into()), ("to", 0.0.into()), ("size", (260.0 * u).round().into()), ("shadow_blur", (20.0 * u).round().into())]);
        params.insert("progress".into(), keyed([(0, 0.0.into(), Ease::Linear), (b - a, 1.0.into(), Ease::Linear)]));
        let id = t.d.run(Command::AddClip { track, clip: Box::new(gen_clip("counter", "Countdown", params, ParamMap::new())), placement: Placement::Overwrite })?.first();
        return t.done(&[id]);
    }
    let one = found.first().cloned().unwrap_or(Named { span: 0..0, kind: "solid", name: "Solid", params: ParamMap::new() });
    let Some(def) = registry::generator(one.kind) else { return Ok(None) };
    let mut params = one.params.clone();
    if let Some((_, c, _)) = &color {
        if def.param("color").is_some() {
            params.insert("color".into(), (*c).into());
        }
    }
    // Sizes in the registry are made for 1920 by 1080.
    for d in &def.params {
        if let registry::ParamKind::Point { default, .. } = &d.kind
            && d.key == "size"
            && !params.contains_key("size")
        {
            params.insert("size".into(), Value::from([(default[0] * u).round().min(w * 0.94), (default[1] * u).round().max(2.0)]).into());
        }
    }
    let mut transform = ParamMap::new();
    match one.kind {
        "progress" => {
            params.insert("progress".into(), keyed([(0, 0.0.into(), Ease::Linear), (b - a - 1, 1.0.into(), Ease::Linear)]));
            if !p.has("ring|center|middle") {
                params.insert("size".into(), Value::from([w, (h * 0.012).round().max(4.0)]).into());
                let y = h / 2.0 - (h * 0.006).round();
                transform.insert("position".into(), Value::from([0.0, if p.has("top") { -y } else { y }]).into());
            }
        }
        "counter" => {
            let to = p.number().unwrap_or(100.0);
            params.insert("to".into(), to.into());
            params.insert("size".into(), (200.0 * u).round().into());
            params.insert("progress".into(), keyed([(0, 0.0.into(), Ease::EaseOut), (((b - a) * 7 / 10).max(1), 1.0.into(), Ease::Linear)]));
        }
        "waveform" => {
            transform.insert("position".into(), Value::from([0.0, (h * 0.33).round()]).into());
        }
        "rectangle" | "ellipse" | "polygon" | "line" => {
            if let Some([w0, h0]) = params.get("size").map(|v| v.value.point()).filter(|_| p.has("square|circle") && one.kind != "line") {
                let k = w0.min(h0);
                params.insert("size".into(), Value::from([k, k]).into());
            }
        }
        _ => {}
    }
    let back = behind && end > 0 || plain;
    let name = if one.kind == "particles" { capital(&params.get("preset").map_or("Particles".into(), |v| v.value.text())) } else { def.name.to_string() };
    let about = if one.kind == "particles" { "Drawn fresh for every frame. Amount, size and wind can be changed." } else { def.about };
    t.d.step(format!("Add {}{}", name.to_lowercase(), if back { " behind the film" } else { "" }), format!("{about} {} to {}.", place(rate, a), place(rate, b)), 0.88).at = Some([a, b]);
    let track = if back {
        // A new lowest track, so that nothing is covered.
        t.d.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: Some("Background".into()), index: Some(0), role: Some(TrackRole::Picture) })?.first()
    } else {
        t.top_track(a, b, Some(&name))?
    };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(gen_clip(one.kind, &name, params, transform)), placement: Placement::Overwrite })?.first();
    if back && !t.main().is_empty() {
        t.d.warn("The background shows where the clips above leave space. Make a clip smaller or remove its background to see it.");
    }
    t.done(&[id])
}

/// "Make the title bounce in", "slide the photo in from the left".
pub(super) fn motion(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let asked = p.has("animation|animate|animated|slide|slides|fly|pop|bounce|bouncing|bouncy|spin|spinning|float|floating|pulse|pulsing|swing|wiggle|wobble|drop in|motion preset|movement|sway|breathe|heartbeat|rotate in|grow in|scale in|shrink out") && !p.has("transition|transitions|background|gradient|to the beat");
    if !asked {
        return Ok(None);
    }
    // "Pulse the video to the music": the music only gives the time.
    let object = p.find("to the music|with the music|on the beat|to the song|with the song|to the rhythm|with the beat").map(|r| Phrase { toks: p.toks[..r.start].to_vec(), inherited: p.inherited });
    let beats = object.is_some();
    let f = t.clips(object.as_ref().unwrap_or(p), Want::Picture);
    let ids = if f.ids.is_empty() && f.missing.is_none() && beats && p.has("video|film|footage|everything|picture") { t.main_ids() } else { need!(t.settle(f)) };
    let ids = { let v = t.picture_of(&ids); if v.is_empty() { ids } else { v } };
    if beats && names::motion(p).is_some_and(|m| matches!(m.0, "pulse" | "swing" | "bounce" | "float")) {
        return pulse(t, &ids);
    }
    // Text has its own animations, by letter, word or line.
    if ids.iter().all(|i| t.clip(*i).is_some_and(|c| is_text(&c)))
        && let Some(a) = super::film::text_animation(p)
    {
        t.d.step(format!("Animate {} with {}", t.label(&ids), a.replace('_', " ")), "", 0.9).at = t.span(&ids);
        for id in &ids {
            let key = if p.has("out|away|disappear|leave|exit|at the end") && !p.has("in") { "content.anim_out" } else { "content.anim_in" };
            t.d.run(Command::SetParam { clip: *id, path: key.into(), value: a.into() })?;
        }
        return t.done(&ids);
    }
    let kind = names::motion(p).map(|m| m.0);
    if let Some(set) = presets() {
        let words: Vec<&str> = p.toks.iter().filter(|k| k.kind == Kind::Word && !k.is("make|the|clip|title|it|this|animation|animate|add|with|a|to|photo|picture")).map(|k| k.low.as_str()).collect();
        for (id, name) in t.tools.find("motion", &words.join(" ")).into_iter().take(3) {
            let fits: Vec<Id> = ids.iter().copied().filter(|c| (set.motion)(&id, &t.d.project, *c).is_some_and(|v| !v.is_empty())).collect();
            if fits.is_empty() {
                continue;
            }
            t.d.step(format!("Animate {} with '{name}'", t.label(&fits)), "Keyframes you can move and change.", 0.86).at = t.span(&fits);
            for clip in fits {
                // Made anew for each clip, because the ids of new effects depend on what was added before.
                for c in (set.motion)(&id, &t.d.project, clip).unwrap_or_default() {
                    t.d.run(c)?;
                }
            }
            return t.done(&ids);
        }
    }
    let Some(kind) = kind else {
        return Ok(ask("Which movement do you want?", &["Make this clip slide in from the left", "Make this clip pop in", "Make this clip float", "Zoom in slowly on this clip"]));
    };
    let s = t.seq()?;
    let (w, h, fps) = (s.settings.width as f64, s.settings.height as f64, s.settings.rate.fps());
    t.d.step(format!("Animate {}: {}", t.label(&ids), kind.replace('_', " ")), "Keyframes you can move and change.", 0.85).at = t.span(&ids);
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        let n = c.duration;
        let home = c.transform.get("position").map_or([0.0; 2], |v| v.value.point());
        let size = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
        let turn = c.transform.get("rotation").map_or(0.0, |v| v.value.num());
        let q = ((p.length(fps).unwrap_or(0.6) * fps) as i64).clamp(1, (n / 2).max(1));
        let last = (n - 1).max(1);
        let from = |x: f64, y: f64| Value::from([home[0] + x, home[1] + y]);
        let sized = |k: f64| Value::from([size[0] * k, size[1] * k]);
        let cycle = |period: f64, f: &dyn Fn(f64) -> Value| -> Vec<(i64, Value, Ease)> {
            let step = ((period * fps / 2.0) as i64).max(1);
            (0..=(last / step).min(400)).map(|i| (i * step, f(if i % 2 == 0 { 0.0 } else { 1.0 }), Ease::EaseInOut)).collect()
        };
        type Keys = Vec<(i64, Value, Ease)>;
        let sets: Vec<(&str, Keys)> = match kind {
            "slide_left" => vec![("position", vec![(0, from(-w, 0.0), Ease::EaseOut), (q, from(0.0, 0.0), Ease::Linear)])],
            "slide_right" => vec![("position", vec![(0, from(w, 0.0), Ease::EaseOut), (q, from(0.0, 0.0), Ease::Linear)])],
            "slide_up" => vec![("position", vec![(0, from(0.0, h), Ease::EaseOut), (q, from(0.0, 0.0), Ease::Linear)])],
            "slide_down" => vec![("position", vec![(0, from(0.0, -h), Ease::EaseOut), (q, from(0.0, 0.0), Ease::Linear)])],
            "slide_out" => vec![("position", vec![(last - q, from(0.0, 0.0), Ease::EaseIn), (last, from(if p.has("left") { -w } else { w }, 0.0), Ease::Linear)])],
            "pop" => vec![("scale", vec![(0, sized(0.0), Ease::EaseOut), (q * 7 / 10, sized(1.08), Ease::EaseInOut), (q, sized(1.0), Ease::Linear)])],
            "pop_out" => vec![("scale", vec![(last - q, sized(1.0), Ease::EaseIn), (last, sized(0.0), Ease::Linear)])],
            "bounce" => vec![("position", vec![(0, from(0.0, -h), Ease::EaseIn), (q / 2, from(0.0, 0.0), Ease::EaseOut), (q * 7 / 10, from(0.0, -h * 0.08), Ease::EaseIn), (q * 17 / 20, from(0.0, 0.0), Ease::EaseOut), (q * 19 / 20, from(0.0, -h * 0.02), Ease::EaseIn), (q, from(0.0, 0.0), Ease::Linear)])],
            "spin" => vec![("rotation", vec![(0, (turn - 360.0).into(), Ease::EaseOut), (q, turn.into(), Ease::Linear)]), ("scale", vec![(0, sized(0.2), Ease::EaseOut), (q, sized(1.0), Ease::Linear)])],
            "float" => vec![("position", cycle(4.0, &|x| from(0.0, h * 0.012 * (1.0 - 2.0 * x))))],
            "pulse" => vec![("scale", cycle(1.0, &|x| sized(1.0 + 0.05 * x)))],
            _ => vec![("rotation", cycle(1.2, &|x| (turn + 2.5 * (1.0 - 2.0 * x)).into()))],
        };
        for (path, keys) in sets {
            let path = format!("transform.{path}");
            t.d.run(Command::ClearKeys { clip: *id, path: path.clone() })?;
            for k in keyed(keys).keys {
                t.d.run(Command::SetKey { clip: *id, path: path.clone(), frame: k.t, value: k.v, ease: Some(k.ease) })?;
            }
        }
        // Edges would show when a filled frame sways.
        if matches!(kind, "swing" | "float") && !is_text(&c) && size == [100.0; 2] && !is_still(&t.d.project, &c) {
            t.d.run(Command::SetParam { clip: *id, path: "transform.scale".into(), value: Value::from([106.0, 106.0]) })?;
        }
    }
    t.done(&ids)
}

/// A small push on every beat of the music.
fn pulse(t: &mut Talk, ids: &[Id]) -> Result<Option<Did>> {
    let s = t.seq()?;
    let rate = s.settings.rate;
    let Some(g) = crate::planners::listen::timeline_grid(&t.d.project, &s, t.tools) else { return Ok(say("There is no music on this timeline, so there is no beat to follow.")) };
    let (up, down) = (rate.frames(0.06).max(1), rate.frames(0.28).max(2));
    let mut n = 0;
    t.d.step(format!("Pulse {} on the beat", t.label(ids)), "Grows by 5% on each beat and falls back. Keyframes you can move and change.", 0.85).at = t.span(ids);
    for id in ids {
        let Some(c) = t.clip(*id) else { continue };
        let size = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
        let full = Value::from(size.map(|v| v * 1.05));
        let mut keys: Vec<(i64, Value, Ease)> = vec![];
        for b in g.beats.iter().map(|b| rate.frames(*b)).filter(|b| *b >= c.start && *b + down < c.end()) {
            let at = b - c.start;
            // Fast music leaves no room to fall back on every beat.
            if keys.last().is_some_and(|k| k.0 >= at - up) {
                continue;
            }
            if at >= up {
                keys.push((at - up, size.into(), Ease::EaseIn));
            }
            keys.push((at, full.clone(), Ease::EaseOut));
            keys.push((at + down, size.into(), Ease::Linear));
            n += 1;
            if n >= 1500 {
                break;
            }
        }
        if keys.is_empty() {
            continue;
        }
        t.d.run(Command::ClearKeys { clip: *id, path: "transform.scale".into() })?;
        for k in keys {
            t.d.run(Command::SetKey { clip: *id, path: "transform.scale".into(), frame: k.0, value: k.1, ease: Some(k.2) })?;
        }
    }
    if n == 0 {
        t.d.plan.steps.pop();
        return Ok(say("No beat of the music falls on these clips."));
    }
    t.done(ids)
}

/// One sound from the library: "add a whoosh at 0:05".
pub(super) fn library_sound(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("add|put|insert|place|play|use|with") || p.has("music|song|title|caption|captions|sound design|transition|voiceover") {
        return Ok(None);
    }
    let words: Vec<&str> = p
        .toks
        .iter()
        .filter(|k| k.kind == Kind::Word && !k.is("add|put|insert|place|play|use|with|a|an|the|some|sound|sounds|effect|effects|of|at|here|on|in|to|for|when|start|end|beginning|clip|shot|every|all|cut|cuts|and|now|playhead|this|my|seconds|from|between|under|over|noise|video|film|movie|whole|entire|background|quiet|quietly|soft|softly|throughout|everywhere|loud|loop|give|me"))
        .map(|k| k.low.as_str())
        .collect();
    if words.is_empty() {
        return Ok(if p.has("sound|sound effect|sound effects") { ask("Which sound do you want?", &["Add a whoosh here", "Add a low boom here", "Add sound design"]) } else { None });
    }
    let mut shelf = Shelf::new(t.tools);
    let Some(sfx) = shelf.get(&words.join(" "), 0).or_else(|| words.iter().find_map(|w| shelf.get(w, 0))) else {
        return Ok(if p.has("sound|sound effect|sounds") { say(format!("There is no sound '{}' in the library. Import a file, or look through the sounds in the library.", words.join(" "))) } else { None });
    };
    let s = t.seq()?;
    let rate = s.settings.rate;
    let end = s.duration();
    let long = sfx.item.info.duration > 7.0;
    // "Under the second clip", "over the title".
    let over = p.find("under|over|on|during|for|to|behind|below").and_then(|r| {
        let f = t.clips(&Phrase { toks: p.toks[r.start..].to_vec(), inherited: false }, Want::Picture);
        if f.named { t.span(&f.ids) } else { None }
    });
    let between = p.has("between") && p.word("clips|shots|scenes|cuts") && !p.toks.iter().any(|k| matches!(k.kind, Kind::Ordinal(_) | Kind::Num(_)) || k.low == "last");
    let mut at: Vec<i64> = if between || p.has("every cut|each cut|all cuts|every clip|each clip|between all") { t.main().iter().skip(1).map(|c| c.start).collect() } else { vec![t.point(p).or(over.map(|o| o[0])).unwrap_or(t.focus.playhead)] };
    at.truncate(200);
    let bed = long && at.len() == 1 && end > 0 && over.is_none() && t.point(p).is_none() && p.has("background|whole|entire|throughout|everywhere|under the film|under the video|under everything|all the time");
    let range = t.range(p, None).or(over.filter(|_| long && at.len() == 1).map(|o| (o[0], o[1]))).or(bed.then_some((0, end)));
    t.d.step(format!("Add '{}' {}", sfx.name, if at.len() == 1 { format!("at {}", place(rate, range.map_or(at[0], |r| r.0))) } else { format!("at {} cuts", at.len()) }), if long { "" } else { "Its strongest moment lands on the exact frame." }, 0.9);
    let media = t.d.add_media(&sfx.item, None)?;
    let mut made = vec![];
    let whole = ((sfx.item.info.duration * rate.fps()) as i64).max(1);
    if let Some((a, b)) = range.filter(|_| long) {
        // A bed is repeated until it is long enough.
        at = (0..((b - a).max(1) + whole - 1) / whole).take(500).map(|k| a + k * whole).collect();
    }
    for f in at {
        let hit = rate.frames(sfx.hit);
        let start = if long { f } else { range.map_or(f - hit, |r| r.0) }.max(0);
        let n = range.map_or(if long && end > start { whole.min(end - start) } else { whole }, |r| whole.min(r.1 - start)).max(1);
        let track = t.sound_track(start, start + n, "Effects")?;
        let clip = NewClip { name: sfx.name.clone(), duration: Some(n), ..NewClip::new(Content::Media { media }, start) };
        let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        t.d.run(Command::SetParam { clip: id, path: "audio.volume".into(), value: Value::Num(if long { -18.0 } else { -8.0 }) })?;
        made.push(id);
    }
    t.d.last().at = t.span(&made);
    t.done(&made)
}
