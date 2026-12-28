//! The order of the clips, how long the music plays, level between clips, and slow moves across a picture.

use super::edits::{ask, need, say};
use super::names::strength;
use super::scope::{Did, Talk, Want};
use super::words::{Kind, Phrase, raw, read};
use crate::Result;
use crate::planners::kit::{Rng, keyed, place, plural};
use crate::planners::sound::Shelf;
use crate::planners::text::{shorten, words_of};
use crate::planners::listen::music_clips;
use crate::planners::look::shot_at;
use crate::planners::rough::seed_for;
use crate::planners::talk::move_span;
use std::collections::HashSet;
use std::sync::Arc;
use vv_core::edit::Edge;
use vv_core::*;

/// "Shuffle the clips", "sort the clips by length", "reverse the order".
pub(super) fn order(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let flip = p.has("reverse the order|reverse order|opposite order|backwards order|order backwards|other way round");
    let shuffle = p.has("shuffle|random order|randomize|randomise|mix up the order|mix up the clips");
    let sort = p.has("sort|order|arrange|reorder|rearrange") && p.has("clip|clips|shot|shots|scene|scenes|them|everything|timeline|photos|videos");
    // "Reorder the clips so the photo comes first" moves one clip.
    if sort && let Some(r) = p.find("so that|so") && p.has("first|last|before|after|start|end|beginning") {
        let mut toks = read("put", &HashSet::new());
        toks.extend(p.toks[r.end..].iter().filter(|k| !k.is("comes|come|is|are|goes|go|starts|plays|be")).cloned());
        return super::edits::shift(t, &Phrase { toks, inherited: false });
    }
    if !(flip || shuffle || sort) || p.has("in order to|play|remove|delete|add|title|titles|caption|captions|so the|so that|first|last|after|before") {
        return Ok(None);
    }
    let main = t.main();
    if main.len() < 2 {
        return Ok(say("There must be at least two clips on the timeline to change their order."));
    }
    if main.len() > 300 {
        return Ok(say(format!("The timeline has {} clips. That is too many to move at once, so change the order of a smaller part by hand.", main.len())));
    }
    let project = t.d.project.clone();
    let media = |c: &Clip| if let Content::Media { media } = &c.content { project.media(*media) } else { None };
    let light = |c: &Clip| media(c).and_then(|m| shot_at(m, c.src_in + 0.1)).map_or(0.5, |s| s.brightness);
    let mut want: Vec<Arc<Clip>> = main.clone();
    let how = if flip {
        want.reverse();
        "in reverse order"
    } else if shuffle {
        let mut r = Rng::new(seed_for(&project, 23));
        for i in (1..want.len()).rev() {
            want.swap(i, (r.next() * (i + 1) as f64) as usize);
        }
        if want.iter().map(|c| c.id).eq(main.iter().map(|c| c.id)) {
            want.rotate_left(1);
        }
        "in a random order"
    } else if p.has("longest|longest first|descending length") {
        want.sort_by_key(|c| std::cmp::Reverse(c.duration));
        "from long to short"
    } else if p.has("length|duration|shortest|how long") {
        want.sort_by_key(|c| c.duration);
        "from short to long"
    } else if p.has("name|names|alphabetical|alphabetically|title|filename|file name|number") {
        want.sort_by_key(|c| c.name.to_lowercase());
        "by name"
    } else if p.has("brightness|bright|dark|light") {
        want.sort_by(|a, b| light(a).total_cmp(&light(b)));
        if p.has("dark to light|dark to bright") || !p.has("bright to dark|light to dark|brightest") { "from dark to bright" } else { want.reverse(); "from bright to dark" }
    } else {
        return Ok(ask("In which order should the clips be?", &["Sort the clips by length", "Sort the clips by name", "Shuffle the clips", "Put the last clip first"]));
    };
    if want.iter().map(|c| c.id).eq(main.iter().map(|c| c.id)) {
        return Ok(say(format!("The clips are {how} already.")));
    }
    let s = t.seq()?;
    t.d.step(format!("Put {} {how}", plural(main.len(), "clip", "clips")), "Titles and sound move with the clips they lie on.", 0.85).required = true;
    t.d.last().at = Some([main[0].start, main[main.len() - 1].end()]);
    let mut at = main[0].start;
    for c in &want {
        // Halves of a clip that was split on the way keep the first id.
        let Some(now) = t.clip(c.id) else { continue };
        if now.start != at {
            move_span(&mut t.d, s.id, now.start, now.end(), at)?;
        }
        at = t.clip(c.id).map_or(at, |c| c.end());
    }
    t.done(&[])
}

