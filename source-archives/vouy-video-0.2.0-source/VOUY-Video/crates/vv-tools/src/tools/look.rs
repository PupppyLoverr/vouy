use super::timeline::{free_track, show};
use crate::args::{Clock, round};
use crate::follow::{self, Band, Follow};
use crate::{Cx, Draft, Kind, Out, Stop, ToolDef, describe, find_clip, pictures, said};
use serde_json::{Value, json};
use std::sync::Arc;
use vv_core::edit::{ClipPatch, MaskPatch, Target};
use vv_core::registry::{self, Def};
use vv_core::{Align, Blend, Command, Ease, Id, MaskMode, MaskShape, TrackKind, Value as Setting};
use vv_library::Kind as AssetKind;
use vv_mcp::{Content, ToolResult};

const EASE: &str = "hold, linear, ease_in, ease_out, ease_in_out, expo_in, expo_out, expo_in_out, back_in, back_out, back_in_out, elastic_out, bounce_out, {\"bezier\":[x1,y1,x2,y2]} or {\"spring\":{\"stiffness\":120,\"damping\":14}}.";

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "catalog",
            title: "List what is available",
            about: "Lists effects, transitions, generators (titles, text, shapes, backgrounds) and more. Give a kind to see its settings with ranges, before you use it for the first time.",
            kind: Kind::Read,
            args: &[
                ("of", "any", "effects, audio_effects, transitions, generators, transform, mask, camera, channel, blend_modes, easings, export_presets, models or voices. A list answers all in one call."),
                ("kind?", "text", "One kind, for its settings."),
                ("query?", "text", "Part of a name, category or description."),
            ],
            run: catalog,
        },
        ToolDef {
            name: "effect_add",
            title: "Add effect",
            about: "Adds a picture effect or a colour correction to clips. For the whole film add it to an adjustment clip. A setting is a plain value or animated {\"value\", \"keys\": [...]}, with keys as in animate.",
            kind: Kind::Edit,
            args: &[("clips", "ids", ""), ("kind", "text", "From catalog effects."), ("params?", "map", ""), ("index?", "integer", "Place in the stack, 0 is applied first."), ("mask?", "id", "Limits the effect to a mask of the clip.")],
            run: |cx| {
                let ids = cx.args.need_ids("clips")?;
                let mut d = cx.draft()?;
                let kind = known(cx.args.need_text("kind")?, &registry::EFFECTS, "effect")?;
                let mut made = vec![];
                for id in ids {
                    find_clip(d.project(), id)?;
                    let e = d.run(Command::AddEffect { target: Target::Clip { id }, kind: kind.into(), params: cx.params("params")?, index: cx.args.int("index").map(|i| i.max(0) as usize) })?.first();
                    if let Some(m) = cx.args.maybe_id("mask") {
                        d.run(Command::SetEffectMasks { effect: e, masks: vec![m] })?;
                    }
                    made.push(json!({ "clip": id, "effect": e }));
                }
                cx.finish("Add effect", d, json!({ "added": made }))
            },
        },
        ToolDef {
            name: "effect_update",
            title: "Change effect",
            about: "Changes settings, order, masks or on and off of a picture or sound effect, or removes it.",
            kind: Kind::Edit,
            args: &[("effect", "id", ""), ("params?", "map", ""), ("enabled?", "flag", ""), ("index?", "integer", ""), ("masks?", "ids", "Masks that limit it. Empty: no limit."), ("remove?", "flag", "Takes the effect away.")],
            run: effect_update,
        },
        ToolDef {
            name: "param_set",
            title: "Set a setting",
            about: "Sets any setting of a clip to a fixed value. set in the answer has the values now. Paths: transform.position, transform.scale, transform.opacity, params.text, params.color, audio.volume, fx.<effect id>.<key>, audiofx.<effect id>.<key>, mask.<mask id>.<key>. Position: pixels from the centre. Scale: percent as [x, y]. Opacity: 0 to 100. Volume: dB.",
            kind: Kind::Edit,
            args: &[("clips", "ids", ""), ("values", "map", "Path to value, such as {\"transform.scale\": [110, 110]}.")],
            run: |cx| {
                let ids = cx.args.need_ids("clips")?;
                let values = cx.args.get("values").and_then(Value::as_object).filter(|v| !v.is_empty()).ok_or("Give at least one path with its value, such as {\"transform.opacity\": 50}.")?;
                let mut d = cx.draft()?;
                for id in &ids {
                    for (path, v) in values {
                        let value: Setting = serde_json::from_value(v.clone()).map_err(|_| format!("{path} needs a number, a list of numbers, text, or true or false."))?;
                        d.run(Command::SetParam { clip: *id, path: path.clone(), value })?;
                    }
                }
                // What was set, as it is stored: a value may have been fitted to its limits.
                let mut set = vec![];
                for id in &ids {
                    let c = find_clip(d.project(), *id)?.2;
                    set.extend(values.keys().map(|path| json!({ "clip": id, "path": path, "value": setting_at(c, path).map(|p| json!(p.value)) })));
                }
                let clips: Vec<Value> = ids.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
                cx.finish("Change settings", d, json!({ "set": set, "clips": clips }))
            },
        },
        ToolDef {
            name: "animate",
            title: "Animate",
            about: "Sets keyframes on a setting of a clip, in place of the old ones unless keep. Times count from the start of the clip. Positions move along a curve.",
            kind: Kind::Edit,
            args: &[
                ("clip", "id", ""),
                ("path", "text", "See param_set."),
                ("keys?", r#"[{"type":"object","properties":{"time":{"type":["number","string"]},"t":{"type":"integer"},"value":{},"v":{},"ease":{}}}]"#, "time in seconds or t in frames, value or v, and ease to the next key."),
                ("ease?", "any", "For keys without their own: hold, linear, ease_, expo_ or back_ with in, out or in_out, elastic_out, bounce_out, {\"bezier\":[x1,y1,x2,y2]} or {\"spring\":{\"stiffness\":120,\"damping\":14}}."),
                ("expression?", "text", "Instead of keys, such as sin(t*2)*10. Empty removes it. See vouy-video://docs/expressions."),
                ("keep?", "flag", ""),
            ],
            run: animate,
        },
        ToolDef {
            name: "follow_sound",
            title: "Follow the sound",
            about: "Makes a setting follow the loudness of the sound, such as scale with the kick drum, as keyframes.",
            kind: Kind::Edit,
            args: &[
                ("clip", "id", ""),
                ("path", "text", "See param_set."),
                ("quiet", "any", "The setting while it is quiet."),
                ("loud", "any", "The setting at the loudest moments."),
                ("track?", "id", "Default: the whole mix."),
                ("band?", "all|low|middle|high", "low is kick and bass, high hi-hats. Default all."),
                ("release?", "number", "Seconds until a peak dies away. Default 0.2."),
            ],
            run: follow_sound,
        },
        ToolDef {
            name: "mask_edit",
            title: "Masks",
            about: "Adds, changes or removes a mask. It cuts out the clip, or with cuts_layer false only limits effects that name it. subject finds the person or main thing. matte uses another clip, which is then not drawn itself.",
            kind: Kind::Edit,
            args: &[
                ("action", "add|update|remove", ""),
                ("clip?", "id", "For add."),
                ("mask?", "id", "For update and remove."),
                ("shape?", "rectangle|ellipse|path|subject|matte", ""),
                ("points?", r#"[{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":6}]"#, "For path, from 0 to 1: [x, y] or [x, y, in_x, in_y, out_x, out_y]."),
                ("matte_clip?", "id", ""),
                ("use_brightness?", "flag", "For matte, not its transparency."),
                ("params?", "map", "center [x,y], size [w,h] from 0 to 1, rotation, feather, expand, opacity, roundness."),
                ("mode?", "add|subtract|intersect", ""),
                ("invert?", "flag", ""),
                ("cuts_layer?", "flag", "Default true."),
                ("name?", "text", ""),
            ],
            run: mask_edit,
        },
        ToolDef {
            name: "transition_add",
            title: "Add transitions",
            about: "Puts a transition on cuts: right of the clips in left, or on every cut of a track. edge start or end fades one clip.",
            kind: Kind::Edit,
            args: &[
                ("kind", "text", "From catalog, or a library id such as transition/soft-zoom."),
                ("left?", "ids", "Clips left of the cuts."),
                ("track?", "id", "With every."),
                ("every?", "flag", ""),
                ("edge?", "cut|start|end", "Default cut."),
                ("seconds?", "number", "Default 0.5."),
                ("align?", "center|start|end", "Where it sits on the cut."),
                ("ease?", "any", "Name such as ease_in_out."),
                ("params?", "map", ""),
            ],
            run: transition_add,
        },
        ToolDef {
            name: "transition_update",
            title: "Change transition",
            about: "Changes kind, length, place or settings of a transition, or removes it.",
            kind: Kind::Edit,
            args: &[("transition", "id", ""), ("kind?", "text", ""), ("seconds?", "number", ""), ("align?", "center|start|end", ""), ("ease?", "any", ""), ("params?", "map", ""), ("remove?", "flag", "")],
            run: |cx| {
                let id = cx.args.id("transition")?;
                let mut d = cx.draft()?;
                if cx.args.is("remove") {
                    d.run(Command::RemoveTransition { id })?;
                    return cx.finish("Remove transition", d, json!({}));
                }
                let rate = d.project().sequences.iter().find(|s| s.tracks.iter().any(|t| t.transitions.iter().any(|x| x.id == id))).map(|s| s.settings.rate).ok_or_else(|| format!("There is no transition {id}."))?;
                let kind = cx.args.text("kind").map(|k| known(k, &registry::TRANSITIONS, "transition")).transpose()?;
                d.run(Command::UpdateTransition {
                    id,
                    kind: kind.map(String::from),
                    duration: cx.args.num("seconds").map(|s| rate.frames(s).max(1)),
                    align: align(cx),
                    ease: ease(cx.args.get("ease"))?,
                    params: cx.args.read("params")?,
                })?;
                cx.finish("Change transition", d, json!({}))
            },
        },
        ToolDef {
            name: "title_add",
            title: "Add title",
            about: "Adds a designed title, lower third, end card or callout with your text, as one clip with layers. library_search kind title shows them and their fields. title_text changes the words later. Plain text: clip_add with generator title.",
            kind: Kind::Edit,
            args: &[
                ("id?", "text", "Such as title/lower-third-clean."),
                ("start?", "time", ""),
                ("seconds?", "number", "Default 4."),
                ("fields?", "map", "Field name to text."),
                ("titles?", r#"[{"type":"object","properties":{"id":{"type":"string"},"start":{"type":["number","string"]},"seconds":{"type":"number"},"fields":{"type":"object"}},"required":["id","start"]}]"#, "Several titles as one step."),
                ("sequence?", "id", ""),
            ],
            run: title_add,
        },
        ToolDef {
            name: "title_text",
            title: "Change the words of a title",
            about: "Sets the words of a title or a text clip. timeline_get shows the layers with ids and words. param_set with the id of a layer changes its size, colour and place.",
            kind: Kind::Edit,
            args: &[("clip", "id", "The title."), ("text", "text", ""), ("layer?", "id", "Default: the lowest text layer.")],
            run: |cx| {
                let id = cx.args.id("clip")?;
                let text = cx.args.need_text("text")?.to_string();
                let mut d = cx.draft()?;
                find_clip(d.project(), id)?;
                d.run(Command::SetTitleText { clip: id, text, layer: cx.args.maybe_id("layer") })?;
                show(cx, "Change title text", d, &[id])
            },
        },
        ToolDef {
            name: "title_redraw",
            title: "Draw a title again",
            about: "Draws designed titles and charts again: for the shape the film has now, or with other words or colours. What was set or changed on the clip stays. Titles whose layers were changed by hand are left alone and named under kept.",
            kind: Kind::Edit,
            args: &[
                ("clips?", "ids", "Default: all."),
                ("fields?", "map", "For one title."),
                ("size?", "numbers", "Width and height. Default: the film."),
                ("sequence?", "id", ""),
            ],
            run: title_redraw,
        },
        ToolDef {
            name: "title_gather",
            title: "Gather old titles",
            about: "Makes titles that lie as several clips above each other, as earlier versions made them, one clip with layers each. Only those that look the same afterwards. Tracks that held nothing else go.",
            kind: Kind::Edit,
            args: &[("sequence?", "id", "")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let plan = vv_core::ops::gather_titles(&p, s.id);
                let mut d = cx.draft()?;
                let mut made = vec![];
                for c in plan {
                    made.extend(d.run(c)?.created);
                }
                let clips: Vec<Value> = made.iter().filter_map(|id| d.project().find_clip(*id)).filter(|(q, _, _)| q.id == s.id).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
                let mut v = json!({ "titles": clips.len(), "clips": clips });
                if clips_empty(&v) {
                    v["note"] = "No title of several clips was found that can become one clip and look the same.".into();
                }
                cx.finish("Gather titles", d, v)
            },
        },
        ToolDef {
            name: "look_apply",
            title: "Apply a look",
            about: "Adds a colour look or LUT from the library, or a .cube file, to clips. Without clips an adjustment layer covers the whole film.",
            kind: Kind::Edit,
            args: &[("id?", "text", "Such as look/warm-film. From library_search."), ("file?", "text", "A .cube file."), ("clips?", "ids", ""), ("strength?", "number", "0 to 100, for LUTs."), ("sequence?", "id", "")],
            run: look_apply,
        },
        ToolDef {
            name: "motion_apply",
            title: "Apply motion",
            about: "Animates clips with a motion preset, such as a slow push in. See library_search with kind motion.",
            kind: Kind::Edit,
            args: &[("id", "text", "Such as motion/slow-push-in."), ("clips", "ids", "")],
            run: |cx| {
                let ids = cx.args.need_ids("clips")?;
                let id = cx.args.need_text("id")?;
                let mut d = cx.draft()?;
                for clip in &ids {
                    find_clip(d.project(), *clip)?;
                    let cs = vv_library::motion(id, d.project(), *clip).ok_or_else(|| missing_asset(id, AssetKind::Motion))?;
                    for c in cs {
                        d.run(c)?;
                    }
                }
                show(cx, "Apply motion", d, &ids)
            },
        },
        ToolDef {
            name: "graph_set",
            title: "Set effect graph",
            about: "Replaces the effect stack of a clip with a node graph, for compositing. Read vouy-video://docs/graph. Without graph it goes back to the stack.",
            kind: Kind::Edit,
            args: &[("clip", "id", ""), ("graph?", "map", "")],
            run: |cx| {
                let id = cx.args.id("clip")?;
                let graph: Option<vv_core::Graph> = cx.args.read("graph")?;
                let mut d = cx.draft()?;
                d.run(Command::SetGraph { clip: id, graph: graph.map(Into::into) })?;
                show(cx, "Set effect graph", d, &[id])
            },
        },
        ToolDef {
            name: "stabilise",
            title: "Stabilise",
            about: "Measures camera shake in a clip and smooths it with an effect whose settings can be changed.",
            kind: Kind::Work,
            args: &[("clip", "id", ""), ("wait?", "flag", "Default true.")],
            run: |cx| {
                let clip = crate::find_clip(&cx.project(), cx.args.id("clip")?)?.2.id;
                cx.call.long_running("Measuring camera shake");
                cx.work(|s| s.stabilise_as(cx.who, clip))
            },
        },
        ToolDef {
            name: "track_motion",
            title: "Track movement",
            about: "Follows something in a clip and writes its movement as keyframes onto a mask or another clip, such as a label. Say where it is at one time.",
            kind: Kind::Work,
            args: &[
                ("clip", "id", ""),
                ("time?", "time", "When it is there, on the timeline. Default is the clip start."),
                ("center", "numbers", "[x, y] from 0 to 1."),
                ("size?", "numbers", "[w, h] from 0 to 1, default [0.1, 0.1]."),
                ("mask?", "id", "Mask that follows it."),
                ("follower?", "id", "Clip that follows it."),
                ("wait?", "flag", "Default true."),
            ],
            run: |cx| {
                let p = cx.project();
                let (s, _, c) = cx.clip(&p, "clip")?;
                let pair = |k: &str, d: [f64; 2]| -> Result<[f64; 2], Stop> { Ok(cx.args.read::<[f64; 2]>(k)?.unwrap_or(d).map(|x| x.clamp(0.0, 1.0))) };
                let frame = cx.time(s, "time")?.unwrap_or(c.start);
                let target = match (cx.args.maybe_id("mask"), cx.args.maybe_id("follower")) {
                    (Some(m), _) => format!("mask.{m}"),
                    (None, Some(f)) => f.to_string(),
                    _ => return Err("Give a mask or a follower clip that should move along.".into()),
                };
                cx.call.long_running("Tracking");
                let (center, size) = (pair("center", [0.5, 0.5])?, pair("size", [0.1, 0.1])?);
                cx.work(|s| s.track_as(cx.who, c.id, frame, center, size, target.clone()))
            },
        },
        ToolDef {
            name: "view_frame",
            title: "See a frame",
            about: "Renders the finished picture at a time, with light and colour readings. Look after every visual change. To point at something, look with grid, then call again with its squares as cells: place has what mask_edit, track_motion and param_set need.",
            kind: Kind::Read,
            args: &[
                ("time?", "time", "Default is the playhead."),
                ("sequence?", "id", ""),
                ("size?", "integer", "Longest side in pixels, default 960, at most 1920."),
                ("scope?", "waveform|parade|vectorscope|histogram", "Also draws this scope."),
                ("grid?", "flag", super::media::GRID),
                ("cells?", "any", super::media::CELLS),
                ("area?", "numbers", super::media::AREA),
                ("clip?", "id", "With cells. Default is the topmost one there."),
            ],
            run: view_frame,
        },
        ToolDef {
            name: "view_strip",
            title: "See a stretch of the film",
            about: "Renders several frames of the timeline as one sheet, with time and clip under each.",
            kind: Kind::Read,
            args: &[("from?", "time", ""), ("to?", "time", ""), ("count?", "integer", "Default 12, at most 48."), ("times?", "any", "A list of exact times."), ("sequence?", "id", ""), ("size?", "integer", "Longest side in pixels, at most 1536."), ("grid?", "flag", "As in view_frame.")],
            run: view_strip,
        },
        ToolDef {
            name: "layout_apply",
            title: "Arrange pictures",
            about: "Shows several clips at once. side_by_side, stacked and corner (the second small over the first) take 2 clips, thirds and large_and_two 3, grid 4, 6 or 9, full 1 (fills the frame again). Clips come to the start of the first one, on tracks above it, and the film closes up.",
            kind: Kind::Edit,
            args: &[
                ("layout", "side_by_side|stacked|corner|thirds|large_and_two|grid|full", ""),
                ("clips", "ids", "Left to right, then down. The first gets the large place."),
                ("gap?", "number", "Pixels between the pictures. Default 0."),
                ("corner?", "top_left|top_right|bottom_left|bottom_right", "For corner. Default bottom_right."),
                ("size?", "number", "For corner: percent of the frame. Default 32 to 42."),
                ("sound?", "first|all", "Default first."),
            ],
            run: layout_apply,
        },
        ToolDef {
            name: "library_search",
            title: "Search the library",
            about: "Finds built-in sounds, music, titles, looks, motion presets, transitions and film templates.",
            kind: Kind::Read,
            args: &[
                ("kind?", "sound|music|title|look|motion|transition|lut|template", ""),
                ("query?", "text", ""),
                ("searches?", r#"[{"type":"object","properties":{"kind":{"type":"string"},"query":{"type":"string"},"limit":{"type":"integer"}}}]"#, "Several searches in one call."),
                ("limit?", "integer", "Default 40."),
                ("offset?", "integer", "Skips this many."),
            ],
            run: |cx| {
                let search = |kind: Option<&str>, query: &str, limit: Option<i64>, offset: usize| -> Result<Value, Stop> {
                    let kind = match kind {
                        Some(k) => Some(kind_of(k).ok_or_else(|| Stop::Said(format!("There is no kind '{k}'. There are: sound, music, title, look, motion, transition, lut, template.")))?),
                        None => None,
                    };
                    let found = vv_library::search(kind, query);
                    let n = limit.unwrap_or(40).clamp(1, 500) as usize;
                    let list: Vec<Value> = found
                        .iter()
                        .skip(offset)
                        .take(n)
                        .map(|a| {
                            let mut v = json!({ "id": a.id, "kind": a.kind, "name": a.name, "category": a.category, "tags": a.tags, "license": a.credit.license });
                            if let Some(s) = a.seconds {
                                v["seconds"] = round(s).into();
                            }
                            if matches!(a.kind, AssetKind::Title | AssetKind::Template) {
                                v["fields"] = vv_library::fields(&a.id).into_iter().map(|(k, l, d)| json!({ "key": k, "label": l, "default": d })).collect();
                            }
                            v
                        })
                        .collect();
                    Ok(json!({ "count": found.len(), "items": list }))
                };
                let many = cx.args.list("searches");
                if !many.is_empty() {
                    let mut all = vec![];
                    for one in many {
                        let mut v = search(one["kind"].as_str(), one["query"].as_str().unwrap_or(""), one["limit"].as_i64().or(Some(12)), 0)?;
                        v["kind"] = one["kind"].clone();
                        v["query"] = one["query"].clone();
                        all.push(v);
                    }
                    return said(json!({ "searches": all }));
                }
                said(search(cx.args.text("kind"), cx.args.text("query").unwrap_or(""), cx.args.int("limit"), cx.args.int("offset").unwrap_or(0).max(0) as usize)?)
            },
        },
    ]
}

pub fn kind_of(k: &str) -> Option<AssetKind> {
    Some(match k {
        "sound" => AssetKind::Sound,
        "music" => AssetKind::Music,
        "title" => AssetKind::Title,
        "look" => AssetKind::Look,
        "motion" => AssetKind::Motion,
        "transition" => AssetKind::Transition,
        "lut" => AssetKind::Lut,
        "template" => AssetKind::Template,
        _ => return None,
    })
}

pub fn missing_asset(id: &str, kind: AssetKind) -> String {
    let words = id.rsplit('/').next().unwrap_or(id).replace('-', " ");
    let near: Vec<&str> = vv_library::search(Some(kind), &words).into_iter().take(5).map(|a| a.id.as_str()).collect();
    if near.is_empty() { format!("There is no '{id}' in the library. Use library_search.") } else { format!("There is no '{id}' in the library. Close ones: {}.", near.join(", ")) }
}

pub fn known<'a>(kind: &'a str, list: &'static [Def], what: &str) -> Result<&'a str, Stop> {
    if list.iter().any(|d| d.kind == kind) { Ok(kind) } else { Err(format!("There is no {what} '{kind}'. {}", registry::suggest(kind, list)).into()) }
}

pub fn ease(v: Option<&Value>) -> Result<Option<Ease>, Stop> {
    let Some(v) = v else { return Ok(None) };
    serde_json::from_value(v.clone()).map(Some).map_err(|_| Stop::Said(format!("{v} is not an ease. Use one of {EASE}")))
}

fn align(cx: &Cx) -> Option<Align> {
    cx.args.text("align").map(|a| match a {
        "start" => Align::Start,
        "end" => Align::End,
        _ => Align::Center,
    })
}

const CATALOGS: &[&str] = &["effects", "audio_effects", "transitions", "generators", "transform", "mask", "camera", "channel", "blend_modes", "easings", "export_presets", "models", "voices"];

fn catalog(cx: &Cx) -> Out {
    let unknown = |of: &str| Stop::Said(format!("There is no catalog '{of}'. There are: {}.", CATALOGS.join(", ")));
    match cx.args.get("of") {
        Some(Value::String(of)) if CATALOGS.contains(&of.as_str()) => catalog_of(cx, of),
        Some(Value::String(of)) => Err(unknown(of)),
        Some(Value::Array(list)) if !list.is_empty() => {
            let mut all = serde_json::Map::new();
            for of in list {
                let of = of.as_str().filter(|o| CATALOGS.contains(o)).ok_or_else(|| unknown(&of.to_string()))?;
                all.insert(of.into(), catalog_of(cx, of)?.structured.unwrap_or(Value::Null));
            }
            said(Value::Object(all))
        }
        _ => Err("'of' is missing. Give one catalog or a list of them.".into()),
    }
}

fn catalog_of(cx: &Cx, of: &str) -> Out {
    let q = cx.args.text("query").unwrap_or("").to_lowercase();
    let defs = |list: &'static [Def]| -> Out {
        if let Some(k) = cx.args.text("kind") {
            let d = list.iter().find(|d| d.kind == k).ok_or_else(|| format!("There is no '{k}'. {}", registry::suggest(k, list)))?;
            return said(json!(d));
        }
        let hit = |d: &&Def| q.is_empty() || [d.kind, d.name, d.category, d.about].iter().any(|t| t.to_lowercase().contains(&q));
        let v: Vec<Value> = list.iter().filter(hit).map(|d| json!({ "kind": d.kind, "name": d.name, "category": d.category, "about": d.about, "settings": d.params.iter().map(|p| p.key).collect::<Vec<_>>() })).collect();
        said(json!({ "count": v.len(), "items": v, "next": "Pass kind to see ranges and defaults." }))
    };
    match of {
        "effects" => defs(&registry::EFFECTS),
        "audio_effects" => defs(&registry::AUDIO_EFFECTS),
        "transitions" => defs(&registry::TRANSITIONS),
        "generators" => defs(&registry::GENERATORS),
        "transform" => said(json!(*registry::TRANSFORM)),
        "mask" => said(json!(*registry::MASK)),
        "camera" => said(json!(*registry::CAMERA)),
        "channel" => said(json!(*registry::STRIP)),
        "blend_modes" => said(json!({ "blend_modes": Blend::ALL })),
        "easings" => said(json!({ "easings": Ease::PRESETS.map(|(name, e)| json!({ "name": name, "ease": e })), "custom": EASE })),
        "export_presets" => said(json!({ "presets": vv_media::export_presets().iter().map(|p| json!({ "id": p.id, "name": p.name, "about": p.about, "extension": p.extension })).collect::<Vec<_>>() })),
        "models" => {
            let dir = cx.session().folders().models();
            said(json!({ "models": vv_ai::models::catalog().iter().map(|m| json!({ "id": m.id, "name": m.name, "about": m.about, "megabytes": m.megabytes, "installed": m.bundled || vv_ai::models::installed(&dir, m.id), "license": m.license, "kind": m.kind })).collect::<Vec<_>>() }))
        }
        _ => {
            let v = vv_ai::voice::voices(&cx.session().folders().models());
            said(json!({ "voices": v.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(), "next": if v.is_empty() { "No voice is installed. Use catalog models, then model_install." } else { "" } }))
        }
    }
}

/// Clip and path prefix of an effect.
pub fn effect_home(p: &vv_core::Project, id: Id) -> Option<(Target, String)> {
    for s in &p.sequences {
        for t in &s.tracks {
            if t.channel.effects.iter().any(|e| e.id == id) {
                return Some((Target::Track { id: t.id }, format!("fx.{id}")));
            }
            for c in &t.clips {
                if c.effects.iter().any(|e| e.id == id) {
                    return Some((Target::Clip { id: c.id }, format!("fx.{id}")));
                }
                if c.audio.effects.iter().any(|e| e.id == id) {
                    return Some((Target::ClipAudio { id: c.id }, format!("audiofx.{id}")));
                }
            }
        }
        if s.master.effects.iter().any(|e| e.id == id) {
            return Some((Target::Master { id: s.id }, format!("fx.{id}")));
        }
    }
    None
}

/// Sets a value with its keys and expression on a clip or a strip.
pub fn set_param(d: &mut Draft, target: &Target, path: &str, p: &vv_core::Param) -> Result<(), Stop> {
    match target {
        Target::Clip { id } | Target::ClipAudio { id } => {
            let clip = *id;
            d.run(Command::ClearKeys { clip, path: path.into() }).ok();
            d.run(Command::SetParam { clip, path: path.into(), value: p.value.clone() })?;
            for k in &p.keys {
                d.run(Command::SetKey { clip, path: path.into(), frame: k.t, value: k.v.clone(), ease: Some(k.ease) })?;
            }
            if p.expr.is_some() {
                d.run(Command::SetExpression { clip, path: path.into(), expression: p.expr.clone() })?;
            }
        }
        t => {
            d.run(Command::SetStripParam { target: t.clone(), path: path.into(), value: p.value.clone(), frame: None, ease: None })?;
            for k in &p.keys {
                d.run(Command::SetStripParam { target: t.clone(), path: path.into(), value: k.v.clone(), frame: Some(k.t), ease: Some(k.ease) })?;
            }
        }
    }
    Ok(())
}

fn effect_update(cx: &Cx) -> Out {
    let id = cx.args.id("effect")?;
    let mut d = cx.draft()?;
    let (target, prefix) = effect_home(d.project(), id).ok_or_else(|| format!("There is no effect {id}. Use clip_get to see the effects of a clip."))?;
    if cx.args.is("remove") {
        d.run(Command::RemoveEffect { effect: id })?;
        return cx.finish("Remove effect", d, json!({}));
    }
    for (k, p) in cx.params("params")? {
        set_param(&mut d, &target, &format!("{prefix}.{k}"), &p)?;
    }
    if let Some(on) = cx.args.flag("enabled") {
        d.run(Command::EnableEffect { effect: id, enabled: on })?;
    }
    if let Some(i) = cx.args.int("index") {
        d.run(Command::MoveEffect { effect: id, index: i.max(0) as usize })?;
    }
    if cx.args.get("masks").is_some() {
        d.run(Command::SetEffectMasks { effect: id, masks: cx.args.ids("masks") })?;
    }
    cx.finish("Change effect", d, json!({}))
}

/// The setting of a clip under a path such as transform.scale or fx.12.amount.
fn setting_at<'c>(c: &'c vv_core::Clip, path: &str) -> Option<&'c vv_core::Param> {
    let (group, rest) = path.split_once('.')?;
    let part = |rest: &str| rest.split_once('.').and_then(|(id, key)| Some((id.parse::<Id>().ok()?, key.to_string())));
    match group {
        "transform" => c.transform.get(rest),
        "params" => c.params.get(rest),
        "audio" => c.audio.params.get(rest),
        "fx" => part(rest).and_then(|(id, key)| c.effects.iter().find(|e| e.id == id)?.params.get(&key)),
        "audiofx" => part(rest).and_then(|(id, key)| c.audio.effects.iter().find(|e| e.id == id)?.params.get(&key)),
        "mask" => part(rest).and_then(|(id, key)| c.masks.iter().find(|m| m.id == id)?.params.get(&key)),
        _ => None,
    }
}

