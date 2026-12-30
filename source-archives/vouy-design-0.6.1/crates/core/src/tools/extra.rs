//! The operations that read their arguments one by one, because most of them are lists of small actions.

use serde_json::{Value, json};
use vds_doc::find::{FindOptions, Match, MatchField, Scope};
use vds_doc::{Color, ExportConstraint, ExportFileFormat, ExportPreset, Guide, GuideAxis, LayoutGrid, NodeId};

use super::look::{self, number};
use super::operation::{Actions, Applied, BIG, Finder, MAX_IDS, ids_schema, names, one_of, page_only, range, target_schema};
use super::{components, motion, prototype, site, variables};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::{FindQuery, PRESET_SCALES, PRESET_SIDES, Rename};

#[derive(Debug)]
pub struct Extra {
    pub op: &'static str,
    pub actions: &'static Actions,
    /// Actions that change nothing. The tool has them, a batch does not.
    pub reads: &'static Actions,
    /// The fields apart from the action.
    pub fields: fn() -> Value,
    pub apply: fn(&mut Editor, &Value, &Finder) -> EditResult<Applied>,
    pub look: fn(&Editor, &Value) -> EditResult<Value>,
}

pub const EXTRA: [Extra; 12] = [
    Extra {
        op: "component",
        actions: components::ACTIONS,
        reads: &[("list", &[], &["id"])],
        fields: components::fields,
        apply: components::apply,
        look: components::list,
    },
    Extra {
        op: "variables",
        actions: variables::ACTIONS,
        reads: &[("list", &[], &["collection"])],
        fields: variables::fields,
        apply: variables::apply,
        look: variables::list,
    },
    Extra {
        op: "prototype",
        actions: prototype::ACTIONS,
        reads: &[("list", &[], &["page"])],
        fields: prototype::fields,
        apply: prototype::apply,
        look: prototype::list,
    },
    Extra { op: "motion", actions: motion::ACTIONS, reads: motion::READS, fields: motion::fields, apply: motion::apply, look: motion::list },
    Extra {
        op: "find",
        actions: &[("replace", &["text", "with"], FIND), ("rename", &["ids", "to"], &["text", "start", "match_case", "whole_word", "regex"])],
        reads: &[("find", &["text"], &["in", "page", "ids", "match_case", "whole_word", "regex", "limit"])],
        fields: find_fields,
        apply: find_apply,
        look: find_look,
    },
    Extra {
        op: "guides",
        actions: &[
            ("add_guide", &["axis", "at"], &["page", "frame"]),
            ("move_guide", &["index", "at"], &["page"]),
            ("remove_guides", &[], &["page", "indices"]),
            ("add_grid", &["ids", "grid"], GRID),
            ("set_grid", &["ids", "index", "grid"], GRID),
            ("remove_grid", &["ids", "index"], &[]),
        ],
        reads: &[("list", &[], &["page"])],
        fields: guide_fields,
        apply: guide_apply,
        look: guide_list,
    },
    Extra {
        op: "export_settings",
        actions: &[("add", &["ids"], PRESET), ("set", &["ids", "index"], PRESET), ("remove", &["ids"], &["index"])],
        reads: &[("list", &[], &["page"])],
        fields: preset_fields,
        apply: preset_apply,
        look: preset_list,
    },
    Extra { op: "site", actions: site::ACTIONS, reads: site::READS, fields: site::fields, apply: site::apply, look: site::look },
    super::repeat::REPEAT,
    super::colors::COLORS,
    super::arrows::ARROWS,
    super::shapes::SHAPES,
];

const FIND: &[&str] = &["in", "page", "ids", "match_case", "whole_word", "regex"];
const GRID: &[&str] = &["count", "gutter", "margin", "size", "color"];
const PRESET: &[&str] = &["format", "scale", "width", "height", "suffix"];
const MAX_MATCHES: usize = 500;
const SHORT: usize = 120;

pub fn of(op: &str) -> Option<&'static Extra> {
    EXTRA.iter().find(|x| x.op == op)
}

