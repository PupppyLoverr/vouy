//! Vouy's whiteboard file, version 1: a JSON object with a list of `items`.
//! Vouy keeps fields it does not know, so what its few kinds cannot show is
//! stored next to them under one key and comes back on import. Everything a
//! person changed in Vouy wins over what is stored there.

use super::board::{Board, is_web_link};
use super::model::{Edge, End, Head, Info, Kind, Limits, Node, Rect, Route, ShapeKind, TextSize};
use super::route::{self, Point};
use crate::Id;
use crate::projects::Tint;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Vouy does not open larger files or files with more items.
pub const MAX_BYTES: usize = 16 << 20;
const MAX_ITEMS: usize = 5_000;
const MAX_COORDINATE: f64 = 9.0e6;
/// Vouy keeps 32 bit numbers. Further out they are too coarse, so the export
/// moves the canvas to the middle.
const FAR: f64 = 5.0e5;
const MAX_LABEL: usize = 2_000;
const MAX_TITLE: usize = 500;
/// What a file may keep of fields that nobody knows, for each item.
const MAX_FOREIGN: usize = 4_096;
const MAX_SKIPPED: usize = 20;
/// Our own key in an item and in the file.
const OWN: &str = "aevora";
/// Where fields from the file that have no meaning here wait for an export.
const FOREIGN: &str = "vouy";
const REACH: f64 = 12.0;
const LINE: f64 = 20.0;
const ABOUT: &str = "A whiteboard for Vouy. Kinds are box, ellipse, text, note, arrow and pen. Sizes are in pixels, y goes down and later items are on top.";
const PICTURES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];

pub struct Imported {
    /// Empty when the file has no title. The file name is a good one then.
    pub title: String,
    pub board: Board,
    /// Pictures inside the file: the object's file name and the bytes.
    pub images: Vec<(String, Vec<u8>)>,
    /// What has no match here, in plain words.
    pub skipped: Vec<String>,
}

pub struct Picture {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

type Object = Map<String, Value>;

// Reading

/// Reads a `.vouyboard.json` file, version 1. All objects get new ids. Items
/// that cannot be read are left out and listed in `skipped`.
pub fn import(bytes: &[u8]) -> Result<Imported, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("the file is larger than {} MB", MAX_BYTES >> 20));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "the file is not text")?.trim_start_matches('\u{feff}');
    let root = if text.trim().is_empty() { json!({"items": []}) } else { parse(text)? };
    let root = root.as_object().ok_or("the file is not a whiteboard")?;
    if root.get("type").map_or(!root.contains_key("items"), |t| t != "vouyboard") {
        return Err("the file is not a whiteboard".into());
    }
    if root.get("version").and_then(Value::as_u64).is_some_and(|v| v > 1) {
        return Err("the whiteboard was made by a newer version of Vouy".into());
    }
    let items = match root.get("items") {
        None => &[][..],
        Some(Value::Array(items)) => items,
        Some(_) => return Err("the whiteboard has no list of items".into()),
    };

    let empty = Object::new();
    let own = root.get(OWN).and_then(Value::as_object).unwrap_or(&empty);
    let mut reader = Reader::default();
    for item in items.iter().take(MAX_ITEMS) {
        reader.item(item);
    }
    reader.skip_many("after the first 5,000 items", items.len().saturating_sub(MAX_ITEMS));
    reader.stored(own);
    let (nodes, edges) = reader.finish();

    let word = |object: &Object, key: &str| object.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let title = Some(word(own, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| word(root, "title"));
    let title = shorten(&title, MAX_TITLE).to_string();
    let mut info = Info::new(if title.is_empty() { "Whiteboard" } else { &title });
    info.description = shorten(&word(own, "description"), Limits::TEXT).to_string();
    let tags = own.get("tags").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    info.tags = tags.filter(|t| crate::tasks::is_tag(t)).take(50).map(str::to_string).collect();
    let (board, dropped) = Board::restore(info, 0, nodes, edges, Vec::new());
    reader.skip_many("with values that cannot be kept", dropped);
    let images = reader.pictures(own, &board);
    let mut skipped = reader.report();
    let known = ["type", "version", "about", "title", "items", OWN];
    skipped.extend(
        root.keys()
            .filter(|k| !known.contains(&k.as_str()))
            .take(MAX_SKIPPED)
            .map(|key| format!("The field \"{}\" of the file", shorten(key, 40))),
    );
    Ok(Imported { title, board, images, skipped })
}

fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("the file is not a whiteboard: {e}"))
}

#[derive(Default)]
struct Reader {
    nodes: Vec<Node>,
    lines: Vec<Line>,
    /// The new id for each id in the file.
    ids: HashMap<String, Id>,
    /// Objects of the file whose words stand on their own there, each with the
    /// text that holds them.
    words: Vec<(String, Id)>,
    /// How many of the nodes a person can see in Vouy. They come first.
    visible: usize,
    skipped: BTreeMap<String, usize>,
}

/// A connector before it is known what its ends touch.
struct Line {
    edge: Edge,
    ends: [Point; 2],
    /// Ends that are still where the export put them.
    kept: [bool; 2],
}

impl Reader {
    fn skip(&mut self, why: impl Into<String>) {
        self.skip_many(why, 1);
    }

    fn skip_many(&mut self, why: impl Into<String>, count: usize) {
        if count > 0 {
            *self.skipped.entry(why.into()).or_default() += count;
        }
    }

    fn report(self) -> Vec<String> {
        let more = self.skipped.len().saturating_sub(MAX_SKIPPED);
        let line =
            |(why, count): (String, usize)| format!("{count} {} {why}", if count == 1 { "item" } else { "items" });
        let mut out: Vec<String> = self.skipped.into_iter().take(MAX_SKIPPED).map(line).collect();
        if more > 0 {
            out.push(format!("Items left out for {more} other reasons"));
        }
        out
    }

    fn item(&mut self, value: &Value) {
        let Some(item) = value.as_object() else { return self.skip("that are not drawings") };
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let own = item.get(OWN).and_then(Value::as_object);
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if own.is_some_and(|o| o.contains_key("branch")) && id.ends_with("-branch") {
            return;
        }
        match kind.as_str() {
            "arrow" => match (item.get("from").and_then(point), item.get("to").and_then(point)) {
                (Some(from), Some(to)) => self.line(item, own, [from, to]),
                _ => self.skip("without a usable position"),
            },
            "pen" => {
                let points = item.get("points").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                let points: Vec<Point> = points.iter().filter_map(point).collect();
                match (points.first(), points.last()) {
                    (Some(a), Some(b)) if own.is_some_and(|o| o.contains_key("from")) => self.line(item, own, [*a, *b]),
                    (Some(_), _) => self.drawing(item, own, &points),
                    _ => self.skip("without a usable position"),
                }
            }
            "box" | "ellipse" | "text" | "note" => {
                let count = self.nodes.len();
                self.area(&kind, item, own);
                // A copy that was made in Vouy has another id and is a text like any other.
                let of = own.and_then(|o| o.get("text_of")).and_then(Value::as_str);
                let of = of.filter(|of| id.strip_suffix("-text") == Some(of));
                if let Some((of, text)) = of.zip(self.nodes.get(count)) {
                    self.words.push((of.to_string(), text.id.clone()));
                }
            }
            "" => self.skip("without a kind"),
            other => self.skip(format!("of the unknown kind \"{}\"", shorten(other, 40))),
        }
    }

    fn area(&mut self, kind: &str, item: &Object, own: Option<&Object>) {
        let Some((x, y)) = number(item.get("x")).zip(number(item.get("y"))) else {
            return self.skip("without a usable position");
        };
        let (dw, dh) = match kind {
            "note" => (160.0, 120.0),
            "text" => (200.0, 28.0),
            _ => (160.0, 90.0),
        };
        let side = |key: &str, usual: f64| {
            number(item.get(key)).filter(|n| *n > 0.0).unwrap_or(usual).clamp(Limits::MIN_SIZE, Limits::SIZE)
        };
        let filled = item.get("fill").and_then(Value::as_bool).unwrap_or(false);
        let shape = if kind == "ellipse" { ShapeKind::Ellipse } else { ShapeKind::Rounded };
        let plain = match kind {
            "note" => Kind::Sticky { text: String::new() },
            "text" => Kind::Text { text: String::new(), size: TextSize::Small },
            _ => Kind::Shape { shape, text: String::new(), filled },
        };
        let mut node = Node::new(plain, x, y).sized(side("w", dw), side("h", dh));
        if let Some(stored) = own.and_then(|own| stored_node(own, &node)) {
            if item_kind(&stored) == kind {
                node = stored;
            } else {
                node.group = stored.group;
            }
        }
        if let Kind::Shape { filled: to, .. } = &mut node.kind {
            *to = filled;
        }
        let text = words(item);
        if text.len() > Limits::TEXT {
            self.skip("with text that was too long and is now shorter");
        }
        put_words(&mut node, shorten(text, Limits::TEXT));
        self.add(item, node);
    }

