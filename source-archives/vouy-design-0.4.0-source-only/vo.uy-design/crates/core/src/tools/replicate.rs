//! `design_replicate`: measures a picture of a design and makes layers from it.

use serde_json::{Value, json};
use vds_doc::{NodeId, Vec2};

use super::export::{self, What};
use super::{MAX_PREVIEW, Reply, Tool, ToolError, Tools, add_notes, below, look, missing_fonts, page, page_field, revision, with_revision};
use crate::editor::Editor;
use crate::file;
use crate::replicate::draft::{Options, Words, add_crop, draft};
use crate::replicate::source::{MAX_DATA, Picture};
use crate::replicate::{Align, Bounds, Fill, Measured, RegionKind, hex, load, measure};

const MAX_WORDS: usize = 500;
/// Rows of each kind in one answer.
const MAX_LISTED: usize = 300;

pub fn tool() -> Tool {
    let numbers = |least: u32, what: &str| json!({"type": "array", "minItems": least, "maxItems": 4, "items": {"type": "number", "minimum": 0, "maximum": 16384}, "description": what});
    let place = json!({"type": "number", "minimum": -1_000_000, "maximum": 1_000_000});
    let mut schema = with_revision(
        json!({
            "action": {"type": "string", "enum": ["measure", "draft", "crop"], "description": "measure needs no file and changes nothing. \
                It lists areas, texts, icons and photos with at as [x, y, width, height] in pixels of the picture. draft makes a frame with these layers. \
                crop adds the part at of the picture as a layer"},
            "source": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path of a .png, .jpg or .webp picture"},
            "data": {"type": "string", "minLength": 1, "maxLength": MAX_DATA, "description": "The picture as base64, in place of source"},
            "texts": {"type": "array", "maxItems": MAX_WORDS, "description": "For draft: the words you read in the picture, one entry for each line or paragraph. \
                Size, place, weight and color come from the picture when left out", "items": {
                "type": "object", "additionalProperties": false, "required": ["at", "text"],
                "properties": {
                    "at": numbers(2, "at of the text from measure, or a point in it"),
                    "text": {"type": "string", "minLength": 1, "maxLength": 10_000},
                    "font_family": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Inter if left out"},
                    "font_size": {"type": "number", "minimum": 1, "maximum": 1000},
                    "font_weight": {"type": "integer", "minimum": 1, "maximum": 1000},
                    "italic": {"type": "boolean"},
                    "color": look::color_schema(),
                    "align": {"type": "string", "enum": ["left", "center", "right"]}
                }
            }},
            "original": {"type": "boolean", "description": "For draft: adds the picture as a hidden, locked layer named Original, to compare"},
            "at": numbers(4, "For crop: the part of the picture as [x, y, width, height]"),
            "name": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Name of the new layer"},
            "page": page_field(),
            "parent": {"type": "integer", "minimum": 1, "description": "For crop: the frame to put the layer in. It sits at the same place as in the picture"},
            "x": place, "y": place,
            "preview": {"type": "boolean", "description": "Also return a PNG picture of the result"}
        }),
        &["action"],
    );
    if let Some(list) = schema["required"].as_array_mut() {
        list.retain(|f| f != "file");
    }
    Tool {
        name: "design_replicate",
        description: "Rebuilds a screenshot or design picture as layers. measure gives exact boxes, colors, gradients, corners, borders, shadows and text sizes. \
                      It does not read words: read them yourself and pass them to draft as texts.",
        schema,
        read_only: false,
    }
}

pub fn run(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let action = args["action"].as_str().unwrap_or_default();
    let unused: &[&str] = match action {
        "measure" => &["file", "expect_revision", "texts", "original", "at", "name", "page", "parent", "x", "y", "preview"],
        "draft" => &["at", "parent"],
        _ => &["texts", "original"],
    };
    if let Some(field) = unused.iter().find(|f| !args[**f].is_null() && !(action == "measure" && **f == "file")) {
        return Err(ToolError(format!("\"{field}\" has no meaning for {action}.")));
    }
    if action != "measure" && args["file"].is_null() {
        return Err(ToolError("\"file\" is missing.".into()));
    }
    let picture = load(&t.space, args["source"].as_str(), args["data"].as_str())?;
    match action {
        "measure" => Ok(report(&measure(&picture)).into()),
        "draft" => make(t, args, &picture),
        _ => cut(t, args, &picture),
    }
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|v| v as f32)
}

