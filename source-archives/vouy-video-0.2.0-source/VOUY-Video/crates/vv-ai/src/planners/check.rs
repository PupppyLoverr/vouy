//! Looks for mistakes in a finished timeline.

use super::kit::{clock, place, plural};
use super::listen;
use super::text::shorten;
use crate::{Result, Toolbox};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use vv_core::query::merge_ranges;
use vv_core::*;
use vv_render::watch::{MISSING_SHOT, black_is_marked};

/// A problem on a timeline.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Issue {
    pub frame: i64,
    /// flash_frame, gap, black, clipping, loudness, missing_media, caption_speed, caption_short, caption_long, title_short,
    /// jump_cut, sync, silence, resolution, bars or camera_out.
    pub kind: String,
    pub message: String,
    /// Viewers will notice it.
    pub serious: bool,
}

/// Loudness that web players expect, in LUFS.
pub(crate) const TARGET: f64 = -14.0;

/// Reports flash frames, gaps, clipped sound, loudness, black frames, missing media, unreadable captions and more, in timeline order.
pub fn check_film(project: &Project, sequence: Id, tools: &dyn Toolbox) -> Result<Vec<Issue>> {
    let s = super::kit::sequence(project, sequence)?;
    let mut v: Vec<Issue> = vec![];
    let mut add = |frame: i64, kind: &str, serious: bool, message: String| v.push(Issue { frame, kind: kind.into(), message, serious });
    if s.duration() > 0 {
        picture(project, &s, &mut add);
        cameras(project, &s, &mut add);
        captions(&s, &mut add);
        sound(project, &s, tools, &mut add);
    }
    v.sort_by(|a, b| a.frame.cmp(&b.frame).then(b.serious.cmp(&a.serious)));
    Ok(v)
}

type Add<'a> = &'a mut dyn FnMut(i64, &str, bool, String);

