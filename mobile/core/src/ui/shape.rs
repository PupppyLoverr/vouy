use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use kurbo::{Affine, BezPath, Circle, Ellipse, PathEl, RoundedRect, Shape as _};

use super::out::{Color, Paint, Shape, Stroke, hex, rgba};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

#[derive(Default)]
struct Shelf {
    names: HashMap<String, u32>,
    all: Vec<Shape>,
}

static SHELF: LazyLock<Mutex<Shelf>> = LazyLock::new(Mutex::default);

pub fn icon(name: &str) -> u32 {
    keep(name, || {
        let found = ICONS.binary_search_by(|(n, _)| (*n).cmp(name)).ok().map(|i| ICONS[i].1);
        debug_assert!(found.is_some(), "no icon named {name}");
        read(found.unwrap_or("<svg viewBox=\"0 0 24 24\"/>"))
    })
}

pub fn svg(source: &'static str) -> u32 {
    keep(source, || read(source))
}

pub fn made(name: &str, make: impl FnOnce() -> String) -> u32 {
    keep(name, || read(&make()))
}

pub fn has(name: &str) -> bool {
    ICONS.binary_search_by(|(n, _)| (*n).cmp(name)).is_ok()
}

fn keep(name: &str, make: impl FnOnce() -> Shape) -> u32 {
    let mut shelf = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = shelf.names.get(name) {
        return *id;
    }
    let id = shelf.all.len() as u32 + 1;
    let mut shape = make();
    shape.id = id;
    shelf.all.push(shape);
    shelf.names.insert(name.into(), id);
    id
}

pub fn get(id: u32) -> Option<Shape> {
    let shelf = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    shelf.all.get(id.checked_sub(1)? as usize).cloned()
}

#[derive(Clone)]
struct State {
    fill: Paint,
    line: Paint,
    width: f64,
    round: bool,
    even_odd: bool,
    opacity: f32,
    dash: Vec<f32>,
    turn: Affine,
}

fn paint(text: &str, was: Paint) -> Paint {
    let t = text.trim();
    match t {
        "none" | "transparent" => Paint::None,
        "currentColor" => Paint::Current,
        "inherit" => was,
        _ => color(t).map_or(Paint::Current, |color| Paint::Fixed { color }),
    }
}

pub fn color(t: &str) -> Option<Color> {
    if let Some(h) = t.strip_prefix('#') {
        let n = u32::from_str_radix(h, 16).ok()?;
        return Some(match h.len() {
            3 => {
                let (r, g, b) = (n >> 8 & 15, n >> 4 & 15, n & 15);
                hex((r * 17) << 16 | (g * 17) << 8 | (b * 17))
            }
            6 => hex(n),
            8 => Color(n),
            _ => return None,
        });
    }
    if let Some(body) = t.strip_prefix("rgba(").or_else(|| t.strip_prefix("rgb(")) {
        let n: Vec<f32> = body.trim_end_matches(')').split([',', ' ', '/']).filter_map(|x| x.trim().parse().ok()).collect();
        return (n.len() >= 3).then(|| rgba(n[0] as u8, n[1] as u8, n[2] as u8, n.get(3).copied().unwrap_or(1.)));
    }
    match t {
        "white" => Some(hex(0xffffff)),
        "black" => Some(hex(0)),
        _ => None,
    }
}

fn numbers(t: &str) -> Vec<f64> {
    t.split([',', ' ', '\n', '\t']).filter(|x| !x.is_empty()).filter_map(|x| x.trim_end_matches("px").parse().ok()).collect()
}

fn turn(text: &str) -> Affine {
    let mut all = Affine::IDENTITY;
    for part in text.split(')') {
        let Some((name, args)) = part.split_once('(') else { continue };
        let n = numbers(args);
        let at = |i: usize| n.get(i).copied();
        let one = match name.trim().trim_start_matches(',').trim() {
            "translate" => Affine::translate((at(0).unwrap_or(0.), at(1).unwrap_or(0.))),
            "scale" => Affine::scale_non_uniform(at(0).unwrap_or(1.), at(1).or(at(0)).unwrap_or(1.)),
            "rotate" => {
                let (x, y) = (at(1).unwrap_or(0.), at(2).unwrap_or(0.));
                Affine::rotate_about(at(0).unwrap_or(0.).to_radians(), kurbo::Point::new(x, y))
            }
            "matrix" if n.len() == 6 => Affine::new([n[0], n[1], n[2], n[3], n[4], n[5]]),
            _ => Affine::IDENTITY,
        };
        all *= one;
    }
    all
}

