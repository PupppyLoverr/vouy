use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use super::save::Saves;
use super::{Do, act, args};
use crate::app::{Asked, Cx, How, Screen};
use crate::kit;
use crate::ui::text::{Align, Piece, Shaper, Wrap, baseline};
use crate::ui::{Color, Drag, Face, Ink, Inside, Kind, Node, Phase, Role, center, div, drawing, hex, input, row, scroll, text, web, white};

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Rect { x: f32, y: f32, w: f32, h: f32, r: f32 },
    Round { cx: f32, cy: f32, rx: f32, ry: f32 },
    Words { lines: Vec<(f32, f32, String)>, size: f32, weight: u16, track: f32 },
    Path { src: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub part: Part,
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub line: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pic {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub layers: Vec<Layer>,
}

fn n(node: &roxmltree::Node, key: &str) -> Option<f32> {
    node.attribute(key).and_then(|v| v.trim_end_matches("px").trim().parse().ok())
}

#[derive(Clone)]
struct Inherit {
    fill: Option<String>,
    stroke: Option<String>,
    line: f32,
    size: f32,
    weight: u16,
    track: Option<f32>,
}

fn style_of(node: &roxmltree::Node, key: &str) -> Option<String> {
    let inline = node.attribute("style").and_then(|s| s.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()));
    inline.or_else(|| node.attribute(key).map(str::to_string))
}

pub fn read(src: &str) -> Pic {
    let mut pic = Pic { x: 0., y: 0., w: 800., h: 600., layers: Vec::new() };
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(src, opts) else { return pic };
    let root = doc.root_element();
    let view: Vec<f32> = root.attribute("viewBox").map(|v| v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    if view.len() == 4 {
        (pic.x, pic.y, pic.w, pic.h) = (view[0], view[1], view[2], view[3]);
    } else {
        pic.w = n(&root, "width").unwrap_or(800.);
        pic.h = n(&root, "height").unwrap_or(600.);
    }
    let start = Inherit { fill: Some("#000000".into()), stroke: None, line: 1., size: 16., weight: 400, track: None };
    walk(src, root, &start, &view, &mut pic.layers, 0);
    pic
}

fn walk(src: &str, node: roxmltree::Node, was: &Inherit, view: &[f32], out: &mut Vec<Layer>, depth: usize) {
    if depth > 40 || out.len() > 5000 {
        return;
    }
    for kid in node.children().filter(|k| k.is_element()) {
        let tag = kid.tag_name().name();
        if matches!(tag, "defs" | "style" | "title" | "desc" | "metadata" | "clipPath" | "mask" | "linearGradient" | "radialGradient") {
            continue;
        }
        let mut s = was.clone();
        if let Some(f) = style_of(&kid, "fill") {
            s.fill = if f == "none" { None } else { Some(f) };
        }
        if let Some(f) = style_of(&kid, "stroke") {
            s.stroke = if f == "none" { None } else { Some(f) };
        }
        if let Some(v) = style_of(&kid, "stroke-width").and_then(|v| v.trim_end_matches("px").parse().ok()) {
            s.line = v;
        }
        if let Some(v) = style_of(&kid, "font-size").and_then(|v| v.trim_end_matches("px").parse().ok()) {
            s.size = v;
        }
        if let Some(v) = style_of(&kid, "font-weight").and_then(|v| match v.as_str() {
            "bold" => Some(700),
            "normal" => Some(400),
            w => w.parse().ok(),
        }) {
            s.weight = v;
        }
        if let Some(v) = style_of(&kid, "letter-spacing").and_then(|v| v.trim_end_matches("px").parse().ok()) {
            s.track = Some(v);
        }
        let part = match tag {
            "g" | "a" => {
                walk(src, kid, &s, view, out, depth + 1);
                continue;
            }
            "rect" => Part::Rect {
                x: n(&kid, "x").unwrap_or(0.),
                y: n(&kid, "y").unwrap_or(0.),
                w: n(&kid, "width").unwrap_or(0.),
                h: n(&kid, "height").unwrap_or(0.),
                r: n(&kid, "rx").or(n(&kid, "ry")).unwrap_or(0.),
            },
            "circle" => {
                let r = n(&kid, "r").unwrap_or(0.);
                Part::Round { cx: n(&kid, "cx").unwrap_or(0.), cy: n(&kid, "cy").unwrap_or(0.), rx: r, ry: r }
            }
            "ellipse" => Part::Round { cx: n(&kid, "cx").unwrap_or(0.), cy: n(&kid, "cy").unwrap_or(0.), rx: n(&kid, "rx").unwrap_or(0.), ry: n(&kid, "ry").unwrap_or(0.) },
            "text" => {
                let (x0, y0) = (n(&kid, "x").unwrap_or(0.), n(&kid, "y").unwrap_or(0.));
                let spans: Vec<roxmltree::Node> = kid.children().filter(|c| c.is_element() && c.tag_name().name() == "tspan").collect();
                let mut lines = Vec::new();
                if spans.is_empty() {
                    lines.push((x0, y0, kid.text().unwrap_or("").trim().to_string()));
                } else {
                    let mut y = y0;
                    for sp in spans {
                        y = n(&sp, "y").unwrap_or(y + n(&sp, "dy").unwrap_or(0.));
                        lines.push((n(&sp, "x").unwrap_or(x0), y, sp.text().unwrap_or("").to_string()));
                    }
                }
                Part::Words { lines, size: s.size, weight: s.weight, track: s.track.unwrap_or(-0.01 * s.size) }
            }
            "path" | "polygon" | "polyline" | "line" => {
                let body = &src[kid.range()];
                let vb = if view.len() == 4 { format!("{} {} {} {}", view[0], view[1], view[2], view[3]) } else { "0 0 800 600".into() };
                let fill = s.fill.clone().unwrap_or_else(|| "none".into());
                let stroke = s.stroke.clone().unwrap_or_else(|| "none".into());
                Part::Path {
                    src: format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}"><g fill="{fill}" stroke="{stroke}" stroke-width="{}">{body}</g></svg>"#, s.line),
                }
            }
            _ => continue,
        };
        out.push(Layer { part, fill: s.fill.clone(), stroke: s.stroke.clone(), line: s.line });
    }
}

