//! Short JSON views of the project for models. Times are seconds unless a name says frames.

use crate::args::{Clock, round};
use serde_json::{Map, Value, json};
use vv_core::{Clip, Content, Effect, Marker, MediaItem, MediaKind, Param, ParamMap, Project, Sequence, SequenceSettings, Track, TrackKind};

fn put(m: &mut Value, key: &str, v: Value) {
    m[key] = v;
}

pub fn kind(t: TrackKind) -> &'static str {
    match t {
        TrackKind::Video => "video",
        TrackKind::Audio => "audio",
        TrackKind::Caption => "caption",
    }
}

/// Who set the lock of a track: user for the person, or the name of the assistant or agent.
fn locker(t: &Track) -> &str {
    if t.locked_by.is_empty() { crate::PERSON } else { &t.locked_by }
}

pub fn media_kind(k: MediaKind) -> &'static str {
    match k {
        MediaKind::Video => "video",
        MediaKind::Audio => "audio",
        MediaKind::Image => "image",
    }
}

pub fn settings(s: &SequenceSettings) -> Value {
    json!({ "width": s.width, "height": s.height, "fps": round(s.rate.fps()), "color": s.color, "sample_rate": s.sample_rate })
}

pub fn media(m: &MediaItem, offline: bool) -> Value {
    let mut v = json!({ "id": m.id, "name": m.name, "kind": media_kind(m.kind) });
    if m.kind != MediaKind::Image {
        put(&mut v, "seconds", round(m.info.duration).into());
    }
    if m.kind != MediaKind::Audio {
        put(&mut v, "size", json!([m.info.width, m.info.height]));
    }
    if m.kind == MediaKind::Video {
        put(&mut v, "fps", round(m.info.rate.fps()).into());
        put(&mut v, "has_sound", m.info.has_audio.into());
    }
    if offline {
        put(&mut v, "offline", true.into());
    }
    if !m.tags.is_empty() {
        put(&mut v, "tags", json!(m.tags));
    }
    if m.rating > 0 {
        put(&mut v, "rating", m.rating.into());
    }
    if let Some(b) = m.bin {
        put(&mut v, "bin", b.into());
    }
    if m.proxy.is_some() {
        put(&mut v, "proxy", true.into());
    }
    put(&mut v, "analysed", m.analysis.is_some().into());
    put(&mut v, "transcribed", m.transcript.is_some().into());
    v
}

pub fn media_full(m: &MediaItem, offline: bool) -> Value {
    let mut v = media(m, offline);
    put(&mut v, "path", m.path.clone().into());
    put(&mut v, "file", json!({
        "video_codec": m.info.video_codec, "audio_codec": m.info.audio_codec, "container": m.info.container, "bit_rate": m.info.bit_rate,
        "size_bytes": m.info.size_bytes, "channels": m.info.channels, "sample_rate": m.info.sample_rate, "pixel_format": m.info.pixel_format,
        "color_transfer": m.info.color_transfer, "has_alpha": m.info.has_alpha, "rotation": m.info.rotation,
    }));
    if let Some(c) = &m.credit {
        put(&mut v, "credit", json!({ "author": c.author, "license": c.license, "source": c.source }));
    }
    if let Some(a) = &m.analysis {
        let shots: Vec<Value> = a
            .shots
            .iter()
            .enumerate()
            .map(|(i, s)| {
                json!({ "index": i, "start": round(s.start), "end": round(s.end), "score": round(s.score as f64), "camera": s.camera, "tags": s.tags, "faces": s.faces.len(), "focus": s.focus.map(|f| round(f as f64)), "motion": round(s.motion as f64), "brightness": round(s.brightness as f64) })
            })
            .collect();
        put(&mut v, "shots", shots.into());
        if let Some(l) = a.loudness {
            put(&mut v, "loudness_lufs", round(l).into());
        }
        if let Some(b) = a.bpm {
            put(&mut v, "bpm", round(b).into());
            put(&mut v, "beats", a.beats.len().into());
        }
        if !a.silences.is_empty() {
            put(&mut v, "pauses", a.silences.len().into());
        }
    }
    if let Some(t) = &m.transcript {
        let text: Vec<&str> = t.words.iter().map(|w| w.text.as_str()).collect();
        put(&mut v, "transcript", json!({ "language": t.language, "words": t.words.len(), "text": clip_text(&text.join(" "), 4000), "engine": t.engine }));
    }
    v
}

