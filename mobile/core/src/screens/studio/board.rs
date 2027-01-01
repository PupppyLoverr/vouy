use kurbo::{Affine, BezPath, Ellipse, Point, RoundedRect, Shape as _};
use serde_json::{Value, json};

use super::save::Saves;
use super::{Do, act, args};
use crate::app::{Asked, Cx, Screen, Theme};
use crate::ui::shape::flat;
use crate::ui::{Color, Drag, Node, Paint, Phase, Shape, Stroke, col, div, drawing, hex, input, row, text};

pub fn hex_of(color: &str) -> String {
    match color {
        "ink" => "#ededed",
        "red" => "#ffb3cf",
        "orange" => "#ffb27a",
        "yellow" => "#ffd84d",
        "green" => "#b9ecb0",
        "blue" => "#9ad7ff",
        "purple" => "#c9b6ff",
        other if other.starts_with('#') => other,
        _ => "#ededed",
    }
    .into()
}

pub fn apply(items: &mut Vec<Value>, edit: &Value) {
    for id in edit["remove"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        items.retain(|i| i["id"] != id);
    }
    for ch in edit["change"].as_array().into_iter().flatten() {
        if let Some(item) = items.iter_mut().find(|i| i["id"] == ch["id"])
            && let (Value::Object(to), Value::Object(from)) = (item, ch)
        {
            for (k, v) in from {
                if v.is_null() {
                    to.remove(k);
                } else {
                    to.insert(k.clone(), v.clone());
                }
            }
            if let Some(c) = from.get("color").and_then(Value::as_str) {
                to.insert("hex".into(), json!(hex_of(c)));
            }
        }
    }
    for add in edit["add"].as_array().into_iter().flatten() {
        let mut add = add.clone();
        if add["id"].as_str().is_none_or(|id| items.iter().any(|i| i["id"] == id)) {
            add["id"] = json!(next_id(items));
        }
        let color = add["color"].as_str().unwrap_or("ink").to_string();
        if add["hex"].as_str().is_none() {
            add["hex"] = json!(hex_of(&color));
        }
        add["color"] = json!(color);
        if matches!(add["kind"].as_str(), Some("note" | "box" | "ellipse" | "text")) {
            if add["w"].is_null() {
                add["w"] = json!(276);
            }
            if add["h"].is_null() {
                add["h"] = json!(200);
            }
        }
        items.push(add);
    }
}

pub fn next_id(items: &[Value]) -> String {
    let n = items.iter().filter_map(|i| i["id"].as_str()?.strip_prefix('i')?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
    format!("i{n}")
}

fn num(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.) as f32
}

fn pts(v: &Value) -> Vec<(f32, f32)> {
    v.as_array().into_iter().flatten().map(|p| (num(&p[0]), num(&p[1]))).collect()
}

fn bounds(i: &Value) -> (f32, f32, f32, f32) {
    match i["kind"].as_str() {
        Some("arrow") => {
            let (a, b) = ((num(&i["from"][0]), num(&i["from"][1])), (num(&i["to"][0]), num(&i["to"][1])));
            (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
        }
        Some("pen") => {
            let p = pts(&i["points"]);
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for (x, y) in &p {
                (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
            }
            if p.is_empty() { (0., 0., 0., 0.) } else { (x0, y0, x1 - x0, y1 - y0) }
        }
        _ => (num(&i["x"]), num(&i["y"]), num(&i["w"]), num(&i["h"])),
    }
}

pub fn moved(i: &Value, dx: f32, dy: f32) -> Value {
    let r = |v: f32| (v * 10.).round() / 10.;
    match i["kind"].as_str() {
        Some("arrow") => json!({"id": i["id"], "from": [r(num(&i["from"][0]) + dx), r(num(&i["from"][1]) + dy)], "to": [r(num(&i["to"][0]) + dx), r(num(&i["to"][1]) + dy)]}),
        Some("pen") => json!({"id": i["id"], "points": pts(&i["points"]).iter().map(|(x, y)| json!([r(x + dx), r(y + dy)])).collect::<Vec<_>>()}),
        _ => json!({"id": i["id"], "x": r(num(&i["x"]) + dx), "y": r(num(&i["y"]) + dy)}),
    }
}

fn back(i: &Value) -> Value {
    match i["kind"].as_str() {
        Some("arrow") => json!({"id": i["id"], "from": i["from"], "to": i["to"]}),
        Some("pen") => json!({"id": i["id"], "points": i["points"]}),
        _ => json!({"id": i["id"], "x": i["x"], "y": i["y"]}),
    }
}

#[derive(Clone, Copy)]
pub struct View {
    pub z: f32,
    pub x: f32,
    pub y: f32,
}

impl View {
    fn at(&self, x: f32, y: f32) -> Point {
        Point::new(f64::from(x * self.z + self.x), f64::from(y * self.z + self.y))
    }

    fn board(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.x) / self.z, (y - self.y) / self.z)
    }
}

