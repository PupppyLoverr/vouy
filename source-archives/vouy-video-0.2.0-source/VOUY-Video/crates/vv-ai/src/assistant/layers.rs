//! Pictures over the film, logos, empty screens and marks along the timeline.

use super::edits::{ask, say};
use super::names;
use super::scope::{Did, Talk, Want, is_text};
use super::words::{Kind, Phrase};
use crate::Result;
use crate::planners::kit::{clock, map, place, plural};
use crate::planners::listen::timeline_grid;
use crate::planners::music::main_track;
use crate::planners::text::{capital, shorten};
use vv_core::edit::NewClip;
use vv_core::*;
use vv_library::arrange;

const PUT: &str = "add|put|place|show|insert|use|overlay|lay|make|do|give|create|want|need";

/// Position in pixels for something in a corner that covers `size` pixels, with a margin to the edge.
fn corner(p: &Phrase, w: f64, h: f64, size: [f64; 2], usual: (f64, f64)) -> ([f64; 2], &'static str) {
    let x = if p.has("left") { -1.0 } else if p.has("right") { 1.0 } else if p.has("center|middle") { 0.0 } else { usual.0 };
    let y = if p.has("top|upper") { -1.0 } else if p.has("bottom|lower") { 1.0 } else if p.has("center|middle") { 0.0 } else { usual.1 };
    let at = arrange::beside(w, h, size, [x, y]);
    let name = match (x as i32, y as i32) {
        (-1, -1) => "in the top left",
        (1, -1) => "in the top right",
        (-1, 1) => "in the bottom left",
        (1, 1) => "in the bottom right",
        (-1, _) => "on the left",
        (1, _) => "on the right",
        (_, -1) => "at the top",
        (_, 1) => "at the bottom",
        _ => "in the middle",
    };
    (at, name)
}

/// "Put the forest clip on top of the interview", "picture in picture with the holiday clip".
pub(super) fn over(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let pip = p.has("picture in picture|small window|as a small|small in the corner");
    let above = p.find("on top of|over the top of|over|above|as an overlay|as overlay|on top");
    // "Cut to the photo from 0:31 to 0:34"
    let shown = p.has("cut to|cut away to|switch to|show|insert|display") && t.range(p, None).is_some();
    let above = above.or_else(|| p.find("from|between|for").filter(|r| shown && r.start > 0));
    if !(pip || shown || above.is_some() && p.has(PUT)) || p.has("title|titles|text|caption|captions|subtitles|music|song|sound|sounds|transition|transitions|voiceover|narration|effect|filter|track|fade|over and over|all over|start over|seconds|zoom|bars") {
        return Ok(None);
    }
    let cut = above.clone().filter(|r| r.start > 0).unwrap_or(p.toks.len()..p.toks.len());
    let part = |r: std::ops::Range<usize>| Phrase { toks: p.toks[r].to_vec(), inherited: false };
    let object = part(0..cut.start);
    let mut file = t.files(&object, false).first().copied();
    let images: Vec<Id> = t.d.project.media.iter().filter(|m| m.kind == MediaKind::Image).map(|m| m.id).collect();
    if file.is_none() && object.has("photo|picture|image") && !pip && images.len() == 1 {
        file = images.first().copied();
    }
    if file.is_none() && object.has("this file|selected|these|this") && above.is_some() {
        file = t.focus.media.first().copied();
    }
    let Some(m) = file.and_then(|f| t.d.project.media(f).cloned()) else { return Ok(None) };
    let s = t.seq()?;
    let (rate, end) = (s.settings.rate, s.duration());
    if end == 0 {
        return Ok(None);
    }
    let below = t.clips(&part(cut.end.min(p.toks.len())..p.toks.len()), Want::Picture);
    let under = if below.named || below.selected { t.span(&below.ids) } else { None };
    let clock_at = p.first(|k| if let Kind::Clock(c) = k { Some(rate.frames(c)) } else { None });
    let from = t.range(p, None).map(|r| r.0).or(clock_at).or_else(|| under.map(|u| u[0])).or_else(|| t.point(p)).unwrap_or(t.focus.playhead).clamp(0, end - 1);
    let whole = if m.kind == MediaKind::Image || m.info.duration <= 0.0 { rate.frames(5.0) } else { rate.frames_floor(m.info.duration) };
    let stop = t.range(p, None).map(|r| r.1).or_else(|| under.map(|u| u[1])).filter(|b| *b > from).unwrap_or(end);
    let n = p.length(rate.fps()).map_or(whole, |l| rate.frames(l)).min(whole).min(stop - from).max(1);
    let small = pip || p.has("corner|small|smaller|top left|top right|bottom left|bottom right");
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let size = p.percent().map_or_else(|| arrange::small_size(w, h), |v| v / 100.0).clamp(0.05, 1.0);
    let shown = arrange::covers(&t.d.project, &Content::Media { media: m.id }, w, h).map(|v| v * size);
    let (at, spot) = corner(p, w, h, shown, (1.0, 1.0));
    t.d.step(format!("Show '{}' {}", shorten(&m.name, 32), if small { format!("small {spot}") } else { "over the film".into() }), format!("From {} for {}. Only the picture is used, so the film keeps its sound.", place(rate, from), clock(rate.seconds(n))), 0.88).at = Some([from, from + n]);
    let track = t.top_track(from, from + n, Some("Overlay"))?;
    let transform = if small { map([("scale", Value::from([size * 100.0; 2])), ("position", Value::from(at))]) } else { ParamMap::new() };
    let clip = NewClip { name: m.name.clone(), duration: Some(n), transform, ..NewClip::new(Content::Media { media: m.id }, from) };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
    t.done(&[id])
}

