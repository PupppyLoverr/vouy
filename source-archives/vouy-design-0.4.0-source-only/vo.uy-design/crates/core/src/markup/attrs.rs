//! What each attribute does to a layer, and what a layer has as attributes.

use vds_doc::{
    AutoLayout, BlendMode, Constraint, Document, Effect, FrameProps, LayoutAlign, LayoutDirection, LineHeight, MAX_BLUR, Node, NodeId, NodeKind, OverrideField,
    Paint, Path, Sizing, StrokeAlign, StrokeCap, StrokeJoin, TextAlignH, TextAlignV, TextAutoResize, TextCase, TextDecoration, TextProps, TextStyle,
    VariableKind, Vec2,
};

use super::values::{self, Names, Read, flag, number, range, show_number, split};
use super::{hint, icons};

/// The tags, first those that hold others.
pub const TAGS: [&str; 18] = [
    "frame",
    "row",
    "col",
    "component",
    "set",
    "group",
    "section",
    "boolean",
    "instance",
    "text",
    "rect",
    "ellipse",
    "line",
    "path",
    "polygon",
    "star",
    "icon",
    "other",
];

const COMMON: [&str; 26] = [
    "id",
    "name",
    "x",
    "y",
    "w",
    "h",
    "min-w",
    "max-w",
    "min-h",
    "max-h",
    "grow",
    "absolute",
    "pin",
    "rotate",
    "opacity",
    "blend",
    "hidden",
    "locked",
    "mask",
    "mode",
    "shadow",
    "blur",
    "to",
    "prop-visible",
    "remove",
    "more",
];
const BOX: [&str; 11] = ["fill", "radius", "smooth", "border", "dash", "clip", "glass", "backdrop", "cap", "join", "border-align"];
const FLOW: [&str; 14] = ["gap", "row-gap", "p", "px", "py", "pt", "pr", "pb", "pl", "align", "justify", "wrap", "dir", "cols"];
const TEXT: [&str; 14] =
    ["font", "size", "weight", "italic", "leading", "tracking", "align", "valign", "case", "underline", "strike", "lines", "color", "prop"];
const SHAPE: [&str; 7] = ["fill", "border", "dash", "glass", "backdrop", "cap", "join"];

/// The attributes that a tag takes.
pub fn known(tag: &str) -> Vec<&'static str> {
    let own: &[&[&str]] = match tag {
        "row" | "col" | "component" | "set" => &[&BOX, &FLOW],
        "frame" => &[&BOX],
        "text" => &[&TEXT],
        "rect" => &[&SHAPE, &["radius", "smooth"]],
        "section" => &[&SHAPE, &["radius"]],
        "ellipse" => &[&SHAPE, &["arc"]],
        "polygon" => &[&SHAPE, &["points", "radius"]],
        "star" => &[&SHAPE, &["points", "inner", "radius"]],
        "path" => &[&SHAPE, &["d"]],
        "line" | "icon" => &[&["color", "stroke", "dash", "cap", "join"]],
        "boolean" => &[&SHAPE, &["op"]],
        "instance" => &[&["of"]],
        "other" => &[&["kind"]],
        "svg" => &[&["src"]],
        _ => &[],
    };
    COMMON.iter().chain(own.iter().copied().flatten()).copied().collect()
}

/// Other names that people and models write for an attribute.
const ALIASES: [(&str, &str); 52] = [
    ("width", "w"),
    ("height", "h"),
    ("left", "x"),
    ("top", "y"),
    ("minw", "min-w"),
    ("maxw", "max-w"),
    ("minh", "min-h"),
    ("maxh", "max-h"),
    ("min-width", "min-w"),
    ("max-width", "max-w"),
    ("min-height", "min-h"),
    ("max-height", "max-h"),
    ("padding", "p"),
    ("padding-x", "px"),
    ("padding-y", "py"),
    ("padding-top", "pt"),
    ("padding-right", "pr"),
    ("padding-bottom", "pb"),
    ("padding-left", "pl"),
    ("spacing", "gap"),
    ("gap-y", "row-gap"),
    ("bg", "fill"),
    ("background", "fill"),
    ("rounded", "radius"),
    ("corner-radius", "radius"),
    ("border-radius", "radius"),
    ("corner", "radius"),
    ("rotation", "rotate"),
    ("items", "align"),
    ("align-items", "align"),
    ("justify-content", "justify"),
    ("text-align", "align"),
    ("font-family", "font"),
    ("font-size", "size"),
    ("font-weight", "weight"),
    ("line-height", "leading"),
    ("letter-spacing", "tracking"),
    ("max-lines", "lines"),
    ("truncate", "lines"),
    ("text-transform", "case"),
    ("backdrop-blur", "backdrop"),
    ("background-blur", "backdrop"),
    ("box-shadow", "shadow"),
    ("overflow", "clip"),
    ("direction", "dir"),
    ("href", "to"),
    ("link", "to"),
    ("flex", "grow"),
    ("position", "absolute"),
    ("title", "name"),
    ("alt", "name"),
    ("smoothing", "smooth"),
];

/// The name that the rest of the code knows an attribute by.
pub fn canonical(tag: &str, name: &str) -> String {
    let name = ALIASES.iter().find(|(a, _)| *a == name).map_or(name, |(_, n)| n);
    match (tag, name) {
        ("text", "fill") => "color",
        ("line" | "icon", "border" | "fill") => "color",
        ("line", "thickness") => "stroke",
        ("line" | "icon", "stroke-width" | "weight") => "stroke",
        ("rect" | "ellipse", "color") => "fill",
        (t, "stroke") if !matches!(t, "line" | "icon") => "border",
        _ => name,
    }
    .into()
}

pub fn unknown(tag: &str, name: &str) -> String {
    let known = known(tag);
    let why = match name {
        "class" | "style" | "classname" => " Write properties as attributes, like p=24 gap=12 radius=8.".to_string(),
        "gap" | "p" | "px" | "py" | "align" | "justify" if tag == "frame" => " A frame places its layers by x and y. Use row or col.".to_string(),
        "color" if known.contains(&"fill") => " Text does not take its color from the layers around it. Set color on <text>, or fill here.".to_string(),
        "size" => " Use w and h.".to_string(),
        _ => hint(name, known.iter().copied()),
    };
    format!("<{tag}> has no attribute \"{name}\".{why}")
}

