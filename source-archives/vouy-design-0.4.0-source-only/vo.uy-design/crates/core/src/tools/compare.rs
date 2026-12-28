//! `design_compare`: how close a frame is to a picture of the original, and what to change.

use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};
use vds_doc::{Color, NodeId, NodeKind, Rect, TextAlignH};

use super::{MAX_PREVIEW, Reply, Tool, ToolError, Tools, add_notes, below, look, missing_fonts, operation, read, revision, with_revision};
use crate::editor::Editor;
use crate::ops::MAX_IMAGE_BYTES;
use crate::replicate_match::{self as matching, Area, Ask, Fit, Hint, MAX_DATA, Picture, Region, Score, parts};

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp"];
const REGIONS: usize = 8;
const MAX_REGIONS: usize = 30;
/// After this time no further font is tried.
const PATIENCE: Duration = Duration::from_secs(6);
const FULL_NAME: usize = 80;

const ACTIONS: &operation::Actions =
    &[("compare", &[], &["count", "picture"]), ("fit_text", &[], &["words", "families", "id", "apply"]), ("nudge", &["id"], &["apply"])];

pub fn tool() -> Tool {
    let number = |what: &str| json!({"type": "number", "minimum": 0, "maximum": 100_000, "description": what});
    Tool {
        name: "design_compare",
        description: "Compares a frame with a picture of the original, such as a screenshot. compare returns how much is the same, the places that differ most \
            with a hint for each, and a picture with the original, the design and the difference side by side. fit_text finds the font, size, weight and spacing of \
            words in the original. nudge finds a small move, size or color for one layer. Repeat until the numbers no longer get better.",
        schema: with_revision(
            json!({
                "action": {"type": "string", "enum": ["compare", "fit_text", "nudge"]},
                "frame": {"type": "integer", "minimum": 1, "description": "Id of the frame that stands for the whole original"},
                "source": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "Path of the original, a PNG, JPEG or WebP file"},
                "data": {"type": "string", "minLength": 1, "maxLength": MAX_DATA / 3 * 4 + 4, "description": "The original as base64, in place of source"},
                "region": {
                    "type": "object", "additionalProperties": false, "required": ["x", "y", "w", "h"],
                    "properties": {"x": number("Left, from the edge of the frame"), "y": number("Top, from the edge of the frame"), "w": number("Width"), "h": number("Height")},
                    "description": "Only this part, in units of the frame. For fit_text the box around the words"
                },
                "count": {"type": "integer", "minimum": 1, "maximum": MAX_REGIONS, "description": "For compare: how many places to list, 8 if left out"},
                "picture": {"type": "boolean", "description": "For compare: false leaves the picture out"},
                "words": {"type": "string", "minLength": 1, "maxLength": 2000, "description": "For fit_text: the words in the region. Those of the layer if left out"},
                "families": {"type": "array", "minItems": 1, "maxItems": 40, "items": {"type": "string", "minLength": 1, "maxLength": 200},
                    "description": "For fit_text: the fonts to try. All that are installed if left out"},
                "id": {"type": "integer", "minimum": 1, "description": "The layer in the frame to fit or to nudge"},
                "apply": {"type": "boolean", "description": "Change the layer with the best result, as one step"}
            }),
            &["action", "frame"],
        ),
        read_only: false,
    }
}

