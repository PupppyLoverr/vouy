use crate::args::{Clock, round};
use crate::{Cx, Draft, Kind, Out, Stop, ToolDef, describe, find_clip, said};
use serde_json::{Value, json};
use vv_core::edit::{ClipPatch, Edge, NewClip, TrackPatch};
use vv_core::{Command, Content, Id, MediaKind, ParamMap, Placement, Project, Sequence, Speed, TrackKind, TrackRole};

const PLACE: &str = "overwrite|insert|append|strict";

/// Of the tools that move later clips.
const GO_ON: &str = "Moves later clips also when something is in the way.";

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "timeline_get",
            title: "Read the timeline",
            about: "Tracks, clips, transitions, markers, scenes and chapters of a sequence. Start a long film with detail: outline, a small map with scenes, clip counts and what is wrong. Then read one scene, a stretch or some tracks. An answer stops at about 20,000 characters with complete: false, and next says where to read on. detail: full gives all settings and keyframes. Read once: every edit answers with what it changed.",
            kind: Kind::Read,
            args: &[("sequence?", "id", ""), ("scene?", "id", ""), ("from?", "time", ""), ("to?", "time", ""), ("tracks?", "ids", ""), ("detail?", "outline|short|full", "Default short.")],
            run: timeline_get,
        },
        ToolDef {
            name: "clip_get",
            title: "Read a clip",
            about: "All settings of one clip: source range, transform, effects, masks, keyframes, sound.",
            kind: Kind::Read,
            args: &[("clip", "id", "")],
            run: |cx| {
                let p = cx.project();
                let (s, t, c) = cx.clip(&p, "clip")?;
                said(describe::clip(&p, s, t, c, true))
            },
        },
        ToolDef {
            name: "track_edit",
            title: "Change tracks",
            about: "Adds, removes, moves or changes a track. Video tracks higher up cover lower ones.",
            kind: Kind::Edit,
            args: &[
                ("action", "add|update|move|remove", ""),
                ("sequence?", "id", ""),
                ("track?", "id", "For all but add."),
                ("kind?", "video|audio|caption", "For add."),
                ("name?", "text", ""),
                ("index?", "integer", "Among tracks of its kind, 0 is the lowest."),
                ("locked?", "flag", "You can take off only your own locks."),
                ("muted?", "flag", ""),
                ("solo?", "flag", ""),
                ("hidden?", "flag", ""),
                ("sync?", "flag", "Moves along when other tracks ripple."),
                ("group?", "caption|title|look|picture|voice|music|sound|auto", "Default auto."),
                ("caption_style?", "map", ""),
            ],
            run: track_edit,
        },
        ToolDef {
            name: "clip_add",
            title: "Add clips",
            about: "Places clips. Each shows one of: media (with in and out), generator (title, text, solid and more, see catalog), type, nested_sequence or multicam. Picture and sound come linked; with picks one. Without start a clip goes after the last on its track. Generators and adjustments go to a free track above.",
            kind: Kind::Edit,
            args: &[
                ("sequence?", "id", ""),
                (
                    "clips",
                    r#"[{"type":"object","properties":{"media":{"type":"integer"},"generator":{"type":"string"},"type":{"type":"string","enum":["adjustment","null","camera"]},"nested_sequence":{"type":"integer"},"multicam":{"type":"integer"},"angle":{"type":"integer"},"start":{"type":["number","string"]},"duration":{"type":["number","string"]},"in":{"type":"number","description":"Source seconds"},"out":{"type":"number"},"track":{"type":"integer"},"audio_track":{"type":"integer"},"name":{"type":"string"},"params":{"type":"object","description":"Of the generator: text, size, color"},"transform":{"type":"object","description":"position [x,y] in pixels from the centre, scale [x,y] in percent, rotation, opacity, fit"},"blend":{"type":"string"},"speed":{"type":"number"},"with":{"type":"string","enum":["both","picture","sound"]}}}]"#,
                    "",
                ),
                ("placement?", PLACE, "Default overwrite. insert pushes later clips, strict fails if the place is taken."),
                ("go_on?", "flag", ""),
            ],
            run: clip_add,
        },
        ToolDef {
            name: "clip_remove",
            title: "Remove clips",
            about: "Removes clips. With ripple the gap closes. Linked sound goes too unless linked is false.",
            kind: Kind::Edit,
            args: &[("clips", "ids", ""), ("ripple?", "flag", "Default false."), ("go_on?", "flag", GO_ON), ("linked?", "flag", "Default true.")],
            run: |cx| {
                let mut d = cx.draft()?;
                d.run(Command::RemoveClips { ids: cx.args.need_ids("clips")?, ripple: cx.args.is("ripple"), linked: linked(cx) })?;
                cx.finish("Remove clips", d, json!({}))
            },
        },
        ToolDef {
            name: "clip_move",
            title: "Move or copy clips",
            about: "Moves clips in time, and up or down tracks. With copy the originals stay.",
            kind: Kind::Edit,
            args: &[
                ("clips", "ids", ""),
                ("to?", "time", "New start of the earliest clip."),
                ("by?", "number", "Seconds, may be negative."),
                ("tracks_up?", "integer", "Negative goes down."),
                ("placement?", PLACE, ""),
                ("go_on?", "flag", ""),
                ("copy?", "flag", ""),
                ("linked?", "flag", "Default true."),
            ],
            run: clip_move,
        },
        ToolDef {
            name: "clip_split",
            title: "Split",
            about: "Cuts clips at one or more times. Without clips it cuts everything under that time on unlocked tracks.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", ""), ("times", "any", "One time or a list."), ("clips?", "ids", "")],
            run: |cx| {
                let p = cx.project();
                let ids = cx.args.ids("clips");
                let s = match ids.first() {
                    Some(id) => find_clip(&p, *id)?.0,
                    None => cx.sequence(&p)?,
                };
                let mut d = cx.draft()?;
                let clock = cx.clock(s);
                let mut times: Vec<i64> = match cx.args.get("times") {
                    Some(Value::Array(a)) => a.iter().map(|v| clock.frames(v)).collect::<Result<_, _>>()?,
                    Some(v) => vec![clock.frames(v)?],
                    None => return Err("'times' is missing.".into()),
                };
                // From the end, so given clips keep their ids for the earlier cuts.
                times.sort_by(|a, b| b.cmp(a));
                let mut made = vec![];
                for t in times {
                    made.extend(d.run(Command::Split { sequence: s.id, frame: t, ids: ids.clone() })?.created);
                }
                cx.finish("Split", d, json!({ "new_clips": made }))
            },
        },
        ToolDef {
            name: "clip_trim",
            title: "Trim",
            about: "Moves the start or end of a clip to a time. normal may leave a gap, ripple moves later clips along, roll moves the cut shared with the neighbour.",
            kind: Kind::Edit,
            args: &[("clip", "id", ""), ("edge", "start|end", ""), ("to", "time", ""), ("mode?", "normal|ripple|roll", ""), ("go_on?", "flag", ""), ("linked?", "flag", "Default true.")],
            run: |cx| {
                let p = cx.project();
                let (s, t, c) = cx.clip(&p, "clip")?;
                let to = cx.need_time(s, "to")?;
                let end = cx.args.text("edge") == Some("end");
                let mut d = cx.draft()?;
                match cx.args.text("mode") {
                    Some("roll") => {
                        let left = if end { Some(c.id) } else { t.clips.iter().find(|x| x.end() == c.start).map(|x| x.id) };
                        let left = left.ok_or("There is no clip right before this one, so there is no cut to roll.")?;
                        d.run(Command::Roll { left, to, linked: linked(cx) })?;
                    }
                    m => {
                        d.run(Command::Trim { id: c.id, edge: if end { Edge::End } else { Edge::Start }, to, ripple: m == Some("ripple"), linked: linked(cx) })?;
                    }
                }
                show(cx, "Trim", d, &[c.id])
            },
        },
        ToolDef {
            name: "clip_slip",
            title: "Slip or slide",
            about: "slip shows another part of the source without moving the clip. slide moves the clip between its neighbours, which give and take the time.",
            kind: Kind::Edit,
            args: &[("clip", "id", ""), ("mode", "slip|slide", ""), ("seconds", "number", "Positive goes later."), ("linked?", "flag", "Default true.")],
            run: |cx| {
                let p = cx.project();
                let (s, _, c) = cx.clip(&p, "clip")?;
                let by = cx.args.num("seconds").ok_or("'seconds' is missing.")?;
                let mut d = cx.draft()?;
                if cx.args.text("mode") == Some("slide") {
                    d.run(Command::Slide { id: c.id, delta: s.settings.rate.frames(by), linked: linked(cx) })?;
                } else {
                    d.run(Command::Slip { id: c.id, seconds: by, linked: linked(cx) })?;
                }
                show(cx, "Slip", d, &[c.id])
            },
        },
        ToolDef {
            name: "clip_update",
            title: "Change clips",
            about: "Changes name, blend mode, 3D, motion blur, parent, label or note, turns clips on or off, or swaps the media.",
            kind: Kind::Edit,
            args: &[
                ("clips", "ids", ""),
                ("name?", "text", ""),
                ("enabled?", "flag", ""),
                ("blend?", "text", "From catalog blend_modes, such as screen."),
                ("three_d?", "flag", "Seen by a camera clip."),
                ("motion_blur?", "flag", ""),
                ("parent?", "integer", "Clip to follow. 0 removes it."),
                ("label?", "integer", "Colour 0 to 8."),
                ("note?", "text", ""),
                ("replace_media?", "id", ""),
                ("angle?", "integer", "For multicam clips."),
            ],
            run: clip_update,
        },
        ToolDef {
            name: "clip_speed",
            title: "Change speed",
            about: "Speeds up, slows, reverses, freezes or ramps a clip. Its length changes unless keep_length.",
            kind: Kind::Edit,
            args: &[
                ("clip", "id", ""),
                ("speed?", "number", "1 is normal, 0.5 is half speed."),
                ("reverse?", "flag", ""),
                ("freeze?", "flag", "Holds the first picture."),
                ("ramp?", r#"[{"type":"object","properties":{"time":{"type":"number"},"speed":{"type":"number"},"ease":{"type":"string"}},"required":["time","speed"]}]"#, "Seconds from the clip start and speed there."),
                ("smooth?", "nearest|blend|flow", "In-between pictures. flow follows movement."),
                ("keep_pitch?", "flag", "Default true."),
                ("ripple?", "flag", "Move later clips. Default true."),
                ("go_on?", "flag", ""),
                ("keep_length?", "flag", ""),
                ("linked?", "flag", "Default true."),
            ],
            run: clip_speed,
        },
        ToolDef {
            name: "clip_group",
            title: "Group, link or nest",
            about: "group selects clips together, link ties picture and sound, in_step brings linked clips back in step, nest makes a compound clip with its own sequence, title makes one title of text and shape clips, unnest takes either apart.",
            kind: Kind::Edit,
            args: &[("clips", "ids", "For unnest, the one compound clip or title."), ("action", "group|ungroup|link|unlink|in_step|nest|title|unnest", ""), ("name?", "text", "For nest and title.")],
            run: |cx| {
                let ids = cx.args.need_ids("clips")?;
                let mut d = cx.draft()?;
                let (label, c) = match cx.args.need_text("action")? {
                    "group" => ("Group", Command::Group { ids }),
                    "ungroup" => ("Ungroup", Command::Ungroup { ids }),
                    "link" => ("Link", Command::Link { ids }),
                    "in_step" => ("Bring back in step", Command::PutInStep { ids }),
                    "unlink" => ("Unlink", Command::Unlink { ids }),
                    "title" => ("Make a title", Command::Nest { ids, name: cx.args.text("name").unwrap_or_default().into(), title: true }),
                    "unnest" => ("Take apart", Command::Unnest { clip: ids[0] }),
                    _ => ("Put clips into a sequence", Command::Nest { ids, name: cx.args.text("name").unwrap_or("Compound").into(), title: false }),
                };
                let o = d.run(c)?;
                cx.finish(label, d, json!({ "created": o.created }))
            },
        },
        ToolDef {
            name: "clip_copy_look",
            title: "Copy look",
            about: "Copies settings from one clip to others.",
            kind: Kind::Edit,
            args: &[("from", "id", ""), ("to", "ids", ""), ("parts?", "texts", "Any of transform, effects, masks, blend, audio, speed. Default is all but speed.")],
            run: |cx| {
                let mut d = cx.draft()?;
                d.run(Command::PasteAttributes { from: cx.args.id("from")?, to: cx.args.need_ids("to")?, parts: cx.args.texts("parts") })?;
                cx.finish("Copy look", d, json!({}))
            },
        },
        ToolDef {
            name: "timeline_range",
            title: "Remove or open time",
            about: "extract removes a time range from all tracks and closes it, lift leaves the space, insert_space opens empty time, close_gaps closes a track.",
            kind: Kind::Edit,
            args: &[("action", "extract|lift|insert_space|close_gaps", ""), ("sequence?", "id", ""), ("from?", "time", ""), ("to?", "time", ""), ("go_on?", "flag", ""), ("tracks?", "ids", "For lift and close_gaps.")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let mut d = cx.draft()?;
                let action = cx.args.need_text("action")?;
                if action == "close_gaps" {
                    let mut tracks = cx.args.ids("tracks");
                    if tracks.is_empty() {
                        tracks = s.tracks_of(TrackKind::Video).take(1).map(|t| t.id).collect();
                    }
                    for t in tracks {
                        d.run(Command::CloseAllGaps { track: t })?;
                    }
                    return cx.finish("Close gaps", d, json!({}));
                }
                let (from, to) = (cx.need_time(s, "from")?, cx.need_time(s, "to")?);
                if to <= from {
                    return Err("'to' must be after 'from'.".into());
                }
                let (label, c) = match action {
                    "extract" => ("Extract", Command::Extract { sequence: s.id, from, to }),
                    "lift" => ("Lift", Command::Lift { sequence: s.id, from, to, tracks: cx.args.ids("tracks") }),
                    _ => ("Insert space", Command::InsertSpace { sequence: s.id, at: from, frames: to - from }),
                };
                d.run(c)?;
                let end = d.project().sequence(s.id).unwrap().duration();
                let v = json!({ "seconds": round(s.settings.rate.seconds(end)) });
                cx.finish(label, d, v)
            },
        },
        ToolDef {
            name: "marker_edit",
            title: "Markers",
            about: "Adds, changes or removes markers.",
            kind: Kind::Edit,
            args: &[
                ("action", "add|update|remove", ""),
                ("sequence?", "id", ""),
                ("marker?", "id", "For update and remove."),
                ("time?", "time", ""),
                ("name?", "text", ""),
                ("note?", "text", ""),
                ("color?", "integer", "0 to 8."),
                ("duration?", "number", "Seconds."),
            ],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let mut d = cx.draft()?;
                let color = cx.args.int("color").map(|c| c.clamp(0, 8) as u8);
                // A marker that stays where it is ends that long after its frame.
                let at = cx.time(s, "time")?.or_else(|| s.markers.iter().find(|m| Some(m.id) == cx.args.maybe_id("marker")).map(|m| m.frame)).unwrap_or(0);
                let duration = cx.args.num("duration").map(|x| if x > 0.0 { cx.clock(s).lasting(cx.args.get("time"), at, x) } else { 0 });
                let text = |k| cx.args.text(k).map(String::from);
                let o = match cx.args.need_text("action")? {
                    "add" => d.run(Command::AddMarker { sequence: s.id, frame: cx.need_time(s, "time")?, name: text("name").unwrap_or_default(), note: text("note").unwrap_or_default(), color: color.unwrap_or(0), duration: duration.unwrap_or(0) })?,
                    "update" => d.run(Command::UpdateMarker { id: cx.args.id("marker")?, frame: cx.time(s, "time")?, name: text("name"), note: text("note"), color, duration })?,
                    _ => d.run(Command::RemoveMarker { id: cx.args.id("marker")? })?,
                };
                cx.finish("Change marker", d, json!({ "marker": o.created.first() }))
            },
        },
        ToolDef {
            name: "multicam_create",
            title: "Sync cameras",
            about: "Lines up recordings of the same event by their sound as a multicam that clip_add can place.",
            kind: Kind::Work,
            args: &[("media", "ids", "At least two."), ("name?", "text", ""), ("wait?", "flag", "Default true.")],
            run: |cx| {
                let media = cx.args.need_ids("media")?;
                cx.work(|s| s.sync_multicam_as(cx.who, cx.args.text("name").unwrap_or(""), media.clone()))
            },
        },
        ToolDef {
            name: "multicam_switch",
            title: "Switch camera",
            about: "Cuts a multicam clip to another angle from a time on.",
            kind: Kind::Edit,
            args: &[("clip", "id", ""), ("time", "time", ""), ("angle", "integer", "Counts from 0.")],
            run: |cx| {
                let p = cx.project();
                let (s, _, c) = cx.clip(&p, "clip")?;
                let mut d = cx.draft()?;
                let o = d.run(Command::SwitchAngle { clip: c.id, frame: cx.need_time(s, "time")?, angle: cx.args.int("angle").unwrap_or(0).max(0) as usize })?;
                cx.finish("Switch angle", d, json!({ "created": o.created }))
            },
        },
        ToolDef {
            name: "apply_commands",
            title: "Run raw edit commands",
            about: "Runs a list of the editor's own commands as one undo step, for what no other tool does. Frames, not seconds. vouy-video://docs/commands has all commands and fields.",
            kind: Kind::Edit,
            args: &[("commands", r#"[{"type":"object","properties":{"op":{"type":"string"}},"required":["op"]}]"#, "Such as {\"op\":\"split\",\"sequence\":1,\"frame\":48}."), ("label?", "text", "Name of the undo step.")],
            run: |cx| {
                let mut d = cx.draft()?;
                let mut created = vec![];
                for (i, v) in cx.args.list("commands").iter().enumerate() {
                    // The reader passes over what only the app may write, and the agent would think it was done.
                    let kept = |o: &Value, names: &[&str]| names.iter().find(|n| o.get(**n).is_some()).map(|n| vv_core::papers::app_only(n));
                    let media = v["op"].as_str().is_some_and(|op| op.ends_with("_media"));
                    if let Some(e) = kept(v, &["app", "sign", "found"]).or_else(|| kept(&v["patch"], if media { &["app", "rights", "offset", "waiting"] } else { &["app", "sign"] })) {
                        return Err(format!("Command {} failed: {e} Nothing was changed.", i + 1).into());
                    }
                    let c: Command = serde_json::from_value(v.clone()).map_err(|e| format!("Command {} is not right: {e}. See vouy-video://docs/commands.", i + 1))?;
                    created.push(d.run(c).map_err(|e| match e {
                        Stop::Said(s) => Stop::Said(format!("Command {} failed: {s} Nothing was changed.", i + 1)),
                        e => e,
                    })?.created);
                }
                cx.finish(cx.args.text("label").unwrap_or("Agent edit"), d, json!({ "created": created }))
            },
        },
    ]
}

