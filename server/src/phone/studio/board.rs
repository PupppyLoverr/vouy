use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value, json};

const ABOUT: &str = "Vouy whiteboard. title is its name. Edit items and the open board updates. kind is box, ellipse, text, note (all x, y, w, h, text), arrow (from, to, text) or pen (points). Units are pixels, y goes down, later items are on top. color is ink, red, orange, yellow, green, blue, purple or #rrggbb. Set fill to true to fill a box or ellipse.";
const MAX_ITEMS: usize = 5_000;
const MAX_POINTS: usize = 2_000;
const COLORS: [(&str, u32, u32); 7] = [
    ("ink", 0x1c1c1e, 0xededed),
    ("red", 0xd43d3d, 0xf2716b),
    ("orange", 0xc8641b, 0xf09a4f),
    ("yellow", 0xb38600, 0xe8c04a),
    ("green", 0x23834b, 0x56bd7f),
    ("blue", 0x2a6fd6, 0x6aa5f5),
    ("purple", 0x7c4fd0, 0xa98bf0),
];
const AREAS: [&str; 4] = ["box", "ellipse", "text", "note"];

pub fn is_board(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.ends_with(".vouyboard.json") || name.ends_with(".vouyboard") || name == "vouyboard.json"
}

pub fn clean_title(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

pub fn title_of(path: &Path) -> Option<String> {
    let bytes = super::read_bytes(path, 16 << 20).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    Some(clean_title(v["title"].as_str()?)).filter(|t| !t.is_empty())
}

pub fn hex(color: &str, dark: bool) -> String {
    if color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return color.to_lowercase();
    }
    let (_, light, night) = COLORS.iter().find(|c| c.0 == color).copied().unwrap_or(COLORS[0]);
    format!("#{:06x}", if dark { night } else { light })
}

fn num(v: f64) -> Value {
    let r = (v * 10.).round() / 10.;
    if r.fract() == 0. { json!(r as i64) } else { json!(r) }
}

fn read_num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && n.abs() < 1e7)
}

fn pair(v: &Value) -> Option<(f64, f64)> {
    let a = v.as_array().filter(|a| a.len() >= 2)?;
    Some((read_num(&a[0])?, read_num(&a[1])?))
}

fn size(kind: &str) -> (f64, f64) {
    match kind {
        "note" => (160., 120.),
        "text" => (200., 28.),
        _ => (160., 90.),
    }
}

fn rect(v: &Value) -> Option<[f64; 4]> {
    let kind = v["kind"].as_str()?;
    match kind {
        "arrow" => {
            let (a, b) = (pair(&v["from"])?, pair(&v["to"])?);
            Some([a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()])
        }
        "pen" => {
            let pts: Vec<(f64, f64)> = v["points"].as_array().filter(|a| a.len() <= 100_000)?.iter().map(pair).collect::<Option<_>>()?;
            let (x0, y0) = pts.iter().fold((f64::MAX, f64::MAX), |m, p| (m.0.min(p.0), m.1.min(p.1)));
            let (x1, y1) = pts.iter().fold((f64::MIN, f64::MIN), |m, p| (m.0.max(p.0), m.1.max(p.1)));
            (!pts.is_empty()).then_some([x0, y0, x1 - x0, y1 - y0])
        }
        k if AREAS.contains(&k) => {
            let (w, h) = size(k);
            let side = |key: &str, d: f64| read_num(&v[key]).filter(|n| *n > 0.).unwrap_or(d);
            Some([read_num(&v["x"])?, read_num(&v["y"])?, side("w", w), side("h", h)])
        }
        _ => None,
    }
}

fn whole(items: &[Value]) -> Option<[f64; 4]> {
    items.iter().filter_map(rect).reduce(|a, b| {
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
    })
}

fn good(v: &Value) -> bool {
    let typed = |k: &str, ok: fn(&Value) -> bool| v.get(k).is_none_or(ok);
    rect(v).is_some() && typed("text", Value::is_string) && typed("color", Value::is_string) && typed("fill", Value::is_boolean) && typed("id", Value::is_string)
}

fn shown(v: &Value) -> Value {
    if !good(v) {
        return json!({"id": v["id"], "kind": "unknown"});
    }
    let mut out = v.clone();
    let color = v["color"].as_str().unwrap_or("ink");
    out["color"] = json!(color);
    out["hex"] = json!(hex(color, true));
    out["text"] = json!(v["text"].as_str().unwrap_or_default());
    out["fill"] = json!(v["fill"].as_bool().unwrap_or(false));
    if let Some([x, y, w, h]) = rect(v).filter(|_| AREAS.contains(&v["kind"].as_str().unwrap_or_default())) {
        (out["x"], out["y"], out["w"], out["h"]) = (num(x), num(y), num(w), num(h));
    }
    out
}