fn paint(c: &Option<String>) -> Option<Color> {
    c.as_deref().and_then(crate::ui::shape::color)
}

pub fn wide(words: &str, size: f32, weight: u16, track: f32) -> f32 {
    let face = match weight {
        0..=449 => Face::Regular,
        450..=549 => Face::Medium,
        550..=649 => Face::SemiBold,
        _ => Face::Bold,
    };
    let ink = Ink { face, size, track, color: hex(0), italic: false, under: false, strike: false, tabular: false };
    Shaper::default().para(vec![Piece { text: words.to_string(), ink, back: None }], size, Align::Left, Wrap::Never, 1).widest
}

pub fn line_of(size: f32) -> f32 {
    (size * 1.2).round()
}

pub fn frame(l: &Layer, k: f32) -> (f32, f32, f32, f32) {
    match &l.part {
        Part::Rect { x, y, w, h, .. } => (x * k, y * k, w * k, h * k),
        Part::Round { cx, cy, rx, ry } => ((cx - rx) * k, (cy - ry) * k, rx * 2. * k, ry * 2. * k),
        Part::Words { lines, size, weight, track } => {
            let s = size * k;
            let first = lines.first().map_or(0., |l| l.1 * k);
            let last = lines.last().map_or(0., |l| l.1 * k);
            let left = lines.iter().map(|l| l.0 * k).fold(f32::MAX, f32::min);
            let right = lines.iter().map(|l| l.0 * k + wide(&l.2, s, *weight, track * k)).fold(left, f32::max);
            (left - s * 0.1, first - s * 0.855, right - left + s * 0.22, last - first + s * 1.155)
        }
        Part::Path { .. } => (0., 0., 0., 0.),
    }
}

