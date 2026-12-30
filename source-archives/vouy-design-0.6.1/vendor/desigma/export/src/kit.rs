//! Code with components: every component that is used gets its own definition, with a property for
//! each text and layer that the instances change. An instance with other changes is written out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use crate::codegen::*;
use crate::html::declarations;
use crate::react::jsx_text;
use crate::tailwind::classes;
use crate::util::{attr, num};
use vds_doc::*;

#[derive(Clone, Debug)]
struct Prop {
    name: String,
    /// The layer of the component that it changes.
    layer: NodeId,
    text: bool,
    default: String,
}

struct Component {
    name: String,
    master: NodeId,
    props: Vec<Prop>,
}

/// The components that the layers use, those inside before those that use them.
struct Kit<'a> {
    doc: &'a Document,
    list: Vec<Component>,
    by_master: HashMap<NodeId, usize>,
    /// Instances that can be written as a use of their component, with the values that differ.
    plain: HashMap<NodeId, Vec<(usize, String)>>,
}

/// Names a property cannot have in React or Swift.
const RESERVED: [&str; 26] = [
    "style",
    "className",
    "body",
    "self",
    "key",
    "ref",
    "default",
    "class",
    "new",
    "delete",
    "return",
    "switch",
    "case",
    "for",
    "in",
    "if",
    "else",
    "function",
    "var",
    "let",
    "struct",
    "import",
    "continue",
    "break",
    "repeat",
    "protocol",
];

/// Types of SwiftUI that a view of the design must not hide.
const SWIFT_TYPES: [&str; 24] = [
    "Button",
    "Text",
    "Color",
    "Image",
    "View",
    "Label",
    "List",
    "Toggle",
    "Slider",
    "Picker",
    "Menu",
    "Link",
    "Form",
    "Section",
    "Group",
    "Divider",
    "Spacer",
    "Circle",
    "Rectangle",
    "Capsule",
    "Table",
    "Gauge",
    "Stepper",
    "TextField",
];

fn same_look(a: &Node, b: &Node) -> bool {
    let text = |n: &Node| text_of(n).map(|t| (t.style.clone(), t.runs.len()));
    a.fills == b.fills
        && a.stroke == b.stroke
        && a.effects == b.effects
        && a.corner_radii == b.corner_radii
        && a.opacity == b.opacity
        && text(a) == text(b)
        && a.kind.frame_props().map(|f| f.auto_layout) == b.kind.frame_props().map(|f| f.auto_layout)
}

impl<'a> Kit<'a> {
    fn new(doc: &'a Document, roots: &[NodeId]) -> Self {
        let mut kit = Kit { doc, list: Vec::new(), by_master: HashMap::new(), plain: HashMap::new() };
        let mut seen = HashSet::new();
        for root in roots {
            kit.visit(*root, &mut seen);
        }
        kit
    }

    fn visit(&mut self, id: NodeId, seen: &mut HashSet<NodeId>) {
        let doc = self.doc;
        let Some(n) = doc.get(id) else { return };
        for c in &n.children {
            self.visit(*c, seen);
        }
        let Some(master) = instance_component(n).filter(|m| doc.get(*m).is_some()) else { return };
        if seen.insert(master) {
            self.visit(master, seen);
            self.by_master.insert(master, self.list.len());
            let name = self.free_name(master);
            self.list.push(Component { name, master, props: Vec::new() });
        }
        let Some(&at) = self.by_master.get(&master) else { return };
        let mut changes = Vec::new();
        if self.compare(id, master, &mut changes) {
            let mut values = Vec::new();
            for (layer, text, value) in changes {
                let props = &mut self.list[at].props;
                let i = match props.iter().position(|p| p.layer == layer && p.text == text) {
                    Some(i) => i,
                    None => {
                        let Some(m) = doc.get(layer) else { continue };
                        let base = if text { camel(&m.name) } else { format!("show{}", pascal(&m.name)) };
                        let base = if RESERVED.contains(&base.as_str()) { format!("{base}Value") } else { base };
                        let mut name = base.clone();
                        let mut k = 2;
                        while props.iter().any(|p| p.name == name) {
                            name = format!("{base}{k}");
                            k += 1;
                        }
                        let default = if text { text_of(m).map(|t| t.content.clone()).unwrap_or_default() } else { m.visible.to_string() };
                        props.push(Prop { name, layer, text, default });
                        props.len() - 1
                    }
                };
                values.push((i, value));
            }
            self.plain.insert(id, values);
        }
    }