/// Cuts long text and says so.
pub fn clip_text(t: &str, max: usize) -> String {
    if t.chars().count() <= max {
        return t.into();
    }
    t.chars().take(max).collect::<String>() + " [cut short]"
}

fn param(p: &Param, clock: &Clock) -> Value {
    if p.keys.is_empty() && p.expr.is_none() {
        return json!(p.value);
    }
    let mut v = json!({ "value": p.value });
    if !p.keys.is_empty() {
        let keys: Vec<Value> = p.keys.iter().map(|k| json!({ "time": clock.seconds(k.t), "value": k.v, "ease": k.ease })).collect();
        put(&mut v, "keys", keys.into());
    }
    if let Some(e) = &p.expr {
        put(&mut v, "expression", e.clone().into());
    }
    v
}

pub fn params(m: &ParamMap, clock: &Clock) -> Value {
    Value::Object(m.iter().map(|(k, p)| (k.clone(), param(p, clock))).collect::<Map<_, _>>())
}

fn effect(e: &Effect, full: bool, clock: &Clock) -> Value {
    let mut v = json!({ "id": e.id, "kind": e.kind });
    if !e.enabled {
        put(&mut v, "enabled", false.into());
    }
    if full {
        put(&mut v, "params", params(&e.params, clock));
        if !e.masks.is_empty() {
            put(&mut v, "masks", json!(e.masks));
        }
    }
    v
}

/// What a clip shows, in few words.
pub fn content(p: &Project, c: &Clip) -> Value {
    match &c.content {
        Content::Media { media } => json!({ "type": "media", "media": media, "name": p.media(*media).map_or("missing", |m| m.name.as_str()) }),
        Content::Generator { kind } => json!({ "type": "generator", "generator": kind }),
        Content::Sequence { sequence } => match p.title_of(c) {
            Some(t) => {
                let layers: Vec<Value> = t
                    .clips()
                    .map(|(_, l)| {
                        let mut v = json!({ "id": l.id, "name": clip_text(&l.name, 40) });
                        if let Content::Generator { kind } = &l.content {
                            put(&mut v, "generator", kind.clone().into());
                        }
                        if let Some(text) = l.text() {
                            put(&mut v, "text", clip_text(&text, 200).into());
                        }
                        v
                    })
                    .collect();
                json!({ "type": "title", "sequence": sequence, "layers": layers })
            }
            None => json!({ "type": "sequence", "sequence": sequence, "name": p.sequence(*sequence).map_or("missing", |s| s.name.as_str()) }),
        },
        Content::Multicam { multicam, angle } => json!({ "type": "multicam", "multicam": multicam, "angle": angle }),
        Content::Adjustment => json!({ "type": "adjustment" }),
        Content::Camera => json!({ "type": "camera" }),
        Content::Null => json!({ "type": "null" }),
        Content::Caption { .. } => json!({ "type": "caption" }),
    }
}