/// The tag of a layer.
pub fn tag_of(n: &Node) -> &'static str {
    match &n.kind {
        NodeKind::Frame(f) => match f.auto_layout.map(|a| a.direction) {
            None => "frame",
            Some(LayoutDirection::Horizontal) => "row",
            Some(LayoutDirection::Vertical) => "col",
        },
        NodeKind::Component(_) => "component",
        NodeKind::ComponentSet(_) => "set",
        NodeKind::Instance { .. } => "instance",
        NodeKind::Group => "group",
        NodeKind::Section => "section",
        NodeKind::BooleanOp(_) => "boolean",
        NodeKind::Text(_) => "text",
        NodeKind::Rectangle => "rect",
        NodeKind::Ellipse(_) => "ellipse",
        NodeKind::Line => "line",
        NodeKind::Polygon { .. } => "polygon",
        NodeKind::Star { .. } => "star",
        NodeKind::Vector { .. } if icons::name_of(n).is_some() => "icon",
        NodeKind::Vector { .. } => "path",
        _ => "other",
    }
}

const DEFAULT_SIDE: f32 = 100.;

/// A new layer for a tag, as it is without attributes. Every value here is the default of [`default`].
pub fn fresh(tag: &str) -> Option<Node> {
    let frame = |direction| {
        let hug = AutoLayout { direction, primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, ..Default::default() };
        FrameProps { auto_layout: Some(hug), ..Default::default() }
    };
    let kind = match tag {
        "frame" => NodeKind::Frame(FrameProps::default()),
        "row" => NodeKind::Frame(frame(LayoutDirection::Horizontal)),
        "col" => NodeKind::Frame(frame(LayoutDirection::Vertical)),
        "component" => NodeKind::Component(frame(LayoutDirection::Horizontal)),
        "group" => NodeKind::Group,
        "section" => NodeKind::Section,
        "boolean" => NodeKind::BooleanOp(vds_doc::BooleanOp::Union),
        "text" => NodeKind::Text(TextProps {
            style: TextStyle { font_size: 16., ..Default::default() },
            auto_resize: TextAutoResize::WidthAndHeight,
            ..Default::default()
        }),
        "rect" => NodeKind::Rectangle,
        "ellipse" => NodeKind::Ellipse(Default::default()),
        "line" => NodeKind::Line,
        "path" | "icon" => NodeKind::Vector { paths: Vec::new(), network: None },
        "polygon" => NodeKind::Polygon { count: 3 },
        "star" => NodeKind::Star { count: 5, inner_ratio: 0.382 },
        _ => return None,
    };
    let mut n = Node::new(NodeId(0), kind);
    n.size = Vec2::new(DEFAULT_SIDE, if tag == "line" { 0. } else { DEFAULT_SIDE });
    if matches!(tag, "line" | "path" | "icon") {
        n.stroke.align = StrokeAlign::Center;
    }
    if tag == "icon" {
        n.size = Vec2::new(24., 24.);
        n.stroke.weight = 1.6;
        n.stroke.cap = StrokeCap::Round;
        n.stroke.join = StrokeJoin::Round;
    }
    Some(n)
}

/// The value that an attribute has when it is left out, `None` when it is always written.
/// `top` is for layers that lie on the page, where frames are white and clip.
pub fn default(tag: &str, name: &str, top: bool) -> Option<&'static str> {
    let screen = top && matches!(tag, "frame" | "row" | "col");
    Some(match name {
        "fill" if screen => "#FFFFFF",
        "clip" if screen => "true",
        "fill" if matches!(tag, "rect" | "ellipse" | "polygon" | "star") => return None,
        "min-w" | "max-w" | "min-h" | "max-h" | "fill" | "border" | "shadow" | "glass" | "dash" | "case" | "lines" | "to" | "prop" | "prop-visible"
        | "mode" => "none",
        "cols" | "grow" | "rotate" | "blur" | "backdrop" | "gap" | "row-gap" | "p" | "radius" | "smooth" | "tracking" => "0",
        "absolute" | "hidden" | "locked" | "mask" | "clip" | "wrap" | "italic" | "underline" | "strike" => "false",
        "opacity" => "1",
        "blend" => "normal",
        "pin" => "left top",
        "align" if tag == "text" => "left",
        "align" | "justify" => "start",
        "dir" => "row",
        "font" => "Inter",
        "size" => "16",
        "weight" => "400",
        "leading" => "auto",
        "valign" => "top",
        "color" => "#000000",
        "stroke" if tag == "icon" => "1.6",
        "stroke" => "1",
        "cap" | "join" if tag == "icon" => "round",
        "cap" => "none",
        "join" => "miter",
        "arc" => "0 360 0",
        "op" => "union",
        _ => return None,
    })
}

const BLENDS: [(&str, BlendMode); 19] = [
    ("normal", BlendMode::PassThrough),
    ("isolate", BlendMode::Normal),
    ("darken", BlendMode::Darken),
    ("multiply", BlendMode::Multiply),
    ("color-burn", BlendMode::ColorBurn),
    ("linear-burn", BlendMode::LinearBurn),
    ("lighten", BlendMode::Lighten),
    ("screen", BlendMode::Screen),
    ("color-dodge", BlendMode::ColorDodge),
    ("linear-dodge", BlendMode::LinearDodge),
    ("overlay", BlendMode::Overlay),
    ("soft-light", BlendMode::SoftLight),
    ("hard-light", BlendMode::HardLight),
    ("difference", BlendMode::Difference),
    ("exclusion", BlendMode::Exclusion),
    ("hue", BlendMode::Hue),
    ("saturation", BlendMode::Saturation),
    ("color", BlendMode::Color),
    ("luminosity", BlendMode::Luminosity),
];
const PLACES: [(&str, LayoutAlign); 6] = [
    ("start", LayoutAlign::Start),
    ("center", LayoutAlign::Center),
    ("end", LayoutAlign::End),
    ("between", LayoutAlign::SpaceBetween),
    ("baseline", LayoutAlign::Baseline),
    ("space-between", LayoutAlign::SpaceBetween),
];
const CASES: [(&str, TextCase); 5] =
    [("none", TextCase::Original), ("upper", TextCase::Upper), ("lower", TextCase::Lower), ("title", TextCase::Title), ("small-caps", TextCase::SmallCaps)];
const CAPS: [(&str, StrokeCap); 3] = [("none", StrokeCap::None), ("round", StrokeCap::Round), ("square", StrokeCap::Square)];
const JOINS: [(&str, StrokeJoin); 3] = [("miter", StrokeJoin::Miter), ("bevel", StrokeJoin::Bevel), ("round", StrokeJoin::Round)];
const ALIGNS: [(&str, TextAlignH); 4] =
    [("left", TextAlignH::Left), ("center", TextAlignH::Center), ("right", TextAlignH::Right), ("justify", TextAlignH::Justified)];