fn animate(cx: &Cx) -> Out {
    let p = cx.project();
    let (s, _, c) = cx.clip(&p, "clip")?;
    let path = cx.args.need_text("path")?.to_string();
    let common = ease(cx.args.get("ease"))?;
    let clock = super::timeline::inner(s, c, cx.session().player().state().frame);
    let mut d = cx.draft()?;
    if let Some(e) = cx.args.text("expression") {
        d.run(Command::SetExpression { clip: c.id, path: path.clone(), expression: Some(e.to_string()).filter(|e| !e.trim().is_empty()) })?;
    }
    let keys = cx.args.list("keys");
    if !keys.is_empty() && !cx.args.is("keep") {
        d.run(Command::ClearKeys { clip: c.id, path: path.clone() }).ok();
    }
    for (i, k) in keys.iter().enumerate() {
        let t = crate::args::key_frame(k, &clock).map_err(|e| format!("Key {}: {e}", i + 1))?.ok_or_else(|| format!("Key {} needs a time: time in seconds or t in frames.", i + 1))?;
        let value: Setting = crate::args::key_value(k).cloned().and_then(|v| serde_json::from_value(v).ok()).ok_or_else(|| format!("Key {} needs a value, under value or v.", i + 1))?;
        let ease = ease(k.get("ease").filter(|e| !e.is_null()))?.or(common);
        d.run(Command::SetKey { clip: c.id, path: path.clone(), frame: t, value, ease })?;
    }
    if keys.is_empty() && cx.args.get("expression").is_none() {
        return Err("Give keys or an expression.".into());
    }
    let id = c.id;
    let (s, t, c) = find_clip(d.project(), id)?;
    let v = describe::clip(d.project(), s, t, c, true);
    let group = path.split('.').next().unwrap_or("").to_string();
    let part = match group.as_str() {
        "transform" => v["transform"].clone(),
        "params" => v["params"].clone(),
        "audio" => v["audio"].clone(),
        _ => json!(null),
    };
    cx.finish("Animate", d, json!({ "clip": id, "path": path, "now": part }))
}

