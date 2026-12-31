use std::sync::{LazyLock, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

use super::Answer;
use super::calc;
use super::doc::parse;
use crate::demo::NOW;

const DAY: i64 = 86_400;

enum Body {
    Sheet(Vec<Vec<String>>),
    Doc(String),
    Board(String, Vec<Value>),
    Design(Vec<Layer>),
    Html,
    Model,
}

#[derive(Clone)]
pub enum Layer {
    Rect { w: f32, h: f32, r: f32, fill: String },
    Circle { cx: f32, cy: f32, r: f32, fill: String },
    Text { x: f32, lines: Vec<(f32, String)>, size: f32, weight: u16, track: f32, fill: String },
}

struct File {
    path: String,
    name: String,
    at: i64,
    stamp: u32,
    body: Body,
}

impl File {
    fn kind(&self) -> &'static str {
        match self.body {
            Body::Sheet(_) => "sheet",
            Body::Doc(_) => "doc",
            Body::Board(..) => "board",
            Body::Design(_) | Body::Html => "design",
            Body::Model => "model",
        }
    }

    fn project(&self) -> &str {
        self.path.trim_start_matches("/work/").split('/').next().unwrap_or("")
    }

    fn place(&self) -> String {
        self.path.trim_start_matches("/work/").to_string()
    }
}

fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
}

const NOTES: &str = "# Aurora 0.4.2\n\nThis version fixes signing in and makes the app feel quicker to touch.\n\n## What changed\n- You go back to your page after login.\n- Buttons and cards move when pressed.\n- The settings page is tidier.\n\n## Before we send it\n- [x] Tests pass\n- [x] Version number is 0.4.2\n- [ ] Pictures for the site\n- [ ] Noor has read it\n";

fn curve(p: [f32; 8], n: usize) -> Vec<Value> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1. - t;
            let x = u * u * u * p[0] + 3. * u * u * t * p[2] + 3. * u * t * t * p[4] + t * t * t * p[6];
            let y = u * u * u * p[1] + 3. * u * u * t * p[3] + 3. * u * t * t * p[5] + t * t * t * p[7];
            json!([(x * 2.).round(), (y * 2.).round()])
        })
        .collect()
}