const VALIGNS: [(&str, TextAlignV); 3] = [("top", TextAlignV::Top), ("center", TextAlignV::Center), ("bottom", TextAlignV::Bottom)];
const EDGES: [(&str, StrokeAlign); 3] = [("inside", StrokeAlign::Inside), ("center", StrokeAlign::Center), ("outside", StrokeAlign::Outside)];
const OPS: [(&str, vds_doc::BooleanOp); 4] = [
    ("union", vds_doc::BooleanOp::Union),
    ("subtract", vds_doc::BooleanOp::Subtract),
    ("intersect", vds_doc::BooleanOp::Intersect),
    ("exclude", vds_doc::BooleanOp::Exclude),
];

fn pick<T: Copy>(text: &str, options: &[(&str, T)]) -> Read<T> {
    options.iter().find(|(n, _)| *n == text).map(|(_, v)| *v).ok_or_else(|| {
        let names: Vec<&str> = options.iter().map(|(n, _)| *n).collect();
        format!("\"{text}\" is not one of {}", names.join(", "))
    })
}

fn show_pick<T: Copy + PartialEq>(value: T, options: &[(&'static str, T)]) -> String {
    options.iter().find(|(_, v)| *v == value).map_or("none", |(n, _)| n).into()
}

const PADDING: [&str; 4] = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
const CORNERS: [&str; 4] = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];

/// Sets one number, or ties its property to a variable.
fn numeric(n: &mut Node, text: &str, keys: &[&str], names: &Names, min: f32, max: f32, put: impl Fn(&mut Node, f32)) -> Read<()> {
    if text.starts_with('$') {
        let id = names.variable(text, VariableKind::Number)?;
        for key in keys {
            n.variables.bindings.insert((*key).into(), id.clone());
        }
        return Ok(());
    }
    let v = range(text, min, max)?;
    keys.iter().for_each(|k| {
        n.variables.bindings.remove(*k);
    });
    put(n, v);
    Ok(())
}

/// One to four values as in CSS, for the sides from the top or the corners from the top left.
fn four(text: &str) -> Read<[&str; 4]> {
    let v = split(text, ' ');
    Ok(match v[..] {
        [a] => [a; 4],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d] => [a, b, c, d],
        _ => return Err(format!("\"{text}\" must be one to four numbers")),
    })
}

fn show_four(v: [String; 4]) -> String {
    let [a, b, c, d] = &v;
    match (b == d, a == c) {
        (true, true) if a == b => a.clone(),
        (true, true) => format!("{a} {b}"),
        (true, false) => format!("{a} {b} {c}"),
        _ => v.join(" "),
    }
}

fn layout_mut(n: &mut Node) -> Read<&mut AutoLayout> {
    n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()).ok_or_else(|| "this layer has no auto layout. Use row or col".into())
}

pub fn style_mut(n: &mut Node) -> Read<&mut TextStyle> {
    match &mut n.kind {
        NodeKind::Text(t) => Ok(&mut t.style),
        _ => Err("only texts have this".into()),
    }
}

fn put_effect(n: &mut Node, same: impl Fn(&Effect) -> bool, new: Option<Effect>) {
    let old = |e: &Effect| e.visible() && same(e);
    let at = n.effects.iter().position(old).unwrap_or(n.effects.len());
    n.effects.retain(|e| !old(e));
    if let Some(e) = new {
        n.effects.insert(at.min(n.effects.len()), e);
    }
}

fn is_shadow(e: &Effect) -> bool {
    matches!(e, Effect::DropShadow { .. } | Effect::InnerShadow { .. })
}

fn fills_of(n: &Node) -> &[Paint] {
    match &n.kind {
        NodeKind::Text(t) => &t.style.fills,
        _ => &n.fills,
    }
}

fn shown_fills(n: &Node, names: &Names) -> Vec<(String, Paint)> {
    values::show_paints(fills_of(n), names, |i| n.variables.bindings.get(&format!("fills/{i}")).cloned())
}

fn shown_strokes(n: &Node, names: &Names) -> Vec<(String, Paint)> {
    values::show_paints(&n.stroke.paints, names, |i| n.variables.bindings.get(&format!("strokes/{i}")).cloned())
}

fn put_paints(n: &mut Node, list: &str, text: &str, names: &Names) -> Read<()> {
    let now = if list == "fills" { shown_fills(n, names) } else { shown_strokes(n, names) };
    let new = values::paints(text, names, &now)?;
    n.variables.bindings.retain(|k, _| !k.strip_prefix(list).is_some_and(|k| k.starts_with('/')));
    for (i, p) in new.iter().enumerate() {
        if let Some(id) = &p.variable {
            n.variables.bindings.insert(format!("{list}/{i}"), id.clone());
        }
    }
    let paints: Vec<Paint> = new.into_iter().map(|p| p.paint).collect();
    match &mut n.kind {
        _ if list == "strokes" => n.stroke.paints = paints,
        NodeKind::Text(t) => t.style.fills = paints,
        _ => n.fills = paints,
    }
    Ok(())
}