fn line(path: &BezPath, color: Color, width: f32) -> Stroke {
    Stroke { points: flat(path, Affine::IDENTITY), fill: Paint::None, line: Paint::Fixed { color }, width, round: true, even_odd: false, opacity: 1., dash: Vec::new() }
}

fn smooth(v: &View, p: &[(f32, f32)]) -> BezPath {
    let mut b = BezPath::new();
    let Some(first) = p.first() else { return b };
    b.move_to(v.at(first.0, first.1));
    if p.len() == 2 {
        b.line_to(v.at(p[1].0, p[1].1));
        return b;
    }
    for w in p.windows(2).skip(1) {
        let (a, c) = (v.at(w[0].0, w[0].1), v.at(w[1].0, w[1].1));
        b.quad_to(a, a.midpoint(c));
    }
    if let Some(last) = p.last() {
        b.line_to(v.at(last.0, last.1));
    }
    b
}

fn arrow(v: &View, a: (f32, f32), b: (f32, f32)) -> BezPath {
    let (p0, p1) = (v.at(a.0, a.1), v.at(b.0, b.1));
    let d = p1 - p0;
    let mut path = BezPath::new();
    path.move_to(p0);
    let flat_x = d.x.abs() >= d.y.abs();
    let dir = if flat_x { kurbo::Vec2::new(d.x.signum(), 0.) } else { kurbo::Vec2::new(0., d.y.signum()) };
    if (flat_x && d.y.abs() < 0.5) || (!flat_x && d.x.abs() < 0.5) {
        path.line_to(p1);
    } else if flat_x {
        path.curve_to(Point::new(p0.x + d.x * 0.55, p0.y), Point::new(p1.x - d.x * 0.5, p1.y), p1);
    } else {
        path.curve_to(Point::new(p0.x, p0.y + d.y * 0.42), Point::new(p1.x, p1.y - d.y * 0.44), p1);
    }
    let k = f64::from(v.z) * 2.;
    let tip = p1 + dir * (0.5 * k);
    let perp = kurbo::Vec2::new(-dir.y, dir.x);
    path.move_to(tip - dir * (5. * k) + perp * (3.5 * k));
    path.line_to(tip);
    path.line_to(tip - dir * (5. * k) - perp * (3.5 * k));
    path
}

pub fn strokes(t: &Theme, items: &[Value], v: &View, skip: Option<&str>) -> Vec<Stroke> {
    let w = 4. * v.z;
    let mut out = Vec::new();
    for i in items {
        if skip.is_some_and(|s| i["id"] == s) {
            continue;
        }
        let ink = ink(t.dark, super::color(i["hex"].as_str().unwrap_or(""), t.text));
        match i["kind"].as_str() {
            Some("arrow") => out.push(line(&arrow(v, (num(&i["from"][0]), num(&i["from"][1])), (num(&i["to"][0]), num(&i["to"][1]))), ink, w)),
            Some("pen") => out.push(line(&smooth(v, &pts(&i["points"])), ink, w)),
            Some("box") => {
                let (x, y, bw, bh) = bounds(i);
                let a = v.at(x, y);
                let r = f64::from(i["r"].as_f64().map_or(8., |r| r as f32) * v.z).min(f64::from(bw.min(bh) * v.z) / 2.);
                let rect = RoundedRect::new(a.x, a.y, a.x + f64::from(bw * v.z), a.y + f64::from(bh * v.z), r).to_path(0.05);
                let mut s = line(&rect, ink, w);
                if i["fill"].as_bool().unwrap_or(false) {
                    s.fill = Paint::Fixed { color: ink.alpha(0.25) };
                }
                out.push(s);
            }
            Some("ellipse") => {
                let (x, y, bw, bh) = bounds(i);
                let c = v.at(x + bw / 2., y + bh / 2.);
                let e = Ellipse::new(c, (f64::from(bw * v.z / 2.), f64::from(bh * v.z / 2.)), 0.).to_path(0.05);
                out.push(line(&e, ink, w));
            }
            _ => {}
        }
    }
    out
}

