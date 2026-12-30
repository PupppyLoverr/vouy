//! What agents see of a document.

use serde_json::{Map, Value, json};
use vds_doc::{
    Constraint, Document, LayoutAlign, LayoutDirection, Node, NodeId, NodeKind, Path, PathCmd, Sizing, StrokeAlign, TextAlignH, TextAutoResize, TextDirection,
    TextProps, Vec2,
};

use super::look::{self, number};
use crate::editor::{EditError, EditResult, Editor};

/// Layer kinds by the names that `design_read` filters by.
pub const KINDS: [&str; 16] = [
    "frame",
    "group",
    "section",
    "rectangle",
    "ellipse",
    "line",
    "polygon",
    "star",
    "path",
    "text",
    "boolean",
    "component",
    "component_set",
    "instance",
    "arrow",
    "other",
];
const SHORT_TEXT: usize = 120;
const MAX_PATH_TEXT: usize = 20_000;

pub fn kind(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Page { .. } => "page",
        NodeKind::Frame(_) => "frame",
        NodeKind::Group => "group",
        NodeKind::Section => "section",
        NodeKind::Rectangle => "rectangle",
        NodeKind::Ellipse(_) => "ellipse",
        NodeKind::Line => "line",
        NodeKind::Polygon { .. } => "polygon",
        NodeKind::Star { .. } => "star",
        NodeKind::Vector { .. } => "path",
        NodeKind::Text(_) => "text",
        NodeKind::BooleanOp(_) => "boolean",
        NodeKind::Component(_) => "component",
        NodeKind::ComponentSet(_) => "component_set",
        NodeKind::Instance { .. } => "instance",
        NodeKind::Connector(_) => "arrow",
        _ => "other",
    }
}

/// The page called `name`, or the one with that id.
pub fn page_named(doc: &Document, name: &str) -> EditResult<NodeId> {
    let mut found = doc.pages.iter().copied().filter(|p| doc.get(*p).is_some_and(|n| n.name == name));
    match (found.next(), found.next()) {
        (Some(page), None) => Ok(page),
        (None, _) => Err(EditError::invalid(format!("There is no page \"{name}\"."))),
        _ => Err(EditError::invalid(format!("Several pages are called \"{name}\". Use the id of one."))),
    }
}

pub fn pages(doc: &Document) -> Value {
    let page = |id: &NodeId| {
        let n = doc.get(*id)?;
        let background = match &n.kind {
            NodeKind::Page { background } => look::show_paints(&[vds_doc::Paint::solid(*background)]),
            _ => Value::Null,
        };
        let mut layers = 0;
        doc.walk(*id, |_, _| layers += 1);
        Some(json!({"id": id.0, "name": n.name, "background": background, "layers": layers - 1}))
    };
    doc.pages.iter().filter_map(page).collect()
}

/// One line of the outline.
pub fn row(e: &Editor, id: NodeId) -> Option<Map<String, Value>> {
    let n = e.doc.get(id)?;
    let mut out = Map::new();
    let mut put = |key: &str, v: Value| out.insert(key.into(), v);
    put("id", json!(id.0));
    put("kind", json!(kind(&n.kind)));
    put("name", json!(n.name));
    put("parent", json!(n.parent.map(|p| p.0)));
    if let Ok(p) = e.position_of(id) {
        for (key, v) in [("x", p.x), ("y", p.y), ("w", p.w), ("h", p.h), ("rotation", p.rotation.filter(|r| *r != 0.))] {
            if let Some(v) = v {
                put(key, number(v));
            }
        }
    }
    if !n.children.is_empty() {
        put("children", json!(n.children.len()));
    }
    if let Some(t) = n.kind.any_text() {
        let mut text: String = t.content.chars().take(SHORT_TEXT).collect();
        if text.len() < t.content.len() {
            text.push_str("...");
        }
        put("text", json!(text));
    }
    if !n.visible {
        put("visible", json!(false));
    }
    if n.locked {
        put("locked", json!(true));
    }
    if let Some(c) = vds_doc::instance_component(n) {
        put("component", json!(c.0));
    }
    Some(out)
}

pub struct Filter {
    pub kind: Option<String>,
    /// Lower case.
    pub name: Option<String>,
    pub text: Option<String>,
    pub depth: usize,
}