pub fn draw(pic: &Pic, k: f32, tap: bool) -> Node {
    layers(pic, k, tap).clip()
}

fn layers(pic: &Pic, k: f32, tap: bool) -> Node {
    let mut root = div().wh(pic.w * k, pic.h * k);
    for (i, l) in pic.layers.iter().enumerate() {
        let fill = paint(&l.fill);
        let stroke = paint(&l.stroke);
        let node = match &l.part {
            Part::Rect { x, y, w, h, r } => {
                let mut d = div().abs().left((x - pic.x) * k).top((y - pic.y) * k).wh(w * k, h * k).round(r * k);
                if let Some(c) = fill {
                    d = d.bg(c);
                }
                if let Some(c) = stroke {
                    d = d.border(l.line * k, c);
                }
                d
            }
            Part::Round { cx, cy, rx, ry } => {
                let mut d = div().abs().left((cx - rx - pic.x) * k).top((cy - ry - pic.y) * k).wh(rx * 2. * k, ry * 2. * k).round(rx.max(*ry) * k);
                if let Some(c) = fill {
                    d = d.bg(c);
                }
                if let Some(c) = stroke {
                    d = d.border(l.line * k, c);
                }
                d
            }
            Part::Words { lines, size, weight, track } => {
                let s = size * k;
                let lh = line_of(s);
                let mut d = div().abs().inset(0.).color(fill.unwrap_or(hex(0))).weight(*weight).font(s, lh).track(track * k);
                for (x, y, words) in lines {
                    d = d.child(text(words.clone()).abs().left((x - pic.x) * k).top((y - pic.y) * k - baseline(s, lh)).nowrap());
                }
                d
            }
            Part::Path { src } => drawing(crate::ui::shape::read(src)).inset(0.),
        };
        let node = node.key(("layer", i));
        root = root.child(if tap && !matches!(l.part, Part::Path { .. } | Part::Words { .. }) {
            node.tap(move |s: &mut Design, cx| s.choose(cx, i))
        } else {
            node
        });
    }
    if tap {
        for (i, l) in pic.layers.iter().enumerate().filter(|(_, l)| matches!(l.part, Part::Words { .. })) {
            let (x, y, w, h) = frame(l, k);
            root = root.child(div().abs().left(x - pic.x * k).top(y - pic.y * k).wh(w, h).key(("tap", i)).say(words_of(l)).role(Role::Button).tap(move |s: &mut Design, cx| s.choose(cx, i)));
        }
    }
    root
}

pub fn words_of(l: &Layer) -> String {
    match &l.part {
        Part::Words { lines, .. } => lines.iter().map(|l| l.2.as_str()).collect::<Vec<_>>().join(" "),
        Part::Rect { .. } => "Box".into(),
        Part::Round { .. } => "Circle".into(),
        Part::Path { .. } => "Shape".into(),
    }
}

