//! Cutting, moving, speed, sound levels and everything else that changes clips in time.

use super::names::strength;
use super::scope::{Did, Found, Talk, Want, is_still};
use super::words::{Kind, Phrase};
use crate::Result;
use crate::planners::footage::name_words;
use crate::planners::kit::{clock, keyed, place, plural};
use crate::planners::listen::{Role, role};
use crate::planners::rough::ramp;
use crate::planners::talk::move_span;
use crate::planners::text::{shorten, stem};
use vv_core::edit::{ClipPatch, Edge, NewClip, Target};
use vv_core::*;
use vv_library::arrange;

pub(super) type Rule = fn(&mut Talk, &Phrase) -> Result<Option<Did>>;

pub(super) fn ask(text: impl Into<String>, options: &[&str]) -> Option<Did> {
    Some(Did::Ask(text.into(), options.iter().map(|o| o.to_string()).collect()))
}

pub(super) fn say(text: impl Into<String>) -> Option<Did> {
    Some(Did::Say(text.into()))
}

impl Talk<'_> {
    /// Clips for an edit of single clips: named, chosen or under the playhead.
    pub fn need(&self, p: &Phrase, want: Want) -> std::result::Result<Vec<Id>, Did> {
        let f = self.clips(p, want);
        self.settle(f)
    }

    pub fn settle(&self, f: Found) -> std::result::Result<Vec<Id>, Did> {
        if let Some(m) = f.missing {
            return Err(Did::Say(m));
        }
        if !f.ids.is_empty() {
            return Ok(f.ids);
        }
        self.here().map(|h| vec![h]).ok_or_else(|| Did::Say("There is nothing on the timeline yet. Add some clips first.".into()))
    }

    /// "'beach.mp4'" or "3 clips".
    pub fn label(&self, ids: &[Id]) -> String {
        match &self.leaders(ids)[..] {
            [one] => self.clip(*one).map_or_else(|| "the clip".into(), |c| {
                let text = c.params.get("text").map(|t| t.value.text()).filter(|t| !t.trim().is_empty());
                format!("'{}'", shorten(&text.unwrap_or_else(|| if c.name.is_empty() { "clip".into() } else { c.name.clone() }), 32))
            }),
            v if v.iter().all(|i| self.clip(*i).is_some_and(|c| super::scope::is_text(&c))) => plural(v.len(), "title", "titles"),
            v => plural(v.len(), "clip", "clips"),
        }
    }

    pub fn span(&self, ids: &[Id]) -> Option<[i64; 2]> {
        let v: Vec<_> = ids.iter().filter_map(|i| self.clip(*i)).collect();
        Some([v.iter().map(|c| c.start).min()?, v.iter().map(|c| c.end()).max()?])
    }

    /// Leaves out the partner of a clip when both were named.
    pub fn leaders(&self, ids: &[Id]) -> Vec<Id> {
        let mut links = std::collections::HashSet::new();
        ids.iter().copied().filter(|i| self.clip(*i).is_some_and(|c| c.link.is_none_or(|l| links.insert(l)))).collect()
    }

    fn on_main(&self, id: Id) -> bool {
        self.main().iter().any(|c| c.id == id)
    }

    pub fn done(&mut self, ids: &[Id]) -> Result<Option<Did>> {
        self.last = ids.to_vec();
        Ok(Some(Did::Edit))
    }
}

macro_rules! need {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(d) => return Ok(Some(d)),
        }
    };
}
pub(super) use need;

pub(super) fn split(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let halves = p.has("in half|in two|into two|in the middle");
    let parts = p.find("into|in").and_then(|r| p.toks.get(r.end)).and_then(|t| if let Kind::Num(n) = t.kind { Some(n as i64) } else { None }).filter(|n| (2..=200).contains(n) && p.has("parts|pieces|clips|equal"));
    let every = p.find("every").and_then(|r| p.toks.get(r.end)).and_then(|k| super::words::length(k.kind, t.fps()));
    let cut_here = p.has("cut") && (p.has("cut here|cut at|cut it here|make a cut|add a cut|cut this clip at|cut the clip at|cut the clip here|cut this clip here|cut everything at|cut at the playhead|cut right before|cut right after|cut just before|cut just after|cut directly before|cut directly after") || halves || parts.is_some() || every.is_some());
    if !(p.has("split|slice|divide|chop|razor|blade|separate the clip") && !p.has("split screen|detach|audio") || cut_here) || p.has("from|out|transition") && !p.has("at|here") {
        return Ok(None);
    }
    let s = t.seq()?;
    if s.clips().next().is_none() {
        return Ok(say("There is nothing to cut on the timeline yet."));
    }
    let f = t.clips(p, Want::Any);
    let at = t.point(p);
    if let Some(step) = every {
        let n = t.rate().frames(step).max(1);
        let ids = if f.ids.is_empty() { t.main_ids() } else { f.ids.clone() };
        let mut frames: Vec<i64> = ids.iter().filter_map(|i| t.clip(*i)).map(|c| (c.start, c.end())).flat_map(|(a, b)| (1..500).map(move |k| a + k * n).take_while(move |x| *x < b)).collect();
        frames.sort_unstable();
        frames.dedup();
        if frames.is_empty() {
            return Ok(say("The clip is shorter than that already."));
        }
        t.d.step(format!("Cut every {}", clock(step)), format!("{} new cuts.", frames.len()), 0.95).required = true;
        for x in frames.iter().rev() {
            t.d.run(Command::Split { sequence: s.id, frame: *x, ids: vec![] })?;
        }
        return t.done(&ids);
    }
    if halves || parts.is_some() {
        let ids = need!(t.settle(f));
        let n = parts.unwrap_or(2);
        let mut pieces = vec![];
        for id in t.leaders(&ids) {
            let Some(c) = t.clip(id).filter(|c| c.duration >= n) else { continue };
            // Of two halves the new one is the second, which is what a later part of the request may name.
            if n > 2 {
                pieces.push(id);
            }
            t.d.step(format!("Cut {} into {}", t.label(&[id]), plural(n as usize, "part", "equal parts")), "Nothing is removed.", 0.95).at = Some([c.start, c.end()]);
            for k in (1..n).rev() {
                pieces.extend(t.d.run(Command::Split { sequence: s.id, frame: c.start + c.duration * k / n, ids: vec![id] })?.created);
            }
        }
        return t.done(if pieces.is_empty() { &ids } else { &pieces });
    }
    let frame = at.unwrap_or(t.focus.playhead);
    let ids: Vec<Id> = f.ids.iter().copied().filter(|i| t.clip(*i).is_some_and(|c| c.start < frame && c.end() > frame)).collect();
    if ids.is_empty() && p.has("before|after") && t.main().iter().any(|c| c.start == frame || c.end() == frame) {
        return Ok(say(format!("There is a cut at {} already.", place(t.rate(), frame))));
    }
    let under: Vec<Id> = s.tracks.iter().filter(|x| !x.locked).filter_map(|x| x.clip_at(frame)).filter(|c| c.start < frame).map(|c| c.id).collect();
    if under.is_empty() {
        return Ok(say(format!("There is no clip to cut at {}. Move the playhead over a clip or say a time.", place(t.rate(), frame))));
    }
    t.d.step(format!("Cut at {}", place(t.rate(), frame)), if ids.is_empty() { "Cuts every clip under this point." } else { "Only the named clip is cut." }, 0.97).at = Some([frame, frame + 1]);
    let made = t.d.run(Command::Split { sequence: s.id, frame, ids })?.created;
    t.done(&made)
}

