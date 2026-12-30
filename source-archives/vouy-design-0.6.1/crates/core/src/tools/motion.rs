//! `design_motion`: presets, keyframes and the timeline, and pictures of an animation.

use serde_json::{Map, Value, json};
use vds_doc::motion::{AnimProperty as P, AnimValue, ClipRepeat, Ease, PRESETS, PresetGroup, ValueKind};
use vds_doc::{Document, NodeId, Vec2};

use super::extra::{color, shown_page, text};
use super::look::{self, number};
use super::operation::{Actions, Applied, Finder, ids_schema, one_of, page_only, range, target_schema};
use super::scope::make_folder;
use super::{ToolError, Workspace, below, page, plain};
use crate::editor::{EditError, EditResult, Editor};
use crate::file::FileError;
use crate::ops::motion::Beat;
use crate::ops::{Film, motion_css};
use crate::video::{Kind, Options, VideoError, find_ffmpeg};

pub const ACTIONS: &Actions = &[
    ("preset", &["ids", "preset"], &["at", "duration", "stagger"]),
    ("keyframes", &["ids", "property", "keys"], &["replace"]),
    ("stagger", &["ids", "step"], &[]),
    ("timeline", &[], &["page", "length", "fps", "loop"]),
    ("clear", &["ids"], &["property"]),
];
pub const READS: &Actions = &[
    ("list", &[], &["page"]),
    ("css", &["id"], &["class"]),
    ("preview", &[], &["id", "page", "count"]),
    ("export", &["id", "to"], &["fps", "scale", "transparent", "overwrite"]),
];
const MAX_TIME: f64 = 600_000.;
const PROPERTIES: [(&str, P); 15] = [
    ("position", P::Position),
    ("scale", P::Scale),
    ("rotation", P::Rotation),
    ("w", P::Width),
    ("h", P::Height),
    ("opacity", P::Opacity),
    ("corner_radius", P::CornerRadius),
    ("fill", P::FillColor),
    ("stroke", P::StrokeColor),
    ("stroke_width", P::StrokeWeight),
    ("shadow_x", P::ShadowX),
    ("shadow_y", P::ShadowY),
    ("shadow_blur", P::ShadowBlur),
    ("shadow_color", P::ShadowColor),
    ("blur", P::BlurRadius),
];
const PREVIEW_SIDE: f32 = 1600.;

fn time(what: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "maximum": MAX_TIME as u64, "description": what})
}

fn easing_name(name: &str) -> String {
    name.to_lowercase().replace(' ', "_")
}

fn easing_schema() -> Value {
    let names: Vec<String> = Ease::PRESETS.iter().map(|e| easing_name(e.0)).collect();
    json!({"description": "How the change to the next key goes: a name, four numbers like CSS cubic-bezier, or the bounce of a spring. gentle, quick, bouncy and slow are springs", "anyOf": [
        {"type": "string", "enum": names},
        {"type": "array", "minItems": 4, "maxItems": 4, "items": range(-10., 10., "Number")},
        range(-0.8, 0.9, "Bounce of a spring")
    ]})
}