fn picture(p: &Project, s: &Sequence, add: Add) {
    let rate = s.settings.rate;
    let fps = rate.fps();
    let end = s.duration();
    let pictures = |t: &Track| t.clips.iter().filter(|c| c.enabled && !matches!(c.content, Content::Adjustment | Content::Camera | Content::Null)).map(|c| (c.start, c.end())).collect::<Vec<_>>();
    let shown = merge_ranges(s.visible_tracks().filter(|t| t.kind == TrackKind::Video).flat_map(|t| pictures(t)).collect(), 0);
    let mut at = 0;
    if shown.is_empty() {
        add(0, "gap", false, "There is no picture on this timeline.".into());
    } else {
        for (a, b) in shown.iter().copied().chain([(end, end)]) {
            let n = a - at;
            if n > 0 && a < end && n <= rate.frames(0.12).max(2) {
                add(at, "flash_frame", true, format!("{} between two clips at {}. Close the gap.", plural(n as usize, "black frame", "black frames"), place(rate, at)));
            } else if n > 0 && a < end {
                // Half a second is a slip and two seconds are a missing shot. Between them lies a beat of black.
                let long = rate.seconds(n) >= MISSING_SHOT - 1e-6;
                let marked = black_is_marked(s, at, a);
                let more = if long && !marked { " A shot is missing. If the black is meant, put a marker named 'black' there." } else { "" };
                add(at, "gap", !marked && (long || n <= rate.frames(0.5)), format!("Nothing is on screen for {} at {}.{more}", clock(rate.seconds(n)), place(rate, at)));
            } else if n > 0 {
                add(at, "gap", n > rate.frames(1.0), format!("The picture ends at {} but the sound goes on for {}.", place(rate, at), if n < rate.frames(1.0) { plural(n as usize, "frame", "frames") } else { clock(rate.seconds(n)) }));
            }
            at = at.max(b);
        }
    }
    let mut missing: HashMap<Id, (i64, usize)> = HashMap::new();
    let mut small: HashMap<Id, (i64, f64)> = HashMap::new();
    let mut bars: Vec<i64> = vec![];
    let mut linked: HashMap<Id, Vec<(TrackKind, std::sync::Arc<Clip>)>> = HashMap::new();
    for t in &s.tracks {
        for c in t.clips.iter().filter(|c| c.enabled) {
            if let Some((m, _)) = listen::source(p, c, t.kind == TrackKind::Audio) {
                let path = std::path::Path::new(&m.path);
                if m.path.is_empty() || path.is_absolute() && !path.exists() {
                    let e = missing.entry(m.id).or_insert((c.start, 0));
                    e.0 = e.0.min(c.start);
                    e.1 += 1;
                }
                if let Some(l) = c.link {
                    linked.entry(l).or_default().push((t.kind, c.clone()));
                }
            }
        }
    }
    for (level, t) in s.visible_tracks().filter(|t| t.kind == TrackKind::Video).enumerate() {
        for (i, c) in t.clips.iter().enumerate().filter(|(_, c)| c.enabled) {
            if c.duration <= rate.frames(0.12).max(2) && !matches!(c.content, Content::Adjustment | Content::Null | Content::Camera) {
                // A white flash or a quick insert lies over a shot that goes on under it, so it is meant.
                let over = s.visible_tracks().filter(|t| t.kind == TrackKind::Video).take(level).any(|t| {
                    let under = |f: i64| t.clips.iter().find(|x| x.enabled && !matches!(x.content, Content::Adjustment | Content::Null | Content::Camera) && x.start <= f && f < x.end()).map(|x| x.id);
                    under(c.start - 1).is_some() && under(c.start - 1) == under(c.end())
                });
                // One that starts on a cut lies over the shots on both sides of it.
                let drawn = matches!(&c.content, Content::Generator { kind } if matches!(kind.as_str(), "solid" | "gradient" | "rectangle")) && {
                    let under: Vec<_> = s.visible_tracks().filter(|t| t.kind == TrackKind::Video).take(level).flat_map(|t| pictures(t)).collect();
                    merge_ranges(under, 0).iter().any(|(a, b)| *a < c.start && *b >= c.end())
                };
                if over || drawn {
                    continue;
                }
                add(c.start, "flash_frame", true, format!("'{}' is only {} long at {}.", shorten(&c.name, 30), plural(c.duration as usize, "frame", "frames"), place(rate, c.start)));
                continue;
            }
            if let Some(n) = t.clips.get(i + 1).filter(|n| n.enabled && super::talk::is_jump(p, t, c, n, rate)) {
                add(n.start, "jump_cut", false, format!("The same shot jumps at {}. A cutaway or a change of size hides it.", place(rate, n.start)));
            }
            let Some((m, offset)) = listen::source(p, c, false) else { continue };
            if m.kind == MediaKind::Audio {
                continue;
            }
            let (from, to) = (c.src_in + offset, c.src_in + offset + c.source_span(rate));
            if let Some(a) = m.analysis.as_ref().filter(|a| !a.shots.is_empty() && m.kind == MediaKind::Video && !c.speed.freeze) {
                let i = a.shots.partition_point(|x| x.end <= from + 1e-6);
                let here = &a.shots[i..a.shots.partition_point(|x| x.start < to - 1e-6).max(i)];
                if here.len() > 1 {
                    // Transitions on the edge hide a few frames of another shot no better than a cut does. Only the frames that are
                    // shown count: a part of the source that is shorter than a frame may never be seen.
                    let map = c.time_map(rate);
                    let shot = |i: i64| here.partition_point(|x| x.end <= map.at(i as f64) + offset + 1e-3);
                    let few = (0.13 * fps) as i64;
                    let head = (1..c.duration).take(few as usize).take_while(|i| shot(*i) == shot(0)).count() as i64 + 1;
                    let tail = (1..c.duration).take(few as usize).take_while(|i| shot(c.duration - 1 - i) == shot(c.duration - 1)).count() as i64 + 1;
                    if head <= few && head < c.duration {
                        add(c.start, "flash_frame", true, format!("'{}' starts with {} of another shot at {}.", shorten(&m.name, 30), plural(head as usize, "frame", "frames"), place(rate, c.start)));
                    }
                    if tail <= few && tail < c.duration {
                        add(c.end() - tail, "flash_frame", true, format!("'{}' ends with {} of another shot at {}.", shorten(&m.name, 30), plural(tail as usize, "frame", "frames"), place(rate, c.end())));
                    }
                }
                let dark: f64 = here.iter().filter(|x| x.brightness < 0.015 && x.color.iter().all(|v| *v < 0.03)).map(|x| x.end.min(to) - x.start.max(from)).sum();
                if !here.is_empty() && dark > (to - from) * 0.9 {
                    add(c.start, "black", true, format!("'{}' is almost black at {}.", shorten(&m.name, 30), place(rate, c.start)));
                }
            }
            let scale = c.transform.get("scale").map_or(1.0, |q| q.keys.iter().map(|k| k.v.point()[0]).fold(q.value.point()[0], f64::max) / 100.0);
            let fit = c.transform.get("fit").map(|q| q.value.text()).unwrap_or_else(|| "fit".into());
            let real = super::look::upright(m);
            if real[0] > 0.0 && fit != "none" {
                let size = super::look::layer(m, &s.settings, fit == "fill");
                let zoom = size[0] / real[0] * scale;
                if zoom > 1.7 {
                    let e = small.entry(m.id).or_insert((c.start, zoom));
                    *e = (e.0.min(c.start), e.1.max(zoom));
                }
                let least = c.transform.get("scale").map_or(1.0, |q| q.keys.iter().map(|k| k.v.point()[0]).fold(if q.keys.is_empty() { q.value.point()[0] } else { f64::MAX }, f64::min) / 100.0);
                let open = size[0] * least < s.settings.width as f64 - 4.0 || size[1] * least < s.settings.height as f64 - 4.0;
                let lone = !s.tracks.iter().any(|o| o.id != t.id && o.kind == TrackKind::Video && !o.hidden && o.clips.iter().any(|x| x.enabled && x.start <= c.start && x.end() >= c.end()));
                if open && fit == "fit" && lone && least > 0.9 {
                    bars.push(c.start);
                }
            }
        }
        for c in t.clips.iter().filter(|c| c.enabled && matches!(&c.content, Content::Generator { kind } if kind == "title")) {
            let text = c.params.get("text").map(|q| q.value.text()).unwrap_or_default();
            let words = text.split_whitespace().count();
            let need = (0.4 + 0.28 * words as f64).max(0.8);
            if words > 0 && rate.seconds(c.duration) < need {
                add(c.start, "title_short", false, format!("'{}' is shown for {}, which is too short to read. Give it {}.", shorten(&text, 30), clock(rate.seconds(c.duration)), clock(need.ceil())));
            }
        }
    }
    for (id, (at, n)) in missing {
        let name = p.media(id).map_or("", |m| m.name.as_str());
        add(at, "missing_media", true, format!("The file of '{name}' is missing. It is used {}. Find it again in Footage.", if n == 1 { "once".into() } else { plural(n, "time", "times") }));
    }
    for (id, (at, zoom)) in small {
        let name = p.media(id).map_or("", |m| m.name.as_str());
        add(at, "resolution", false, format!("'{name}' is enlarged to {:.0}% and may look soft.", zoom * 100.0));
    }
    if let Some(first) = bars.iter().min() {
        add(*first, "bars", false, format!("{} black bars because the shape does not fit the frame. Set Fit to Fill to remove them.", if bars.len() == 1 { "1 clip has".into() } else { format!("{} clips have", bars.len()) }));
    }
    for (_, clips) in linked {
        for (_, a) in clips.iter().filter(|c| c.0 == TrackKind::Audio) {
            let Some((_, b)) = clips.iter().find(|(k, c)| *k == TrackKind::Video && c.content == a.content && c.start < a.end() && c.end() > a.start) else { continue };
            if !a.speed.is_normal() || !b.speed.is_normal() {
                continue;
            }
            let off = (a.start as f64 - a.src_in * fps) - (b.start as f64 - b.src_in * fps);
            if off.abs() >= 0.9 {
                add(a.start.max(b.start), "sync", off.abs() > 1.5, format!("The sound of '{}' is {} {} the picture at {}.", shorten(&b.name, 30), plural(off.abs().round() as usize, "frame", "frames"), if off > 0.0 { "behind" } else { "ahead of" }, place(rate, a.start)));
            }
        }
    }
}