fn board() -> Vec<Value> {
    let note = |id: &str, x: f32, y: f32, text: &str, color: &str, hex: &str| {
        json!({"id": id, "kind": "note", "x": x * 2., "y": y * 2., "w": 276, "h": 200, "text": text, "color": color, "hex": hex, "fill": true})
    };
    let arrow = |id: &str, a: [f32; 2], b: [f32; 2]| {
        json!({"id": id, "kind": "arrow", "from": [a[0] * 2., a[1] * 2.], "to": [b[0] * 2., b[1] * 2.], "text": "", "color": "ink", "hex": "#a9a9ae"})
    };
    let rect = |id: &str, x: f32, y: f32, w: f32, h: f32, r: f32| {
        json!({"id": id, "kind": "box", "x": x * 2., "y": y * 2., "w": w * 2., "h": h * 2., "r": r * 2., "text": "", "color": "ink", "hex": "#e4e4e8"})
    };
    let line = |id: &str, x0: f32, x1: f32, y: f32| json!({"id": id, "kind": "pen", "points": [[x0 * 2., y * 2.], [x1 * 2., y * 2.]], "color": "ink", "hex": "#e4e4e8"});
    let mut all = vec![
        note("i1", 22., 122., "Read the old page", "yellow", "#ffd84d"),
        note("i2", 232., 168., "Pick one\nprice table", "blue", "#9ad7ff"),
        note("i3", 216., 340., "Build it on a phone first", "red", "#ffb3cf"),
        note("i4", 236., 520., "Ask Noor, Ines and Theo", "green", "#b9ecb0"),
        arrow("i5", [164., 172.], [227., 214.]),
        arrow("i6", [300., 274.], [287., 331.]),
        arrow("i7", [212., 388.], [180., 388.]),
        arrow("i8", [292., 446.], [306., 511.]),
        rect("i11", 34., 270., 138., 236., 22.),
        line("i12", 91., 115., 281.),
        line("i13", 52., 122., 304.),
        line("i14", 52., 100., 316.),
        rect("i15", 52., 334., 44., 22., 11.),
        json!({"id": "i16", "kind": "ellipse", "x": 158, "y": 678, "w": 24, "h": 24, "text": "", "color": "ink", "hex": "#e4e4e8"}),
        line("i17", 117., 144., 345.),
    ];
    for (i, y) in [374., 414., 454.].into_iter().enumerate() {
        all.push(rect(&format!("i{}", 18 + i * 3), 50., y, 106., 32., 8.));
        let (a, b) = [(92., 134.), (86., 130.), (96., 128.)][i];
        all.push(line(&format!("i{}", 19 + i * 3), 62., a, y + 16.));
        all.push(line(&format!("i{}", 20 + i * 3), b, 144., y + 16.));
    }
    let mut lasso = curve([98., 326., 70., 319., 41., 328., 42., 346.], 8);
    lasso.extend(curve([42., 346., 43., 366., 106., 369., 108., 347.], 10).into_iter().skip(1));
    lasso.extend(curve([108., 347., 109., 334., 92., 324., 72., 325.], 8).into_iter().skip(1));
    all.push(json!({"id": "i9", "kind": "pen", "points": lasso, "color": "yellow", "hex": "#ffd84d"}));
    all.push(json!({"id": "i27", "kind": "pen", "points": curve([41., 350., 10., 392., 12., 500., 44., 536.], 16), "color": "yellow", "hex": "#ffd84d"}));
    all.push(json!({"id": "i28", "kind": "pen", "points": [[88, 1048], [90, 1074], [64, 1072]], "color": "yellow", "hex": "#ffd84d"}));
    all.push(json!({"id": "i10", "kind": "text", "x": 104, "y": 1060, "w": 300, "h": 84, "text": "Do we keep the yearly toggle?", "color": "yellow", "hex": "#ffd84d"}));
    all
}