pub fn fields() -> Value {
    let groups = PresetGroup::ALL.map(|g| format!("{}: {}", g.name(), PRESETS.iter().filter(|p| p.group == g).map(|p| p.name).collect::<Vec<_>>().join(", ")));
    let presets: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
    json!({
        "action": "preset adds a ready animation, keyframes sets values at moments, stagger lets layers start one after the other, timeline sets length, speed and loop. \
                   preview returns one picture with several moments, export writes a .gif, .mp4, .webm or an .svg that moves, css gives keyframes for a web page",
        "ids": ids_schema(),
        "id": target_schema("The frame or layer to show"),
        "page": target_schema("Id or name of the page. The first page if left out"),
        "preset": one_of(&presets, &groups.join(". ")),
        "at": time("When it starts, in milliseconds, 0 if left out"),
        "duration": {"type": "integer", "minimum": 1, "maximum": MAX_TIME as u64, "description": "How long one round takes, in milliseconds. That of the preset if left out"},
        "stagger": time("Milliseconds between the layers in ids"),
        "step": time("Milliseconds between the layers in ids"),
        "property": one_of(&PROPERTIES.map(|p| p.0), "What changes. position, w and h are in page units, position is relative to the parent"),
        "keys": {"type": "array", "minItems": 1, "maxItems": 500, "items": {
            "type": "object", "additionalProperties": false, "required": ["at"],
            "properties": {
                "at": time("The moment in milliseconds"),
                "value": {"description": "[x, y] for position and scale, a color like \"#1E90FF\" for colors, a number for the others: opacity from 0 to 1, degrees clockwise. What is shown at that moment if left out",
                    "anyOf": [range(-1e6, 1e6, "Number"), {"type": "array", "minItems": 2, "maxItems": 2, "items": range(-1e6, 1e6, "Number")}, {"type": "string", "maxLength": 40}]},
                "easing": easing_schema()
            }
        }},
        "replace": {"type": "boolean", "description": "Remove the keyframes that the property has first"},
        "length": {"type": "integer", "minimum": 10, "maximum": MAX_TIME as u64, "description": "Length of the timeline in milliseconds, 2000 in a new file"},
        "fps": {"type": "integer", "minimum": 1, "maximum": 240, "description": "Pictures a second. For export from 1 to 60, 25 if left out"},
        "loop": {"type": "boolean", "description": "Whether the timeline plays over and over"},
        "class": {"type": "string", "minLength": 1, "maxLength": 100, "description": "Name of the class in the CSS"},
        "count": {"type": "integer", "minimum": 2, "maximum": 24, "description": "Moments in the preview, 8 if left out"},
        "to": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path to write, ending in .gif, .svg, .mp4 or .webm. The last two need ffmpeg on this computer"},
        "scale": range(0.05, 8., "Pixels per page unit of a GIF or a video, 1 if left out"),
        "transparent": {"type": "boolean", "description": "No background, only for .webm"},
        "overwrite": {"type": "boolean", "description": "Replace a file that exists"}
    })
}

fn property(args: &Value) -> P {
    PROPERTIES.iter().find(|p| args["property"] == p.0).map_or(P::Opacity, |p| p.1)
}

fn easing(v: &Value) -> Option<Ease> {
    if let Some(all) = v.as_array() {
        let n = |i: usize| all.get(i).and_then(Value::as_f64).unwrap_or_default() as f32;
        return Some(Ease::bezier(n(0), n(1), n(2), n(3)));
    }
    if let Some(bounce) = v.as_f64() {
        return Some(Ease::spring(bounce as f32));
    }
    let name = v.as_str()?;
    Ease::PRESETS.iter().find(|e| easing_name(e.0) == name).map(|e| e.1)
}

fn show_easing(e: Ease) -> Value {
    match e {
        Ease::CustomBezier(c) => json!(c.map(number)),
        Ease::CustomSpring { bounce } => number(bounce),
        e => json!(easing_name(e.name())),
    }
}

fn value(p: P, key: &Value) -> EditResult<Option<AnimValue>> {
    let v = &key["value"];
    let wrong =
        |what: &str| EditError::invalid(format!("The value of a key for \"{}\" must be {what}.", PROPERTIES.iter().find(|x| x.1 == p).map_or("", |x| x.0)));
    Ok(Some(match (p.kind(), v) {
        (_, Value::Null) => return Ok(None),
        (ValueKind::Vec2, Value::Array(a)) => {
            let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or_default() as f32;
            AnimValue::Vec2(Vec2::new(n(0), n(1)))
        }
        (ValueKind::Vec2, Value::Number(n)) if p == P::Scale => {
            let n = n.as_f64().unwrap_or(1.) as f32;
            AnimValue::Vec2(Vec2::new(n, n))
        }
        (ValueKind::Vec2, _) => return Err(wrong("two numbers")),
        (ValueKind::Color, Value::String(_)) => AnimValue::Color(color(key, "value")?),
        (ValueKind::Color, _) => return Err(wrong("a color like \"#1E90FF\"")),
        (ValueKind::Scalar, Value::Number(n)) => {
            let n = n.as_f64().unwrap_or_default() as f32;
            if p == P::Opacity && !(0. ..=1.).contains(&n) {
                return Err(wrong("from 0 to 1"));
            }
            // The document counts degrees the other way around.
            AnimValue::Scalar(if p == P::Rotation { -n } else { n })
        }
        (ValueKind::Scalar, _) => return Err(wrong("a number")),
    }))
}