impl Extra {
    pub fn schema(&self) -> Value {
        let mut fields = (self.fields)();
        let what = fields["action"].take();
        fields["action"] = one_of(&names(self.actions), what.as_str().unwrap_or("What to do"));
        json!({"type": "object", "additionalProperties": false, "properties": fields, "required": ["action"]})
    }
}

pub fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or_default()
}

pub fn float(args: &Value, key: &str) -> Option<f32> {
    args[key].as_f64().map(|v| v as f32)
}

pub fn index(args: &Value, key: &str) -> Option<usize> {
    args[key].as_u64().map(|v| v as usize)
}

pub fn name_schema(what: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": 200, "description": what})
}

pub fn index_schema(what: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "maximum": 100_000, "description": what})
}

pub fn page_schema() -> Value {
    target_schema("Id or name of the page. The first page if left out")
}

pub fn color(args: &Value, key: &str) -> EditResult<Color> {
    look::color(text(args, key), key).map_err(|e| EditError::invalid(e.0))
}

pub fn shown_page(e: &Editor, args: &Value) -> EditResult<NodeId> {
    super::page(&e.doc, &args["page"]).map_err(|e| EditError::invalid(e.0))
}

/// Runs `f` with the page of the arguments as the current one.
fn on_page<T>(e: &mut Editor, args: &Value, find: &Finder, f: impl FnOnce(&mut Editor) -> EditResult<T>) -> EditResult<T> {
    let shown = e.page();
    let page = find.page_in(e, args, "page")?;
    page_only(e, page)?;
    e.set_page(page)?;
    let out = f(e)?;
    e.set_page(shown)?;
    Ok(out)
}

// Find and replace

fn find_fields() -> Value {
    json!({
        "action": "find lists what matches and changes nothing. replace puts with in place of all of it. rename gives layers new names",
        "text": {"type": "string", "minLength": 1, "maxLength": 1000, "description": "What to look for. For rename: the part of the name to replace, all of it if left out"},
        "with": {"type": "string", "maxLength": 100_000, "description": "The new text. With regex $1 is the first group"},
        "in": one_of(&["texts", "names", "both"], "Texts if left out"),
        "page": target_schema("Only on this page. The whole file if left out"),
        "ids": ids_schema(),
        "to": name_schema("New name. {name} is the old one, {n} counts up, {nn} with two digits, {N} counts down"),
        "start": {"type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "The first number, 1 if left out"},
        "match_case": {"type": "boolean"},
        "whole_word": {"type": "boolean"},
        "regex": {"type": "boolean", "description": "Read text as a regular expression"},
        "limit": {"type": "integer", "minimum": 1, "maximum": MAX_MATCHES, "description": "Matches to list, 100 if left out"}
    })
}

fn options(args: &Value) -> FindOptions {
    FindOptions { match_case: args["match_case"] == true, whole_word: args["whole_word"] == true, regex: args["regex"] == true }
}

fn query(e: &Editor, args: &Value, find: &Finder) -> EditResult<FindQuery> {
    let scope = match (args.get("page"), args.get("ids")) {
        (Some(_), Some(_)) => return Err(EditError::invalid("Give either \"page\" or \"ids\".")),
        (_, Some(_)) => Scope::Nodes(find.layers(e, args)?),
        (Some(_), _) => {
            let page = find.page_in(e, args, "page")?;
            page_only(e, page)?;
            Scope::Page(page)
        }
        _ => Scope::Document,
    };
    let place = text(args, "in");
    Ok(FindQuery { text: text(args, "text").into(), options: options(args), scope, in_texts: place != "names", in_names: matches!(place, "names" | "both") })
}

fn find_apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    if text(args, "action") == "rename" {
        let ids = find.layers(e, args)?;
        let start = args["start"].as_u64().unwrap_or(1) as u32;
        e.rename_layers(&ids, &Rename { find: text(args, "text").into(), options: options(args), to: text(args, "to").into(), start })?;
        return Ok(Applied::of(ids));
    }
    let q = query(e, args, find)?;
    let mut ids = Vec::new();
    for m in e.find(&q)? {
        if !ids.contains(&m.node) {
            ids.push(m.node);
        }
    }
    let count = e.replace(&q, None, text(args, "with"))?;
    Ok(Applied { count: Some(("replaced", count)), ..Applied::of(ids) })
}

