use super::look::{effect_home, known, missing_asset, set_param};
use super::media::item;
use super::timeline::free_track;
use crate::args::round;
use crate::{Cx, Kind, Out, Stop, ToolDef, find_clip, said};
use serde_json::{Value, json};
use vv_ai::AssetRequest;
use vv_audio::synth::{Mood, MusicSpec};
use vv_core::edit::{NewClip, Target};
use vv_core::{Command, Content, Id, MediaItem, Param, TrackKind};
use vv_library::Kind as AssetKind;

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "sound_add",
            title: "Add sound or music from the library",
            about: "Places a built-in sound or music on a free audio track. With hit its loud moment lands on the time.",
            kind: Kind::Edit,
            args: &[
                ("id", "text", "From library_search, such as sound/whoosh-soft."),
                ("times", "any", "One time or a list."),
                ("hit?", "flag", "Default true for sounds, false for music."),
                ("volume?", "number", "dB, default 0."),
                ("seconds?", "number", "Length, up to an hour."),
                ("fade_in?", "number", "Seconds."),
                ("fade_out?", "number", "Seconds."),
                ("track?", "id", "Audio track."),
                ("sequence?", "id", ""),
            ],
            run: sound_add,
        },
        ToolDef {
            name: "music_make",
            title: "Make music",
            about: "Composes an original piece on this machine, free of licences, and places it under the film.",
            kind: Kind::Edit,
            args: &[
                ("mood", "cinematic|emotional|uplifting|tense|calm|electronic|lo_fi|trailer|corporate|playful", ""),
                ("seconds?", "number", "Default is the length of the sequence."),
                ("bpm?", "number", ""),
                ("key?", "text", "Such as F# or Bb."),
                ("energy?", "number", "0 to 1."),
                ("arc?", "numbers", "Energy of each part, such as [0.2, 0.9, 0.3]."),
                ("seed?", "integer", ""),
                ("place?", "flag", "Default true."),
                ("start?", "time", ""),
                ("volume?", "number", "dB, default -8."),
                ("sequence?", "id", ""),
            ],
            run: music_make,
        },
        ToolDef {
            name: "voice_make",
            title: "Speak a text",
            about: "Turns text into narration with a voice on this machine, and places it. model_install brings a voice. The project labels it as synthetic speech.",
            kind: Kind::Edit,
            args: &[("text", "text", ""), ("voice?", "text", "From catalog voices."), ("speed?", "number", "0.5 to 2. 0.9 suits calm narration."), ("start?", "time", "Default is the playhead."), ("place?", "flag", "Default true."), ("volume?", "number", "dB."), ("sequence?", "id", "")],
            run: |cx| {
                let text = cx.args.need_text("text")?.to_string();
                let voices = vv_ai::voice::voices(&cx.session().folders().models());
                let voice = match cx.args.text("voice") {
                    Some(v) => v.to_string(),
                    None => voices.first().map(|v| v.0.clone()).ok_or("No voice is installed. Use catalog with of: models to choose one, then model_install.")?,
                };
                if cx.args.is("dry_run") {
                    // About 2.6 words a second.
                    let speed = cx.args.num("speed").map_or(1.0, |s| s.clamp(0.5, 2.0));
                    return said(json!({ "applied": false, "voice": voice, "seconds_about": round(text.split_whitespace().count() as f64 / 2.6 / speed) }));
                }
                cx.progress(0.1, "Speaking");
                let m = cx.session().toolbox().asset(&AssetRequest::Speech { text, voice, speed: cx.args.num("speed").map(|s| s.clamp(0.5, 2.0)) })?;
                place_made(cx, "Add narration", m, 0.0)
            },
        },
        ToolDef {
            name: "sound_level",
            title: "Set volume, pan and fades",
            about: "Sets the sound of clips, tracks or the master and answers with the levels. The time of keys counts from the clip start for clips, from the film start for tracks.",
            kind: Kind::Edit,
            args: &[
                ("clips?", "ids", ""),
                ("tracks?", "ids", ""),
                ("master?", "flag", "The whole mix."),
                ("sequence?", "id", "For master."),
                ("volume?", "number", "dB. 0 is unchanged."),
                ("pan?", "number", "-1 left to 1 right."),
                ("fade_in?", "number", "Seconds, clips only."),
                ("fade_out?", "number", "Seconds, clips only."),
                ("keys?", r#"[{"type":"object","properties":{"time":{"type":["number","string"]},"volume":{"type":"number"}},"required":["time","volume"]}]"#, "Volume keyframes."),
            ],
            run: sound_level,
        },
        ToolDef {
            name: "sound_effect_add",
            title: "Add audio effect",
            about: "Adds an equaliser, compressor, noise reduction, reverb and so on to clips, tracks or the master. See catalog audio_effects. effect_update changes it.",
            kind: Kind::Edit,
            args: &[("kind", "text", ""), ("params?", "map", ""), ("clips?", "ids", ""), ("tracks?", "ids", ""), ("master?", "flag", ""), ("sequence?", "id", "")],
            run: |cx| {
                let kind = known(cx.args.need_text("kind")?, &vv_core::registry::AUDIO_EFFECTS, "audio effect")?.to_string();
                let mut d = cx.draft()?;
                let mut made = vec![];
                for target in targets(cx)? {
                    let id = d.run(Command::AddEffect { target, kind: kind.clone(), params: cx.params("params")?, index: None })?.first();
                    made.push(id);
                }
                debug_assert!(made.iter().all(|e| effect_home(d.project(), *e).is_some()));
                cx.finish("Add audio effect", d, json!({ "effects": made }))
            },
        },
        ToolDef {
            name: "sound_measure",
            title: "Measure loudness",
            about: "Measures loudness (LUFS), true peak and range of the mix. Online video wants about -14 LUFS with peaks under -1 dB, broadcast -23.",
            kind: Kind::Read,
            args: &[("from?", "time", ""), ("to?", "time", ""), ("sequence?", "id", "")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let (a, b) = (cx.time(s, "from")?.unwrap_or(0).max(0), cx.time(s, "to")?.unwrap_or(s.duration()).min(s.duration()));
                if b <= a {
                    return Err("There is nothing to measure in that range.".into());
                }
                let mut meter = vv_audio::loudness::Meter::new(s.settings.sample_rate);
                let seconds = s.settings.rate.seconds(b - a);
                let (mut heard, mut told) = (0.0, 0.0);
                let whole = cx.session().hear(&p, s.id, [a, b], &mut |sound| {
                    meter.push(sound);
                    heard += sound.len() as f64 / 2.0 / s.settings.sample_rate as f64;
                    let tell = heard - told >= 10.0;
                    if tell {
                        told = heard;
                    }
                    if tell { cx.progress((heard / seconds).min(1.0), "Listening") } else { !cx.cancelled() }
                });
                if !whole {
                    return Err("Cancelled.".into());
                }
                let l = meter.result();
                said(json!({ "integrated_lufs": round(l.integrated), "momentary_max": round(l.momentary_max), "short_term_max": round(l.short_term_max), "range_lu": round(l.range), "true_peak_db": round(l.true_peak) }))
            },
        },
        ToolDef {
            name: "sound_beats",
            title: "Find beats",
            about: "Returns the beats and bar starts of a media item in its own seconds, with a confidence from 0 to 1.",
            kind: Kind::Read,
            args: &[("media", "id", ""), ("limit?", "integer", "Default 500.")],
            run: |cx| {
                let p = cx.project();
                let m = item(cx, &p, "media")?;
                let a = cx.session().listen(m.id, &|part| cx.progress(part, "Listening"))?;
                let n = cx.args.int("limit").unwrap_or(500).clamp(1, 5000) as usize;
                let list: Vec<f64> = a.beats.iter().take(n).map(|b| round(*b)).collect();
                let bars: Vec<f64> = a.downbeats.iter().filter(|b| list.last().is_some_and(|l| *b <= l)).map(|b| round(*b)).collect();
                let mut v = json!({ "bpm": a.bpm.map(round), "beats": list, "bars": bars, "count": a.beats.len(), "confidence": a.beat_confidence.map(round) });
                if a.beats.is_empty() {
                    v["note"] = "No steady beat was found. Speech, ambience and free playing have none.".into();
                }
                said(v)
            },
        },
    ]
}

