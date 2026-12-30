//! Helpers shared by the code generators (Tailwind, SwiftUI, Compose, React).

use crate::util::{num, num2};
use vds_doc::*;

/// Indenting line writer.
pub(crate) struct Out {
    unit: &'static str,
    lines: Vec<String>,
}

impl Out {
    pub fn new(unit: &'static str) -> Self {
        Self { unit, lines: Vec::new() }
    }

    pub fn line(&mut self, depth: usize, s: impl AsRef<str>) {
        self.lines.push(format!("{}{}", self.unit.repeat(depth), s.as_ref()));
    }

    pub fn finish(self) -> String {
        self.lines.join("\n")
    }
}

/// Splits an identifier-ish string into words (non-alphanumerics and lower->upper boundaries).
fn words(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if c.is_uppercase() && prev_lower && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
            cur.push(c);
        } else {
            prev_lower = false;
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn cap(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub(crate) fn pascal(s: &str) -> String {
    let p: String = words(s).iter().map(|w| cap(w)).collect();
    match p.chars().next() {
        None => "Layer".into(),
        Some(c) if c.is_ascii_digit() => format!("V{p}"),
        _ => p,
    }
}

pub(crate) fn camel(s: &str) -> String {
    let p = pascal(s);
    let mut c = p.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub(crate) fn kebab(s: &str) -> String {
    let w: Vec<String> = words(s).iter().map(|w| w.to_lowercase()).collect();
    if w.is_empty() {
        "layer".into()
    } else {
        w.join("-")
    }
}

/// Name of the view/component a node becomes: the component for instances (the set for
/// variants), else the node's own name.
pub(crate) fn view_name(doc: &Document, n: &Node) -> String {
    if let Some(c) = instance_component(n).and_then(|c| doc.get(c)) {
        let set = c.parent.and_then(|p| doc.get(p)).filter(|p| matches!(p.kind, NodeKind::ComponentSet(_)));
        return pascal(&set.unwrap_or(c).name);
    }
    pascal(&n.name)
}

pub(crate) fn bound<'a>(doc: &'a Document, n: &Node, key: &str) -> Option<&'a Variable> {
    doc.variables.get(n.variables.bindings.get(key)?)
}

fn segments(v: &Variable) -> Vec<String> {
    let s: Vec<String> = v.name.split('/').map(kebab).filter(|s| !s.is_empty()).collect();
    if s.is_empty() {
        vec![kebab(&v.id)]
    } else {
        s
    }
}

/// `var(--color-primary)` for a variable named `Color/Primary`.
pub fn css_var(v: &Variable) -> String {
    let mut s = segments(v);
    if s.len() == 1 && v.kind == VariableKind::Color {
        s.insert(0, "color".into());
    }
    format!("var(--{})", s.join("-"))
}

pub(crate) fn visible_children<'a>(doc: &'a Document, n: &Node) -> Vec<&'a Node> {
    n.children.iter().filter_map(|c| doc.get(*c)).filter(|c| c.visible).collect()
}

/// The words of a text with `gap` where paragraphs have space between them. `words` writes line ends as `line`.
pub(crate) fn paragraphs(t: &TextProps, line: &str, words: impl Fn(&str) -> String, gap: impl Fn(f32) -> String) -> String {
    let lists = t.paragraph_lists();
    let between = |a: usize| if lists[a].is_some() && lists[a + 1].is_some() { t.paragraph.list_spacing } else { t.style.paragraph_spacing };
    let gaps: Vec<f32> = (0..lists.len().saturating_sub(1)).map(between).collect();
    if gaps.iter().all(|g| *g <= 0.0) {
        return words(&t.content);
    }
    let mut out = String::new();
    for (i, part) in t.content.split('\n').enumerate() {
        out.push_str(&words(part));
        let next = gaps.get(i).copied();
        // A block next to an empty line would swallow it.
        if part.is_empty() && next.or(i.checked_sub(1).and_then(|b| gaps.get(b).copied())).is_some_and(|g| g > 0.0) {
            out.push_str(line);
        }
        match next {
            Some(g) if g > 0.0 => out.push_str(&gap(g)),
            Some(_) => out.push_str(line),
            None => {}
        }
    }
    out
}

/// Whether children of this layer are placed by coordinates, which count from the closest positioned element.
pub(crate) fn holds_placed(doc: &Document, n: &Node) -> bool {
    let flows = n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
    visible_children(doc, n).iter().any(|k| !flows || k.layout_child.absolute)
}

/// Whether the shape of a layer is no box and no oval, so that it has to be a picture.
pub(crate) fn is_vector_shape(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Vector { .. } | NodeKind::BooleanOp(_) | NodeKind::Star { .. } | NodeKind::Polygon { .. } => true,
        NodeKind::Ellipse(a) => (a.end - a.start).abs() < std::f32::consts::TAU - 1e-4 || a.inner_radius > 0.0,
        NodeKind::Line => [n.stroke.start, n.stroke.end].iter().any(|e| *e != StrokeEnd::None),
        _ => false,
    }
}