fn gradients(doc: &roxmltree::Document) -> HashMap<String, Color> {
    let mut found = HashMap::new();
    for node in doc.descendants().filter(|n| n.tag_name().name().ends_with("Gradient")) {
        let colors: Vec<Color> = node.children().filter_map(|s| style(&s, "stop-color").and_then(|c| color(&c))).collect();
        if let (Some(id), Some(first)) = (node.attribute("id"), colors.first()) {
            found.insert(id.into(), colors.last().map_or(*first, |last| first.mix(*last, 0.5)));
        }
    }
    found
}

fn style(node: &roxmltree::Node, name: &str) -> Option<String> {
    let inline = node.attribute("style").and_then(|s| {
        s.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string())
    });
    inline.or_else(|| node.attribute(name).map(str::to_string))
}

pub fn read(source: &str) -> Shape {
    let mut shape = Shape { id: 0, x: 0., y: 0., w: 24., h: 24., strokes: Vec::new() };
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let Ok(doc) = roxmltree::Document::parse_with_options(source, options) else { return shape };
    let root = doc.root_element();
    let view = root.attribute("viewBox").map(numbers).unwrap_or_default();
    if view.len() == 4 {
        (shape.x, shape.y, shape.w, shape.h) = (view[0] as f32, view[1] as f32, view[2] as f32, view[3] as f32);
    }
    let painted = doc.descendants().any(|n| ["fill", "stroke"].iter().any(|k| style(&n, k).is_some()));
    let start = State {
        fill: if painted { Paint::Fixed { color: hex(0) } } else { Paint::Current },
        line: Paint::None,
        width: 1.,
        round: false,
        even_odd: false,
        opacity: 1.,
        dash: Vec::new(),
        turn: Affine::IDENTITY,
    };
    walk(root, &start, &gradients(&doc), &mut shape.strokes);
    shape
}