fn follow_sound(cx: &Cx) -> Out {
    let p = cx.project();
    let (_, _, c) = cx.clip(&p, "clip")?;
    let setting = |key: &str| -> Result<Setting, Stop> { serde_json::from_value(cx.args.get(key).cloned().unwrap_or_default()).map_err(|_| format!("'{key}' must be a value of that setting.").into()) };
    let follow = Follow {
        clip: c.id,
        path: cx.args.need_text("path")?.to_string(),
        quiet: setting("quiet")?,
        loud: setting("loud")?,
        band: match cx.args.text("band") {
            Some("low") => Band::Low,
            Some("middle") => Band::Middle,
            Some("high") => Band::High,
            _ => Band::All,
        },
        track: cx.args.maybe_id("track"),
        release: cx.args.num("release").unwrap_or(0.2).clamp(0.0, 10.0),
    };
    let list = follow::commands(cx.session().toolbox(), &p, &follow)?;
    let keys = list.iter().filter(|c| matches!(c, Command::SetKey { .. })).count();
    let mut d = cx.draft()?;
    for c in list {
        d.run(c)?;
    }
    cx.finish("Follow the sound", d, json!({ "clip": follow.clip, "path": follow.path, "keys": keys }))
}

fn mask_edit(cx: &Cx) -> Out {
    let mut d = cx.draft()?;
    let shape = match cx.args.text("shape") {
        None => None,
        Some("rectangle") => Some(MaskShape::Rectangle),
        Some("ellipse") => Some(MaskShape::Ellipse),
        Some("subject") => Some(MaskShape::Subject),
        Some("matte") => Some(MaskShape::Matte { clip: cx.args.id("matte_clip")?, luma: cx.args.is("use_brightness") }),
        Some(_) => {
            let points: Vec<[f64; 6]> = cx.args.read::<Vec<Vec<f64>>>("points")?.unwrap_or_default().iter().map(|p| std::array::from_fn(|i| p.get(i).copied().unwrap_or(0.0))).collect();
            if points.len() < 3 {
                return Err("A path needs at least three points.".into());
            }
            Some(MaskShape::Path { points, closed: true })
        }
    };
    let patch = MaskPatch {
        name: cx.args.text("name").map(String::from),
        shape: shape.clone(),
        mode: cx.args.text("mode").map(|m| match m {
            "subtract" => MaskMode::Subtract,
            "intersect" => MaskMode::Intersect,
            _ => MaskMode::Add,
        }),
        invert: cx.args.flag("invert"),
        cuts_layer: cx.args.flag("cuts_layer"),
        ..Default::default()
    };
    let params = cx.params("params")?;
    // Nobody wants to see the stencil on top of the picture it cuts.
    if let Some(MaskShape::Matte { clip, .. }) = &shape {
        find_clip(d.project(), *clip)?;
        d.run(Command::UpdateClips { ids: vec![*clip], patch: Box::new(ClipPatch { enabled: Some(false), ..Default::default() }) })?;
    }
    match cx.args.need_text("action")? {
        "add" => {
            let clip = cx.args.id("clip")?;
            find_clip(d.project(), clip)?;
            let id = d.run(Command::AddMask { clip, shape: shape.unwrap_or(MaskShape::Rectangle), params, patch: MaskPatch { shape: None, ..patch } })?.first();
            cx.finish("Add mask", d, json!({ "mask": id }))
        }
        "remove" => {
            d.run(Command::RemoveMask { id: cx.args.id("mask")? })?;
            cx.finish("Remove mask", d, json!({}))
        }
        _ => {
            let id = cx.args.id("mask")?;
            d.run(Command::UpdateMask { id, patch })?;
            let clip = d.project().sequences.iter().flat_map(|s| s.clips()).find(|(_, c)| c.masks.iter().any(|m| m.id == id)).map(|(_, c)| c.id).ok_or("That mask does not exist.")?;
            for (k, p) in params {
                set_param(&mut d, &Target::Clip { id: clip }, &format!("mask.{id}.{k}"), &p)?;
            }
            cx.finish("Change mask", d, json!({}))
        }
    }
}