/// Whether a layer exports as an icon/vector asset: a vector shape, or a small container holding
/// only vector shapes.
pub fn is_vector_asset(doc: &Document, node: NodeId) -> bool {
    let Some(n) = doc.get(node) else { return false };
    if is_vector_shape(n) {
        return true;
    }
    if !matches!(n.kind, NodeKind::Frame(_) | NodeKind::Group | NodeKind::Component(_) | NodeKind::Instance { .. }) || n.children.is_empty() {
        return false;
    }
    if n.size.x > 128.0 || n.size.y > 128.0 {
        return false;
    }
    let mut all = true;
    let mut leaves = 0;
    for c in n.children.iter().filter_map(|c| doc.get(*c)).filter(|c| c.visible) {
        if is_vector_shape(c) || matches!(c.kind, NodeKind::Line | NodeKind::Rectangle | NodeKind::Ellipse(_)) {
            leaves += 1;
        } else if !is_vector_asset(doc, c.id) {
            all = false;
        }
    }
    all && leaves > 0
}

/// The CSS that an `<img>` of a vector asset keeps. Its look is in the file already.
pub(crate) fn places(property: &str) -> bool {
    matches!(property, "position" | "left" | "top" | "z-index" | "transform" | "flex" | "flex-shrink" | "align-self" | "mix-blend-mode")
}