pub(super) fn trim(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let fps = t.fps();
    let rate = t.rate();
    let len = p.length(fps);
    let verb = p.has("trim|shorten|lengthen|extend|shorter|longer|crop the end|crop the start|cut down|trimmed|chop off|cut off|shave");
    let to_length = len.is_some() && p.has("seconds long|long|last|length|duration|to") && p.has("make|set|trim|shorten|change|extend|let|should|cut");
    // "Make the photo 8 seconds"
    let bare = p.has("make|set|let") && p.toks.last().is_some_and(|k| super::words::length(k.kind, fps).is_some()) && !p.has("longer|shorter|later|earlier|faster|slower|wait|before|after|at|for|in|of|every") && {
        let f = t.clips(p, Want::Any);
        f.named || f.selected
    };
    let to_length = to_length || bare;
    // "Trim it to the first 10 seconds" keeps them.
    let kept = p.find("to the first|to the last|to its first|to its last").and_then(|r| p.toks.get(r.end)).and_then(|k| super::words::length(k.kind, fps));
    // "Make the title last until 0:10"
    let until = p.find("until|till").or_else(|| p.find("to").filter(|_| p.has("extend|lengthen|end|ends|last|lasts|stretch"))).and_then(|r| p.toks.get(r.end)).and_then(|k| if let Kind::Clock(s) = k.kind { Some(rate.frames(s)) } else { None }).filter(|_| verb || p.has("last|lasts|stay|stays|keep|hold|end|ends|show|stretch|make"));
    let first = p.toks.iter().enumerate().any(|(i, k)| (matches!(k.kind, Kind::Ordinal(1)) || k.low == "last") && p.toks.get(i + 1).is_some_and(|n| super::words::length(n.kind, fps).is_some()));
    let of_clip = p.has("cut|remove|delete|drop|take") && len.is_some() && (p.has("both ends|both sides|either end|each end|each side|either side") || p.has("clip|shot|scene|interview") && (first || p.has("from the start|from the end|off the start|off the end|from the beginning|off the beginning|off")));
    let playhead = p.has("trim to the playhead|trim to playhead|trim to here|trim start to|trim end to|trim the start to|trim the end to|trim the start here|trim the end here|trim before|trim after");
    if !(verb || to_length || of_clip || playhead || until.is_some()) || p.has("transition|title|text|caption|captions|film|movie|sequence|silence|silences|pause|pauses|fade|music|song|video") && !p.has("clip|shot|scene|title|text|music|song") {
        return Ok(None);
    }
    if p.has("transition|transitions|fade|silence|silences|speed|speed up|slow down|faster|slower|quicker") {
        return Ok(None);
    }
    // "Make the film shorter" is another job.
    if p.has("film|movie|whole video|entire video|the video|sequence|my video") && !p.has("clip|shot|scene") {
        return Ok(None);
    }
    let ids = need!(t.need(p, Want::Any));
    let ids = t.leaders(&ids);
    let end = p.has("end|ending|tail|back|last|longer|extend|lengthen") || !p.has("start|beginning|front|head|first|before");
    // The place of "to" tells a target from an amount.
    let target = p.find("to").and_then(|r| p.toks.get(r.end)).and_then(|k| super::words::length(k.kind, fps)).or_else(|| if bare || p.has("long|last|length|duration") && !p.has("longer|by") { len } else { None });
    let target = target.or(kept);
    let both = target.is_none() && p.has("both ends|both sides|either end|each end|each side|either side");
    if playhead || p.has("to the playhead|to here|here|playhead") && len.is_none() {
        let f = t.focus.playhead;
        let start = p.has("start|beginning|front|before");
        for id in &ids {
            let Some(c) = t.clip(*id).filter(|c| c.start < f && c.end() > f) else {
                return Ok(say("The playhead is not over this clip. Move it to where the clip should start or end."));
            };
            t.d.step(format!("Trim the {} of {} to {}", if start { "start" } else { "end" }, t.label(&[*id]), place(rate, f)), "The space closes.", 0.95).at = Some([c.start, c.end()]);
            t.d.run(Command::Trim { id: *id, edge: if start { Edge::Start } else { Edge::End }, to: f, ripple: true, linked: true })?;
        }
        return t.done(&ids);
    }
    if let Some(f) = until {
        for id in &ids {
            let Some(c) = t.clip(*id) else { continue };
            if f <= c.start {
                return Ok(say(format!("{} starts at {}, so it cannot end before that.", t.label(&[*id]), place(rate, c.start))));
            }
            let ripple = t.on_main(*id);
            t.d.step(format!("Show {} until {}", t.label(&[*id]), place(rate, f)), if ripple { "Clips after it move along." } else { "Other clips stay where they are." }, 0.92).at = Some([c.start, f]);
            t.d.run(Command::Trim { id: *id, edge: Edge::End, to: f, ripple, linked: true })?;
            if let Some(now) = t.clip(*id).filter(|n| n.end() < f) {
                t.d.warn(format!("It ends at {} already, because there is no more footage or another clip starts there.", place(rate, now.end())));
            }
        }
        return t.done(&ids);
    }
    let Some(amount) = target.or(len) else {
        if p.has("shorter|shorten|longer|extend|lengthen|trim") {
            let grow = p.has("longer|extend|lengthen");
            for id in ids.iter().rev() {
                let Some(c) = t.clip(*id) else { continue };
                let by = ((c.duration as f64 * if strength(p) < 1.0 { 0.12 } else { 0.25 * strength(p).min(1.6) }).round() as i64).max(1);
                t.d.step(format!("Make {} {} {}", t.label(&[*id]), clock(rate.seconds(by)), if grow { "longer" } else { "shorter" }), "Say a length to be exact.", 0.6).at = Some([c.start, c.end()]);
                t.d.run(Command::Trim { id: *id, edge: Edge::End, to: c.end() + if grow { by } else { -by }, ripple: t.on_main(*id), linked: true })?;
            }
            return t.done(&ids);
        }
        return Ok(None);
    };
    let n = rate.frames(amount).max(1);
    let grow = p.has("longer|extend|lengthen") && target.is_none();
    // Later clips first, because the earlier ones move them.
    let mut ordered: Vec<_> = ids.iter().filter_map(|i| t.clip(*i)).collect();
    ordered.sort_by_key(|c| std::cmp::Reverse(c.start));
    for c in ordered {
        let by = match target {
            Some(_) => c.duration - n,
            None if grow => -n,
            None => n,
        };
        if by == 0 {
            continue;
        }
        if by * if both { 2 } else { 1 } >= c.duration {
            return Ok(say(format!("{} is only {} long, so that much cannot be cut from it.", t.label(&[c.id]), clock(rate.seconds(c.duration)))));
        }
        let start = !end && target.is_none();
        let title = match target {
            Some(_) => format!("Make {} {} long", t.label(&[c.id]), clock(amount)),
            None if grow => format!("Make {} {} longer", t.label(&[c.id]), clock(amount)),
            None => format!("Trim {} from {} of {}", clock(amount), if both { "both ends" } else if start { "the start" } else { "the end" }, t.label(&[c.id])),
        };
        let ripple = t.on_main(c.id) || c.link.is_some();
        t.d.step(title, if ripple { "Clips after it move along." } else { "Other clips stay where they are." }, 0.93).at = Some([c.start, c.end()]);
        if both && by > 0 {
            t.d.run(Command::Trim { id: c.id, edge: Edge::Start, to: c.start + by, ripple, linked: true })?;
        }
        let c = t.clip(c.id).unwrap_or(c);
        let front = start && !both || kept.is_some() && p.has("to the last|to its last");
        let (edge, to) = if front { (Edge::Start, c.start + by) } else { (Edge::End, c.end() - by) };
        t.d.run(Command::Trim { id: c.id, edge, to, ripple, linked: true })?;
        if by < 0
            && let Some(now) = t.clip(c.id)
            && now.duration < c.duration - by
        {
            let short = now.duration;
            t.d.warn(format!("The footage of {} ends sooner, so the clip is {} long now.", t.label(&[c.id]), clock(rate.seconds(short))));
        }
    }
    t.done(&ids)
}

pub(super) fn delete(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("delete|remove|erase|cut|cut out|get rid of|drop|take out|clear|discard|lose|throw away|ditch") || p.has("cut to|clean cut|cut together") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    if p.has("everything|entire timeline|whole timeline|all clips|the timeline") && !p.has("after|before|from|until|between|except") {
        if s.clips().next().is_none() {
            return Ok(say("The timeline is already empty."));
        }
        let ids: Vec<Id> = s.clips().filter(|(t, _)| !t.locked).map(|(_, c)| c.id).collect();
        t.d.step("Clear the timeline", format!("{}. Your files stay in the browser.", plural(ids.len(), "clip is removed", "clips are removed")), 0.8);
        t.d.run(Command::RemoveClips { ids, ripple: false, linked: true })?;
        return t.done(&[]);
    }
    let f = t.clips(p, Want::Any);
    if let Some(m) = f.missing {
        return Ok(Some(Did::Say(m)));
    }
    let clip_words = p.has("clip|clips|shot|shots|scene|scenes");
    let inside = f.named && f.ids.len() == 1 && !p.has("title|text|music|caption");
    let within = if inside { t.span(&f.ids).map(|s| (s[0], s[1])) } else { None };
    // "after the second clip" names the clip only as a place.
    let around = p.has("after|before|until");
    let part = around && p.has("everything|all|anything|the part|parts|the rest|rest|footage|stuff");
    // "The clip before the interview" is one clip, not all that comes before.
    let beside = around && !part && f.named && p.has(super::scope::BESIDE);
    let span = if beside { None } else { t.range(p, if around { None } else { within }) };
    if part && span.is_none() {
        return Ok(say(format!("There is nothing {} that.", if p.has("after") { "after" } else { "before" })));
    }
    if let Some((a, b)) = span {
        let whole = f.named && !inside && f.ids.len() > 1 && !around && !p.has("everything|all");
        if !whole {
            let kinds = p.has("music|song|caption|captions|title|titles|text");
            if kinds && f.named {
                let tracks: Vec<Id> = {
                    let s = t.seq()?;
                    let mut v: Vec<Id> = s.clips().filter(|(_, c)| f.ids.contains(&c.id)).map(|(t, _)| t.id).collect();
                    v.dedup();
                    v
                };
                t.d.step(format!("Clear {} to {}", place(rate, a), place(rate, b)), "Only on this track. The space stays open.", 0.88).at = Some([a, b]);
                t.d.run(Command::Lift { sequence: s.id, from: a, to: b, tracks })?;
                return t.done(&[]);
            }
            if b <= a || a >= s.duration() {
                return Ok(say(format!("The film ends at {}, so there is nothing to cut there.", place(rate, s.duration()))));
            }
            if a <= 0 && b >= s.duration() && !p.has("everything|all") {
                return Ok(ask("That would remove the whole film. Is this what you want?", &["Delete everything", "Remove the first 5 seconds"]));
            }
            t.d.step(format!("Remove {} to {}", place(rate, a), place(rate, b)), format!("Takes out {} on all tracks and closes the space.", clock(rate.seconds(b - a))), 0.93).at = Some([a, b]);
            t.d.run(Command::Extract { sequence: s.id, from: a, to: b })?;
            return t.done(&[]);
        }
    }
    if p.has("marker|markers|chapter|chapters") {
        let ids: Vec<Id> = s.markers.iter().map(|m| m.id).collect();
        if ids.is_empty() {
            return Ok(say("There are no markers."));
        }
        t.d.step(format!("Remove {}", plural(ids.len(), "marker", "markers")), "", 0.95);
        for id in ids {
            t.d.run(Command::RemoveMarker { id })?;
        }
        return t.done(&[]);
    }
    if p.has("audio|sound|original sound|original audio") && !p.has("sound effect|sound effects") && !p.has("music|song") {
        let pictures = if f.ids.is_empty() { t.main_ids() } else { f.ids.clone() };
        let ids: Vec<Id> = t.sound_of(&pictures).into_iter().filter(|i| s.find_clip(*i).is_some_and(|(t, _)| t.kind == TrackKind::Audio)).collect();
        if ids.is_empty() {
            return Ok(say("These clips have no separate sound to remove."));
        }
        t.d.step(format!("Remove the sound of {}", t.label(&pictures)), "The picture stays.", 0.9).at = t.span(&ids);
        t.d.run(Command::RemoveClips { ids, ripple: false, linked: false })?;
        return t.done(&pictures);
    }
    let known = f.named || f.selected || clip_words || p.has("this|it|that|them|these|here");
    if !known {
        return Ok(None);
    }
    let ids = need!(t.settle(f));
    let main: Vec<Id> = ids.iter().copied().filter(|i| t.on_main(*i)).collect();
    let rest: Vec<Id> = ids.iter().copied().filter(|i| !main.contains(i)).collect();
    let leave = p.has("leave a gap|leave the gap|leave the space|without closing|keep the gap");
    if !main.is_empty() {
        t.d.step(format!("Delete {}", t.label(&main)), if leave { "The space stays open." } else { "The space closes." }, 0.93).at = t.span(&main);
        t.d.run(Command::RemoveClips { ids: main, ripple: !leave, linked: true })?;
    }
    let rest: Vec<Id> = rest.into_iter().filter(|i| t.clip(*i).is_some()).collect();
    if !rest.is_empty() {
        let label = if p.has("music|song") { "the music".into() } else { t.label(&rest) };
        t.d.step(format!("Delete {label}"), "Other clips stay where they are.", 0.93).at = t.span(&rest);
        t.d.run(Command::RemoveClips { ids: rest, ripple: false, linked: true })?;
    }
    t.done(&[])
}

/// "Keep only the first 30 seconds".
pub(super) fn keep(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("keep|only keep|just keep") || p.has("keep it|keep the rest|title|titles|text|caption|captions|on screen|music|logo") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let f = t.clips(p, Want::Any);
    let range = t.range(p, None).or_else(|| if f.named { t.span(&f.ids).map(|s| (s[0], s[1])) } else { None });
    let Some((a, b)) = range else { return Ok(None) };
    let end = s.duration();
    if a <= 0 && b >= end {
        return Ok(say("That is the whole film already."));
    }
    t.d.step(format!("Keep only {} to {}", place(rate, a), place(rate, b)), "Everything else is removed on all tracks.", 0.9).at = Some([a, b]);
    if b < end {
        t.d.run(Command::Extract { sequence: s.id, from: b, to: end })?;
    }
    if a > 0 {
        t.d.run(Command::Extract { sequence: s.id, from: 0, to: a })?;
    }
    t.done(&[])
}