fn find_look(e: &Editor, args: &Value) -> EditResult<Value> {
    let found = e.find(&query(e, args, &Finder(&Default::default()))?)?;
    let limit = index(args, "limit").unwrap_or(100);
    let row = |m: &Match| {
        let n = e.doc.get(m.node)?;
        let (field, all) = match m.field {
            MatchField::Text => ("text", n.kind.any_text().map(|t| t.content.as_str()).unwrap_or_default()),
            MatchField::Name => ("name", n.name.as_str()),
        };
        // The match with a bit of what is around it.
        let before = all.get(..m.range.start)?.chars().rev().take(20).collect::<Vec<_>>().into_iter().rev();
        let around: String = before.chain(all.get(m.range.start..)?.chars().take(SHORT)).collect();
        Some(json!({"id": m.node.0, "in": field, "found": all.get(m.range.clone())?.chars().take(SHORT).collect::<String>(), "around": around,
            "page": e.doc.page_of(m.node).map(|p| p.0)}))
    };
    let mut out = json!({"total": found.len(), "matches": found.iter().take(limit).filter_map(row).collect::<Vec<_>>()});
    if found.len() > limit {
        out["left_out"] = json!(found.len() - limit);
    }
    Ok(out)
}

// Guides and layout grids

fn guide_fields() -> Value {
    json!({
        "action": "Guides are lines on a page or in a frame. Grids are columns, rows or squares on frames. Neither is exported",
        "axis": one_of(&["vertical", "horizontal"], "Direction of the guide line"),
        "at": range(-BIG, BIG, "Distance from the left or top edge of the page or frame"),
        "page": page_schema(),
        "frame": target_schema("For add_guide: a frame on that page that the guide belongs to"),
        "index": index_schema("Number of the guide or grid as list gives it"),
        "indices": {"type": "array", "minItems": 1, "maxItems": MAX_IDS, "items": index_schema("Number"), "description": "Guides to remove. All of the page if left out"},
        "ids": ids_schema(),
        "grid": one_of(&["columns", "rows", "squares"], "Kind of grid"),
        "count": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Columns or rows, 12 if left out"},
        "gutter": range(0., 10_000., "Space between columns or rows, 20 if left out"),
        "margin": range(0., 10_000., "Space at both ends"),
        "size": range(1., 10_000., "Side of the squares, 8 if left out"),
        "color": look::color_schema()
    })
}

fn grid(args: &Value) -> EditResult<LayoutGrid> {
    let squares = text(args, "grid") == "squares";
    let odd = if squares { ["count", "gutter", "margin"].as_slice() } else { &["size"] };
    if let Some(field) = odd.iter().find(|f| args.get(**f).is_some()) {
        return Err(EditError::invalid(format!("\"{field}\" has no meaning with grid \"{}\".", text(args, "grid"))));
    }
    let color = if args.get("color").is_some() { color(args, "color")? } else { Color::rgb(255, 0, 0).with_alpha(0.1) };
    let (count, gutter) = (args["count"].as_u64().unwrap_or(12) as u32, float(args, "gutter").unwrap_or(20.));
    let offset = float(args, "margin").unwrap_or(0.);
    Ok(match text(args, "grid") {
        "squares" => LayoutGrid::Grid { size: float(args, "size").unwrap_or(8.), color },
        "rows" => LayoutGrid::Rows { count, gutter, offset, color },
        _ => LayoutGrid::Columns { count, gutter, offset, color },
    })
}