/// Parts of a camera clip that go on after their camera stopped, or begin before it ran. There its nearest picture stands still.
fn cameras(p: &Project, s: &Sequence, add: Add) {
    let rate = s.settings.rate;
    for c in s.tracks_of(TrackKind::Video).filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        let Content::Multicam { multicam, angle } = c.content else { continue };
        let Some(a) = p.multicam(multicam).and_then(|m| m.angles.get(angle)) else { continue };
        let Some(long) = p.media(a.media).filter(|m| m.kind == MediaKind::Video).map(|m| m.info.duration).filter(|d| *d > 0.0) else { continue };
        let map = c.time_map(rate);
        // A frame or so aside is no matter.
        let slack = 1.5 / rate.fps();
        let gone = |i: i64| !(-slack..long + slack).contains(&(map.at(i as f64) + a.offset));
        // The time in the file only goes one way, so the ends tell of all between them.
        if !gone(0) && !gone(c.duration - 1) {
            continue;
        }
        let Some(first) = (0..c.duration).find(|i| gone(*i)) else { continue };
        add(c.start + first, "camera_out", true, format!("Camera {} is not running at {}, so its picture stands still. Cut to another camera there.", angle + 1, place(rate, c.start + first)));
    }
}

fn captions(s: &Sequence, add: Add) {
    let rate = s.settings.rate;
    let tall = s.settings.height > s.settings.width;
    let most = if tall { 56 } else { 90 };
    for t in s.tracks_of(TrackKind::Caption).filter(|t| !t.hidden) {
        let lines: Vec<(&Clip, usize)> = t.clips.iter().filter(|c| c.enabled).map(|c| (&**c, c.params.get("text").map(|q| q.value.text()).unwrap_or_else(|| c.name.clone()).chars().filter(|c| !c.is_whitespace()).count())).collect();
        for (i, (c, n)) in lines.iter().enumerate() {
            // Captions of a few words are read together with their neighbours.
            let (mut a, mut b, mut chars) = (i, i, *n);
            while rate.seconds(lines[b].0.end() - lines[a].0.start) < 1.6 {
                if b + 1 < lines.len() && lines[b + 1].0.start - lines[b].0.end() <= rate.frames(0.1) {
                    b += 1;
                    chars += lines[b].1;
                } else if a > 0 && lines[a].0.start - lines[a - 1].0.end() <= rate.frames(0.1) {
                    a -= 1;
                    chars += lines[a].1;
                } else {
                    break;
                }
            }
            let secs = rate.seconds(lines[b].0.end() - lines[a].0.start).max(0.01);
            let speed = chars as f64 / secs;
            if secs < 0.6 {
                add(c.start, "caption_short", false, format!("The caption at {} is only on screen for {}.", place(rate, c.start), clock(secs)));
            } else if speed > 21.0 {
                add(c.start, "caption_speed", speed > 27.0, format!("The caption at {} needs {speed:.0} letters a second. Most people read up to 17.", place(rate, c.start)));
            }
            if *n > most {
                add(c.start, "caption_long", false, format!("The caption at {} has {n} letters. Split it into shorter lines.", place(rate, c.start)));
            }
        }
    }
}