fn given_place(args: &Value) -> Option<Vec2> {
    let (x, y) = (number(&args["x"]), number(&args["y"]));
    (x.is_some() || y.is_some()).then(|| Vec2::new(x.unwrap_or(0.), y.unwrap_or(0.)))
}

fn make(t: &Tools, args: &Value, picture: &Picture) -> Result<Reply, ToolError> {
    let words = args["texts"].as_array().into_iter().flatten().enumerate().map(|(i, w)| words(w, i)).collect::<Result<Vec<_>, _>>()?;
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let page = page(&e.doc, &args["page"])?;
    let m = measure(picture);
    if m.areas.len() + m.texts.len() + m.regions.len() + e.doc.nodes.len() > file::MAX_LAYERS {
        return Err(ToolError("The file would hold too many layers.".into()));
    }
    let options = Options { name: args["name"].as_str().unwrap_or("Screen").into(), at: given_place(args), words, original: args["original"] == true };
    let done = e.one_step(|e| draft(e, picture, &m, page, &options))?;
    let mut out = json!({"id": done.root.0, "size": [m.w, m.h], "areas": done.areas, "pictures": done.pictures,
        "text_ids": done.texts.iter().map(|i| i.0).collect::<Vec<_>>()});
    if !done.wordless.is_empty() {
        out["texts_without_words"] = done.wordless.iter().take(MAX_LISTED).map(|b| json!(b.array())).collect();
    }
    add_notes(&mut out, m.notes.iter().chain(&done.notes).cloned().collect());
    save(t, &open, &e, done.root, out, args)
}

fn save(t: &Tools, open: &super::Open, e: &Editor, id: NodeId, mut out: Value, args: &Value) -> Result<Reply, ToolError> {
    let (stamp, undo) = t.save(open, &e.doc)?;
    out["revision"] = json!(revision(&stamp));
    if !undo {
        out["undo"] = json!(false);
    }
    add_notes(&mut out, missing_fonts(&e.doc, &below(&e.doc, vec![id])));
    let image = if args["preview"] == true { export::preview(e.doc.clone(), &What::Layers(vec![id]), 1., MAX_PREVIEW).ok() } else { None };
    Ok(Reply { data: out, image })
}

fn cut(t: &Tools, args: &Value, picture: &Picture) -> Result<Reply, ToolError> {
    let part: Vec<f32> = args["at"].as_array().into_iter().flatten().filter_map(number).collect();
    let [x, y, w, h] = part[..] else { return Err(ToolError("Give the part of the picture in \"at\" as [x, y, width, height].".into())) };
    let b = Bounds { x0: x.floor() as i32, y0: y.floor() as i32, x1: (x + w).ceil() as i32, y1: (y + h).ceil() as i32 };
    let open = t.open(args)?;
    let mut e = Editor::open(open.doc.clone());
    let parent = match args["parent"].as_u64() {
        Some(_) if !args["page"].is_null() => return Err(ToolError("Give either \"page\" or \"parent\".".into())),
        Some(id) => NodeId(id),
        None => page(&e.doc, &args["page"])?,
    };
    let at = given_place(args).unwrap_or(Vec2::new(b.x0 as f32, b.y0 as f32));
    let name = args["name"].as_str().map_or_else(|| e.unique_name("Picture"), String::from);
    let id = e.one_step(|e| add_crop(e, picture, &b, parent, at, &name))?;
    save(t, &open, &e, id, json!({"id": id.0, "at": b.array()}), args)
}

fn words(w: &Value, i: usize) -> Result<Words, ToolError> {
    let at: Vec<f32> = w["at"].as_array().into_iter().flatten().filter_map(number).collect();
    let size_of_box = match at.len() {
        2 => None,
        4 => Some([at[2], at[3]]),
        _ => return Err(ToolError(format!("\"texts[{i}].at\" must be [x, y] or [x, y, width, height]."))),
    };
    let align = w["align"].as_str().map(|a| match a {
        "center" => Align::Center,
        "right" => Align::Right,
        _ => Align::Left,
    });
    Ok(Words {
        at: [at[0], at[1]],
        size_of_box,
        text: w["text"].as_str().unwrap_or_default().replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n').collect(),
        font: w["font_family"].as_str().map(String::from),
        size: number(&w["font_size"]),
        weight: w["font_weight"].as_u64().map(|v| v as u16),
        italic: w["italic"] == true,
        color: w["color"].as_str().map(|c| look::color(c, "color")).transpose()?,
        align,
    })
}