fn transition_add(cx: &Cx) -> Out {
    let wanted = cx.args.need_text("kind")?;
    let mut params = cx.params("params")?;
    let mut kind = wanted.to_string();
    let mut preset_len = None;
    if wanted.contains('/') {
        let (k, base, len) = vv_library::transition(wanted).ok_or_else(|| missing_asset(wanted, AssetKind::Transition))?;
        for (key, v) in base {
            params.entry(key).or_insert(v);
        }
        kind = k;
        preset_len = Some(len);
    }
    known(&kind, &registry::TRANSITIONS, "transition")?;
    let mut d = cx.draft()?;
    let mut cuts: Vec<(Id, Option<Id>, Option<Id>)> = vec![];
    let edge = cx.args.text("edge").unwrap_or("cut");
    let p = d.project();
    let mut ids = cx.args.ids("left");
    if cx.args.is("every") {
        let t = match cx.args.maybe_id("track") {
            Some(id) => p.sequences.iter().find_map(|s| s.track(id)).ok_or("That track does not exist.")?,
            None => p.active().tracks_of(TrackKind::Video).next().ok_or("There is no video track.")?,
        };
        ids = t.clips.windows(2).filter(|w| w[0].end() == w[1].start).map(|w| w[0].id).collect();
    }
    if ids.is_empty() {
        return Err("Give 'left' with the clips before the cuts, or a track with every: true.".into());
    }
    for id in ids {
        let (_, t, c) = find_clip(p, id)?;
        match edge {
            "start" => cuts.push((t.id, None, Some(id))),
            "end" => cuts.push((t.id, Some(id), None)),
            _ => {
                let next = t.clips.iter().find(|x| x.start == c.end()).ok_or_else(|| format!("Nothing starts right after clip {id}. Use edge: end to fade it out."))?;
                cuts.push((t.id, Some(id), Some(next.id)));
            }
        }
    }
    let rate = p.active().settings.rate;
    let duration = cx.args.num("seconds").map(|s| rate.frames(s).max(1)).or(preset_len).unwrap_or_else(|| rate.frames(0.5)).max(1);
    let ease = ease(cx.args.get("ease"))?;
    let (mut made, mut skipped) = (vec![], vec![]);
    let many = cuts.len() > 1;
    for (track, left, right) in cuts {
        let r = d.run(Command::AddTransition { track, kind: kind.clone(), left, right, duration, align: align(cx).unwrap_or_default(), ease, params: params.clone() });
        match r {
            Ok(o) => made.push(o.first()),
            Err(Stop::Said(e)) if many => skipped.push(json!({ "left": left, "reason": e })),
            Err(e) => return Err(e),
        }
    }
    if made.is_empty() {
        return Err(format!("No transition fits. {}", skipped.first().and_then(|s| s["reason"].as_str()).unwrap_or("")).into());
    }
    cx.finish("Add transitions", d, json!({ "transitions": made, "skipped": skipped }))
}