    /// Whether the instance layer only differs in texts and in what is shown, which become properties.
    fn compare(&self, inst: NodeId, master: NodeId, changes: &mut Vec<(NodeId, bool, String)>) -> bool {
        let (Some(a), Some(b)) = (self.doc.get(inst), self.doc.get(master)) else { return false };
        // The root may have its own size and place.
        let root = instance_component(a).is_some() && self.by_master.contains_key(&master);
        if !same_look(a, b) {
            return false;
        }
        if !root && a.visible != b.visible {
            changes.push((master, false, a.visible.to_string()));
        }
        if let (Some(x), Some(y)) = (text_of(a), text_of(b)) {
            if x.content != y.content {
                changes.push((master, true, x.content.clone()));
            }
        }
        // A nested instance is a use of its own component and was looked at already.
        if !root && instance_component(a).is_some() {
            return instance_component(a) == instance_component(b) && self.plain.get(&inst).is_some_and(Vec::is_empty);
        }
        a.children.len() == b.children.len() && a.children.iter().zip(&b.children).all(|(c, d)| self.compare(*c, *d, changes))
    }

    fn free_name(&self, master: NodeId) -> String {
        let Some(n) = self.doc.get(master) else { return "Component".into() };
        let set = n.parent.and_then(|p| self.doc.get(p)).filter(|p| matches!(p.kind, NodeKind::ComponentSet(_)));
        let base = match set {
            Some(set) => {
                let values: String = n.name.split(',').map(|v| pascal(v.split('=').next_back().unwrap_or(v))).collect();
                format!("{}{values}", pascal(&set.name))
            }
            None => pascal(&n.name),
        };
        let mut name = base.clone();
        let mut k = 2;
        while self.list.iter().any(|c| c.name == name) {
            name = format!("{base}{k}");
            k += 1;
        }
        name
    }

    /// The component that an instance stands for, when it can be written as a use of it.
    fn used(&self, id: NodeId) -> Option<(&Component, &[(usize, String)])> {
        let values = self.plain.get(&id)?;
        let master = instance_component(self.doc.get(id)?)?;
        Some((&self.list[*self.by_master.get(&master)?], values))
    }
}

const PLACING: [&str; 12] = ["position", "left", "top", "right", "bottom", "width", "height", "flex", "flex-grow", "flex-shrink", "align-self", "transform"];

fn camel_css(p: &str) -> String {
    let mut up = false;
    let mut out = String::new();
    for c in p.trim_start_matches('-').chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    if p.starts_with('-') {
        let mut c = out.chars();
        out = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    }
    out
}

fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn entry(property: &str, v: &str) -> String {
    let t = v.trim();
    let value = match t.strip_suffix("px").filter(|_| property != "line-height").and_then(|n| n.parse::<f32>().ok()) {
        Some(n) => num(n),
        None if t.parse::<f32>().is_ok() => t.into(),
        None => format!("'{}'", t.replace('\\', "\\\\").replace('\'', "\\'")),
    };
    format!("{}: {value}", camel_css(property))
}

struct Jsx<'a> {
    kit: &'a Kit<'a>,
    tailwind: bool,
    assets: &'a Assets,
    out: String,
}