pub fn run(t: &Tools, args: &Value) -> Result<Reply, ToolError> {
    let fields = args.as_object().ok_or_else(|| ToolError("The arguments must be an object.".into()))?;
    operation::check_action("action", ACTIONS, fields, &|k| matches!(k, "file" | "expect_revision" | "frame" | "source" | "data" | "region"))?;
    let original = original(t, args)?;
    let mut open = t.open(args)?;
    let mut e = Editor::open(std::mem::take(&mut open.doc));
    let frame = NodeId(args["frame"].as_u64().unwrap_or_default());
    e.node(frame)?;
    let scale = matching::scale_of(&e.doc, frame, &original)?;
    let region = match args.get("region") {
        Some(r) => {
            let part = |k: &str| r[k].as_f64().unwrap_or_default() as f32 * scale;
            let rect = Rect::new(part("x"), part("y"), part("w"), part("h"));
            Some(Area::around(&rect, original.w, original.h).ok_or_else(|| ToolError("The region lies outside the original.".into()))?)
        }
        None => None,
    };
    let job = Job { original, frame, scale, region, id: args["id"].as_u64().map(NodeId), apply: args["apply"] == true };
    let before = e.state();
    let (out, touched) = match args["action"].as_str() {
        Some("compare") => {
            let (mut out, image) = job.compare(&e, args)?;
            out["revision"] = json!(revision(&open.stamp));
            add_notes(&mut out, missing_fonts(&e.doc, &below(&e.doc, vec![frame])));
            return Ok(Reply { data: out, image });
        }
        Some("fit_text") => job.fit_text(&mut e, args)?,
        _ => job.nudge(&mut e)?,
    };
    let changed = e.state() != before;
    t.finish(&open, &e, changed, &touched, out)
}

fn original(t: &Tools, args: &Value) -> Result<Picture, ToolError> {
    let bytes = match (args["source"].as_str(), args["data"].as_str()) {
        (Some(path), None) => t.space.read(path, PICTURES, MAX_IMAGE_BYTES)?,
        (None, Some(text)) => {
            let text = text.split_once(";base64,").map_or(text, |(_, data)| data);
            base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| ToolError("\"data\" is not base64.".into()))?
        }
        _ => return Err(ToolError("Give the original either as a path in \"source\" or as base64 in \"data\".".into())),
    };
    Ok(Picture::read(&bytes)?)
}

struct Job {
    original: Picture,
    frame: NodeId,
    scale: f32,
    region: Option<Area>,
    id: Option<NodeId>,
    apply: bool,
}

impl Job {
    fn compare(&self, e: &Editor, args: &Value) -> Result<(Value, Option<Vec<u8>>), ToolError> {
        let o = &self.original;
        let made = matching::draw(&e.doc, self.frame, self.scale, o.w, o.h)?;
        let area = self.region.unwrap_or(o.whole());
        let mut score = matching::score(o, &made, &area);
        let height = e.node(self.frame)?.size.y;
        let wanted = o.h as f32 / self.scale;
        let mut notes = Vec::new();
        if (height - wanted).abs() * self.scale >= 0.5 {
            score.exact = false;
            notes.push(format!("The frame is {} high. The original has the height of {} at this width.", look::number(height), look::number(wanted)));
        }
        let count = args["count"].as_u64().map_or(REGIONS, |n| n as usize);
        let found = matching::regions(o, &made, &area, &parts(&e.doc, self.frame, self.scale), count);
        let mut out = json!({
            "original": {"w": o.w, "h": o.h}, "scale": look::number(self.scale),
            "regions": found.iter().map(|r| self.region(e, r)).collect::<Vec<_>>()
        });
        show_score(&score, &mut out);
        add_notes(&mut out, notes);
        let image = if args["picture"] == false { None } else { Some(matching::side_by_side(o, &made, &area, &found, MAX_PREVIEW)?) };
        Ok((out, image))
    }

    fn region(&self, e: &Editor, r: &Region) -> Value {
        let layer = |id: &NodeId| {
            let n = e.doc.get(*id)?;
            Some(json!({"id": id.0, "kind": read::kind(&n.kind), "name": n.name.chars().take(FULL_NAME).collect::<String>()}))
        };
        let mut out = rect(&r.area.rect(self.scale));
        out["difference"] = json!(round(r.mean, 1));
        out["share_percent"] = percent(r.share);
        out["layers"] = r.layers.iter().filter_map(layer).collect();
        out["hint"] = json!(self.words(&r.hint, &mut out));
        out
    }