    fn drawing(&mut self, item: &Object, own: Option<&Object>, points: &[Point]) {
        if points.len() > Limits::INK_POINTS {
            self.skip("with too many points, which are now simpler");
        }
        let every = if points.len() > Limits::INK_POINTS { points.len().div_ceil(Limits::INK_POINTS - 1) } else { 1 };
        let end = points.last().filter(|_| !(points.len() - 1).is_multiple_of(every) || points.len() == 1);
        let points: Vec<Point> = points.iter().step_by(every).chain(end).copied().collect();
        let Some(bounds) = points.iter().map(|p| Rect::between(*p, *p)).reduce(Rect::union) else { return };
        let least =
            |from: f64, to: f64| if to - from < Limits::MIN_SIZE { (Limits::MIN_SIZE - to + from) / 2.0 } else { 0.0 };
        let (wx, wy) = (least(bounds.x0, bounds.x1), least(bounds.y0, bounds.y1));
        let bounds = Rect::new(bounds.x0 - wx, bounds.y0 - wy, bounds.x1 + wx, bounds.y1 + wy);
        let (w, h) = (bounds.width().max(Limits::MIN_SIZE), bounds.height().max(Limits::MIN_SIZE));
        let points = points.iter().map(|(x, y)| [((x - bounds.x0) / w) as f32, ((y - bounds.y0) / h) as f32]);
        let kind = Kind::Ink { points: points.collect(), width: 2.0 };
        let mut node = Node::new(kind, bounds.x0, bounds.y0).sized(w, h);
        if let Some(mut stored) = own.and_then(|own| stored_node(own, &node))
            && let (Kind::Ink { points: to, .. }, Kind::Ink { points: from, .. }) = (&mut stored.kind, &mut node.kind)
        {
            std::mem::swap(to, from);
            node = stored;
        }
        self.add(item, node);
    }

    /// Keeps an exact color and fields nobody knows, so that they are still
    /// there when the canvas goes back to Vouy.
    fn keep_foreign(&mut self, item: &Object, tint: Tint, extra: &mut Object) {
        let known = ["id", "kind", "x", "y", "w", "h", "from", "to", "points", "text", "fill", OWN];
        let is_foreign = |key: &str, value: &Value| match key {
            "color" => value.as_str().is_some_and(|c| c != color_name(tint)),
            key => !known.contains(&key),
        };
        let foreign: Object =
            item.iter().filter(|(k, v)| is_foreign(k, v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        extra.remove(FOREIGN);
        if serde_json::to_string(&foreign).is_ok_and(|text| text.len() > MAX_FOREIGN) {
            self.skip("with unknown fields that were too large to keep");
        } else if !foreign.is_empty() {
            extra.insert(FOREIGN.into(), foreign.into());
        }
    }

    /// Gives a node what all kinds of item share: its color, its id and its
    /// place in the drawing order.
    fn add(&mut self, item: &Object, mut node: Node) {
        node.tint = tint_now(item, node.tint);
        self.keep_foreign(item, node.tint, &mut node.extra);
        self.keep(item.get("id"), node);
    }

    fn keep(&mut self, id: Option<&Value>, mut node: Node) {
        node.z = self.nodes.len() as f64 + 1.0;
        if let Some(id) = id.and_then(Value::as_str).filter(|id| !id.is_empty()) {
            self.ids.entry(id.to_string()).or_insert_with(|| node.id.clone());
        }
        self.nodes.push(node);
    }

    fn line(&mut self, item: &Object, own: Option<&Object>, ends: [Point; 2]) {
        let mut plain = Edge::new(End::Point { x: 0.0, y: 0.0 }, End::Point { x: 0.0, y: 0.0 });
        plain.route = Route::Straight;
        let stored = own.and_then(|own| {
            let mut value = own.clone();
            value.insert("id".into(), json!(plain.id));
            value.insert("updated".into(), json!(plain.updated));
            ["mark", "rev", "by", "at", "turned", "label"].iter().for_each(|key| drop(value.remove(*key)));
            Some((Edge::deserialize(Value::Object(value)).ok()?, own))
        });
        let mut ends = ends;
        let mut kept = [false; 2];
        let mut edge = plain;
        if let Some((stored, own)) = stored {
            edge = stored;
            if own.get("turned") == Some(&Value::Bool(true)) {
                ends.reverse();
            }
            if let Some([ax, ay, bx, by]) = stored_ends(own) {
                let near = |a: f64, b: f64| (a - b).abs() < 0.11 + a.abs() * 1.2e-7;
                let same = |p: Point, x: f64, y: f64| near(p.0, x) && near(p.1, y);
                kept = [same(ends[0], ax, ay), same(ends[1], bx, by)];
            }
        }
        edge.tint = tint_now(item, edge.tint);
        self.keep_foreign(item, edge.tint, &mut edge.extra);
        let label = words(item);
        if label.len() > MAX_LABEL {
            self.skip("with a label that was too long and is now shorter");
        }
        edge.label = shorten(label, MAX_LABEL).to_string();
        if let Some(id) = item.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) {
            self.ids.entry(id.to_string()).or_insert_with(|| edge.id.clone());
        }
        self.lines.push(Line { edge, ends, kept });
    }

    /// Objects that the export could not show in Vouy, such as topics in a
    /// closed branch.
    fn stored(&mut self, own: &Object) {
        self.visible = self.nodes.len();
        let list = |key: &str| own.get(key).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        for value in list("more") {
            if self.nodes.len() >= Limits::NODES {
                self.skip("beyond what a canvas holds");
                continue;
            }
            let Some(own) = value.as_object() else { continue };
            let [x, y, w, h] = ["x", "y", "w", "h"].map(|key| number(own.get(key)).unwrap_or(f64::NAN));
            let frame = Node::new(Kind::Sticky { text: String::new() }, x, y).sized(w, h);
            match stored_node(own, &frame) {
                Some(node) => self.keep(own.get("id"), node),
                None => self.skip("that could not be read"),
            }
        }
        for own in list("more_connectors").iter().filter_map(Value::as_object) {
            if self.lines.len() >= Limits::EDGES {
                self.skip("beyond what a canvas holds");
                continue;
            }
            let Some([ax, ay, bx, by]) = stored_ends(own) else {
                self.skip("that could not be read");
                continue;
            };
            let mut item = own.get(FOREIGN).and_then(Value::as_object).cloned().unwrap_or_default();
            item.insert("id".into(), own.get("id").cloned().unwrap_or_default());
            item.insert("text".into(), own.get("label").cloned().unwrap_or_default());
            self.line(&item, Some(own), [(ax, ay), (bx, by)]);
        }
    }

    fn finish(&mut self) -> (Vec<Node>, Vec<Edge>) {
        let ids = std::mem::take(&mut self.ids);
        let words = std::mem::take(&mut self.words);
        let owners: HashMap<Id, Id> =
            words.into_iter().filter_map(|(of, text)| Some((text, ids.get(&of)?.clone()))).collect();
        let (texts, mut nodes): (Vec<Node>, Vec<Node>) =
            std::mem::take(&mut self.nodes).into_iter().partition(|n| owners.contains_key(&n.id));
        let words: HashMap<&Id, &str> =
            texts.iter().filter_map(|n| Some((owners.get(&n.id)?, n.kind.text()?))).collect();
        let known = |id: Option<Id>| id.and_then(|id| ids.get(id.as_str()).cloned());
        for node in &mut nodes {
            node.group = known(node.group.take());
            if let Kind::Topic { parent, layout, .. } = &mut node.kind {
                *parent = known(parent.take());
                if parent.is_none() {
                    layout.get_or_insert_default();
                }
            }
        }
        let targets: Vec<&Node> = nodes
            .iter()
            .filter(|n| n.z <= self.visible as f64)
            .filter(|n| !matches!(n.kind, Kind::Text { .. } | Kind::Ink { .. } | Kind::Group { .. }))
            .collect();
        let connect = |end: &mut End, (x, y): Point, other: Point, kept: bool| {
            let stored = known(end.node().cloned()).filter(|_| kept);
            *end = match (stored, &end) {
                (Some(node), End::Node { side, .. }) => End::Node { node, side: *side },
                _ if kept => End::Point { x, y },
                _ => touched(&targets, (x, y), other).map_or(End::Point { x, y }, End::on),
            };
        };
        let mut edges = Vec::new();
        for Line { mut edge, ends, kept } in std::mem::take(&mut self.lines) {
            connect(&mut edge.from, ends[0], ends[1], kept[0]);
            connect(&mut edge.to, ends[1], ends[0], kept[1]);
            if edge.from.node().is_some() && edge.from.node() == edge.to.node() {
                let [from, to] = ends.map(|(x, y)| End::Point { x, y });
                (edge.from, edge.to) = (from, to);
            }
            edges.push(edge);
        }
        for node in &mut nodes {
            if let Some(text) = words.get(&node.id) {
                put_words(node, text);
            }
        }
        for edge in &mut edges {
            if let Some(text) = words.get(&edge.id) {
                edge.label = shorten(text, MAX_LABEL).to_string();
            }
        }
        (nodes, edges)
    }

    /// The board has refused objects with unsafe file names already.
    fn pictures(&mut self, own: &Object, board: &Board) -> Vec<(String, Vec<u8>)> {
        let stored = own.get("pictures").and_then(Value::as_object);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for node in board.nodes() {
            let Kind::Image { file, .. } = &node.kind else { continue };
            if !seen.insert(file) {
                continue;
            }
            let data = stored.and_then(|s| s.get(file)).and_then(|p| p.get("data")).and_then(Value::as_str);
            match data.filter(|_| is_picture_name(file)).and_then(from_base64) {
                Some(bytes) => out.push((file.clone(), bytes)),
                None => self.skip("whose picture is not in the file"),
            }
        }
        out
    }
}

fn is_picture_name(file: &str) -> bool {
    let ending = file.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase());
    let odd = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    file.len() <= 200 && !file.contains(odd) && ending.is_some_and(|e| PICTURES.contains(&e.as_str()))
}