pub fn linked(cx: &Cx) -> bool {
    cx.args.flag("linked").unwrap_or(true)
}

/// Applies a draft and returns the clips as they are now.
fn timeline_get(cx: &Cx) -> Out {
    let (p, revision) = cx.now();
    let s = cx.sequence(&p)?;
    let mut range = (cx.args.get("from").is_some() || cx.args.get("to").is_some()).then_some((cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(s.duration())));
    if let Some(id) = cx.args.maybe_id("scene") {
        let scene = s.scenes.iter().find(|x| x.id == id).ok_or_else(|| Stop::Said(format!("There is no scene {id}. Use scene_list to see them.")))?;
        // With from or to as well, the stretch is the part of them that lies in the scene.
        let (a, b) = range.unwrap_or((scene.start, scene.start + scene.duration));
        range = Some((a.max(scene.start), b.min(scene.start + scene.duration)));
    }
    let only = cx.args.ids("tracks");
    if let Some(missing) = only.iter().find(|id| !s.tracks.iter().any(|t| t.id == **id)) {
        return Err(format!("There is no track {missing}. timeline_get with detail: outline shows the tracks.").into());
    }
    if cx.args.text("detail") == Some("outline") {
        let mut v = describe::outline(&p, s);
        v["revision"] = revision.into();
        // What is wrong at a glance. film_check looks closer.
        let offline: Vec<&str> = p.media.iter().filter(|m| cx.session().is_offline(m.id)).map(|m| m.name.as_str()).collect();
        let mut problems = vec![];
        if !offline.is_empty() {
            problems.push(format!("{} media file{} cannot be found, such as {}. Use media_relink.", offline.len(), if offline.len() == 1 { "" } else { "s" }, describe::clip_text(offline[0], 60)));
        }
        let locked = s.tracks.iter().filter(|t| t.locked).count();
        if locked > 0 {
            problems.push(format!("{locked} track{} locked.", if locked == 1 { " is" } else { "s are" }));
        }
        let apart = vv_core::query::out_of_step(s);
        if let Some(first) = apart.first() {
            let n = apart.len();
            problems.push(format!("{n} linked clip{} out of step, such as clip {} by {} frames against clip {}. clip_group with in_step helps.", if n == 1 { " is" } else { "s are" }, first.clip, first.frames, first.other));
        }
        v["problems"] = json!(problems);
        return said(v);
    }
    let full = cx.args.text("detail") == Some("full");
    let at = cx.clock(s);
    // Sizes are counted before the answer is put together. A second, smaller try covers what the count missed.
    for room in [describe::LONGEST - 1500, describe::LONGEST / 2, describe::LONGEST / 5] {
        let (mut v, stop) = describe::paged(&p, s, range, &only, full, room);
        v["revision"] = revision.into();
        if let Some(frame) = stop {
            let (from, to) = (at.seconds(frame), range.map(|r| at.seconds(r.1)));
            v["complete"] = false.into();
            v["next"] = match to {
                Some(to) => json!({ "from": from, "to": to }),
                None => json!({ "from": from }),
            };
            if !only.is_empty() {
                v["next"]["tracks"] = json!(only);
            }
            v["note"] = format!("This answer stops at {from} s of {} s to stay small. Call timeline_get again with the values in next to read on, or with detail: outline for a map of the whole film.", at.seconds(s.duration())).into();
        }
        if v.to_string().len() <= describe::LONGEST {
            return said(v);
        }
    }
    let mut v = describe::outline(&p, s);
    v["revision"] = revision.into();
    v["note"] = "This stretch holds more than fits into one answer, so here is the map. Ask for a shorter stretch with from and to.".into();
    said(v)
}