pub(super) fn gaps(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("gap|gaps|empty space|empty spaces|holes|black space") || !p.has("close|remove|delete|fill|fix|cut|get rid of|eliminate") {
        return Ok(None);
    }
    let s = t.seq()?;
    let Some(m) = crate::planners::music::main_track(&s) else { return Ok(say("There is nothing on the timeline yet.")) };
    let gaps = query::gaps(&m);
    if gaps.is_empty() {
        return Ok(say("There are no gaps between the clips."));
    }
    t.d.step(format!("Close {}", plural(gaps.len(), "gap", "gaps")), "Clips on synced tracks move together.", 0.92).at = Some([gaps[0].0, gaps.last().unwrap().1]);
    for (a, _) in gaps.iter().rev() {
        t.d.run(Command::CloseGap { track: m.id, frame: *a })?;
    }
    t.done(&[])
}

pub(super) fn shift(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if p.has("swap|switch|exchange") && (p.has("and|with|places|two|both|order|around") || p.number() == Some(2.0)) && p.has("clip|clips|shot|shots|scene|scenes") {
        let ids = need!(t.need(p, Want::Any));
        let [a, b] = ids[..] else { return Ok(ask("Which two clips should change places?", &["Swap the first and second clip"])) };
        let (Some(mut a), Some(mut b)) = (t.clip(a), t.clip(b)) else { return Ok(None) };
        if a.start > b.start {
            std::mem::swap(&mut a, &mut b);
        }
        let s = t.seq()?;
        t.d.step(format!("Swap {} and {}", t.label(&[a.id]), t.label(&[b.id])), "Everything on synced tracks moves with them.", 0.9).required = true;
        t.d.last().at = Some([a.start, b.end()]);
        // The later one goes first, then the earlier one follows to its old place.
        move_span(&mut t.d, s.id, b.start, b.end(), a.start)?;
        let shift = b.duration;
        move_span(&mut t.d, s.id, a.start + shift, a.end() + shift, b.end())?;
        return t.done(&ids);
    }
    let begins = p.has("appear|appears|start|starts|begin|begins|come in|comes in|show up|shows up") && p.has("later|earlier|sooner") && p.length(t.fps()).is_some();
    if !(begins || p.has("move|shift|bring|put|push|pull|drag|nudge|place")) || p.has("camera|closer|transition") {
        return Ok(None);
    }
    let rate = t.rate();
    let len = p.length(rate.fps());
    let later = p.has("later|right|forward|forwards|after by");
    let earlier = p.has("earlier|sooner|left|back|backward|backwards|before by");
    let up = p.has("up a track|track up|up one track|upper track|track above|above");
    let down = p.has("down a track|track down|down one track|lower track|track below");
    // The object comes before "to" and "after".
    let cut = p.find("to|after|before|at|behind|between").map_or(p.toks.len(), |r| r.start);
    // "Put the photo first"
    let tail = p.toks.last().filter(|k| cut == p.toks.len() && p.toks.len() > 2 && matches!(k.low.as_str(), "first" | "last")).map(|k| k.low == "first");
    let cut = if tail.is_some() { cut - 1 } else { cut };
    let object = Phrase { toks: p.toks[..cut].to_vec(), inherited: p.inherited };
    let ids = {
        let f = t.clips(&object, Want::Any);
        if !f.named && !f.selected && !p.has("clip|shot|scene|it|this|that|title|music|text") {
            return Ok(None);
        }
        need!(t.settle(f))
    };
    let label = t.label(&ids);
    if up || down {
        t.d.step(format!("Move {label} {} one track", if up { "up" } else { "down" }), "", 0.9).at = t.span(&ids);
        let c = Command::MoveClips { ids: ids.clone(), delta: 0, track_delta: if up { 1 } else { -1 }, placement: Placement::Strict, linked: false };
        if t.d.attempt(c).is_none() {
            t.d.plan.steps.pop();
            return Ok(say(format!("{label} cannot move there. The next track is taken or missing.")));
        }
        return t.done(&ids);
    }
    if let Some(by) = len.filter(|_| later || earlier) {
        let n = rate.frames(by).max(1) * if later { 1 } else { -1 };
        t.d.step(format!("Move {label} {} {}", clock(by), if later { "later" } else { "earlier" }), "It covers what is already there.", 0.88).at = t.span(&ids);
        t.d.run(Command::MoveClips { ids: ids.clone(), delta: n, track_delta: 0, placement: Placement::Overwrite, linked: true })?;
        return t.done(&ids);
    }
    let s = t.seq()?;
    let Some(to) = tail.map(|first| if first { 0 } else { s.duration() }).or_else(|| t.point(&Phrase { toks: p.toks[cut..].to_vec(), inherited: false })) else { return Ok(None) };
    let Some([a, b]) = t.span(&ids) else { return Ok(None) };
    t.d.step(format!("Move {label} to {}", if to >= s.duration() { "the end".into() } else if to <= 0 { "the start".into() } else { place(rate, to) }), "", 0.9).required = true;
    if ids.iter().all(|i| t.on_main(*i)) {
        if to > a && to < b {
            t.d.plan.steps.pop();
            return Ok(say("The clip is there already."));
        }
        t.d.last().reason = "Other clips make room and close the space it leaves.".into();
        t.d.last().at = Some([a.min(to), b.max(to)]);
        move_span(&mut t.d, s.id, a, b, to)?;
    } else {
        t.d.last().at = Some([to, to + b - a]);
        t.d.run(Command::MoveClips { ids: ids.clone(), delta: to - a, track_delta: 0, placement: Placement::Overwrite, linked: true })?;
    }
    t.done(&ids)
}

pub(super) fn copy(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    // "Put the copy at the end" is about a copy that is there.
    let noun = p.find("copy|copies|duplicate|duplicates|clone").is_some_and(|r| r.start > 0 && p.toks[r.start - 1].is("the|that|these|those"));
    if noun || !p.has("duplicate|copy|repeat|loop|clone") || p.has("effect|look|style|settings|grade|colors") {
        return Ok(None);
    }
    let times = p.first(|k| match k {
        Kind::Factor(n) | Kind::Num(n) => Some(n),
        _ => None,
    });
    let times = times.unwrap_or(1.0).clamp(1.0, 100.0) as i64;
    // "Loop it 3 times" plays it three times in all.
    let extra = if p.has("loop|repeat") && times > 1 { times - 1 } else { times };
    let ids = need!(t.need(p, Want::Any));
    if p.has("sequence|film|movie|project|timeline") {
        let s = t.seq()?;
        t.d.step(format!("Duplicate '{}'", s.name), "The copy is a new sequence.", 0.95);
        t.d.run(Command::DuplicateSequence { id: s.id, name: None })?;
        return t.done(&[]);
    }
    let Some([a, b]) = t.span(&ids) else { return Ok(None) };
    let mut all = ids.clone();
    let s = t.seq()?;
    let links: Vec<Id> = ids.iter().filter_map(|i| t.clip(*i)?.link).collect();
    all.extend(s.clips().filter(|(_, c)| c.link.is_some_and(|l| links.contains(&l)) && !ids.contains(&c.id)).map(|(_, c)| c.id));
    let main = ids.iter().any(|i| t.on_main(*i));
    let n = (b - a) * extra;
    let at = t.point(p).filter(|_| p.has("to|at")).unwrap_or(b);
    let times = if extra > 1 { format!(" {extra} times") } else { String::new() };
    let to = if at == b { String::new() } else { format!(" to {}", place(t.rate(), at)) };
    let why = if at != b { "" } else if main { "The copy follows it and the rest moves along." } else { "The copy follows it." };
    t.d.step(format!("Copy {}{to}{times}", t.label(&ids)), why, 0.93).at = Some([at, at + n]);
    let mut made = vec![];
    if main && at < s.duration() {
        t.d.run(Command::InsertSpace { sequence: s.id, at, frames: n })?;
    }
    for k in 0..extra {
        made.extend(t.d.run(Command::CopyClips { ids: all.clone(), at: at + (b - a) * k, track_delta: 0, placement: Placement::Overwrite })?.created);
    }
    t.done(if made.is_empty() { &ids } else { &made })
}

/// Slow movement of the picture, which has nothing to do with its speed.
const DRIFT: &str = "move slowly|moves slowly|moving slowly|slowly move|slow movement|slight movement|subtle movement|gentle movement|some movement|some motion|a little movement|add movement|slow drift|drift|bring the photo to life|bring the photos to life|bring the picture to life";

/// Cuts the clips named by a request at the ends of a part of them, for edits that change a whole clip. None when no part was named.
fn part_of(t: &mut Talk, p: &Phrase) -> Result<Option<Vec<Id>>> {
    let timed = p.toks.iter().any(|k| matches!(k.kind, Kind::Clock(_) | Kind::Time(_) | Kind::Frames(_))) || p.has("half|third|quarter|marked range|selected range|this part|this section|marked part|selected part") && !p.has("half speed|half the speed|half as fast|by half|quarter speed");
    if !timed {
        return Ok(None);
    }
    let f = t.clips(p, Want::Picture);
    let one = if f.named && f.ids.len() == 1 { t.span(&f.ids).map(|s| (s[0], s[1])) } else { None };
    let Some((a, b)) = t.range(p, one) else { return Ok(None) };
    let whole = t.main().iter().any(|c| c.start == a && c.end() == b);
    if !whole {
        let s = t.seq()?;
        let rate = t.rate();
        let mut cuts = vec![];
        for x in [b, a] {
            if let Some(c) = t.main().iter().find(|c| c.start < x && x < c.end()) {
                cuts.push((x, c.id));
            }
        }
        if !cuts.is_empty() {
            t.d.step(format!("Cut out {} to {}", place(rate, a), place(rate, b)), "The rest keeps its speed.", 0.93).at = Some([a, b]);
            t.d.last().required = true;
            for (x, id) in cuts {
                t.d.run(Command::Split { sequence: s.id, frame: x, ids: vec![id] })?;
            }
        }
    }
    let ids: Vec<Id> = t.main().iter().filter(|c| c.start >= a && c.end() <= b).map(|c| c.id).collect();
    Ok((!ids.is_empty()).then_some(ids))
}