pub fn ink(dark: bool, c: Color) -> Color {
    let (r, g, b) = c.parts();
    let light = (0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b)) / 255.;
    if dark || light < 0.6 {
        return c;
    }
    let grey = r.abs_diff(g) < 24 && g.abs_diff(b) < 24;
    c.mix(hex(0x1b1a16), if grey { 0.8 } else { 0.35 })
}

pub fn notes(items: &[Value], v: &View, small: bool, dark: bool) -> Vec<Node> {
    let mut out = Vec::new();
    for i in items {
        let kind = i["kind"].as_str().unwrap_or("");
        if !matches!(kind, "note" | "text") {
            continue;
        }
        let (x, y, w, h) = bounds(i);
        let a = v.at(x, y);
        let fill = super::color(i["hex"].as_str().unwrap_or(""), hex(0xffd84d));
        let words = i["text"].as_str().unwrap_or("").to_string();
        let z = v.z;
        let n = if kind == "note" {
            div().abs().left(a.x as f32).top(a.y as f32).wh(w * z, h * z).bg(fill).round(12. * z).pad(24. * z, 26. * z, 24. * z, 26. * z).color(hex(0x1b1a16)).clip()
        } else {
            div().abs().left(a.x as f32).top(a.y as f32).w(w * z).color(ink(dark, fill))
        };
        let n = if small { n } else { n.child(text(words).font(32. * z, 42. * z).weight(500).track(-0.01 * 32. * z)) };
        out.push(n.keep_look().key(("note", i["id"].as_str().unwrap_or(""))));
    }
    out
}