pub fn show(cx: &Cx, label: &str, d: Draft, ids: &[Id]) -> Out {
    let v: Vec<Value> = ids.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
    cx.finish(label, d, json!({ "clips": v }))
}

fn track_edit(cx: &Cx) -> Out {
    let p = cx.project();
    let mut d = cx.draft()?;
    let patch = TrackPatch {
        name: cx.args.text("name").map(String::from),
        locked: cx.args.flag("locked"),
        muted: cx.args.flag("muted"),
        solo: cx.args.flag("solo"),
        hidden: cx.args.flag("hidden"),
        sync: cx.args.flag("sync"),
        height: None,
        style: cx.args.read("caption_style")?,
        role: match cx.args.text("group") {
            None => None,
            Some("auto") => Some(None),
            Some(g) => Some(Some(TrackRole::from_key(g).ok_or_else(|| format!("'{g}' is not a group. Use caption, title, look, picture, voice, music, sound, or auto to let the app work it out."))?)),
        },
    };
    let index = cx.args.int("index").map(|i| i.max(0) as usize);
    match cx.args.need_text("action")? {
        "add" => {
            let s = cx.sequence(&p)?;
            let kind = match cx.args.text("kind") {
                Some("audio") => TrackKind::Audio,
                Some("caption") => TrackKind::Caption,
                _ => TrackKind::Video,
            };
            let id = d.run(Command::AddTrack { sequence: s.id, kind, name: patch.name.clone(), index, role: patch.role.flatten() })?.first();
            d.run(Command::UpdateTrack { id, patch })?;
            cx.finish("Add track", d, json!({ "track": id }))
        }
        "remove" => {
            d.run(Command::RemoveTrack { id: cx.args.id("track")? })?;
            cx.finish("Remove track", d, json!({}))
        }
        "move" => {
            d.run(Command::MoveTrack { id: cx.args.id("track")?, index: index.ok_or("'index' is missing.")? })?;
            cx.finish("Move track", d, json!({}))
        }
        _ => {
            d.run(Command::UpdateTrack { id: cx.args.id("track")?, patch })?;
            cx.finish("Change track", d, json!({}))
        }
    }
}