impl Jsx<'_> {
    fn line(&mut self, depth: usize, s: &str) {
        let _ = writeln!(self.out, "{}{s}", "  ".repeat(depth));
    }

    /// The `className` or `style` of a layer. The root of a component also takes what its user gives.
    fn look(&self, n: &Node, parent: Parent, component: bool, placing_only: bool) -> String {
        if self.tailwind {
            let mut list = classes(self.kit.doc, n, parent);
            if placing_only {
                list.retain(|c| ["absolute", "left-", "top-", "w-", "h-", "flex-1", "self-", "shrink-", "rotate-", "grow"].iter().any(|p| c.starts_with(p)));
            }
            let list = attr(&list.join(" "));
            return match (component, list.is_empty()) {
                (true, _) => format!(" className={{`{} ${{className}}`}} style={{style}}", list.replace('`', "").replace("${", "$ {")),
                (false, true) => String::new(),
                (false, false) => format!(" className=\"{list}\""),
            };
        }
        let mut entries: Vec<String> = declarations(self.kit.doc, n, parent.root)
            .iter()
            .filter(|(p, _)| !placing_only || PLACING.contains(&p.as_str()))
            .map(|(p, v)| entry(p, v))
            .collect();
        if text_of(n).is_some_and(|t| t.content.contains('\n')) {
            entries.push("whiteSpace: 'pre-line'".into());
        }
        if component {
            entries.push("...style".into());
            return format!(" className={{className}} style={{{{ {} }}}}", entries.join(", "));
        }
        if entries.is_empty() {
            String::new()
        } else {
            format!(" style={{{{ {} }}}}", entries.join(", "))
        }
    }

    fn element(&mut self, id: NodeId, parent: Parent, depth: usize, of: Option<&Component>) {
        let doc = self.kit.doc;
        let Some(n) = doc.get(id) else { return };
        let root = of.is_some_and(|c| c.master == id);
        let prop = |text: bool| of.and_then(|c| c.props.iter().find(|p| p.layer == id && p.text == text));
        let shown = prop(false);
        if !n.visible && !parent.root && shown.is_none() {
            return;
        }
        if let Some(p) = shown {
            self.line(depth, &format!("{{{} && (", p.name));
            self.element_shown(id, parent, depth + 1, of);
            self.line(depth, ")}");
            return;
        }
        if let Some((c, values)) = self.kit.used(id).filter(|_| !parent.root && !root) {
            let mut tag = format!("<{}", c.name);
            for (i, value) in values {
                let p = &c.props[*i];
                if p.text {
                    let _ = write!(tag, " {}={{{}}}", p.name, js_string(value));
                } else {
                    let _ = write!(tag, " {}={{{value}}}", p.name);
                }
            }
            tag.push_str(&self.look(n, parent, false, true));
            tag.push_str(" />");
            self.line(depth, &tag);
            return;
        }
        self.element_shown(id, parent, depth, of);
    }

    fn element_shown(&mut self, id: NodeId, parent: Parent, depth: usize, of: Option<&Component>) {
        let doc = self.kit.doc;
        let Some(n) = doc.get(id) else { return };
        let root = of.is_some_and(|c| c.master == id);
        let look = self.look(n, parent, root, false);
        if is_vector_asset(doc, id) {
            let (w, h, _) = picture_box(doc, n);
            let src = self.assets.name(n);
            self.line(depth, &format!("<img src=\"/assets/{src}.svg\" alt=\"{}\" width={{{}}} height={{{}}}{look} />", attr(&n.name), num(w), num(h)));
            return;
        }
        if let Some(t) = text_of(n) {
            let prop = of.and_then(|c| c.props.iter().find(|p| p.layer == id && p.text));
            let words = match prop {
                Some(p) => format!("{{{}}}", p.name),
                None => jsx_text(&t.content),
            };
            // A text prop may hold line breaks.
            let look = match prop {
                Some(_) if !self.tailwind => look.replacen("style={{ ", "style={{ whiteSpace: 'pre-line', ", 1),
                _ => look,
            };
            self.line(depth, &format!("<p{look}>{words}</p>"));
            return;
        }
        let tag = if matches!(n.kind, NodeKind::Section) { "section" } else { "div" };
        if n.children.is_empty() {
            self.line(depth, &format!("<{tag}{look} />"));
            return;
        }
        self.line(depth, &format!("<{tag}{look}>"));
        let me = Parent::of(n);
        for c in &n.children {
            self.element(*c, me, depth + 1, of);
        }
        self.line(depth, &format!("</{tag}>"));
    }
}