pub fn clip(p: &Project, s: &Sequence, t: &Track, c: &Clip, full: bool) -> Value {
    let rate = s.settings.rate;
    let clock = Clock { rate, end: c.duration, playhead: 0 };
    let at = Clock { rate, end: s.duration(), playhead: 0 };
    let mut v = json!({ "id": c.id, "name": c.name, "start": at.seconds(c.start), "end": at.seconds(c.end()), "frames": [c.start, c.end()], "content": content(p, c) });
    if full {
        put(&mut v, "track", t.id.into());
        put(&mut v, "sequence", s.id.into());
    }
    if matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }) {
        put(&mut v, "source", json!([round(c.src_in), round(c.src_in + c.source_span(rate))]));
    }
    if let Some(text) = c.params.get("text") {
        put(&mut v, "text", clip_text(&text.value.text(), 200).into());
    } else if let Some(text) = p.title_of(c).and_then(|_| p.title_text(c)) {
        put(&mut v, "text", clip_text(&text, 200).into());
    }
    if !c.speed.is_normal() {
        put(&mut v, "speed", json!(c.speed));
    }
    if !c.enabled {
        put(&mut v, "enabled", false.into());
    }
    if !c.effects.is_empty() {
        put(&mut v, "effects", c.effects.iter().map(|e| effect(e, full, &clock)).collect());
    }
    if !c.audio.effects.is_empty() {
        put(&mut v, "audio_effects", c.audio.effects.iter().map(|e| effect(e, full, &clock)).collect());
    }
    if let Some(l) = c.link {
        put(&mut v, "link", l.into());
    }
    if let Some(g) = c.group {
        put(&mut v, "group", g.into());
    }
    if full {
        put(&mut v, "params", params(&c.params, &clock));
        put(&mut v, "transform", params(&c.transform, &clock));
        put(&mut v, "audio", params(&c.audio.params, &clock));
        put(&mut v, "blend", json!(c.blend));
        put(&mut v, "three_d", c.three_d.into());
        put(&mut v, "motion_blur", c.motion_blur.into());
        if let Some(x) = c.parent {
            put(&mut v, "parent", x.into());
        }
        if !c.note.is_empty() {
            put(&mut v, "note", c.note.clone().into());
        }
        if !c.masks.is_empty() {
            put(&mut v, "masks", c.masks.iter().map(|m| json!({ "id": m.id, "name": m.name, "shape": m.shape, "mode": m.mode, "invert": m.invert, "cuts_layer": m.cuts_layer, "params": params(&m.params, &clock) })).collect());
        }
        if let Some(g) = &c.graph {
            put(&mut v, "graph", json!(g));
        }
    } else if !c.masks.is_empty() {
        put(&mut v, "masks", c.masks.len().into());
    }
    v
}

pub fn track(p: &Project, s: &Sequence, t: &Track, range: Option<(i64, i64)>, full: bool) -> Value {
    let at = Clock { rate: s.settings.rate, end: s.duration(), playhead: 0 };
    let inside = |a: i64, b: i64| range.is_none_or(|(x, y)| a < y && b > x);
    let clips: Vec<Value> = t.clips.iter().filter(|c| inside(c.start, c.end())).map(|c| clip(p, s, t, c, full)).collect();
    let mut v = json!({ "id": t.id, "kind": kind(t.kind), "name": t.name, "group": t.group().key(), "clips": clips });
    for (k, on) in [("locked", t.locked), ("muted", t.muted), ("solo", t.solo), ("hidden", t.hidden)] {
        if on {
            put(&mut v, k, true.into());
        }
    }
    if t.locked {
        put(&mut v, "locked_by", locker(t).into());
    }
    if !t.channel.params.is_empty() {
        put(&mut v, "sound", params(&t.channel.params, &at));
    }
    if !t.channel.effects.is_empty() {
        put(&mut v, "effects", t.channel.effects.iter().map(|e| effect(e, full, &at)).collect());
    }
    let transitions: Vec<Value> = t
        .transitions
        .iter()
        .filter_map(|x| {
            let (a, b) = t.transition_span(x)?;
            inside(a, b).then(|| json!({ "id": x.id, "kind": x.kind, "left": x.left, "right": x.right, "start": at.seconds(a), "end": at.seconds(b) }))
        })
        .collect();
    if !transitions.is_empty() {
        put(&mut v, "transitions", transitions.into());
    }
    v
}

pub fn marker(m: &Marker, at: &Clock) -> Value {
    let mut v = json!({ "id": m.id, "time": at.seconds(m.frame), "name": m.name, "note": m.note, "color": m.color });
    if m.duration > 0 {
        put(&mut v, "seconds", at.seconds(m.duration).into());
    }
    v
}

/// Scenes that have a frame in the range, or all of them, each with its number in the film, and the chapters they are in.
pub fn scenes(s: &Sequence, range: Option<(i64, i64)>) -> (Vec<Value>, Vec<Value>) {
    let at = Clock { rate: s.settings.rate, end: s.duration(), playhead: 0 };
    let inside = |a: i64, b: i64| range.is_none_or(|(x, y)| a < y && b > x);
    let list: Vec<Value> = s
        .scenes
        .iter()
        .enumerate()
        .filter(|(_, x)| inside(x.start, x.end()))
        .map(|(i, x)| {
            let mut v = json!({ "id": x.id, "number": i + 1, "name": clip_text(&x.name, 60), "start": at.seconds(x.start), "end": at.seconds(x.end()) });
            if let Some(c) = x.chapter {
                put(&mut v, "chapter", c.into());
            }
            if !x.note.is_empty() {
                put(&mut v, "note", clip_text(&x.note, 300).into());
            }
            v
        })
        .collect();
    let chapters: Vec<Value> = s
        .chapters
        .iter()
        .filter_map(|c| {
            let (a, b) = s.chapter_range(c.id)?;
            let own = s.scenes.iter().filter(|x| x.chapter == Some(c.id)).count();
            inside(a, b).then(|| json!({ "id": c.id, "name": clip_text(&c.name, 60), "start": at.seconds(a), "end": at.seconds(b), "scenes": own }))
        })
        .collect();
    (list, chapters)
}