/// A logo or watermark from the files, over the whole film.
pub(super) fn logo(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    if !p.has("logo|watermark") || !p.has(PUT) || !p.quotes().is_empty() || p.has("text|title|saying|remove|delete|hide|blur|animate|to the logo|on the logo") {
        return Ok(None);
    }
    let named = |m: &&std::sync::Arc<MediaItem>| m.kind == MediaKind::Image && ["logo", "watermark", "brand", "icon"].iter().any(|w| m.name.to_lowercase().contains(w) || m.tags.iter().any(|t| t == w));
    let chosen = t.focus.media.iter().filter_map(|i| t.d.project.media(*i)).find(|m| m.kind == MediaKind::Image);
    let Some(m) = chosen.or_else(|| t.d.project.media.iter().find(named)).cloned() else {
        return Ok(say("There is no logo in this project yet. Import the picture, select it in the browser and ask again. A picture with 'logo' in its name is found by itself."));
    };
    let s = t.seq()?;
    let end = s.duration();
    if end == 0 {
        return Ok(say("There is nothing on the timeline yet. Add some clips first."));
    }
    let (a, b) = t.range(p, None).unwrap_or((0, end));
    let mark = p.has("watermark");
    let size = p.percent().map_or(if p.has("big|bigger|large") { 0.24 } else { 0.14 }, |v| v / 100.0).clamp(0.02, 1.0);
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let shown = arrange::covers(&t.d.project, &Content::Media { media: m.id }, w, h).map(|v| v * size);
    let (at, spot) = corner(p, w, h, shown, (1.0, if mark { 1.0 } else { -1.0 }));
    t.d.step(format!("Show '{}' {spot}", shorten(&m.name, 32)), if mark { "Small and half transparent, with a margin to the edge." } else { "Small, with a margin to the edge." }, 0.9).at = Some([a, b]);
    let track = t.top_track(a, b, Some("Logo"))?;
    let mut transform = map([("scale", Value::from([size * 100.0; 2])), ("position", Value::from(at))]);
    if mark {
        transform.insert("opacity".into(), 55.0.into());
    }
    let clip = NewClip { name: m.name.clone(), duration: Some(b - a), transform, ..NewClip::new(Content::Media { media: m.id }, a) };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
    t.done(&[id])
}

/// "Add a black screen for 2 seconds at the start": a colour between the clips, for which the others make room.
pub(super) fn blank(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let screen = p.has("black screen|white screen|blank screen|empty screen|colored screen|black frame|black slide|white slide|blank slide|seconds of black|second of black|of black|of white|black for|black pause|black gap") || p.has("screen|slide") && names::color(p).is_some() && p.length(t.fps()).is_some();
    if !screen || !p.has("add|insert|put|place|create|make|start with|end with|begin with|open with") || p.has("fade|dissolve|title|text|remove|delete|fill|split screen|full screen|bars|and white|behind|background|over") {
        return Ok(None);
    }
    let s = t.seq()?;
    let (rate, end) = (s.settings.rate, s.duration());
    let n = p.length(rate.fps()).map_or(rate.frames(2.0), |l| rate.frames(l)).max(1);
    let at = if p.has("start with|begin with|open with") { 0 } else if p.has("end with") { end } else { t.point(&without_lengths(p)).unwrap_or(t.focus.playhead) }.clamp(0, end);
    let (name, hex) = names::color(p).map_or(("black", "#000000"), |c| (c.0, c.1));
    let hex = if name == "black" { "#000000" } else { hex };
    let track = match main_track(&s).map(|t| t.id).or_else(|| s.tracks_of(TrackKind::Video).next().map(|t| t.id)) {
        Some(t) => t,
        None => return Ok(None),
    };
    t.d.step(format!("Add {} of {name} at {}", clock(rate.seconds(n)), if at >= end { "the end".into() } else { place(rate, at) }), if at < end { "The clips after it move back." } else { "" }, 0.92).at = Some([at, at + n]);
    if at < end {
        t.d.run(Command::InsertSpace { sequence: s.id, at, frames: n })?;
    }
    let clip = NewClip { name: format!("{} screen", capital(name)), duration: Some(n), params: map([("color", hex.into())]), ..NewClip::new(Content::Generator { kind: "solid".into() }, at) };
    let id = t.d.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?.first();
    t.done(&[id])
}

