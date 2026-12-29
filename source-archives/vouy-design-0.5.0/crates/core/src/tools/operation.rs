//! The changes that agents, the command line and tests make, in one form for all of them.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use vds_doc::{
    AutoLayout, Color, Constraint, Effect, FrameProps, LayoutAlign, LayoutDirection, LineHeight, Node, NodeId, NodeKind, Paint, Rect, Sizing, StrokeAlign,
    StyleProperty, TextAlignH, TextAutoResize, TextDirection, TextProps, TextStyle, Vec2,
};

use super::ToolError;
use super::effects;
use super::extra::{self, Extra};
use super::look;
use super::path;
use super::schema;
use super::scope::Workspace;
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::{Align, Axis, IMAGE_FILES, MAX_IMAGE_BYTES, MAX_SVG_BYTES, Placement, ZMove};
use crate::ops::{GRAIN_PRESETS, grain_effect, put_grain};

const DEFAULT_SIZE: f32 = 100.;
const TEXT_SIZE: f32 = 16.;
pub(super) const MAX_IDS: usize = 1000;
pub(super) const BIG: f64 = 100_000.;

/// One checked change. [`Operation::parse`] makes it, [`apply`] carries it out.
#[derive(Clone, Debug)]
pub struct Operation(Op);

#[derive(Clone, Debug)]
enum Op {
    Add(Box<Add>),
    Update {
        ids: Vec<Target>,
        props: Box<Props>,
    },
    Arrange(Box<Arrange>),
    Style(Style),
    /// Entries for a website, read when it is carried out because the document can name their place.
    Entries(Value, Workspace),
    /// The arguments are read when it is carried out.
    Extra(&'static Extra, Value),
    Pages(Pages),
}

/// What a change made or touched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub ids: Vec<NodeId>,
    /// What was made or used besides layers, and its key: a style, variable, collection, mode or property.
    pub key: Option<(&'static str, String)>,
    /// A number that belongs in the answer, by name.
    pub count: Option<(&'static str, usize)>,
    /// What differs from the file that was added, in sentences.
    pub notes: Vec<String>,
}

impl Applied {
    pub(super) fn of(ids: Vec<NodeId>) -> Self {
        Self { ids, ..Default::default() }
    }
}

/// The results of earlier steps, which later ones name as "$1" or "$name".
pub type Results = HashMap<String, Applied>;

/// A layer or page: its id, or the result of an earlier step.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
enum Target {
    Id(u64),
    Ref(String),
}

#[derive(Clone, Debug)]
struct Add {
    what: What,
    parent: Option<Target>,
    index: Option<usize>,
    props: Props,
}

#[derive(Clone, Debug)]
enum What {
    Shape(Box<NodeKind>),
    Path(Box<Node>),
    Image(Vec<u8>),
    Svg(String),
}

impl What {
    fn shape(kind: NodeKind) -> Self {
        Self::Shape(Box::new(kind))
    }
}

/// The properties that `add` and `update` share, colours and the like already read.
#[derive(Clone, Debug, Default)]
struct Props {
    raw: RawProps,
    fill: Option<Vec<Paint>>,
    stroke: Option<Vec<Paint>>,
    radii: Option<[f32; 4]>,
    shadows: Option<Vec<Effect>>,
    line_height: Option<LineHeight>,
    constraints: (Option<Constraint>, Option<Constraint>),
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawProps {
    name: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    w: Option<f32>,
    h: Option<f32>,
    rotation: Option<f32>,
    opacity: Option<f32>,
    fill: Option<Value>,
    stroke: Option<Value>,
    stroke_width: Option<f32>,
    stroke_align: Option<String>,
    corner_radius: Option<Value>,
    shadow: Option<Value>,
    blur: Option<Value>,
    background_blur: Option<Value>,
    glass: Option<Value>,
    grain: Option<String>,
    visible: Option<bool>,
    locked: Option<bool>,
    text: Option<String>,
    font_family: Option<String>,
    font_size: Option<f32>,
    font_weight: Option<u16>,
    italic: Option<bool>,
    line_height: Option<Value>,
    letter_spacing: Option<f32>,
    paragraph_spacing: Option<f32>,
    text_align: Option<String>,
    text_direction: Option<String>,
    clip: Option<bool>,
    constraints: Option<RawConstraints>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct RawConstraints {
    horizontal: Option<String>,
    vertical: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Arrange {
    action: String,
    ids: Vec<Target>,
    edge: Option<String>,
    axis: Option<String>,
    to: Option<String>,
    parent: Option<Target>,
    index: Option<usize>,
    dx: Option<f32>,
    dy: Option<f32>,
    direction: Option<String>,
    gap: Option<f32>,
    row_gap: Option<f32>,
    padding: Option<Value>,
    align: Option<String>,
    justify: Option<String>,
    wrap: Option<bool>,
    first_on_top: Option<bool>,
    width: Option<String>,
    height: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct Style {
    action: String,
    name: Option<String>,
    property: Option<String>,
    id: Option<Target>,
    style: Option<String>,
    ids: Option<Vec<Target>>,
}

#[derive(Clone, Debug, Deserialize)]
struct Pages {
    action: String,
    page: Option<Target>,
    name: Option<String>,
    index: Option<usize>,
    background: Option<String>,
}

/// The operations by name. Each has a tool of its own, and all of them work in a batch.
pub const OPERATIONS: [&str; 16] = [
    "add",
    "update",
    "arrange",
    "style",
    "component",
    "pages",
    "variables",
    "prototype",
    "motion",
    "find",
    "guides",
    "export_settings",
    "site",
    "repeat",
    "colors",
    "arrows",
];

const SHAPES: [&str; 10] = ["frame", "rectangle", "ellipse", "line", "polygon", "star", "text", "path", "image", "svg"];

/// For each action: the fields it needs, then those it may have.
pub(super) type Actions = [(&'static str, &'static [&'static str], &'static [&'static str])];

const ADD: &Actions = &[
    ("polygon", &[], &["points"]),
    ("star", &[], &["points", "inner_ratio"]),
    ("text", &["text"], &[]),
    ("path", &["d"], &[]),
    ("image", &["source"], &[]),
    ("svg", &[], &["source", "svg"]),
];
const ARRANGE: &Actions = &[
    ("align", &["edge"], &[]),
    ("distribute", &["axis"], &[]),
    ("group", &[], &[]),
    ("frame", &[], &[]),
    ("section", &[], &[]),
    ("ungroup", &[], &[]),
    ("order", &["to"], &[]),
    ("move", &["parent"], &["index"]),
    ("duplicate", &[], &["dx", "dy"]),
    ("delete", &[], &[]),
    ("auto_layout", &[], &["direction", "gap", "row_gap", "padding", "align", "justify", "wrap", "first_on_top", "width", "height"]),
    ("sizing", &[], &["width", "height"]),
];
const STYLE: &Actions = &[("create", &["name", "property", "id"], &[]), ("apply", &["style", "ids"], &[])];
const PAGES: &Actions = &[
    ("add", &[], &["name", "background"]),
    ("rename", &["page", "name"], &[]),
    ("remove", &["page"], &[]),
    ("move", &["page", "index"], &[]),
    ("background", &["page", "background"], &[]),
];

pub(super) fn names(actions: &Actions) -> Vec<&'static str> {
    actions.iter().map(|a| a.0).collect()
}

/// Refuses fields that belong to another action, and finds those that are missing.
pub(super) fn check_action(key: &str, actions: &Actions, args: &Map<String, Value>, common: &dyn Fn(&str) -> bool) -> Result<(), ToolError> {
    let action = args[key].as_str().unwrap_or_default();
    let (needs, takes) = actions.iter().find(|a| a.0 == action).map_or((&[][..], &[][..]), |a| (a.1, a.2));
    if let Some(field) = args.keys().find(|k| *k != key && !needs.contains(&k.as_str()) && !takes.contains(&k.as_str()) && !common(k)) {
        return Err(ToolError(format!("\"{field}\" has no meaning with {key} \"{action}\".")));
    }
    match needs.iter().find(|f| !args.contains_key(**f)) {
        Some(field) => Err(ToolError(format!("\"{field}\" is missing. The {key} \"{action}\" needs it."))),
        None => Ok(()),
    }
}

pub(super) fn target_schema(what: &str) -> Value {
    json!({"description": what, "anyOf": [{"type": "integer", "minimum": 1}, {"type": "string", "minLength": 2, "maxLength": 200}]})
}

pub(super) fn ids_schema() -> Value {
    json!({"type": "array", "minItems": 1, "maxItems": MAX_IDS, "items": target_schema("Layer id. In a batch also \"$1\" or \"$name\" for the result of an earlier step"), "description": "Ids of the layers"})
}

pub(super) fn one_of(options: &[&str], what: &str) -> Value {
    json!({"type": "string", "enum": options, "description": what})
}

pub(super) fn range(min: f64, max: f64, what: &str) -> Value {
    json!({"type": "number", "minimum": min, "maximum": max, "description": what})
}

fn props_schema() -> Map<String, Value> {
    let size = json!({"type": "integer", "minimum": 100, "maximum": 900, "description": "100 to 900, 400 is regular, 700 is bold"});
    let props = json!({
        "name": {"type": "string", "minLength": 1, "maxLength": 200},
        "x": range(-BIG, BIG, "Left edge, relative to the parent"),
        "y": range(-BIG, BIG, "Top edge, relative to the parent. y grows downwards"),
        "w": range(0., BIG, "Width"),
        "h": range(0., BIG, "Height. Lines have none"),
        "rotation": range(-360., 360., "Degrees clockwise about the center"),
        "opacity": range(0., 1., "0 is invisible, 1 is solid"),
        "fill": look::paint_schema("Fill, or the color of a text"),
        "stroke": look::paint_schema("Stroke"),
        "stroke_width": range(0., 1000., "Width of the stroke"),
        "stroke_align": one_of(&["inside", "center", "outside"], "Where the stroke lies on the edge"),
        "corner_radius": {"description": "One radius, or four: top left, top right, bottom right, bottom left",
            "anyOf": [range(0., 10_000., "Radius"), {"type": "array", "minItems": 4, "maxItems": 4, "items": range(0., 10_000., "Radius")}]},
        "shadow": look::shadow_schema(),
        "blur": effects::blur_schema("Blurs the layer"),
        "background_blur": effects::blur_schema("Blurs what is behind the layer. The fill is painted on top"),
        "glass": effects::glass_schema(),
        "grain": {"type": "string", "enum": GRAIN_PRESETS.iter().chain(&["none"]).collect::<Vec<_>>(), "description": "Ready grain or paper texture on the layer"},
        "visible": {"type": "boolean"},
        "locked": {"type": "boolean"},
        "text": {"type": "string", "maxLength": 100_000},
        "font_family": {"type": "string", "minLength": 1, "maxLength": 200},
        "font_size": range(1., 2000., "Size of the text"),
        "font_weight": size,
        "italic": {"type": "boolean"},
        "line_height": {"description": "Pixels, a text like \"150%\", or \"auto\"", "anyOf": [range(0., 10_000., "Pixels"), {"type": "string", "maxLength": 12}]},
        "letter_spacing": range(-1000., 1000., "Extra space between letters"),
        "paragraph_spacing": range(0., 10_000., "Extra space between paragraphs"),
        "text_direction": one_of(&["auto", "ltr", "rtl"], "The way the text runs. auto goes by the first letter of each paragraph"),
        "text_align": one_of(&["left", "center", "right", "justify"], "Shows when the text has a fixed width"),
        "clip": {"type": "boolean", "description": "Whether a frame hides what lies outside it"},
        "constraints": {"type": "object", "additionalProperties": false, "description": "What stays the same when the frame around the layer is resized", "properties": {
            "horizontal": one_of(&["left", "right", "center", "stretch", "scale"], "Side to keep the distance to"),
            "vertical": one_of(&["top", "bottom", "center", "stretch", "scale"], "Side to keep the distance to")
        }}
    });
    match props {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The arguments of one operation as a JSON schema.
pub fn schema_of(op: &str) -> Value {
    if let Some(extra) = extra::of(op) {
        return extra.schema();
    }
    let page = || target_schema("Id or name of the page");
    let index = || json!({"type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "Place in the list, from 0. For layers 0 is at the back"});
    let name = || json!({"type": "string", "minLength": 1, "maxLength": 200});
    let place = |axis: &str| range(-BIG, BIG, axis);
    let (mut fields, required) = match op {
        "add" => (
            json!({
                "kind": one_of(&SHAPES, "What to add"),
                "parent": target_schema("Id of the frame, group or page to put it in. The first page if left out"),
                "index": index(),
                "points": {"type": "integer", "minimum": 3, "maximum": 100, "description": "Corners of a polygon or tips of a star"},
                "inner_ratio": range(0., 1., "How deep a star is cut: size of the inner circle compared to the outer one"),
                "d": {"type": "string", "minLength": 2, "maxLength": 1_000_000, "description": "SVG path data in the coordinates of the parent, like \"M0 0 L100 0 L50 80 Z\""},
                "source": {"type": "string", "description": "Path of a PNG, JPEG, WebP or GIF file for an image, or of an SVG file"},
                "svg": {"type": "string", "maxLength": MAX_SVG_BYTES, "description": "SVG markup, instead of source"}
            }),
            vec!["kind"],
        ),
        "update" => (json!({"ids": ids_schema()}), vec!["ids"]),
        "arrange" => (
            json!({
                "action": one_of(&names(ARRANGE), "What to do. frame puts the layers into a new frame, sizing sets how layers in an auto layout get their size"),
                "ids": ids_schema(),
                "edge": one_of(&["left", "center", "right", "top", "middle", "bottom"], "For align. One layer lines up with its frame, several with each other"),
                "axis": one_of(&["horizontal", "vertical"], "For distribute"),
                "to": one_of(&["front", "back", "forward", "backward"], "For order"),
                "parent": target_schema("For move: where the layers go. They keep their place on the page"),
                "index": index(),
                "dx": place("For duplicate: distance to the copy"),
                "dy": place("For duplicate: distance to the copy"),
                "direction": one_of(&["horizontal", "vertical", "none"], "For auto_layout. none turns it off"),
                "gap": range(0., BIG, "Space between layers"),
                "row_gap": range(0., BIG, "Space between lines when wrap is on"),
                "padding": {"description": "One number, or four: top, right, bottom, left",
                    "anyOf": [range(0., BIG, "Padding"), {"type": "array", "minItems": 4, "maxItems": 4, "items": range(0., BIG, "Padding")}]},
                "align": one_of(&["start", "center", "end", "baseline"], "Across the direction"),
                "justify": one_of(&["start", "center", "end", "space_between"], "Along the direction"),
                "wrap": {"type": "boolean"},
                "first_on_top": {"type": "boolean", "description": "Draws the first layer over the next ones where they overlap, and not the last"},
                "width": one_of(&["fixed", "hug", "fill"], "hug fits the content, fill takes the free space in the auto layout around the layer"),
                "height": one_of(&["fixed", "hug", "fill"], "See width")
            }),
            vec!["action", "ids"],
        ),
        "style" => (
            json!({
                "action": one_of(&names(STYLE), "create saves a property of a layer under a name, apply gives it to other layers"),
                "name": name(),
                "property": one_of(&["fill", "stroke", "text", "effect"], "For create"),
                "id": target_schema("For create: the layer to take the style from"),
                "style": {"type": "string", "minLength": 1, "maxLength": 300, "description": "For apply: key or name of the style"},
                "ids": ids_schema()
            }),
            vec!["action"],
        ),
        _ => (
            json!({
                "action": one_of(&names(PAGES), "What to do"),
                "page": page(),
                "name": name(),
                "index": index(),
                "background": look::color_schema()
            }),
            vec!["action"],
        ),
    };
    if let Some(fields) = fields.as_object_mut().filter(|_| matches!(op, "add" | "update")) {
        fields.extend(props_schema());
    }
    json!({"type": "object", "additionalProperties": false, "properties": fields, "required": required})
}

fn read<T: for<'de> Deserialize<'de>>(args: &Value) -> Result<T, ToolError> {
    T::deserialize(args).map_err(|e| ToolError(format!("The arguments cannot be read: {e}.")))
}

impl Operation {
    /// Checks the arguments of an operation from [`OPERATIONS`]. Files it names are read from `files`.
    pub fn parse(op: &str, args: &Value, files: &Workspace) -> Result<Self, ToolError> {
        if !OPERATIONS.contains(&op) {
            return Err(ToolError(format!("\"{op}\" is not an operation. Use {}.", OPERATIONS.join(", "))));
        }
        schema::check(args, &schema_of(op), "")?;
        let empty = Map::new();
        let fields = args.as_object().unwrap_or(&empty);
        if let Some(extra) = extra::of(op) {
            check_action("action", extra.actions, fields, &|_| false)?;
            if op == "site" && matches!(args["action"].as_str(), Some("collection" | "read_again")) {
                return Ok(Self(Op::Entries(args.clone(), files.clone())));
            }
            return Ok(Self(Op::Extra(extra, args.clone())));
        }
        Ok(Self(match op {
            "add" => {
                let shared = props_schema();
                check_action("kind", ADD, fields, &|k| (shared.contains_key(k) && k != "text") || matches!(k, "parent" | "index"))?;
                Op::Add(Box::new(Add::parse(args, files)?))
            }
            "update" => {
                if fields.len() < 2 {
                    return Err(ToolError("Name at least one property to change.".into()));
                }
                Op::Update { ids: read(&args["ids"])?, props: Box::new(Props::parse(args)?) }
            }
            "arrange" => {
                check_action("action", ARRANGE, fields, &|k| k == "ids")?;
                let a: Arrange = read(args)?;
                if a.action == "sizing" && a.width.is_none() && a.height.is_none() {
                    return Err(ToolError("Give a width, a height or both.".into()));
                }
                Op::Arrange(Box::new(a))
            }
            "style" => {
                check_action("action", STYLE, fields, &|_| false)?;
                Op::Style(read(args)?)
            }
            _ => {
                check_action("action", PAGES, fields, &|_| false)?;
                let p: Pages = read(args)?;
                p.background.as_deref().map(|c| look::color(c, "background")).transpose()?;
                Op::Pages(p)
            }
        }))
    }
}

impl Add {
    fn parse(args: &Value, files: &Workspace) -> Result<Self, ToolError> {
        let source = args["source"].as_str();
        let text = |key: &str| args[key].as_str().unwrap_or_default();
        let points = |default: u32| args["points"].as_u64().map_or(default, |n| n as u32);
        let mut props = Props::parse(args)?;
        let mut title = None;
        let what = match text("kind") {
            "frame" => What::shape(NodeKind::Frame(FrameProps { clips_content: true, ..Default::default() })),
            "rectangle" => What::shape(NodeKind::Rectangle),
            "ellipse" => What::shape(NodeKind::Ellipse(Default::default())),
            "line" => What::shape(NodeKind::Line),
            "polygon" => What::shape(NodeKind::Polygon { count: points(3) }),
            "star" => What::shape(NodeKind::Star { count: points(5), inner_ratio: args["inner_ratio"].as_f64().unwrap_or(0.382) as f32 }),
            "text" => What::shape(NodeKind::Text(TextProps {
                style: TextStyle { font_size: TEXT_SIZE, ..Default::default() },
                auto_resize: TextAutoResize::WidthAndHeight,
                ..Default::default()
            })),
            "path" => What::Path(Box::new(path::layer(text("d"))?)),
            "image" => {
                title = source;
                What::Image(files.read(source.unwrap_or_default(), &IMAGE_FILES, MAX_IMAGE_BYTES)?)
            }
            _ => match (source, args["svg"].as_str()) {
                (None, Some(svg)) => What::Svg(svg.into()),
                (Some(file), None) => {
                    title = source;
                    let bytes = files.read(file, &["svg"], MAX_SVG_BYTES)?;
                    What::Svg(String::from_utf8(bytes).map_err(|_| ToolError(format!("{file} is not a text file in UTF-8.")))?)
                }
                _ => return Err(ToolError("Give either \"source\" with the path of an SVG file, or \"svg\" with its markup.".into())),
            },
        };
        if props.raw.name.is_none()
            && let Some(stem) = title.and_then(|t| std::path::Path::new(t).file_stem())
        {
            props.raw.name = Some(stem.to_string_lossy().chars().take(200).collect());
        }
        let parent = args.get("parent").map(read).transpose()?;
        Ok(Self { what, parent, index: args["index"].as_u64().map(|i| i as usize), props })
    }
}

impl Props {
    fn parse(args: &Value) -> Result<Self, ToolError> {
        let raw: RawProps = read(args)?;
        let radius = |v: &Value| v.as_f64().unwrap_or_default() as f32;
        let side = |s: &Option<String>| s.as_deref().map(constraint);
        Ok(Self {
            fill: raw.fill.as_ref().map(|v| look::paints(v, "fill")).transpose()?,
            stroke: raw.stroke.as_ref().map(|v| look::paints(v, "stroke")).transpose()?,
            radii: raw.corner_radius.as_ref().map(|v| match v.as_array() {
                Some(list) => std::array::from_fn(|i| list.get(i).map_or(0., radius)),
                None => [radius(v); 4],
            }),
            shadows: raw.shadow.as_ref().map(|v| look::shadows(v, "shadow")).transpose()?,
            line_height: raw.line_height.as_ref().map(look::line_height).transpose()?,
            constraints: raw.constraints.as_ref().map_or((None, None), |c| (side(&c.horizontal), side(&c.vertical))),
            raw,
        })
    }

    fn placement(&self) -> Placement {
        let r = &self.raw;
        Placement { x: r.x, y: r.y, w: r.w, h: r.h, rotation: r.rotation }
    }

    /// The first given field that `n` cannot have.
    fn misfit(&self, n: &Node) -> Option<&'static str> {
        let r = &self.raw;
        let is_text = matches!(n.kind, NodeKind::Text(_));
        let is_frame = n.kind.frame_props().is_some();
        let bare = matches!(n.kind, NodeKind::Group);
        let one_radius = matches!(n.kind, NodeKind::Polygon { .. } | NodeKind::Star { .. });
        let round = is_frame || matches!(n.kind, NodeKind::Rectangle) || (one_radius && self.radii.is_none_or(|r| r == [r[0]; 4]));
        [
            (r.h.is_some() && matches!(n.kind, NodeKind::Line), "h"),
            (r.fill.is_some() && (bare || matches!(n.kind, NodeKind::Line)), "fill"),
            (r.stroke.is_some() && bare, "stroke"),
            (r.corner_radius.is_some() && !round, "corner_radius"),
            (r.clip.is_some() && !is_frame, "clip"),
            (r.text.is_some() && !is_text, "text"),
            (r.font_family.is_some() && !is_text, "font_family"),
            (r.font_size.is_some() && !is_text, "font_size"),
            (r.font_weight.is_some() && !is_text, "font_weight"),
            (r.italic.is_some() && !is_text, "italic"),
            (r.line_height.is_some() && !is_text, "line_height"),
            (r.letter_spacing.is_some() && !is_text, "letter_spacing"),
            (r.paragraph_spacing.is_some() && !is_text, "paragraph_spacing"),
            (r.text_align.is_some() && !is_text, "text_align"),
            (r.text_direction.is_some() && !is_text, "text_direction"),
        ]
        .into_iter()
        .find_map(|(wrong, field)| wrong.then_some(field))
    }

    fn style(&self, s: &mut TextStyle) {
        let r = &self.raw;
        set(&mut s.font_family, &r.font_family);
        set(&mut s.font_size, &r.font_size);
        set(&mut s.font_weight, &r.font_weight);
        set(&mut s.italic, &r.italic);
        set(&mut s.line_height, &self.line_height);
        set(&mut s.letter_spacing, &r.letter_spacing);
        set(&mut s.paragraph_spacing, &r.paragraph_spacing);
        set(&mut s.fills, &self.fill);
        if let Some(align) = &r.text_align {
            s.align_h = match align.as_str() {
                "center" => TextAlignH::Center,
                "right" => TextAlignH::Right,
                "justify" => TextAlignH::Justified,
                _ => TextAlignH::Left,
            };
        }
    }

    fn write(&self, n: &mut Node) {
        let r = &self.raw;
        set(&mut n.opacity, &r.opacity);
        set(&mut n.visible, &r.visible);
        set(&mut n.locked, &r.locked);
        set(&mut n.corner_radii, &self.radii);
        set(&mut n.stroke.paints, &self.stroke);
        set(&mut n.constraints.horizontal, &self.constraints.0);
        set(&mut n.constraints.vertical, &self.constraints.1);
        if let Some(width) = r.stroke_width {
            n.stroke.weight = width;
            n.stroke.side_weights = None;
        }
        if let Some(align) = &r.stroke_align {
            n.stroke.align = match align.as_str() {
                "center" => StrokeAlign::Center,
                "outside" => StrokeAlign::Outside,
                _ => StrokeAlign::Inside,
            };
        }
        if let Some(shadows) = &self.shadows {
            n.effects.retain(|e| !look::is_shadow(e));
            n.effects.extend(shadows.iter().cloned());
        }
        for (value, layer) in [(&r.blur, true), (&r.background_blur, false)] {
            let Some((radius, progressive)) = value.as_ref().map(effects::blur) else { continue };
            let made = match layer {
                true => Effect::LayerBlur { radius, visible: true, progressive },
                false => Effect::BackgroundBlur { radius, visible: true, progressive },
            };
            let old = |e: &Effect| matches!((e, layer), (Effect::LayerBlur { .. }, true) | (Effect::BackgroundBlur { .. }, false));
            replace_effect(&mut n.effects, old, (made.blur_radius() > 0.).then_some(made));
        }
        if let Some(value) = &r.glass {
            let old = n.effects.iter().find_map(|e| if let Effect::Glass(g) = e { Some(g) } else { None });
            let made = effects::glass(value, old).map(Effect::Glass);
            replace_effect(&mut n.effects, |e| matches!(e, Effect::Glass(_)), made);
        }
        if let Some(name) = &r.grain {
            put_grain(&mut n.effects, grain_effect(name));
        }
        if let Some(f) = n.kind.frame_props_mut() {
            set(&mut f.clips_content, &r.clip);
        }
        if let NodeKind::Text(t) = &mut n.kind {
            self.style(&mut t.style);
            t.runs.iter_mut().for_each(|run| self.style(&mut run.style));
            if let Some(way) = &r.text_direction {
                t.direction = match way.as_str() {
                    "ltr" => TextDirection::Ltr,
                    "rtl" => TextDirection::Rtl,
                    _ => TextDirection::Auto,
                };
            }
        } else {
            set(&mut n.fills, &self.fill);
        }
    }

    fn apply(&self, e: &mut Editor, ids: &[NodeId]) -> EditResult {
        for id in ids {
            let n = layer(e, *id)?;
            if let Some(field) = self.misfit(n) {
                return Err(EditError::invalid(format!(
                    "\"{field}\" does not fit layer {} \"{}\", which is of the kind {}.",
                    id.0,
                    n.name,
                    super::read::kind(&n.kind)
                )));
            }
        }
        e.edit_nodes(ids, |n| self.write(n))?;
        for id in ids {
            if let Some(text) = &self.raw.text {
                e.set_text(*id, text)?;
            }
            if let Some(name) = &self.raw.name {
                e.rename(*id, name)?;
            }
        }
        if self.placement() != Placement::default() {
            e.place(ids, self.placement())?;
        }
        Ok(())
    }
}

/// Puts `new` where the first of the old ones was, or at the end. A layer has at most one of each.
fn replace_effect(effects: &mut Vec<Effect>, old: impl Fn(&Effect) -> bool, new: Option<Effect>) {
    let at = effects.iter().position(&old).unwrap_or(effects.len());
    effects.retain(|e| !old(e));
    if let Some(new) = new {
        effects.insert(at, new);
    }
}

fn set<T: Clone>(slot: &mut T, value: &Option<T>) {
    if let Some(v) = value {
        *slot = v.clone();
    }
}

fn constraint(name: &str) -> Constraint {
    match name {
        "right" | "bottom" => Constraint::Max,
        "center" => Constraint::Center,
        "stretch" => Constraint::Stretch,
        "scale" => Constraint::Scale,
        _ => Constraint::Min,
    }
}

fn layer(e: &Editor, id: NodeId) -> EditResult<&Node> {
    let n = e.node(id)?;
    if matches!(n.kind, NodeKind::Page { .. }) {
        return Err(EditError::invalid(format!("{} is a page, not a layer.", id.0)));
    }
    Ok(n)
}

/// Carries out one operation as one undo step. When it fails nothing changes.
pub fn apply(editor: &mut Editor, op: &Operation) -> EditResult<Applied> {
    apply_after(editor, op, &Results::new())
}

/// Like [`apply`], for an operation that may refer to the results of earlier ones.
pub fn apply_after(editor: &mut Editor, op: &Operation, earlier: &Results) -> EditResult<Applied> {
    let find = Finder(earlier);
    editor.one_step(|e| match &op.0 {
        Op::Add(add) => add.apply(e, &find),
        Op::Update { ids, props } => {
            let ids = find.many(e, ids)?;
            props.apply(e, &ids)?;
            Ok(Applied::of(ids))
        }
        Op::Arrange(a) => a.apply(e, &find),
        Op::Style(s) => s.apply(e, &find),
        Op::Entries(args, files) => super::site_data::read(e, args, &find, files),
        Op::Extra(extra, args) => (extra.apply)(e, args, &find),
        Op::Pages(p) => p.apply(e, &find),
    })
}

pub(super) struct Finder<'a>(pub(super) &'a Results);

impl Finder<'_> {
    pub(super) fn result(&self, name: &str) -> EditResult<&Applied> {
        let earlier =
            name.strip_prefix('$').ok_or_else(|| EditError::invalid(format!("\"{name}\" is not a layer id. Use a number, or \"$name\" in a batch.")))?;
        self.0.get(earlier).ok_or_else(|| EditError::invalid(format!("No earlier step is called \"{name}\".")))
    }

    fn many(&self, e: &Editor, targets: &[Target]) -> EditResult<Vec<NodeId>> {
        let mut out: Vec<NodeId> = Vec::new();
        for t in targets {
            let ids = match t {
                Target::Id(id) => vec![NodeId(*id)],
                Target::Ref(name) => self.result(name)?.ids.clone(),
            };
            for id in ids {
                layer(e, id)?;
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        Ok(out)
    }

    /// One layer or page.
    fn one(&self, e: &Editor, target: &Option<Target>) -> EditResult<NodeId> {
        let id = match target {
            Some(Target::Id(id)) => NodeId(*id),
            Some(Target::Ref(name)) => match self.result(name)?.ids.as_slice() {
                [id] => *id,
                ids => return Err(EditError::invalid(format!("\"{name}\" stands for {} layers, and this needs one.", ids.len()))),
            },
            None => e.page(),
        };
        e.node(id).map(|n| n.id)
    }

    /// The layers in `ids` of the arguments.
    pub(super) fn layers(&self, e: &Editor, args: &Value) -> EditResult<Vec<NodeId>> {
        let targets: Vec<Target> = Vec::deserialize(&args["ids"]).map_err(|e| EditError::invalid(format!("\"ids\" cannot be read: {e}.")))?;
        self.many(e, &targets)
    }

    pub(super) fn node_of(&self, e: &Editor, value: &Value) -> EditResult<NodeId> {
        let target = Option::deserialize(value).map_err(|e| EditError::invalid(format!("That is not a layer: {e}.")))?;
        self.one(e, &target)
    }

    /// The layer or page in a field of the arguments. The page that shows if it is left out.
    pub(super) fn node_in(&self, e: &Editor, args: &Value, key: &str) -> EditResult<NodeId> {
        self.node_of(e, &args[key])
    }

    /// The same for a page, which can be given by name.
    pub(super) fn page_in(&self, e: &Editor, args: &Value, key: &str) -> EditResult<NodeId> {
        match args[key].as_str() {
            Some(name) if !name.starts_with('$') => super::read::page_named(&e.doc, name),
            _ => self.node_in(e, args, key),
        }
    }

    fn page(&self, e: &Editor, target: &Option<Target>) -> EditResult<NodeId> {
        match target {
            Some(Target::Ref(name)) if !name.starts_with('$') => super::read::page_named(&e.doc, name),
            other => self.one(e, other),
        }
    }
}

impl Add {
    fn apply(&self, e: &mut Editor, find: &Finder) -> EditResult<Applied> {
        let parent = find.one(e, &self.parent)?;
        let mut notes = Vec::new();
        let id = match &self.what {
            What::Shape(kind) => e.insert(new_node(kind), parent, self.index)?,
            What::Path(node) => e.insert(Node::clone(node), parent, self.index)?,
            What::Image(bytes) => e.insert_image(bytes.clone(), "", parent, Vec2::ZERO)?,
            What::Svg(svg) => {
                let made = e.import_svg_with_notes(svg, "", parent, Vec2::ZERO)?;
                notes = made.1;
                made.0
            }
        };
        if matches!(self.what, What::Image(_) | What::Svg(_)) {
            e.place(&[id], Placement { x: Some(0.), y: Some(0.), ..Default::default() })?;
            if let Some(index) = self.index {
                e.move_to(&[id], parent, index)?;
            }
        }
        self.props.apply(e, &[id])?;
        Ok(Applied { notes, ..Applied::of(vec![id]) })
    }
}

fn new_node(kind: &NodeKind) -> Node {
    let area = Rect::new(0., 0., DEFAULT_SIZE, DEFAULT_SIZE);
    let plain = match kind {
        NodeKind::Frame(_) => Node::frame(NodeId(0), area),
        NodeKind::Text(_) => Node::new(NodeId(0), kind.clone()),
        NodeKind::Line => {
            let mut n = Node::new(NodeId(0), NodeKind::Line);
            n.size = Vec2::new(DEFAULT_SIZE, 0.);
            path::draw_stroke(&mut n);
            n
        }
        _ => Node::rectangle(NodeId(0), area),
    };
    Node { name: kind.default_name().into(), kind: kind.clone(), ..plain }
}

impl Arrange {
    fn apply(&self, e: &mut Editor, find: &Finder) -> EditResult<Applied> {
        let ids = find.many(e, &self.ids)?;
        let text = |v: &Option<String>| v.clone().unwrap_or_default();
        let made = match self.action.as_str() {
            "align" => {
                e.align(
                    &ids,
                    match text(&self.edge).as_str() {
                        "left" => Align::Left,
                        "center" => Align::CenterX,
                        "right" => Align::Right,
                        "top" => Align::Top,
                        "middle" => Align::CenterY,
                        _ => Align::Bottom,
                    },
                )?;
                ids
            }
            "distribute" => {
                e.distribute(&ids, if text(&self.axis) == "vertical" { Axis::Vertical } else { Axis::Horizontal })?;
                ids
            }
            "group" => vec![e.group(&ids)?],
            "frame" => vec![e.frame_around(&ids)?],
            "section" => vec![e.section_around(&ids)?],
            "ungroup" => e.ungroup(&ids)?,
            "order" => {
                e.reorder(
                    &ids,
                    match text(&self.to).as_str() {
                        "front" => ZMove::Front,
                        "back" => ZMove::Back,
                        "forward" => ZMove::Forward,
                        _ => ZMove::Backward,
                    },
                )?;
                ids
            }
            "move" => {
                let parent = find.one(e, &self.parent)?;
                e.move_to(&ids, parent, self.index.unwrap_or(usize::MAX))?;
                ids
            }
            "duplicate" => e.duplicate(&ids, Vec2::new(self.dx.unwrap_or(0.), self.dy.unwrap_or(0.)))?,
            "delete" => {
                e.delete(&ids)?;
                Vec::new()
            }
            "auto_layout" => {
                ids.iter().try_for_each(|id| self.set_layout(e, *id))?;
                self.set_sizes(e, &ids)?;
                ids
            }
            _ => {
                self.set_sizes(e, &ids)?;
                ids
            }
        };
        Ok(Applied::of(made))
    }

    fn set_layout(&self, e: &mut Editor, id: NodeId) -> EditResult {
        if self.direction.as_deref() == Some("none") {
            return e.set_auto_layout(id, None);
        }
        let size = e.node(id)?.size;
        let current = |e: &Editor| e.node(id).map(|n| n.kind.frame_props().and_then(|f| f.auto_layout));
        if current(e)?.is_none() {
            e.set_auto_layout(id, Some(AutoLayout::default()))?;
        }
        let mut al = current(e)?.unwrap_or_default();
        let direction = match self.direction.as_deref() {
            Some("vertical") => LayoutDirection::Vertical,
            Some(_) => LayoutDirection::Horizontal,
            None => al.direction,
        };
        if direction != al.direction {
            al.direction = direction;
            std::mem::swap(&mut al.primary_sizing, &mut al.counter_sizing);
        }
        set(&mut al.item_spacing, &self.gap);
        set(&mut al.counter_spacing, &self.row_gap.or(self.gap));
        set(&mut al.wrap, &self.wrap);
        set(&mut al.reverse_z, &self.first_on_top);
        let number = |v: &Value| v.as_f64().unwrap_or_default() as f32;
        match &self.padding {
            Some(Value::Array(sides)) => al.padding = std::array::from_fn(|i| sides.get(i).map_or(0., number)),
            Some(all) => al.padding = [number(all); 4],
            None => {}
        }
        let place = |name: &String| match name.as_str() {
            "center" => LayoutAlign::Center,
            "end" => LayoutAlign::End,
            "baseline" => LayoutAlign::Baseline,
            "space_between" => LayoutAlign::SpaceBetween,
            _ => LayoutAlign::Start,
        };
        set(&mut al.counter_align, &self.align.as_ref().map(place));
        set(&mut al.primary_align, &self.justify.as_ref().map(place));
        for (sizing, across) in [(&self.width, true), (&self.height, false)] {
            let Some(sizing) = sizing else { continue };
            let side = if (al.direction == LayoutDirection::Horizontal) == across { &mut al.primary_sizing } else { &mut al.counter_sizing };
            *side = if sizing == "hug" { Sizing::Hug } else { Sizing::Fixed };
        }
        e.set_auto_layout(id, Some(al))?;
        // The first layout may have made the frame as large as its content.
        let fixed = |s: &Option<String>, v: f32| s.as_deref().filter(|s| *s == "fixed").map(|_| v);
        let (w, h) = (fixed(&self.width, size.x), fixed(&self.height, size.y));
        let flows = (w.is_some() || h.is_some()).then_some(Placement { w, h, ..Default::default() });
        flows.map_or(Ok(()), |to| e.place(&[id], to).map(|_| ()))
    }

    fn set_sizes(&self, e: &mut Editor, ids: &[NodeId]) -> EditResult {
        let sizing = |s: &String| match s.as_str() {
            "hug" => Sizing::Hug,
            "fill" => Sizing::Fill,
            _ => Sizing::Fixed,
        };
        e.set_sizing(ids, self.width.as_ref().map(sizing), self.height.as_ref().map(sizing))
    }
}

impl Style {
    fn apply(&self, e: &mut Editor, find: &Finder) -> EditResult<Applied> {
        if self.action == "create" {
            let property = match self.property.as_deref() {
                Some("stroke") => StyleProperty::Stroke,
                Some("text") => StyleProperty::Text,
                Some("effect") => StyleProperty::Effect,
                _ => StyleProperty::Fill,
            };
            let id = find.one(e, &self.id)?;
            let key = e.create_style(self.name.as_deref().unwrap_or_default(), property, id)?;
            return Ok(Applied { key: Some(("style", key)), ..Applied::of(vec![id]) });
        }
        let ids = find.many(e, self.ids.as_deref().unwrap_or_default())?;
        let wanted = self.style.as_deref().unwrap_or_default();
        let key = if wanted.starts_with('$') && !e.doc.styles.contains_key(wanted) {
            match &find.result(wanted)?.key {
                Some(("style", key)) => key.clone(),
                _ => return Err(EditError::invalid(format!("The step \"{wanted}\" did not make a style."))),
            }
        } else {
            style_key(e, wanted)?
        };
        e.apply_style(&ids, &key)?;
        Ok(Applied { key: Some(("style", key)), ..Applied::of(ids) })
    }
}

fn style_key(e: &Editor, wanted: &str) -> EditResult<String> {
    let styles = e.styles();
    if let Some(s) = styles.iter().find(|s| s.key == wanted) {
        return Ok(s.key.clone());
    }
    let mut named = styles.iter().filter(|s| s.name == wanted);
    match (named.next(), named.next()) {
        (Some(s), None) => Ok(s.key.clone()),
        (None, _) => Err(EditError::invalid(format!("There is no style \"{wanted}\"."))),
        _ => Err(EditError::invalid(format!("Several styles are called \"{wanted}\". Use the key of one."))),
    }
}

impl Pages {
    fn apply(&self, e: &mut Editor, find: &Finder) -> EditResult<Applied> {
        let shown = e.page();
        let page = if self.action == "add" { e.add_page(self.name.as_deref())? } else { find.page(e, &self.page)? };
        let color = self.background.as_deref().and_then(|c| look::color(c, "background").ok());
        match self.action.as_str() {
            "rename" => {
                page_only(e, page)?;
                e.rename(page, self.name.as_deref().unwrap_or_default())?;
            }
            "remove" => {
                e.remove_page(page)?;
                return Ok(Applied::default());
            }
            "move" => e.move_page(page, self.index.unwrap_or(0))?,
            _ => color.map_or(Ok(()), |c: Color| e.set_page_background(page, c))?,
        }
        if self.action == "add" {
            e.set_page(shown)?;
        }
        Ok(Applied::of(vec![page]))
    }
}

pub(super) fn page_only(e: &Editor, id: NodeId) -> EditResult {
    if e.doc.pages.contains(&id) { Ok(()) } else { Err(EditError::invalid(format!("Layer {} is not a page.", id.0))) }
}