pub fn placement(cx: &Cx) -> Placement {
    match cx.args.text("placement") {
        Some("insert") => Placement::Insert,
        Some("append") => Placement::Append,
        Some("strict") => Placement::Strict,
        _ => Placement::Overwrite,
    }
}

/// A track of the kind that is free in a range, from the top of the used ones, or a new one above.
pub fn free_track(d: &mut Draft, sequence: Id, kind: TrackKind, from: i64, to: i64, skip: usize) -> Result<Id, Stop> {
    let found = {
        let s = d.project().sequence(sequence).ok_or("That sequence does not exist.")?;
        s.tracks_of(kind).skip(skip).find(|t| !t.locked && t.is_free(from, to, &[])).map(|t| t.id)
    };
    match found {
        Some(id) => Ok(id),
        None => Ok(d.run(Command::AddTrack { sequence, kind, name: None, index: None, role: None })?.first()),
    }
}

/// True when a sequence or multicam group has something to hear.
fn nested_sound(p: &Project, c: &Content) -> bool {
    match c {
        Content::Sequence { sequence } => p.sequence(*sequence).is_some_and(|s| s.tracks_of(TrackKind::Audio).any(|t| !t.clips.is_empty())),
        Content::Multicam { multicam, angle } => p
            .multicam(*multicam)
            .and_then(|m| m.angles.get(m.audio_angle.unwrap_or(*angle)))
            .and_then(|a| p.media(a.media))
            .is_some_and(|m| m.info.has_audio),
        _ => false,
    }
}