/// Where both ends of a connector were at the time of the export.
fn stored_ends(own: &Object) -> Option<[f64; 4]> {
    let at: Vec<f64> = own.get("at")?.as_array()?.iter().filter_map(|v| number(Some(v))).collect();
    at.try_into().ok()
}

/// The object as the export stored it, in the place and size of `frame`.
fn stored_node(own: &Object, frame: &Node) -> Option<Node> {
    let mut value = own.clone();
    ["mark", "rev", "by"].iter().for_each(|key| drop(value.remove(*key)));
    value.insert("id".into(), json!(frame.id));
    value.insert("updated".into(), json!(frame.updated));
    for (key, number) in [("x", frame.x), ("y", frame.y), ("w", frame.w), ("h", frame.h), ("z", 0.0)] {
        value.insert(key.into(), json!(number));
    }
    if let Some(Value::Object(kind)) = value.get_mut("kind")
        && kind.get("type").is_some_and(|t| t == "ink")
    {
        kind.entry("points").or_insert_with(|| json!([]));
    }
    Node::deserialize(Value::Object(value)).ok()
}

/// The object that an arrow ending here means: one whose border or centre is
/// close and that the arrow does not start in. The smallest wins.
fn touched(nodes: &[&Node], (x, y): Point, other: Point) -> Option<Id> {
    let means = |n: &&&Node| {
        let (rect, (cx, cy)) = (n.rect(), n.center());
        let rim = rect.grow(REACH).has_point(x, y) && !rect.grow(-REACH).has_point(x, y);
        let central = (x - cx).abs() <= n.w / 8.0 && (y - cy).abs() <= n.h / 8.0;
        (rim || central) && !rect.has_point(other.0, other.1)
    };
    nodes.iter().filter(means).min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))).map(|n| n.id.clone())
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|n| n.is_finite() && n.abs() <= Limits::COORDINATE)
}

fn point(value: &Value) -> Option<Point> {
    let list = value.as_array()?;
    Some((number(list.first())?, number(list.get(1))?))
}

fn words(item: &Object) -> &str {
    item.get("text").and_then(Value::as_str).unwrap_or("")
}

/// The start of a text, cut between two letters.
fn shorten(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn color_name(tint: Tint) -> &'static str {
    match tint {
        Tint::Neutral => "ink",
        Tint::Red => "red",
        Tint::Orange => "orange",
        Tint::Yellow => "yellow",
        Tint::Green => "green",
        Tint::Teal => "#2a9d8f",
        Tint::Blue => "blue",
        Tint::Purple => "purple",
        Tint::Pink => "#d6569a",
    }
}

/// The tint that looks most like a color of the file.
fn tint_of(color: &str) -> Tint {
    let named = Tint::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(color) || color_name(*t) == color);
    named.or_else(|| closest_tint(color)).unwrap_or_default()
}

fn closest_tint(color: &str) -> Option<Tint> {
    let digits = color.strip_prefix('#').filter(|d| d.len() == 6)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [r, g, b] = [16, 8, 0].map(|shift| f64::from((value >> shift) & 255) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range < 0.12 {
        return Some(Tint::Neutral);
    }
    let hue = if most == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    } * 60.0;
    Some(match hue {
        h if h < 15.0 => Tint::Red,
        h if h < 40.0 => Tint::Orange,
        h if h < 68.0 => Tint::Yellow,
        h if h < 155.0 => Tint::Green,
        h if h < 195.0 => Tint::Teal,
        h if h < 250.0 => Tint::Blue,
        h if h < 290.0 => Tint::Purple,
        h if h < 345.0 => Tint::Pink,
        _ => Tint::Red,
    })
}

fn tint_now(item: &Object, stored: Tint) -> Tint {
    match item.get("color").and_then(Value::as_str) {
        Some(color) if color != color_name(stored) => tint_of(color),
        _ => stored,
    }
}

// What an object is in Vouy

fn item_kind(node: &Node) -> &'static str {
    match &node.kind {
        Kind::Sticky { .. } => "note",
        Kind::Text { .. } => "text",
        Kind::Shape { shape: ShapeKind::Ellipse, .. } => "ellipse",
        Kind::Ink { .. } => "pen",
        _ => "box",
    }
}

/// The words a person sees in Vouy for this object.
fn item_words(node: &Node) -> String {
    match &node.kind {
        Kind::Card { title, text } if title.is_empty() || text.is_empty() => format!("{title}{text}"),
        Kind::Card { title, text } => format!("{title}\n\n{text}"),
        Kind::Link { url, title } if title.is_empty() => url.clone(),
        Kind::Link { url, title } => format!("{title}\n{url}"),
        Kind::Item { target, title } => format!("{}: {title}", target.kind.label()),
        Kind::Image { file, alt } => if alt.is_empty() { file } else { alt }.clone(),
        Kind::Group { .. } | Kind::Ink { .. } => String::new(),
        other => other.text().unwrap_or("").to_string(),
    }
}

/// Takes over words that were changed in Vouy.
fn put_words(node: &mut Node, text: &str) {
    if item_words(node) == text {
        return;
    }
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let (before, last) = text.trim_end().rsplit_once('\n').unwrap_or(("", text.trim()));
    match &mut node.kind {
        Kind::Card { title, text: to } if title.is_empty() => *to = text.to_string(),
        Kind::Card { title, text: to } => {
            (*title, *to) = (first.to_string(), rest.trim_start_matches('\n').to_string())
        }
        Kind::Link { url, title } if is_web_link(last) => (*url, *title) = (last.to_string(), before.to_string()),
        Kind::Link { title, .. } => *title = text.to_string(),
        Kind::Item { .. } | Kind::Ink { .. } => {}
        other => {
            if let Some(to) = other.text_mut() {
                *to = text.to_string();
            }
        }
    }
}

// Writing

/// Writes a file that Vouy opens. `image` finds an attachment by its file
/// name. Vouy shows at most 5,000 items: the topmost objects of a larger
/// canvas are stored in the file but not shown. Pictures that would make the
/// file larger than [`MAX_BYTES`] are left out. A canvas whose texts and
/// drawings alone are larger gives a file that Vouy does not open.
pub fn export(board: &Board, image: &dyn Fn(&str) -> Option<Picture>) -> Vec<u8> {
    let hidden = board.hidden();
    let visible: Vec<&Node> = board.nodes().filter(|n| !hidden.contains(&n.id)).collect();
    let far = board.content_bounds().unwrap_or_default();
    let is_far = [far.x0, far.y0, far.x1, far.y1].iter().any(|v| v.abs() > FAR);
    let (cx, cy) = if is_far { far.center() } else { (0.0, 0.0) };
    let off = (-cx.round(), -cy.round());
    let in_reach = |n: &&Node| {
        let at = n.rect().moved(off.0, off.1);
        [at.x0, at.y0, at.x1, at.y1].iter().all(|v| v.abs() <= MAX_COORDINATE)
    };

    let mut more: Vec<Value> = Vec::new();
    let (mut groups, mut objects) = (Vec::new(), Vec::new());
    let mut shown = HashSet::new();
    for node in visible {
        if shown.len() < MAX_ITEMS && in_reach(&node) {
            shown.insert(&node.id);
            if node.is_group() { &mut groups } else { &mut objects }.push(node);
        } else {
            more.push(stored_value(node, off));
        }
    }
    more.extend(board.nodes().filter(|n| hidden.contains(&n.id)).map(|n| stored_value(n, off)));

    let mut room = MAX_ITEMS - shown.len();
    let (mut lines, mut more_lines) = (Vec::new(), Vec::new());
    let mut edges: Vec<&Edge> = board.edges().collect();
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    for edge in edges {
        let path = route::connector(edge, |id| board.node(id));
        let Some(path) = path else { continue };
        let ends = [path.start(), path.end()].map(|(x, y)| (x + off.0, y + off.1));
        let fits = ends.iter().all(|(x, y)| x.abs().max(y.abs()) <= MAX_COORDINATE);
        let is_shown = [&edge.from, &edge.to].iter().all(|end| end.node().is_none_or(|id| shown.contains(id)));
        let items = edge_items(edge, &path, ends, off);
        if fits && is_shown && items.len() <= room {
            room -= items.len();
            lines.extend(items);
        } else {
            let mut value = edge_value(edge);
            value.insert("id".into(), json!(edge.id));
            value.extend(foreign(&edge.extra));
            value.insert("label".into(), json!(edge.label));
            value.insert("at".into(), json!(ends.map(|(x, y)| [x, y]).as_flattened()));
            more_lines.push(Value::Object(value));
        }
    }

    let mut items = Vec::new();
    for group in groups {
        let title = group.kind.text().filter(|title| !title.trim().is_empty() && room > 0);
        items.push(node_item(group, off, title.is_some()));
        if let Some(title) = title {
            room -= 1;
            items.push(group_title(group, title, off));
        }
    }
    for child in objects.iter().filter(|n| n.is_topic()) {
        let parent = child.topic_parent().filter(|id| shown.contains(id)).and_then(|id| board.node(id));
        if let Some(parent) = parent.filter(|_| room > 0) {
            room -= 1;
            items.push(branch_item(board, parent, child, off));
        }
    }
    items.extend(lines);
    items.extend(objects.iter().map(|n| node_item(n, off, false)));

    let mut own = Object::new();
    own.insert("title".into(), json!(board.info().title));
    own.insert("description".into(), json!(board.info().description));
    own.insert("tags".into(), json!(board.info().tags));
    own.insert("more".into(), more.into());
    own.insert("more_connectors".into(), more_lines.into());
    let used: usize = items.iter().map(|i| i.len() + 8).sum::<usize>() + json!(own).to_string().len() + 4_096;
    own.insert("pictures".into(), pictures(board, image, MAX_BYTES.saturating_sub(used)).into());
    own.retain(|_, v| {
        !matches!(v, Value::Array(a) if a.is_empty()) && !matches!(v, Value::Object(o) if o.is_empty()) && *v != ""
    });

    let mut out = format!("{{\n  \"type\": \"vouyboard\",\n  \"version\": 1,\n  \"about\": {},\n", json!(ABOUT));
    if !own.is_empty() {
        out.push_str(&format!("  \"{OWN}\": {},\n", Value::Object(own)));
    }
    out.push_str("  \"items\": [");
    for (i, item) in items.iter().enumerate() {
        out.push_str(if i == 0 { "\n    " } else { ",\n    " });
        out.push_str(item);
    }
    out.push_str(if items.is_empty() { "]\n}\n" } else { "\n  ]\n}\n" });
    out.into_bytes()
}