fn clips_empty(v: &Value) -> bool {
    v["clips"].as_array().is_none_or(|c| c.is_empty())
}

fn title_add(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let mut d = cx.draft()?;
    let many = cx.args.list("titles");
    let one = [cx.args.0.clone()];
    let items = if many.is_empty() { &one[..] } else { many };
    let (mut clips, mut notes) = (vec![], vec![]);
    for (i, item) in items.iter().enumerate() {
        let (made, said) = one_title(cx, &mut d, &s, item).map_err(|e| match e {
            Stop::Said(text) if items.len() > 1 => Stop::Said(format!("Title {}: {text} Nothing was added.", i + 1)),
            e => e,
        })?;
        clips.extend(made.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)));
        notes.extend(said);
    }
    notes.dedup();
    let mut v = json!({ "clips": clips });
    if !notes.is_empty() {
        v["note"] = json!(notes.join(" "));
    }
    cx.finish(if items.len() > 1 { "Add titles" } else { "Add title" }, d, v)
}

/// Puts one title into a draft. The item has id, start, seconds and fields. The title remembers them.
pub fn one_title(cx: &Cx, d: &mut Draft, s: &vv_core::Sequence, item: &Value) -> Result<(Vec<Id>, Vec<String>), Stop> {
    let args = crate::args::Args(item);
    let id = args.need_text("id")?;
    let start = cx.clock(s).frames(args.get("start").ok_or("'start' is missing.")?)?;
    let len = cx.clock(s).lasting(args.get("start"), start, args.num("seconds").unwrap_or(4.0));
    let fields = args.fields("fields");
    let known: Vec<String> = vv_library::fields(id).into_iter().map(|f| f.0).collect();
    // A chart also remembers the table that it came from.
    if let Some((k, _)) = fields.iter().find(|(k, _)| !known.is_empty() && !known.contains(k) && k != "table") {
        return Err(format!("This title has no field '{k}'. It has: {}.", known.join(", ")).into());
    }
    let mut layers = vv_library::title(id, d.project(), s.id, len, &fields).ok_or_else(|| missing_asset(id, AssetKind::Title))?;
    let from = vv_library::made(id, d.project(), s.id, len, &fields).ok_or_else(|| missing_asset(id, AssetKind::Title))?;
    let one = layers.iter().all(|l| vv_core::edit::TitleLayer { track: l.track, clip: l.clip.clone() }.keeps_look());
    if !one {
        vv_library::remember(&mut layers, &from);
    }
    let layers: Vec<vv_core::edit::TitleLayer> = layers.into_iter().map(|l| vv_core::edit::TitleLayer { track: l.track, clip: l.clip }).collect();
    let mut notes = vec![];
    let made: Vec<Id> = if one {
        let track = title_track(d, s.id, start, start + len)?;
        let made: Vec<Id> = d.run(Command::AddTitle { track, start, name: String::new(), layers, placement: Default::default() })?.created.into_iter().take(1).collect();
        d.run(Command::UpdateClips { ids: made.clone(), patch: Box::new(ClipPatch { made: Some(Some(Arc::new(from))), ..Default::default() }) })?;
        made
    } else {
        // A layer that lights up the film below it, or moves with its sound, would look different inside one clip.
        notes.push("This title has a layer that works with the film below it, so its layers lie on tracks of their own, as a group.".to_string());
        let layers = layers.into_iter().map(|l| vv_library::Layer { track: l.track, clip: l.clip }).collect();
        let made = place_layers(d, s.id, layers, start, len)?;
        if made.len() > 1 {
            d.run(Command::Group { ids: made.clone() })?;
        }
        made
    };
    notes.extend(still_examples(id, &fields));
    Ok((made, notes))
}