impl Filter {
    fn takes(&self, n: &Node) -> bool {
        let holds = |text: &str, part: &Option<String>| part.as_ref().is_none_or(|p| text.to_lowercase().contains(p.as_str()));
        self.kind.as_ref().is_none_or(|k| k == kind(&n.kind))
            && holds(&n.name, &self.name)
            && (self.text.is_none() || n.kind.any_text().is_some_and(|t| holds(&t.content, &self.text)))
    }
}

/// The layers under `root`, parents first and back to front, with their depth below it.
pub fn outline(doc: &Document, root: NodeId, filter: &Filter) -> Vec<(NodeId, usize)> {
    let mut out = Vec::new();
    let mut open: Vec<(NodeId, usize)> = Vec::new();
    let children = |id: NodeId| doc.get(id).into_iter().flat_map(|n| n.children.iter().rev().copied());
    open.extend(children(root).map(|c| (c, 1)));
    while let Some((id, depth)) = open.pop() {
        if doc.get(id).is_some_and(|n| filter.takes(n)) {
            out.push((id, depth));
        }
        if depth < filter.depth {
            open.extend(children(id).map(|c| (c, depth + 1)));
        }
    }
    out
}

/// Everything about one layer, in the words that `design_add` and `design_update` take.
pub fn details(e: &Editor, id: NodeId) -> EditResult<Value> {
    let n = e.node(id)?;
    let mut out = row(e, id).unwrap_or_default();
    let mut put = |key: &str, v: Value| out.insert(key.into(), v);
    put("page", json!(e.doc.page_of(id).map(|p| p.0)));
    if let NodeKind::Page { background } = &n.kind {
        put("background", look::show_paints(&[vds_doc::Paint::solid(*background)]));
        return Ok(Value::Object(out));
    }
    if let Some(b) = e.bounds(id) {
        put("on_page", json!({"x": number(b.x), "y": number(b.y), "w": number(b.w), "h": number(b.h)}));
    }
    put("children", json!(n.children.iter().map(|c| c.0).collect::<Vec<_>>()));
    put("visible", json!(n.visible));
    put("locked", json!(n.locked));
    put("opacity", number(n.opacity));
    if !matches!(n.blend, vds_doc::BlendMode::Normal | vds_doc::BlendMode::PassThrough) {
        put("blend", json!(n.blend));
    }
    if !matches!(n.kind, NodeKind::Text(_) | NodeKind::Group | NodeKind::Line) {
        put("fill", look::show_paints(&n.fills));
    }
    if n.stroke.paints.iter().any(|p| p.visible) {
        put("stroke", look::show_paints(&n.stroke.paints));
        put("stroke_width", number(n.stroke.weight));
        put(
            "stroke_align",
            json!(match n.stroke.align {
                StrokeAlign::Inside => "inside",
                StrokeAlign::Center => "center",
                StrokeAlign::Outside => "outside",
            }),
        );
    }
    let radii = n.corner_radii;
    if radii == [radii[0]; 4] {
        if radii[0] != 0. {
            put("corner_radius", number(radii[0]));
        }
    } else {
        put("corner_radius", json!(radii.map(number)));
    }
    put("constraints", json!({"horizontal": pin(n.constraints.horizontal, ["left", "right"]), "vertical": pin(n.constraints.vertical, ["top", "bottom"])}));
    if !n.style_refs.is_empty() {
        let links: Map<String, Value> = n.style_refs.iter().map(|(slot, key)| (slot.clone(), json!(e.doc.style_name(key)))).collect();
        put("styles", Value::Object(links));
    }
    if let Some(f) = n.kind.frame_props() {
        put("clip", json!(f.clips_content));
        if let Some(al) = &f.auto_layout {
            put(
                "auto_layout",
                json!({
                    "direction": if al.direction == LayoutDirection::Horizontal { "horizontal" } else { "vertical" },
                    "gap": number(al.item_spacing), "row_gap": number(al.counter_spacing), "wrap": al.wrap, "first_on_top": al.reverse_z, "padding": al.padding.map(number),
                    "align": place(al.counter_align), "justify": place(al.primary_align)
                }),
            );
        }
    }
    let parent = n.parent.and_then(|p| e.doc.get(p)).and_then(|p| p.kind.frame_props()).and_then(|f| f.auto_layout);
    if parent.is_some() || n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()) {
        put("sizing", json!({"width": sizing(n, true), "height": sizing(n, false)}));
    }
    match &n.kind {
        NodeKind::Text(t) => show_text(t, &mut out),
        NodeKind::Polygon { count } => {
            out.insert("points".into(), json!(count));
        }
        NodeKind::Star { count, inner_ratio } => {
            out.insert("points".into(), json!(count));
            out.insert("inner_ratio".into(), number(*inner_ratio));
        }
        NodeKind::BooleanOp(op) => {
            out.insert("operation".into(), json!(format!("{op:?}").to_lowercase()));
        }
        NodeKind::Vector { paths, .. } => {
            let d = path_text(paths, Vec2::new(n.transform.tx, n.transform.ty));
            let long = d.len() > MAX_PATH_TEXT;
            out.insert(if long { "d_length" } else { "d" }.into(), if long { json!(d.len()) } else { json!(d) });
        }
        _ => {}
    }
    look::show_effects(&n.effects, &mut out);
    super::extra::details(e, id, &mut out);
    Ok(Value::Object(out))
}