fn pictures(board: &Board, image: &dyn Fn(&str) -> Option<Picture>, mut room: usize) -> Object {
    let mut out = Object::new();
    for node in board.nodes() {
        let Kind::Image { file, .. } = &node.kind else { continue };
        if out.contains_key(file) {
            continue;
        }
        let Some(picture) = image(file) else { continue };
        let size = picture.bytes.len().div_ceil(3) * 4 + file.len() + picture.media_type.len() + 64;
        if size <= room {
            room -= size;
            out.insert(file.clone(), json!({"type": picture.media_type, "data": to_base64(&picture.bytes)}));
        }
    }
    out
}

/// The object without what the item says already.
fn node_value(node: &Node) -> Object {
    let Ok(Value::Object(mut value)) = serde_json::to_value(node) else { return Object::new() };
    for key in ["id", "x", "y", "w", "h", "z", "mark", "rev", "by", "updated", FOREIGN] {
        value.remove(key);
    }
    if node.tint == Tint::Neutral {
        value.remove("tint");
    }
    value
}

fn foreign(extra: &Object) -> Option<(String, Value)> {
    extra.get(FOREIGN).map(|fields| (FOREIGN.into(), fields.clone()))
}

fn stored_value(node: &Node, off: Point) -> Value {
    let mut value = node_value(node);
    value.insert("id".into(), json!(node.id));
    value.extend(foreign(&node.extra));
    for (key, v) in [("x", node.x + off.0), ("y", node.y + off.1), ("w", node.w), ("h", node.h)] {
        value.insert(key.into(), json!(v));
    }
    value.into()
}

fn edge_value(edge: &Edge) -> Object {
    let Ok(Value::Object(mut value)) = serde_json::to_value(edge) else { return Object::new() };
    for key in ["id", "label", "mark", "rev", "by", "updated", FOREIGN] {
        value.remove(key);
    }
    value
}

/// One item on one line, with its fields in the order Vouy writes them.
struct Item(Vec<(String, Value)>);

impl Item {
    fn new(id: &str, kind: &str) -> Self {
        Self(vec![("id".into(), json!(id)), ("kind".into(), json!(kind))])
    }

    fn with(mut self, key: &str, value: Value) -> Self {
        self.0.push((key.into(), value));
        self
    }

    fn area(self, rect: Rect) -> Self {
        let (w, h) = (short(rect.width()), short(rect.height()));
        self.with("x", short(rect.x0)).with("y", short(rect.y0)).with("w", w).with("h", h)
    }

    fn text(self, text: &str) -> Self {
        if text.is_empty() { self } else { self.with("text", json!(text)) }
    }

    /// Color, fields that came from Vouy and our own.
    fn finish(self, tint: Tint, fill: bool, extra: &Object, own: Object) -> String {
        let foreign = extra.get(FOREIGN).and_then(Value::as_object);
        let exact = foreign.and_then(|f| f.get("color")).and_then(Value::as_str).filter(|c| tint_of(c) == tint);
        let mut item = self.with("color", json!(exact.unwrap_or(color_name(tint))));
        if fill {
            item = item.with("fill", json!(true));
        }
        for (key, value) in foreign.into_iter().flatten().filter(|(k, _)| *k != "color") {
            if !item.0.iter().any(|(k, _)| k == key) && !["fill", "text", OWN].contains(&key.as_str()) {
                item = item.with(key, value.clone());
            }
        }
        let fields = item.with(OWN, own.into()).0;
        let fields: Vec<String> = fields.into_iter().map(|(k, v)| format!("{}: {v}", json!(k))).collect();
        format!("{{ {} }}", fields.join(", "))
    }
}