/// One JSX module: a function for every component that is used, then one for each layer in `roots`.
pub fn react_kit(doc: &Document, roots: &[NodeId], tailwind: bool, assets: &Assets) -> String {
    let kit = Kit::new(doc, roots);
    let mut j = Jsx { kit: &kit, tailwind, assets, out: String::from("import './tokens.css';\n") };
    for c in &kit.list {
        j.out.push('\n');
        let mut params = vec!["className = ''".to_string(), "style".to_string()];
        params.extend(c.props.iter().map(|p| {
            let default = if p.text { js_string(&p.default) } else { p.default.clone() };
            format!("{} = {default}", p.name)
        }));
        j.line(0, &format!("function {}({{ {} }}) {{", c.name, params.join(", ")));
        j.line(1, "return (");
        j.element_shown(c.master, Parent::root(), 2, Some(c));
        j.line(1, ");");
        j.line(0, "}");
    }
    let mut taken: HashSet<String> = kit.list.iter().map(|c| c.name.clone()).collect();
    for root in roots {
        let Some(n) = doc.get(*root) else { continue };
        let mut name = pascal(&n.name);
        while !taken.insert(name.clone()) {
            name.push_str("Screen");
        }
        j.out.push('\n');
        j.line(0, &format!("export function {name}() {{"));
        j.line(1, "return (");
        j.element_shown(*root, Parent::root(), 2, None);
        j.line(1, ");");
        j.line(0, "}");
    }
    j.out
}

struct Swift<'a> {
    kit: &'a Kit<'a>,
    assets: &'a Assets,
    out: String,
}

fn swift_string(s: &str) -> String {
    js_string(s)
}

/// A name for a variable in Swift.
fn token(v: &Variable) -> String {
    let name = camel(&v.name.replace('/', " "));
    if v.kind == VariableKind::Color && !v.name.contains('/') {
        camel(&format!("color {}", v.name))
    } else {
        name
    }
}

fn color_of(c: Color, opacity: f32) -> String {
    let n = |v: f32| num((v * 1000.).round() / 1000.);
    format!("Color(.sRGB, red: {}, green: {}, blue: {}, opacity: {})", n(c.r), n(c.g), n(c.b), n(c.a * opacity))
}