pub(super) fn speed(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if p.has("reverse|backwards|backward|rewind|play it back to front") && !p.has("order|reverb") {
        let ids = match part_of(t, p)? {
            Some(ids) => ids,
            None => need!(t.picture_or(p)),
        };
        let ids: Vec<Id> = t.leaders(&ids).into_iter().filter(|i| t.clip(*i).is_some_and(|c| t.d.project.source_duration(&c.content).is_some())).collect();
        if ids.is_empty() {
            return Ok(say("Photos and titles cannot play backwards."));
        }
        t.d.step(format!("Play {} backwards", t.label(&ids)), "The sound is reversed as well.", 0.95).at = t.span(&ids);
        for id in &ids {
            let Some(c) = t.clip(*id) else { continue };
            t.d.run(Command::SetSpeed { id: *id, speed: Speed { reverse: !c.speed.reverse, ..c.speed.clone() }, ripple: false, keep_length: true, linked: true })?;
        }
        return t.done(&ids);
    }
    if p.has(DRIFT) {
        return Ok(None);
    }
    let slow = p.has("slow|slower|slow down|slow motion|slowed|half speed|slowly");
    let fast = p.has("fast|faster|speed up|fast forward|quicker|sped up|accelerate|time lapse|hyperlapse|double speed|double the speed|triple") || p.has("speed") && p.word("up");
    let ramped = p.has("speed ramp|ramp|velocity|speed curve|slow down in the middle|bullet time|hero moment");
    let normal = p.has("normal speed|original speed|reset the speed|regular speed|remove the speed");
    let said = p.has("speed|playback|twice as|times as") && p.first(|k| if matches!(k, Kind::Factor(_) | Kind::Percent(_)) { Some(()) } else { None }).is_some();
    let factor = p.first(|k| if let Kind::Factor(n) = k { Some(n) } else { None });
    let p = &p.skip("pitch");
    if !(slow || fast || ramped || normal || said || factor.is_some() && p.has("play|make|set|run|at"))
        || p.has("music|song|zoom|title|fade|transition|cuts|cutting|pan|text|film|movie|montage|trailer|scale|size|bigger|lines|tempo") && !p.has("clip|shot|scene|video|this|it|footage")
        || p.has("zoom|cuts|cutting|transitions|louder|bigger|smaller|size|scale")
    {
        return Ok(None);
    }
    // "Speed it up until it is 3 seconds long"
    let fill = p.length(t.fps()).filter(|l| *l > 0.0 && !ramped && p.has("until it is|until its|till it is|seconds long|so that it is|so it is|to make it|to fit|to last|so that it lasts|so it lasts|fits in|fit in|lasts"));
    let f = t.clips(p, Want::Picture);
    let part = if fill.is_some() { None } else { part_of(t, p)? };
    let ids = if let Some(ids) = part { ids } else if f.ids.is_empty() && f.missing.is_none() && p.has("video|film|footage|everything|whole") { t.main_ids() } else { need!(t.settle(f)) };
    let ids: Vec<Id> = t.leaders(&ids).into_iter().filter(|i| t.clip(*i).is_some_and(|c| t.d.project.source_duration(&c.content).is_some())).collect();
    if ids.is_empty() {
        return Ok(say("Only video and sound have a speed. Trim photos and titles to change their length."));
    }
    let rate = t.rate();
    if ramped {
        for id in &ids {
            let Some(c) = t.clip(*id) else { continue };
            let room = c.source_span(rate);
            let Some((speed, span)) = ramp(c.duration, rate, room) else {
                return Ok(say("This clip is too short for a speed ramp. It needs at least 1.3 seconds."));
            };
            t.d.step(format!("Ramp the speed of {}", t.label(&[*id])), "Starts fast, slows down for the middle and speeds up again.", 0.85).at = Some([c.start, c.end()]);
            t.d.run(Command::SetSpeed { id: *id, speed, ripple: false, keep_length: true, linked: true })?;
            let slack = room - span;
            if slack > 0.1 {
                t.d.run(Command::Slip { id: *id, seconds: slack / 2.0, linked: true })?;
            }
        }
        return t.done(&ids);
    }
    // "By 50%" is a change, "to 50%" is a target.
    let percent = p.percent();
    let by = p.find("by").is_some_and(|r| p.toks.get(r.end).is_some_and(|t| matches!(t.kind, Kind::Percent(_))));
    let mut r = if normal {
        1.0
    } else if let Some(x) = factor {
        if slow && x > 1.0 { 1.0 / x } else { x }
    } else if let Some(n) = percent {
        match (by, slow) {
            (true, true) => 1.0 - n / 100.0,
            (true, false) => 1.0 + n / 100.0,
            _ => n / 100.0,
        }
    } else if p.has("half speed|half the speed|half as fast|by half") {
        0.5
    } else if p.has("quarter") {
        0.25
    } else if p.has("double|double speed|double the speed") {
        2.0
    } else if p.has("triple") {
        3.0
    } else if p.has("time lapse|hyperlapse") {
        8.0
    } else if slow {
        if p.has("super|very|really|extreme|extremely|much|a lot") { 0.25 } else if strength(p) < 1.0 { 0.75 } else { 0.5 }
    } else if strength(p) < 1.0 {
        1.25
    } else if strength(p) > 1.0 {
        3.0
    } else {
        2.0
    };
    if !(r.is_finite() && r > 0.0) {
        return Ok(ask("How fast should it play? 100% is normal speed.", &["Slow this clip to 50%", "Speed this clip up to 200%"]));
    }
    r = r.clamp(0.02, 50.0);
    let relative = (slow || fast) && factor.is_none() && percent.is_none() && !normal;
    let mut ordered: Vec<_> = ids.iter().filter_map(|i| t.clip(*i)).collect();
    ordered.sort_by_key(|c| std::cmp::Reverse(c.start));
    let mut blended = false;
    for c in ordered {
        let to = match fill {
            Some(l) => c.speed.rate * rate.seconds(c.duration) / l,
            None if relative => c.speed.rate * r,
            None => r,
        }
        .clamp(0.02, 50.0);
        let mut speed = Speed { rate: to, freeze: false, ramp: None, ..c.speed.clone() };
        let source = match &c.content {
            Content::Media { media } => t.d.project.media(*media).map(|m| m.info.rate.fps()),
            _ => None,
        };
        speed.fill = if source.is_some_and(|f| f * to < rate.fps() * 0.95) && to < 1.0 { FrameFill::OpticalFlow } else { FrameFill::Nearest };
        blended |= speed.fill == FrameFill::OpticalFlow;
        t.d.step(format!("Play {} at {:.0}%", t.label(&[c.id]), to * 100.0), if speed.fill == FrameFill::OpticalFlow { "Missing frames are made from the ones around them." } else { "Clips after it move along." }, 0.92).at = Some([c.start, c.end()]);
        t.d.run(Command::SetSpeed { id: c.id, speed, ripple: t.on_main(c.id), keep_length: false, linked: true })?;
    }
    if blended && r < 0.3 && fill.is_none() {
        t.d.warn("This is very slow for footage at a normal frame rate. Fast movement can look soft.");
    }
    t.done(&ids)
}

impl Talk<'_> {
    /// Picture clips for an edit, also when the words name sound.
    pub fn picture_or(&self, p: &Phrase) -> std::result::Result<Vec<Id>, Did> {
        let ids = self.need(p, Want::Picture)?;
        let v = self.picture_of(&ids);
        Ok(if v.is_empty() { ids } else { v })
    }
}

pub(super) fn freeze(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("freeze|freeze frame|hold the frame|hold this frame|hold the picture|pause the video|pause the picture|pause the film|stop the picture|still frame|hold the last frame") {
        return Ok(None);
    }
    let rate = t.rate();
    let n = rate.frames(p.length(rate.fps()).unwrap_or(2.0)).max(1);
    let last = p.has("last frame|at the end|the end");
    let f = t.clips(p, Want::Picture);
    let mut at = t.point(p).unwrap_or(t.focus.playhead);
    let c = if f.named && !p.has("at|here") { f.ids.first().and_then(|i| t.clip(*i)) } else { None };
    if let Some(c) = &c {
        at = if last { c.end() - 1 } else if c.contains(at) { at } else { c.start };
    }
    let main = t.main();
    if last && c.is_none() {
        at = main.last().map_or(0, |c| c.end() - 1);
    }
    let Some(c) = c.or_else(|| main.iter().find(|c| c.contains(at)).cloned()).filter(|c| t.d.project.source_duration(&c.content).is_some()) else {
        return Ok(say("There is no video under the playhead to freeze."));
    };
    let s = t.seq()?;
    let Some(track) = s.find_clip(c.id).map(|f| f.0.id) else { return Ok(None) };
    let src = c.time_map(rate).at((at - c.start) as f64);
    t.d.step(format!("Hold the frame at {} for {}", place(rate, at), clock(rate.seconds(n))), "The rest of the film moves back.", 0.92).at = Some([at, at + n]);
    let cut = if last && at + 1 >= c.end() { c.end() } else { at };
    if cut < s.duration() {
        t.d.run(Command::InsertSpace { sequence: s.id, at: cut, frames: n })?;
    }
    let still = NewClip {
        name: format!("{}, held", c.name),
        duration: Some(n),
        src_in: src.max(0.0),
        speed: Some(Speed { freeze: true, ..Default::default() }),
        transform: c.transform.iter().map(|(k, v)| (k.clone(), Param::from(v.at((at - c.start) as f64, rate.fps())))).collect(),
        blend: c.blend,
        ..NewClip::new(c.content.clone(), cut)
    };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(still), placement: Placement::Overwrite })?.first();
    if !c.effects.is_empty() {
        t.d.run(Command::PasteAttributes { from: c.id, to: vec![id], parts: vec!["effects".into()] })?;
    }
    t.done(&[id])
}