pub fn preview(svg: &str, w: f32, h: f32) -> Node {
    let pic = read(svg);
    let cover = (w / pic.w.max(1.)).max(h / pic.h.max(1.));
    let back = pic.layers.first().and_then(|l| match l.part {
        Part::Rect { x, y, w, h, .. } if x <= pic.x && y <= pic.y && x + w >= pic.x + pic.w && y + h >= pic.y + pic.h => paint(&l.fill),
        _ => None,
    });
    let Some(back) = back else { return div().inset(0.).clip().child(draw(&pic, cover, false)) };
    let k = cover.min(h / (pic.h * 0.78).max(1.));
    div().inset(0.).clip().bg(back).child(layers(&pic, k, false))
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct DesignFile {
    pub path: String,
    pub name: String,
    pub project: String,
    pub stamp: String,
    pub format: String,
    pub svg: String,
    pub html: String,
    pub width: f32,
    pub height: f32,
    pub layers: Vec<Value>,
}

pub struct Design {
    path: String,
    pub sel: Option<usize>,
    zoom: f32,
    pan: (f32, f32),
    from: (f32, f32, f32),
    saves: Saves,
    seen: Option<Arc<DesignFile>>,
    pic: Arc<Pic>,
    ids: Vec<Option<u64>>,
}

fn group(tag: &str) -> u8 {
    match tag {
        "rect" => 0,
        "circle" | "ellipse" => 1,
        "text" => 2,
        _ => 3,
    }
}

pub fn ids(pic: &Pic, layers: &[Value]) -> Vec<Option<u64>> {
    if layers.is_empty() {
        return (0..pic.layers.len() as u64).map(Some).collect();
    }
    let mut from = 0;
    pic.layers
        .iter()
        .map(|l| {
            let want = match l.part {
                Part::Rect { .. } => 0,
                Part::Round { .. } => 1,
                Part::Words { .. } => 2,
                Part::Path { .. } => 3,
            };
            let at = layers.iter().skip(from).position(|v| group(v["tag"].as_str().unwrap_or("")) == want)? + from;
            from = at + 1;
            Some(layers[at]["layer"].as_u64().unwrap_or(at as u64))
        })
        .collect()
}

impl Design {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), sel: None, zoom: 1., pan: (0., 0.), from: (1., 0., 0.), saves: Saves::default(), seen: None, pic: Arc::default(), ids: Vec::new() }
    }

    fn pic_of(&mut self, f: &Arc<DesignFile>) -> Arc<Pic> {
        if self.seen.as_ref().is_none_or(|s| !Arc::ptr_eq(s, f)) {
            let pic = read(&f.svg);
            self.ids = ids(&pic, &f.layers);
            self.pic = Arc::new(pic);
            self.seen = Some(f.clone());
        }
        self.pic.clone()
    }

    fn words_in(&self, layer: usize) -> Option<String> {
        match &self.pic.layers.get(layer)?.part {
            Part::Words { lines, .. } => Some(lines.iter().map(|l| l.2.as_str()).collect::<Vec<_>>().join("\n")),
            _ => None,
        }
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<DesignFile> {
        cx.get("studio.read", args(path))
    }

    fn saves(s: &mut Design) -> &mut Saves {
        &mut s.saves
    }

    pub fn choose(&mut self, cx: &mut Cx, i: usize) {
        self.sel = if self.sel == Some(i) { None } else { Some(i) };
        cx.tap(crate::app::Tap::Light);
        cx.dirty();
    }

    pub fn change(&mut self, cx: &mut Cx, mut edit: Value) {
        let at = edit["layer"].as_u64().unwrap_or(0) as usize;
        let Some(id) = self.ids.get(at).copied().flatten() else {
            return cx.toast("This part can't be changed here. Ask Vouy instead.");
        };
        edit["layer"] = json!(id);
        let path = self.path.clone();
        self.saves.push(cx, &path, edit, Self::saves);
    }

    fn drag(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = (self.zoom, self.pan.0, self.pan.1),
            Phase::Move => self.pan = (self.from.1 + d.dx, self.from.2 + d.dy),
            _ => {}
        }
        cx.dirty();
    }

    fn pinch(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = (self.zoom, self.pan.0, self.pan.1),
            Phase::Move => self.zoom = (self.from.0 * d.zoom).clamp(0.5, 6.),
            _ => {
                if self.zoom < 1.02 {
                    self.zoom = 1.;
                    self.pan = (0., 0.);
                }
            }
        }
        cx.dirty();
    }
}

struct Colours {
    layer: usize,
}

const SWATCHES: [(u32, &str); 12] = [
    (0xff5a36, "Orange"),
    (0xffd15c, "Yellow"),
    (0xffe9d6, "Cream"),
    (0x1b1a16, "Ink"),
    (0xffffff, "White"),
    (0x2255ff, "Blue"),
    (0x7aa2ff, "Light blue"),
    (0x34c759, "Green"),
    (0xb9ecb0, "Mint"),
    (0xffb3cf, "Pink"),
    (0x8567e0, "Purple"),
    (0x141416, "Black"),
];