fn title_redraw(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let fields = cx.args.fields("fields");
    let given = cx.args.ids("clips");
    let size: Option<Vec<f64>> = cx.args.read("size")?;
    let size = match size.as_deref() {
        None => None,
        Some([w, h]) => Some([*w as u32, *h as u32]),
        Some(_) => return Err("'size' needs two numbers, such as [1080, 1920].".into()),
    };
    if !fields.is_empty() && given.len() != 1 {
        return Err("Give 'clips' with one title when you change its fields.".into());
    }
    let ids = if given.is_empty() { s.clips().filter(|(_, c)| c.made.as_ref().is_some_and(|m| !vv_library::fields(&m.asset).is_empty())).map(|(_, c)| c.id).collect() } else { given.clone() };
    let mut d = cx.draft()?;
    let (mut drawn, mut kept, mut same) = (vec![], vec![], 0);
    let mut done = std::collections::BTreeSet::new();
    for id in ids {
        // A title of several clips, or one that was cut in two, is drawn once.
        if done.contains(&id) {
            continue;
        }
        let (q, _, c) = find_clip(d.project(), id)?;
        let to = size.unwrap_or([q.settings.width, q.settings.height]);
        if given.is_empty() && c.made.as_ref().is_some_and(|m| m.size == to) {
            same += 1;
            continue;
        }
        let mine: Vec<Id> = match &c.content {
            vv_core::Content::Sequence { sequence } => d.project().sequences.iter().flat_map(|s| s.clips()).filter(|(_, o)| o.content == (vv_core::Content::Sequence { sequence: *sequence })).map(|(_, o)| o.id).collect(),
            _ => q.clips().filter(|(_, o)| c.group.is_some() && o.group == c.group).map(|(_, o)| o.id).collect(),
        };
        done.extend(mine);
        match vv_library::redraw(d.project(), id, &fields, size) {
            Ok(r) => {
                for c in r.commands {
                    d.run(c)?;
                }
                done.extend(&r.clips);
                drawn.extend(r.clips);
            }
            Err(e) if given.len() == 1 => return Err(e.into()),
            Err(e) => kept.push(json!({ "clip": id, "reason": e })),
        }
    }
    let clips: Vec<Value> = drawn.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
    let mut v = json!({ "clips": clips, "kept": kept });
    if same > 0 {
        v["already_right"] = same.into();
    }
    if drawn.is_empty() && kept.is_empty() && same == 0 {
        v["note"] = "No title in this film remembers what it was made from.".into();
    }
    cx.finish("Draw titles again", d, v)
}

/// The track for a new title: a Titles track that is free there and lies above every clip of that time, or a new one on top.
pub fn title_track(d: &mut Draft, sequence: Id, from: i64, to: i64) -> Result<Id, Stop> {
    let s = d.project().sequence(sequence).ok_or("That sequence does not exist.")?;
    let video: Vec<_> = s.tracks_of(TrackKind::Video).collect();
    let floor = video.iter().enumerate().filter(|(_, t)| !t.is_free(from, to, &[])).map(|(i, _)| i + 1).max().unwrap_or(0);
    if let Some(t) = video.iter().skip(floor).find(|t| !t.locked && !t.hidden && t.group() == vv_core::TrackRole::Title) {
        return Ok(t.id);
    }
    let name = (1..).map(|n| if n == 1 { "Titles".to_string() } else { format!("Titles {n}") }).find(|n| !s.tracks.iter().any(|t| t.name == *n)).unwrap_or_default();
    Ok(d.run(Command::AddTrack { sequence, kind: TrackKind::Video, name: Some(name), index: None, role: Some(vv_core::TrackRole::Title) })?.first())
}