/// The size of the picture of a vector asset, and what else places it. The file also has what is painted
/// outside the layer, such as strokes and shadows.
pub(crate) fn picture_box(doc: &Document, n: &Node) -> (f32, f32, Vec<(&'static str, String)>) {
    let b = crate::render_bounds(doc, n.id);
    let sides = [b.y, n.size.x - b.x - b.w, n.size.y - b.y - b.h, b.x];
    let mut css = Vec::new();
    if sides.iter().any(|v| v.abs() > 1e-3) {
        css.push(("margin", sides.map(|v| format!("{}px", num(v))).join(" ")));
        if turn_css(n).is_some() {
            css.push(("transform-origin", format!("{}px {}px", num(n.size.x / 2.0 - b.x), num(n.size.y / 2.0 - b.y))));
        }
    }
    (b.w, b.h, css)
}

/// The file names of the pictures that code refers to. Shapes that look alike share one file.
pub struct Assets {
    names: std::collections::HashMap<NodeId, String>,
    /// Each file with a layer to draw it from.
    pub files: Vec<(String, NodeId)>,
}

impl Assets {
    pub fn of(doc: &Document, roots: &[NodeId]) -> Self {
        let mut out = Self { names: Default::default(), files: Vec::new() };
        let mut seen: std::collections::HashMap<String, Vec<(String, NodeId, Option<String>)>> = Default::default();
        let draw = |id: NodeId| crate::export_svg(doc, id, &Default::default());
        let shown = roots.iter().flat_map(|root| if doc.get(*root).is_some_and(|n| n.visible) { vector_assets(doc, *root) } else { inside(doc, *root) });
        for id in shown {
            let Some(n) = doc.get(id).filter(|_| !out.names.contains_key(&id)) else { continue };
            let slug = kebab(&n.name);
            let same = seen.entry(slug.clone()).or_default();
            let look = (!same.is_empty()).then(|| draw(id));
            let known = same.iter_mut().filter_map(|(name, first, svg)| (Some(&*svg.get_or_insert_with(|| draw(*first))) == look.as_ref()).then(|| name.clone())).next();
            let name = match known {
                Some(name) => name,
                None => {
                    let mut at = same.len();
                    let mut name = if at == 0 { slug.clone() } else { format!("{slug}-{}", at + 1) };
                    while out.files.iter().any(|(file, _)| file.strip_suffix(".svg") == Some(&name)) {
                        at += 1;
                        name = format!("{slug}-{}", at + 1);
                    }
                    same.push((name.clone(), id, look));
                    out.files.push((format!("{name}.svg"), id));
                    name
                }
            };
            out.names.insert(id, name);
        }
        out
    }

    pub(crate) fn name(&self, n: &Node) -> String {
        self.names.get(&n.id).cloned().unwrap_or_else(|| kebab(&n.name))
    }
}

/// The vector assets of a hidden layer that was asked for by itself.
fn inside(doc: &Document, root: NodeId) -> Vec<NodeId> {
    if is_vector_asset(doc, root) {
        return vec![root];
    }
    doc.get(root).map(|n| n.children.iter().flat_map(|c| vector_assets(doc, *c)).collect()).unwrap_or_default()
}

/// The file name in code for the picture of a fill: the name of the layer and the start of the hash.
pub fn picture_name(doc: &Document, n: &Node, image_ref: &str) -> String {
    let kind = doc.images.get(image_ref).and_then(|d| image::guess_format(d).ok());
    let ending = kind.and_then(|f| f.extensions_str().first()).unwrap_or(&"png");
    let hash: String = image_ref.chars().filter(char::is_ascii_alphanumeric).take(6).collect();
    format!("{}-{hash}.{ending}", kebab(&n.name))
}

/// Left and top of the box before it is turned, because CSS turns boxes around their middle.
pub(crate) fn unturned(n: &Node) -> (f32, f32) {
    let half = Vec2::new(n.size.x / 2.0, n.size.y / 2.0);
    let middle = n.transform.apply(half);
    (middle.x - half.x, middle.y - half.y)
}

/// The turn or flip of a layer as a CSS transform.
pub(crate) fn turn_css(n: &Node) -> Option<String> {
    let t = &n.transform;
    let deg = t.rotation_rad().to_degrees();
    let square = (t.a - t.d).abs() < 1e-3 && (t.b + t.c).abs() < 1e-3 && (t.a.hypot(t.b) - 1.0).abs() < 1e-3;
    if square {
        return (deg.abs() > 0.01).then(|| format!("rotate({}deg)", num2(deg)));
    }
    let f = |v: f32| num(if v.abs() < 5e-4 { 0.0 } else { v });
    Some(format!("matrix({}, {}, {}, {}, 0, 0)", f(t.a), f(t.b), f(t.c), f(t.d)))
}

/// Names that already mean something on an element.
const TAKEN: [&str; 7] = ["style", "className", "class", "key", "ref", "children", "dangerouslySetInnerHTML"];

/// Vector-asset layers inside `root` (outermost only), in document order.
pub fn vector_assets(doc: &Document, root: NodeId) -> Vec<NodeId> {
    fn rec(doc: &Document, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(n) = doc.get(id) else { return };
        if !n.visible {
            return;
        }
        if is_vector_asset(doc, id) {
            out.push(id);
            return;
        }
        for c in &n.children {
            rec(doc, *c, out);
        }
    }
    let mut out = Vec::new();
    rec(doc, root, &mut out);
    out
}

/// A literal value of an instance's component property.
pub(crate) enum PropLit {
    Bool(bool),
    Text(String),
    Instance(String),
}

/// Component properties of an instance worth passing as arguments: values that differ from the
/// default, plus variant selections. Names are camelCased without Figma's `#id` suffix.
pub(crate) fn instance_args(doc: &Document, n: &Node) -> Vec<(String, PropLit)> {
    let Some(comp) = instance_component(n) else { return Vec::new() };
    let mut out: Vec<(String, PropLit)> = Vec::new();
    for def in prop_defs(doc, comp) {
        let value = prop_value(doc, n.id, &def);
        let name = camel(def.name.split('#').next().unwrap_or(&def.name));
        let lit = match (&def.kind, &value) {
            (PropKind::Variant { .. }, PropValue::Variant(v)) => PropLit::Text(v.clone()),
            _ if value == def.default => continue,
            (_, PropValue::Bool(b)) => PropLit::Bool(*b),
            (_, PropValue::Text(t)) => PropLit::Text(t.clone()),
            (_, PropValue::Variant(v)) => PropLit::Text(v.clone()),
            (_, PropValue::Instance(c)) => PropLit::Instance(doc.get(*c).map(|c| pascal(&c.name)).unwrap_or_else(|| "Icon".into())),
        };
        let name = if TAKEN.contains(&name.as_str()) { format!("{name}Prop") } else { name };
        let mut free = name.clone();
        let mut at = 2;
        while out.iter().any(|(n, _)| *n == free) {
            free = format!("{name}{at}");
            at += 1;
        }
        out.push((free, lit));
    }
    out
}

/// Sizing of one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dim {
    Fixed(f32),
    Hug,
    /// Fill the parent (flex grow on the main axis, stretch on the cross axis).
    Fill,
}

/// The auto-layout parent context of a node.
#[derive(Clone, Copy)]
pub(crate) struct Parent {
    pub al: Option<AutoLayout>,
    pub root: bool,
}

impl Parent {
    pub fn root() -> Self {
        Self { al: None, root: true }
    }
    pub fn of(n: &Node) -> Self {
        Self { al: n.kind.frame_props().and_then(|f| f.auto_layout), root: false }
    }
}

pub(crate) struct Sizes {
    pub w: Dim,
    pub h: Dim,
    /// Placed by flow of an auto-layout parent.
    pub in_flow: bool,
    /// Whether the parent lays out in a row (main axis horizontal).
    pub row_parent: bool,
}