impl Screen for Colours {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let layer = self.layer;
        let dots: Vec<Node> = SWATCHES
            .iter()
            .map(|(c, name)| {
                let code = format!("#{c:06x}");
                center()
                    .size(48.)
                    .round(24.)
                    .bg(hex(*c))
                    .inner(0., 0., 0., 1., white(0.2))
                    .say(*name)
                    .role(Role::Button)
                    .does(move |cx| {
                        let code = code.clone();
                        cx.back();
                        cx.under::<Design>(|s, cx| s.change(cx, json!({"layer": layer, "fill": code})));
                    })
            })
            .collect();
        kit::sheet(cx, "Colour", None, [div().grid(6, 12.).pad(4., 18., 8., 18.).kids(dots), kit::note(&t, "Changes the colour of the part you picked.").pb(6.)])
    }
}

struct Words {
    layer: usize,
    words: String,
}

impl Screen for Words {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.words.clone(), "Words")
            .multi(5)
            .font(17., 24.)
            .focus_now(true)
            .key("words")
            .typed(|s: &mut Words, _, w| s.words = w.to_string());
        let save = kit::bt(&t, "Save", kit::Look::Main).tap(|s: &mut Words, cx| {
            let (layer, words) = (s.layer, s.words.clone());
            cx.back();
            cx.under::<Design>(|d, cx| d.change(cx, json!({"layer": layer, "text": words})));
        });
        kit::sheet(cx, "Words", None, [div().mx(18.).p(14.).bg(t.fill).round(14.).child(field), row().pad(14., 18., 0., 18.).child(save)])
    }
}

struct Parts {
    names: Vec<String>,
}

impl Screen for Parts {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .names
            .iter()
            .enumerate()
            .rev()
            .map(|(i, name)| {
                kit::line(name.clone(), format!("Part {}", i + 1)).right(kit::chev(&t)).node(&t).role(Role::Button).does(move |cx| {
                    cx.back();
                    cx.under::<Design>(|s, cx| {
                        s.sel = Some(i);
                        cx.dirty();
                    });
                })
            })
            .collect();
        kit::sheet(cx, "Parts", None, [scroll().max_h(cx.room.h * 0.6).child(kit::grp(&t, rows))])
    }
}