struct Board {
    title: String,
    rest: Map<String, Value>,
    items: Vec<Value>,
}

fn parse(text: &str) -> Result<Board, String> {
    if text.trim().is_empty() {
        return Ok(Board { title: String::new(), rest: Map::new(), items: vec![] });
    }
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "This whiteboard file is damaged.".to_string())?;
    let o = v.as_object().ok_or("This whiteboard file is damaged.")?;
    if v["version"].as_u64().unwrap_or(1) > 1 {
        return Err("This whiteboard was made by a newer version of Vouy.".into());
    }
    let items = match o.get("items") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) if a.len() <= MAX_ITEMS => a.clone(),
        Some(Value::Array(_)) => return Err("This whiteboard has too many items to open here.".into()),
        _ => return Err("This whiteboard file is damaged.".into()),
    };
    let title = o.get("title").and_then(Value::as_str).map(clean_title);
    let known = |k: &str| ["type", "version", "about", "items"].contains(&k) || (k == "title" && title.is_some());
    let rest = o.iter().filter(|(k, _)| !known(k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut items = items;
    let mut seen = std::collections::HashSet::new();
    for i in 0..items.len() {
        let id = items[i]["id"].as_str().unwrap_or_default().to_string();
        if good(&items[i]) && (id.is_empty() || !seen.insert(id)) {
            let used: std::collections::HashSet<String> = items.iter().filter_map(|v| v["id"].as_str().map(str::to_string)).collect();
            let fresh = (items.len() + 1..).map(|n| format!("i{n}")).find(|id| !used.contains(id)).unwrap_or_default();
            seen.insert(fresh.clone());
            items[i]["id"] = json!(fresh);
        }
    }
    Ok(Board { title: title.unwrap_or_default(), rest, items })
}

fn write_item(v: &Value) -> String {
    let Some(o) = v.as_object().filter(|_| good(v)) else { return v.to_string() };
    let kind = v["kind"].as_str().unwrap_or_default();
    let order: &[&str] = match kind {
        "arrow" => &["id", "kind", "from", "to"],
        "pen" => &["id", "kind", "points"],
        _ => &["id", "kind", "x", "y", "w", "h"],
    };
    let mut out: Vec<(String, Value)> = vec![];
    for k in order {
        let value = match *k {
            "x" | "y" | "w" | "h" => {
                let [x, y, w, h] = rect(v).unwrap_or_default();
                num(match *k { "x" => x, "y" => y, "w" => w, _ => h })
            }
            "from" | "to" => pair(&v[*k]).map_or(Value::Null, |(a, b)| json!([num(a), num(b)])),
            "points" => Value::Array(v["points"].as_array().into_iter().flatten().filter_map(pair).map(|(a, b)| json!([num(a), num(b)])).collect()),
            _ => v[*k].clone(),
        };
        out.push((k.to_string(), value));
    }
    if let Some(t) = v["text"].as_str().filter(|t| !t.is_empty()) {
        out.push(("text".into(), json!(t)));
    }
    out.push(("color".into(), json!(v["color"].as_str().unwrap_or("ink"))));
    if v["fill"].as_bool() == Some(true) {
        out.push(("fill".into(), json!(true)));
    }
    let known = ["id", "kind", "x", "y", "w", "h", "from", "to", "points", "text", "color", "fill"];
    out.extend(o.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())));
    let body: Vec<String> = out.into_iter().map(|(k, v)| format!("{}: {v}", json!(k))).collect();
    format!("{{ {} }}", body.join(", "))
}

fn write(b: &Board) -> String {
    let mut out = String::from("{\n  \"type\": \"vouyboard\",\n  \"version\": 1,\n");
    if !b.title.is_empty() {
        out.push_str(&format!("  \"title\": {},\n", json!(b.title)));
    }
    out.push_str(&format!("  \"about\": {},\n", json!(ABOUT)));
    for (k, v) in &b.rest {
        out.push_str(&format!("  {}: {v},\n", json!(k)));
    }
    out.push_str("  \"items\": [");
    for (i, item) in b.items.iter().enumerate() {
        out.push_str(if i == 0 { "\n    " } else { ",\n    " });
        out.push_str(&write_item(item));
    }
    out.push_str(if b.items.is_empty() { "]\n}\n" } else { "\n  ]\n}\n" });
    out
}