/// Clips, tracks or the master named in the arguments.
fn targets(cx: &Cx) -> Result<Vec<Target>, Stop> {
    let p = cx.project();
    let mut v = vec![];
    for id in cx.args.ids("clips") {
        find_clip(&p, id)?;
        v.push(Target::ClipAudio { id });
    }
    v.extend(cx.args.ids("tracks").into_iter().map(|id| Target::Track { id }));
    if cx.args.is("master") {
        v.push(Target::Master { id: cx.sequence(&p)?.id });
    }
    if v.is_empty() { Err("Say what to change: clips, tracks or master.".into()) } else { Ok(v) }
}

fn sound_level(cx: &Cx) -> Out {
    let p = cx.project();
    let mut d = cx.draft()?;
    for t in targets(cx)? {
        let (rate, prefix, clock) = match &t {
            Target::ClipAudio { id } | Target::Clip { id } => {
                let (s, _, c) = find_clip(&p, *id)?;
                (s.settings.rate, "audio.", super::timeline::inner(s, c, 0))
            }
            _ => {
                let s = cx.sequence(&p)?;
                (s.settings.rate, "", cx.clock(s))
            }
        };
        let keys = cx.args.list("keys");
        if !keys.is_empty() {
            let mut v = Param::from(keys[0]["volume"].as_f64().unwrap_or(0.0));
            for k in keys {
                v.set_key(clock.frames(&k["time"])?, k["volume"].as_f64().unwrap_or(0.0).into(), None);
            }
            set_param(&mut d, &t, &format!("{prefix}volume"), &v)?;
        } else if let Some(v) = cx.args.num("volume") {
            set_param(&mut d, &t, &format!("{prefix}volume"), &Param::from(v))?;
        }
        if let Some(v) = cx.args.num("pan") {
            set_param(&mut d, &t, &format!("{prefix}pan"), &Param::from(v))?;
        }
        for k in ["fade_in", "fade_out"] {
            if let (Some(v), "audio.") = (cx.args.num(k), prefix) {
                set_param(&mut d, &t, &format!("audio.{k}"), &Param::from(rate.frames(v) as f64))?;
            }
        }
    }
    let now: Vec<Value> = targets(cx)?.iter().filter_map(|t| levels_now(d.project(), t)).collect();
    cx.finish("Change volume", d, json!({ "levels": now }))
}