/// An agent that leaves out a text gets the example of the design. It must know, or an invented name ends up in the film.
pub fn still_examples(id: &str, given: &[(String, String)]) -> Option<String> {
    let left: Vec<String> = vv_library::fields(id).into_iter().filter(|(k, _, d)| !d.starts_with('#') && !given.iter().any(|g| g.0 == *k)).map(|(k, _, d)| format!("{k}: '{d}'")).collect();
    (!left.is_empty()).then(|| format!("These texts are still the examples of the design: {}. Set your own, or empty ones.", left.join(", ")))
}

/// Puts layers on free tracks above everything in their range, in order.
pub fn place_layers(d: &mut Draft, sequence: Id, layers: Vec<vv_library::Layer>, start: i64, len: i64) -> Result<Vec<Id>, Stop> {
    let floor = d.project().sequence(sequence).map_or(0, |s| s.tracks_of(TrackKind::Video).enumerate().filter(|(_, t)| t.locked || !t.is_free(start, start + len, &[])).map(|(i, _)| i + 1).max().unwrap_or(0).max(1));
    let top = layers.iter().map(|l| l.track).max().unwrap_or(0);
    let mut tracks = vec![];
    for i in 0..=top {
        let have = d.project().sequence(sequence).and_then(|s| s.tracks_of(TrackKind::Video).nth(floor + i).map(|t| t.id));
        tracks.push(match have {
            Some(t) => t,
            None => free_track(d, sequence, TrackKind::Video, start, start + len, usize::MAX)?,
        });
    }
    let mut made = vec![];
    for l in layers {
        let mut clip = l.clip;
        clip.start += start;
        made.extend(d.run(Command::AddClip { track: tracks[l.track], clip: Box::new(clip), placement: Default::default() })?.created);
    }
    Ok(made)
}

fn look_apply(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?.clone();
    let mut effects = match (cx.args.text("id"), cx.args.text("file")) {
        (_, Some(f)) => vec![("lut".to_string(), [("file".to_string(), vv_core::Param::from(cx.read_path(f)?.to_string_lossy().as_ref()))].into_iter().collect())],
        (Some(id), _) if id.starts_with("lut/") => {
            let file = vv_library::write(id, &cx.session().folders().library()).map_err(|_| missing_asset(id, AssetKind::Lut))?;
            vec![("lut".to_string(), [("file".to_string(), vv_core::Param::from(file.to_string_lossy().as_ref()))].into_iter().collect())]
        }
        (Some(id), _) => vv_library::look(id).ok_or_else(|| missing_asset(id, AssetKind::Look))?,
        _ => return Err("Give a library id or a .cube file.".into()),
    };
    if let (Some(n), Some(def)) = (cx.args.num("strength"), registry::effect("lut"))
        && let Some(key) = ["amount", "mix", "strength", "opacity"].into_iter().find(|k| def.param(k).is_some())
    {
        effects.iter_mut().filter(|e| e.0 == "lut").for_each(|e| {
            e.1.insert(key.into(), vv_core::Param::from(n));
        });
    }
    let mut d = cx.draft()?;
    let mut ids = cx.args.ids("clips");
    if ids.is_empty() {
        let end = s.duration();
        if end == 0 {
            return Err("The sequence is empty.".into());
        }
        let layer = vv_library::Layer { track: 0, clip: vv_core::edit::NewClip { name: "Look".into(), duration: Some(end), ..vv_core::edit::NewClip::new(vv_core::Content::Adjustment, 0) } };
        ids = place_layers(&mut d, s.id, vec![layer], 0, end)?;
    }
    for id in &ids {
        for (kind, params) in &effects {
            d.run(Command::AddEffect { target: Target::Clip { id: *id }, kind: kind.clone(), params: params.clone(), index: None })?;
        }
    }
    show(cx, "Apply look", d, &ids)
}

fn view_frame(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let end = (s.duration() - 1).max(0);
    let frame = cx.time(s, "time")?.unwrap_or_else(|| cx.session().player().state().frame).clamp(0, end);
    let size = cx.args.int("size").unwrap_or(960).clamp(64, 1920) as f32;
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let area = super::media::area(cx)?;
    let whole = area.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (part_w, part_h) = (w * (whole[2] - whole[0]), h * (whole[3] - whole[1]));
    let options = |longest: f64| vv_render::Options { scale: (size as f64 / longest).min(1.0) as f32, sdr_preview: true, ..Default::default() };
    let f = cx.session().render_frame(s.id, frame, options(w.max(h)));
    let at = Clock { rate: s.settings.rate, end, playhead: 0 };
    let shown: Vec<Value> = s.visible_tracks().filter_map(|t| t.clip_at(frame)).map(|c| json!({ "clip": c.id, "name": c.name })).collect();
    let mut info = json!({ "time": at.seconds(frame), "frame": frame, "timecode": s.settings.rate.timecode(frame), "clips": shown, "light": vv_render::scopes::read(&f) });
    let mut picture = area.map(|a| {
        let f = pictures::part(&cx.session().render_frame(s.id, frame, options(part_w.max(part_h))), a);
        let k = (size as f64 / f.width().max(f.height()) as f64).min(4.0);
        f.resized((f.width() as f64 * k).round() as usize, (f.height() as f64 * k).round() as usize)
    });
    let grid = pictures::Grid::of(part_w, part_h);
    if cx.args.is("grid") {
        grid.draw(picture.get_or_insert_with(|| f.clone()));
        info["grid"] = super::media::about_grid(grid);
    }
    if let Some((here, on_film)) = super::media::pointed(cx, grid, whole)? {
        pictures::outline(picture.get_or_insert_with(|| f.clone()), here);
        info["place"] = place(cx, &p, s, frame, on_film)?;
    }
    let mut content = vec![pictures::jpeg(picture.as_ref().unwrap_or(&f))?];
    if let Some(k) = cx.args.text("scope") {
        let k = match k {
            "waveform" => vv_render::scopes::Scope::Waveform,
            "parade" => vv_render::scopes::Scope::Parade,
            "vectorscope" => vv_render::scopes::Scope::Vectorscope,
            _ => vv_render::scopes::Scope::Histogram,
        };
        let side = (size as usize).min(512);
        let mut plate = vv_frame::Frame::filled(side, side, [0.05, 0.05, 0.05, 1.0]);
        plate.over(&vv_render::scopes::draw(k, &f, side, side));
        content.push(pictures::jpeg(&plate)?);
    }
    content.push(Content::Text(info.to_string()));
    Ok(ToolResult { content, structured: Some(info), is_error: false, ..Default::default() })
}

fn layout_apply(cx: &Cx) -> Out {
    use vv_library::arrange;
    let p = cx.project();
    let name = cx.args.need_text("layout")?;
    let ids = cx.args.need_ids("clips")?;
    let ask = arrange::Ask {
        arrangement: name.into(),
        clips: ids.clone(),
        gap: cx.args.num("gap").unwrap_or(0.0),
        corner: cx.args.read("corner")?.unwrap_or_default(),
        size: cx.args.num("size").map(|v| v / 100.0),
        all_sound: cx.args.text("sound") == Some("all"),
    };
    let plan = arrange::apply(&p, &ask).map_err(|e| if e.starts_with("There is no clip") { format!("{e} Use timeline_get to see the clips and their ids.") } else { e })?;
    let mut d = cx.draft()?;
    for c in plan.commands {
        d.run(c)?;
    }
    for n in plan.notes {
        if !d.notes.contains(&n) {
            d.notes.push(n);
        }
    }
    let clips: Vec<Value> = ids.iter().filter_map(|id| d.project().find_clip(*id)).map(|(s, t, c)| describe::clip(d.project(), s, t, c, false)).collect();
    let places: Vec<Value> = ids.iter().zip(&plan.places).map(|(id, a)| json!({ "clip": id, "left": round(a[0]), "top": round(a[1]), "right": round(a[2]), "bottom": round(a[3]) })).collect();
    let label = arrange::get(name).map_or("Arrange pictures", |a| a.name);
    cx.finish(&format!("Arrange: {}", label.to_lowercase()), d, json!({ "places_in_pixels": places, "clips": clips }))
}