pub fn fresh(name: &str) -> String {
    write(&Board { title: clean_title(if name.trim().is_empty() { "Sketch" } else { name }), rest: Map::new(), items: vec![] })
}

pub fn read(bytes: &[u8]) -> Result<Value, String> {
    let b = parse(&String::from_utf8_lossy(bytes))?;
    let items: Vec<Value> = b.items.iter().map(shown).collect();
    Ok(json!({"title": b.title, "items": items, "box": whole(&b.items).map_or(json!([0, 0, 0, 0]), |r| json!(r.map(num)))}))
}

pub fn preview(bytes: &[u8]) -> Option<Value> {
    let b = parse(&String::from_utf8_lossy(bytes)).ok()?;
    let items: Vec<Value> = b
        .items
        .iter()
        .filter(|v| good(v))
        .take(40)
        .map(|v| {
            let mut s = shown(v);
            if let Some(o) = s.as_object_mut() {
                o.retain(|k, _| ["kind", "x", "y", "w", "h", "from", "to", "points", "hex", "fill", "text"].contains(&k.as_str()));
            }
            if let Some(pts) = s["points"].as_array().filter(|p| p.len() > 24) {
                let step = pts.len().div_ceil(24);
                s["points"] = Value::Array(pts.iter().step_by(step).cloned().collect());
            }
            if let Some(t) = s["text"].as_str() {
                s["text"] = json!(t.chars().take(60).collect::<String>());
            }
            s
        })
        .collect();
    Some(json!({"box": whole(&b.items).map_or(json!([0, 0, 0, 0]), |r| json!(r.map(num))), "items": items}))
}

fn edge(r: [f64; 4], to: (f64, f64)) -> (f64, f64) {
    let (cx, cy) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
    let (gw, gh) = (r[2] + 8., r[3] + 8.);
    let (dx, dy) = (to.0 - cx, to.1 - cy);
    let k = |half: f64, d: f64| if d.abs() > 0.01 { half / d.abs() } else { f64::MAX };
    let t = k(gw / 2., dx).min(k(gh / 2., dy)).min(1.);
    (cx + dx * t, cy + dy * t)
}

fn link(v: &mut Value, places: &HashMap<String, [f64; 4]>) -> Result<(), String> {
    let place = |end: &Value| match end {
        Value::String(id) => places.get(id).copied().map(Some).ok_or_else(|| "An arrow points at an item that is not there.".to_string()),
        _ => Ok(None),
    };
    let (a, b) = (place(&v["from"])?, place(&v["to"])?);
    let mid = |r: Option<[f64; 4]>, end: &Value| r.map(|r| (r[0] + r[2] / 2., r[1] + r[3] / 2.)).or_else(|| pair(end));
    let (from, to) = (mid(a, &v["from"]), mid(b, &v["to"]));
    if let (Some(r), Some(to)) = (a, to) {
        let q = edge(r, to);
        v["from"] = json!([q.0, q.1]);
    }
    if let (Some(r), Some(from)) = (b, from) {
        let q = edge(r, from);
        v["to"] = json!([q.0, q.1]);
    }
    Ok(())
}

fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Null => vec![],
        Value::Array(a) => a.clone(),
        other => vec![other.clone()],
    }
}

fn checked(v: Value) -> Result<Value, String> {
    if v["kind"] == "pen" && v["points"].as_array().is_some_and(|p| p.len() > MAX_POINTS) {
        return Err(format!("A pen line can hold {MAX_POINTS} points."));
    }
    if good(&v) { Ok(v) } else { Err("An item is not complete. box, ellipse, text and note need x and y; an arrow needs from and to; a pen needs points.".into()) }
}