pub(crate) fn sizes(n: &Node, parent: Parent) -> Sizes {
    let in_flow = parent.al.is_some() && !n.layout_child.absolute && !parent.root;
    let own_al = n.kind.frame_props().and_then(|f| f.auto_layout);
    let row_parent = parent.al.map(|a| a.direction == LayoutDirection::Horizontal).unwrap_or(true);
    let hug_w = own_al.map(|a| if a.direction == LayoutDirection::Horizontal { a.primary_sizing } else { a.counter_sizing } == Sizing::Hug).unwrap_or(false);
    let hug_h = own_al.map(|a| if a.direction == LayoutDirection::Horizontal { a.counter_sizing } else { a.primary_sizing } == Sizing::Hug).unwrap_or(false);
    let text_w = matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == TextAutoResize::WidthAndHeight);
    let text_h = matches!(&n.kind, NodeKind::Text(t) if matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height));
    let grows = in_flow && n.layout_child.grow > 0.0;
    let fill_w = in_flow && (n.layout_child.horizontal == Sizing::Fill || (grows && row_parent));
    let fill_h = in_flow && (n.layout_child.vertical == Sizing::Fill || (grows && !row_parent));
    let w = if fill_w {
        Dim::Fill
    } else if hug_w || text_w {
        Dim::Hug
    } else {
        Dim::Fixed(n.size.x)
    };
    let h = if fill_h {
        Dim::Fill
    } else if hug_h || text_h {
        Dim::Hug
    } else if matches!(n.kind, NodeKind::Line) {
        Dim::Fixed(0.0)
    } else {
        Dim::Fixed(n.size.y)
    };
    Sizes { w, h, in_flow, row_parent }
}

/// Position offset for children that are not placed by auto layout.
pub(crate) fn offset(n: &Node, parent: Parent, sz: &Sizes) -> Option<(f32, f32)> {
    if parent.root || sz.in_flow {
        return None;
    }
    Some(unturned(n))
}

pub(crate) fn text_of(n: &Node) -> Option<&TextProps> {
    match &n.kind {
        NodeKind::Text(t) => Some(t),
        _ => None,
    }
}

// ---------------------------------------------------------------- CSS variable references

fn set_decl(lines: &mut Vec<String>, prop: &str, value: String) {
    let pre = format!("{prop}: ");
    if let Some(l) = lines.iter_mut().find(|l| l.starts_with(&pre)) {
        *l = format!("{prop}: {value};");
    } else {
        lines.push(format!("{prop}: {value};"));
    }
}

fn has_decl(lines: &[String], prop: &str) -> bool {
    let pre = format!("{prop}: ");
    lines.iter().any(|l| l.starts_with(&pre))
}

/// Replaces literal values in CSS declarations by `var(--token)` references for properties
/// bound to variables.
pub(crate) fn apply_css_vars(doc: &Document, n: &Node, lines: &mut Vec<String>) {
    if n.variables.bindings.is_empty() {
        return;
    }
    let b = |key: &str| bound(doc, n, key).map(css_var);
    let is_text = matches!(n.kind, NodeKind::Text(_));
    let visible_fills = if is_text {
        text_of(n).map(|t| t.style.fills.iter().filter(|p| p.visible).count()).unwrap_or(0)
    } else {
        n.fills.iter().filter(|p| p.visible).count()
    };
    if let Some(v) = b("fills/0") {
        if is_text {
            if has_decl(lines, "color") {
                set_decl(lines, "color", v);
            }
        } else if visible_fills == 1 {
            for prop in ["background", "fill"] {
                if has_decl(lines, prop) {
                    set_decl(lines, prop, v.clone());
                }
            }
        }
    }
    if let Some(v) = b("strokes/0") {
        for prop in ["border", "outline"] {
            let pre = format!("{prop}: ");
            if let Some(l) = lines.iter_mut().find(|l| l.starts_with(&pre)) {
                let body = l[pre.len()..].trim_end_matches(';');
                let mut parts = body.splitn(3, ' ');
                let (w, style) = (parts.next().unwrap_or(""), parts.next().unwrap_or("solid"));
                *l = format!("{prop}: {w} {style} {v};");
            }
        }
        for prop in ["border-color", "stroke", "-webkit-text-stroke-color"] {
            if has_decl(lines, prop) {
                set_decl(lines, prop, v.clone());
            }
        }
    }
    for (key, prop) in [
        ("width", "width"),
        ("height", "height"),
        ("fontSize", "font-size"),
        ("fontWeight", "font-weight"),
        ("lineHeight", "line-height"),
        ("letterSpacing", "letter-spacing"),
    ] {
        if let Some(v) = b(key) {
            if has_decl(lines, prop) {
                set_decl(lines, prop, v);
            }
        }
    }
    if let Some(v) = b("opacity") {
        set_decl(lines, "opacity", format!("calc({} / 100)", v.trim()));
    }
    if let Some(v) = b("itemSpacing") {
        if has_decl(lines, "gap") {
            set_decl(lines, "gap", v);
        }
    }
    // padding: expand to a 4-value shorthand when any side is bound
    let sides = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
    if sides.iter().any(|k| bound(doc, n, k).is_some()) {
        if let Some(al) = n.kind.frame_props().and_then(|f| f.auto_layout) {
            let vals: Vec<String> = sides.iter().enumerate().map(|(i, k)| b(k).unwrap_or_else(|| format!("{}px", num(al.padding[i])))).collect();
            lines.retain(|l| !l.starts_with("padding: "));
            let value = css_box(&vals);
            // keep declaration order: padding follows the size declarations
            let at = lines
                .iter()
                .position(|l| l.starts_with("flex-direction: ") || l.starts_with("justify-content: ") || l.starts_with("align-items: "))
                .unwrap_or(lines.len());
            lines.insert(at, format!("padding: {value};"));
        }
    }
    let corners = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];
    if corners.iter().any(|k| bound(doc, n, k).is_some()) {
        let vals: Vec<String> = corners.iter().enumerate().map(|(i, k)| b(k).unwrap_or_else(|| format!("{}px", num(n.corner_radii[i])))).collect();
        set_decl(lines, "border-radius", css_box(&vals));
    }
}