fn joined(shown: Vec<(String, Paint)>) -> String {
    if shown.is_empty() { "none".into() } else { shown.into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ") }
}

/// The edge that a stroke of this layer has when nothing says otherwise.
fn usual_edge(n: &Node) -> StrokeAlign {
    if matches!(n.kind, NodeKind::Vector { .. } | NodeKind::Line) { StrokeAlign::Center } else { StrokeAlign::Inside }
}

/// `1 $line`, `0 0 1 0 #EEEEEE outside`.
fn put_border(n: &mut Node, text: &str, names: &Names) -> Read<()> {
    if text == "none" || text == "0" {
        return put_paints(n, "strokes", "none", names);
    }
    let mut rest = text.trim();
    let mut widths = Vec::new();
    while let Some(word) = rest.split_whitespace().next()
        && let Ok(v) = range(word, 0., 1000.)
    {
        widths.push(v);
        rest = rest[word.len()..].trim_start();
    }
    let mut edge = usual_edge(n);
    if let Some((before, last)) = rest.rsplit_once(' ')
        && let Ok(e) = pick(last, &EDGES)
    {
        (rest, edge) = (before.trim(), e);
    }
    if rest.is_empty() {
        return Err(format!("\"{text}\" has no color. Write a border like \"1 #E5E5E5\""));
    }
    let rest = rest.strip_prefix("solid ").unwrap_or(rest);
    put_paints(n, "strokes", rest, names)?;
    n.stroke.align = edge;
    n.variables.bindings.remove("strokeWeight");
    match widths[..] {
        [] => n.stroke.weight = 1.,
        [w] => (n.stroke.weight, n.stroke.side_weights) = (w, None),
        [t, r, b, l] => (n.stroke.weight, n.stroke.side_weights) = (t.max(r).max(b).max(l), Some([t, r, b, l])),
        _ => return Err(format!("\"{text}\" needs one width, or four: top, right, bottom, left")),
    }
    Ok(())
}

fn show_border(n: &Node, names: &Names) -> String {
    if n.stroke.paints.is_empty() {
        return "none".into();
    }
    let width = match n.stroke.side_weights {
        Some(s) => s.map(show_number).join(" "),
        None => show_number(n.stroke.weight),
    };
    let edge = if n.stroke.align == usual_edge(n) { String::new() } else { format!(" {}", show_pick(n.stroke.align, &EDGES)) };
    format!("{width} {}{edge}", joined(shown_strokes(n, names)))
}

fn put_leading(s: &mut TextStyle, text: &str) -> Read<()> {
    s.line_height = match text {
        "auto" | "normal" => LineHeight::Auto,
        t if t.ends_with('%') => LineHeight::Percent(range(t.trim_end_matches('%'), 1., 1000.)?),
        t => {
            let v = range(t, 0., 10_000.)?;
            // As in CSS a small number is a share of the font size.
            if v <= 4. && !t.ends_with("px") { LineHeight::Percent(((v * 1e5).round() / 1e3).max(1.)) } else { LineHeight::Pixels(v) }
        }
    };
    Ok(())
}

fn show_leading(v: LineHeight) -> String {
    match v {
        LineHeight::Auto => "auto".into(),
        LineHeight::Pixels(v) if v <= 4. => format!("{}px", show_number(v)),
        LineHeight::Pixels(v) => show_number(v),
        LineHeight::Percent(v) => format!("{}%", show_number(v)),
    }
}

const WEIGHTS: [(&str, f32); 9] = [
    ("thin", 100.),
    ("light", 300.),
    ("regular", 400.),
    ("normal", 400.),
    ("medium", 500.),
    ("semibold", 600.),
    ("bold", 700.),
    ("extrabold", 800.),
    ("black", 900.),
];

fn weight(text: &str) -> &str {
    match WEIGHTS.iter().position(|(n, _)| *n == text) {
        Some(0) => "100",
        Some(1) => "300",
        Some(2 | 3) => "400",
        Some(4) => "500",
        Some(5) => "600",
        Some(6) => "700",
        Some(7) => "800",
        Some(_) => "900",
        None => text,
    }
}

/// Sets a property of a text style, for whole texts and for spans.
pub fn set_style(s: &mut TextStyle, name: &str, text: &str) -> Read<()> {
    let on = |t: &str| flag(Some(t));
    match name {
        "font" => {
            let family = text.split(',').next().unwrap_or_default().trim().trim_matches(['"', '\'']);
            if family.is_empty() || family.chars().count() > 200 {
                return Err("a font needs a name".into());
            }
            s.font_family = family.into();
        }
        "size" => s.font_size = range(text, 1., 2000.)?,
        "weight" => s.font_weight = range(weight(text), 100., 1000.)? as u16,
        "italic" => s.italic = on(text)?,
        "leading" => put_leading(s, text)?,
        "tracking" => {
            s.letter_spacing = match text.strip_suffix("em") {
                Some(em) => range(em, -2., 10.)? * s.font_size,
                None => range(text, -1000., 1000.)?,
            }
        }
        "align" => s.align_h = pick(text, &ALIGNS)?,
        "valign" => s.align_v = pick(text, &VALIGNS)?,
        "case" => s.case = pick(if text == "uppercase" { "upper" } else { text }, &CASES)?,
        "underline" | "strike" => {
            let kind = if name == "strike" { TextDecoration::Strikethrough } else { TextDecoration::Underline };
            s.decoration = match (on(text)?, s.decoration == kind) {
                (true, _) => kind,
                (false, true) => TextDecoration::None,
                (false, false) => s.decoration,
            };
        }
        _ => return Err(format!("texts have no \"{name}\"")),
    }
    Ok(())
}

/// What differs between two styles, as attributes of a span.
pub fn style_difference(base: &TextStyle, s: &TextStyle, names: &Names) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let mut put = |name, differs: bool, value: String| {
        if differs {
            out.push((name, value));
        }
    };
    put("font", s.font_family != base.font_family, s.font_family.clone());
    put("size", s.font_size != base.font_size, show_number(s.font_size));
    put("weight", s.font_weight != base.font_weight, s.font_weight.to_string());
    put("italic", s.italic != base.italic, s.italic.to_string());
    put("leading", s.line_height != base.line_height, show_leading(s.line_height));
    put("tracking", s.letter_spacing != base.letter_spacing, show_number(s.letter_spacing));
    put("case", s.case != base.case, show_pick(s.case, &CASES));
    let decoration = s.decoration != base.decoration;
    put("underline", decoration && (s.decoration == TextDecoration::Underline || base.decoration == TextDecoration::Underline), {
        (s.decoration == TextDecoration::Underline).to_string()
    });
    put("strike", decoration && (s.decoration == TextDecoration::Strikethrough || base.decoration == TextDecoration::Strikethrough), {
        (s.decoration == TextDecoration::Strikethrough).to_string()
    });
    let shown = |s: &TextStyle| joined(values::show_paints(&s.fills, names, |_| None));
    put("color", s.fills != base.fills, shown(s));
    out
}

/// Gives parts of a text the values of the whole that they had in common with it.
fn carry(old: &TextStyle, new: &TextStyle, part: &mut TextStyle) {
    macro_rules! follow {
        ($($field:ident),*) => {$(
            if part.$field == old.$field {
                part.$field = new.$field.clone();
            }
        )*};
    }
    follow!(font_family, font_size, font_weight, italic, line_height, letter_spacing, case, decoration, fills, features, paragraph_spacing);
    (part.align_h, part.align_v) = (new.align_h, new.align_v);
}

fn text_attribute(n: &mut Node, name: &str, text: &str, names: &Names) -> Read<()> {
    let keyed = match name {
        "size" => Some(("fontSize", 1., 2000.)),
        "weight" => Some(("fontWeight", 100., 1000.)),
        "leading" => Some(("lineHeight", 0., 10_000.)),
        "tracking" => Some(("letterSpacing", -1000., 1000.)),
        _ => None,
    };
    let old = style_mut(n)?.clone();
    match (name, keyed) {
        ("color", _) => put_paints(n, "fills", text, names)?,
        (_, Some((key, min, max))) if text.starts_with('$') => numeric(n, text, &[key], names, min, max, |_, _| {})?,
        _ => {
            if let Some((key, ..)) = keyed {
                n.variables.bindings.remove(key);
            }
            set_style(style_mut(n)?, name, text)?;
        }
    }
    if let NodeKind::Text(t) = &mut n.kind {
        let new = t.style.clone();
        t.runs.iter_mut().for_each(|r| carry(&old, &new, &mut r.style));
    }
    Ok(())
}