/// Lowest track index from which everything above is free, so a new layer is not hidden.
fn layer_floor(p: &Project, sequence: Id, from: i64, to: i64) -> usize {
    p.sequence(sequence).map_or(0, |s| s.tracks_of(TrackKind::Video).enumerate().filter(|(_, t)| !t.is_free(from, to, &[])).map(|(i, _)| i + 1).max().unwrap_or(0).max(1))
}

fn clip_add(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let rate = s.settings.rate;
    let clock = cx.clock(&s);
    let mut d = cx.draft()?;
    let place = placement(cx);
    let mut made: Vec<Id> = vec![];
    let mut short: Vec<String> = vec![];
    if cx.args.list("clips").is_empty() {
        return Err("'clips' is empty.".into());
    }
    for (i, v) in cx.args.list("clips").iter().enumerate() {
        let a = crate::args::Args(v);
        let wrong = |e: &str| Stop::Said(format!("Clip {}: {e}", i + 1));
        let start = a.get("start").map(|t| clock.frames(t)).transpose()?;
        let given = a.get("start");
        let long = |at: i64| a.get("duration").map(|t| clock.length(given, at, t)).transpose();
        let track = a.maybe_id("track");
        let params = a.params("params", rate)?;
        let transform = a.params("transform", rate)?;
        let blend = match a.text("blend") {
            Some(b) => serde_json::from_value(json!(b)).map_err(|_| wrong(&format!("there is no blend mode '{b}'. See catalog blend_modes.")))?,
            None => Default::default(),
        };
        if let Some(media) = a.maybe_id("media") {
            let m = d.project().media(media).ok_or_else(|| wrong(&format!("there is no media item {media}. Use media_list.")))?.clone();
            let speed = a.num("speed").unwrap_or(1.0).clamp(0.01, 100.0);
            let src_in = a.num("in").unwrap_or(0.0).max(0.0);
            let with = a.text("with").unwrap_or("both");
            let now = d.project().sequence(s.id).unwrap();
            let picture = m.kind != MediaKind::Audio && with != "sound";
            let sound = m.info.has_audio && with != "picture";
            let tail = |k: TrackKind, id: Option<Id>| now.tracks_of(k).find(|t| id.is_none_or(|id| id == t.id)).and_then(|t| t.clips.last()).map_or(0, |c| c.end());
            let at = start.unwrap_or_else(|| if picture { tail(TrackKind::Video, track) } else { tail(TrackKind::Audio, track.or(a.maybe_id("audio_track"))) });
            // How long the shot lasts in the film, so that it ends where the next one begins. When nothing is said about that it
            // is the rest of the source.
            let rest = (m.kind != MediaKind::Image).then_some(m.info.duration);
            let asked = a.get("duration").is_some() || a.num("out").is_some();
            let length = match (long(at)?, a.num("out").or(rest).map(|o| (o - src_in) / speed)) {
                (Some(l), _) => Some(l),
                (None, Some(x)) if x * rate.fps() >= 0.5 => Some(clock.lasting(given, at, x)),
                _ => asked.then_some(0),
            };
            let alone = m.kind == MediaKind::Image || !(picture && sound);
            let new: Vec<Id> = if alone {
                let kind = if picture { TrackKind::Video } else { TrackKind::Audio };
                let wanted = if picture { track } else { a.maybe_id("audio_track").or(track) };
                let id = match wanted {
                    Some(t) => t,
                    None => now.tracks_of(kind).find(|t| !t.locked).map(|t| t.id).ok_or_else(|| wrong("there is no free track."))?,
                };
                let clip = NewClip {
                    content: Content::Media { media },
                    name: a.text("name").unwrap_or("").into(),
                    start: at,
                    duration: length,
                    src_in,
                    params,
                    transform,
                    blend,
                    speed: (speed != 1.0).then(|| Speed { rate: speed, ..Default::default() }),
                    note: String::new(),
                    made: None,
                };
                d.run(Command::AddClip { track: id, clip: Box::new(clip), placement: place })?.created
            } else {
                let src_out = length.map(|l| src_in + rate.seconds(l) * speed).or(a.num("out"));
                let o = d.run(Command::AddMediaClip { media, video_track: track, audio_track: a.maybe_id("audio_track"), start: at, src_in, src_out, placement: place })?.created;
                let first = o.first().copied().unwrap_or(0);
                set_all(&mut d, first, "transform", &transform)?;
                if blend != Default::default() {
                    d.run(Command::UpdateClips { ids: vec![first], patch: Box::new(ClipPatch { blend: Some(blend), ..Default::default() }) })?;
                }
                if let Some(n) = a.text("name") {
                    d.run(Command::UpdateClips { ids: vec![first], patch: Box::new(ClipPatch { name: Some(n.into()), ..Default::default() }) })?;
                }
                o
            };
            if speed != 1.0
                && !alone
                && let Some(id) = new.first()
            {
                d.run(Command::SetSpeed { id: *id, speed: Speed { rate: speed, ..Default::default() }, ripple: false, keep_length: false, linked: true })?;
                // The source was taken in whole frames, and at another speed they are not whole any more.
                let now = d.project().find_clip(*id).map(|(_, _, c)| (c.start, c.duration));
                if let (Some(l), Some((from, is))) = (length, now)
                    && l != is
                {
                    d.run(Command::Trim { id: *id, edge: Edge::End, to: from + l, ripple: false, linked: true })?;
                }
            }
            if let (Some(length), Some((_, _, c))) = (length.filter(|_| asked), new.first().and_then(|id| d.project().find_clip(*id)))
                && c.duration < length
            {
                let (got, asked) = (round(rate.seconds(c.duration)), round(rate.seconds(length)));
                short.push(format!("Clip {} lasts {got} s and not {asked} s, because its source ends there. To hold its last picture use clip_speed with freeze, then clip_trim.", c.id));
            }
            made.extend(new);
            continue;
        }
        let content = if let Some(g) = a.text("generator") {
            vv_core::registry::generator(g).ok_or_else(|| wrong(&format!("there is no generator '{g}'. {}", vv_core::registry::suggest(g, &vv_core::registry::GENERATORS))))?;
            Content::Generator { kind: g.into() }
        } else if let Some(n) = a.maybe_id("nested_sequence") {
            Content::Sequence { sequence: n }
        } else if let Some(m) = a.maybe_id("multicam") {
            Content::Multicam { multicam: m, angle: a.int("angle").unwrap_or(0).max(0) as usize }
        } else {
            match a.text("type") {
                Some("adjustment") => Content::Adjustment,
                Some("null") => Content::Null,
                Some("camera") => Content::Camera,
                _ => return Err(wrong("say what it shows: media, generator, type, nested_sequence or multicam.")),
            }
        };
        let film = matches!(content, Content::Sequence { .. } | Content::Multicam { .. });
        let speed = a.num("speed").filter(|_| film).unwrap_or(1.0).clamp(0.01, 100.0);
        let ends = a.num("out").filter(|_| film);
        let natural = d.project().source_duration(&content).map(|x| rate.frames((ends.map_or(x, |o| o.min(x)) - a.num("in").unwrap_or(0.0)) / speed));
        let at = start.unwrap_or(clock.playhead);
        let length = long(at)?.or(natural).unwrap_or_else(|| rate.frames(5.0)).max(1);
        let track = match track {
            Some(t) => t,
            None => {
                let floor = if matches!(content, Content::Sequence { .. } | Content::Multicam { .. }) { 0 } else { layer_floor(d.project(), s.id, at, at + length) };
                free_track(&mut d, s.id, TrackKind::Video, at, at + length, floor)?
            }
        };
        let clip = NewClip { content, name: a.text("name").unwrap_or("").into(), start: at, duration: Some(length), src_in: a.num("in").unwrap_or(0.0), params, transform, blend, speed: (speed != 1.0).then(|| Speed { rate: speed, ..Default::default() }), note: String::new(), made: None };
        let sound = a.text("with").unwrap_or("both") != "picture" && nested_sound(d.project(), &clip.content) && d.project().sequence(s.id).and_then(|s| s.track(track)).is_some_and(|t| t.kind != TrackKind::Audio);
        let below = sound.then(|| NewClip { params: Default::default(), transform: Default::default(), ..clip.clone() });
        let mut new = d.run(Command::AddClip { track, clip: Box::new(clip), placement: place })?.created;
        // The sound of a sequence inside goes on a track for sound, like the sound of a file.
        if let Some(mut clip) = below {
            // Where the picture went. Insert and append may have moved it.
            clip.start = new.first().and_then(|id| d.project().find_clip(*id)).map_or(at, |(_, _, c)| c.start);
            let track = match a.maybe_id("audio_track") {
                Some(t) => t,
                None => free_track(&mut d, s.id, TrackKind::Audio, clip.start, clip.start + length, 0)?,
            };
            let placement = if place == Placement::Strict { place } else { Placement::Overwrite };
            new.extend(d.run(Command::AddClip { track, clip: Box::new(clip), placement })?.created);
            d.run(Command::Link { ids: new.clone() })?;
        }
        made.extend(new);
    }
    let clips: Vec<Value> = made.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
    let mut v = json!({ "clips": clips });
    if !short.is_empty() {
        v["shortened"] = json!(short);
    }
    cx.finish(if made.len() == 1 { "Add clip" } else { "Add clips" }, d, v)
}