    fn words(&self, hint: &Hint, out: &mut Value) -> String {
        let far = |v: i32| look::number(v.unsigned_abs() as f32 / self.scale);
        match hint {
            Hint::Nothing(c) => format!("The design draws nothing here. The original has {}.", color(*c)),
            Hint::Shifted(id, x, y) => {
                let mut ways = Vec::new();
                if *x != 0 {
                    ways.push(format!("{} px {}", far(*x), if *x > 0 { "right" } else { "left" }));
                }
                if *y != 0 {
                    ways.push(format!("{} px {}", far(*y), if *y > 0 { "down" } else { "up" }));
                }
                out["move"] = json!({"id": id.0, "dx": look::number(-*x as f32 / self.scale), "dy": look::number(-*y as f32 / self.scale)});
                format!("Layer {} is shifted by {}.", id.0, ways.join(" and "))
            }
            Hint::Color(is, should) => format!("The color is {}, should be {}.", color(*is), color(*should)),
            Hint::Missing(c) => format!("Missing here. The original has {}.", color(*c)),
            Hint::Extra(c) => format!("Not in the original. The design has {}.", color(*c)),
            Hint::Edge(id) => format!("An edge of layer {} lies in another place. Check its size, or use nudge.", id.0),
            Hint::Text(id) => format!("The text of layer {} looks different. Check its words, then use fit_text.", id.0),
            Hint::Smoothing => "Almost the same. Only the smoothing of edges differs, which often is as close as it gets.".into(),
            Hint::Shape => "Both have something here, but not the same. Check shape, corners, shadow and what is missing.".into(),
        }
    }

    fn fit_text(&self, e: &mut Editor, args: &Value) -> Result<(Value, Vec<NodeId>), ToolError> {
        let like = match self.id {
            Some(id) => match &e.node(id)?.kind {
                NodeKind::Text(t) if e.doc.is_ancestor(self.frame, id) => Some(t.clone()),
                _ => return Err(ToolError(format!("Layer {} is not a text in the frame.", id.0))),
            },
            None => None,
        };
        if self.apply && self.id.is_none() {
            return Err(ToolError("Name the text layer to change in \"id\".".into()));
        }
        let given = args["words"].as_str();
        let words = given.or(like.as_ref().map(|t| t.content.as_str())).ok_or_else(|| ToolError("Give the words of the text in \"words\".".into()))?;
        let own = |e: &Editor, id| {
            let r = matching::box_of(&e.doc, self.frame, id, self.scale)?;
            Area::around(&Rect::new(r.x - 4., r.y - 4., r.w + 8., r.h + 8.), self.original.w, self.original.h)
        };
        let area = self.region.or_else(|| self.id.and_then(|id| own(e, id))).ok_or_else(|| ToolError("Give the box around the words in \"region\".".into()))?;
        let mut notes = Vec::new();
        let families: Vec<String> = match args["families"].as_array() {
            Some(names) => {
                let known: Vec<String> = matching::all_families();
                let (there, gone): (Vec<_>, Vec<_>) = names.iter().filter_map(Value::as_str).partition(|n| known.iter().any(|k| k.eq_ignore_ascii_case(n)));
                notes.extend(gone.iter().map(|n| format!("The font \"{n}\" is not installed here and was not tried.")));
                there.into_iter().map(String::from).collect()
            }
            None => matching::all_families(),
        };
        if families.is_empty() {
            return Err(ToolError("None of these fonts is installed here. Leave out \"families\" to try all that are.".into()));
        }
        let even = self.id.and_then(|id| matching::evened(e, self.frame, id, &self.original, self.scale, &area));
        let ask = Ask { original: even.as_ref().unwrap_or(&self.original), area, scale: self.scale, words, families, like: like.as_ref(), patience: PATIENCE };
        let found = matching::fit_text(&ask)?;
        if found.out_of_time {
            notes.push(format!(
                "Time ran out after {} fonts, so a better fit may exist. Name likely ones in \"families\", or give a smaller region.",
                found.families_tried
            ));
        }
        let mut out = json!({"fits": found.best.iter().map(show_fit).collect::<Vec<_>>(), "families_tried": found.families_tried});
        let mut touched = Vec::new();
        if let (true, Some(id), Some(best)) = (self.apply, self.id, found.best.first()) {
            let look = |e: &Editor, area: &Area| -> Result<f64, ToolError> {
                let drawn = matching::draw(&e.doc, self.frame, self.scale, self.original.w, self.original.h)?;
                Ok(matching::score(&self.original, &drawn, area).mean)
            };
            let steps = e.steps();
            let around = |e: &Editor| own(e, id).map_or(area, |a| a.joined(&area));
            let old = around(e);
            matching::apply_fit(e, self.frame, id, given, best)?;
            let both = around(e).joined(&old);
            let after = look(e, &both)?;
            e.take_back(steps)?;
            let before = look(e, &both)?;
            if after > before {
                notes.push("The layer already looks closer to the original than the best fit, so it was not changed.".into());
                add_notes(&mut out, notes);
                return Ok((out, touched));
            }
            matching::apply_fit(e, self.frame, id, given, best)?;
            touched.push(id);
            if crate::ops::in_flow(&e.doc, id) {
                notes.push("The layer is in an auto layout, so its place was not changed.".into());
            }
        }
        add_notes(&mut out, notes);
        Ok((out, touched))
    }