/// No answer about a timeline is longer than this many characters. Longer ones stop early and say where to read on.
pub const LONGEST: usize = 20_000;

/// Round lengths for the stretches of a map.
const PART_SECONDS: [f64; 9] = [10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0];

/// A map of a sequence that stays small however long the film is: tracks with their groups and counts, scenes, chapters,
/// markers and a count of clips for each stretch of time.
pub fn outline(p: &Project, s: &Sequence) -> Value {
    let rate = s.settings.rate;
    let at = Clock { rate, end: s.duration(), playhead: 0 };
    let tracks: Vec<Value> = s
        .tracks
        .iter()
        .map(|t| {
            let mut v = json!({ "id": t.id, "kind": kind(t.kind), "name": t.name, "group": t.group().key(), "clips": t.clips.len() });
            if let (Some(a), Some(b)) = (t.clips.first(), t.clips.last()) {
                put(&mut v, "first", at.seconds(a.start).into());
                put(&mut v, "last", at.seconds(b.end()).into());
            }
            for (k, on) in [("locked", t.locked), ("muted", t.muted), ("solo", t.solo), ("hidden", t.hidden)] {
                if on {
                    put(&mut v, k, true.into());
                }
            }
            if t.locked {
                put(&mut v, "locked_by", locker(t).into());
            }
            for (k, n) in [("transitions", t.transitions.len()), ("effects", t.channel.effects.len())] {
                if n > 0 {
                    put(&mut v, k, n.into());
                }
            }
            v
        })
        .collect();
    let total: usize = s.tracks.iter().map(|t| t.clips.len()).sum();
    let mut v = json!({
        "detail": "outline", "id": s.id, "name": s.name, "settings": settings(&s.settings), "seconds": at.seconds(s.duration()), "frames": s.duration(),
        "clips": total, "tracks": tracks,
    });
    const MOST: usize = 120;
    let (list, chapters) = scenes(s, None);
    if !list.is_empty() {
        put(&mut v, "scenes", list.into_iter().take(MOST).collect());
        if s.scenes.len() > MOST {
            put(&mut v, "more_scenes", (s.scenes.len() - MOST).into());
        }
    }
    if !chapters.is_empty() {
        put(&mut v, "chapters", chapters.into());
    }
    // Compound clips are sequences that lie on this timeline as one clip each. A title is not one of them.
    let mut nested: Vec<(&Clip, vv_core::Id)> = s.tracks.iter().flat_map(|t| t.clips.iter()).filter_map(|c| if let Content::Sequence { sequence } = c.content { Some((&**c, sequence)) } else { None }).filter(|(c, _)| p.title_of(c).is_none()).collect();
    nested.sort_by_key(|(c, id)| (c.start, *id));
    // Picture and sound of one compound clip are two clips.
    nested.dedup_by_key(|(c, id)| (c.start, *id));
    if !nested.is_empty() {
        let list: Vec<Value> = nested.iter().take(MOST).map(|(c, id)| json!({ "name": clip_text(&c.name, 40), "sequence": id, "start": at.seconds(c.start), "end": at.seconds(c.end()) })).collect();
        put(&mut v, "compound_clips", list.into());
        if nested.len() > MOST {
            put(&mut v, "more_compound_clips", (nested.len() - MOST).into());
        }
    }
    if !s.markers.is_empty() {
        let list: Vec<Value> = s.markers.iter().take(MOST).map(|m| json!({ "time": at.seconds(m.frame), "name": clip_text(&m.name, 40) })).collect();
        put(&mut v, "markers", list.into());
        if s.markers.len() > MOST {
            put(&mut v, "more_markers", (s.markers.len() - MOST).into());
        }
    }
    if s.mark_in.is_some() || s.mark_out.is_some() {
        put(&mut v, "marks", json!([s.mark_in.map(|f| at.seconds(f)), s.mark_out.map(|f| at.seconds(f))]));
    }
    let seconds = rate.seconds(s.duration());
    if total > 40 && seconds > 0.0 {
        let step = PART_SECONDS.into_iter().find(|n| seconds / n <= 24.0).unwrap_or(seconds / 24.0);
        let mut parts = vec![];
        let mut from = 0.0;
        while from < seconds {
            let to = (from + step).min(seconds);
            let (a, b) = (rate.frames(from), rate.frames(to));
            let n: usize = s.tracks.iter().map(|t| t.clips.iter().filter(|c| c.start >= a && c.start < b).count()).sum();
            parts.push(json!({ "from": round(from), "to": round(to), "clips": n }));
            from = to;
        }
        put(&mut v, "parts", parts.into());
    }
    let others: Vec<Value> = p.sequences.iter().filter(|o| o.id != s.id && !o.title).take(MOST).map(|o| json!({ "id": o.id, "name": clip_text(&o.name, 40), "seconds": round(o.settings.rate.seconds(o.duration())) })).collect();
    if !others.is_empty() {
        put(&mut v, "other_sequences", others.into());
        let all = p.sequences.iter().filter(|o| o.id != s.id && !o.title).count();
        if all > MOST {
            put(&mut v, "more_sequences", (all - MOST).into());
        }
    }
    put(&mut v, "next", "Read the clips of a scene or of any stretch with from and to, in seconds. Read a compound clip with its sequence id.".into());
    v
}