/// "For 2 seconds" is a length, so it must not be read as a place.
fn without_lengths(p: &Phrase) -> Phrase {
    Phrase { toks: p.toks.iter().filter(|k| !matches!(k.kind, Kind::Time(_) | Kind::Frames(_))).cloned().collect(), inherited: p.inherited }
}

/// Markers on every beat, and chapters.
pub(super) fn marks(t: &mut Talk, p: &Phrase) -> Result<Option<Did>> {
    let make = p.has("add|put|place|set|mark|drop|create|insert|make|give|generate");
    let beats = p.has("marker|markers|mark") && p.has("beat|beats|downbeat|downbeats|bar|bars");
    let chapters = (p.word("chapters") || p.has("chapter markers")) && !p.has("card|cards|text");
    if !make || !(beats || chapters) || p.has("remove|delete|clear") {
        return Ok(None);
    }
    let s = t.seq()?;
    let (rate, end) = (s.settings.rate, s.duration());
    if end == 0 {
        return Ok(say("There is nothing on the timeline yet. Add some clips first."));
    }
    if beats {
        let Some(g) = timeline_grid(&t.d.project, &s, t.tools) else { return Ok(say("There is no music on this timeline, so there are no beats to mark.")) };
        let bars = p.has("downbeat|downbeats|bar|bars");
        let mut at: Vec<i64> = if bars { &g.downbeats } else { &g.beats }.iter().map(|b| rate.frames_floor(*b)).filter(|f| *f < end).collect();
        at.dedup();
        if at.is_empty() {
            return Ok(say("No beat was found in the music."));
        }
        let all = at.len();
        at.truncate(3000);
        t.d.step(format!("Add {}", plural(at.len(), "marker", "markers")), if bars { "One on the first beat of every bar." } else { "One on every beat of the music." }, 0.93).at = Some([at[0], at[at.len() - 1] + 1]);
        for f in &at {
            t.d.run(Command::AddMarker { sequence: s.id, frame: *f, name: if bars { "Bar" } else { "Beat" }.into(), note: String::new(), color: 0, duration: 0 })?;
        }
        if all > at.len() {
            t.d.warn(format!("Only the first {} beats got a marker.", at.len()));
        }
        if !g.steady {
            t.d.warn("The music has no steady beat, so check these markers by ear.");
        }
        return t.done(&[]);
    }
    // Large titles first, then changes of footage. Video sites want ten seconds at least.
    let least = rate.frames(10.0).max(1);
    let frame = s.settings.height.min(s.settings.width) as f64;
    let mut heads: Vec<(i64, String)> = s
        .tracks_of(TrackKind::Video)
        .flat_map(|x| x.clips.iter())
        .filter(|c| c.enabled && is_text(c) && c.params.get("size").map_or(120.0, |v| v.value.num()) >= frame * 0.07)
        .map(|c| (c.start, c.params.get("text").map(|v| v.value.text()).unwrap_or_default().replace('\n', " ")))
        .filter(|c| !c.1.trim().is_empty())
        .collect();
    heads.sort();
    let spread = |heads: Vec<(i64, String)>| {
        let mut out: Vec<(i64, String)> = vec![];
        for (f, name) in heads {
            match out.last().map(|l| l.0) {
                None if f >= least => out.extend([(0, "Start".to_string()), (f, name)]),
                None => out.push((0, name)),
                Some(l) if f - l >= least && end - f >= least.min(end / 4) => out.push((f, name)),
                _ => {}
            }
        }
        out
    };
    let mut out = spread(heads);
    let titles = out.len() > 1;
    if !titles {
        let mut before = None;
        let mut heads = vec![];
        for c in t.main() {
            let source = if let Content::Media { media } = &c.content { Some(*media) } else { None };
            if source.is_some() && source != before {
                let name = source.and_then(|m| t.d.project.media(m)).map(|m| m.name.clone()).unwrap_or_default();
                let name = name.rsplit_once('.').map_or(name.as_str(), |n| n.0).replace(['_', '-'], " ");
                heads.push((c.start, capital(name.trim())));
            }
            before = source;
        }
        out = spread(heads);
    }
    if out.len() < 2 {
        return Ok(ask("This film has no clear parts to make chapters from. Where should a chapter start?", &["Add a marker here called \"Chapter 2\"", "Add a chapter title saying \"Part one\""]));
    }
    t.d.step(format!("Add {}", plural(out.len(), "chapter marker", "chapter markers")), if titles { "One at each title, at least 10 seconds apart." } else { "One where the footage changes, at least 10 seconds apart. Rename them as you like." }, if titles { 0.85 } else { 0.65 }).at = Some([0, end]);
    for (f, name) in out {
        t.d.run(Command::AddMarker { sequence: s.id, frame: f, name: shorten(&name, 60), note: String::new(), color: 2, duration: 0 })?;
    }
    t.done(&[])
}