pub(super) fn volume(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    // "Louder than the rest" is about what stands before it.
    let short = p.find("than everything|than all|than the rest|than the other|than the others|than now|than it is").map(|r| Phrase { toks: p.toks[..r.start].to_vec(), inherited: p.inherited });
    let p = short.as_ref().unwrap_or(p);
    let mute = p.has("mute|silence the|silent|no sound|turn off the sound|turn off the audio|without sound|turn the sound off") && !p.has("unmute|silences");
    let unmute = p.has("unmute|turn the sound on|turn on the sound|sound back on");
    let louder = p.has("louder|raise|increase|boost|turn up|up|higher|more volume|loud");
    let quieter = p.has("quieter|lower|reduce|decrease|turn down|down|softer|soft|quiet|less loud|too loud|less volume") || p.has("background") && p.has("music|song");
    let about = p.has("volume|loud|louder|quieter|quiet|loudness|db") || p.first(|k| if let Kind::Decibel(_) = k { Some(()) } else { None }).is_some();
    let sound = p.has("music|song|voice|voiceover|narration|speech|audio|sound|dialogue|sound effect|sound effects|interview|speaker|talking|background music");
    let given = p.percent().is_some() || p.first(|k| if let Kind::Decibel(_) = k { Some(()) } else { None }).is_some();
    if !(mute || unmute || given && p.has("music|song|voice|voiceover|narration|audio|sound|sound effect|sound effects") && p.has("at|to|by|only") && !p.has("add|pitch|speed|reverb|echo|noise|mix") || about && (louder || quieter || p.has("set|change|make|to|volume")) || sound && (louder || quieter) && !p.has("add|pitch|bass|treble|noise|reverb|echo|louder than")) {
        return Ok(None);
    }
    if p.has("loudness|normalize|lufs|while|when|under|duck") {
        return Ok(None);
    }
    let s = t.seq()?;
    let f = t.clips(p, Want::Sound);
    if let Some(m) = f.missing {
        return Ok(Some(Did::Say(m)));
    }
    let whole = f.ids.is_empty();
    let picked = if whole {
        if p.has("original") { t.main_ids() } else if t.focus.clips.is_empty() && (p.has("everything|all|video|film|movie|sound|audio|volume") || mute) { s.clips().filter(|(t, _)| t.kind == TrackKind::Audio).map(|(_, c)| c.id).collect() } else { need!(t.need(p, Want::Sound)) }
    } else {
        f.ids.clone()
    };
    let mut ids = t.sound_of(&picked);
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(say(if s.audible_tracks().any(|t| !t.clips.is_empty()) { "That clip has no sound." } else { "There is no sound on the timeline yet." }));
    }
    let label = {
        let music = ids.iter().all(|i| s.find_clip(*i).is_some_and(|(tr, c)| role(&t.d.project, tr, c) == Role::Music));
        let voice = ids.iter().all(|i| s.find_clip(*i).is_some_and(|(tr, c)| role(&t.d.project, tr, c) == Role::Voice));
        if music { "the music".into() } else if voice && p.has("voice|voiceover|narration|speech|dialogue") { "the voice".into() } else { t.label(&ids) }
    };
    let range = t.range(p, None);
    let db_of = |x: f64| if x <= 0.0 { -96.0 } else { 20.0 * x.log10() };
    let decibel = p.first(|k| if let Kind::Decibel(n) = k { Some(n) } else { None });
    let to = p.find("to|at").is_some_and(|r| p.toks.get(r.end).is_some_and(|t| matches!(t.kind, Kind::Decibel(_) | Kind::Percent(_)))) || p.has("set");
    let (set, change): (Option<f64>, f64) = if mute {
        (Some(-96.0), 0.0)
    } else if unmute {
        (Some(0.0), 0.0)
    } else {
        match (decibel, p.percent()) {
            (Some(n), _) if to => (Some(n), 0.0),
            (Some(n), _) => (None, if quieter && !louder { -n.abs() } else { n }),
            (None, Some(n)) if to || !(louder || quieter) => (Some(db_of(n / 100.0)), 0.0),
            (None, Some(n)) => (None, db_of(if quieter && !louder { 1.0 - n / 100.0 } else { 1.0 + n / 100.0 })),
            _ => {
                let half = p.has("half");
                let sign = if quieter && !p.has("not loud enough|too quiet|too soft") || p.has("too loud") { -1.0 } else { 1.0 };
                (None, sign * if half { 6.0 } else { 6.0 * strength(p) })
            }
        }
    };
    let (set, change) = (set.map(|v| (v.clamp(-96.0, 24.0) * 10.0).round() / 10.0), (change.clamp(-96.0, 24.0) * 10.0).round() / 10.0);
    let title = match set {
        Some(v) if v <= -90.0 => format!("Mute {label}"),
        Some(0.0) if unmute => format!("Turn the sound of {label} on"),
        Some(v) => format!("Set {label} to {v:+.1} dB"),
        None => format!("Turn {label} {} by {:.1} dB", if change < 0.0 { "down" } else { "up" }, change.abs()),
    };
    t.d.step(title.replace(".0 dB", " dB"), if range.is_some() { "Only in this part, with short fades." } else { "" }, 0.93).at = range.map(|r| [r.0, r.1]).or_else(|| t.span(&ids));
    let fade = t.rate().frames(0.25).max(1);
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        let old = c.audio.params.get("volume").cloned().unwrap_or_else(|| 0.0.into());
        if let Some((a, b)) = range {
            part_level(t, *id, (a, b), fade, &|v| set.unwrap_or(v + change))?;
        } else if let Some(v) = set {
            t.d.run(Command::ClearKeys { clip: *id, path: "audio.volume".into() })?;
            t.d.run(Command::SetParam { clip: *id, path: "audio.volume".into(), value: Value::Num(v) })?;
        } else if old.keys.is_empty() {
            t.d.run(Command::SetParam { clip: *id, path: "audio.volume".into(), value: Value::Num((old.value.num() + change).clamp(-96.0, 24.0)) })?;
        } else {
            for k in &old.keys {
                t.d.run(Command::SetKey { clip: *id, path: "audio.volume".into(), frame: k.t, value: Value::Num((k.v.num() + change).clamp(-96.0, 24.0)), ease: Some(k.ease) })?;
            }
        }
    }
    t.done(&picked)
}

/// Changes the level of a clip between two frames of the timeline and leaves the rest as it is.
pub(super) fn part_level(t: &mut Talk, id: Id, (from, to): (i64, i64), fade: i64, new: &dyn Fn(f64) -> f64) -> Result<()> {
    let Some(c) = t.clip(id) else { return Ok(()) };
    let (a, b) = ((from - c.start).max(0), (to - c.start).min(c.duration));
    if b <= a {
        return Ok(());
    }
    let fps = t.fps();
    let old = c.audio.params.get("volume").cloned().unwrap_or_else(|| 0.0.into());
    let level = |f: i64| old.at(f as f64, fps).num();
    let inside = |f: i64| new(level(f)).clamp(-96.0, 24.0);
    let mut keys = vec![];
    if a > 0 {
        keys.push(((a - fade).max(0), level((a - fade).max(0))));
    }
    keys.push((a, inside(a)));
    keys.push(((b - 1).max(a), inside(b - 1)));
    if b < c.duration {
        keys.push(((b + fade).min(c.duration), level((b + fade).min(c.duration))));
    }
    for (f, v) in keys {
        t.d.run(Command::SetKey { clip: id, path: "audio.volume".into(), frame: f, value: Value::Num(v), ease: Some(Ease::Linear) })?;
    }
    Ok(())
}

pub(super) fn fade(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("fade|fades|fade in|fade out") || p.has("between|transition|transitions|dissolve|fade through|faded|cross fade|crossfade") || p.has("text|title|titles|caption") && p.has("animation|animate|letters") {
        return Ok(None);
    }
    let s = t.seq()?;
    if s.clips().next().is_none() {
        return Ok(say("There is nothing on the timeline to fade yet."));
    }
    let rate = s.settings.rate;
    let out = p.has("out|fade out|to black|to white|at the end|the end|ending|down");
    let into = p.has("in|fade in|from black|from white|at the start|at the beginning|the start|the beginning|up");
    let (into, out) = if !into && !out { (true, true) } else { (into && !(p.has("fade out") && !p.has("fade in|in and out|out and in|start|beginning")), out && !(p.has("fade in") && !p.has("fade out|in and out|out and in|end|ending"))) };
    let n = rate.frames(p.length(rate.fps()).unwrap_or(1.0)).max(1);
    let f = t.clips(p, Want::Any);
    if let Some(m) = &f.missing {
        return Ok(Some(Did::Say(m.clone())));
    }
    let only_sound = p.has("audio|sound|music|song|voice|volume|voiceover") && !p.has("picture|video|and sound|and audio");
    let whole = f.ids.is_empty() || p.has("film|movie|whole video|the video|everything");
    if only_sound {
        let picked = if f.ids.is_empty() { s.clips().filter(|(x, _)| x.kind == TrackKind::Audio).map(|(_, c)| c.id).collect() } else { f.ids.clone() };
        let mut ids = t.sound_of(&picked);
        let ends = |t: &Talk, ids: &[Id]| t.span(ids);
        let Some([a, b]) = ends(t, &ids) else { return Ok(say("There is no sound to fade.")) };
        // For a whole track the first and the last clip fade, not every cut.
        if ids.len() > 1 && !p.has("each|every|all clips") {
            ids.retain(|i| t.clip(*i).is_some_and(|c| into && c.start == a || out && c.end() == b));
        }
        t.d.step(format!("Fade {} {} over {}", if p.has("music|song") { "the music".into() } else { t.label(&ids) }, way(into, out), clock(rate.seconds(n))), "Drag the corners of the clip to change it.", 0.93).at = Some([a, b]);
        for id in &ids {
            let Some(c) = t.clip(*id) else { continue };
            for (key, on) in [("fade_in", into && (ids.len() == 1 || c.start == a || p.has("each|every"))), ("fade_out", out && (ids.len() == 1 || c.end() == b || p.has("each|every")))] {
                if on {
                    t.d.run(Command::SetParam { clip: *id, path: format!("audio.{key}"), value: Value::Num(n.min(c.duration) as f64) })?;
                }
            }
        }
        return t.done(&picked);
    }
    let main = t.main();
    let targets: Vec<(Id, bool, bool)> = if whole {
        let mut v = vec![];
        if into && let Some(c) = main.first() {
            v.push((c.id, true, false));
        }
        if out && let Some(c) = main.last() {
            v.push((c.id, false, true));
        }
        v
    } else {
        t.picture_of(&f.ids).into_iter().map(|i| (i, into, out)).collect()
    };
    if targets.is_empty() {
        return Ok(say("There is no picture to fade."));
    }
    let white = p.has("white");
    let ids: Vec<Id> = targets.iter().map(|x| x.0).collect();
    let what = if whole { "the film".to_string() } else { t.label(&ids) };
    t.d.step(format!("Fade {what} {} over {}{}", way(into, out), clock(rate.seconds(n)), if white { " with white" } else { "" }), if whole { "Picture and sound together." } else { "The sound fades with it." }, 0.92).at = t.span(&ids);
    for (id, a, b) in targets {
        let Some(c) = t.clip(id) else { continue };
        let s = t.seq()?;
        let Some((track, _)) = s.find_clip(id) else { continue };
        let len = n.min(if a && b { c.duration / 2 } else { c.duration }).max(1);
        for (on, left, right) in [(a, None, Some(id)), (b, Some(id), None)] {
            if !on {
                continue;
            }
            // One fade per edge.
            if let Some(old) = track.transitions.iter().find(|x| x.left == left && x.right == right) {
                t.d.run(Command::RemoveTransition { id: old.id })?;
            }
            let (kind, params) = if white { ("dip_to_color", crate::planners::kit::map([("color", "#ffffff".into())])) } else { ("cross_dissolve", ParamMap::new()) };
            t.d.run(Command::AddTransition { track: track.id, kind: kind.into(), left, right, duration: len, align: Align::Center, ease: None, params })?;
        }
        for sound in t.sound_of(&[id]) {
            for (on, key) in [(a, "audio.fade_in"), (b, "audio.fade_out")] {
                if on {
                    t.d.run(Command::SetParam { clip: sound, path: key.into(), value: Value::Num(len as f64) })?;
                }
            }
        }
    }
    // A film fades with its music.
    if whole && out {
        let end = s.duration();
        for (tr, c) in s.clips().filter(|(x, c)| x.kind == TrackKind::Audio && c.end() >= end - 1 && !ids.contains(&c.id)) {
            if role(&t.d.project, tr, c) == Role::Music {
                t.d.run(Command::SetParam { clip: c.id, path: "audio.fade_out".into(), value: Value::Num(n.min(c.duration) as f64) })?;
            }
        }
    }
    t.done(&ids)
}

fn way(a: bool, b: bool) -> &'static str {
    match (a, b) {
        (true, true) => "in and out",
        (true, false) => "in",
        _ => "out",
    }
}