impl Swift<'_> {
    fn line(&mut self, depth: usize, s: &str) {
        let _ = writeln!(self.out, "{}{s}", "    ".repeat(depth));
    }

    fn bound(&self, n: &Node, key: &str) -> Option<&Variable> {
        self.kit.doc.variables.get(n.variables.bindings.get(key)?)
    }

    fn paint(&self, n: &Node, p: &Paint, key: &str) -> Option<String> {
        if !p.visible {
            return None;
        }
        let point = |v: Vec2| format!("UnitPoint(x: {}, y: {})", num(v.x), num(v.y));
        let stops = |s: &[GradientStop]| {
            let all: Vec<String> = s.iter().map(|g| format!(".init(color: {}, location: {})", color_of(g.color, p.opacity), num(g.pos))).collect();
            format!("Gradient(stops: [{}])", all.join(", "))
        };
        match &p.kind {
            PaintKind::Solid(c) => Some(match self.bound(n, key).filter(|v| v.kind == VariableKind::Color) {
                Some(v) if p.opacity >= 0.999 => format!("Color.{}", token(v)),
                _ => color_of(*c, p.opacity),
            }),
            PaintKind::LinearGradient { handles, stops: s } => {
                Some(format!("LinearGradient(gradient: {}, startPoint: {}, endPoint: {})", stops(s), point(handles[0]), point(handles[1])))
            }
            PaintKind::RadialGradient { handles, stops: s } => {
                let radius = (handles[1].x - handles[0].x).abs() * n.size.x;
                Some(format!("RadialGradient(gradient: {}, center: {}, startRadius: 0, endRadius: {})", stops(s), point(handles[0]), num(radius)))
            }
            _ => None,
        }
    }

    fn fill(&self, n: &Node) -> Option<String> {
        n.fills.iter().enumerate().rev().find_map(|(i, p)| self.paint(n, p, &format!("fills/{i}/color")))
    }

    fn shape(&self, n: &Node) -> String {
        if matches!(n.kind, NodeKind::Ellipse(_)) {
            return "Ellipse()".into();
        }
        let r = n.corner_radii;
        if r.iter().all(|v| *v == r[0]) {
            if r[0] == 0. {
                "Rectangle()".into()
            } else {
                format!("RoundedRectangle(cornerRadius: {})", num(r[0]))
            }
        } else {
            format!(
                "UnevenRoundedRectangle(topLeadingRadius: {}, bottomLeadingRadius: {}, bottomTrailingRadius: {}, topTrailingRadius: {})",
                num(r[0]),
                num(r[3]),
                num(r[2]),
                num(r[1])
            )
        }
    }

    fn view(&mut self, id: NodeId, depth: usize, of: Option<&Component>, placed: bool) {
        let doc = self.kit.doc;
        let Some(n) = doc.get(id) else { return };
        let prop = |text: bool| of.and_then(|c| c.props.iter().find(|p| p.layer == id && p.text == text));
        let shown = prop(false);
        if !n.visible && of.is_none_or(|c| c.master != id) && shown.is_none() {
            return;
        }
        if let Some(p) = shown {
            self.line(depth, &format!("if {} {{", p.name));
            self.body(id, depth + 1, of, placed);
            self.line(depth, "}");
            return;
        }
        if let Some((c, values)) = self.kit.used(id).filter(|_| of.is_none_or(|c| c.master != id)) {
            let mut args: Vec<(usize, String)> = values
                .iter()
                .map(|(i, v)| (*i, if c.props[*i].text { format!("{}: {}", c.props[*i].name, swift_string(v)) } else { format!("{}: {v}", c.props[*i].name) }))
                .collect();
            args.sort_by_key(|a| a.0);
            let args: Vec<String> = args.into_iter().map(|a| a.1).collect();
            self.line(depth, &format!("{}({})", c.name, args.join(", ")));
            self.line(depth + 1, &format!(".frame(width: {}, height: {})", num(n.size.x), num(n.size.y)));
            self.place(n, depth + 1, placed);
            return;
        }
        self.body(id, depth, of, placed);
    }

    fn place(&mut self, n: &Node, depth: usize, placed: bool) {
        if placed {
            let (x, y) = unturned(n);
            self.line(depth, &format!(".offset(x: {}, y: {})", num(x), num(y)));
        }
    }

    fn body(&mut self, id: NodeId, depth: usize, of: Option<&Component>, placed: bool) {
        let doc = self.kit.doc;
        let Some(n) = doc.get(id) else { return };
        let (w, h) = (num(n.size.x), num(n.size.y));
        let frame = format!(".frame(width: {w}, height: {h}, alignment: .topLeading)");
        if is_vector_asset(doc, id) {
            self.line(depth, &format!("Image(\"{}\")", self.assets.name(n)));
            self.line(depth + 1, ".resizable()");
            self.line(depth + 1, &frame);
        } else if let Some(t) = text_of(n) {
            let s = &t.style;
            let words = match of.and_then(|c| c.props.iter().find(|p| p.layer == id && p.text)) {
                Some(p) => p.name.clone(),
                None => format!("verbatim: {}", swift_string(&t.content)),
            };
            self.line(depth, &format!("Text({words})"));
            let weight = ["ultraLight", "thin", "light", "regular", "medium", "semibold", "bold", "heavy", "black"]
                [usize::from((s.font_weight.clamp(100, 900) + 50) / 100 - 1)];
            self.line(depth + 1, &format!(".font(.custom({}, size: {}))", swift_string(&s.font_family), num(s.font_size)));
            self.line(depth + 1, &format!(".fontWeight(.{weight})"));
            if s.italic {
                self.line(depth + 1, ".italic()");
            }
            if let Some(c) = s
                .fills
                .iter()
                .enumerate()
                .rev()
                .find_map(|(i, p)| self.paint(n, p, &format!("textFills/{i}/color")).or_else(|| self.paint(n, p, &format!("fills/{i}/color"))))
            {
                self.line(depth + 1, &format!(".foregroundStyle({c})"));
            }
            let align = match s.align_h {
                TextAlignH::Center => ".center",
                TextAlignH::Right => ".trailing",
                _ => ".leading",
            };
            if align != ".leading" {
                self.line(depth + 1, &format!(".multilineTextAlignment({align})"));
            }
            if t.auto_resize != TextAutoResize::WidthAndHeight {
                let a = if align == ".center" {
                    ".top"
                } else if align == ".trailing" {
                    ".topTrailing"
                } else {
                    ".topLeading"
                };
                self.line(depth + 1, &format!(".frame(width: {w}, alignment: {a})"));
            }
        } else if n.kind.frame_props().is_some() || !n.children.is_empty() {
            self.stack(n, depth, of);
        } else if let NodeKind::Vector { paths, .. } = &n.kind {
            self.line(depth, "Path { p in");
            for cmd in paths.iter().flat_map(|p| &p.cmds) {
                let at = |v: &Vec2| format!("CGPoint(x: {}, y: {})", num(v.x), num(v.y));
                let step = match cmd {
                    PathCmd::MoveTo(a) => format!("p.move(to: {})", at(a)),
                    PathCmd::LineTo(a) => format!("p.addLine(to: {})", at(a)),
                    PathCmd::QuadTo(c, a) => format!("p.addQuadCurve(to: {}, control: {})", at(a), at(c)),
                    PathCmd::CubicTo(c, d, a) => format!("p.addCurve(to: {}, control1: {}, control2: {})", at(a), at(c), at(d)),
                    PathCmd::Close => "p.closeSubpath()".into(),
                };
                self.line(depth + 1, &step);
            }
            self.line(depth, "}");
            let fill = self.fill(n).unwrap_or_else(|| "Color.clear".into());
            let even = paths.iter().any(|p| p.fill_rule == FillRule::EvenOdd);
            self.line(depth + 1, &format!(".fill({fill}, style: FillStyle(eoFill: {even}))"));
            self.line(depth + 1, &frame);
        } else if let Some(Paint { kind: PaintKind::Image { image_ref, .. }, .. }) = n.fills.iter().rev().find(|p| p.visible) {
            self.line(depth, &format!("Image(\"{}\")", picture_name(doc, n, image_ref)));
            self.line(depth + 1, ".resizable()");
            self.line(depth + 1, ".scaledToFill()");
            self.line(depth + 1, &frame);
            self.line(depth + 1, &format!(".clipShape({})", self.shape(n)));
        } else {
            let fill = self.fill(n).unwrap_or_else(|| "Color.clear".into());
            self.line(depth, &self.shape(n));
            self.line(depth + 1, &format!(".fill({fill})"));
            self.line(depth + 1, &frame);
            self.border(n, depth + 1);
        }
        self.effects(n, depth + 1);
        if n.opacity < 1. {
            self.line(depth + 1, &format!(".opacity({})", num(n.opacity)));
        }
        let turn = n.transform.rotation_rad().to_degrees();
        if turn.abs() > 0.01 {
            self.line(depth + 1, &format!(".rotationEffect(.degrees({}))", num(turn)));
        }
        self.place(n, depth + 1, placed);
    }

    fn border(&mut self, n: &Node, depth: usize) {
        if n.stroke.weight <= 0. {
            return;
        }
        if let Some(c) = n.stroke.paints.iter().enumerate().rev().find_map(|(i, p)| self.paint(n, p, &format!("strokes/{i}/color"))) {
            self.line(depth, &format!(".overlay({}.strokeBorder({c}, lineWidth: {}))", self.shape(n), num(n.stroke.weight)));
        }
    }

    fn effects(&mut self, n: &Node, depth: usize) {
        for e in &n.effects {
            if let Effect::DropShadow { color, offset, radius, visible: true, .. } = e {
                let line = format!(".shadow(color: {}, radius: {}, x: {}, y: {})", color_of(*color, 1.), num(radius / 2.), num(offset.x), num(offset.y));
                self.line(depth, &line);
            }
        }
    }

    fn stack(&mut self, n: &Node, depth: usize, of: Option<&Component>) {
        let auto = n.kind.frame_props().and_then(|f| f.auto_layout);
        let (w, h) = (num(n.size.x), num(n.size.y));
        let flows = |id: &NodeId| self.kit.doc.get(*id).is_some_and(|c| !c.layout_child.absolute);
        let (inflow, out): (Vec<NodeId>, Vec<NodeId>) = n.children.iter().copied().partition(|c| auto.is_some() && flows(c));
        match auto {
            Some(al) => {
                let row = al.direction == LayoutDirection::Horizontal;
                let across = match (row, al.counter_align) {
                    (true, LayoutAlign::Center) => ".center",
                    (true, LayoutAlign::End) => ".bottom",
                    (true, _) => ".top",
                    (false, LayoutAlign::Center) => ".center",
                    (false, LayoutAlign::End) => ".trailing",
                    (false, _) => ".leading",
                };
                let between = al.primary_align == LayoutAlign::SpaceBetween;
                let spacing = if between { "0".into() } else { num(al.item_spacing) };
                self.line(depth, &format!("{}(alignment: {across}, spacing: {spacing}) {{", if row { "HStack" } else { "VStack" }));
                for (i, c) in inflow.iter().enumerate() {
                    if between && i > 0 {
                        self.line(depth + 1, "Spacer(minLength: 0)");
                    }
                    self.view(*c, depth + 1, of, false);
                }
                self.line(depth, "}");
                let p = al.padding;
                if p.iter().any(|v| *v > 0.) {
                    self.line(
                        depth + 1,
                        &format!(".padding(EdgeInsets(top: {}, leading: {}, bottom: {}, trailing: {}))", num(p[0]), num(p[3]), num(p[2]), num(p[1])),
                    );
                }
                let horizontal = |a: LayoutAlign| match a {
                    LayoutAlign::Center => 1,
                    LayoutAlign::End => 2,
                    _ => 0,
                };
                let (hx, vy) = if row {
                    (horizontal(al.primary_align), horizontal(al.counter_align))
                } else {
                    (horizontal(al.counter_align), horizontal(al.primary_align))
                };
                let place =
                    [[".topLeading", ".leading", ".bottomLeading"], [".top", ".center", ".bottom"], [".topTrailing", ".trailing", ".bottomTrailing"]][hx][vy];
                self.line(depth + 1, &format!(".frame(width: {w}, height: {h}, alignment: {place})"));
            }
            None => {
                self.line(depth, "ZStack(alignment: .topLeading) {");
                for c in &n.children {
                    self.view(*c, depth + 1, of, true);
                }
                self.line(depth, "}");
                self.line(depth + 1, &format!(".frame(width: {w}, height: {h}, alignment: .topLeading)"));
            }
        }
        if let Some(fill) = self.fill(n) {
            self.line(depth + 1, &format!(".background({}.fill({fill}))", self.shape(n)));
        }
        self.border(n, depth + 1);
        if auto.is_some() && !out.is_empty() {
            self.line(depth + 1, ".overlay(alignment: .topLeading) {");
            self.line(depth + 2, "ZStack(alignment: .topLeading) {");
            for c in &out {
                self.view(*c, depth + 3, of, true);
            }
            self.line(depth + 2, "}");
            self.line(depth + 1, "}");
        }
        if n.kind.frame_props().is_some_and(|f| f.clips_content) {
            self.line(depth + 1, &format!(".clipShape({})", self.shape(n)));
        }
    }
}