impl Screen for Design {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        self.saves.sync(&f.stamp);
        let w = cx.room.w;
        let top = cx.room.top + 69.;
        let back = if t.dark { hex(0x1a1a1c) } else { hex(0xf0f0f2) };
        let mut stage = div().inset(0.).bg(back).key("stage").drag(|s: &mut Design, cx, d| s.drag(cx, d)).pinch(|s: &mut Design, cx, d| s.pinch(cx, d));
        let names: Vec<String>;
        if f.format == "html" {
            let mut page = web("");
            if let Inside::Leaf(Kind::Web { html, dark, .. }) = &mut page.inside {
                *html = Some(f.html.clone());
                *dark = t.dark;
            }
            let h = (w - 32.) * if f.width > 0. { f.height / f.width } else { 1. };
            stage = stage.child(page.abs().left(16.).top(top).wh(w - 32., h).round(4.).clip());
            names = Vec::new();
        } else {
            let pic = self.pic_of(&f);
            let k = (w - 32.) / pic.w.max(1.) * self.zoom;
            let (x, y) = (16. + self.pan.0 - (w - 32.) * (self.zoom - 1.) / 2., top + self.pan.1);
            let mut art = div().abs().left(x).top(y).round(4.).clip().child(draw(&pic, k, true)).key("art");
            art = art.wh(pic.w * k, pic.h * k);
            stage = stage.child(art);
            if let Some(l) = self.sel.and_then(|i| pic.layers.get(i)) {
                let (lx, ly, lw, lh) = frame(l, k);
                let (bx, by) = (x + lx - pic.x * k, y + ly - pic.y * k);
                let knob = |n: Node| n.size(10.).bg(white(1.)).border(2., t.info).round(2.);
                stage = stage.child(
                    div()
                        .abs()
                        .left(bx)
                        .top(by)
                        .wh(lw, lh)
                        .key("pick")
                        .child(div().abs().inset(0.).border(2., t.info))
                        .child(knob(div().abs().left(-4.).top(-4.)))
                        .child(knob(div().abs().right(-4.).top(-4.)))
                        .child(knob(div().abs().left(-4.).bottom(-4.)))
                        .child(knob(div().abs().right(-4.).bottom(-4.))),
                );
            }
            names = pic.layers.iter().map(words_of).collect();
        }
        let fade = div().abs().left(0.).right(0.).top(cx.room.h - 206.).bottom(0.).gradient(180., &[(0., t.bg.alpha(0.)), (90. / 206., t.bg), (1., t.bg)]).key("fade");
        let path = self.path.clone();
        let sel = self.sel;
        let above = (f.format != "html").then(|| {
            let names2 = names.clone();
            let pics = cx.room.w >= 360.;
            let pic = |name: &'static str| if pics { name } else { "" };
            row()
                .gap(8.)
                .child(super::chip(&t, pic("palette"), "Colours").tap(|s: &mut Design, cx| match s.sel {
                    Some(layer) => cx.present(Colours { layer }, How::Sheet),
                    None => cx.toast("Tap a part first"),
                }))
                .child(super::chip(&t, pic("st-text"), "Type").tap(|s: &mut Design, cx| {
                    let layer = s.sel.or_else(|| s.pic.layers.iter().position(|l| matches!(l.part, Part::Words { .. })));
                    let Some(layer) = layer else { return cx.toast("There are no words in this design") };
                    match s.words_in(layer) {
                        Some(words) => cx.present(Words { layer, words }, How::Sheet),
                        None => cx.toast("Tap some words first"),
                    }
                }))
                .child(super::chip(&t, pic("layers"), "Parts").does(move |cx| cx.present(Parts { names: names2.clone() }, How::Sheet)))
        });
        let title = if f.name.is_empty() { super::stem(&self.path) } else { f.name.clone() };
        let part = sel.and_then(|i| names.get(i).cloned());
        let about = match &part {
            Some(p) => format!("On the {title} design, the part \"{p}\": "),
            None => format!("On the {title} design, "),
        };
        let menu: Vec<(&'static str, String, Do)> = vec![
            ("chat", if part.is_some() { "Comment on this part".into() } else { "Comment".into() }, super::ask_vouy(&path, &about)),
            ("expand", "Fit to screen".into(), act(|cx| _ = cx.under::<Design>(|s, cx| {
                s.zoom = 1.;
                s.pan = (0., 0.);
                cx.dirty();
            }))),
            ("download", "Export".into(), super::export(&path, None)),
        ];
        let sub = if f.project.is_empty() { "Design".into() } else { format!("Design in {}", f.project) };
        div()
            .bg(t.bg)
            .child(stage)
            .child(fade)
            .child(super::haze(cx))
            .child(super::bar(cx, &title, &sub, super::export(&self.path, None), super::more(menu)))
            .child(super::bare_foot(cx, "Tell Vouy what to change", super::ask_vouy(&self.path, &about), above))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_layers() {
        let svg = super::super::demo::svg(&[
            super::super::demo::Layer::Rect { w: 10., h: 20., r: 2., fill: "#ff0000".into() },
            super::super::demo::Layer::Text { x: 4., lines: vec![(10., "Hi".into()), (20., "there".into())], size: 8., weight: 700, track: 0., fill: "#fff".into() },
        ]);
        let pic = read(&svg);
        assert_eq!(pic.w, 716.);
        assert_eq!(pic.layers.len(), 2);
        assert_eq!(pic.layers[0].fill.as_deref(), Some("#ff0000"));
        assert_eq!(words_of(&pic.layers[1]), "Hi there");
        match &pic.layers[1].part {
            Part::Words { size, weight, lines, .. } => {
                assert_eq!((*size, *weight), (8., 700));
                assert_eq!(lines[1].1, 20.);
            }
            _ => panic!("not words"),
        }
    }
}