/// Carries out one attribute, other than those of [`BY_LAYOUT`] and [`LATER`].
pub fn set(n: &mut Node, name: &str, value: Option<&str>, names: &Names) -> Read<()> {
    let text = value.unwrap_or("true").trim();
    let on = || flag(value);
    if matches!(n.kind, NodeKind::Text(_)) && TEXT.contains(&name) && !matches!(name, "lines" | "prop") {
        return text_attribute(n, name, text, names);
    }
    match name {
        "name" => {
            let name = text.trim();
            if value.is_none() || name.is_empty() || name.chars().count() > 200 {
                return Err("a name has 1 to 200 characters".into());
            }
            n.name = name.into();
        }
        "opacity" => {
            if text.starts_with('$') {
                return numeric(n, text, &["opacity"], names, 0., 1., |_, _| {});
            }
            let v = match text.strip_suffix('%') {
                Some(p) => range(p, 0., 100.)? / 100.,
                None => range(text, 0., 1.).map_err(|e| format!("{e}. 0.5 is half"))?,
            };
            n.variables.bindings.remove("opacity");
            n.opacity = v;
        }
        "blend" => n.blend = pick(text, &BLENDS)?,
        "hidden" => {
            n.variables.bindings.remove("visible");
            n.visible = !on()?;
        }
        "locked" => n.locked = on()?,
        "mask" => n.is_mask = on()?,
        "smooth" => n.corner_smoothing = range(text, 0., 1.)?,
        "clip" => {
            let clip = if matches!(text, "hidden" | "scroll") {
                true
            } else if text == "visible" {
                false
            } else {
                on()?
            };
            n.kind.frame_props_mut().ok_or("only frames clip")?.clips_content = clip;
        }
        "min-w" | "max-w" | "min-h" | "max-h" => {
            let v = if text == "none" { None } else { Some(range(text, 0., 100_000.)?) };
            let c = &mut n.layout_child;
            *match name {
                "min-w" => &mut c.min_w,
                "max-w" => &mut c.max_w,
                "min-h" => &mut c.min_h,
                _ => &mut c.max_h,
            } = v;
        }
        "grow" => n.layout_child.grow = if value.is_none() { 1. } else { range(text, 0., 1000.)? },
        "pin" => {
            for word in text.split_whitespace() {
                let c = &mut n.constraints;
                match word {
                    "left" => c.horizontal = Constraint::Min,
                    "right" => c.horizontal = Constraint::Max,
                    "center" => c.horizontal = Constraint::Center,
                    "stretch" => c.horizontal = Constraint::Stretch,
                    "scale" => c.horizontal = Constraint::Scale,
                    "top" => c.vertical = Constraint::Min,
                    "bottom" => c.vertical = Constraint::Max,
                    "middle" => c.vertical = Constraint::Center,
                    "stretch-y" => c.vertical = Constraint::Stretch,
                    "scale-y" => c.vertical = Constraint::Scale,
                    _ => return Err(format!("\"{word}\" is not a side. Use left, center, right or stretch, and top, middle, bottom or stretch-y")),
                }
            }
        }
        "fill" => put_paints(n, "fills", text, names)?,
        "border" => put_border(n, text, names)?,
        "color" => put_paints(n, "strokes", text, names)?,
        "stroke" => numeric(n, text, &["strokeWeight"], names, 0., 1000., |n, v| n.stroke.weight = v)?,
        "dash" => {
            let v = if text == "none" { Vec::new() } else { split(text, ' ').into_iter().map(|w| range(w, 0., 1000.)).collect::<Read<Vec<f32>>>()? };
            if v.len() > 16 {
                return Err("a dash takes at most 16 lengths".into());
            }
            n.stroke.dashes = v;
        }
        "cap" => n.stroke.cap = pick(text, &CAPS)?,
        "join" => n.stroke.join = pick(text, &JOINS)?,
        "radius" => {
            for (i, word) in four(if text == "full" { "9999" } else { text })?.into_iter().enumerate() {
                numeric(n, word, &[CORNERS[i]], names, 0., 10_000., |n, v| n.corner_radii[i] = v)?;
            }
        }
        "shadow" => {
            let new = values::shadows(if value.is_none() { "md" } else { text })?;
            let at = n.effects.iter().position(|e| e.visible() && is_shadow(e)).unwrap_or(n.effects.len());
            n.effects.retain(|e| !(e.visible() && is_shadow(e)));
            let at = at.min(n.effects.len());
            n.effects.splice(at..at, new);
        }
        "glass" => {
            let new = values::glass(if value.is_none() { "frosted" } else { text })?.map(Effect::Glass);
            put_effect(n, |e| matches!(e, Effect::Glass(_)), new);
        }
        "blur" => {
            let radius = range(text, 0., MAX_BLUR)?;
            let new = (radius > 0.).then_some(Effect::LayerBlur { radius, visible: true, progressive: None });
            put_effect(n, |e| matches!(e, Effect::LayerBlur { .. }), new);
        }
        "backdrop" => {
            let radius = range(text, 0., MAX_BLUR)?;
            let new = (radius > 0.).then_some(Effect::BackgroundBlur { radius, visible: true, progressive: None });
            put_effect(n, |e| matches!(e, Effect::BackgroundBlur { .. }), new);
        }
        "dir" => {
            let direction = match text {
                "row" | "horizontal" => LayoutDirection::Horizontal,
                "col" | "column" | "vertical" => LayoutDirection::Vertical,
                "none" => {
                    n.kind.frame_props_mut().ok_or("only frames have this")?.auto_layout = None;
                    return Ok(());
                }
                _ => return Err(format!("\"{text}\" is not one of row, col, none")),
            };
            let f = n.kind.frame_props_mut().ok_or("only frames have this")?;
            let al = f.auto_layout.get_or_insert_default();
            if al.direction != direction {
                al.direction = direction;
                std::mem::swap(&mut al.primary_sizing, &mut al.counter_sizing);
            }
        }
        "wrap" => layout_mut(n)?.wrap = on()?,
        "cols" => {
            layout_mut(n)?.columns = text.parse().ok().filter(|c| *c <= 100).ok_or_else(|| format!("\"{text}\" is not a number of columns from 0 to 100"))?;
        }
        "align" => layout_mut(n)?.counter_align = pick(text, &PLACES)?,
        "justify" => layout_mut(n)?.primary_align = pick(text, &PLACES)?,
        "gap" => {
            layout_mut(n)?;
            numeric(n, text, &["itemSpacing"], names, -100_000., 100_000., |n, v| {
                if let Ok(al) = layout_mut(n) {
                    al.item_spacing = v;
                }
            })?;
        }
        "row-gap" => {
            layout_mut(n)?;
            numeric(n, text, &["counterAxisSpacing"], names, 0., 100_000., |n, v| {
                if let Ok(al) = layout_mut(n) {
                    al.counter_spacing = v;
                }
            })?;
        }
        "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl" => {
            layout_mut(n)?;
            let sides = if name == "p" { four(text)? } else { [text; 4] };
            let takes =
                [matches!(name, "p" | "py" | "pt"), matches!(name, "p" | "px" | "pr"), matches!(name, "p" | "py" | "pb"), matches!(name, "p" | "px" | "pl")];
            for i in (0..4).filter(|i| takes[*i]) {
                numeric(n, sides[i], &[PADDING[i]], names, 0., 100_000., |n, v| {
                    if let Ok(al) = layout_mut(n) {
                        al.padding[i] = v;
                    }
                })?;
            }
        }
        "lines" => {
            let NodeKind::Text(t) = &mut n.kind else { return Err("only texts have lines".into()) };
            if text == "none" {
                t.max_lines = None;
                if t.auto_resize == TextAutoResize::Truncate {
                    t.auto_resize = TextAutoResize::Height;
                }
            } else {
                t.max_lines = if text == "box" { None } else { Some(if value.is_none() { 1. } else { range(text, 1., 1000.)? } as u32) };
                t.auto_resize = TextAutoResize::Truncate;
            }
        }
        "arc" => {
            let v = split(text, ' ').into_iter().map(number).collect::<Read<Vec<f32>>>()?;
            let [start, end, inner] = v[..] else {
                return Err("arc takes start and end in degrees and the inner radius from 0 to 1, like \"0 270 0.8\"".into());
            };
            if start.abs() > 720. || end.abs() > 720. || !(0. ..=1.).contains(&inner) {
                return Err("arc takes degrees from -720 to 720 and an inner radius from 0 to 1".into());
            }
            let NodeKind::Ellipse(a) = &mut n.kind else { return Err("only ellipses have an arc".into()) };
            // 0 degrees is at the top here and at the right in the file.
            (a.start, a.end, a.inner_radius) = match (start, end) {
                (0., 360.) => (0., std::f32::consts::TAU, inner),
                _ => ((start - 90.).to_radians(), (end - 90.).to_radians(), inner),
            };
        }
        "points" => {
            let v = range(text, 3., 100.)? as u32;
            match &mut n.kind {
                NodeKind::Polygon { count } | NodeKind::Star { count, .. } => *count = v,
                _ => return Err("only polygons and stars have points".into()),
            }
        }
        "inner" => {
            let v = range(text, 0., 1.)?;
            if let NodeKind::Star { inner_ratio, .. } = &mut n.kind {
                *inner_ratio = v;
            }
        }
        "op" => {
            let v = pick(text, &OPS)?;
            if let NodeKind::BooleanOp(op) = &mut n.kind {
                *op = v;
            }
        }
        "d" => put_path(n, text)?,
        "mode" => {
            n.variables.modes.clear();
            if text != "none" {
                for one in split(text, ',') {
                    let (collection, mode) = names.mode(one)?;
                    n.variables.modes.insert(collection, mode);
                }
            }
        }
        _ => return Err(format!("\"{name}\" cannot be set here")),
    }
    Ok(())
}