/// One SwiftUI file: the variables, a view for every component that is used and one for each layer in `roots`.
pub fn swiftui_kit(doc: &Document, roots: &[NodeId], assets: &Assets) -> String {
    let mut kit = Kit::new(doc, roots);
    for i in 0..kit.list.len() {
        let mut name = kit.list[i].name.clone();
        while SWIFT_TYPES.contains(&name.as_str()) || kit.list.iter().enumerate().any(|(j, c)| j != i && c.name == name) {
            name.push_str("View");
        }
        kit.list[i].name = name;
    }
    let mut s = Swift { kit: &kit, assets, out: String::from("import SwiftUI\n") };
    let mut colors: BTreeMap<String, String> = BTreeMap::new();
    let mut numbers: BTreeMap<String, String> = BTreeMap::new();
    for v in doc.variables.values() {
        let Some(c) = doc.variable_collections.get(&v.collection) else { continue };
        let mut value = v.values.get(&c.default_mode);
        for _ in 0..8 {
            let Some(VariableValue::Alias(id)) = value else { break };
            let next = doc.variables.get(id);
            value = next.and_then(|t| doc.variable_collections.get(&t.collection).and_then(|c| t.values.get(&c.default_mode)));
        }
        match value {
            Some(VariableValue::Color(c)) => colors.insert(token(v), color_of(*c, 1.)),
            Some(VariableValue::Number(x)) => numbers.insert(token(v), num(*x)),
            _ => None,
        };
    }
    if !colors.is_empty() {
        s.out.push_str("\nextension Color {\n");
        for (name, value) in &colors {
            s.line(1, &format!("static let {name} = {value}"));
        }
        s.out.push_str("}\n");
    }
    if !numbers.is_empty() {
        s.out.push_str("\nenum Tokens {\n");
        for (name, value) in &numbers {
            s.line(1, &format!("static let {name}: CGFloat = {value}"));
        }
        s.out.push_str("}\n");
    }
    for c in &kit.list {
        s.out.push('\n');
        s.line(0, &format!("struct {}: View {{", c.name));
        for p in &c.props {
            let (kind, default) = if p.text { ("String", swift_string(&p.default)) } else { ("Bool", p.default.clone()) };
            s.line(1, &format!("var {}: {kind} = {default}", p.name));
        }
        s.line(1, "var body: some View {");
        s.body(c.master, 2, Some(c), false);
        s.line(1, "}");
        s.line(0, "}");
    }
    let mut taken: HashSet<String> = kit.list.iter().map(|c| c.name.clone()).collect();
    for root in roots {
        let Some(n) = doc.get(*root) else { continue };
        let mut name = pascal(&n.name);
        while !taken.insert(name.clone()) || SWIFT_TYPES.contains(&name.as_str()) {
            name.push_str("Screen");
        }
        s.out.push('\n');
        s.line(0, &format!("struct {name}: View {{"));
        s.line(1, "var body: some View {");
        s.body(*root, 2, None, false);
        s.line(1, "}");
        s.line(0, "}");
    }
    s.out
}