/// "Stop the music at 0:20", "start the music at 0:10", "loop the music".
pub(super) fn music_time(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("music|song|soundtrack|track") || p.has("add|fade|volume|louder|quieter|replace|new|beat|remove|delete|cut to") || !t.focus.clips.is_empty() && p.has("this") {
        return Ok(None);
    }
    let fits = p.has("fit|fits|match|matches|as long as|same length") && p.has("film|video|movie|length|whole|entire") && !p.has("find|mood|cut|cuts|clip|clips");
    let loops = fits || p.has("loop|repeat|until the end|to the end|whole film|whole video|entire video|all the way");
    let stop = p.has("stop|end|ends|finish|cut off|only until|only play until|until");
    let start = p.has("start|starts|begin|begins|come in|comes in|later|earlier|kick in");
    if !(loops || stop || start) {
        return Ok(None);
    }
    let s = t.seq()?;
    let rate = s.settings.rate;
    let music = music_clips(&t.d.project, &s);
    let (Some(first), Some(last)) = (music.iter().min_by_key(|c| c.1.start).cloned(), music.iter().max_by_key(|c| c.1.end()).cloned()) else {
        return Ok(say("There is no music on the timeline yet. Ask for some, for example 'Add calm music'."));
    };
    let end = s.tracks.iter().filter(|x| !music.iter().any(|m| m.0 == x.id)).filter_map(|x| x.clips.last()).map(|c| c.end()).max().unwrap_or_else(|| s.duration());
    let clock_at = p.first(|k| if let Kind::Clock(c) = k { Some(rate.frames(c)) } else { None }).or_else(|| t.range(p, None).map(|r| if stop && !start { r.1 } else { r.0 }));
    if loops && !(stop && clock_at.is_some()) {
        if fits && last.1.end() > end && last.1.start < end {
            t.d.step("End the music with the film", "With a short fade.", 0.92).at = Some([last.1.start, last.1.end()]);
            t.d.run(Command::Trim { id: last.1.id, edge: Edge::End, to: end, ripple: false, linked: false })?;
            t.d.run(Command::SetParam { clip: last.1.id, path: "audio.fade_out".into(), value: Value::Num(rate.frames(1.5).min((end - last.1.start) / 2).max(1) as f64) })?;
            return t.done(&[last.1.id]);
        }
        if last.1.end() >= end {
            return Ok(say(if fits { "The music is as long as the film already." } else { "The music plays until the end already." }));
        }
        t.d.step("Repeat the music until the end", "It starts again where it stops now.", 0.85).at = Some([last.1.end(), end]);
        let mut made = vec![];
        let mut at = last.1.end();
        while at < end && made.len() < 200 {
            let n = last.1.duration.min(end - at);
            let copy = edit::NewClip { name: last.1.name.clone(), duration: Some(n), src_in: last.1.src_in, note: last.1.note.clone(), ..edit::NewClip::new(last.1.content.clone(), at) };
            let id = t.d.run(Command::AddClip { track: last.0, clip: Box::new(copy), placement: Placement::Overwrite })?.first();
            if let Some(v) = last.1.audio.params.get("volume") {
                t.d.run(Command::SetParam { clip: id, path: "audio.volume".into(), value: v.value.clone() })?;
            }
            made.push(id);
            at += n;
        }
        if let Some(id) = made.last() {
            t.d.run(Command::SetParam { clip: *id, path: "audio.fade_out".into(), value: Value::Num(rate.frames(1.5) as f64) })?;
        }
        return t.done(&made);
    }
    let Some(at) = clock_at.or_else(|| t.point(p)).filter(|a| *a > 0 || start) else {
        return Ok(ask(if start { "When should the music start?" } else { "When should the music stop?" }, if start { &["Start the music at 0:05", "Start the music at 0:10"] } else { &["Stop the music at 0:20", "Fade the music out over the last 5 seconds"] }));
    };
    if start {
        let by = at - first.1.start;
        if by == 0 {
            return Ok(say("The music starts there already."));
        }
        t.d.step(format!("Start the music at {}", place(rate, at)), "The song begins from its start at that moment.", 0.9).at = Some([at, last.1.end().max(at + 1)]);
        let ids: Vec<Id> = music.iter().map(|m| m.1.id).collect();
        t.d.run(Command::MoveClips { ids: ids.clone(), delta: by, track_delta: 0, placement: Placement::Overwrite, linked: false })?;
        for id in &ids {
            let Some(c) = t.clip(*id).filter(|c| c.end() > end) else { continue };
            if c.start >= end {
                t.d.run(Command::RemoveClips { ids: vec![*id], ripple: false, linked: false })?;
            } else {
                t.d.run(Command::Trim { id: *id, edge: Edge::End, to: end, ripple: false, linked: false })?;
            }
        }
        return t.done(&ids);
    }
    t.d.step(format!("Stop the music at {}", place(rate, at)), "With a short fade.", 0.92).at = Some([at, last.1.end().max(at + 1)]);
    for (_, c) in &music {
        if c.start >= at {
            t.d.run(Command::RemoveClips { ids: vec![c.id], ripple: false, linked: false })?;
        } else if c.end() > at {
            t.d.run(Command::Trim { id: c.id, edge: Edge::End, to: at, ripple: false, linked: false })?;
            let fade = rate.frames(1.0).min((at - c.start) / 2).max(1);
            t.d.run(Command::SetParam { clip: c.id, path: "audio.fade_out".into(), value: Value::Num(fade as f64) })?;
        }
    }
    if t.d.last().commands.is_empty() {
        t.d.plan.steps.pop();
        return Ok(say("The music has stopped before that already."));
    }
    t.done(&[])
}