/// Sets every param of a group, with its keyframes.
pub fn set_all(d: &mut Draft, clip: Id, group: &str, params: &ParamMap) -> Result<(), Stop> {
    for (k, p) in params {
        let path = format!("{group}.{k}");
        d.run(Command::SetParam { clip, path: path.clone(), value: p.value.clone() })?;
        for key in &p.keys {
            d.run(Command::SetKey { clip, path: path.clone(), frame: key.t, value: key.v.clone(), ease: Some(key.ease) })?;
        }
        if p.expr.is_some() {
            d.run(Command::SetExpression { clip, path, expression: p.expr.clone() })?;
        }
    }
    Ok(())
}

fn clip_move(cx: &Cx) -> Out {
    let p = cx.project();
    let ids = cx.args.need_ids("clips")?;
    let mut first = i64::MAX;
    let mut seq: Option<&Sequence> = None;
    for id in &ids {
        let (s, _, c) = find_clip(&p, *id)?;
        first = first.min(c.start);
        seq = Some(s);
    }
    let s = seq.unwrap();
    let to = match (cx.time(s, "to")?, cx.args.num("by")) {
        (Some(t), _) => t,
        (None, Some(b)) => first + s.settings.rate.frames(b),
        _ => first,
    };
    let up = cx.args.int("tracks_up").unwrap_or(0) as i32;
    let mut d = cx.draft()?;
    if cx.args.is("copy") {
        let made = d.run(Command::CopyClips { ids, at: to, track_delta: up, placement: placement(cx) })?.created;
        return show(cx, "Copy clips", d, &made);
    }
    d.run(Command::MoveClips { ids: ids.clone(), delta: to - first, track_delta: up, placement: placement(cx), linked: linked(cx) })?;
    show(cx, "Move clips", d, &ids)
}