pub(super) fn marker(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("marker|markers|mark|chapter marker|bookmark") || p.has("remove|delete|clear|marked") || !p.has("add|put|place|set|mark|drop|create|insert|make") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let name = p.quotes().first().map(|q| q.to_string()).or_else(|| p.find("called|named|labelled|saying|for").map(|r| super::words::raw(&p.toks[r.end..]))).filter(|n| !n.is_empty()).unwrap_or_else(|| "Marker".into());
    if p.has("every cut|each cut|every clip|each clip|all cuts") {
        let v = t.main();
        t.d.step(format!("Add {}", plural(v.len(), "marker", "markers")), "One at the start of each clip.", 0.95);
        for c in &v {
            t.d.run(Command::AddMarker { sequence: s.id, frame: c.start, name: c.name.clone(), note: String::new(), color: 0, duration: 0 })?;
        }
        return t.done(&[]);
    }
    let at = t.point(p).unwrap_or(t.focus.playhead);
    t.d.step(format!("Add the marker '{}' at {}", shorten(&name, 30), place(rate, at)), "", 0.96).at = Some([at, at + 1]);
    t.d.run(Command::AddMarker { sequence: s.id, frame: at, name, note: String::new(), color: 0, duration: 0 })?;
    t.done(&[])
}

pub(super) fn arrange(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let detach = p.has("detach|unlink|separate|extract") && p.has("audio|sound|clip|clips");
    let link = p.has("link|relink|sync up") && !detach && p.has("clip|clips|audio|sound|these|them") && !p.has("in bio");
    let group = p.has("group") && !p.has("ungroup");
    let ungroup = p.has("ungroup");
    let nest = p.has("nest|compound|precompose|combine");
    let hide = p.has("hide|disable|turn off") && p.has("clip|clips|shot|this|title|titles|it|scene");
    let show = p.has("unhide|enable|show") && p.has("clip|clips|shot|title|titles") && !p.has("closer");
    if !(detach || link || group || ungroup || nest || hide || show) {
        return Ok(None);
    }
    let f = t.clips(p, Want::Any);
    let mut ids = need!(t.settle(f));
    let label = t.label(&ids);
    if detach || link {
        let links: Vec<Id> = ids.iter().filter_map(|i| t.clip(*i)?.link).collect();
        let s = t.seq()?;
        ids.extend(s.clips().filter(|(_, c)| c.link.is_some_and(|l| links.contains(&l)) && !ids.contains(&c.id)).map(|(_, c)| c.id).collect::<Vec<_>>());
    }
    let at = t.span(&ids);
    let (title, reason, command) = if detach {
        if ids.iter().all(|i| t.clip(*i).is_none_or(|c| c.link.is_none())) {
            return Ok(say("Picture and sound of this clip are separate already."));
        }
        (format!("Separate the sound of {label}"), "Picture and sound move on their own now.", Command::Unlink { ids: ids.clone() })
    } else if nest {
        (format!("Combine {label} into one compound clip"), "Open it to edit what is inside.", Command::Nest { ids: ids.clone(), name: "Compound clip".into(), title: false })
    } else if hide || show {
        (format!("{} {label}", if hide { "Hide" } else { "Show" }), "", Command::UpdateClips { ids: ids.clone(), patch: Box::new(ClipPatch { enabled: Some(!hide), ..Default::default() }) })
    } else if ungroup {
        (format!("Ungroup {label}"), "", Command::Ungroup { ids: ids.clone() })
    } else {
        if ids.len() < 2 {
            return Ok(ask("Choose at least two clips first.", &["Group all clips"]));
        }
        if link { (format!("Link {label}"), "They move and trim together.", Command::Link { ids: ids.clone() }) } else { (format!("Group {label}"), "They are selected and moved together.", Command::Group { ids: ids.clone() }) }
    };
    t.d.step(title, reason, 0.93).at = at;
    let made = t.d.run(command)?.created;
    let ids: Vec<Id> = if nest { made.into_iter().filter(|i| t.clip(*i).is_some()).collect() } else { ids };
    t.done(&ids)
}

/// "Add the drone clip at the end", "put all my footage on the timeline".
pub(super) fn insert(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let replace = p.has("replace|swap") && p.has("with|for");
    if !(p.has("add|insert|put|place|drop|append|use|import|bring") || replace) {
        return Ok(None);
    }
    let everything = p.has("all my footage|all footage|all the footage|all my clips|all my videos|all videos|all my photos|all photos|all the clips|all media|everything|all files|all my files|my footage|my clips|my photos|my videos");
    let chosen = p.has("selected|these|this|the footage|media") && !t.focus.media.is_empty();
    let from = if replace { p.find("with|for").map_or(0, |r| r.end) } else { 0 };
    let words: Vec<String> = p.toks[from..].iter().filter(|k| k.kind == Kind::Word || k.kind == Kind::Quote).flat_map(|k| if k.kind == Kind::Quote { name_words(&k.raw) } else { name_words(&k.low) }).map(|w| stem(&w)).collect();
    let photos = p.has("photo|photos|picture|pictures|image|images");
    let mut found: Vec<Id> = if everything {
        t.d.project.media.iter().filter(|m| m.kind != MediaKind::Audio && !m.tags.iter().any(|t| t == "sound") && (!photos || m.kind == MediaKind::Image)).map(|m| m.id).collect()
    } else if chosen {
        t.focus.media.clone()
    } else {
        let mut best = 0;
        let mut v = vec![];
        for m in &t.d.project.media {
            let names: Vec<String> = name_words(&m.name).iter().map(|w| stem(w)).collect();
            let strange = |w: &&String| !matches!(w.as_str(), "video" | "clip" | "music" | "song" | "the" | "a" | "to" | "title" | "sound" | "photo" | "picture" | "and" | "of" | "mp4" | "mov" | "wav" | "jpg");
            let n = names.iter().filter(strange).filter(|w| words.contains(w)).count();
            if n > best {
                best = n;
                v.clear();
            }
            if n > 0 && n == best {
                v.push(m.id);
            }
        }
        if !p.has("all|clips|every|photos|videos") {
            v.truncate(1);
        }
        v
    };
    found.retain(|m| t.d.project.media(*m).is_some_and(|m| photos || m.kind != MediaKind::Image || !p.has("video|videos|footage") || everything));
    if found.is_empty() {
        if everything {
            return Ok(say("There is no footage in the browser yet. Import some files first."));
        }
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let name = |t: &Talk, id: Id| t.d.project.media(id).map_or_else(String::new, |m| m.name.clone());
    if replace {
        let cut = p.find("with|for").map_or(p.toks.len(), |r| r.start);
        let object = Phrase { toks: p.toks[..cut].to_vec(), inherited: false };
        let ids = need!(t.need(&object, Want::Picture));
        let to = found[0];
        t.d.step(format!("Replace {} with '{}'", t.label(&ids), name(t, to)), "Length, effects and position stay.", 0.85).at = t.span(&ids);
        t.d.run(Command::UpdateClips { ids: ids.clone(), patch: Box::new(ClipPatch { content: Some(Content::Media { media: to }), name: Some(name(t, to)), ..Default::default() }) })?;
        return t.done(&ids);
    }
    let song = found.len() == 1 && t.d.project.media(found[0]).is_some_and(|m| m.kind == MediaKind::Audio);
    if song && p.has("background|music|song|soundtrack|under") && s.duration() > 0 && t.point(p).is_none() {
        let id = found[0];
        let used = s.audible_tracks().flat_map(|x| x.clips.iter()).filter(|c| c.enabled && c.content == Content::Media { media: id }).map(|c| c.duration).sum::<i64>();
        if used * 10 >= s.duration() * 9 {
            return Ok(say(format!("'{}' plays under the film already.", name(t, id))));
        }
        let whole = rate.frames_floor(t.d.project.media(id).map_or(0.0, |m| m.info.duration)).max(1);
        let n = whole.min(s.duration());
        t.d.step(format!("Play '{}' under the film", shorten(&name(t, id), 32)), if n < whole { "It ends with the film, with a fade." } else { "It is shorter than the film. Say 'Loop the music' to repeat it." }, 0.88).at = Some([0, n]);
        let track = t.sound_track(0, n, "Music")?;
        let clip = NewClip { name: name(t, id), duration: Some(n), ..NewClip::new(Content::Media { media: id }, 0) };
        let made = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
        t.d.run(Command::SetParam { clip: made, path: "audio.fade_out".into(), value: Value::Num(rate.frames(2.0).min(n / 2).max(1) as f64) })?;
        if !query::spoken_words(&t.d.project, &s).is_empty() {
            t.d.run(Command::SetParam { clip: made, path: "audio.volume".into(), value: Value::Num(-14.0) })?;
        }
        return t.done(&[made]);
    }
    let at = t.point(p).filter(|a| *a < s.duration());
    let over = p.has("over|on top|above|overlay|picture in picture");
    let label = if found.len() == 1 { format!("'{}'", shorten(&name(t, found[0]), 32)) } else { plural(found.len(), "file", "files") };
    t.d.step(format!("Add {label} {}", at.map_or("at the end".into(), |a| format!("at {}", place(rate, a)))), if over { "On the track above, so the film keeps its length." } else if at.is_some() { "Clips after it move back." } else { "In the order of the browser." }, 0.9);
    let mut made = vec![];
    for id in &found {
        let sound = t.d.project.media(*id).is_some_and(|m| m.kind == MediaKind::Audio);
        let placement = match at {
            Some(_) if !over && !sound => Placement::Insert,
            Some(_) => Placement::Overwrite,
            None => Placement::Append,
        };
        let mut video_track = None;
        if over {
            let start = at.unwrap_or(t.focus.playhead);
            let len = t.d.project.media(*id).map_or(5.0, |m| if m.info.duration > 0.0 { m.info.duration } else { 5.0 });
            video_track = Some(t.top_track(start, start + rate.frames(len).max(1), None)?);
        }
        let start = at.unwrap_or(if over { t.focus.playhead } else { 0 });
        let o = t.d.run(Command::AddMediaClip { media: *id, video_track, audio_track: None, start, src_in: 0.0, src_out: None, placement: if over { Placement::Overwrite } else { placement } })?;
        made.extend(o.created.into_iter().filter(|c| t.clip(*c).is_some()));
    }
    t.done(&made)
}

impl Talk<'_> {
    /// The lowest video track above the main one that is free in a span, or a new one on top.
    pub fn top_track(&mut self, a: i64, b: i64, name: Option<&str>) -> Result<Id> {
        let s = self.seq()?;
        let main = crate::planners::music::main_track(&s).map(|t| t.id);
        let tracks: Vec<_> = s.tracks_of(TrackKind::Video).cloned().collect();
        let from = main.and_then(|m| tracks.iter().position(|t| t.id == m)).map_or(1, |i| i + 1);
        // Nothing above may cover it, so the search stops at the highest track that is in use.
        let used = tracks.iter().rposition(|t| !t.is_free(a, b, &[]));
        let from = used.map_or(from, |u| from.max(u + 1)).min(tracks.len());
        if let Some(t) = tracks[from..].iter().find(|t| !t.locked && !t.hidden && t.is_free(a, b, &[])) {
            return Ok(t.id);
        }
        Ok(self.d.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: name.map(str::to_string), index: None, role: None })?.first())
    }

    /// A free sound track, or a new one.
    pub fn sound_track(&mut self, a: i64, b: i64, name: &str) -> Result<Id> {
        let s = self.seq()?;
        let same = |t: &&std::sync::Arc<Track>| t.name.eq_ignore_ascii_case(name);
        let free = |t: &&std::sync::Arc<Track>| !t.locked && !t.muted && t.is_free(a, b, &[]);
        if let Some(t) = s.tracks_of(TrackKind::Audio).filter(same).find(free) {
            return Ok(t.id);
        }
        // Empty tracks of a new project are taken before more are made. The first one is for the footage.
        if let Some(t) = s.tracks_of(TrackKind::Audio).skip(1).find(|t| !t.locked && !t.muted && t.clips.is_empty()) {
            return Ok(t.id);
        }
        let role = match name {
            "Music" => TrackRole::Music,
            "Voice" => TrackRole::Voice,
            _ => TrackRole::Sound,
        };
        Ok(self.d.run(Command::AddTrack { sequence: s.id, kind: TrackKind::Audio, name: Some(name.into()), index: None, role: Some(role) })?.first())
    }
}