fn short(value: f64) -> Value {
    let value = (value * 10.0).round() / 10.0;
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

fn pair((x, y): Point) -> Value {
    json!([short(x), short(y)])
}

/// `titled` when the title is an item of its own.
fn node_item(node: &Node, off: Point, titled: bool) -> String {
    let mut own = node_value(node);
    if let Some(Value::Object(kind)) = own.get_mut("kind") {
        // The item has these already.
        let plain =
            matches!(node.kind, Kind::Sticky { .. } | Kind::Text { .. } | Kind::Shape { .. } | Kind::Topic { .. });
        if plain {
            kind.remove("text");
        }
        if titled {
            kind.remove("title");
        }
        kind.remove("points");
    }
    let item = Item::new(node.id.as_str(), item_kind(node));
    let item = match &node.kind {
        Kind::Ink { points, .. } => {
            let place = |[x, y]: &[f32; 2]| {
                pair((node.x + f64::from(*x) * node.w + off.0, node.y + f64::from(*y) * node.h + off.1))
            };
            item.with("points", points.iter().map(place).collect())
        }
        _ => item.area(node.rect().moved(off.0, off.1)),
    };
    let fill = match &node.kind {
        Kind::Shape { filled, .. } => *filled,
        Kind::Card { .. } | Kind::Link { .. } | Kind::Item { .. } | Kind::Image { .. } => node.tint != Tint::Neutral,
        Kind::Topic { parent, .. } => parent.is_none(),
        _ => false,
    };
    item.text(&item_words(node)).finish(node.tint, fill, &node.extra, own)
}

fn group_title(group: &Node, title: &str, off: Point) -> String {
    let (x, y) = (group.x + off.0 + 14.0, group.y + off.1 + 10.0);
    let place = Rect::new(x, y, x + (group.w - 28.0).max(40.0), y + LINE);
    words_item(group.id.as_str(), title, place, group.tint)
}

/// Words that stand on their own in Vouy and belong to another object.
fn words_item(of: &str, text: &str, place: Rect, tint: Tint) -> String {
    let own = Object::from_iter([("text_of".to_string(), json!(of))]);
    Item::new(&format!("{of}-text"), "text").area(place).text(text).finish(tint, false, &Object::new(), own)
}

fn line_points(path: &route::Path, off: Point) -> Value {
    path.flat().map(|(x, y)| pair((x + off.0, y + off.1))).collect()
}

fn branch_item(board: &Board, parent: &Node, child: &Node, off: Point) -> String {
    let direction = root_direction(board, parent);
    let path = route::branch(parent.rect(), child.rect(), direction);
    let own = Object::from_iter([("branch".to_string(), json!(true))]);
    let item = Item::new(&format!("{}-branch", child.id), "pen").with("points", line_points(&path, off));
    item.finish(child.tint, false, &Object::new(), own)
}

fn root_direction(board: &Board, topic: &Node) -> super::model::TreeDirection {
    let mut at = topic;
    for _ in 0..1_000 {
        match at.topic_parent().and_then(|id| board.node(id)) {
            Some(parent) => at = parent,
            None => break,
        }
    }
    match &at.kind {
        Kind::Topic { layout, .. } => layout.unwrap_or_default().direction,
        _ => Default::default(),
    }
}

/// An arrow in Vouy is straight and always has a head, so a line without
/// heads becomes a drawing, with its label beside it.
fn edge_items(edge: &Edge, path: &route::Path, ends: [Point; 2], off: Point) -> Vec<String> {
    let mut own = edge_value(edge);
    let numbers = ends.map(|(x, y)| [short(x), short(y)]);
    own.insert("at".into(), numbers.into_iter().flatten().collect());
    let id = edge.id.as_str();
    let [from, to] = ends;
    let arrow = |from: Point, to: Point, own: Object| {
        let item = Item::new(id, "arrow").with("from", pair(from)).with("to", pair(to));
        vec![item.text(&edge.label).finish(edge.tint, false, &edge.extra, own)]
    };
    if edge.end == Head::Arrow {
        return arrow(from, to, own);
    }
    if edge.start == Head::Arrow {
        own.insert("turned".into(), json!(true));
        return arrow(to, from, own);
    }
    let item = Item::new(id, "pen").with("points", line_points(path, off));
    let mut out = vec![item.finish(edge.tint, false, &edge.extra, own)];
    if !edge.label.is_empty() {
        let (x, y) = path.midpoint();
        let place = Rect::new(x + 8.0, y - LINE - 4.0, x + 188.0, y - 4.0).moved(off.0, off.1);
        out.push(words_item(id, &edge.label, place, edge.tint));
    }
    out
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let bits = part.iter().fold(0_u32, |bits, b| bits << 8 | u32::from(*b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            let letter = char::from(LETTERS[(bits >> (18 - 6 * i)) as usize & 63]);
            out.push(if i <= part.len() { letter } else { '=' });
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0);
    for letter in text.trim_end_matches('=').bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    (count < 6).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::super::mind;
    use super::super::model::Side;
    use super::*;
    use crate::{Actor, Ref, RefKind};

    const EXAMPLE: &str = r#"{
      "type": "vouyboard",
      "version": 1,
      "items": [
        { "id": "i1", "kind": "box", "x": 0, "y": 0, "w": 160, "h": 90, "text": "Web app", "color": "blue", "fill": true },
        { "id": "i2", "kind": "note", "x": 220, "y": 0, "w": 160, "h": 120, "text": "Ask about caching", "color": "yellow" },
        { "id": "i3", "kind": "arrow", "from": [160, 45], "to": [220, 45], "color": "ink" }
      ]
    }"#;

    fn read(text: &str) -> Imported {
        import(text.as_bytes()).unwrap()
    }

    fn items(list: &str) -> Imported {
        read(&format!(r#"{{"type": "vouyboard", "version": 1, "items": [{list}]}}"#))
    }

    fn no_pictures(_: &str) -> Option<Picture> {
        None
    }

    fn json_of(board: &Board) -> Value {
        serde_json::from_slice(&export(board, &no_pictures)).unwrap()
    }

    fn named<'a>(board: &'a Board, title: &str) -> &'a Node {
        board.nodes().find(|n| n.title() == title).unwrap_or_else(|| panic!("no object {title}"))
    }

    /// Changes one item of an exported file, as a person or an agent would.
    fn change(file: &mut Value, id: &Id, change: impl FnOnce(&mut Object)) {
        let list = file["items"].as_array_mut().unwrap();
        change(list.iter_mut().find(|i| i["id"] == id.as_str()).unwrap().as_object_mut().unwrap());
    }

    /// One object of every kind, groups in groups, a map and connectors.
    fn rich() -> Board {
        let mut board = Board::new(Info::new("Plans"));
        let mut d = board.edit(Actor::Human, "Test");
        d.info(|i| (i.description, i.tags) = ("What we do".into(), vec!["work".into()]));
        let mut put = |kind: Kind, x: f64, y: f64, tint: Tint| d.put(Node::new(kind, x, y).tinted(tint));
        let card = put(Kind::Card { title: "Card".into(), text: "Two\n\nparts".into() }, 0.0, 0.0, Tint::Teal);
        let note = put(Kind::Sticky { text: "Note \"a\" <b>".into() }, 400.0, 0.0, Tint::Pink);
        let text = put(Kind::Text { text: "Words".into(), size: TextSize::Huge }, 0.0, 300.0, Tint::Neutral);
        let shape = Kind::Shape { shape: ShapeKind::Diamond, text: "Really?".into(), filled: true };
        let shape = put(shape, 800.5, 0.3, Tint::Red);
        let round = Kind::Shape { shape: ShapeKind::Ellipse, text: String::new(), filled: false };
        let round = put(round, 800.0, 300.0, Tint::Green);
        put(Kind::Link { url: "https://example.org/a?b=1".into(), title: "Site".into() }, 0.0, 500.0, Tint::Blue);
        let target = Ref::new(RefKind::Task, Id::new("t"));
        put(Kind::Item { target: target.clone(), title: "Task".into() }, 400.0, 500.0, Tint::Neutral);
        put(Kind::Image { file: "one.png".into(), alt: "A cat".into() }, 800.0, 500.0, Tint::Neutral);
        let points = vec![[0.0, 0.5], [0.25, 1.0], [1.0, 0.0]];
        put(Kind::Ink { points, width: 5.0 }, 1200.0, 0.0, Tint::Purple);
        d.update(&note, |n| (n.locked, n.links) = (true, vec![target]));
        d.update(&round, |n| drop(n.extra.insert("later".into(), json!({"a": [1, 2]}))));
        let inner = super::super::layout::group(&mut d, &[card.clone(), text.clone()], "Inner").unwrap();
        super::super::layout::group(&mut d, &[inner, note.clone()], "Outer").unwrap();
        let root = mind::from_outline(&mut d, "# Map\n- One\n  - Deep\n- Two\n- Three", 0.0, 1500.0).unwrap();
        let topics = mind::with_branch(&d, &root);
        let one = topics.iter().find(|t| d.node(t).unwrap().title() == "One").unwrap();
        assert!(mind::toggle(&mut d, one));

        let mut plain = Edge::new(End::on(card.clone()), End::on(note.clone()));
        (plain.label, plain.dashed, plain.tint) = ("goes".into(), true, Tint::Orange);
        let mut turned = Edge::new(End::Node { node: note, side: Side::Bottom }, End::on(shape.clone()));
        (turned.start, turned.end) = (Head::Arrow, Head::None);
        let mut line = Edge::new(End::on(shape), End::on(round));
        (line.end, line.route, line.label) = (Head::Dot, Route::Elbow, "no head".into());
        let free = Edge::new(End::Point { x: 5.0, y: 900.0 }, End::on(text));
        [plain, turned, line, free].into_iter().for_each(|e| drop(d.put_edge(e)));
        d.commit().unwrap();
        board
    }

    /// Everything about a board that must survive, without its ids.
    fn content(board: &Board) -> (Vec<String>, Vec<String>) {
        let name = |id: &Id| board.node(id).map(|n| format!("{} {}", n.kind.name(), n.title())).unwrap();
        let near = |v: f64| (v * 10.0).round() / 10.0;
        let mut nodes: Vec<String> = board
            .nodes()
            .map(|n| {
                let mut value = serde_json::to_value(n).unwrap();
                ["id", "updated", "z", "rev"].iter().for_each(|k| drop(value.as_object_mut().unwrap().remove(*k)));
                ["x", "y", "w", "h"].iter().for_each(|k| value[*k] = json!(near(value[*k].as_f64().unwrap())));
                if let Some(group) = &n.group {
                    value["group"] = json!(name(group));
                }
                if let Some(parent) = n.topic_parent() {
                    value["kind"]["parent"] = json!(name(parent));
                }
                if let Kind::Ink { points, .. } = &n.kind {
                    let round = |v: &f32| (v * 100.0).round() as i64;
                    value["kind"]["points"] = points.iter().map(|p| p.iter().map(round).collect::<Vec<_>>()).collect();
                }
                value.to_string()
            })
            .collect();
        let mut edges: Vec<String> = board
            .edges()
            .map(|e| {
                let mut value = serde_json::to_value(e).unwrap();
                ["id", "updated", "rev"].iter().for_each(|k| drop(value.as_object_mut().unwrap().remove(*k)));
                for (key, end) in [("from", &e.from), ("to", &e.to)] {
                    if let Some(node) = end.node() {
                        value[key]["node"] = json!(name(node));
                    }
                }
                value.to_string()
            })
            .collect();
        nodes.sort();
        edges.sort();
        (nodes, edges)
    }

    #[test]
    fn reads_a_board_as_vouy_describes_it() {
        let made = read(EXAMPLE);
        assert_eq!((made.title.as_str(), made.skipped.len(), made.images.len()), ("", 0, 0));
        let nodes: Vec<&Node> = made.board.nodes().collect();
        let shape = Kind::Shape { shape: ShapeKind::Rounded, text: "Web app".into(), filled: true };
        assert_eq!(
            (&nodes[0].kind, nodes[0].tint, nodes[0].rect()),
            (&shape, Tint::Blue, Rect::new(0.0, 0.0, 160.0, 90.0))
        );
        assert_eq!((&nodes[1].kind, nodes[1].tint), (&Kind::Sticky { text: "Ask about caching".into() }, Tint::Yellow));
        let edge = made.board.edges().next().unwrap();
        assert_eq!((edge.from.node(), edge.to.node()), (Some(&nodes[0].id), Some(&nodes[1].id)));
        assert_eq!((edge.start, edge.end, edge.route), (Head::None, Head::Arrow, Route::Straight));
        assert!(!made.board.can_undo());
    }

    #[test]
    fn sizes_may_be_left_out() {
        let made = items(
            r#"{"kind": "box", "x": 1, "y": 2}, {"kind": "note", "x": 0, "y": 0}, {"kind": "text", "x": 0, "y": 0, "w": -5},
               {"kind": "ellipse", "x": 0, "y": 0, "w": 1, "h": 1e300}"#,
        );
        let sizes: Vec<(f64, f64)> = made.board.nodes().map(|n| (n.w, n.h)).collect();
        assert_eq!(sizes, [(160.0, 90.0), (160.0, 120.0), (200.0, 28.0), (4.0, 90.0)]);
    }

    #[test]
    fn one_bad_item_does_not_spoil_the_rest() {
        let made = items(
            r#"7, null, {}, {"kind": 3, "x": 0, "y": 0}, {"kind": "box"}, {"kind": "box", "x": "0", "y": 0},
               {"kind": "box", "x": 1e300, "y": 0}, {"kind": "star", "x": 0, "y": 0}, {"kind": "star", "x": 0, "y": 0},
               {"kind": "pen", "points": []}, {"kind": "pen"}, {"kind": "arrow", "from": [0], "to": [1, 1]},
               {"id": 5, "kind": "note", "x": 0, "y": 0, "text": null, "color": 9, "fill": "yes", "aevora": 5},
               {"id": "ok", "kind": "text", "x": 0, "y": 0, "text": "still here", "aevora": {"kind": {"type": "new"}}}"#,
        );
        assert_eq!(made.board.nodes().map(Node::title).collect::<Vec<_>>(), ["Empty sticky", "still here"]);
        assert_eq!(
            made.skipped,
            [
                "2 items of the unknown kind \"star\"",
                "2 items that are not drawings",
                "2 items without a kind",
                "6 items without a usable position",
            ]
        );
    }

    #[test]
    fn refuses_what_is_not_a_whiteboard() {
        let refused = |text: &str| import(text.as_bytes()).err().unwrap();
        assert!(refused("{\"items\": [").starts_with("the file is not a whiteboard: "));
        assert_eq!(refused("[]"), "the file is not a whiteboard");
        assert_eq!(refused("{}"), "the file is not a whiteboard");
        assert_eq!(refused(r#"{"type": "excalidraw", "items": []}"#), "the file is not a whiteboard");
        assert_eq!(refused(r#"{"type": "vouyboard", "items": {}}"#), "the whiteboard has no list of items");
        assert_eq!(refused(r#"{"items": [], "version": 2}"#), "the whiteboard was made by a newer version of Vouy");
        assert_eq!(import(b"\xff\xfe").err().unwrap(), "the file is not text");
        assert_eq!(import(&vec![b' '; MAX_BYTES + 1]).err().unwrap(), "the file is larger than 16 MB");
        assert!(import("[".repeat(100_000).as_bytes()).is_err());
        for empty in ["", " \n", "\u{feff}", "\u{feff}{\"type\": \"vouyboard\"}", "{\"items\": []}"] {
            assert!(read(empty).board.is_empty());
        }
    }

    #[test]
    fn only_the_first_items_of_a_huge_board_are_read() {
        let one = r#"{"kind": "pen", "points": [[0, 0], [9, 9]]}"#;
        let made = items(&vec![one; MAX_ITEMS + 3].join(","));
        assert_eq!(made.board.len(), MAX_ITEMS);
        assert_eq!(made.skipped, ["3 items after the first 5,000 items"]);
    }

    #[test]
    fn long_texts_and_lines_are_shortened() {
        let points: Vec<String> = (0..50_001).map(|i| format!("[{i}, {}]", i % 7)).collect();
        let long = "\u{e4}".repeat(60_000);
        let made = items(&format!(
            r#"{{"kind": "pen", "points": [{}]}}, {{"kind": "note", "x": 0, "y": 0, "text": "{long}"}},
               {{"kind": "arrow", "from": [0, 0], "to": [9, 9], "text": "{long}"}}"#,
            points.join(",")
        ));
        assert_eq!(made.board.len(), 2);
        assert_eq!(made.skipped.len(), 3, "{:?}", made.skipped);
        let ink = made.board.nodes().next().unwrap();
        assert_eq!((ink.x, ink.w), (0.0, 50_000.0), "both ends stay");
        assert_eq!(made.board.edges().next().unwrap().label.len(), MAX_LABEL);
    }

    #[test]
    fn dots_and_straight_lines_have_a_size() {
        let made = items(r#"{"kind": "pen", "points": [[5, 5]]}, {"kind": "pen", "points": [[0, 9], [100, 9]]}"#);
        let nodes: Vec<&Node> = made.board.nodes().collect();
        assert_eq!(nodes[0].rect(), Rect::new(3.0, 3.0, 7.0, 7.0));
        assert_eq!(nodes[1].rect(), Rect::new(0.0, 7.0, 100.0, 11.0));
        assert_eq!(nodes[1].kind, Kind::Ink { points: vec![[0.0, 0.5], [1.0, 0.5]], width: 2.0 });
    }

    #[test]
    fn arrows_hold_on_to_what_they_touch() {
        let boxes = r#"{"id": "a", "kind": "box", "x": 0, "y": 0, "w": 400, "h": 400},
                       {"id": "b", "kind": "note", "x": 20, "y": 20, "w": 100, "h": 100},
                       {"id": "c", "kind": "ellipse", "x": 600, "y": 0, "w": 100, "h": 100}"#;
        let ends = |from: &str, to: &str| {
            let made = items(&format!(r#"{boxes}, {{"kind": "arrow", "from": {from}, "to": {to}}}"#));
            let ids: Vec<Id> = made.board.nodes().map(|n| n.id.clone()).collect();
            let edge = made.board.edges().next().unwrap().clone();
            [edge.from, edge.to].map(|e| e.node().and_then(|n| ids.iter().position(|id| id == n)))
        };
        assert_eq!(ends("[405, 50]", "[596, 50]"), [Some(0), Some(2)]);
        assert_eq!(ends("[120, 70]", "[650, 50]"), [Some(1), Some(2)], "the centre counts as well");
        assert_eq!(ends("[300, 100]", "[125, 70]"), [None, Some(1)]);
        assert_eq!(ends("[500, 50]", "[500, 90]"), [None, None]);
        assert_eq!(ends("[602, 50]", "[698, 50]"), [None, None], "an arrow inside one object is just an arrow");
    }

    #[test]
    fn colors_become_the_closest_tint_and_come_back_exactly() {
        for (color, tint) in [
            ("ink", Tint::Neutral),
            ("purple", Tint::Purple),
            ("#d43d3d", Tint::Red),
            ("#ff8800", Tint::Orange),
            ("#ffee00", Tint::Yellow),
            ("#00aa33", Tint::Green),
            ("#00b3a4", Tint::Teal),
            ("#1155ff", Tint::Blue),
            ("#ff55aa", Tint::Pink),
            ("#777777", Tint::Neutral),
            ("#zzzzzz", Tint::Neutral),
            ("no color", Tint::Neutral),
        ] {
            let mut made = items(&format!(r#"{{"kind": "note", "x": 0, "y": 0, "color": "{color}", "extra": [1]}}"#));
            assert_eq!(made.board.nodes().next().unwrap().tint, tint, "{color}");
            let back = json_of(&made.board);
            assert_eq!((&back["items"][0]["color"], &back["items"][0]["extra"]), (&json!(color), &json!([1])));
            let id = made.board.nodes().next().unwrap().id.clone();
            let mut d = made.board.edit(Actor::Human, "Color");
            d.update(&id, |n| n.tint = if tint == Tint::Blue { Tint::Red } else { Tint::Blue });
            d.commit().unwrap();
            let wanted = if tint == Tint::Blue { "red" } else { "blue" };
            assert_eq!(json_of(&made.board)["items"][0]["color"], wanted, "a new color replaces the exact one");
        }
        for tint in Tint::ALL {
            assert_eq!(tint_of(color_name(tint)), tint);
        }
    }

    #[test]
    fn a_whole_canvas_comes_back() {
        let board = rich();
        let file = export(&board, &|name| {
            assert_eq!(name, "one.png");
            Some(Picture { bytes: (0..=255).collect(), media_type: "image/png".into() })
        });
        let made = import(&file).unwrap();
        assert_eq!(made.skipped, [""; 0]);
        assert_eq!(made.title, "Plans");
        assert_eq!(
            (&made.board.info().description, &made.board.info().tags),
            (&"What we do".to_string(), &vec!["work".to_string()])
        );
        assert_eq!(made.images, [("one.png".to_string(), (0..=255).collect::<Vec<u8>>())]);
        assert_eq!(content(&made.board), content(&board));
        assert!(made.board.nodes().all(|n| board.node(&n.id).is_none()), "all ids are new");
        // Once more, now with everything on Vouy's grid.
        let again = import(&export(&made.board, &no_pictures)).unwrap();
        assert_eq!(content(&again.board), content(&made.board));
        assert_eq!(again.skipped, ["1 item whose picture is not in the file"]);
    }

    #[test]
    fn the_file_follows_vouys_rules() {
        let board = rich();
        let text = String::from_utf8(export(&board, &no_pictures)).unwrap();
        assert!(!text.contains("null"), "Vouy hides items with fields of a wrong type");
        let file: Value = serde_json::from_str(&text).unwrap();
        assert_eq!((&file["type"], &file["version"]), (&json!("vouyboard"), &json!(1)));
        let list = file["items"].as_array().unwrap();
        assert_eq!(text.lines().count(), list.len() + 8, "every item has its own line");
        let mut ids = HashSet::new();
        for item in list {
            assert!(ids.insert(item["id"].as_str().unwrap()), "ids are unique");
            let color = item["color"].as_str().unwrap();
            assert!(["ink", "red", "orange", "yellow", "green", "blue", "purple"].contains(&color) || color.len() == 7);
            assert!(item.get("fill").is_none_or(|f| f == true));
            assert!(item.get("text").is_none_or(Value::is_string));
            let pair = |v: &Value| v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(Value::is_number));
            match item["kind"].as_str().unwrap() {
                "arrow" => assert!(pair(&item["from"]) && pair(&item["to"])),
                "pen" => assert!(item["points"].as_array().unwrap().iter().all(pair)),
                "box" | "ellipse" | "note" | "text" => {
                    assert!(["x", "y", "w", "h"].iter().all(|k| item[*k].is_number()));
                }
                other => panic!("{other}"),
            }
        }
        let shown = |words: &str| list.iter().filter(|i| i["text"] == words).count();
        assert_eq!(
            (shown("Card\n\nTwo\n\nparts"), shown("Outer"), shown("Site\nhttps://example.org/a?b=1")),
            (1, 1, 1)
        );
        assert_eq!((shown("One"), shown("Deep")), (1, 0), "a closed branch is stored but not drawn");
        let ids: Vec<&str> = list.iter().map(|i| i["id"].as_str().unwrap()).collect();
        let place = |title: &str| ids.iter().position(|i| *i == named(&board, title).id.as_str()).unwrap();
        assert!(place("Outer") < place("Inner") && place("Inner") < place("Card"));
    }

    #[test]
    fn what_a_person_changes_in_vouy_wins() {
        let board = rich();
        let mut file = json_of(&board);
        let id = |title: &str| named(&board, title).id.clone();
        change(&mut file, &id("Card"), |i| drop(i.insert("text".into(), json!("New card\n\nNew text"))));
        change(&mut file, &id("Two"), |i| (i["x"], i["text"]) = (json!(77), json!("Second")));
        change(&mut file, &id("Really?"), |i| (i["color"], i["fill"]) = (json!("green"), json!(false)));
        change(&mut file, &id("Site"), |i| i["text"] = json!("Home\nhttps://example.org/a?b=1"));
        change(&mut file, &id("Empty shape"), |i| i["kind"] = json!("note"));
        let title = Id::parse(&format!("{}-text", id("Outer"))).unwrap();
        change(&mut file, &title, |i| i["text"] = json!("Everything"));
        let label = board.edges().find(|e| e.label == "no head").unwrap();
        change(&mut file, &Id::parse(&format!("{}-text", label.id)).unwrap(), |i| i["text"] = json!("line"));
        let made = read(&file.to_string());

        let card = Kind::Card { title: "New card".into(), text: "New text".into() };
        assert_eq!(named(&made.board, "New card").kind, card);
        assert_eq!(named(&made.board, "Second").x, 77.0);
        assert_eq!(named(&made.board, "Second").topic_parent(), Some(&named(&made.board, "Map").id));
        let shape = named(&made.board, "Really?");
        assert_eq!(shape.tint, Tint::Green);
        assert!(matches!(shape.kind, Kind::Shape { shape: ShapeKind::Diamond, filled: false, .. }));
        assert!(matches!(&named(&made.board, "Home").kind, Kind::Link { url, .. } if url.ends_with("b=1")));
        assert!(matches!(named(&made.board, "Empty sticky").kind, Kind::Sticky { .. }));
        assert!(named(&made.board, "Everything").is_group());
        assert!(made.board.edges().any(|e| e.label == "line"));
    }

    #[test]
    fn a_moved_arrow_takes_hold_of_something_else() {
        let board = rich();
        let mut file = json_of(&board);
        let arrow = board.edges().find(|e| e.label == "goes").unwrap();
        change(&mut file, &arrow.id, |i| i["to"] = json!([1300, 2000]));
        let made = read(&file.to_string());
        let arrow = made.board.edges().find(|e| e.label == "goes").unwrap();
        assert_eq!(arrow.from.node(), Some(&named(&made.board, "Card").id));
        assert_eq!(arrow.to, End::Point { x: 1300.0, y: 2000.0 });
        assert!(arrow.dashed);

        let spot = named(&board, "Really?");
        change(&mut file, &board.edges().find(|e| e.label == "goes").unwrap().id, |i| {
            i["to"] = json!([spot.x, spot.center().1]);
        });
        let made = read(&file.to_string());
        let arrow = made.board.edges().find(|e| e.label == "goes").unwrap();
        assert_eq!(arrow.to.node(), Some(&named(&made.board, "Really?").id));
    }

    #[test]
    fn things_deleted_in_vouy_leave_the_rest_whole() {
        let board = rich();
        let mut file = json_of(&board);
        let gone = ["Inner", "Card", "Map"].map(|t| named(&board, t).id.clone());
        file["items"].as_array_mut().unwrap().retain(|i| !gone.iter().any(|g| i["id"] == g.as_str()));
        let made = read(&file.to_string());
        assert_eq!(made.board.nodes().filter(|n| n.is_group()).count(), 1);
        assert!(matches!(named(&made.board, "Inner").kind, Kind::Text { .. }));
        assert_eq!(made.board.len(), board.len() - 2);
        assert_eq!(named(&made.board, "Words").group, None);
        assert!(matches!(named(&made.board, "Two").kind, Kind::Topic { parent: None, layout: Some(_), .. }));
        assert_eq!(named(&made.board, "Deep").topic_parent(), Some(&named(&made.board, "One").id));
        let arrow = made.board.edges().find(|e| e.label == "goes").unwrap();
        assert!(matches!(arrow.from, End::Point { .. }));
        assert_eq!(made.board.edges().count(), board.edges().count());
    }

    #[test]
    fn words_stay_when_what_they_belong_to_is_deleted_in_vouy() {
        let board = rich();
        let mut file = json_of(&board);
        let line = board.edges().find(|e| e.label == "no head").unwrap();
        let gone = [&named(&board, "Inner").id, &line.id];
        file["items"].as_array_mut().unwrap().retain(|i| !gone.iter().any(|g| i["id"] == g.as_str()));
        let made = read(&file.to_string());
        for words in ["Inner", "no head"] {
            assert!(matches!(named(&made.board, words).kind, Kind::Text { .. }), "{words}");
        }
        assert_eq!(made.board.edges().count(), board.edges().count() - 1);
    }

    #[test]
    fn a_title_deleted_in_vouy_is_gone() {
        let board = rich();
        let mut file = json_of(&board);
        let words = format!("{}-text", named(&board, "Inner").id);
        file["items"].as_array_mut().unwrap().retain(|i| i["id"] != words.as_str());
        let made = read(&file.to_string()).board;
        let titles: Vec<&str> = made.nodes().filter(|n| n.is_group()).map(|n| n.kind.text().unwrap()).collect();
        assert!(titles.len() == 2 && titles.contains(&"") && titles.contains(&"Outer"), "{titles:?}");
    }

    #[test]
    fn a_new_address_from_vouy_is_taken_over() {
        let board = rich();
        let id = &board.nodes().find(|n| matches!(n.kind, Kind::Link { .. })).unwrap().id;
        for (words, url, title) in [
            ("Site\nhttps://example.com/", "https://example.com/", "Site"),
            ("https://example.com/", "https://example.com/", ""),
            ("Other", "https://example.org/a?b=1", "Other"),
            ("Site\njavascript:alert(1)", "https://example.org/a?b=1", "Site\njavascript:alert(1)"),
        ] {
            let mut file = json_of(&board);
            change(&mut file, id, |i| drop(i.insert("text".into(), json!(words))));
            let made = read(&file.to_string()).board;
            let kind = Kind::Link { url: url.into(), title: title.into() };
            assert!(made.nodes().any(|n| n.kind == kind), "{words}");
        }
    }

    #[test]
    fn an_arrow_from_vouy_holds_on_to_nothing_that_is_hidden_there() {
        let board = rich();
        let mut file = json_of(&board);
        let deep = named(&board, "Deep");
        let arrow = json!({"id": "new", "kind": "arrow", "from": [deep.x, deep.y - 300.0], "to": [deep.x, deep.y]});
        file["items"].as_array_mut().unwrap().push(arrow);
        let made = read(&file.to_string()).board;
        assert_eq!(made.edges().count(), board.edges().count() + 1);
        let deep = &named(&made, "Deep").id;
        assert!(made.edges().all(|e| e.from.node() != Some(deep) && e.to.node() != Some(deep)));
    }

    #[test]
    fn fields_from_vouy_survive_while_an_object_is_hidden() {
        let mut board = rich();
        let mut d = board.edit(Actor::Human, "Test");
        let deep = d.nodes().find(|n| n.title() == "Deep").unwrap().id.clone();
        let foreign = json!({"color": "#123456", "layer": 3});
        d.update(&deep, |n| {
            n.tint = tint_of("#123456");
            n.extra.insert(FOREIGN.into(), foreign.clone());
        });
        let mut edge = Edge::new(End::on(deep), End::Point { x: 0.0, y: 0.0 });
        edge.label = "hidden".into();
        edge.extra.insert(FOREIGN.into(), json!({"layer": 4}));
        d.put_edge(edge);
        d.commit().unwrap();
        let made = read(&json_of(&board).to_string()).board;
        assert_eq!(named(&made, "Deep").extra.get(FOREIGN), Some(&foreign));
        let edge = made.edges().find(|e| e.label == "hidden").unwrap();
        assert_eq!(edge.extra.get(FOREIGN), Some(&json!({"layer": 4})));
    }

    #[test]
    fn a_drawing_with_as_many_points_as_allowed_keeps_them_all() {
        for (count, kept) in [(Limits::INK_POINTS, Limits::INK_POINTS), (Limits::INK_POINTS + 1, 10_001)] {
            let points: Vec<[usize; 2]> = (0..count).map(|i| [i, i % 7]).collect();
            let made = items(&json!({"kind": "pen", "points": points}).to_string());
            let Kind::Ink { points, .. } = &made.board.nodes().next().unwrap().kind else { panic!("no drawing") };
            assert_eq!((points.len(), made.skipped.len()), (kept, usize::from(count != kept)));
        }
    }

    #[test]
    fn what_cannot_be_kept_is_listed() {
        let long = "x".repeat(MAX_FOREIGN);
        let file = json!({
            "type": "vouyboard", "version": 1, "title": "t".repeat(300), "layers": [1],
            "items": [{"kind": "box", "x": 0, "y": 0, "note": long}],
            OWN: {"more_connectors": [{"from": {"x": 0.0, "y": 0.0}, "to": {"x": 1.0, "y": 1.0}}]}
        });
        let made = read(&file.to_string());
        assert_eq!((made.title.len(), made.board.len(), made.board.edges().count()), (300, 1, 0));
        let expected = [
            "1 item that could not be read",
            "1 item with unknown fields that were too large to keep",
            "The field \"layers\" of the file",
        ];
        assert_eq!(made.skipped, expected);
    }

    #[test]
    fn a_copy_made_in_vouy_is_an_object_of_its_own() {
        let board = rich();
        let mut file = json_of(&board);
        let list = file["items"].as_array_mut().unwrap();
        let mut copies: Vec<Value> = list.clone();
        copies.iter_mut().enumerate().for_each(|(i, copy)| copy["id"] = json!(format!("i{i}")));
        let drawn = copies.len();
        list.extend(copies);
        let made = read(&file.to_string());
        assert_eq!(made.skipped, ["1 item whose picture is not in the file"]);
        assert_eq!(made.board.len() + made.board.edges().count(), board.len() + board.edges().count() + drawn);
    }

    #[test]
    fn a_canvas_with_too_many_objects_loses_none() {
        let mut board = Board::new(Info::new("Large"));
        let mut d = board.edit(Actor::Human, "Test");
        let ids: Vec<Id> = (0..5_200)
            .map(|i| {
                let (x, y) = (f64::from(i % 80) * 200.0, f64::from(i / 80) * 200.0);
                let mut node = Node::new(Kind::Sticky { text: format!("n{i}") }, x, y);
                node.z = f64::from(i);
                d.put(node)
            })
            .collect();
        for pair in ids.windows(2).step_by(9) {
            d.put_edge(Edge::new(End::on(pair[0].clone()), End::on(pair[1].clone())));
        }
        d.commit().unwrap();
        let file = json_of(&board);
        assert_eq!(file["items"].as_array().unwrap().len(), MAX_ITEMS);
        let made = read(&file.to_string());
        assert_eq!(made.skipped, [""; 0]);
        assert_eq!(content(&made.board), content(&board));
    }

    #[test]
    fn a_canvas_far_from_the_middle_still_opens_in_vouy() {
        let mut board = Board::new(Info::new("Far"));
        let mut d = board.edit(Actor::Human, "Test");
        let note = |x: f64, text: &str| Node::new(Kind::Sticky { text: text.into() }, x, -4.0e8);
        let ids = [d.put(note(9.0e8, "a")), d.put(note(9.0e8 + 500.0, "b"))];
        d.put_edge(Edge::new(End::on(ids[0].clone()), End::on(ids[1].clone())));
        d.commit().unwrap();
        let file = json_of(&board);
        assert!(file["items"].as_array().unwrap().iter().all(|i| i["x"].as_f64().unwrap_or(0.0).abs() < 1_000.0));
        let made = read(&file.to_string());
        assert_eq!(named(&made.board, "b").x - named(&made.board, "a").x, 500.0);

        let mut d = board.edit(Actor::Human, "Test");
        d.put(note(-9.0e8, "c"));
        d.commit().unwrap();
        let made = read(&json_of(&board).to_string());
        assert_eq!(named(&made.board, "b").x - named(&made.board, "c").x, 1.8e9 + 500.0);
        assert_eq!(made.board.edges().filter(|e| e.from.node().is_some() && e.to.node().is_some()).count(), 1);
    }

    #[test]
    fn pictures_stop_where_the_file_would_be_too_large() {
        let mut board = Board::new(Info::new("Pictures"));
        let mut d = board.edit(Actor::Human, "Test");
        for name in ["a.jpg", "b.jpg", "a.jpg", "c.jpg", "gone.jpg"] {
            d.put(Node::new(Kind::Image { file: name.into(), alt: String::new() }, 0.0, 0.0));
        }
        d.commit().unwrap();
        let file = export(&board, &|name| {
            let size = if name == "b.jpg" { 12 << 20 } else { 1 << 20 };
            (name != "gone.jpg").then(|| Picture { bytes: vec![7; size], media_type: "image/jpeg".into() })
        });
        assert!(file.len() <= MAX_BYTES);
        let made = import(&file).unwrap();
        assert_eq!(
            made.images.iter().map(|(n, b)| (n.as_str(), b.len())).collect::<Vec<_>>(),
            [("a.jpg", 1 << 20), ("c.jpg", 1 << 20)]
        );
        assert_eq!(made.skipped, ["2 items whose picture is not in the file"]);
    }

    #[test]
    fn pictures_with_a_dangerous_name_stay_outside() {
        let file = |name: &str| {
            let own = json!({"kind": {"type": "image", "file": name}});
            let item = json!({"kind": "box", "x": 0, "y": 0, "aevora": own});
            json!({"items": [item], "aevora": {"pictures": {name: {"type": "image/png", "data": "QUJD"}}}}).to_string()
        };
        assert_eq!(read(&file("a.PNG")).images, [("a.PNG".to_string(), b"ABC".to_vec())]);
        for name in ["../a.png", "/etc/a.png", "a\\b.png", ".a.png", "a.exe:b.png", "a\nb.png", "run.sh", "png", ""] {
            assert!(read(&file(name)).images.is_empty(), "{name}");
        }
    }

    #[test]
    fn links_in_a_file_cannot_run_anything() {
        let item = json!({"kind": "box", "x": 0, "y": 0, "text": "Click", "aevora": {"kind": {"type": "link", "url": "javascript:x"}}});
        let made = items(&item.to_string());
        assert!(made.board.nodes().all(|n| !matches!(n.kind, Kind::Link { .. })));
    }

    #[test]
    fn an_empty_canvas_is_a_valid_file() {
        let board = Board::new(Info::new("Empty"));
        let made = import(&export(&board, &no_pictures)).unwrap();
        assert!(made.board.is_empty() && made.skipped.is_empty());
        assert_eq!(made.title, "Empty");
    }

    #[test]
    fn base64_goes_both_ways() {
        for (bytes, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(to_base64(bytes.as_bytes()), text);
            assert_eq!(from_base64(text).unwrap(), bytes.as_bytes());
        }
        assert!(from_base64("Zm9v!").is_none() && from_base64("Z").is_none());
    }

    #[test]
    fn random_files_never_break_the_reader() {
        let mut dice = mind::Dice(11);
        let words = ["box", "arrow", "pen", "note", "text", "ellipse", "", "x"];
        let value = |dice: &mut mind::Dice| match dice.below(9) {
            0 => json!(null),
            1 => json!(dice.between(-1e9, 1e9)),
            2 => json!([dice.between(-99.0, 99.0), dice.between(-99.0, 99.0)]),
            3 => json!([[dice.below(9), dice.below(9)], [dice.below(9)], [1, "2"]]),
            4 => {
                json!({"kind": {"type": (["topic", "ink", "group", "card"][dice.below(4)]), "parent": "i1"}, "group": "i2", "from": {"node": "i1"}, "to": {"node": "i3"}, "updated": 5})
            }
            5 => json!(dice.below(5) as i64 - 2),
            6 => json!(1e308),
            7 => json!(format!("i{}", dice.below(6))),
            _ => json!(words[dice.below(words.len())]),
        };
        for _ in 0..400 {
            let list: Vec<Value> = (0..dice.below(12))
                .map(|i| {
                    let mut item = json!({"id": format!("i{i}"), "kind": words[dice.below(6)], "x": 1, "y": 1, "from": [0, 0], "to": [9, 9], "points": [[1, 2], [3, 4]]});
                    for _ in 0..dice.below(5) {
                        let key = ["id", "kind", "x", "y", "w", "h", "text", "color", "fill", "from", "to", "points", "aevora", "z"][dice.below(14)];
                        item[key] = value(&mut dice);
                    }
                    item
                })
                .collect();
            let mut made = read(&json!({"items": list, "aevora": value(&mut dice)}).to_string());
            let ids: Vec<Id> = made.board.nodes().map(|n| n.id.clone()).collect();
            let mut d = made.board.edit(Actor::Human, "Touch");
            assert!(ids.iter().all(|id| d.update(id, |n| n.locked = !n.locked)));
            d.commit().unwrap();
            import(&export(&made.board, &no_pictures)).unwrap();
        }
    }
}