pub fn svg(items: &[Value]) -> String {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in items {
        let (x, y, w, h) = bounds(i);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h));
    }
    if x0 > x1 {
        (x0, y0, x1, y1) = (0., 0., 800., 600.);
    }
    let v = View { z: 1., x: 40. - x0, y: 40. - y0 };
    let t = crate::app::DARK;
    let mut out = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}"><rect width="100%" height="100%" fill="#141416"/>"##, x1 - x0 + 80., y1 - y0 + 80.);
    for s in strokes(&t, items, &v, None) {
        let c = match s.line {
            Paint::Fixed { color } => color.css(),
            _ => "#ededed".into(),
        };
        out.push_str(&format!(r#"<path d="{}" fill="none" stroke="{c}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>"#, crate::ui::shape::path_data(&s.points)));
    }
    for i in items.iter().filter(|i| matches!(i["kind"].as_str(), Some("note" | "text"))) {
        let (x, y, w, h) = bounds(i);
        let c = i["hex"].as_str().unwrap_or("#ffd84d");
        let words = i["text"].as_str().unwrap_or("").replace('&', "&amp;").replace('<', "&lt;");
        let (ax, ay) = (x + v.x, y + v.y);
        if i["kind"] == "note" {
            out.push_str(&format!(r##"<rect x="{ax}" y="{ay}" width="{w}" height="{h}" rx="12" fill="{c}"/><text x="{}" y="{}" font-family="Geist" font-size="32" font-weight="500" fill="#1b1a16">{words}</text>"##, ax + 26., ay + 56.));
        } else {
            out.push_str(&format!(r#"<text x="{ax}" y="{}" font-family="Geist" font-size="32" font-weight="500" fill="{c}">{words}</text>"#, ay + 32.));
        }
    }
    out.push_str("</svg>");
    out
}

pub fn preview(t: &Theme, p: &Value, w: f32, h: f32) -> Node {
    let items: Vec<Value> = p["items"].as_array().cloned().unwrap_or_default();
    let b = &p["box"];
    let (bx, by, bw, bh) = (num(&b[0]), num(&b[1]), num(&b[2]).max(1.), num(&b[3]).max(1.));
    let z = ((w - 40.) / bw).min(2. * (h - 24.) / bh);
    let v = View { z, x: 12. - bx * z, y: 12. - by * z };
    let shape = Shape { id: 0, x: 0., y: 0., w, h, strokes: strokes(t, &items, &v, None) };
    div().inset(0.).clip().child(dots(grid(w, h, 11., if t.dark { hex(0x34343a) } else { hex(0xd4d4da) }), 11., 0., 0.)).child(drawing(shape).inset(0.)).kids(notes(&items, &v, z < 0.25, t.dark))
}

fn grid(w: f32, h: f32, step: f32, color: Color) -> Shape {
    let mut p = Vec::new();
    let (gw, gh) = (w + step * 2., h + step * 2.);
    let mut y = step / 2.;
    while y < gh {
        let mut x = step / 2.;
        while x < gw {
            let e = kurbo::Circle::new((f64::from(x), f64::from(y)), 1.).to_path(0.2);
            p.extend(flat(&e, Affine::IDENTITY));
            x += step;
        }
        y += step;
    }
    let s = Stroke { points: p, fill: Paint::Fixed { color }, line: Paint::None, width: 0., round: false, even_odd: false, opacity: 1., dash: Vec::new() };
    Shape { id: 0, x: 0., y: 0., w: gw, h: gh, strokes: vec![s] }
}

fn dots(grid: Shape, step: f32, ox: f32, oy: f32) -> Node {
    let (w, h) = (grid.w, grid.h);
    div().abs().left(ox.rem_euclid(step) - step).top(oy.rem_euclid(step) - step).wh(w, h).key("dots").child(drawing(grid).inset(0.))
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Select,
    Pen,
    Note,
    Shape,
    Arrow,
}

#[derive(serde::Deserialize, Default, Clone)]
#[serde(default)]
pub struct BoardFile {
    pub path: String,
    pub name: String,
    pub title: String,
    pub project: String,
    pub stamp: String,
    pub items: Vec<Value>,
    #[serde(rename = "box", deserialize_with = "crate::kit::or_default")]
    pub area: Vec<f32>,
}

pub struct Board {
    path: String,
    tool: Tool,
    view: Option<View>,
    pinch: Option<(View, f32, f32)>,
    start: View,
    sel: Option<String>,
    moving: Option<(String, f32, f32)>,
    making: Vec<(f32, f32)>,
    writing: Option<String>,
    undo: Vec<Value>,
    saves: Saves,
    colour: usize,
    grid: Option<([u32; 4], Shape)>,
}

const COLOURS: [&str; 4] = ["yellow", "blue", "red", "green"];

impl Board {
    pub fn new(path: &str) -> Self {
        Self {
            path: path.into(),
            tool: Tool::Select,
            view: None,
            pinch: None,
            start: View { z: 1., x: 0., y: 0. },
            sel: None,
            moving: None,
            making: Vec::new(),
            writing: None,
            undo: Vec::new(),
            saves: Saves::default(),
            colour: 0,
            grid: None,
        }
    }

    fn grid(&mut self, w: f32, h: f32, step: f32, color: Color) -> Shape {
        let key = [w.to_bits(), h.to_bits(), step.max(4.).to_bits(), color.0];
        match &self.grid {
            Some((k, g)) if *k == key => g.clone(),
            _ => {
                let g = grid(w, h, step.max(4.), color);
                self.grid = Some((key, g.clone()));
                g
            }
        }
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<BoardFile> {
        cx.get("studio.read", args(path))
    }

    fn edit(&mut self, cx: &mut Cx, edit: Value, undo: Option<Value>) {
        let key = args(&self.path);
        let e2 = edit.clone();
        cx.guess("studio.read", &key, move |v| {
            let mut items: Vec<Value> = v["items"].as_array().cloned().unwrap_or_default();
            apply(&mut items, &e2);
            v["items"] = json!(items);
        });
        if let Some(u) = undo {
            self.undo.push(u);
            if self.undo.len() > 60 {
                self.undo.remove(0);
            }
        }
        let path = self.path.clone();
        self.saves.push(cx, &path, edit);
    }

    fn fit(&mut self, cx: &Cx, f: &BoardFile) -> View {
        if let Some(v) = self.view {
            return v;
        }
        let (bx, by, bw, bh) = match f.area.as_slice() {
            [x, y, w, h] => (*x, *y, w.max(1.), h.max(1.)),
            _ => (0., 0., cx.room.w, 1.),
        };
        let wide = cx.room.w >= 700.;
        let tall = if wide { (cx.room.h - cx.room.top - 285.) / bh } else { f32::MAX };
        let z = (((cx.room.w - 36.) / bw * 20.).round() / 20.).min((cx.room.w - 8.) / bw).min(tall).clamp(0.1, 1.);
        let left = if wide { ((cx.room.w - bw * z) / 2.).max(19.) } else { 19. };
        let v = View { z, x: left - bx * z, y: cx.room.top + 75. - by * z };
        self.view = Some(v);
        v
    }

    fn canvas_drag(&mut self, cx: &mut Cx, d: Drag) {
        let Some(v) = self.view else { return };
        let (bx, by) = v.board(d.x, d.y);
        match (self.tool, d.phase) {
            (Tool::Select | Tool::Note, Phase::Start) => {
                self.start = v;
                self.write_done(cx);
                self.sel = None;
            }
            (Tool::Select | Tool::Note, Phase::Move) => {
                self.view = Some(View { z: v.z, x: self.start.x + d.dx, y: self.start.y + d.dy });
            }
            (_, Phase::Start) => self.making = vec![(bx, by)],
            (Tool::Pen, Phase::Move) => {
                if self.making.last().is_none_or(|l| (l.0 - bx).hypot(l.1 - by) * v.z > 3.) {
                    self.making.push((bx, by));
                }
            }
            (Tool::Shape | Tool::Arrow, Phase::Move) => {
                self.making.truncate(1);
                self.making.push((bx, by));
            }
            (_, Phase::End) => self.finish(cx),
            (_, Phase::Cancel) => self.making.clear(),
        }
        cx.dirty();
    }

    fn finish(&mut self, cx: &mut Cx) {
        let made = std::mem::take(&mut self.making);
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let id = next_id(&f.items);
        let r = |v: f32| v.round();
        let item = match (self.tool, made.as_slice()) {
            (Tool::Pen, p) if p.len() > 1 => json!({"id": id, "kind": "pen", "points": p.iter().map(|(x, y)| json!([r(*x), r(*y)])).collect::<Vec<_>>(), "color": "ink"}),
            (Tool::Shape, [a, b, ..]) if (a.0 - b.0).abs() > 8. && (a.1 - b.1).abs() > 8. => {
                json!({"id": id, "kind": "box", "x": r(a.0.min(b.0)), "y": r(a.1.min(b.1)), "w": r((a.0 - b.0).abs()), "h": r((a.1 - b.1).abs()), "color": "ink"})
            }
            (Tool::Arrow, [a, b, ..]) if (a.0 - b.0).hypot(a.1 - b.1) > 12. => json!({"id": id, "kind": "arrow", "from": [r(a.0), r(a.1)], "to": [r(b.0), r(b.1)], "color": "ink"}),
            _ => return,
        };
        self.sel = Some(id.clone());
        self.edit(cx, json!({"add": [item]}), Some(json!({"remove": [id]})));
    }

    fn pinch(&mut self, cx: &mut Cx, d: Drag) {
        let Some(v) = self.view else { return };
        match d.phase {
            Phase::Start => self.pinch = Some((v, d.x, d.y)),
            Phase::Move => {
                if let Some((v0, cx0, cy0)) = self.pinch {
                    let z = (v0.z * d.zoom).clamp(0.08, 4.);
                    let k = z / v0.z;
                    self.view = Some(View { z, x: d.x - (cx0 - v0.x) * k, y: d.y - (cy0 - v0.y) * k });
                }
            }
            _ => self.pinch = None,
        }
        cx.dirty();
    }

    fn item_drag(&mut self, cx: &mut Cx, id: &str, d: Drag) {
        let Some(v) = self.view else { return };
        match d.phase {
            Phase::Start => {
                self.sel = Some(id.to_string());
                self.moving = Some((id.to_string(), 0., 0.));
            }
            Phase::Move => self.moving = Some((id.to_string(), d.dx / v.z, d.dy / v.z)),
            Phase::End => {
                if let Some((id, dx, dy)) = self.moving.take()
                    && (dx.abs() > 0.5 || dy.abs() > 0.5)
                    && let Some(f) = Self::data(cx, &self.path).data
                    && let Some(item) = f.items.iter().find(|i| i["id"] == id.as_str())
                {
                    self.edit(cx, json!({"change": [moved(item, dx, dy)]}), Some(json!({"change": [back(item)]})));
                }
            }
            Phase::Cancel => self.moving = None,
        }
        cx.dirty();
    }

    fn add_note(&mut self, cx: &mut Cx) {
        let (Some(v), Some(f)) = (self.view, Self::data(cx, &self.path).data) else { return };
        let (x, y) = v.board(cx.room.w / 2. - 69., cx.room.h * 0.36);
        let id = next_id(&f.items);
        let colour = COLOURS[self.colour % COLOURS.len()];
        self.colour += 1;
        let item = json!({"id": id, "kind": "note", "x": x.round(), "y": y.round(), "w": 276, "h": 200, "text": "", "color": colour, "fill": true});
        self.sel = Some(id.clone());
        self.writing = Some(String::new());
        self.tool = Tool::Select;
        self.edit(cx, json!({"add": [item]}), Some(json!({"remove": [id]})));
    }

    fn write_done(&mut self, cx: &mut Cx) {
        let (Some(words), Some(id)) = (self.writing.take(), self.sel.clone()) else { return };
        cx.blur();
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let Some(item) = f.items.iter().find(|i| i["id"] == id.as_str()) else { return };
        if item["text"].as_str() == Some(words.as_str()) {
            return;
        }
        let old = item["text"].clone();
        self.edit(cx, json!({"change": [{"id": id, "text": words}]}), Some(json!({"change": [{"id": id, "text": old}]})));
    }

    fn delete(&mut self, cx: &mut Cx) {
        let Some(id) = self.sel.take() else { return };
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let Some(item) = f.items.iter().find(|i| i["id"] == id.as_str()).cloned() else { return };
        self.writing = None;
        self.edit(cx, json!({"remove": [id]}), Some(json!({"add": [item]})));
    }

    fn recolour(&mut self, cx: &mut Cx) {
        let Some(id) = self.sel.clone() else { return };
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let Some(item) = f.items.iter().find(|i| i["id"] == id.as_str()) else { return };
        let all = ["ink", "yellow", "blue", "red", "green", "purple", "orange"];
        let now = item["color"].as_str().unwrap_or("ink");
        let at = all.iter().position(|c| *c == now).map_or(0, |i| (i + 1) % all.len());
        let old = item["color"].clone();
        self.edit(cx, json!({"change": [{"id": id, "color": all[at]}]}), Some(json!({"change": [{"id": id, "color": old}]})));
    }

    fn undo(&mut self, cx: &mut Cx) {
        match self.undo.pop() {
            Some(e) => {
                self.sel = None;
                self.edit(cx, e, None);
            }
            None => cx.toast("Nothing to undo"),
        }
    }

    fn pick_tool(&mut self, cx: &mut Cx, tool: Tool) {
        if tool == Tool::Note {
            return self.add_note(cx);
        }
        self.tool = tool;
        self.sel = None;
        cx.dirty();
    }
}

impl Screen for Board {
    fn close(&mut self, cx: &mut Cx) {
        self.write_done(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        self.saves.sync(&f.stamp);
        let v = self.fit(cx, &f);
        let (w, h) = (cx.room.w, cx.room.h);
        let mut items = f.items.clone();
        if let Some((id, dx, dy)) = &self.moving
            && let Some(i) = items.iter_mut().find(|i| i["id"] == id.as_str())
        {
            let ch = moved(i, *dx, *dy);
            if let (Value::Object(to), Value::Object(from)) = (i, ch) {
                to.extend(from);
            }
        }
        if !self.making.is_empty() {
            let m = &self.making;
            let temp = match self.tool {
                Tool::Pen => Some(json!({"id": "_", "kind": "pen", "points": m.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(), "hex": "#ededed"})),
                Tool::Shape if m.len() > 1 => {
                    Some(json!({"id": "_", "kind": "box", "x": m[0].0.min(m[1].0), "y": m[0].1.min(m[1].1), "w": (m[0].0 - m[1].0).abs(), "h": (m[0].1 - m[1].1).abs(), "hex": "#ededed"}))
                }
                Tool::Arrow if m.len() > 1 => Some(json!({"id": "_", "kind": "arrow", "from": [m[0].0, m[0].1], "to": [m[1].0, m[1].1], "hex": "#ededed"})),
                _ => None,
            };
            items.extend(temp);
        }
        let back = if t.dark { hex(0x141416) } else { hex(0xf6f6f7) };
        let ink_dots = if t.dark { hex(0x3a3a41) } else { hex(0xd4d4da) };
        let shape = Shape { id: 0, x: 0., y: 0., w, h, strokes: strokes(&t, &items, &v, None) };
        let mut canvas = div()
            .inset(0.)
            .bg(back)
            .clip()
            .key("canvas")
            .child(dots(self.grid(w, h, 44. * v.z, ink_dots), (44. * v.z).max(4.), v.x, v.y))
            .child(div().abs().left(0.).right(0.).top(h - 244.).bottom(0.).gradient(180., &[(0., t.bg.alpha(0.)), (116. / 244., t.bg), (1., t.bg)]).key("fade"))
            .child(drawing(shape).inset(0.).key("ink"))
            .kids(notes(&items, &v, false, t.dark))
            .drag(|s: &mut Board, cx, d| s.canvas_drag(cx, d))
            .pinch(|s: &mut Board, cx, d| s.pinch(cx, d));
        if self.tool == Tool::Select {
            for i in &items {
                let Some(id) = i["id"].as_str().map(str::to_string) else { continue };
                if id == "_" || i["kind"] == "unknown" {
                    continue;
                }
                let (x, y, bw, bh) = bounds(i);
                let a = v.at(x, y);
                let pad = 10.;
                let (id2, id3) = (id.clone(), id.clone());
                let on = self.sel.as_deref() == Some(id.as_str());
                let mut hit = div()
                    .abs()
                    .left(a.x as f32 - pad)
                    .top(a.y as f32 - pad)
                    .wh(bw * v.z + pad * 2., bh * v.z + pad * 2.)
                    .key(("hit", id.clone()))
                    .say(i["text"].as_str().filter(|s| !s.is_empty()).unwrap_or(i["kind"].as_str().unwrap_or("item")).to_string())
                    .drag(move |s: &mut Board, cx, d| s.item_drag(cx, &id2, d))
                    .tap(move |s: &mut Board, cx| {
                        if s.sel.as_deref() == Some(id3.as_str()) && s.writing.is_none() {
                            let words = Self::data(cx, &s.path).data.and_then(|f| f.items.iter().find(|i| i["id"] == id3.as_str()).and_then(|i| i["text"].as_str().map(str::to_string)));
                            if let Some(words) = words {
                                s.writing = Some(words);
                            }
                        } else {
                            s.write_done(cx);
                            s.sel = Some(id3.clone());
                        }
                        cx.dirty();
                    });
                if on {
                    hit = hit.border(2., t.info).round(4.);
                    if let Some(words) = &self.writing
                        && matches!(i["kind"].as_str(), Some("note" | "text"))
                    {
                        let z = v.z;
                        hit = hit.child(
                            input(words.clone(), "Write a note")
                                .multi(6)
                                .abs()
                                .left(pad + 26. * z)
                                .top(pad + 24. * z)
                                .w(bw * z - 52. * z)
                                .h(bh * z - 48. * z)
                                .font(32. * z, 42. * z)
                                .weight(500)
                                .color(if i["kind"] == "note" { hex(0x1b1a16) } else { ink(t.dark, super::color(i["hex"].as_str().unwrap_or(""), t.text)) })
                                .focus_now(true)
                                .key("write")
                                .typed(|s: &mut Board, _, w| s.writing = Some(w.to_string())),
                        );
                    }
                }
                canvas = canvas.child(hit);
            }
        }
        let tools = super::tools(&t, [
            super::tool(&t, "st-select", "Select", self.tool == Tool::Select).tap(|s: &mut Board, cx| s.pick_tool(cx, Tool::Select)),
            super::tool(&t, "st-pen", "Draw", self.tool == Tool::Pen).tap(|s: &mut Board, cx| s.pick_tool(cx, Tool::Pen)),
            super::tool(&t, "st-note", "Note", false).tap(|s: &mut Board, cx| s.pick_tool(cx, Tool::Note)),
            super::tool(&t, "st-box", "Shape", self.tool == Tool::Shape).tap(|s: &mut Board, cx| s.pick_tool(cx, Tool::Shape)),
            super::tool(&t, "st-arrow", "Arrow", self.tool == Tool::Arrow).tap(|s: &mut Board, cx| s.pick_tool(cx, Tool::Arrow)),
            super::tool(&t, "undo", "Undo", false).tap(|s: &mut Board, cx| s.undo(cx)),
        ]);
        let picked = self.sel.as_deref().and_then(|id| items.iter().find(|i| i["id"] == id));
        let above = if let Some(item) = picked {
            let editing = self.writing.is_some();
            let words = matches!(item["kind"].as_str(), Some("note" | "text"));
            col().items_center().gap(8.).child(
                row()
                    .gap(8.)
                    .when(words, |r| r.child(super::chip(&t, if editing { "check" } else { "edit" }, if editing { "Done" } else { "Write" }).tap(move |s: &mut Board, cx| {
                        if s.writing.is_some() {
                            s.write_done(cx);
                        } else {
                            let words = Self::data(cx, &s.path).data.and_then(|f| f.items.iter().find(|i| Some(i["id"].as_str().unwrap_or("")) == s.sel.as_deref()).map(|i| i["text"].as_str().unwrap_or("").to_string()));
                            s.writing = words;
                        }
                        cx.dirty();
                    })))
                    .child(super::chip(&t, "palette", "Colour").tap(|s: &mut Board, cx| s.recolour(cx)))
                    .child(super::chip(&t, "trash", "Delete").tap(|s: &mut Board, cx| s.delete(cx))),
            ).child(tools)
        } else {
            tools
        };
        let path = self.path.clone();
        let menu: Vec<(&'static str, String, Do)> = vec![
            ("expand", "Fit to screen".into(), act(|cx| _ = cx.under::<Board>(|s, cx| {
                s.view = None;
                cx.dirty();
            }))),
            ("download", "Export as SVG".into(), super::export(&path, Some("svg"))),
            ("share", "Share the file".into(), super::export(&path, None)),
        ];
        let title = if !f.title.is_empty() { f.title.clone() } else if !f.name.is_empty() { f.name.clone() } else { super::stem(&self.path) };
        let sub = if f.project.is_empty() { "Whiteboard".into() } else { format!("Whiteboard in {}", f.project) };
        let ask = super::ask_vouy(&self.path, &format!("On the {title} whiteboard, "));
        div()
            .bg(t.bg)
            .child(canvas)
            .child(super::haze(cx))
            .child(super::bar(cx, &title, &sub, super::export(&self.path, Some("svg")), super::more(menu)))
            .child(super::bare_foot(cx, "Tell Vouy what to draw", ask, Some(above)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_apply() {
        let mut items = vec![json!({"id": "i1", "kind": "note", "x": 1, "y": 2, "w": 10, "h": 10, "color": "yellow"})];
        apply(&mut items, &json!({"add": [{"kind": "arrow", "from": [0, 0], "to": [5, 5]}], "change": [{"id": "i1", "x": 9, "color": "blue"}]}));
        assert_eq!(items.len(), 2);
        assert_eq!(items[1]["id"], "i2");
        assert_eq!(items[0]["x"], 9);
        assert_eq!(items[0]["hex"], "#9ad7ff");
        apply(&mut items, &json!({"remove": ["i1"], "change": [{"id": "i2", "text": null}]}));
        assert_eq!(items.len(), 1);
        let m = moved(&items[0], 1., 2.);
        assert_eq!(m["to"], json!([6.0, 7.0]));
    }
}