/// Volume in dB, pan and fades in seconds of a clip, a track or the master, as they are stored.
fn levels_now(p: &vv_core::Project, t: &Target) -> Option<Value> {
    let level = |params: &vv_core::ParamMap, key: &str, rate: vv_core::Rate| match params.get(key) {
        Some(q) if !q.keys.is_empty() => json!({ "value": q.value, "keys": q.keys.iter().map(|k| json!({ "time": round(rate.seconds(k.t)), "volume": k.v })).collect::<Vec<_>>() }),
        Some(q) => json!(q.value),
        None => json!(0.0),
    };
    match t {
        Target::Clip { id } | Target::ClipAudio { id } => {
            let (s, _, c) = p.find_clip(*id)?;
            let rate = s.settings.rate;
            let fade = |key: &str| c.audio.params.get(key).map_or(0.0, |q| round(rate.seconds(q.value.num().round() as i64)));
            Some(json!({ "clip": id, "volume": level(&c.audio.params, "volume", rate), "pan": level(&c.audio.params, "pan", rate), "fade_in": fade("fade_in"), "fade_out": fade("fade_out") }))
        }
        Target::Track { id } => {
            let (s, t) = p.sequences.iter().find_map(|s| Some((s, s.track(*id)?)))?;
            let rate = s.settings.rate;
            Some(json!({ "track": id, "name": t.name, "volume": level(&t.channel.params, "volume", rate), "pan": level(&t.channel.params, "pan", rate) }))
        }
        Target::Master { id } => {
            let s = p.sequence(*id)?;
            let rate = s.settings.rate;
            Some(json!({ "master": id, "volume": level(&s.master.params, "volume", rate), "pan": level(&s.master.params, "pan", rate) }))
        }
    }
}

/// Adds a media item, or finds the same file in the project.
pub fn take_in(d: &mut crate::Draft, m: MediaItem) -> Result<Id, Stop> {
    if let Some(have) = d.project().media.iter().find(|x| x.path == m.path) {
        return Ok(have.id);
    }
    Ok(d.run(Command::AddMedia { item: Box::new(m) })?.first())
}

fn levels(cx: &Cx, d: &mut crate::Draft, clip: Id, volume: f64) -> Result<(), Stop> {
    let rate = find_clip(d.project(), clip)?.0.settings.rate;
    if volume != 0.0 {
        d.run(Command::SetParam { clip, path: "audio.volume".into(), value: volume.into() })?;
    }
    for k in ["fade_in", "fade_out"] {
        if let Some(v) = cx.args.num(k) {
            d.run(Command::SetParam { clip, path: format!("audio.{k}"), value: (rate.frames(v) as f64).into() })?;
        }
    }
    Ok(())
}