fn guide_apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let action = text(args, "action");
    if action.ends_with("_grid") {
        let ids = find.layers(e, args)?;
        let at = index(args, "index").unwrap_or_default();
        if action != "add_grid" && ids.iter().any(|id| at >= e.layout_grids(*id).len()) {
            return Err(EditError::invalid(format!("Not every one of these layers has a grid {at}.")));
        }
        match action {
            "add_grid" => e.add_layout_grid(&ids, grid(args)?)?,
            "set_grid" => e.set_layout_grid(&ids, at, grid(args)?)?,
            _ => e.remove_layout_grid(&ids, at)?,
        }
        return Ok(Applied::of(ids));
    }
    let frame = args.get("frame").map(|_| find.node_in(e, args, "frame")).transpose()?;
    let at = float(args, "at").unwrap_or_default();
    on_page(e, args, find, |e| {
        let all = e.guides(e.page());
        match action {
            "add_guide" => {
                let axis = if text(args, "axis") == "horizontal" { GuideAxis::Y } else { GuideAxis::X };
                let index = e.add_guide(Guide { axis, offset: at, frame })?;
                Ok(Applied { count: Some(("index", index)), ..Default::default() })
            }
            "move_guide" => {
                let index = index(args, "index").unwrap_or_default();
                let old = all.iter().find(|g| g.index == index).ok_or_else(|| EditError::invalid(format!("There is no guide {index} on this page.")))?;
                e.set_guide(index, Guide { offset: at, ..old.guide })?;
                Ok(Applied::default())
            }
            _ => {
                match args["indices"].as_array() {
                    Some(list) => e.remove_guides(&list.iter().filter_map(Value::as_u64).map(|i| i as usize).collect::<Vec<_>>())?,
                    None => e.clear_guides(None)?,
                }
                Ok(Applied::default())
            }
        }
    })
}

pub fn show_grid(g: &LayoutGrid) -> Value {
    let color = |c: &Color| look::show_paints(&[vds_doc::Paint::solid(*c)]);
    match g {
        LayoutGrid::Grid { size, color: c } => json!({"grid": "squares", "size": number(*size), "color": color(c)}),
        LayoutGrid::Columns { count, gutter, offset, color: c } => {
            json!({"grid": "columns", "count": count, "gutter": number(*gutter), "margin": number(*offset), "color": color(c)})
        }
        LayoutGrid::Rows { count, gutter, offset, color: c } => {
            json!({"grid": "rows", "count": count, "gutter": number(*gutter), "margin": number(*offset), "color": color(c)})
        }
    }
}

fn guide_list(e: &Editor, args: &Value) -> EditResult<Value> {
    let page = shown_page(e, args)?;
    let guide = |g: &crate::ops::GuideInfo| {
        let axis = if g.guide.axis == GuideAxis::X { "vertical" } else { "horizontal" };
        json!({"index": g.index, "axis": axis, "at": number(g.guide.offset), "frame": g.guide.frame.map(|f| f.0)})
    };
    let mut grids = Vec::new();
    e.doc.walk(page, |n, _| {
        let own = e.layout_grids(n.id);
        if !own.is_empty() {
            grids.push(json!({"id": n.id.0, "name": n.name, "grids": own.iter().map(show_grid).collect::<Vec<_>>()}));
        }
    });
    Ok(json!({"page": page.0, "guides": e.guides(page).iter().map(guide).collect::<Vec<_>>(), "frames": grids}))
}

// Export settings

fn preset_fields() -> Value {
    let (low, high) = (f64::from(*PRESET_SCALES.start()), f64::from(*PRESET_SCALES.end()));
    let side = |what| range(f64::from(*PRESET_SIDES.start()), f64::from(*PRESET_SIDES.end()), what);
    json!({
        "action": "Export settings say which files a layer is exported to. design_export_all writes them",
        "ids": ids_schema(),
        "index": index_schema("Number of the setting on each layer, from 0. For remove: all of them if left out"),
        "format": one_of(&["png", "jpg", "svg", "pdf"], "png if left out"),
        "scale": range((low * 100.).round() / 100., high, "Pixels per page unit, 1 if left out. Only for png and jpg, as are width and height"),
        "width": side("Width of the picture in pixels, instead of scale"),
        "height": side("Height of the picture in pixels, instead of scale"),
        "suffix": {"type": "string", "maxLength": 60, "description": "Added to the name of the layer for the file name, like \"@2x\""},
        "page": target_schema("For list: only this page")
    })
}