pub fn edit(text: &str, ask: &Value) -> Result<String, String> {
    let mut b = parse(text)?;
    let (add, change, remove) = (list(&ask["add"]), list(&ask["change"]), list(&ask["remove"]));
    let title = ask["title"].as_str().map(clean_title).filter(|t| !t.is_empty());
    if add.is_empty() && change.is_empty() && remove.is_empty() && title.is_none() {
        return Err("Nothing to change.".into());
    }
    for id in &remove {
        let id = id.as_str().or(id["id"].as_str()).ok_or("Say which items to remove.")?;
        let at = b.items.iter().position(|i| i["id"] == id).ok_or("An item to remove is not there anymore.")?;
        b.items.remove(at);
    }
    let mut places: HashMap<String, [f64; 4]> = b.items.iter().filter_map(|i| Some((i["id"].as_str()?.to_string(), rect(i)?))).collect();
    for c in &change {
        let id = c["id"].as_str().ok_or("Each change needs the id of its item.")?;
        let at = b.items.iter().position(|i| i["id"] == id).ok_or("An item to change is not there anymore.")?;
        if !good(&b.items[at]) {
            return Err("That item is of a kind this app can't change.".into());
        }
        let mut now = b.items[at].clone();
        for (k, v) in c.as_object().into_iter().flatten().filter(|(k, _)| *k != "id") {
            if v.is_null() {
                now.as_object_mut().map(|o| o.remove(k));
            } else {
                now[k] = v.clone();
            }
        }
        if now["kind"] == "arrow" {
            link(&mut now, &places)?;
        }
        let now = checked(now)?;
        if let Some(r) = rect(&now) {
            places.insert(id.to_string(), r);
        }
        b.items[at] = now;
    }
    if b.items.len() + add.len() > MAX_ITEMS {
        return Err(format!("A whiteboard can hold {MAX_ITEMS} items."));
    }
    for a in add {
        if !a.is_object() {
            return Err("Each new item needs a kind.".into());
        }
        let mut a = a;
        let taken = |id: &str, items: &[Value]| items.iter().any(|i| i["id"] == id);
        let id = match a["id"].as_str().filter(|s| !s.is_empty()) {
            Some(id) if taken(id, &b.items) => return Err("There already is an item with that id.".into()),
            Some(id) => id.to_string(),
            None => (b.items.len() + 1..).map(|n| format!("i{n}")).find(|id| !taken(id, &b.items)).unwrap_or_default(),
        };
        a["id"] = json!(id);
        if a["kind"] == "arrow" {
            link(&mut a, &places)?;
        }
        let a = checked(a)?;
        if let Some(r) = rect(&a) {
            places.insert(id, r);
        }
        b.items.push(a);
    }
    if let Some(t) = title {
        b.title = t;
    }
    Ok(write(&b))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn svg(bytes: &[u8]) -> Result<String, String> {
    let b = parse(&String::from_utf8_lossy(bytes))?;
    let r = whole(&b.items).unwrap_or([0., 0., 400., 300.]);
    let r = [r[0] - 24., r[1] - 24., r[2] + 48., r[3] + 48.];
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\" font-family=\"system-ui, sans-serif\" font-size=\"15\">\n<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>\n", r[0], r[1], r[2], r[3], r[2], r[3], r[0], r[1], r[2], r[3]);
    for v in b.items.iter().filter(|v| good(v)) {
        let c = hex(v["color"].as_str().unwrap_or("ink"), false);
        let fill = if v["fill"].as_bool() == Some(true) { format!("fill=\"{c}\" fill-opacity=\"0.18\"") } else { "fill=\"none\"".into() };
        let line = format!("stroke=\"{c}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
        let words = v["text"].as_str().unwrap_or_default();
        match v["kind"].as_str().unwrap_or_default() {
            "arrow" => {
                let (Some(a), Some(z)) = (pair(&v["from"]), pair(&v["to"])) else { continue };
                let ang = (z.1 - a.1).atan2(z.0 - a.0);
                let barb = |d: f64| (z.0 - 12. * (ang + d).cos(), z.1 - 12. * (ang + d).sin());
                let (l, rr) = (barb(0.5), barb(-0.5));
                out.push_str(&format!("<path d=\"M{} {}L{} {}M{} {}L{} {}L{} {}\" fill=\"none\" {line}/>\n", a.0, a.1, z.0, z.1, l.0, l.1, z.0, z.1, rr.0, rr.1));
            }
            "pen" => {
                let d: String = v["points"].as_array().into_iter().flatten().filter_map(pair).enumerate().map(|(n, q)| format!("{}{} {}", if n == 0 { "M" } else { "L" }, q.0, q.1)).collect();
                out.push_str(&format!("<path d=\"{d}\" fill=\"none\" {line}/>\n"));
            }
            kind => {
                let Some([x, y, w, h]) = rect(v) else { continue };
                out.push_str(&match kind {
                    "box" => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"8\" {fill} {line}/>\n"),
                    "note" => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"6\" fill=\"{c}\" fill-opacity=\"0.18\"/>\n"),
                    "ellipse" => format!("<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {fill} {line}/>\n", x + w / 2., y + h / 2., w / 2., h / 2.),
                    _ => String::new(),
                });
                for (n, l) in words.lines().enumerate() {
                    out.push_str(&format!("<text x=\"{}\" y=\"{}\" fill=\"{c}\">{}</text>\n", x + 10., y + 24. + n as f64 * 20., esc(l)));
                }
            }
        }
    }
    out.push_str("</svg>\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> String {
        edit(&fresh("Pricing page"), &json!({"add": [
            {"id": "a", "kind": "note", "x": 44, "y": 244, "w": 276, "h": 200, "text": "Read the old page", "color": "yellow"},
            {"id": "b", "kind": "note", "x": 464, "y": 336, "text": "Pick one price table", "color": "blue"},
            {"kind": "arrow", "from": "a", "to": "b"},
            {"kind": "pen", "points": [[90, 700], [60, 900.04]], "color": "#FFD84D"}
        ]})).unwrap()
    }

    #[test]
    fn an_empty_board_still_has_a_list_and_a_box() {
        for text in ["", "{}", r#"{"items": null}"#, r#"{"title": "Plan", "items": []}"#] {
            let v = read(text.as_bytes()).unwrap();
            assert_eq!(v["items"], json!([]), "{text}");
            assert_eq!(v["box"], json!([0, 0, 0, 0]), "{text}");
            assert_eq!(preview(text.as_bytes()).unwrap()["box"], json!([0, 0, 0, 0]));
        }
        assert_eq!(read(br#"{"items": 3}"#).unwrap_err(), "This whiteboard file is damaged.");
    }

    #[test]
    fn a_board_reads_with_colours_to_paint_and_writes_like_the_desktop() {
        let text = board();
        assert!(text.starts_with("{\n  \"type\": \"vouyboard\",\n  \"version\": 1,\n  \"title\": \"Pricing page\""));
        assert!(text.contains("\n    { \"id\": \"a\", \"kind\": \"note\", \"x\": 44, \"y\": 244, \"w\": 276, \"h\": 200, \"text\": \"Read the old page\", \"color\": \"yellow\" },"));
        let v = read(text.as_bytes()).unwrap();
        assert_eq!(v["items"][0]["hex"], "#e8c04a");
        assert_eq!(v["items"][3]["hex"], "#ffd84d");
        assert_eq!(v["items"][3]["points"][1], json!([60, 900]));
        let arrow = &v["items"][2];
        assert!(arrow["from"][0].as_f64().unwrap() > 320. && arrow["to"][0].as_f64().unwrap() < 464., "{arrow}");
        assert_eq!(edit(&text, &json!({})).unwrap_err(), "Nothing to change.");
    }

    #[test]
    fn moves_removals_and_unknown_items_are_safe() {
        let text = board().replace("\"items\": [", "\"items\": [\n    {\"id\": \"z\", \"kind\": \"sticker\", \"art\": 7},");
        let moved = edit(&text, &json!({"change": [{"id": "a", "x": 60, "text": null}], "remove": ["b"], "title": "Pricing"})).unwrap();
        let v = read(moved.as_bytes()).unwrap();
        assert_eq!(v["title"], "Pricing");
        assert_eq!(v["items"][0], json!({"id": "z", "kind": "unknown"}));
        assert!(moved.contains("{\"id\":\"z\",\"kind\":\"sticker\",\"art\":7}"));
        assert_eq!(v["items"][1]["x"], 60);
        assert_eq!(v["items"][1]["text"], "");
        assert!(!moved.contains("\"id\": \"b\""));
        assert!(edit(&text, &json!({"change": [{"id": "z", "x": 1}]})).is_err());
        assert!(edit(&text, &json!({"add": [{"kind": "box"}]})).is_err());
        assert!(edit(&text, &json!({"add": [{"id": "a", "kind": "box", "x": 1, "y": 1}]})).is_err());
        assert!(svg(moved.as_bytes()).unwrap().contains("<path d=\"M90 700L60 900\""));
        assert_eq!(preview(moved.as_bytes()).unwrap()["items"].as_array().unwrap().len(), 3);
        let odd = r#"{"title": 5, "items": [{"kind": "box", "x": 1, "y": 2}, {"id": "q", "kind": "box", "x": 0, "y": 0}, {"id": "q", "kind": "pen", "points": [[1, 1], [2, "x"]]}]}"#;
        let v = read(odd.as_bytes()).unwrap();
        assert_eq!((v["items"][0]["id"].as_str(), v["items"][2]["kind"].as_str()), (Some("i4"), Some("unknown")));
        let saved = edit(odd, &json!({"change": [{"id": "i4", "x": 9}]})).unwrap();
        assert!(saved.contains("\"title\": 5") && saved.contains("[2,\"x\"]") && saved.contains("\"id\": \"i4\", \"kind\": \"box\", \"x\": 9"), "{saved}");
    }
}