/// A part of the film picture on the clip that is seen there, in the numbers that masks, tracking, crops and positions take.
fn place(cx: &Cx, p: &vv_core::Project, s: &vv_core::Sequence, frame: i64, a: [f64; 4]) -> Result<Value, Stop> {
    let session = cx.session();
    let point = |x: f64, y: f64| [(x - 0.5) * s.settings.width as f64, (y - 0.5) * s.settings.height as f64];
    let middle = point((a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0);
    let part = |v: f64| (v * 1e4).round() / 1e4;
    let mut v = json!({ "area": a.map(part), "position": middle.map(round) });
    let clip = match cx.args.maybe_id("clip") {
        Some(id) => Some(find_clip(p, id)?.2.id),
        None => session.clip_under(s.id, frame, middle),
    };
    let Some(c) = clip.and_then(|id| Some(p.find_clip(id)?.2)) else {
        v["note"] = "No clip is seen there, so there is only the place in the film.".into();
        return Ok(v);
    };
    let corners: Option<Vec<[f64; 2]>> = [[a[0], a[1]], [a[2], a[1]], [a[2], a[3]], [a[0], a[3]]].iter().map(|q| session.point_on_clip(c.id, frame, point(q[0], q[1]))).collect();
    let on = corners.map(|q| {
        let edge = |i: usize, f: fn(f64, f64) -> f64, from: f64| q.iter().map(|q| q[i]).fold(from, f).clamp(0.0, 1.0);
        [edge(0, f64::min, 1.0), edge(1, f64::min, 1.0), edge(0, f64::max, 0.0), edge(1, f64::max, 0.0)]
    });
    let Some(on) = on.filter(|o| o[2] - o[0] > 1e-4 && o[3] - o[1] > 1e-4) else {
        return Err(format!("Clip {} is not seen at that place at this time.", c.id).into());
    };
    v["clip"] = c.id.into();
    v["name"] = c.name.clone().into();
    if let Value::Object(m) = super::media::fractions(on) {
        v.as_object_mut().expect("an object").extend(m);
    }
    // Tracking looks at the file, which a mirrored clip shows the other way round.
    let mirrored = |k: &str| c.transform.get(k).is_some_and(|p| p.at((frame - c.start) as f64, s.settings.rate.fps()).bool());
    let flips = [mirrored("flip_x"), mirrored("flip_y")];
    if flips != [false; 2] {
        let mid = [(on[0] + on[2]) / 2.0, (on[1] + on[3]) / 2.0];
        let mid: Vec<f64> = mid.iter().zip(flips).map(|(m, f)| part(if f { 1.0 - m } else { *m })).collect();
        v["center_for_track_motion"] = json!(mid);
    }
    Ok(v)
}

/// The clip that fills most of the picture, which says best what is seen.
fn main_clip<'p>(cx: &Cx, s: &'p vv_core::Sequence, frame: i64) -> Option<&'p vv_core::Clip> {
    use vv_core::Content as C;
    let (w, h) = (s.settings.width as f64 / 2.0, s.settings.height as f64 / 2.0);
    let clips = s.visible_tracks().filter(|t| t.kind == TrackKind::Video).filter_map(|t| t.clip_at(frame)).filter(|c| c.enabled && !matches!(c.content, C::Camera | C::Null | C::Adjustment));
    let sized = clips.map(|c| {
        let q = cx.session().clip_box(c.id, frame).map(|b| b.corners);
        let shown = q.map_or(0.0, |q| {
            let span = |i: usize, most: f64| {
                let (lo, hi) = q.iter().fold((most, -most), |(lo, hi), p| (lo.min(p[i].max(-most)), hi.max(p[i].min(most))));
                (hi - lo).max(0.0)
            };
            span(0, w) * span(1, h)
        });
        // Words and shapes are told only when there is nothing behind them.
        (if matches!(c.content, C::Generator { .. }) { shown * 0.01 } else { shown }, c)
    });
    sized.fold(None, |best: Option<(f64, &Arc<vv_core::Clip>)>, (a, c)| if best.is_none_or(|b| a >= b.0) { Some((a, c)) } else { best }).map(|b| &**b.1)
}

fn view_strip(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let end = s.duration();
    if end == 0 {
        return Err("The sequence is empty.".into());
    }
    let clock = cx.clock(s);
    let frames: Vec<i64> = match cx.args.get("times") {
        Some(Value::Array(a)) => a.iter().take(48).map(|v| clock.frames(v)).collect::<Result<_, _>>()?,
        _ => {
            let (a, b) = (cx.time(s, "from")?.unwrap_or(0).clamp(0, end - 1), cx.time(s, "to")?.unwrap_or(end).clamp(1, end));
            let n = cx.args.int("count").unwrap_or(12).clamp(1, 48).min((b - a).max(1));
            (0..n).map(|i| a + ((b - a) as f64 * (i as f64 + 0.5) / n as f64) as i64).collect()
        }
    };
    if frames.is_empty() {
        return Err("'times' is empty.".into());
    }
    let plan = pictures::plan(frames.len(), s.settings.width as usize, s.settings.height as usize, pictures::longest(cx.args.int("size")));
    let scale = (plan.cell.0 as f32 / s.settings.width as f32).min(1.0);
    let grid = pictures::Grid::of(s.settings.width as f64, s.settings.height as f64);
    let (mut out, mut told) = (vec![], vec![]);
    let mut drawn = vec![];
    for some in frames.chunks(12) {
        if !cx.progress(drawn.len() as f64 / frames.len() as f64, "Rendering frames") {
            return Err("Cancelled.".into());
        }
        let options = vv_render::Options { scale, draft: false, sdr_preview: true, ..Default::default() };
        let session = cx.session();
        drawn.extend(session.spread(some.len(), &|i| Some(session.render_frame(s.id, some[i].clamp(0, end - 1), options))));
    }
    for (i, (f, mut frame)) in frames.iter().zip(drawn).enumerate() {
        let f = (*f).clamp(0, end - 1);
        if cx.args.is("grid") {
            grid.draw(&mut frame);
        }
        let seconds = s.settings.rate.seconds(f);
        let clip = main_clip(cx, s, f);
        told.push(json!({ "picture": i + 1, "seconds": round(seconds), "clip": clip.map(|c| c.id), "name": clip.map(|c| c.name.clone()) }));
        let name = clip.map_or("no clip".into(), |c| format!("clip {}  {}", c.id, c.name));
        out.push(pictures::Tile { frame, head: format!("{}   {}", i + 1, super::media::clock(seconds)), name });
    }
    let sheet = pictures::tiles(&out, &plan);
    let list: Vec<f64> = frames.iter().map(|f| clock.seconds((*f).clamp(0, end - 1))).collect();
    let mut info = json!({ "pictures": told });
    if cx.args.is("grid") {
        info["grid"] = super::media::about_grid(grid);
    }
    Ok(ToolResult { content: vec![pictures::jpeg(&sheet)?, Content::Text(format!("Times in seconds, in rows from left to right: {list:?}"))], structured: Some(info), is_error: false, ..Default::default() })
}