fn clip_update(cx: &Cx) -> Out {
    let ids = cx.args.need_ids("clips")?;
    let p = cx.project();
    let mut d = cx.draft()?;
    let blend = match cx.args.text("blend") {
        Some(b) => Some(serde_json::from_value(json!(b)).map_err(|_| format!("There is no blend mode '{b}'. See catalog blend_modes."))?),
        None => None,
    };
    let base = ClipPatch {
        name: cx.args.text("name").map(String::from),
        enabled: cx.args.flag("enabled"),
        label: cx.args.int("label").map(|n| n.clamp(0, 8) as u8),
        blend,
        three_d: cx.args.flag("three_d"),
        motion_blur: cx.args.flag("motion_blur"),
        parent: cx.args.maybe_id("parent"),
        note: cx.args.text("note").map(String::from),
        content: None,
        made: None,
    };
    for id in &ids {
        let (_, _, c) = find_clip(&p, *id)?;
        let content = match (&c.content, cx.args.maybe_id("replace_media"), cx.args.int("angle")) {
            (_, Some(media), _) => Some(Content::Media { media }),
            (Content::Multicam { multicam, .. }, None, Some(a)) => Some(Content::Multicam { multicam: *multicam, angle: a.max(0) as usize }),
            _ => None,
        };
        d.run(Command::UpdateClips { ids: vec![*id], patch: Box::new(ClipPatch { content, ..base.clone() }) })?;
    }
    show(cx, "Change clips", d, &ids)
}