/// Path data in the box of the layer.
fn put_path(n: &mut Node, d: &str) -> Read<()> {
    let made = crate::tools::path::layer(d).map_err(|e| e.0)?;
    let NodeKind::Vector { paths, mut network } = made.kind else { return Err("the path draws nothing".into()) };
    let at = made.transform;
    // Where the path starts inside the box counts, so the network keeps its place.
    if let Some(net) = &mut network {
        net.translate(Vec2::new(at.tx, at.ty));
    }
    let paths = network.as_ref().map_or(paths, |net| net.to_paths());
    n.size = Vec2::new((at.tx + made.size.x).max(1.), (at.ty + made.size.y).max(1.));
    n.kind = NodeKind::Vector { paths, network };
    n.fill_geometry = None;
    n.stroke_geometry = None;
    Ok(())
}

pub fn path_data(paths: &[Path]) -> String {
    use vds_doc::PathCmd::*;
    let p = |v: &Vec2| format!("{} {}", show_number(v.x), show_number(v.y));
    let one = |c: &vds_doc::PathCmd| match c {
        MoveTo(a) => format!("M{}", p(a)),
        LineTo(a) => format!("L{}", p(a)),
        QuadTo(a, b) => format!("Q{} {}", p(a), p(b)),
        CubicTo(a, b, c) => format!("C{} {} {}", p(a), p(b), p(c)),
        Close => "Z".into(),
    };
    paths.iter().flat_map(|p| &p.cmds).map(one).collect::<Vec<_>>().join("")
}

/// Attributes that need the layers around them, and are set by `ops/markup.rs`.
pub const BY_LAYOUT: [&str; 6] = ["x", "y", "w", "h", "rotate", "absolute"];
/// Attributes that need the finished document.
pub const LATER: [&str; 4] = ["to", "prop", "prop-visible", "of"];

/// How a layer gets its width or height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Hug,
    Fill,
    Fixed(f32),
}

pub fn side(text: &str) -> Read<Side> {
    Ok(match text {
        "hug" | "auto" | "fit" => Side::Hug,
        "fill" | "full" | "100%" => Side::Fill,
        t => Side::Fixed(range(t, 0., 100_000.).map_err(|_| format!("\"{t}\" is not a size. Use a number, hug or fill"))?),
    })
}

fn sizing(n: &Node, across: bool) -> Sizing {
    let own = if across { n.layout_child.horizontal } else { n.layout_child.vertical };
    let hugs = match (&n.kind, n.kind.frame_props().and_then(|f| f.auto_layout)) {
        (NodeKind::Text(t), _) => t.auto_resize == TextAutoResize::WidthAndHeight || (!across && t.auto_resize == TextAutoResize::Height),
        (_, Some(al)) => (if (al.direction == LayoutDirection::Horizontal) == across { al.primary_sizing } else { al.counter_sizing }) == Sizing::Hug,
        _ => false,
    };
    match own {
        Sizing::Fill => Sizing::Fill,
        _ if hugs => Sizing::Hug,
        _ => Sizing::Fixed,
    }
}