/// "Make all clips the same loudness": a level for each clip, from what the analysis measured.
pub(super) fn level(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let each = p.has("each clip|every clip|all clips|the clips|both clips|between clips|clips") && p.has("loudness|same volume|same level|equally loud|even|balance|match the volume|match the levels|level");
    if !each || p.has("lufs|color|colors|remove|delete") {
        return Ok(None);
    }
    let s = t.seq()?;
    let rows: Vec<(Id, f64, i64)> = t
        .sound_of(&t.main_ids())
        .into_iter()
        .filter_map(|id| {
            let c = t.clip(id)?;
            let Content::Media { media } = &c.content else { return None };
            Some((id, t.d.project.media(*media)?.analysis.as_ref()?.loudness?, c.duration))
        })
        .collect();
    if rows.len() < 2 {
        return Ok(None);
    }
    let long: i64 = rows.iter().map(|r| r.2).sum();
    let middle = rows.iter().map(|r| r.1 * r.2 as f64).sum::<f64>() / long.max(1) as f64;
    let change: Vec<(Id, f64)> = rows.iter().map(|r| (r.0, ((middle - r.1).clamp(-15.0, 15.0) * 10.0).round() / 10.0)).collect();
    t.d.step(format!("Bring {} to the same loudness", plural(rows.len(), "clip", "clips")), format!("Measured from each file. They meet at about {middle:.0} LUFS."), 0.85).at = Some([0, s.duration()]);
    for (id, by) in change {
        t.d.run(Command::ClearKeys { clip: id, path: "audio.volume".into() })?;
        t.d.run(Command::SetParam { clip: id, path: "audio.volume".into(), value: Value::Num(by) })?;
    }
    t.done(&[])
}

/// "Pan across the photo", "move over the picture from left to right".
pub(super) fn pan(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let across = p.has("pan|pan across|pan over|scroll across|move across|glide across|move over") && !p.has("whip pan|audio|sound|voice|music|transition");
    let way = p.has("from left to right|left to right|from right to left|right to left|from top to bottom|top to bottom|from bottom to top|bottom to top|upwards|downwards");
    if !(across || way && p.has("move|animate|scroll|glide|drift|photo|picture|image|camera")) || p.has("transition|title|text|caption|captions|sound|audio|credits|slide in|wipe") {
        return Ok(None);
    }
    let ids = need!(t.need(p, Want::Picture));
    let ids = { let v = t.picture_of(&ids); if v.is_empty() { ids } else { v } };
    let s = t.seq()?;
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let upright = p.has("top|bottom|up|down|upwards|downwards");
    let back = p.has("right to left|bottom to top|upwards|up") || p.has("left") && !p.has("left to right|right");
    let zoom = 1.0 + 0.2 * strength(p).clamp(0.5, 1.5);
    let half = if upright { h } else { w } * (zoom - 1.0) / 2.0 * 0.94;
    let name = match (upright, back) {
        (false, false) => "from left to right",
        (false, true) => "from right to left",
        (true, false) => "from top to bottom",
        (true, true) => "from bottom to top",
    };
    t.d.step(format!("Move over {} {name}", t.label(&ids)), format!("At {:.0}%, so that no edge shows.", zoom * 100.0), 0.86).at = t.span(&ids);
    for id in &ids {
        let Some(c) = t.clip(*id) else { continue };
        let size = c.transform.get("scale").map_or([100.0; 2], |v| v.value.point());
        // The view goes right when the picture goes left.
        let (a, b) = if back { (-half, half) } else { (half, -half) };
        let at = |v: f64| Value::from(if upright { [0.0, v.round()] } else { [v.round(), 0.0] });
        for path in ["transform.scale", "transform.position"] {
            t.d.run(Command::ClearKeys { clip: *id, path: path.into() })?;
        }
        t.d.run(Command::SetParam { clip: *id, path: "transform.fit".into(), value: "fill".into() })?;
        t.d.run(Command::SetParam { clip: *id, path: "transform.scale".into(), value: Value::from(size.map(|v| (v * zoom).round())) })?;
        for k in keyed([(0, at(a), Ease::EaseInOut), ((c.duration - 1).max(1), at(b), Ease::Linear)]).keys {
            t.d.run(Command::SetKey { clip: *id, path: "transform.position".into(), frame: k.t, value: k.v, ease: Some(k.ease) })?;
        }
    }
    t.done(&ids)
}