fn walk(node: roxmltree::Node, was: &State, blends: &HashMap<String, Color>, out: &mut Vec<Stroke>) {
    if !node.is_element() {
        return;
    }
    let name = node.tag_name().name();
    if matches!(name, "defs" | "clipPath" | "mask" | "title" | "style" | "desc" | "metadata") {
        return;
    }
    let mut s = was.clone();
    let blend = |t: &str, was: Paint| match t.trim().strip_prefix("url(#") {
        Some(id) => blends.get(id.trim_end_matches(')')).map_or(was, |c| Paint::Fixed { color: *c }),
        None => paint(t, was),
    };
    if let Some(v) = style(&node, "fill") {
        s.fill = blend(&v, s.fill);
    }
    if let Some(v) = style(&node, "stroke") {
        s.line = blend(&v, s.line);
    }
    if let Some(v) = style(&node, "stroke-width").and_then(|v| v.trim_end_matches("px").parse().ok()) {
        s.width = v;
    }
    if let Some(v) = style(&node, "stroke-linecap") {
        s.round = v == "round";
    } else if style(&node, "stroke-linejoin").is_some_and(|v| v == "round") {
        s.round = true;
    }
    if let Some(v) = style(&node, "fill-rule") {
        s.even_odd = v == "evenodd";
    }
    if let Some(v) = style(&node, "stroke-dasharray") {
        s.dash = numbers(&v).iter().map(|n| *n as f32).collect();
    }
    for key in ["opacity", "fill-opacity", "stroke-opacity"] {
        if let Some(v) = style(&node, key).and_then(|v| v.parse::<f32>().ok()) {
            s.opacity *= v;
        }
    }
    if let Some(t) = node.attribute("transform") {
        s.turn *= turn(t);
    }
    let n = |key: &str| node.attribute(key).and_then(|v| v.trim_end_matches("px").parse::<f64>().ok());
    let path = match name {
        "path" => node.attribute("d").and_then(|d| BezPath::from_svg(d).ok()),
        "circle" => Some(Circle::new((n("cx").unwrap_or(0.), n("cy").unwrap_or(0.)), n("r").unwrap_or(0.)).to_path(0.01)),
        "ellipse" => {
            let at = (n("cx").unwrap_or(0.), n("cy").unwrap_or(0.));
            Some(Ellipse::new(at, (n("rx").unwrap_or(0.), n("ry").unwrap_or(0.)), 0.).to_path(0.01))
        }
        "rect" => {
            let (x, y, w, h) = (n("x").unwrap_or(0.), n("y").unwrap_or(0.), n("width").unwrap_or(0.), n("height").unwrap_or(0.));
            let r = n("rx").or(n("ry")).unwrap_or(0.).min(w / 2.).min(h / 2.);
            Some(RoundedRect::new(x, y, x + w, y + h, r).to_path(0.01))
        }
        "line" => {
            let mut p = BezPath::new();
            p.move_to((n("x1").unwrap_or(0.), n("y1").unwrap_or(0.)));
            p.line_to((n("x2").unwrap_or(0.), n("y2").unwrap_or(0.)));
            Some(p)
        }
        "polyline" | "polygon" => node.attribute("points").map(|t| {
            let mut p = BezPath::new();
            for (i, xy) in numbers(t).as_chunks::<2>().0.iter().enumerate() {
                if i == 0 {
                    p.move_to((xy[0], xy[1]));
                } else {
                    p.line_to((xy[0], xy[1]));
                }
            }
            if name == "polygon" {
                p.close_path();
            }
            p
        }),
        _ => None,
    };
    if let Some(path) = path {
        let scale = s.turn.determinant().abs().sqrt();
        out.push(Stroke {
            points: flat(&path, s.turn),
            fill: s.fill,
            line: s.line,
            width: (s.width * scale) as f32,
            round: s.round,
            even_odd: s.even_odd,
            opacity: s.opacity,
            dash: s.dash.clone(),
        });
    }
    for kid in node.children() {
        walk(kid, &s, blends, out);
    }
}

pub fn flat(path: &BezPath, turn: Affine) -> Vec<f32> {
    let mut out = Vec::new();
    let mut at = kurbo::Point::ZERO;
    let mut put = |verb: f32, points: &[kurbo::Point]| {
        out.push(verb);
        for p in points {
            let p = turn * *p;
            out.extend([p.x as f32, p.y as f32]);
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                put(0., &[p]);
                at = p;
            }
            PathEl::LineTo(p) => {
                put(1., &[p]);
                at = p;
            }
            PathEl::QuadTo(c, p) => {
                put(2., &[at + (c - at) * (2. / 3.), p + (c - p) * (2. / 3.), p]);
                at = p;
            }
            PathEl::CurveTo(a, b, p) => {
                put(2., &[a, b, p]);
                at = p;
            }
            PathEl::ClosePath => put(3., &[]),
        }
    }
    out
}

pub fn path_data(points: &[f32]) -> String {
    use std::fmt::Write;
    let mut d = String::new();
    let mut i = 0;
    while i < points.len() {
        let (letter, count) = match points[i] as u8 {
            0 => ('M', 2),
            1 => ('L', 2),
            2 => ('C', 6),
            _ => ('Z', 0),
        };
        d.push(letter);
        for p in &points[i + 1..i + 1 + count] {
            let _ = write!(d, "{p:.3} ");
        }
        i += count + 1;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_reads() {
        for (name, source) in ICONS {
            assert!(!read(source).strokes.is_empty(), "{name} has no paths");
            let blank = ["M0 0h24v24H0z", "M0 0h24v24H0V0z"].iter().any(|d| source.contains(&format!("mask=\"url(#m)\" d=\"{d}\"")));
            assert!(!blank, "{name} is a square behind a mask: turn it into plain paths in mobile/core/icons");
        }
    }

    #[test]
    fn colors_read() {
        assert_eq!(color("#fff"), Some(hex(0xffffff)));
        assert_eq!(color("#7aa2ff"), Some(hex(0x7aa2ff)));
        assert_eq!(color("rgba(0,0,0,.5)"), Some(rgba(0, 0, 0, 0.5)));
        assert_eq!(color("nope"), None);
    }
}