fn show_value(p: P, v: &AnimValue) -> Value {
    match v {
        AnimValue::Scalar(v) => number(if p == P::Rotation { -v } else { *v }),
        AnimValue::Vec2(v) => json!([number(v.x), number(v.y)]),
        AnimValue::Color(c) => json!(look::hex(c, 1.)),
    }
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let ms = |key: &str| args[key].as_u64().map(|v| v as u32);
    if text(args, "action") == "timeline" {
        let page = find.page_in(e, args, "page")?;
        page_only(e, page)?;
        let shown = e.page();
        e.set_page(page)?;
        let t = e.timeline();
        e.set_timeline(ms("length").unwrap_or(t.duration_ms), ms("fps").unwrap_or(t.fps), args["loop"].as_bool().unwrap_or(t.looping))?;
        e.set_page(shown)?;
        return Ok(Applied::default());
    }
    let ids = find.layers(e, args)?;
    // The timeline of the page that the layers are on may grow.
    let Some(page) = ids.first().and_then(|id| e.doc.page_of(*id)) else { return Err(EditError::invalid("These layers are not on a page.")) };
    if ids.iter().any(|id| e.doc.page_of(*id) != Some(page)) {
        return Err(EditError::invalid("The layers must be on the same page."));
    }
    let shown = e.page();
    e.set_page(page)?;
    match text(args, "action") {
        "preset" => {
            let at = ms("at").unwrap_or(0);
            let made = e.add_preset(&ids, text(args, "preset"), at)?;
            if let Some(wanted) = ms("duration") {
                let longest = |e: &Editor, id: NodeId| {
                    let new = |c: u32| made.contains(&Beat::Clip(id, c));
                    e.doc.get(id).map_or(1, |n| n.motion.clips.iter().filter(|c| new(c.id)).map(|c| c.duration_ms).max().unwrap_or(1))
                };
                let factor = wanted as f32 / longest(e, ids[0]).max(1) as f32;
                e.stretch_beats(&made, at, factor.clamp(0.01, 100.), false)?;
            }
            if let Some(step) = ms("stagger").filter(|_| ids.len() > 1) {
                for (i, id) in ids.iter().enumerate().skip(1) {
                    let own: Vec<Beat> = made.iter().filter(|b| b.node() == *id).copied().collect();
                    e.move_beats(&own, i as i64 * i64::from(step), false)?;
                }
            }
            e.fit_timeline_to(&ids)?;
        }
        "keyframes" => {
            let p = property(args);
            for id in &ids {
                if args["replace"] == true && e.node(*id)?.motion.track(p).is_some() {
                    e.remove_track(*id, p)?;
                }
                for key in args["keys"].as_array().into_iter().flatten() {
                    e.set_key(*id, p, key["at"].as_u64().unwrap_or_default() as u32, value(p, key)?, easing(&key["easing"]))?;
                }
            }
        }
        "stagger" => e.stagger(&ids, ms("step").unwrap_or_default())?,
        _ if args.get("property").is_some() => {
            let p = property(args);
            for id in &ids {
                if e.node(*id)?.motion.track(p).is_some() {
                    e.remove_track(*id, p)?;
                }
            }
        }
        _ => e.clear_motion(&ids)?,
    }
    e.set_page(shown)?;
    Ok(Applied::of(ids))
}

pub fn list(e: &Editor, args: &Value) -> EditResult<Value> {
    if text(args, "action") == "css" {
        let id = NodeId(args["id"].as_u64().ok_or_else(|| EditError::invalid("\"id\" must be the number of a layer."))?);
        e.node(id)?;
        let mut parts = Vec::new();
        let mut names = Map::new();
        for n in below(&e.doc, vec![id]) {
            let class = if n == id { args["class"].as_str().map_or(format!("layer-{}", n.0), String::from) } else { format!("layer-{}", n.0) };
            if let Some(css) = motion_css(&e.doc, n, &class) {
                parts.push(css);
                names.insert(class, json!(n.0));
            }
        }
        if parts.is_empty() {
            return Err(EditError::invalid("Nothing here is animated yet."));
        }
        return Ok(json!({"css": parts.join("\n"), "classes": names}));
    }
    let page = shown_page(e, args)?;
    let t = e.doc.timeline(page);
    let layers: Vec<Value> = vds_doc::motion::animated_nodes(&e.doc, page).into_iter().filter_map(|id| Some(row(e, id, e.doc.get(id)?))).collect();
    Ok(json!({"timeline": {"length": t.duration_ms, "fps": t.fps, "loop": t.looping}, "layers": layers}))
}