/// "Bleep out the word huge", "censor the word dog".
pub(super) fn bleep(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let verb = p.has("bleep|bleep out|beep out|censor") || p.has("mute|silence") && p.has("word|words|name");
    if !verb || p.has("face|faces|plate|plates|logo|blur|pixelate|clip|music") {
        return Ok(None);
    }
    let s = t.seq()?;
    let all = query::spoken_words(&t.d.project, &s);
    if all.is_empty() {
        return Ok(say("There are no words on this timeline yet. Transcribe the clips first, then ask again."));
    }
    let from = p.find("word|words|name|says|say|said|saying").or_else(|| p.find("bleep out|beep out|bleep|censor|mute|silence")).map_or(0, |r| r.end);
    let text = p.quotes().first().map_or_else(|| raw(&p.toks[from..]), |q| q.to_string());
    if words_of(&text).is_empty() {
        return Ok(ask("Which word should be covered?", &["Remove the filler words", "Mute this clip"]));
    }
    let hits = super::film::said(&all, &text);
    if hits.is_empty() {
        return Ok(say(format!("Nobody says '{}' on this timeline.", shorten(&text, 40))));
    }
    let tone = Shelf::new(t.tools).get("censor bleep|bleep|beep", 0);
    let title = format!("{} '{}'", if tone.is_some() { "Bleep out" } else { "Mute" }, shorten(&text, 32));
    t.d.step(title, format!("{}, from the first to the last sound of the word.", if hits.len() == 1 { "Once".into() } else { plural(hits.len(), "time", "times") }), 0.88).at = Some([all[hits[0].start].start, all[hits[hits.len() - 1].end - 1].end]);
    let media = match &tone {
        Some(x) => Some((t.d.add_media(&x.item, None)?, s.settings.rate.frames_floor(x.item.info.duration).max(1), x.name.clone())),
        None => None,
    };
    for h in hits.iter().rev() {
        let (a, b) = (all[h.start].start, all[h.end - 1].end.max(all[h.start].start + 1));
        for id in t.sound_of(&[all[h.start].clip]) {
            super::edits::part_level(t, id, (a, b), 1, &|_| -96.0)?;
        }
        if let Some((media, long, name)) = &media {
            let n = (b - a).min(*long);
            let track = t.sound_track(a, a + n, "Effects")?;
            let clip = edit::NewClip { name: name.clone(), duration: Some(n), ..edit::NewClip::new(Content::Media { media: *media }, a) };
            let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
            t.d.run(Command::SetParam { clip: id, path: "audio.volume".into(), value: Value::Num(-12.0) })?;
        }
    }
    t.done(&[])
}

/// Forward and then backward, as one loop.
pub(super) fn boomerang(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("boomerang|forward and backward|forwards and backwards|forward then backward|back and forth|ping pong") || p.has("remove|delete|camera") {
        return Ok(None);
    }
    let ids = need!(t.need(p, Want::Picture));
    let ids: Vec<Id> = t.leaders(&ids).into_iter().filter(|i| t.clip(*i).is_some_and(|c| t.d.project.source_duration(&c.content).is_some())).collect();
    if ids.is_empty() {
        return Ok(say("Only video can play backwards."));
    }
    let mut made = vec![];
    for id in ids.iter().rev() {
        let Some(c) = t.clip(*id) else { continue };
        let s = t.seq()?;
        t.d.step(format!("Play {} forward and then backward", t.label(&[*id])), "A copy that plays backwards follows the clip. Clips after it move along.", 0.9).at = Some([c.start, c.end() + c.duration]);
        let all: Vec<Id> = s.clips().filter(|(_, x)| x.id == *id || c.link.is_some() && x.link == c.link).map(|(_, x)| x.id).collect();
        let main = t.main_ids().contains(id);
        if main && c.end() < s.duration() {
            t.d.run(Command::InsertSpace { sequence: s.id, at: c.end(), frames: c.duration })?;
        }
        let copies = t.d.run(Command::CopyClips { ids: all, at: c.end(), track_delta: 0, placement: Placement::Overwrite })?.created;
        let back = copies.iter().copied().find(|i| t.clip(*i).is_some_and(|x| x.content == c.content));
        let Some(back) = back else { continue };
        t.d.run(Command::SetSpeed { id: back, speed: Speed { reverse: !c.speed.reverse, ..c.speed.clone() }, ripple: false, keep_length: true, linked: true })?;
        made.extend([*id, back]);
    }
    t.done(&made)
}