/// A sequence with its clips from `from` on, as far as they fit into `room` characters. Returns the frame where the answer
/// stops when something was left out.
pub fn paged(p: &Project, s: &Sequence, range: Option<(i64, i64)>, only: &[vv_core::Id], full: bool, room: usize) -> (Value, Option<i64>) {
    let at = Clock { rate: s.settings.rate, end: s.duration(), playhead: 0 };
    let (from, to) = range.unwrap_or((0, s.duration().max(1)));
    let wanted = |t: &Track| only.is_empty() || only.contains(&t.id);
    let mut clips: Vec<(usize, &Clip)> = s.tracks.iter().enumerate().filter(|(_, t)| wanted(t)).flat_map(|(i, t)| t.clips.iter().filter(|c| c.start < to && c.end() > from).map(move |c| (i, &**c))).collect();
    clips.sort_by_key(|(i, c)| (c.start, *i));
    // What stays outside the clips: the frame of the answer, tracks and their own settings.
    let mut used = 600 + s.tracks.iter().map(|t| 120 + t.name.len() + params(&t.channel.params, &at).to_string().len() + t.channel.effects.len() * 60).sum::<usize>();
    let mut lists: Vec<Vec<Value>> = vec![vec![]; s.tracks.len()];
    let mut stop = None;
    let mut new = 0;
    for (i, c) in clips {
        let mut v = clip(p, s, &s.tracks[i], c, full);
        let mut size = v.to_string().len() + 1;
        // Clips that lie across the start always come, and one more, so every call gets further than the one before.
        let must = c.start <= from || new == 0;
        if used + size > room && !must {
            stop = Some(c.start);
            break;
        }
        if used + size > room || size > room / 3 {
            v = json!({ "id": c.id, "name": clip_text(&c.name, 60), "start": at.seconds(c.start), "end": at.seconds(c.end()), "cut_short": "Use clip_get for this clip." });
            size = v.to_string().len() + 1;
        }
        used += size;
        new += usize::from(c.start > from);
        lists[i].push(v);
    }
    let end = stop.unwrap_or(to);
    let inside = |a: i64, b: i64| a < end && b > from;
    let whole = range.is_none() && stop.is_none();
    let tracks: Vec<Value> = s
        .tracks
        .iter()
        .zip(lists)
        .filter(|(t, _)| wanted(t))
        .map(|(t, list)| {
            let mut v = track(p, s, t, Some((i64::MAX, i64::MAX)), full);
            put(&mut v, "clips", list.into());
            let mut left = 0;
            let transitions: Vec<Value> = t
                .transitions
                .iter()
                .filter_map(|x| {
                    let (a, b) = t.transition_span(x)?;
                    if !inside(a, b) {
                        return None;
                    }
                    let v = json!({ "id": x.id, "kind": x.kind, "left": x.left, "right": x.right, "start": at.seconds(a), "end": at.seconds(b) });
                    let size = v.to_string().len() + 1;
                    if used + size > room {
                        left += 1;
                        return None;
                    }
                    used += size;
                    Some(v)
                })
                .collect();
            if !transitions.is_empty() {
                put(&mut v, "transitions", transitions.into());
            }
            if left > 0 {
                put(&mut v, "more_transitions", left.into());
            }
            v
        })
        .collect();
    let mut v = json!({ "id": s.id, "name": s.name, "settings": settings(&s.settings), "seconds": at.seconds(s.duration()), "frames": s.duration(), "tracks": tracks });
    let mut left = 0;
    let markers: Vec<Value> = s
        .markers
        .iter()
        .filter(|m| whole || inside(m.frame, m.frame + m.duration.max(1)))
        .filter_map(|m| {
            let v = marker(m, &at);
            let size = v.to_string().len() + 1;
            if used + size > room {
                left += 1;
                return None;
            }
            used += size;
            Some(v)
        })
        .collect();
    if !markers.is_empty() {
        put(&mut v, "markers", markers.into());
    }
    if left > 0 {
        put(&mut v, "more_markers", left.into());
    }
    if s.mark_in.is_some() || s.mark_out.is_some() {
        put(&mut v, "marks", json!([s.mark_in.map(|f| at.seconds(f)), s.mark_out.map(|f| at.seconds(f))]));
    }
    // Scenes are few and short, so the ones of the stretch always come, as far as there is room.
    let (list, chapters) = scenes(s, (!whole).then_some((from, end)));
    let mut kept = vec![];
    for x in list {
        let size = x.to_string().len() + 1;
        if used + size > room {
            put(&mut v, "more_scenes", "Read all scenes with scene_list.".into());
            break;
        }
        used += size;
        kept.push(x);
    }
    if !kept.is_empty() {
        put(&mut v, "scenes", kept.into());
        if used + chapters.iter().map(|c| c.to_string().len() + 1).sum::<usize>() <= room && !chapters.is_empty() {
            put(&mut v, "chapters", chapters.into());
        }
    }
    (v, stop)
}