fn sound_add(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let rate = s.settings.rate;
    let clock = cx.clock(&s);
    let id = cx.args.need_text("id")?;
    let a = vv_library::asset(id).filter(|a| matches!(a.kind, AssetKind::Sound | AssetKind::Music)).ok_or_else(|| missing_asset(id, AssetKind::Sound))?;
    let times: Vec<&Value> = match cx.args.get("times") {
        Some(Value::Array(v)) => v.iter().collect(),
        Some(v) => vec![v],
        None => return Err("'times' is missing.".into()),
    };
    let times: Vec<(&Value, i64)> = times.into_iter().map(|t| Ok((t, clock.frames(t)?))).collect::<Result<_, String>>()?;
    let recipe = vv_library::recipe(id);
    let anew = cx.args.num("seconds").map(|s| s.clamp(0.05, 3600.0)).filter(|s| recipe.is_some_and(|r| (r.seconds - s).abs() > 0.01));
    let m = cx.session().toolbox().asset(&match anew {
        Some(seconds) => AssetRequest::Made { id: id.into(), seconds },
        None => AssetRequest::Library { id: id.into() },
    })?;
    let full = m.info.duration;
    let mut d = cx.draft()?;
    let media = take_in(&mut d, m)?;
    let hit = if cx.args.flag("hit").unwrap_or(a.kind == AssetKind::Sound) { recipe.filter(|_| anew.is_some()).map_or(a.hit, |r| vv_audio::synth::sound_hit(r, anew)) } else { 0.0 };
    let mut made = vec![];
    for (given, t) in times {
        let lead = rate.frames(hit);
        let (start, src_in) = if t >= lead { (t - lead, 0.0) } else { (0, rate.seconds(lead - t)) };
        let long = clock.lasting(Some(given), start, (full - src_in).min(cx.args.num("seconds").unwrap_or(f64::MAX)));
        let track = match cx.args.maybe_id("track") {
            Some(t) => t,
            None => free_track(&mut d, s.id, TrackKind::Audio, start, start + long, 1)?,
        };
        let clip = NewClip { src_in, duration: Some(long), ..NewClip::new(Content::Media { media }, start) };
        let c = d.run(Command::AddClip { track, clip: Box::new(clip), placement: Default::default() })?.first();
        levels(cx, &mut d, c, cx.args.num("volume").unwrap_or(0.0))?;
        made.push(c);
    }
    super::timeline::show(cx, "Add sound", d, &made)
}

fn music_make(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let name = cx.args.need_text("mood")?;
    let mood: Mood = Mood::ALL.into_iter().find(|m| serde_json::to_value(m).ok().and_then(|v| v.as_str().map(|t| t.replace('_', ""))) == Some(name.replace('_', ""))).ok_or("That mood does not exist.")?;
    let from = cx.time(s, "start")?.unwrap_or(0);
    let left = s.settings.rate.seconds((s.duration() - from).max(0));
    let mut spec = MusicSpec { mood, ..Default::default() };
    spec.seconds = cx.args.num("seconds").unwrap_or(if left > 1.0 { left } else { 60.0 }).clamp(4.0, 1800.0);
    if let Some(b) = cx.args.num("bpm") {
        spec.bpm = Some(b);
    }
    if let Some(k) = cx.args.text("key") {
        spec.key = Some(key(k).ok_or_else(|| format!("There is no key '{k}'. Use a name such as D, F# or Bb."))?);
    }
    if let Some(e) = cx.args.num("energy") {
        spec.energy = vec![e.clamp(0.0, 1.0) as f32];
    }
    if let Some(a) = cx.args.read::<Vec<f32>>("arc")? {
        spec.energy = a.into_iter().map(|e| e.clamp(0.0, 1.0)).collect();
    }
    if let Some(n) = cx.args.int("seed") {
        spec.seed = n.unsigned_abs();
    }
    if cx.args.is("dry_run") {
        return said(json!({ "applied": false, "seconds": round(spec.seconds) }));
    }
    cx.call.long_running("Composing");
    let m = cx.session().toolbox().asset(&AssetRequest::Music { spec })?;
    place_made(cx, "Add music", m, -8.0)
}

/// 0 to 11 from a name such as "F#" or "Bb minor".
fn key(name: &str) -> Option<u8> {
    let mut c = name.trim().chars();
    let base = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    Some(match c.next() {
        Some('#' | '\u{266f}') => (base + 1) % 12,
        Some('b' | '\u{266d}') => (base + 11) % 12,
        _ => base,
    })
}

/// Takes a made sound into the project and puts it on a free audio track.
pub fn place_made(cx: &Cx, label: &str, m: MediaItem, volume: f64) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let seconds = m.info.duration;
    let mut d = cx.draft()?;
    let media = take_in(&mut d, m)?;
    let mut v = json!({ "media": media, "seconds": round(seconds) });
    if cx.args.flag("place").unwrap_or(true) {
        let start = cx.time(&s, "start")?.unwrap_or(if label == "Add music" { 0 } else { cx.session().player().state().frame });
        let len = cx.clock(&s).lasting(cx.args.get("start"), start, seconds);
        let track = free_track(&mut d, s.id, TrackKind::Audio, start, start + len, 1)?;
        let clip = d.run(Command::AddClip { track, clip: Box::new(NewClip { duration: Some(len), ..NewClip::new(Content::Media { media }, start) }), placement: Default::default() })?.first();
        levels(cx, &mut d, clip, cx.args.num("volume").unwrap_or(volume))?;
        v["clip"] = clip.into();
        v["track"] = track.into();
    }
    cx.finish(label, d, v)
}