fn fill(f: &Fill) -> Value {
    match f {
        Fill::Solid(c) => json!(hex(*c)),
        Fill::Linear { angle, stops } => {
            let stops: Vec<Value> = stops.iter().map(|(t, c)| json!([tidy(*t, 1000.), hex(*c)])).collect();
            json!({"type": "linear", "angle": tidy(*angle, 10.), "stops": stops})
        }
        Fill::Radial { center, radius, stops } => {
            let stops: Vec<Value> = stops.iter().map(|(t, c)| json!([tidy(*t, 1000.), hex(*c)])).collect();
            json!({"type": "radial", "center": [tidy(center.0, 1000.), tidy(center.1, 1000.)], "radius": [tidy(radius.0, 10.), tidy(radius.1, 10.)], "stops": stops})
        }
    }
}

fn tidy(v: f32, steps: f64) -> f64 {
    (f64::from(v) * steps).round() / steps
}

/// The measurement as short rows. Areas have their number, and "in" names the area around a row.
pub fn report(m: &Measured) -> Value {
    let within = |row: &mut Value, parent: Option<usize>| {
        if let Some(p) = parent.filter(|p| *p < MAX_LISTED) {
            row["in"] = json!(p);
        }
    };
    let areas: Vec<Value> = m
        .areas
        .iter()
        .take(MAX_LISTED)
        .enumerate()
        .map(|(i, a)| {
            let mut row = json!({"area": i, "at": a.bounds.array(), "fill": fill(&a.fill)});
            let r = a.radii.map(|r| tidy(r, 10.));
            if r != [0.; 4] {
                row["radius"] = if r.iter().all(|v| *v == r[0]) { json!(r[0]) } else { json!(r) };
            }
            if let Some((width, c)) = a.border {
                row["border"] = json!({"width": width, "color": hex(c)});
            }
            let shadow = |s: &crate::replicate::Shadow| json!({"x": s.x, "y": s.y, "blur": s.blur, "color": hex(s.color), "opacity": tidy(s.opacity, 100.)});
            if let Some(s) = &a.shadow {
                row["shadow"] = shadow(s);
            }
            if let Some(s) = &a.under {
                row["second_shadow"] = shadow(s);
            }
            within(&mut row, a.parent);
            row
        })
        .collect();
    let texts: Vec<Value> = m.texts.iter().take(MAX_LISTED).map(|t| {
        let align = match t.align { Align::Left => "left", Align::Center => "center", Align::Right => "right" };
        let mut row = json!({"at": t.bounds.array(), "color": hex(t.color), "behind": hex(t.back), "baseline": t.baseline, "font_size": t.size, "font_weight": t.weight, "align": align});
        for (name, v) in [("cap_height", t.cap), ("x_height", t.x_height)] {
            if let Some(v) = v {
                row[name] = json!(v);
            }
        }
        within(&mut row, t.parent);
        row
    }).collect();
    let regions: Vec<Value> = m
        .regions
        .iter()
        .take(MAX_LISTED)
        .map(|r| {
            let mut row = json!({"kind": if r.kind == RegionKind::Photo { "photo" } else { "icon" }, "at": r.bounds.array(), "color": hex(r.color)});
            if r.radius > 0. {
                row["radius"] = json!(r.radius);
            }
            within(&mut row, r.parent);
            row
        })
        .collect();
    let palette: Vec<Value> = m.palette.iter().map(|(c, s)| json!([hex(*c), tidy(*s, 10_000.)])).collect();
    let mut out = json!({"size": [m.w, m.h], "scale": m.scale, "scale_from": m.scale_from, "background": fill(&m.background),
        "palette": palette, "areas": areas, "texts": texts, "regions": regions});
    for (name, all) in [("areas", m.areas.len()), ("texts", m.texts.len()), ("regions", m.regions.len())] {
        if all > MAX_LISTED {
            out[format!("{name}_left_out")] = json!(all - MAX_LISTED);
        }
    }
    add_notes(&mut out, m.notes.clone());
    out
}