/// A sequence as a resource: all clips when they fit into one answer, the map when they do not.
pub fn fitting(p: &Project, s: &Sequence) -> Value {
    let (v, stop) = paged(p, s, None, &[], false, LONGEST - 1500);
    if stop.is_none() && v.to_string().len() <= LONGEST {
        return v;
    }
    let mut v = outline(p, s);
    put(&mut v, "note", "This sequence is too long for one answer, so this is a map of it. Read its clips with the tool timeline_get and from and to.".into());
    v
}

pub fn overview(p: &Project) -> Value {
    json!({
        "name": p.name,
        "notes": p.notes,
        "active_sequence": p.active_sequence,
        "sequences": p.sequences.iter().filter(|s| !s.title || s.id == p.active_sequence).map(|s| {
            let mut v = json!({
            "id": s.id, "name": s.name, "seconds": round(s.settings.rate.seconds(s.duration())), "settings": settings(&s.settings),
            "scenes": s.scenes.len(), "chapters": s.chapters.len(),
            "tracks": s.tracks.iter().map(|t| json!({ "id": t.id, "name": t.name, "kind": kind(t.kind), "group": t.group().key(), "clips": t.clips.len() })).collect::<Vec<_>>(),
            });
            if let Some(m) = &s.main {
                v["copy_of"] = json!({ "sequence": m.sequence, "differs": m.differs, "main_film_changed_since": vv_ai::reframe::behind(p, s.id) });
            }
            v
        }).collect::<Vec<_>>(),
        "bins": p.bins.iter().map(|b| json!({ "id": b.id, "name": b.name, "parent": b.parent })).collect::<Vec<_>>(),
        "multicams": p.multicams.iter().map(|m| json!({ "id": m.id, "name": m.name, "angles": m.angles.len() })).collect::<Vec<_>>(),
        "media_count": p.media.len(),
    })
}