fn preset(args: &Value, old: Option<&ExportPreset>) -> EditResult<ExportPreset> {
    let sizes = [("scale", ExportConstraint::Scale as fn(f32) -> _), ("width", ExportConstraint::Width), ("height", ExportConstraint::Height)];
    let given: Vec<ExportConstraint> = sizes.iter().filter_map(|(key, make)| float(args, key).map(make)).collect();
    if given.len() > 1 {
        return Err(EditError::invalid("Give only one of \"scale\", \"width\" and \"height\"."));
    }
    let mut out = old.cloned().unwrap_or_default();
    out.format = match text(args, "format") {
        "" => out.format,
        "jpg" => ExportFileFormat::Jpg,
        "svg" => ExportFileFormat::Svg,
        "pdf" => ExportFileFormat::Pdf,
        _ => ExportFileFormat::Png,
    };
    if !given.is_empty() && matches!(out.format, ExportFileFormat::Svg | ExportFileFormat::Pdf) {
        return Err(EditError::invalid("SVG and PDF files keep the size of the design. Leave out the size."));
    }
    if let Some(size) = given.first() {
        out.constraint = *size;
    }
    if let Some(suffix) = args["suffix"].as_str() {
        out.suffix = suffix.into();
    }
    Ok(out)
}

fn preset_apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let ids = find.layers(e, args)?;
    let at = index(args, "index");
    let count = |e: &Editor, id: NodeId| e.doc.get(id).map_or(0, |n| n.export_settings.len());
    if let Some(at) = at
        && let Some(id) = ids.iter().find(|id| at >= count(e, **id))
    {
        return Err(EditError::invalid(format!("Layer {} has no export setting {at}.", id.0)));
    }
    match text(args, "action") {
        "add" => e.add_export_preset(&ids, preset(args, None)?)?,
        "set" => {
            for id in &ids {
                let at = at.unwrap_or_default();
                let old = e.node(*id)?.export_settings.get(at).cloned();
                e.set_export_preset(&[*id], at, preset(args, old.as_ref())?)?;
            }
        }
        _ => match at {
            Some(at) => e.remove_export_preset(&ids, at)?,
            None => {
                for id in &ids {
                    for _ in 0..count(e, *id) {
                        e.remove_export_preset(&[*id], 0)?;
                    }
                }
            }
        },
    }
    Ok(Applied::of(ids))
}

pub fn show_preset(p: &ExportPreset) -> Value {
    let mut out = json!({"format": format!("{:?}", p.format).to_lowercase(), "suffix": p.suffix});
    if matches!(p.format, ExportFileFormat::Png | ExportFileFormat::Jpg) {
        let (key, v) = match p.constraint {
            ExportConstraint::Scale(v) => ("scale", v),
            ExportConstraint::Width(v) => ("width", v),
            ExportConstraint::Height(v) => ("height", v),
        };
        out[key] = number(v);
    }
    out
}

fn preset_list(e: &Editor, args: &Value) -> EditResult<Value> {
    let page = args.get("page").map(|_| shown_page(e, args)).transpose()?;
    let mut last = (NodeId(0), 0);
    let rows = e.export_jobs(page).into_iter().map(|job| {
        last = if last.0 == job.node { (job.node, last.1 + 1) } else { (job.node, 0) };
        let mut row = show_preset(&job.preset);
        (row["id"], row["index"], row["file"]) = (json!(job.node.0), json!(last.1), json!(job.file));
        row
    });
    Ok(json!({"files": rows.collect::<Vec<_>>()}))
}

/// What `design_inspect` adds for the operations of this file and its neighbours.
pub fn details(e: &Editor, id: NodeId, out: &mut serde_json::Map<String, Value>) {
    let Some(n) = e.doc.get(id) else { return };
    let mut put = |key: &str, v: Value| {
        if v.as_array().is_none_or(|a| !a.is_empty()) && v.as_object().is_none_or(|o| !o.is_empty()) && !v.is_null() {
            out.insert(key.into(), v);
        }
    };
    put("variables", variables::bound(e, id));
    put("export_settings", n.export_settings.iter().map(show_preset).collect());
    put("grids", e.layout_grids(id).iter().map(show_grid).collect());
    put("properties", components::properties(e, id));
    prototype::details(e, id, &mut put);
}