/// Sets the size of a layer that is not in the document yet.
pub fn set_side(n: &mut Node, across: bool, to: Side) {
    let mode = match to {
        Side::Hug => Sizing::Hug,
        Side::Fill => Sizing::Fill,
        Side::Fixed(_) => Sizing::Fixed,
    };
    *if across { &mut n.layout_child.horizontal } else { &mut n.layout_child.vertical } = mode;
    if let Side::Fixed(v) = to {
        *if across { &mut n.size.x } else { &mut n.size.y } = v;
    }
    if let Some(al) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
        let slot = if (al.direction == LayoutDirection::Horizontal) == across { &mut al.primary_sizing } else { &mut al.counter_sizing };
        *slot = if mode == Sizing::Hug { Sizing::Hug } else { Sizing::Fixed };
    }
    if let NodeKind::Text(t) = &mut n.kind {
        t.auto_resize = match (across, mode, t.auto_resize) {
            (_, _, TextAutoResize::Truncate) => TextAutoResize::Truncate,
            (true, Sizing::Hug, _) => TextAutoResize::WidthAndHeight,
            (true, _, TextAutoResize::WidthAndHeight) => TextAutoResize::Height,
            (false, Sizing::Hug, mode) => mode,
            (false, _, _) => TextAutoResize::None,
            (_, _, mode) => mode,
        };
    }
}

pub const FLOWS: &str = "x and y do not count in a row or col. Leave them out, or add absolute";

pub fn flows(doc: &Document, n: &Node) -> bool {
    !n.layout_child.absolute && n.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some())
}

/// Whether a new row or col fills a side that its parent hugs.
pub fn fills_a_hug(doc: &Document, id: NodeId, across: bool) -> bool {
    let Some(n) = doc.get(id) else { return false };
    let has_layout = |n: &Node| n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
    let own = if across { n.layout_child.horizontal } else { n.layout_child.vertical };
    let hugs = |p: &Node| {
        let side = if across { p.layout_child.horizontal } else { p.layout_child.vertical };
        side != Sizing::Fill && sizing(p, across) == Sizing::Hug
    };
    own == Sizing::Fill && has_layout(n) && flows(doc, n) && n.parent.and_then(|p| doc.get(p)).is_some_and(hugs)
}

/// Whether the size that this layer has would become `fill` if it were written without one.
pub fn wants_fill(doc: &Document, n: &Node, across: bool) -> bool {
    let Some(p) = n.parent.and_then(|p| doc.get(p)) else { return false };
    let Some(around) = p.kind.frame_props().and_then(|f| f.auto_layout) else { return false };
    if n.layout_child.absolute || sizing(n, across) != Sizing::Hug {
        return false;
    }
    if let Some(al) = n.kind.frame_props().and_then(|f| f.auto_layout) {
        let along = (al.direction == LayoutDirection::Horizontal) == across;
        let fills = |c: &Node| {
            let s = if across { c.layout_child.horizontal } else { c.layout_child.vertical };
            !c.layout_child.absolute && (s == Sizing::Fill || (along && c.layout_child.grow > 0.))
        };
        if (along || across) && n.children.iter().filter_map(|c| doc.get(*c)).any(fills) {
            return true;
        }
        if along && across && (al.primary_align == LayoutAlign::SpaceBetween || al.wrap) {
            return true;
        }
    }
    across && holds_text(doc, n) && sizing(p, true) != Sizing::Hug && n.transform.tx + n.size.x > p.size.x - around.padding[1] + 0.5
}

fn holds_text(doc: &Document, n: &Node) -> bool {
    match n.kind {
        NodeKind::Text(_) => true,
        NodeKind::Frame(_) => n.children.iter().filter_map(|c| doc.get(*c)).any(|c| holds_text(doc, c)),
        _ => false,
    }
}

/// The name that a layer gets when nobody names it.
pub fn plain_name(n: &Node) -> Option<String> {
    match &n.kind {
        NodeKind::Text(t) => {
            let line = t.content.lines().map(str::trim).find(|l| !l.is_empty())?;
            Some(line.chars().take(40).collect::<String>().trim().into())
        }
        NodeKind::Vector { .. } => None,
        _ => None,
    }
}

fn is_plain_name(n: &Node) -> bool {
    let numbered = |base: &str| n.name.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.trim().bytes().all(|b| b.is_ascii_digit()));
    let kind = matches!(n.kind, NodeKind::BooleanOp(_)) && ["Subtract", "Intersect", "Exclude"].iter().any(|b| numbered(b));
    numbered(n.kind.default_name()) || kind || plain_name(n).is_some_and(|p| p == n.name)
}