/// Position, size, rotation, opacity, crop and blend.
pub(super) fn frame(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let s = t.seq()?;
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let pip = p.has("picture in picture|small in the corner|in a corner|in the corner");
    let corner = p.has("corner") || p.has("top left|top right|bottom left|bottom right|lower left|lower right|upper left|upper right");
    let side = p.has("left|right|top|bottom|center|middle|upper|lower");
    let position = (p.has("move|put|place|position|align|center|set|shift") && side || corner || pip) && !p.has("track|transition|slide|crop|cut|trim|start|marker|playhead|seconds");
    let rotate = p.has("rotate|turn it|rotation|tilt|upside down|sideways|straighten") && !p.has("lens");
    let flip = p.has("flip|mirror|mirrored") && !p.has("transition|between|effect");
    let opacity = p.has("opacity|transparent|transparency|see through|semi transparent|translucent") && !p.has("background");
    let crop = p.has("crop") && !p.has("for tiktok|vertical|square");
    let size = p.has("bigger|smaller|larger|scale|resize|size|fill the frame|fill the screen|fit the frame|fit to screen|full screen|fullscreen|shrink|enlarge|fill|fit") && !p.has("font|gap|gaps");
    let round = p.has("round corners|rounded corners|round the corners|corner radius");
    let blend = p.has("blend|blending|blend mode|multiply|overlay mode|screen mode");
    let split_screen = p.has("split screen|side by side|splitscreen|one above the other");
    let pixels = p.first(|k| if let Kind::Pixels(n) = k { Some(n) } else { None });
    let nudge = (p.has("move|shift|nudge|push|bring|slide") && (p.has("up|down|higher|upwards|downwards") || p.has("left|right") && (pixels.is_some() || p.has("a bit|slightly|a little|further|more"))) || p.has("raise|lower") && p.has("title|text|logo|sticker|photo") && !p.has("lower third"))
        && !p.has("to the|at the|track|layer|transition|corner|marker|playhead|slide in|slide out|clip|clips|shot|shadows|highlights|contrast|exposure|brightness|saturation|whites|blacks|temperature|volume|sound|music|voice|speed|opacity|size|level|levels")
        && p.length(30.0).is_none();
    if !(position || nudge || rotate || flip || opacity || crop || size || round || blend || split_screen) || p.has("caption|captions|subtitle|subtitles") {
        return Ok(None);
    }
    if split_screen {
        return side_by_side(t, p);
    }
    let ids = need!(t.picture_or(p));
    let label = t.label(&ids);
    let at = t.span(&ids);
    let set = |t: &mut Talk, id: Id, path: &str, v: Value| -> Result<()> {
        t.d.run(Command::SetParam { clip: id, path: format!("transform.{path}"), value: v })?;
        Ok(())
    };
    if nudge {
        let far = pixels.unwrap_or(0.1 * strength(p) * if p.has("left|right") && !p.has("up|down|higher") { w } else { h }).round();
        let (dx, dy, way) = if p.has("up|higher|upwards|raise") { (0.0, -far, "up") } else if p.has("left") { (-far, 0.0, "to the left") } else if p.has("right") { (far, 0.0, "to the right") } else { (0.0, far, "down") };
        t.d.step(format!("Move {label} {way}"), format!("By {far:.0} pixels."), 0.88).at = at;
        for id in &ids {
            let Some(old) = t.clip(*id).map(|c| c.transform.get("position").cloned().unwrap_or_else(|| Value::from([0.0, 0.0]).into())) else { continue };
            let to = |v: &Value| Value::from([v.point()[0] + dx, v.point()[1] + dy]);
            if old.keys.is_empty() {
                set(t, *id, "position", to(&old.value))?;
            }
            for k in &old.keys {
                t.d.run(Command::SetKey { clip: *id, path: "transform.position".into(), frame: k.t, value: to(&k.v), ease: Some(k.ease) })?;
            }
        }
        return t.done(&ids);
    }
    if blend {
        const MODES: &[(&str, Blend)] = &[
            ("multiply", Blend::Multiply), ("screen", Blend::Screen), ("overlay", Blend::Overlay), ("soft light", Blend::SoftLight), ("hard light", Blend::HardLight), ("add|additive", Blend::Add), ("lighten", Blend::Lighten), ("darken", Blend::Darken),
            ("difference", Blend::Difference), ("exclusion", Blend::Exclusion), ("color dodge", Blend::ColorDodge), ("color burn", Blend::ColorBurn), ("normal|none|reset", Blend::Normal),
        ];
        let Some((name, mode)) = MODES.iter().find(|m| p.has(m.0)) else { return Ok(ask("Which blend mode?", &["Set the blend mode to screen", "Set the blend mode to multiply", "Set the blend mode to overlay"])) };
        t.d.step(format!("Blend {label} with {}", name.split('|').next().unwrap_or(name)), "It mixes with the tracks below.", 0.92).at = at;
        t.d.run(Command::UpdateClips { ids: ids.clone(), patch: Box::new(ClipPatch { blend: Some(*mode), ..Default::default() }) })?;
        return t.done(&ids);
    }
    if round {
        let r = p.first(|k| if let Kind::Pixels(n) | Kind::Num(n) = k { Some(n) } else { None }).unwrap_or((h.min(w) * 0.04).round());
        t.d.step(format!("Round the corners of {label}"), "", 0.93).at = at;
        for id in &ids {
            set(t, *id, "corner_radius", r.into())?;
        }
        return t.done(&ids);
    }
    if flip {
        let vertical = p.has("vertically|upside down|vertical");
        t.d.step(format!("Flip {label} {}", if vertical { "vertically" } else { "horizontally" }), "", 0.95).at = at;
        for id in &ids {
            let key = if vertical { "flip_y" } else { "flip_x" };
            let now = t.clip(*id).and_then(|c| c.transform.get(key).map(|v| v.value.clone())) == Some(Value::Bool(true));
            set(t, *id, key, Value::Bool(!now))?;
        }
        return t.done(&ids);
    }
    if rotate {
        let given = p.first(|k| if let Kind::Degrees(n) | Kind::Num(n) = k { Some(n) } else { None });
        let mut by = given.unwrap_or(if p.has("upside down") { 180.0 } else { 90.0 });
        if p.has("left|counterclockwise|anticlockwise|counter clockwise") {
            by = -by.abs();
        }
        t.d.step(format!("Rotate {label} by {by:.0} degrees"), "", 0.94).at = at;
        for id in &ids {
            let now = t.clip(*id).and_then(|c| c.transform.get("rotation").map(|v| v.value.num())).unwrap_or(0.0);
            set(t, *id, "rotation", (if p.has("to") { by } else { now + by }).into())?;
        }
        return t.done(&ids);
    }
    if opacity {
        let v = p.percent().or_else(|| p.number()).unwrap_or(if p.has("semi transparent|half|see through|transparent") { 50.0 } else { 70.0 });
        let v = if p.has("transparent|transparency") && p.percent().is_some() && !p.has("opacity") { 100.0 - v } else { v };
        t.d.step(format!("Set the opacity of {label} to {v:.0}%"), "What is below shines through.", 0.93).at = at;
        for id in &ids {
            set(t, *id, "opacity", v.clamp(0.0, 100.0).into())?;
        }
        return t.done(&ids);
    }
    if crop {
        let v = p.percent().or_else(|| p.number()).unwrap_or(10.0).clamp(0.0, 95.0);
        let sides: Vec<&str> = [("left", "crop_left"), ("right", "crop_right"), ("top", "crop_top"), ("bottom", "crop_bottom")].iter().filter(|s| p.has(s.0)).map(|s| s.1).collect();
        let sides = if sides.is_empty() { vec!["crop_left", "crop_right", "crop_top", "crop_bottom"] } else { sides };
        t.d.step(format!("Crop {label} by {v:.0}%"), if sides.len() == 4 { "On every side." } else { "On the side you named." }, 0.9).at = at;
        for id in &ids {
            for k in &sides {
                set(t, *id, k, v.into())?;
            }
        }
        return t.done(&ids);
    }
    if p.has("fill the frame|fill the screen|full screen|fullscreen|fit the frame|fit to screen|fill|fit") && !corner {
        let fit = if p.has("fit the frame|fit to screen|fit") && !p.has("fill|full screen|fullscreen") { "fit" } else { "fill" };
        t.d.step(format!("Make {label} {}", if fit == "fill" { "fill the frame" } else { "fit inside the frame" }), "", 0.94).at = at;
        for id in &ids {
            set(t, *id, "fit", fit.into())?;
            set(t, *id, "scale", Value::from([100.0, 100.0]))?;
            set(t, *id, "position", Value::from([0.0, 0.0]))?;
        }
        return t.done(&ids);
    }
    let text = ids.iter().all(|i| t.clip(*i).is_some_and(|c| super::scope::is_text(&c)));
    if position {
        let scale = if text { None } else if let Some(n) = p.percent() { Some(n / 100.0) } else if corner || pip { Some(arrange::small_size(w, h)) } else { None };
        let x = if p.has("left") { -1.0 } else if p.has("right") || (corner || pip) && !p.has("top|bottom|upper|lower|center|middle") { 1.0 } else if corner || pip { 1.0 } else { 0.0 };
        let y = if p.has("top|upper") { -1.0 } else if p.has("bottom|lower") || (corner || pip) && !p.has("left|right|center|middle") { 1.0 } else if corner || pip { 1.0 } else { 0.0 };
        // The middle of a side keeps a margin for safe areas. A picture is placed by the edge that is seen.
        let spots: Vec<[f64; 2]> = ids
            .iter()
            .map(|id| {
                let Some(c) = t.clip(*id).filter(|_| !text) else { return arrange::beside(w, h, [w * 0.3, h * 0.3], [x, y]) };
                let k = scale.map_or_else(|| c.transform.get("scale").map_or([1.0; 2], |v| v.value.point().map(|v| v / 100.0)), |k| [k; 2]);
                let full = arrange::covers(&t.d.project, &c.content, w, h);
                arrange::beside(w, h, [full[0] * k[0], full[1] * k[1]], [x, y])
            })
            .collect();
        let where_to = match (x as i32, y as i32) {
            (0, 0) => "the centre",
            (-1, -1) => "the top left",
            (1, -1) => "the top right",
            (-1, 1) => "the bottom left",
            (1, 1) => "the bottom right",
            (-1, 0) => "the left",
            (1, 0) => "the right",
            (0, -1) => "the top",
            _ => "the bottom",
        };
        t.d.step(format!("Place {label} at {where_to}"), if scale.is_some() { "Smaller, with a margin to the edge." } else { "" }, 0.88).at = at;
        for (id, to) in ids.iter().zip(&spots) {
            set(t, *id, "position", Value::from(*to))?;
            if let Some(k) = scale {
                set(t, *id, "scale", Value::from([k * 100.0; 2]))?;
            }
        }
        if scale.is_some() && ids.iter().any(|i| t.on_main(*i)) {
            t.d.warn("This clip is on the lowest track, so the rest of the frame is black. Put it on a track above another clip.");
        }
        return t.done(&ids);
    }
    // Size
    let given = p.first(|k| match k {
        Kind::Percent(n) => Some(n / 100.0),
        Kind::Factor(n) => Some(n),
        _ => None,
    });
    let small = p.has("smaller|shrink|small|down");
    let k = given.map_or_else(|| if small { 1.0 - 0.25 * strength(p).min(1.6) } else { 1.0 + 0.25 * strength(p) }, |g| if p.has("by") && small { 1.0 - g } else if p.has("by") { 1.0 + g } else { g });
    let absolute = given.is_some() && !p.has("by|bigger|smaller|larger");
    let k = k.clamp(0.01, 50.0);
    t.d.step(format!("{} {label} to {}{:.0}%", if k < 1.0 { "Shrink" } else { "Enlarge" }, if absolute { "" } else { "a further " }, k * 100.0).replace("to a further", "by a factor of"), "", 0.88).at = at;
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        if super::scope::is_text(&c) {
            let now = c.params.get("size").map_or(120.0, |v| v.value.num());
            t.d.run(Command::SetParam { clip: *id, path: "content.size".into(), value: ((if absolute { 120.0 } else { now }) * k).round().clamp(4.0, 4000.0).into() })?;
        } else {
            let now = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
            set(t, *id, "scale", Value::from(if absolute { [k * 100.0; 2] } else { now.map(|v| v * k) }))?;
        }
    }
    t.done(&ids)
}