fn poster() -> Vec<Layer> {
    vec![
        Layer::Rect { w: 716., h: 1012., r: 8., fill: "#ff5a36".into() },
        Layer::Text {
            x: 56.,
            lines: vec![(188., "Open".into()), (332., "all".into()), (476., "night".into())],
            size: 160.,
            weight: 700,
            track: -8.,
            fill: "#ffe9d6".into(),
        },
        Layer::Circle { cx: 610., cy: 930., r: 250., fill: "#ffd15c".into() },
        Layer::Text { x: 60., lines: vec![(896., "Harbour Library".into()), (944., "12 to 15 March".into())], size: 36., weight: 600, track: -0.36, fill: "#ffe9d6".into() },
    ]
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn svg(layers: &[Layer]) -> String {
    let mut out = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 716 1012" width="716" height="1012">"#);
    for l in layers {
        out.push_str(&match l {
            Layer::Rect { w, h, r, fill } => format!(r#"<rect x="0" y="0" width="{w}" height="{h}" rx="{r}" fill="{fill}"/>"#),
            Layer::Circle { cx, cy, r, fill } => format!(r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}"/>"#),
            Layer::Text { x, lines, size, weight, track, fill } => {
                let spans: String = lines.iter().map(|(y, t)| format!(r#"<tspan x="{x}" y="{y}">{}</tspan>"#, esc(t))).collect();
                format!(r#"<text font-family="Geist" font-size="{size}" font-weight="{weight}" letter-spacing="{track}" fill="{fill}">{spans}</text>"#)
            }
        });
    }
    out.push_str("</svg>");
    out
}

fn layer_info(layers: &[Layer]) -> Vec<Value> {
    layers
        .iter()
        .enumerate()
        .map(|(i, l)| match l {
            Layer::Rect { fill, .. } => json!({"layer": i, "tag": "rect", "fill": fill}),
            Layer::Circle { fill, .. } => json!({"layer": i, "tag": "circle", "fill": fill}),
            Layer::Text { fill, lines, .. } => {
                json!({"layer": i, "tag": "text", "fill": fill, "text": lines.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(" ")})
            }
        })
        .collect()
}

static FILES: LazyLock<Mutex<Vec<File>>> = LazyLock::new(|| Mutex::new(first()));

pub fn reset() {
    *FILES.lock().unwrap_or_else(|e| e.into_inner()) = first();
}

fn first() -> Vec<File> {
    let budget = cells(&[
        &["Item", "Q1", "Q2", "Q3"],
        &["Hosting", "420", "440", "460"],
        &["Tools", "310", "310", "350"],
        &["Travel", "900", "0", "600"],
        &["Design", "1200", "800", "800"],
        &["Training", "0", "500", "0"],
        &["Hardware", "2100", "0", "300"],
        &["Other", "150", "150", "150"],
        &["Total", "=SUM(B2:B8)", "=SUM(C2:C8)", "=SUM(D2:D8)"],
    ]);
    let file = |path: &str, name: &str, at: i64, body: Body| File { path: path.into(), name: name.into(), at, stamp: 1, body };
    vec![
        file("/work/aurora/budget.csv", "Budget 2027", NOW - 60, Body::Sheet(budget)),
        file("/work/aurora/release-notes.md", "Release notes", NOW - 1060, Body::Doc(NOTES.into())),
        file("/work/site/pricing.vouyboard.json", "Pricing page", NOW - 2 * DAY - 3000, Body::Board("Pricing page".into(), board())),
        file("/work/site/poster.svg", "Poster", NOW - 3 * DAY - 2000, Body::Design(poster())),
        file("/work/shop/bracket.stl", "Shelf bracket", NOW - 3 * DAY - 9000, Body::Model),
        file("/work/site/logo-loop.html", "Logo loop", NOW - 4 * DAY, Body::Html),
    ]
}

fn files() -> std::sync::MutexGuard<'static, Vec<File>> {
    FILES.lock().unwrap_or_else(|e| e.into_inner())
}

fn bounds(items: &[Value]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut add = |x: f64, y: f64| {
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    };
    for i in items {
        let n = |k: &str| i[k].as_f64().unwrap_or(0.);
        match i["kind"].as_str() {
            Some("arrow") => {
                for k in ["from", "to"] {
                    add(i[k][0].as_f64().unwrap_or(0.), i[k][1].as_f64().unwrap_or(0.));
                }
            }
            Some("pen") => i["points"].as_array().into_iter().flatten().for_each(|p| add(p[0].as_f64().unwrap_or(0.), p[1].as_f64().unwrap_or(0.))),
            _ => {
                add(n("x"), n("y"));
                add(n("x") + n("w"), n("y") + n("h"));
            }
        }
    }
    if b[0] > b[2] {
        return [0., 0., 800., 600.];
    }
    [b[0], b[1], b[2] - b[0], b[3] - b[1]]
}

fn hex_of(color: &str) -> String {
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

fn head(f: &File) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in [
        ("path", json!(f.path)),
        ("kind", json!(f.kind())),
        ("name", json!(f.name)),
        ("project", json!(f.project())),
        ("place", json!(f.place())),
        ("at", json!(f.at)),
        ("stamp", json!(format!("s{}", f.stamp))),
    ] {
        m.insert(k.into(), v);
    }
    m
}

fn read(f: &File) -> Value {
    let mut m = head(f);
    let more = match &f.body {
        Body::Sheet(text) => {
            let cols = text.iter().map(Vec::len).max().unwrap_or(0);
            json!({"rows": text.len(), "cols": cols, "text": text, "shown": calc::work(text), "cut": false})
        }
        Body::Doc(text) => json!({"text": text, "blocks": parse(text)}),
        Body::Board(title, items) => json!({"title": title, "items": items, "box": bounds(items)}),
        Body::Design(layers) => json!({"format": "svg", "svg": svg(layers), "width": 716, "height": 1012, "layers": layer_info(layers)}),
        Body::Html => json!({"format": "html", "html": LOOP, "width": 600, "height": 600}),
        Body::Model => {
            let (positions, indices) = bracket();
            let whole = indices.len() / 3;
            let split = super::model::split(&positions, &indices);
            json!({"format": "stl", "triangles": indices.len() / 3, "size": [80, 120, 30], "min": [0, 0, 0], "mesh": {"positions": positions, "indices": indices}, "mime": "model/stl",
                "parts": [{"name": "the bracket", "from": 0, "to": split}, {"name": "the gusset", "from": split, "to": whole}]})
        }
    };
    if let Value::Object(o) = more {
        m.extend(o);
    }
    Value::Object(m)
}

type V3 = [f32; 3];

fn tri(p: &mut Vec<f32>, i: &mut Vec<u32>, mut t: [V3; 3], n: V3) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let e = [[b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]];
    let x = [e[0][1] * e[1][2] - e[0][2] * e[1][1], e[0][2] * e[1][0] - e[0][0] * e[1][2], e[0][0] * e[1][1] - e[0][1] * e[1][0]];
    if x[0] * n[0] + x[1] * n[1] + x[2] * n[2] < 0. {
        t.swap(1, 2);
    }
    for v in t {
        i.push((p.len() / 3) as u32);
        p.extend(v);
    }
}

const ROUND: usize = 24;

fn ring(cu: f32, cv: f32, r: f32) -> Vec<(f32, f32, f32)> {
    (0..ROUND)
        .map(|k| {
            let a = std::f32::consts::TAU * k as f32 / ROUND as f32 + 0.01;
            (a, cu + r * a.cos(), cv + r * a.sin())
        })
        .collect()
}

type At<'a> = &'a dyn Fn(f32, f32) -> V3;

fn face(p: &mut Vec<f32>, i: &mut Vec<u32>, n: V3, at: At, u: (f32, f32), v: (f32, f32), holes: &[(f32, f32, f32)]) {
    let mut holes = holes.to_vec();
    holes.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut v0 = v.0;
    for (k, h) in holes.iter().enumerate() {
        let v1 = holes.get(k + 1).map_or(v.1, |next| (h.1 + next.1) / 2.);
        let (cu, cv, r) = *h;
        let inner = ring(cu, cv, r);
        let mut outer: Vec<(f32, f32, f32)> = inner
            .iter()
            .map(|(a, _, _)| {
                let (c, s) = (a.cos(), a.sin());
                let mut t = f32::MAX;
                for (d, lim) in [(c, u.1 - cu), (c, u.0 - cu), (s, v1 - cv), (s, v0 - cv)] {
                    if d.abs() > 1e-6 && lim / d > 0. {
                        t = t.min(lim / d);
                    }
                }
                (*a, cu + t * c, cv + t * s)
            })
            .collect();
        for (x, y) in [(u.0, v0), (u.1, v0), (u.1, v1), (u.0, v1)] {
            outer.push(((y - cv).atan2(x - cu).rem_euclid(std::f32::consts::TAU), x, y));
        }
        outer.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let start = outer.iter().position(|o| (o.0 - inner[0].0).abs() < 1e-5).unwrap_or(0);
        outer.rotate_left(start);
        let (ni, no) = (inner.len(), outer.len());
        let angle = |list: &[(f32, f32, f32)], k: usize| if k >= list.len() { list[0].0 + std::f32::consts::TAU } else { list[k].0 };
        let (mut a, mut b) = (0, 0);
        while a < ni || b < no {
            let pi = at(inner[a % ni].1, inner[a % ni].2);
            let po = at(outer[b % no].1, outer[b % no].2);
            if a < ni && (b >= no || angle(&inner, a + 1) <= angle(&outer, b + 1)) {
                tri(p, i, [pi, po, at(inner[(a + 1) % ni].1, inner[(a + 1) % ni].2)], n);
                a += 1;
            } else {
                tri(p, i, [pi, po, at(outer[(b + 1) % no].1, outer[(b + 1) % no].2)], n);
                b += 1;
            }
        }
        v0 = v1;
    }
    if v0 < v.1 {
        let q = [at(u.0, v0), at(u.1, v0), at(u.1, v.1), at(u.0, v.1)];
        tri(p, i, [q[0], q[1], q[2]], n);
        tri(p, i, [q[0], q[2], q[3]], n);
    }
}

const BORE: f32 = 2.7;
const SINK: f32 = 4.6;
const DIP: f32 = 1.5;

fn tube(p: &mut Vec<f32>, i: &mut Vec<u32>, at: &dyn Fn(f32, f32, f32) -> V3, c: (f32, f32), (r0, d0): (f32, f32), (r1, d1): (f32, f32)) {
    let (low, high) = (ring(c.0, c.1, r0), ring(c.0, c.1, r1));
    let o = at(0., 0., 0.);
    for k in 0..ROUND {
        let j = (k + 1) % ROUND;
        let (a, b, e, g) = (low[k], low[j], high[j], high[k]);
        let m = at(c.0 - (a.1 + b.1) / 2., c.1 - (a.2 + b.2) / 2., 0.);
        let inward = [m[0] - o[0], m[1] - o[1], m[2] - o[2]];
        let q = [at(a.1, a.2, d0), at(b.1, b.2, d0), at(e.1, e.2, d1), at(g.1, g.2, d1)];
        tri(p, i, [q[0], q[1], q[2]], inward);
        tri(p, i, [q[0], q[2], q[3]], inward);
    }
}

pub fn bracket() -> (Vec<f32>, Vec<u32>) {
    let (mut p, mut i) = (Vec::new(), Vec::<u32>::new());
    let ring6 = [[0., 0.], [80., 0.], [80., 12.], [12., 12.], [12., 120.], [0., 120.]];
    for (z, n) in [(0., -1.), (30., 1.)] {
        for t in [[0, 1, 2], [0, 2, 3], [0, 3, 5], [3, 4, 5]] {
            let v = t.map(|k: usize| [ring6[k][0], ring6[k][1], z]);
            tri(&mut p, &mut i, v, [0., 0., n]);
        }
    }
    let plate = [(15., 104.), (15., 85.)];
    let base = [(71., 15.)];
    let holes = |at: &[(f32, f32)], r: f32| at.iter().map(|c| (c.0, c.1, r)).collect::<Vec<_>>();
    face(&mut p, &mut i, [0., -1., 0.], &|u, v| [u, 0., v], (0., 80.), (0., 30.), &holes(&base, BORE));
    face(&mut p, &mut i, [1., 0., 0.], &|u, v| [80., v, u], (0., 30.), (0., 12.), &[]);
    face(&mut p, &mut i, [0., 1., 0.], &|u, v| [u, 12., v], (12., 80.), (0., 30.), &holes(&base, SINK));
    face(&mut p, &mut i, [1., 0., 0.], &|u, v| [12., v, u], (0., 30.), (12., 120.), &holes(&plate, SINK));
    face(&mut p, &mut i, [0., 1., 0.], &|u, v| [v, 120., u], (0., 30.), (0., 12.), &[]);
    face(&mut p, &mut i, [-1., 0., 0.], &|u, v| [0., v, u], (0., 30.), (0., 120.), &holes(&plate, BORE));
    for h in plate {
        tube(&mut p, &mut i, &|u, v, x| [x, v, u], h, (BORE, 0.), (BORE, 12. - DIP));
        tube(&mut p, &mut i, &|u, v, x| [x, v, u], h, (BORE, 12. - DIP), (SINK, 12.));
    }
    for h in base {
        tube(&mut p, &mut i, &|u, v, y| [u, y, v], h, (BORE, 0.), (BORE, 12. - DIP));
        tube(&mut p, &mut i, &|u, v, y| [u, y, v], h, (BORE, 12. - DIP), (SINK, 12.));
    }
    let g = [[12., 12.], [58., 12.], [12., 72.]];
    for (z, n) in [(11., -1.), (19., 1.)] {
        tri(&mut p, &mut i, g.map(|q| [q[0], q[1], z]), [0., 0., n]);
    }
    for (a, b, n) in [(0, 1, [0., -1., 0.]), (1, 2, [60., 46., 0.]), (2, 0, [-1., 0., 0.])] {
        let q = [[g[a][0], g[a][1], 11.], [g[b][0], g[b][1], 11.], [g[b][0], g[b][1], 19.], [g[a][0], g[a][1], 19.]];
        tri(&mut p, &mut i, [q[0], q[1], q[2]], n);
        tri(&mut p, &mut i, [q[0], q[2], q[3]], n);
    }
    (p, i)
}

const LOOP: &str = "<!doctype html><body style=\"margin:0;background:#161618;display:grid;place-items:center;height:100vh\"><svg viewBox=\"0 0 80 28\" width=\"160\"><path fill=\"#fff\" d=\"M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7M31 20Q40 28 49 20C49 32 31 32 31 20\"/></svg></body>";

fn preview(f: &File) -> Value {
    match &f.body {
        Body::Sheet(text) => {
            let shown = calc::work(text);
            json!({"cells": shown.iter().take(6).map(|r| r.iter().take(3).cloned().collect::<Vec<_>>()).collect::<Vec<_>>()})
        }
        Body::Doc(text) => {
            let blocks = parse(text);
            let title = blocks.iter().find(|b| b["type"] == "h1").and_then(|b| b["text"].as_str()).unwrap_or(&f.name).to_string();
            let lines: Vec<String> = blocks
                .iter()
                .filter(|b| b["type"] != "h1")
                .take(3)
                .map(|b| {
                    let t = b["text"].as_str().unwrap_or("");
                    if b["type"] == "h2" { format!("## {t}") } else { t.to_string() }
                })
                .collect();
            json!({"title": title, "lines": lines})
        }
        Body::Board(_, items) => {
            let small: Vec<Value> = items.iter().take(40).cloned().collect();
            json!({"box": bounds(items), "items": small})
        }
        Body::Design(layers) => json!({"svg": svg(layers)}),
        Body::Html => json!({"svg": null}),
        Body::Model => {
            let (positions, indices) = bracket();
            json!({"triangles": indices.len() / 3, "size": [80, 120, 30], "mesh": {"positions": positions, "indices": indices}})
        }
    }
}

fn size(f: &File) -> usize {
    match &f.body {
        Body::Sheet(t) => t.iter().map(|r| r.join(",").len() + 1).sum(),
        Body::Doc(t) => t.len(),
        Body::Board(_, items) => serde_json::to_string(items).map_or(0, |s| s.len()),
        Body::Design(l) => svg(l).len(),
        Body::Html => LOOP.len(),
        Body::Model => 68_000,
    }
}

fn csv(text: &[Vec<String>]) -> String {
    text.iter()
        .map(|r| r.iter().map(|c| if c.contains(',') || c.contains('"') { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() }).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\n")
}

fn grow(text: &mut Vec<Vec<String>>, r: usize, c: usize) {
    while text.len() <= r {
        text.push(Vec::new());
    }
    let width = text.iter().map(Vec::len).max().unwrap_or(0).max(c + 1);
    for row in text.iter_mut() {
        row.resize(width, String::new());
    }
}

fn edit(f: &mut File, ask: &Value) -> Result<(), String> {
    match &mut f.body {
        Body::Sheet(text) => {
            let wide = text.iter().map(Vec::len).max().unwrap_or(0);
            if let Some(n) = ask["insert_row"].as_u64().filter(|n| *n >= 1 && *n as usize <= text.len() + 1) {
                text.insert(n as usize - 1, vec![String::new(); wide]);
            }
            if let Some(n) = ask["delete_row"].as_u64().filter(|n| *n >= 1 && (*n as usize) <= text.len() && text.len() > 1) {
                text.remove(n as usize - 1);
            }
            if let Some(c) = ask["sort"]["col"].as_str().and_then(|c| calc::parse_cell(&format!("{c}1"))).map(|x| x.1) {
                let shown = calc::work(text);
                let mut tail = text.len();
                while tail > 1 && text[tail - 1].iter().any(|t| t.starts_with('=')) {
                    tail -= 1;
                }
                let mut middle: Vec<usize> = (1..tail).collect();
                let key = |r: usize| shown.get(r).and_then(|x| x.get(c)).cloned().unwrap_or_default();
                middle.sort_by(|a, b| match (calc::number(&key(*a)), calc::number(&key(*b))) {
                    (Some(p), Some(q)) => p.total_cmp(&q),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => key(*a).to_lowercase().cmp(&key(*b).to_lowercase()),
                });
                if ask["sort"]["down"] == true {
                    middle.reverse();
                }
                let old = text.clone();
                let order = std::iter::once(0).chain(middle).chain(tail..old.len());
                *text = order.map(|r| old[r].clone()).collect();
            }
            let mut cells: Vec<&Value> = ask["cells"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
            if !ask["cell"].is_null() {
                cells.push(ask);
            }
            for one in cells {
                let cell = one["cell"].as_str().and_then(calc::parse_cell).ok_or("Name a cell, like C9.")?;
                grow(text, cell.0, cell.1);
                text[cell.0][cell.1] = one["text"].as_str().unwrap_or("").to_string();
            }
        }
        Body::Doc(text) => {
            if let (Some(line), None) = (ask["line"].as_u64(), ask["text"].as_str().filter(|_| ask["line"].is_null())) {
                let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
                let at = line as usize;
                let old = lines.get(at).cloned().ok_or("That line is gone. Open it again.")?;
                if let Some(done) = ask["done"].as_bool() {
                    let (a, b) = if done { ("- [ ]", "- [x]") } else { ("- [x]", "- [ ]") };
                    lines[at] = old.replacen(a, b, 1);
                }
                if let Some(t) = ask["text"].as_str() {
                    let lead = parse(&old).first().map(super::doc::lead).unwrap_or_default();
                    lines[at] = format!("{lead}{t}");
                }
                *text = lines.join("\n");
            } else if let Some(t) = ask["text"].as_str() {
                *text = t.to_string();
            }
        }
        Body::Board(title, items) => {
            if let Some(t) = ask["title"].as_str() {
                *title = t.to_string();
            }
            for id in ask["remove"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                items.retain(|i| i["id"] != id);
            }
            for ch in ask["change"].as_array().into_iter().flatten() {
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
            for add in ask["add"].as_array().into_iter().flatten() {
                let mut add = add.clone();
                let next = items.iter().filter_map(|i| i["id"].as_str()?.strip_prefix('i')?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
                if add["id"].as_str().is_none_or(|id| items.iter().any(|i| i["id"] == id)) {
                    add["id"] = json!(format!("i{next}"));
                }
                let color = add["color"].as_str().unwrap_or("ink").to_string();
                add["hex"] = json!(hex_of(&color));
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
        Body::Design(layers) => {
            let i = ask["layer"].as_u64().ok_or("Pick a part first.")? as usize;
            let l = layers.get_mut(i).ok_or("That part is gone.")?;
            if let Some(fill) = ask["fill"].as_str() {
                match l {
                    Layer::Rect { fill: f, .. } | Layer::Circle { fill: f, .. } | Layer::Text { fill: f, .. } => *f = fill.to_string(),
                }
            }
            if let (Some(t), Layer::Text { lines, size, .. }) = (ask["text"].as_str(), &mut *l) {
                let first = lines.first().map_or(0., |l| l.0);
                let step = *size * 0.9;
                *lines = t.split('\n').enumerate().map(|(n, w)| (first + step * n as f32, w.to_string())).collect();
            }
        }
        Body::Html | Body::Model => return Err("Ask Vouy to change this one in the task.".into()),
    }
    f.stamp += 1;
    f.at = NOW;
    Ok(())
}

fn export(f: &File, how: Option<&str>) -> Value {
    let base = f.path.rsplit('/').next().unwrap_or("file").to_string();
    let stem = base.split('.').next().unwrap_or("file").to_string();
    let (name, mime, data): (String, &str, Vec<u8>) = match (&f.body, how) {
        (Body::Sheet(t), _) => (format!("{stem}.csv"), "text/csv", csv(t).into_bytes()),
        (Body::Doc(t), _) => (base, "text/markdown", t.clone().into_bytes()),
        (Body::Board(_, items), Some("svg")) => (format!("{stem}.svg"), "image/svg+xml", super::board::svg(items).into_bytes()),
        (Body::Board(..), _) => (base, "application/json", serde_json::to_vec(&read(f)).unwrap_or_default()),
        (Body::Design(l), _) => (base, "image/svg+xml", svg(l).into_bytes()),
        (Body::Html, _) => (base, "text/html", LOOP.as_bytes().to_vec()),
        (Body::Model, _) => {
            let (p, i) = bracket();
            (base, "model/stl", super::model::stl(&f.name, &p, &i))
        }
    };
    json!({"name": name, "mime": mime, "data": STANDARD.encode(data)})
}

pub fn answer(op: &str, ask: &Value) -> Answer {
    let path = ask["path"].as_str().unwrap_or("");
    let found = |all: &[File]| all.iter().position(|f| f.path == path).ok_or_else(|| "That file is not there anymore.".to_string());
    Some(match op {
        "studio.list" => {
            let all = files();
            let kind = ask["kind"].as_str();
            let cwd = ask["cwd"].as_str();
            let mut items: Vec<&File> = all.iter().filter(|f| kind.is_none_or(|k| k == f.kind()) && cwd.is_none_or(|c| f.path.starts_with(c))).collect();
            items.sort_by_key(|f| -f.at);
            let items: Vec<Value> = items
                .iter()
                .map(|f| {
                    let mut m = head(f);
                    m.remove("stamp");
                    m.insert("size".into(), json!(size(f)));
                    m.insert("preview".into(), preview(f));
                    Value::Object(m)
                })
                .collect();
            Ok(json!({"items": items, "cut": false}))
        }
        "studio.read" => {
            let all = files();
            found(&all).map(|i| read(&all[i]))
        }
        "studio.edit" => {
            let mut all = files();
            found(&all).and_then(|i| {
                let f = &mut all[i];
                match ask["stamp"].as_str() {
                    None => return Err("Open it again before you change it.".into()),
                    Some(s) if s != format!("s{}", f.stamp) => return Err("This changed on the computer. Open it again.".into()),
                    _ => {}
                }
                edit(f, ask)?;
                Ok(read(f))
            })
        }
        "studio.export" => {
            let all = files();
            found(&all).map(|i| export(&all[i], ask["as"].as_str()))
        }
        "studio.new" => {
            let mut all = files();
            let kind = ask["kind"].as_str().unwrap_or("doc");
            let cwd = ask["cwd"].as_str().unwrap_or("/work/aurora").trim_end_matches('/').to_string();
            let name = ask["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(match kind {
                "sheet" => "Untitled sheet",
                "board" => "Untitled board",
                "design" => "Untitled design",
                _ => "Untitled",
            });
            let slug: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
            let ext = match kind {
                "sheet" => "csv",
                "board" => "vouyboard.json",
                "design" => "svg",
                _ => "md",
            };
            let mut path = format!("{cwd}/{slug}.{ext}");
            let mut n = 2;
            while all.iter().any(|f| f.path == path) {
                path = format!("{cwd}/{slug}-{n}.{ext}");
                n += 1;
            }
            let body = match kind {
                "sheet" => Body::Sheet(cells(&[&["", "", ""], &["", "", ""]])),
                "board" => Body::Board(name.into(), Vec::new()),
                "design" => Body::Design(vec![Layer::Rect { w: 716., h: 1012., r: 0., fill: "#ffffff".into() }]),
                _ => Body::Doc(format!("# {name}\n\n")),
            };
            all.push(File { path: path.clone(), name: name.into(), at: NOW, stamp: 1, body });
            Ok(json!({"path": path}))
        }
        _ => return None,
    })
}