    fn nudge(&self, e: &mut Editor) -> Result<(Value, Vec<NodeId>), ToolError> {
        let id = self.id.ok_or_else(|| ToolError("Name the layer in \"id\".".into()))?;
        let done = matching::nudge(e, self.frame, id, &self.original, self.scale)?;
        let mut better = json!({});
        for (key, v) in [("x", done.place.x), ("y", done.place.y), ("w", done.place.w), ("h", done.place.h)] {
            if let Some(v) = v {
                better[key] = look::number(v);
            }
        }
        if let Some(c) = &done.fill {
            better["fill"] = json!(look::hex(c, 1.));
        }
        let shown = |s: &Score| {
            let mut out = json!({});
            show_score(s, &mut out);
            out
        };
        let mut out = json!({"area": rect(&done.area.rect(self.scale)), "better": better, "before": shown(&done.before), "after": shown(&done.after)});
        let mut notes: Vec<String> = done.notes.iter().map(|n| (*n).to_string()).collect();
        if !done.changes() {
            notes.push("No small change makes this layer look more like the original.".into());
        } else if self.apply {
            matching::apply_nudge(e, id, done.place, done.fill)?;
        }
        add_notes(&mut out, notes);
        Ok((out, vec![id]))
    }
}

fn round(v: f64, digits: i32) -> f64 {
    let by = 10_f64.powi(digits);
    (v * by).round() / by
}

/// Cut and not rounded, so that 100 always means all of it.
fn percent(share: f64) -> Value {
    json!((share * 1e5).floor() / 1e3)
}

fn show_score(s: &Score, out: &mut Value) {
    out["exact"] = json!(s.exact);
    out["identical_percent"] = percent(s.identical);
    out["near_percent"] = percent(s.near);
    out["mean_difference"] = json!(round(s.mean, 3));
    out["structure_percent"] = percent(s.structure);
}

fn rect(r: &Rect) -> Value {
    json!({"x": look::number(r.x), "y": look::number(r.y), "w": look::number(r.w), "h": look::number(r.h)})
}

fn color([r, g, b, a]: [u8; 4]) -> String {
    if a == 0 { "nothing".into() } else { look::hex(&Color::rgb(r, g, b), f32::from(a) / 255.) }
}

fn show_fit(f: &Fit) -> Value {
    let mut out = json!({
        "font_family": f.family, "font_weight": f.weight, "italic": f.italic, "font_size": look::number(f.size), "letter_spacing": look::number(f.spacing),
        "x": look::number(f.x), "y": look::number(f.y), "w": look::number(f.w), "h": look::number(f.h),
        "color": color([f.color[0], f.color[1], f.color[2], 255]), "match_percent": percent(1. - f.left)
    });
    if let Some(l) = f.line_height {
        out["line_height"] = look::number(l);
        out["lines"] = f.lines.lines().collect();
        out["text_align"] = json!(match f.align {
            TextAlignH::Center => "center",
            TextAlignH::Right => "right",
            _ => "left",
        });
    }
    out
}