/// Every attribute of a layer that differs from its default.
pub fn show(doc: &Document, id: NodeId, names: &Names) -> Vec<(&'static str, String)> {
    let Some(n) = doc.get(id) else { return Vec::new() };
    let tag = tag_of(n);
    let top = n.parent.and_then(|p| doc.get(p)).is_some_and(|p| matches!(p.kind, NodeKind::Page { .. }));
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut put = |name: &'static str, value: String| {
        if default(tag, name, top) != Some(value.as_str()) {
            out.push((name, value));
        }
    };
    let bound = |key: &str| n.variables.bindings.get(key).and_then(|v| names.show(v));
    let value = |key: &str, v: f32| bound(key).unwrap_or_else(|| show_number(v));
    if tag == "icon" {
        put("name", icons::name_of(n).unwrap_or_default().into());
    } else if !is_plain_name(n) {
        put("name", n.name.clone());
    }
    if tag == "instance"
        && let Some(c) = vds_doc::instance_component(n)
    {
        put("of", super::print::component_name(doc, c));
    }
    put(
        "absolute",
        (n.layout_child.absolute && n.parent.and_then(|p| doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some())).to_string(),
    );
    let place = crate::ops::placement_of(n);
    if !flows(doc, n) {
        put("x", show_number(place.x.unwrap_or_default()));
        put("y", show_number(place.y.unwrap_or_default()));
    }
    let has_hug = matches!(tag, "row" | "col" | "text") || n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
    if !matches!(tag, "group" | "boolean") {
        for (across, name, key, v) in [(true, "w", "width", place.w), (false, "h", "height", place.h)] {
            if (tag == "line" && !across) || (tag == "icon" && !across && place.w == place.h) {
                continue;
            }
            match sizing(n, across) {
                Sizing::Fill => put(name, "fill".into()),
                Sizing::Hug if has_hug => {
                    if wants_fill(doc, n, across) {
                        put(name, "hug".into());
                    }
                }
                _ if tag == "icon" && place.w == Some(24.) && place.h == Some(24.) => {}
                _ => put(name, value(key, v.unwrap_or_default())),
            }
        }
    }
    let c = n.layout_child;
    for (name, v) in [("min-w", c.min_w), ("max-w", c.max_w), ("min-h", c.min_h), ("max-h", c.max_h)] {
        put(name, v.map_or("none".into(), show_number));
    }
    put("grow", show_number(c.grow));
    put("rotate", show_number(place.rotation.unwrap_or_default()));
    let pin = |c: Constraint, names: [&str; 5]| names[c as usize].to_string();
    let horizontal = pin(n.constraints.horizontal, ["left", "right", "center", "stretch", "scale"]);
    put("pin", format!("{horizontal} {}", pin(n.constraints.vertical, ["top", "bottom", "middle", "stretch-y", "scale-y"])));
    put("hidden", (!n.visible).to_string());
    put("locked", n.locked.to_string());
    put("mask", n.is_mask.to_string());
    let modes: Vec<String> = n.variables.modes.iter().filter_map(|(c, m)| mode_name(doc, c, m)).collect();
    put("mode", if modes.is_empty() { "none".into() } else { modes.join(", ") });

    if let Some(f) = n.kind.frame_props().filter(|_| tag != "instance") {
        if matches!(tag, "component" | "set") {
            put("dir", f.auto_layout.map_or("none", |a| if a.direction == LayoutDirection::Horizontal { "row" } else { "col" }).into());
        }
        if let Some(al) = &f.auto_layout {
            put("gap", value("itemSpacing", al.item_spacing));
            put("row-gap", value("counterAxisSpacing", al.counter_spacing));
            put("p", show_four(std::array::from_fn(|i| value(PADDING[i], al.padding[i]))));
            put("align", show_pick(al.counter_align, &PLACES));
            put("justify", show_pick(al.primary_align, &PLACES));
            put("wrap", al.wrap.to_string());
            put("cols", al.columns.to_string());
        }
        put("clip", f.clips_content.to_string());
    }
    let has = known(tag);
    if has.contains(&"fill") {
        put("fill", joined(shown_fills(n, names)));
    }
    if has.contains(&"radius") {
        put("radius", show_four(std::array::from_fn(|i| value(CORNERS[i], n.corner_radii[i]))));
        put("smooth", show_number(n.corner_smoothing));
    }
    if has.contains(&"border") {
        put("border", show_border(n, names));
    }
    if matches!(tag, "line" | "icon") {
        put("color", joined(shown_strokes(n, names)));
        put("stroke", value("strokeWeight", n.stroke.weight));
    }
    if has.contains(&"cap") && !n.stroke.paints.is_empty() {
        put("dash", if n.stroke.dashes.is_empty() { "none".into() } else { n.stroke.dashes.iter().map(|d| show_number(*d)).collect::<Vec<_>>().join(" ") });
        put("cap", show_pick(n.stroke.cap, &CAPS));
        put("join", show_pick(n.stroke.join, &JOINS));
    }
    match &n.kind {
        NodeKind::Text(t) => {
            let s = &t.style;
            put("font", s.font_family.clone());
            put("size", value("fontSize", s.font_size));
            put("weight", value("fontWeight", f32::from(s.font_weight)));
            put("italic", s.italic.to_string());
            put("leading", bound("lineHeight").unwrap_or_else(|| show_leading(s.line_height)));
            put("tracking", value("letterSpacing", s.letter_spacing));
            put("align", show_pick(s.align_h, &ALIGNS));
            put("valign", show_pick(s.align_v, &VALIGNS));
            put("case", show_pick(s.case, &CASES));
            put("underline", (s.decoration == TextDecoration::Underline).to_string());
            put("strike", (s.decoration == TextDecoration::Strikethrough).to_string());
            put("color", joined(shown_fills(n, names)));
            if t.auto_resize == TextAutoResize::Truncate {
                put("lines", t.max_lines.map_or("box".into(), |l| l.to_string()));
            }
        }
        NodeKind::Ellipse(a) => {
            let whole = a.start == 0. && (a.end - std::f32::consts::TAU).abs() < 1e-4;
            let turn = |v: f32| show_number(v.to_degrees() + 90.);
            let (start, end) = if whole { ("0".into(), "360".into()) } else { (turn(a.start), turn(a.end)) };
            put("arc", format!("{start} {end} {}", show_number(a.inner_radius)));
        }
        NodeKind::Polygon { count } => put("points", count.to_string()),
        NodeKind::Star { count, inner_ratio } => {
            put("points", count.to_string());
            put("inner", show_number(*inner_ratio));
        }
        NodeKind::BooleanOp(op) => put("op", show_pick(*op, &OPS)),
        NodeKind::Vector { paths, .. } if tag == "path" => put("d", path_data(paths)),
        NodeKind::Unknown { type_name } => put("kind", type_name.clone()),
        k if tag == "other" => put("kind", k.default_name().into()),
        _ => {}
    }
    put("shadow", values::show_shadows(&n.effects));
    for e in n.effects.iter().filter(|e| e.visible()) {
        match e {
            Effect::Glass(g) if has.contains(&"glass") => put("glass", values::show_glass(g)),
            Effect::LayerBlur { radius, .. } => put("blur", show_number(*radius)),
            Effect::BackgroundBlur { radius, .. } if has.contains(&"backdrop") => put("backdrop", show_number(*radius)),
            _ => {}
        }
    }
    put("opacity", value("opacity", n.opacity));
    put("blend", show_pick(if !n.kind.is_container() && n.blend == BlendMode::Normal { BlendMode::PassThrough } else { n.blend }, &BLENDS));
    let property = |f| n.component.bindings.get(&f).cloned().unwrap_or_else(|| "none".into());
    if tag == "text" {
        put("prop", property(OverrideField::Characters));
    }
    put("prop-visible", property(OverrideField::Visible));
    put("to", super::print::link_of(doc, n).unwrap_or_else(|| "none".into()));
    out
}

fn mode_name(doc: &Document, collection: &str, mode: &str) -> Option<String> {
    let c = doc.variable_collections.get(collection)?;
    let name = &c.modes.iter().find(|m| m.id == mode)?.name;
    let same = doc.variable_collections.values().flat_map(|c| &c.modes).filter(|m| m.name == *name).count();
    Some(if same == 1 { name.clone() } else { format!("{}:{name}", c.name) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_layers_have_only_their_place_and_size() {
        for tag in TAGS {
            let Some(mut n) = fresh(tag) else { continue };
            if tag == "line" || tag == "icon" {
                continue;
            }
            let mut doc = Document::new("t");
            let page = doc.add_page("p");
            n.id = doc.alloc_id();
            let id = doc.insert(page, n).unwrap();
            let shown: Vec<&str> = show(&doc, id, &Names::default())
                .iter()
                .map(|a| a.0)
                .filter(|a| !matches!(*a, "x" | "y" | "w" | "h" | "points" | "inner" | "d" | "fill" | "clip"))
                .collect();
            assert_eq!(shown, [""; 0], "{tag}");
        }
    }

    #[test]
    fn aliases_lead_to_known_names() {
        for (_, name) in ALIASES {
            assert!(TAGS.iter().any(|t| known(t).contains(&name)), "{name}");
        }
        assert!(unknown("frame", "gap").contains("row or col"));
        assert!(unknown("col", "raduis").contains("\"radius\""));
        assert!(unknown("col", "class").contains("p=24"));
    }
}