fn css_box(v: &[String]) -> String {
    if v.iter().all(|x| *x == v[0]) {
        v[0].clone()
    } else if v[0] == v[2] && v[1] == v[3] {
        format!("{} {}", v[0], v[1])
    } else if v[1] == v[3] {
        format!("{} {} {}", v[0], v[1], v[2])
    } else {
        v.join(" ")
    }
}

/// Fixture used by the generators' golden tests: an auto-layout card with text, an instance and
/// bound variables.
#[cfg(test)]
pub(crate) mod fixture {
    use super::*;

    pub fn card() -> (Document, NodeId) {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        d.variable_collections.insert(
            "c1".into(),
            VariableCollection {
                id: "c1".into(),
                name: "Tokens".into(),
                modes: vec![VariableMode { id: "light".into(), name: "Light".into() }, VariableMode { id: "dark".into(), name: "Dark".into() }],
                default_mode: "light".into(),
                variables: vec!["primary".into(), "muted".into(), "md".into()],
                key: None,
            },
        );
        let var = |id: &str, name: &str, kind, values: Vec<(&str, VariableValue)>| Variable {
            id: id.into(),
            name: name.into(),
            collection: "c1".into(),
            kind,
            values: values.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            description: String::new(),
            scopes: vec![],
            hidden_from_publishing: false,
            key: None,
        };
        d.variables.insert(
            "primary".into(),
            var(
                "primary",
                "Color/Primary",
                VariableKind::Color,
                vec![("light", VariableValue::Color(Color::rgb(0x0D, 0x99, 0xFF))), ("dark", VariableValue::Color(Color::rgb(0x4D, 0xB8, 0xFF)))],
            ),
        );
        d.variables.insert(
            "muted".into(),
            var(
                "muted",
                "Color/Text/Muted",
                VariableKind::Color,
                vec![("light", VariableValue::Color(Color::rgb(0x66, 0x66, 0x66))), ("dark", VariableValue::Color(Color::rgb(0xAA, 0xAA, 0xAA)))],
            ),
        );
        d.variables.insert(
            "md".into(),
            var("md", "Spacing/Md", VariableKind::Number, vec![("light", VariableValue::Number(12.0)), ("dark", VariableValue::Number(12.0))]),
        );

        let comp_id = d.alloc_id();
        let mut comp = Node::new(comp_id, NodeKind::Component(FrameProps::default()));
        comp.name = "Button".into();
        comp.size = Vec2::new(80.0, 32.0);
        comp.component.props = vec![
            ComponentPropDef { name: "Label".into(), kind: PropKind::Text, default: PropValue::Text("Button".into()) },
            ComponentPropDef { name: "Disabled".into(), kind: PropKind::Boolean, default: PropValue::Bool(false) },
        ];
        let lib_page = d.add_page("Components");
        let comp_id = d.insert(lib_page, comp).unwrap();

        let card_id = d.alloc_id();
        let mut card = Node::frame(card_id, Rect::new(0.0, 0.0, 312.0, 200.0));
        card.name = "Card".into();
        card.corner_radii = [8.0; 4];
        card.stroke.paints = vec![Paint::solid(Color::rgb(0xE5, 0xE5, 0xE5))];
        card.stroke.weight = 1.0;
        card.effects = vec![Effect::DropShadow {
            color: Color::rgba(0, 0, 0, 64),
            offset: Vec2::new(0.0, 4.0),
            radius: 8.0,
            spread: 0.0,
            visible: true,
            show_behind: false,
        }];
        if let NodeKind::Frame(f) = &mut card.kind {
            f.clips_content = true;
            f.auto_layout = Some(AutoLayout {
                direction: LayoutDirection::Vertical,
                item_spacing: 8.0,
                padding: [16.0; 4],
                counter_sizing: Sizing::Fixed,
                primary_sizing: Sizing::Fixed,
                ..Default::default()
            });
        }
        let card_id = d.insert(page, card).unwrap();

        let title_id = d.alloc_id();
        let mut title = Node::text(
            title_id,
            Rect::new(0.0, 0.0, 120.0, 24.0),
            "Hello world",
            TextStyle {
                font_family: "Inter".into(),
                font_weight: 600,
                font_size: 20.0,
                fills: vec![Paint::solid(Color::rgb(0x11, 0x11, 0x11))],
                ..Default::default()
            },
        );
        title.name = "Title".into();
        d.insert(card_id, title).unwrap();

        let body_id = d.alloc_id();
        let mut body = Node::text(
            body_id,
            Rect::new(0.0, 0.0, 280.0, 20.0),
            "Body copy",
            TextStyle {
                font_family: "Inter".into(),
                font_size: 14.0,
                line_height: LineHeight::Pixels(20.0),
                align_h: TextAlignH::Center,
                fills: vec![Paint::solid(Color::rgb(0x66, 0x66, 0x66))],
                ..Default::default()
            },
        );
        body.name = "Body".into();
        body.layout_child.horizontal = Sizing::Fill;
        body.variables.bindings.insert("fills/0".into(), "muted".into());
        if let NodeKind::Text(t) = &mut body.kind {
            t.auto_resize = TextAutoResize::Height;
        }
        d.insert(card_id, body).unwrap();

        let row_id = d.alloc_id();
        let mut row = Node::frame(row_id, Rect::new(0.0, 0.0, 280.0, 48.0));
        row.name = "Actions".into();
        row.fills = vec![Paint::solid(Color::rgb(0x0D, 0x99, 0xFF))];
        row.corner_radii = [4.0; 4];
        row.layout_child.horizontal = Sizing::Fill;
        row.variables.bindings.insert("fills/0".into(), "primary".into());
        row.variables.bindings.insert("itemSpacing".into(), "md".into());
        if let NodeKind::Frame(f) = &mut row.kind {
            f.auto_layout = Some(AutoLayout {
                direction: LayoutDirection::Horizontal,
                item_spacing: 12.0,
                padding: [8.0, 12.0, 8.0, 12.0],
                primary_align: LayoutAlign::Center,
                counter_align: LayoutAlign::Center,
                primary_sizing: Sizing::Fixed,
                counter_sizing: Sizing::Hug,
                ..Default::default()
            });
        }
        let row_id = d.insert(card_id, row).unwrap();

        let inst_id = d.alloc_id();
        let mut inst = Node::new(inst_id, NodeKind::Instance { frame: FrameProps::default(), component: Some(comp_id), component_key: None });
        inst.name = "Button".into();
        inst.size = Vec2::new(80.0, 32.0);
        inst.component.values.insert("Label".into(), PropValue::Text("Save".into()));
        inst.component.values.insert("Disabled".into(), PropValue::Bool(true));
        d.insert(row_id, inst).unwrap();

        let dot_id = d.alloc_id();
        let mut dot = Node::ellipse(dot_id, Rect::new(0.0, 0.0, 24.0, 24.0));
        dot.fills = vec![Paint::solid(Color::rgb(0xFF, 0x00, 0x00))];
        dot.name = "Dot".into();
        d.insert(row_id, dot).unwrap();
        (d, card_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_helpers() {
        assert_eq!(pascal("Primary button/large"), "PrimaryButtonLarge");
        assert_eq!(camel("Color/Brand Primary"), "colorBrandPrimary");
        assert_eq!(kebab("primaryDark Blue"), "primary-dark-blue");
        assert_eq!(pascal("123 go"), "V123Go");
    }

    #[test]
    fn css_uses_variable_references() {
        let (d, card) = fixture::card();
        let row = d.get(card).unwrap().children[2];
        let css = crate::css_for(&d, row);
        assert!(css.contains("background: var(--color-primary);"), "{css}");
        assert!(css.contains("gap: var(--spacing-md);"), "{css}");
        let body = d.get(card).unwrap().children[1];
        assert!(crate::css_for(&d, body).contains("color: var(--color-text-muted);"));
        // unbound properties keep their literal values
        assert!(crate::css_for(&d, card).contains("background: #FFF;"));
    }

    #[test]
    fn icons_become_asset_references_in_every_language() {
        let (mut d, card) = fixture::card();
        let id = d.alloc_id();
        let mut v = Node::new(id, NodeKind::Vector { paths: vec![], network: None });
        v.name = "Chevron Down".into();
        v.size = Vec2::new(16.0, 16.0);
        d.insert(card, v).unwrap();
        assert!(crate::tailwind_for(&d, card).contains(r#"<img src="/assets/chevron-down.svg" alt="Chevron Down" width="16" height="16""#));
        assert!(crate::react_for(&d, card).contains("<img"));
        // the picture has the fill and the stroke, a background would be a box behind it
        let n = d.get_mut(id).unwrap();
        n.fills = vec![Paint::solid(Color::rgb(1, 2, 3))];
        n.stroke.paints = vec![Paint::solid(Color::rgb(4, 5, 6))];
        n.opacity = 0.5;
        for code in [crate::tailwind_for(&d, card), crate::react_for(&d, card), crate::html_for(&d, card), crate::html_for(&d, id)] {
            let img = &code[code.find("<img").unwrap()..];
            let img = &img[..img.find('>').unwrap()];
            assert!(!["background", "bg-", "border", "opacity", "010203", "040506"].iter().any(|w| img.contains(w)), "{img}");
        }
        assert_eq!(vector_assets(&d, card), vec![id]);
    }

    /// One layer in a frame, as CSS, HTML, Tailwind, React and React with Tailwind of that frame.
    fn all(kind: NodeKind, f: impl FnOnce(&mut Node)) -> (Document, NodeId, [String; 5]) {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let frame = d.alloc_id();
        let frame = d.insert(page, Node::frame(frame, Rect::new(0.0, 0.0, 600.0, 400.0))).unwrap();
        let mut n = Node::new(d.alloc_id(), kind);
        n.size = Vec2::new(80.0, 60.0);
        n.name = "Layer".into();
        f(&mut n);
        let id = d.insert(frame, n).unwrap();
        let tailwind = crate::ReactOptions { tailwind: true };
        let out = [crate::css_for(&d, id), crate::html_for(&d, frame), crate::tailwind_for(&d, frame), crate::react_for(&d, frame), crate::react_with(&d, frame, &tailwind)];
        (d, id, out)
    }

    fn gradient() -> Paint {
        let stops = vec![GradientStop { pos: 0.0, color: Color::rgb(255, 0, 0) }, GradientStop { pos: 1.0, color: Color::rgb(0, 0, 255) }];
        Paint { kind: PaintKind::LinearGradient { handles: [Vec2::new(0.0, 0.5), Vec2::new(1.0, 0.5), Vec2::new(0.0, 1.0)], stops }, ..Paint::solid(Color::WHITE) }
    }

    fn text(content: &str) -> NodeKind {
        NodeKind::Text(TextProps { content: content.into(), ..Default::default() })
    }

    #[track_caller]
    fn holds(out: &[String; 5], parts: [&str; 5]) {
        for (code, part) in out.iter().zip(parts) {
            assert!(code.contains(part), "{part} in\n{code}");
        }
    }

    #[test]
    fn turned_layers_are_placed_by_their_unturned_box() {
        let turned = |deg: f32| Affine::translate(510.0, 70.0) * Affine::rotate(deg.to_radians()) * Affine::translate(-40.0, -30.0);
        let (.., out) = all(NodeKind::Rectangle, |n| n.transform = turned(30.0));
        holds(&out, ["left: 470px;\ntop: 40px;", "left: 470px; top: 40px;", "left-[470px] top-[40px]", "left: 470,", "left-[470px] top-[40px]"]);
        holds(&out, ["rotate(30deg)", "rotate(30deg)", "rotate-[30deg]", "rotate(30deg)", "rotate-[30deg]"]);
        // A mirrored layer is not a turned one.
        let (.., out) = all(NodeKind::Rectangle, |n| n.transform = Affine { a: -1.0, tx: 80.0, ..Affine::IDENTITY });
        holds(&out, ["matrix(-1, 0, 0, 1, 0, 0)", "matrix(-1, 0, 0, 1, 0, 0)", "[transform:matrix(-1,0,0,1,0,0)]", "matrix(-1, 0, 0, 1, 0, 0)", "[transform:matrix(-1,0,0,1,0,0)]"]);
    }

    #[test]
    fn text_keeps_its_gradient_its_spaces_and_its_line_height() {
        let (.., out) = all(text("a   b "), |n| {
            let NodeKind::Text(t) = &mut n.kind else { return };
            t.style.fills = vec![gradient()];
            t.style.line_height = LineHeight::Pixels(28.0);
        });
        holds(&out, ["background-clip: text", "background-clip: text", "[background-clip:text]", "ackgroundClip: 'text'", "[background-clip:text]"]);
        holds(&out, ["linear-gradient(", "linear-gradient(", "[background:linear-gradient(", "linear-gradient(", "[background:linear-gradient("]);
        holds(&out, ["white-space: pre-wrap", "white-space: pre-wrap", "[white-space:pre-wrap]", "whiteSpace: 'pre-wrap'", "[white-space:pre-wrap]"]);
        holds(&out, ["line-height: 28px", "line-height: 28px", "leading-7", "lineHeight: '28px'", "leading-7"]);
        assert!(out[3].contains("a   b{\" \"}"), "{}", out[3]);
        let (.., out) = all(text("a b"), |_| {});
        assert!(!out[0].contains("white-space") && out[2].contains("leading-[normal]"));
    }

    #[test]
    fn lines_sit_on_their_place_and_wrapped_rows_stay_together() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let id = d.alloc_id();
        let mut f = Node::frame(id, Rect::new(0.0, 0.0, 200.0, 150.0));
        if let NodeKind::Frame(p) = &mut f.kind {
            p.auto_layout = Some(AutoLayout { wrap: true, ..Default::default() });
        }
        let frame = d.insert(page, f).unwrap();
        let id = d.alloc_id();
        let mut line = Node::rectangle(id, Rect::new(10.0, 30.0, 90.0, 0.0));
        line.kind = NodeKind::Line;
        line.fills.clear();
        line.stroke = Stroke { paints: vec![Paint::solid(Color::BLACK)], weight: 4.0, ..Default::default() };
        let line = d.insert(page, line).unwrap();
        assert!(crate::css_for(&d, line).contains("margin: -2px 0;"));
        assert!(crate::css_for(&d, frame).contains("align-content: flex-start;"));
        assert!(crate::tailwind_for(&d, line).contains("-my-[2px]"));
        assert!(crate::tailwind_for(&d, frame).contains("content-start"));
    }

    #[test]
    fn tailwind_keeps_strokes_ovals_and_all_fills() {
        let (.., out) = all(NodeKind::Ellipse(ArcData::default()), |n| {
            n.fills = vec![Paint::solid(Color::rgb(1, 2, 3)), gradient()];
            n.stroke = Stroke { paints: vec![Paint::solid(Color::BLACK)], weight: 6.0, align: StrokeAlign::Outside, ..Default::default() };
        });
        for part in ["rounded-[50%]", "[outline:6px_solid_", "[background:linear-gradient(", "#010203]"] {
            assert!(out[2].contains(part), "{part} in {}", out[2]);
        }
        let (.., out) = all(NodeKind::Frame(FrameProps::default()), |n| {
            let al = AutoLayout { wrap: true, item_spacing: 4.0, counter_spacing: 12.0, ..Default::default() };
            n.kind.frame_props_mut().unwrap().auto_layout = Some(al);
        });
        assert!(out[2].contains("gap-x-1 gap-y-3"), "{}", out[2]);
    }

    #[test]
    fn rings_and_arrows_are_pictures_and_photos_have_names() {
        let ring = NodeKind::Ellipse(ArcData { inner_radius: 0.5, ..Default::default() });
        let (d, id, out) = all(ring, |_| {});
        assert!(out[1..].iter().all(|c| c.contains("/assets/layer.svg")), "{out:?}");
        assert_eq!(vector_assets(&d, id), [id]);
        let (d, id, out) = all(NodeKind::Line, |n| {
            n.size.y = 0.0;
            n.stroke = Stroke { paints: vec![Paint::solid(Color::BLACK)], weight: 2.0, end: StrokeEnd::Triangle, ..Default::default() };
        });
        assert!(out[1..].iter().all(|c| c.contains("/assets/layer.svg")), "{out:?}");
        assert!(picture_box(&d, d.get(id).unwrap()).1 > 2.0, "the head is higher than the line");
        let photo = |scale_mode| PaintKind::Image { image_ref: "0123456789abcdef".into(), scale_mode, props: Default::default() };
        let (.., out) = all(NodeKind::Rectangle, |n| n.fills = vec![Paint { kind: photo(ImageScaleMode::Fill), ..Paint::solid(Color::WHITE) }]);
        assert!(out.iter().all(|c| c.contains("url(/assets/layer-012345.")), "{out:?}");
    }

    #[test]
    fn an_instance_is_written_out_and_never_renders_itself() {
        let (mut d, card) = fixture::card();
        let mut found = Vec::new();
        d.walk(card, |n, _| {
            if matches!(n.kind, NodeKind::Instance { .. }) {
                found.push(n.id);
            }
        });
        let id = found[0];
        for tailwind in [false, true] {
            let code = crate::react_with(&d, id, &crate::ReactOptions { tailwind });
            assert!(code.starts_with("export function Button() {") && !code.contains("<Button"), "{code}");
        }
        // A card with the name of what is in it.
        d.get_mut(card).unwrap().name = "Button".into();
        assert!(crate::react_for(&d, card).starts_with("export function ButtonView() {"));
    }

    #[test]
    fn variable_names() {
        let (d, _) = fixture::card();
        let v = &d.variables["primary"];
        assert_eq!(css_var(v), "var(--color-primary)");
        assert_eq!(css_var(&d.variables["md"]), "var(--spacing-md)");
    }
}