fn show_text(t: &TextProps, out: &mut Map<String, Value>) {
    let s = &t.style;
    let align = match s.align_h {
        TextAlignH::Left => "left",
        TextAlignH::Center => "center",
        TextAlignH::Right => "right",
        TextAlignH::Justified => "justify",
    };
    let direction = match t.direction {
        TextDirection::Auto => "auto",
        TextDirection::Ltr => "ltr",
        TextDirection::Rtl => "rtl",
    };
    let fields = [
        ("text", json!(t.content)),
        ("fill", look::show_paints(&s.fills)),
        ("font_family", json!(s.font_family)),
        ("font_size", number(s.font_size)),
        ("font_weight", json!(s.font_weight)),
        ("italic", json!(s.italic)),
        ("line_height", look::show_line_height(s.line_height)),
        ("letter_spacing", number(s.letter_spacing)),
        ("paragraph_spacing", number(s.paragraph_spacing)),
        ("text_align", json!(align)),
        ("text_direction", json!(direction)),
    ];
    out.extend(fields.map(|(k, v)| (k.to_string(), v)));
    if !t.runs.is_empty() {
        out.insert("styled_parts".into(), json!(t.runs.len()));
    }
}

fn pin(c: Constraint, [min, max]: [&'static str; 2]) -> &'static str {
    match c {
        Constraint::Min => min,
        Constraint::Max => max,
        Constraint::Center => "center",
        Constraint::Stretch => "stretch",
        Constraint::Scale => "scale",
    }
}

fn place(a: LayoutAlign) -> &'static str {
    match a {
        LayoutAlign::Start => "start",
        LayoutAlign::Center => "center",
        LayoutAlign::End => "end",
        LayoutAlign::SpaceBetween => "space_between",
        LayoutAlign::Baseline => "baseline",
    }
}

fn sizing(n: &Node, across: bool) -> &'static str {
    let own = if across { n.layout_child.horizontal } else { n.layout_child.vertical };
    let hugs = match (&n.kind, n.kind.frame_props().and_then(|f| f.auto_layout)) {
        (_, Some(al)) => (if (al.direction == LayoutDirection::Horizontal) == across { al.primary_sizing } else { al.counter_sizing }) == Sizing::Hug,
        (NodeKind::Text(t), None) => t.auto_resize == TextAutoResize::WidthAndHeight || (!across && t.auto_resize == TextAutoResize::Height),
        _ => false,
    };
    match own {
        Sizing::Fill => "fill",
        _ if hugs => "hug",
        _ => "fixed",
    }
}

/// SVG path data, moved by `by`.
fn path_text(paths: &[Path], by: Vec2) -> String {
    let p = |v: &Vec2| format!("{} {}", number(v.x + by.x), number(v.y + by.y));
    let command = |c: &PathCmd| match c {
        PathCmd::MoveTo(a) => format!("M{}", p(a)),
        PathCmd::LineTo(a) => format!("L{}", p(a)),
        PathCmd::QuadTo(a, b) => format!("Q{} {}", p(a), p(b)),
        PathCmd::CubicTo(a, b, c) => format!("C{} {} {}", p(a), p(b), p(c)),
        PathCmd::Close => "Z".into(),
    };
    paths.iter().flat_map(|p| &p.cmds).map(command).collect::<Vec<_>>().join(" ")
}