fn clip_speed(cx: &Cx) -> Out {
    let p = cx.project();
    let (s, _, c) = cx.clip(&p, "clip")?;
    let mut v = serde_json::to_value(&c.speed).map_err(|e| e.to_string())?;
    if let Some(r) = cx.args.num("speed") {
        v["rate"] = r.clamp(0.01, 100.0).into();
        v["ramp"] = Value::Null;
    }
    for k in ["reverse", "freeze", "keep_pitch"] {
        if let Some(f) = cx.args.flag(k) {
            v[k] = f.into();
        }
    }
    if let Some(f) = cx.args.text("smooth") {
        v["fill"] = json!(if f == "flow" { "optical_flow" } else { f });
    }
    let mut speed: Speed = serde_json::from_value(v).map_err(|e| e.to_string())?;
    let ramp = cx.args.list("ramp");
    if !ramp.is_empty() {
        let mut param = vv_core::Param::from(ramp[0]["speed"].as_f64().unwrap_or(1.0));
        for r in ramp {
            let ease = r.get("ease").map(|e| serde_json::from_value(e.clone())).transpose().map_err(|e| format!("'ease' is not right: {e}"))?;
            let at = s.settings.rate.frames(r["time"].as_f64().unwrap_or(0.0));
            param.set_key(at, r["speed"].as_f64().unwrap_or(1.0).clamp(0.01, 100.0).into(), ease);
        }
        speed.ramp = Some(param);
    }
    let mut d = cx.draft()?;
    d.run(Command::SetSpeed { id: c.id, speed, ripple: cx.args.flag("ripple").unwrap_or(true), keep_length: cx.args.is("keep_length"), linked: linked(cx) })?;
    show(cx, "Change speed", d, &[c.id])
}

/// A clock for times inside a clip.
pub fn inner(s: &Sequence, c: &vv_core::Clip, playhead: i64) -> Clock {
    Clock { rate: s.settings.rate, end: c.duration, playhead: playhead - c.start }
}