/// Two clips next to each other at the same time.
fn side_by_side(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let f = t.clips(p, Want::Picture);
    let main = t.main();
    let pair: Vec<Id> = if f.ids.len() >= 2 { f.ids[..2].to_vec() } else {
        let from = f.ids.first().copied().or_else(|| t.here());
        let i = main.iter().position(|c| Some(c.id) == from).unwrap_or(0);
        main.iter().skip(i).take(2).map(|c| c.id).collect()
    };
    let (Some(a), Some(b)) = (pair.first().and_then(|i| t.clip(*i)), pair.get(1).and_then(|i| t.clip(*i))) else {
        return Ok(say("A split screen needs two clips."));
    };
    let stacked = p.has("above each other|above one another|one above the other|on top of each other|top and bottom");
    let ask = arrange::Ask { arrangement: if stacked { "stacked" } else { "side_by_side" }.into(), clips: vec![a.id, b.id], ..Default::default() };
    let plan = match arrange::apply(&std::sync::Arc::new(t.d.project.clone()), &ask) {
        Ok(plan) => plan,
        Err(e) => return Ok(say(&e)),
    };
    t.d.step(format!("Show {} and {} {}", t.label(&[a.id]), t.label(&[b.id]), if stacked { "one above the other" } else { "side by side" }), "They are seen at the same time.", 0.85).required = true;
    t.d.last().at = Some([a.start, a.end()]);
    for c in plan.commands {
        t.d.run(c)?;
    }
    for n in &plan.notes {
        t.d.warn(n);
    }
    t.done(&[a.id, b.id])
}

/// "Punch in on every cut": each second shot is shown closer, so that the size changes at every cut.
fn closer_every_other(t: &mut Talk, ids: Vec<Id>, k: f64) -> Result<Option<Did>> {
    let settings = t.seq()?.settings.clone();
    let some: Vec<Id> = ids.into_iter().skip(1).step_by(2).collect();
    t.d.step(format!("Show {} closer", t.label(&some)), format!("Every second shot at {:.0}%, so that the size changes at each cut.", k * 100.0), 0.8).at = t.span(&some);
    for id in &some {
        let Some(c) = t.clip(*id) else { continue };
        let (scale, pos) = crate::planners::look::closer(&t.d.project, &settings, &c, k);
        let base = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
        t.d.run(Command::SetParam { clip: *id, path: "transform.scale".into(), value: Value::from([base[0] * scale, base[1] * scale].map(|v| (v * 100.0).round() / 100.0)) })?;
        t.d.run(Command::SetParam { clip: *id, path: "transform.position".into(), value: Value::from(pos) })?;
    }
    t.done(&some)
}

/// Closer on a subject, slowly or at once.
pub(super) fn zoom(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let kenburns = p.has("ken burns|kenburns|slow push|push in|slow zoom|slowly zoom|zoom slowly") || p.has(DRIFT);
    let cuts = p.has("every cut|each cut|all cuts|on the cuts|on cuts");
    let track = p.has("focus on|center on|follow|punch in|close up|closer|zoom|zooms|zoomed") || kenburns;
    if !track || p.has("transition|between|blur|to the beat|on the beat|beat|transitions") {
        return Ok(None);
    }
    let out = p.has("zoom out|pull out|pull back|zoomed out|wider|zooms out");
    let f = t.clips(p, Want::Picture);
    let plural_ok = p.has("photos|pictures|images|stills|all|every|each");
    let ids = if cuts { t.main_ids() } else { need!(t.settle(f)) };
    let mut ids = { let v = t.picture_of(&ids); if v.is_empty() { ids } else { v } };
    if !plural_ok && ids.len() > 1 && !t.focus.clips.is_empty() {
        ids.retain(|i| t.focus.clips.contains(i));
    }
    ids.retain(|i| t.clip(*i).is_some_and(|c| !matches!(c.content, Content::Adjustment)));
    if ids.is_empty() {
        return Ok(say("There is no picture here to zoom."));
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let given = p.first(|k| match k {
        Kind::Percent(n) if n > 100.0 => Some(n / 100.0),
        Kind::Percent(n) => Some(1.0 + n / 100.0),
        Kind::Factor(n) if n > 1.0 => Some(n),
        _ => None,
    });
    let sudden = (p.has("punch in|jump|instantly|at once|suddenly|hard zoom|static|close up|closer") || p.word("zoomed")) && !kenburns && !p.has("slow|slowly|gradually");
    let range = t.range(p, None);
    if cuts && sudden && range.is_none() && ids.len() > 1 {
        return closer_every_other(t, ids, given.unwrap_or(1.2));
    }
    let ids = if range.is_some() && ids.len() > 1 && !plural_ok { ids.into_iter().take(1).collect() } else { ids };
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        let slow = kenburns || p.has("slow|slowly|gradually|gentle|gently|slight|subtle") || is_still(&t.d.project, &c);
        let k = given.unwrap_or(if slow { 1.12 } else if sudden { 1.25 } else { 1.3 } + (strength(p) - 1.0) * 0.12).clamp(1.01, 10.0);
        let (scale, pos) = crate::planners::look::closer(&t.d.project, &s.settings, &c, k);
        let base = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
        let near = [base[0] * scale, base[1] * scale].map(|v| (v * 100.0).round() / 100.0);
        let home = c.transform.get("position").map_or([0.0; 2], |v| v.value.point());
        let (a, b) = range.map_or((0, c.duration - 1), |(a, b)| ((a - c.start).clamp(0, c.duration - 1), (b - c.start - 1).clamp(0, c.duration - 1)));
        let subject = if p.has("face|her|him|them|person|subject|speaker|man|woman") { " on the subject" } else { "" };
        let title = format!("Zoom {} {}{subject}", if out { "out of" } else { "in on" }, t.label(&[*id]));
        t.d.step(title, if sudden { format!("{:.0}% at once, held on the most important part.", k * 100.0) } else { format!("From {:.0}% to {:.0}%, held on the most important part.", if out { k * 100.0 } else { 100.0 }, if out { 100.0 } else { k * 100.0 }) }, 0.85).at = Some([c.start + a, c.start + b + 1]);
        if sudden && range.is_none() && !out {
            t.d.run(Command::SetParam { clip: *id, path: "transform.scale".into(), value: Value::from(near) })?;
            t.d.run(Command::SetParam { clip: *id, path: "transform.position".into(), value: Value::from(pos) })?;
            continue;
        }
        if b <= a {
            continue;
        }
        let part = range.is_some();
        // Inside a part the picture goes in, stays and comes back.
        let ease = rate.frames(if sudden { 0.05 } else { 0.5 }).clamp(1, ((b - a) / 3).max(1));
        let keys = |from: [f64; 2], to: [f64; 2]| -> Vec<(i64, Value, Ease)> {
            let (x, y) = if out { (to, from) } else { (from, to) };
            if part && !kenburns { vec![(a, from.into(), Ease::EaseInOut), (a + ease, to.into(), Ease::Linear), (b - ease, to.into(), Ease::EaseInOut), (b, from.into(), Ease::Linear)] } else { vec![(a, x.into(), Ease::EaseInOut), (b, y.into(), Ease::Linear)] }
        };
        for (path, from, to) in [("transform.scale", base, near), ("transform.position", home, pos)] {
            t.d.run(Command::ClearKeys { clip: *id, path: path.into() })?;
            for k in keyed(keys(from, to)).keys {
                t.d.run(Command::SetKey { clip: *id, path: path.into(), frame: k.t, value: k.v, ease: Some(k.ease) })?;
            }
        }
    }
    if p.has("dog|cat|car|follow|track") || p.has("face|her|him") && ids.iter().all(|i| !t.has_face(*i)) {
        t.d.warn("The zoom goes to the most important part that the analysis found. Move the position keyframes if it should be somewhere else.");
    }
    t.done(&ids)
}

impl Talk<'_> {
    pub fn has_face(&self, id: Id) -> bool {
        self.face(id).is_some()
    }

    /// The largest face in the shot of a clip.
    pub fn face(&self, id: Id) -> Option<[f32; 4]> {
        let c = self.clip(id)?;
        let Content::Media { media } = &c.content else { return None };
        let m = self.d.project.media(*media)?;
        crate::planners::look::shot_at(m, c.src_in + 0.1)?.faces.iter().copied().max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
    }

    /// Adds an effect to a clip, or changes the one that is there.
    pub fn add_effect(&mut self, target: Target, kind: &str, params: ParamMap) -> Result<Option<Id>> {
        Ok(Some(self.d.run(Command::AddEffect { target, kind: kind.into(), params, index: None })?.first()))
    }
}