fn row(_: &Editor, id: NodeId, n: &vds_doc::Node) -> Value {
    let mut keys = Map::new();
    for t in &n.motion.tracks {
        let name = PROPERTIES.iter().find(|p| p.1 == t.property).map_or("", |p| p.0);
        let all: Vec<Value> =
            t.keys.iter().map(|k| json!({"at": k.time_ms, "value": show_value(t.property, &k.value), "easing": show_easing(k.easing)})).collect();
        keys.insert(name.into(), if t.visible { json!(all) } else { json!({"hidden": true, "keys": all}) });
    }
    let clips: Vec<Value> = n
        .motion
        .clips
        .iter()
        .map(|c| {
            let mut out = json!({"changes": c.kind.name().to_lowercase(), "way": c.mode.label(c.kind), "at": c.delay_ms, "duration": c.duration_ms, "easing": show_easing(c.easing)});
            match c.repeat {
                ClipRepeat::Once => {}
                ClipRepeat::Times(n) => out["times"] = json!(n),
                ClipRepeat::Infinite => out["repeats"] = json!(true),
            }
            if !c.visible {
                out["hidden"] = json!(true);
            }
            out
        })
        .collect();
    json!({"id": id.0, "name": n.name, "keyframes": keys, "clips": clips})
}

/// What `preview` and `export` draw: a layer, or the first frame of a page with an animation in it.
fn subject(doc: &Document, args: &Value) -> Result<NodeId, ToolError> {
    if let Some(id) = args["id"].as_u64() {
        return if doc.get(NodeId(id)).is_some() { Ok(NodeId(id)) } else { Err(ToolError(format!("There is no layer {id}."))) };
    }
    let page = page(doc, &args["page"])?;
    let first = vds_doc::motion::animated_nodes(doc, page).into_iter().next().ok_or_else(|| ToolError("Nothing on this page is animated yet.".into()))?;
    let mut at = first;
    while let Some(up) = doc.get(at).and_then(|n| n.parent).filter(|p| *p != page) {
        at = up;
    }
    Ok(at)
}

/// Several moments in one PNG, and what it shows.
pub fn preview(doc: &Document, args: &Value) -> Result<(Value, Vec<u8>), ToolError> {
    let id = subject(doc, args)?;
    let mut film = Film::new(doc, id)?;
    let (strip, times) = film.strip(args["count"].as_u64().unwrap_or(8) as usize, PREVIEW_SIDE)?;
    let png = strip.encode_png().map_err(|_| ToolError("The picture could not be drawn.".into()))?;
    Ok((json!({"id": id.0, "moments": times, "order": "from left to right, then down"}), png))
}

/// The file content, and what it leaves out.
pub fn export(doc: &Document, args: &Value, svg: bool) -> Result<(Vec<u8>, Value), ToolError> {
    let mut film = Film::new(doc, subject(doc, args)?)?;
    if svg {
        let (svg, lost) = film.svg();
        let mut out = json!({});
        if !lost.is_empty() {
            out["notes"] = json!([format!("An SVG file can not animate these, so they stand still: {}.", lost.join(", "))]);
        }
        return Ok((svg.into_bytes(), out));
    }
    let fps = args["fps"].as_u64().unwrap_or(25) as u32;
    film.on(page_color(doc, subject(doc, args)?));
    let (bytes, count) = film.gif(fps, args["scale"].as_f64().unwrap_or(1.) as f32)?;
    Ok((bytes, json!({"pictures": count})))
}

/// Writes an MP4 or WebM file, picture by picture.
pub fn video(doc: &Document, args: &Value, kind: Kind, space: &Workspace) -> Result<Value, ToolError> {
    let to = args["to"].as_str().unwrap_or_default();
    let place = space.place(to, &[kind.ending()])?;
    let id = subject(doc, args)?;
    let paper = (args["transparent"] != true).then(|| page_color(doc, id));
    let options = Options { kind, fps: args["fps"].as_u64().unwrap_or(25) as u32, scale: args["scale"].as_f64().unwrap_or(1.) as f32, paper };
    let mut film = Film::new(doc, id)?;
    if find_ffmpeg().is_none() {
        return Err(ToolError(VideoError::NoFfmpeg.to_string()));
    }
    make_folder(&place)?;
    let made = crate::video::write(&mut film, &options, &place, args["overwrite"] == true, &Default::default()).map_err(|e| match e {
        VideoError::File(FileError::Exists) => ToolError(format!("{to} already exists. Set overwrite to true to replace it.")),
        e => ToolError(e.to_string()),
    })?;
    Ok(json!({"path": plain(&place), "pictures": made.frames, "w": made.width, "h": made.height, "bytes": made.bytes}))
}

pub(crate) fn page_color(doc: &Document, id: NodeId) -> vds_doc::Color {
    match doc.page_of(id).and_then(|p| doc.get(p)).map(|n| &n.kind) {
        Some(vds_doc::NodeKind::Page { background }) => *background,
        _ => vds_doc::Color::WHITE,
    }
}