fn sound(p: &Project, s: &Sequence, tools: &dyn Toolbox, add: Add) {
    let rate = s.settings.rate;
    let heard: Vec<(i64, i64)> = s.audible_tracks().flat_map(|t| t.clips.iter().filter(|c| c.enabled).map(|c| (c.start, c.end()))).collect();
    if heard.is_empty() {
        add(0, "silence", false, "The film has no sound.".into());
        return;
    }
    let mut at = 0;
    for (a, b) in merge_ranges(heard, 0) {
        if a - at >= rate.frames(0.5).max(1) {
            add(at, "silence", at > 0, format!("There is no sound at all for {} at {}.", clock(rate.seconds(a - at)), place(rate, at)));
        }
        at = b;
    }
    if s.duration() - at >= rate.frames(1.0) {
        add(at, "silence", false, format!("The sound ends at {}, {} before the picture.", place(rate, at), clock(rate.seconds(s.duration() - at))));
    }
    let mix = listen::mix(p, s, tools);
    let mut told: HashSet<Id> = HashSet::new();
    for (id, frame) in mix.flat {
        if told.insert(id) {
            let name = p.media(id).map_or("", |m| m.name.as_str());
            add(frame, "clipping", true, format!("'{name}' was recorded too loud and sounds distorted at {}.", place(rate, frame)));
        }
    }
    for (frame, peak) in mix.over.into_iter().take(50) {
        add(frame, "clipping", true, format!("The mix is about {:.0} dB too loud at {}. Lower a track or add a limiter.", (20.0 * peak.log10()).max(1.0), place(rate, frame)));
    }
    if let Some(l) = mix.lufs {
        let off = l - TARGET;
        if off.abs() > 3.0 {
            let (word, serious) = if off < 0.0 { ("quiet", off < -9.0) } else { ("loud", off > 5.0) };
            add(0, "loudness", serious, format!("The film is {word}: about {l:.0} LUFS. Web players aim at {TARGET:.0} LUFS."));
        }
    }
}
