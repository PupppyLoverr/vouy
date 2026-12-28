//! What an agent reads of a canvas, small enough for one answer.

use crate::error::{ApiError, Code};
use crate::fields::{self, Flag, Many, Num, Whole};
use crate::grants::Access;
use core_model::canvas::{Board, Edge, End, Kind, Node, Rect, mind, svg};
use core_model::{Actor, Id, Ref, RefKind, Workspace, markdown};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// An answer ends at about this size and says how to go on.
pub const REPLY_BYTES: usize = 12 * 1024;
const PICTURE_BYTES: usize = 256 * 1024;
const TEXT_CHARS: usize = 600;
const LINE_CHARS: usize = 2_000;
const STEPS: usize = 5;
/// More ids than this are left out of a list.
const LISTED_IDS: usize = 100;

/// Titles of linked things, as far as the agent may see them.
type Titles<'a> = &'a dyn Fn(&Ref) -> Option<String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Json,
    Outline,
    Svg,
}

/// A box given as {x, y, w, h} or [x, y, w, h].
#[derive(Clone, Copy, Debug)]
pub struct Region(pub Rect);

impl<'de> Deserialize<'de> for Region {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Sides {
            x: Num,
            y: Num,
            w: Num,
            h: Num,
        }
        let sides = match Value::deserialize(input)? {
            Value::Object(map) => fields::read::<Sides>(&map).ok().map(|s| [s.x, s.y, s.w, s.h]),
            Value::Array(list) => serde_json::from_value::<[Num; 4]>(Value::Array(list)).ok(),
            _ => None,
        };
        let [x, y, w, h] = sides.ok_or_else(|| serde::de::Error::custom("must be a box {x, y, w, h}"))?;
        Ok(Region(Rect::between((x.0, y.0), (x.0 + w.0, y.0 + h.0))))
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub canvas: Option<Id>,
    pub format: Format,
    pub ids: Option<Many<String>>,
    pub region: Option<Region>,
    pub visible: Flag,
    pub selected: Flag,
    pub types: Option<Many<String>>,
    pub text: Option<String>,
    pub limit: Option<Whole>,
    pub cursor: Option<String>,
    pub full_text: Flag,
}

/// What the person has in front of them, when this canvas is on the screen.
#[derive(Clone, Debug, Default)]
pub struct OnScreen {
    pub visible: Rect,
    pub selected: Vec<Id>,
    pub editing: Vec<Id>,
}

/// Adds a list of ids and, when it is cut, how long it really is.
pub fn put_ids(out: &mut Value, key: &str, ids: &[Id]) {
    out[key] = json!(&ids[..ids.len().min(LISTED_IDS)]);
    if ids.len() > LISTED_IDS {
        out[format!("{key}_cut_from")] = json!(ids.len());
    }
}

pub fn missing<'a>(ids: impl Iterator<Item = &'a String>) -> Vec<String> {
    ids.take(LISTED_IDS).map(|id| fields::short(id)).collect()
}

fn round(value: f64) -> Value {
    let value = (value * 10.0).round() / 10.0;
    if value.fract() == 0.0 && value.abs() < 9.0e15 { json!(value as i64) } else { json!(value) }
}

fn place(rect: Rect) -> Value {
    json!({"x": round(rect.x0), "y": round(rect.y0), "w": round(rect.width()), "h": round(rect.height())})
}

fn link(what: &Ref, titles: Titles<'_>) -> Value {
    json!({"kind": what.kind, "id": what.id, "title": titles(what)})
}

/// An object as it is now, for an answer about a conflict.
pub fn object(node: &Node, children: Option<&[Id]>, access: &Access) -> Value {
    let titles = |r: &Ref| match &node.kind {
        Kind::Item { target, title } if target == r => Some(title.clone()),
        _ => None,
    };
    let seen = |r: &Ref| access.sees(r);
    describe(node, children, &titles, &seen, true)
}

fn describe(
    node: &Node,
    children: Option<&[Id]>,
    titles: Titles<'_>,
    seen: &dyn Fn(&Ref) -> bool,
    full: bool,
) -> Value {
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| drop(out.insert(key.into(), value));
    put("id", json!(node.id));
    put("type", json!(node.kind.name()));
    let mut words = |key: &str, text: &str| {
        if text.is_empty() {
            return;
        }
        let length = text.chars().count();
        if full || length <= TEXT_CHARS {
            put(key, json!(text));
        } else {
            put(key, json!(text.chars().take(TEXT_CHARS).collect::<String>()));
            put(&format!("{key}_cut_from"), json!(length));
        }
    };
    match &node.kind {
        Kind::Card { title, text } => {
            words("title", title);
            words("text", text);
        }
        Kind::Sticky { text } => words("text", text),
        Kind::Text { text, size } => {
            words("text", text);
            put("size", json!(size));
        }
        Kind::Shape { shape, text, filled } => {
            words("text", text);
            put("shape", json!(shape));
            put("filled", json!(filled));
        }
        Kind::Image { alt, .. } => words("alt", alt),
        Kind::Link { url, title } => {
            words("title", title);
            words("url", url);
        }
        Kind::Item { target, title } => {
            if seen(target) {
                let mut target = link(target, titles);
                if target["title"].is_null() {
                    target["title"] = json!(title);
                    target["gone"] = json!(true);
                }
                put("target", target);
            } else {
                put("target", json!({"kind": target.kind, "hidden": true}));
            }
        }
        Kind::Group { title } => words("title", title),
        Kind::Topic { text, parent, collapsed, layout, .. } => {
            words("text", text);
            if let Some(parent) = parent {
                put("parent", json!(parent));
            } else {
                put("layout", json!(layout.unwrap_or_default()));
            }
            if let Some(children) = children.filter(|c| !c.is_empty()) {
                put("children", json!(&children[..children.len().min(LISTED_IDS)]));
                if children.len() > LISTED_IDS {
                    put("children_cut_from", json!(children.len()));
                }
            }
            if *collapsed {
                put("folded", json!(true));
            }
        }
        Kind::Ink { .. } => {}
    }
    for (key, value) in [("x", node.x), ("y", node.y), ("w", node.w), ("h", node.h)] {
        put(key, round(value));
    }
    if node.tint != Default::default() {
        put("tint", json!(node.tint));
    }
    if let Some(group) = &node.group {
        put("group", json!(group));
    }
    if node.locked {
        put("locked", json!(true));
    }
    let links: Vec<Value> = node.links.iter().filter(|l| seen(l)).map(|l| link(l, titles)).collect();
    if !links.is_empty() {
        put("links", json!(links));
    }
    put("rev", json!(node.rev));
    if let Some(mark) = &node.mark {
        put("changed_by", json!(mark.agent));
    }
    Value::Object(out)
}

pub fn connector(edge: &Edge) -> Value {
    let end = |end: &End| match end {
        End::Node { node, .. } => json!(node),
        End::Point { x, y } => json!({"x": round(*x), "y": round(*y)}),
    };
    let mut out = json!({"id": edge.id, "from": end(&edge.from), "to": end(&edge.to), "rev": edge.rev});
    if !edge.label.is_empty() {
        out["label"] = json!(edge.label);
    }
    let usual = Edge::new(edge.from.clone(), edge.to.clone());
    for (key, value, usual) in [
        ("route", json!(edge.route), json!(usual.route)),
        ("dashed", json!(edge.dashed), json!(usual.dashed)),
        ("start", json!(edge.start), json!(usual.start)),
        ("end", json!(edge.end), json!(usual.end)),
        ("tint", json!(edge.tint), json!(usual.tint)),
    ] {
        if value != usual {
            out[key] = value;
        }
    }
    if let Some(mark) = &edge.mark {
        out["changed_by"] = json!(mark.agent);
    }
    out
}

/// A line of an outline, not longer than what fits an answer with others.
fn cut_line(line: &str) -> String {
    match line.char_indices().nth(LINE_CHARS) {
        Some((end, _)) => format!("{} … (cut)\n", &line[..end]),
        None => format!("{line}\n"),
    }
}

/// Fills an answer until it is full. Always takes at least one item.
pub struct Page {
    used: usize,
    left: usize,
    items: usize,
}

impl Page {
    pub fn new(used: usize, limit: Option<Whole>) -> Self {
        let left = limit.map_or(usize::MAX, |l| usize::try_from(l.0).unwrap_or(usize::MAX).max(1));
        Self { used, left, items: 0 }
    }

    pub fn takes(&mut self, value: &Value) -> bool {
        let size = value.to_string().len() + 1;
        if self.left == 0 || (self.items > 0 && self.used + size > REPLY_BYTES) {
            return false;
        }
        self.used += size;
        self.left -= 1;
        self.items += 1;
        true
    }
}

struct Reader<'a> {
    ws: &'a Workspace,
    board: &'a Board,
    access: &'a Access,
    query: &'a Query,
    screen: Option<&'a OnScreen>,
}

/// Reads a canvas that is open already.
pub fn read(
    ws: &Workspace,
    board: &Board,
    access: &Access,
    agent: &str,
    query: &Query,
    screen: Option<&OnScreen>,
) -> Result<Value, ApiError> {
    let reader = Reader { ws, board, access, query, screen };
    let (nodes, missing) = reader.select()?;
    let all = nodes.len() == board.len() && query.ids.is_none();
    match query.format {
        Format::Json => reader.json(&nodes, missing, all, agent),
        Format::Outline => reader.outline(&nodes, all),
        Format::Svg => reader.picture(&nodes, all),
    }
}

impl Reader<'_> {
    fn title(&self, what: &Ref) -> Option<String> {
        self.access.sees(what).then(|| self.ws.title_of(what)).flatten()
    }

    fn select(&self) -> Result<(Vec<&Node>, Vec<String>), ApiError> {
        let query = self.query;
        let mut missing = Vec::new();
        let wanted: Option<HashSet<&str>> = query.ids.as_ref().map(|ids| {
            let known = |id: &&String| {
                Id::parse(id).is_some_and(|id| self.board.node(&id).is_some() || self.board.edge(&id).is_some())
            };
            missing = self::missing(ids.0.iter().filter(|id| !known(id)));
            ids.0.iter().map(String::as_str).collect()
        });
        if (query.visible.0 || query.selected.0) && self.screen.is_none() {
            let text = "This canvas is not on the screen, so nothing of it is visible or selected.";
            return Err(ApiError::unavailable(text));
        }
        let view = self.screen.filter(|_| query.visible.0).map(|s| s.visible);
        if let Some(types) = &query.types {
            const TYPES: [&str; 10] =
                ["card", "sticky", "text", "shape", "image", "link", "item", "group", "topic", "ink"];
            if let Some(other) = types.0.iter().find(|t| !TYPES.contains(&t.as_str())) {
                let list = TYPES.join(", ");
                return Err(ApiError::invalid(format!("\"{other}\" is not a type of object; use {list}.")));
            }
        }
        let words = query.text.as_ref().map(|t| t.to_lowercase());
        let hidden = if view.is_some() { self.board.hidden() } else { HashSet::new() };
        let selected: HashSet<&Id> = self.screen.iter().flat_map(|s| &s.selected).collect();
        let fits = |n: &&Node| {
            wanted.as_ref().is_none_or(|w| w.contains(n.id.as_str()))
                && query.region.is_none_or(|r| r.0.touches(n.rect()))
                && view.is_none_or(|v| v.touches(n.rect()) && !hidden.contains(&n.id))
                && (!query.selected.0 || selected.contains(&n.id))
                && query.types.as_ref().is_none_or(|t| t.0.iter().any(|t| t == n.kind.name()))
                && words.as_ref().is_none_or(|w| self.words_of(n).to_lowercase().contains(w))
        };
        let mut nodes: Vec<&Node> = self.board.nodes().filter(fits).collect();
        nodes.sort_by(|a, b| a.id.cmp(&b.id));
        Ok((nodes, missing))
    }

    fn words_of(&self, node: &Node) -> String {
        match &node.kind {
            Kind::Item { target, .. } => self.title(target).unwrap_or_default(),
            _ => node.all_text(),
        }
    }

    fn head(&self) -> Value {
        let info = self.board.info();
        let project = info.project.as_ref().map(|p| Ref::new(RefKind::Project, p.clone()));
        let project = project.filter(|p| self.access.sees(p)).map(|p| link(&p, &|r| self.title(r)));
        let mut out = json!({
            "id": info.id,
            "title": info.title,
            "description": info.description,
            "tags": info.tags,
            "project": project,
            "updated": info.updated,
        });
        let length = info.description.chars().count();
        if length > TEXT_CHARS && !self.query.full_text.0 {
            out["description"] = json!(info.description.chars().take(TEXT_CHARS).collect::<String>());
            out["description_cut_from"] = json!(length);
        }
        out
    }

    fn json(&self, nodes: &[&Node], missing: Vec<String>, all: bool, agent: &str) -> Result<Value, ApiError> {
        let query = self.query;
        let (phase, after) = match query.cursor.as_deref().map(|c| c.split_at_checked(2)) {
            None => ("o:", ""),
            Some(Some((phase @ ("o:" | "c:"), after))) => (phase, after),
            _ => return Err(ApiError::invalid("This cursor is not one from an earlier answer.")),
        };
        let mut out = json!({"canvas": self.head()});
        if query.cursor.is_none() {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for node in self.board.nodes() {
                *counts.entry(node.kind.name()).or_default() += 1;
            }
            out["counts"] = json!({"objects": self.board.len(), "connectors": self.board.edges().count(),
                "matching": nodes.len(), "types": counts});
            out["bounds"] = self.board.content_bounds().map_or(Value::Null, place);
            if let Some(screen) = self.screen {
                out["on_screen"] = json!({"visible": place(screen.visible)});
                if !screen.editing.is_empty() {
                    put_ids(&mut out["on_screen"], "person_is_changing", &screen.editing);
                }
                put_ids(&mut out["on_screen"], "selected", &screen.selected);
            }
            let steps = self.steps(agent);
            if !steps.is_empty() {
                out["your_last_changes"] = json!(steps);
            }
            if !missing.is_empty() {
                out["missing"] = json!(missing);
            }
        }
        let mut page = Page::new(out.to_string().len() + 80, query.limit);
        let (mut objects, mut connectors, mut next) = (Vec::new(), Vec::new(), None);
        if phase == "o:" {
            let children = mind::children_map(self.board);
            let titles = |r: &Ref| self.title(r);
            let seen = |r: &Ref| self.access.sees(r);
            let mut last = after;
            for node in nodes.iter().filter(|n| n.id.as_str() > after) {
                let below = children.get(&node.id).map(Vec::as_slice);
                let value = describe(node, below, &titles, &seen, query.full_text.0);
                if !page.takes(&value) {
                    next = Some(format!("o:{last}"));
                    break;
                }
                last = node.id.as_str();
                objects.push(value);
            }
        }
        if next.is_none() {
            let after = if phase == "c:" { after } else { "" };
            let mut last = after;
            for edge in self.connectors(nodes, all).iter().filter(|e| e.id.as_str() > after) {
                let value = connector(edge);
                if !page.takes(&value) {
                    next = Some(format!("c:{last}"));
                    break;
                }
                last = edge.id.as_str();
                connectors.push(value);
            }
        }
        out["objects"] = json!(objects);
        out["connectors"] = json!(connectors);
        if let Some(next) = next {
            out["next"] = json!(next);
        }
        Ok(out)
    }

    /// The connectors at the chosen objects, and the ones asked for by id.
    fn connectors(&self, nodes: &[&Node], all: bool) -> Vec<&Edge> {
        let chosen: HashSet<&Id> = nodes.iter().map(|n| &n.id).collect();
        let named: HashSet<&str> = self.query.ids.iter().flat_map(|ids| ids.0.iter().map(String::as_str)).collect();
        let at = |end: &End| end.node().is_some_and(|n| chosen.contains(n));
        let mut edges: Vec<&Edge> =
            self.board.edges().filter(|e| all || at(&e.from) || at(&e.to) || named.contains(e.id.as_str())).collect();
        edges.sort_by(|a, b| a.id.cmp(&b.id));
        edges
    }

    fn steps(&self, agent: &str) -> Vec<Value> {
        let own = Actor::Agent(agent.into());
        let steps = self.board.log().iter().rev().filter(|l| l.tx.by == own && !l.reverted).take(STEPS);
        steps.map(|l| json!({"tx": l.tx.id, "label": l.tx.label, "at": l.tx.at})).collect()
    }

    fn outline(&self, nodes: &[&Node], all: bool) -> Result<Value, ApiError> {
        let start: usize = match &self.query.cursor {
            None => 0,
            Some(cursor) => cursor
                .strip_prefix("l:")
                .and_then(|n| n.parse().ok())
                .ok_or_else(|| ApiError::invalid("This cursor is not one from an earlier answer."))?,
        };
        let mut text = self.outline_text(nodes, all);
        if !self.query.full_text.0 {
            text = text.lines().map(cut_line).collect();
        }
        let lines: Vec<&str> = text.lines().collect();
        let (mut used, mut end) = (0, start.min(lines.len()));
        while let Some(line) = lines.get(end) {
            // A line can be written in JSON with up to twice its size.
            if used > 0 && used + line.len() + 1 > REPLY_BYTES - 1024 {
                break;
            }
            used += line.len() + 1;
            end += 1;
        }
        let mut out = json!({"canvas": self.head(), "outline": lines[start.min(lines.len())..end].join("\n")});
        if end < lines.len() {
            out["next"] = json!(format!("l:{end}"));
        }
        Ok(out)
    }

    fn outline_text(&self, nodes: &[&Node], all: bool) -> String {
        let info = self.board.info();
        let mut out = format!("# {}\n", info.title);
        if !info.description.is_empty() {
            out += &format!("\n{}\n", info.description);
        }
        for root in nodes.iter().filter(|n| n.is_topic() && n.topic_parent().is_none()) {
            out += &format!("\n{}\n", mind::to_outline(self.board, &root.id).trim());
        }
        let mut groups: HashMap<Option<&Id>, Vec<&Node>> = HashMap::new();
        for node in nodes.iter().filter(|n| !n.is_topic()) {
            groups.entry(node.group.as_ref()).or_default().push(node);
        }
        let known: HashSet<&Id> = nodes.iter().map(|n| &n.id).collect();
        let outside: Vec<&Node> = groups
            .iter()
            .filter(|(group, _)| group.is_none_or(|g| !known.contains(g)))
            .flat_map(|(_, members)| members.iter().copied())
            .collect();
        let mut open: Vec<(usize, &Node)> = in_reading_order(outside).into_iter().rev().map(|n| (0, n)).collect();
        if !open.is_empty() {
            out += "\n";
        }
        while let Some((depth, node)) = open.pop() {
            out += &self.outline_item(node, depth);
            if let Some(members) = groups.remove(&Some(&node.id)) {
                open.extend(in_reading_order(members).into_iter().rev().map(|n| (depth + 1, n)));
            }
        }
        let edges = self.connectors(nodes, all);
        if !edges.is_empty() {
            out += "\nConnectors:\n";
        }
        for edge in edges {
            let name = |end: &End| match end {
                End::Node { node, .. } => self.board.node(node).map(|n| self.name(n)).unwrap_or_default(),
                End::Point { .. } => "a free point".into(),
            };
            let label = if edge.label.is_empty() { String::new() } else { format!(": {}", one_line(&edge.label)) };
            out += &format!("- {} -> {}{label}\n", name(&edge.from), name(&edge.to));
        }
        out
    }

    fn name(&self, node: &Node) -> String {
        match &node.kind {
            Kind::Item { target, title } if self.access.sees(target) => {
                self.title(target).unwrap_or_else(|| title.clone())
            }
            Kind::Item { target, .. } => format!("a {} you may not see", target.kind.label().to_lowercase()),
            _ => node.title(),
        }
    }

    fn outline_item(&self, node: &Node, depth: usize) -> String {
        let indent = "  ".repeat(depth);
        let mut line = format!("{indent}- [{}] {} ({})", node.kind.name(), self.name(node), node.id);
        let text = node.all_text();
        let rest: Vec<&str> = match &node.kind {
            Kind::Card { title, text } if !title.is_empty() => text.lines().collect(),
            Kind::Card { .. } | Kind::Sticky { .. } | Kind::Text { .. } | Kind::Shape { .. } => {
                text.trim().lines().skip(1).collect()
            }
            Kind::Link { url, title } if !title.is_empty() => vec![url],
            _ => Vec::new(),
        };
        line.push('\n');
        for text in rest.iter().filter(|l| !l.trim().is_empty()) {
            line += &format!("{indent}  {}\n", text.trim_end());
        }
        line
    }

    fn picture(&self, nodes: &[&Node], all: bool) -> Result<Value, ApiError> {
        let only: Vec<Id> = nodes.iter().map(|n| n.id.clone()).collect();
        let options = svg::Options { dark: false, only: (!all).then_some(&only[..]), max_side: 2000.0 };
        let text = match self.without_hidden_titles()? {
            Some(board) => svg::draw(&board, &options),
            None => svg::draw(self.board, &options),
        };
        if text.len() > PICTURE_BYTES {
            let text = format!("This picture has {} KiB. Ask for a part of it with region or ids.", text.len() / 1024);
            return Err(ApiError::new(Code::TooLarge, text));
        }
        Ok(json!({"canvas": self.head(), "svg": text}))
    }

    /// A copy for drawing, when the canvas shows titles the agent may not see.
    fn without_hidden_titles(&self) -> Result<Option<Board>, ApiError> {
        let secret = |n: &Node| matches!(&n.kind, Kind::Item { target, .. } if !self.access.sees(target));
        if !self.board.nodes().any(secret) {
            return Ok(None);
        }
        let mut copy = Board::new(self.board.info().clone());
        let mut draft = copy.edit(Actor::Human, "");
        for node in self.board.nodes() {
            let mut node = node.clone();
            if secret(&node)
                && let Kind::Item { target, title } = &mut node.kind
            {
                *title = format!("Hidden {}", target.kind.label().to_lowercase());
            }
            draft.put(node);
        }
        for edge in self.board.edges() {
            draft.put_edge(edge.clone());
        }
        draft.commit().map_err(|_| ApiError::unavailable("The picture could not be drawn."))?;
        Ok(Some(copy))
    }
}

fn one_line(text: &str) -> String {
    text.lines().map(markdown::plain_line).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// From top to bottom, and from left to right within about a row.
fn in_reading_order(mut nodes: Vec<&Node>) -> Vec<&Node> {
    let row = |n: &Node| (n.y / 80.0).floor();
    nodes.sort_by(|a, b| row(a).total_cmp(&row(b)).then(a.x.total_cmp(&b.x)).then_with(|| a.id.cmp(&b.id)));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grants::Level;
    use crate::testing::{everything, open, scratch};
    use core_model::pages::Shelf;

    struct Room {
        ws: Workspace,
        canvas: Id,
        access: Access,
        screen: Option<OnScreen>,
    }

    impl Room {
        fn new(name: &str) -> Self {
            let mut ws = open(&scratch(name));
            let canvas = ws.boards.create(core_model::canvas::Info::new("Plan"));
            Self { ws, canvas, access: everything(), screen: None }
        }

        fn put(&mut self, kind: Kind, x: f64, y: f64) -> Id {
            self.put_all([Node::new(kind, x, y)]).remove(0)
        }

        fn put_all(&mut self, nodes: impl IntoIterator<Item = Node>) -> Vec<Id> {
            let mut draft = self.ws.boards.get_mut(&self.canvas).unwrap().edit(Actor::Human, "Add");
            let ids = nodes.into_iter().map(|n| draft.put(n)).collect();
            draft.commit().unwrap();
            ids
        }

        fn read(&self, query: Value) -> Result<Value, ApiError> {
            let query: Query = fields::args(query.as_object().unwrap())?;
            let board = self.ws.boards.get(&self.canvas).unwrap();
            read(&self.ws, board, &self.access, "Vouy", &query, self.screen.as_ref())
        }

        fn ids(&self, query: Value) -> Vec<String> {
            let value = self.read(query).unwrap();
            value["objects"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap().to_string()).collect()
        }
    }

    fn sticky(text: &str) -> Kind {
        Kind::Sticky { text: text.into() }
    }

    #[test]
    fn pages_hold_everything_once_and_stay_small() {
        let mut room = Room::new("view-pages");
        let mut all = room.put_all((0..150).map(|i| Node::new(sticky(&"word ".repeat(i % 40)), 200.0 * i as f64, 0.0)));
        let board = room.ws.boards.get_mut(&room.canvas).unwrap();
        let mut draft = board.edit(Actor::Human, "Connect");
        for pair in all.windows(2) {
            draft.put_edge(Edge::new(End::on(pair[0].clone()), End::on(pair[1].clone())));
        }
        draft.commit().unwrap();
        let (mut objects, mut connectors, mut query, mut pages) = (Vec::new(), 0, json!({}), 0);
        loop {
            let value = room.read(query).unwrap();
            assert!(value.to_string().len() <= REPLY_BYTES, "{}", value.to_string().len());
            objects.extend(value["objects"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap().to_string()));
            connectors += value["connectors"].as_array().unwrap().len();
            pages += 1;
            let Some(next) = value["next"].as_str() else { break };
            query = json!({"cursor": next});
        }
        all.sort();
        assert_eq!(objects, all.iter().map(Id::to_string).collect::<Vec<_>>());
        assert!(connectors == 149 && pages > 2, "{connectors} {pages}");
        assert_eq!(room.ids(json!({"limit": 3})).len(), 3);
        assert!(room.read(json!({"cursor": "nonsense"})).is_err());
    }

    #[test]
    fn a_long_text_is_cut_and_comes_whole_on_request() {
        let mut room = Room::new("view-long");
        let text = "ä".repeat(50_000);
        let id = room.put(sticky(&text), 0.0, 0.0);
        let short = room.read(json!({})).unwrap();
        assert_eq!(short["objects"][0]["text"].as_str().unwrap().chars().count(), TEXT_CHARS);
        assert_eq!(short["objects"][0]["text_cut_from"], 50_000);
        let full = room.read(json!({"ids": [id], "full_text": true})).unwrap();
        assert_eq!(full["objects"][0]["text"], text);
    }

    #[test]
    fn filters_narrow_what_is_read() {
        let mut room = Room::new("view-filters");
        let near = room.put(sticky("Milk"), 0.0, 0.0).to_string();
        let far = room.put(Kind::Card { title: "MILK run".into(), text: String::new() }, 5000.0, 0.0).to_string();
        let other = room.put(sticky("Bread"), 0.0, 400.0);
        let mut both = [near.clone(), far.clone()];
        both.sort();
        assert_eq!(room.ids(json!({"text": "milk"})), both);
        assert_eq!(room.ids(json!({"types": "card"})), std::slice::from_ref(&far));
        assert_eq!(
            room.ids(json!({"text": "milk", "region": {"x": -10, "y": "-10", "w": 50, "h": 50}})),
            std::slice::from_ref(&near)
        );
        assert_eq!(room.ids(json!({"region": [4000, 0, 2000, 50]})), std::slice::from_ref(&far));
        let value = room.read(json!({"ids": [other, "k_gone", "not an id"]})).unwrap();
        assert_eq!((&value["missing"], &value["counts"]["matching"]), (&json!(["k_gone", "not an id"]), &json!(1)));
        assert!(room.read(json!({"types": ["blob"]})).unwrap_err().message.contains("card, sticky"));
        assert_eq!(room.read(json!({"visible": true})).unwrap_err().code, Code::Unavailable);

        let visible = Rect::new(0.0, 0.0, 800.0, 300.0);
        room.screen = Some(OnScreen { visible, selected: vec![other.clone()], editing: Vec::new() });
        assert_eq!(room.ids(json!({"visible": true})), [near]);
        assert_eq!(room.ids(json!({"selected": "true"})), [other.to_string()]);
    }

    #[test]
    fn connectors_come_with_the_objects_they_touch() {
        let mut room = Room::new("view-connectors");
        let ids: Vec<Id> = (0..3).map(|i| room.put(sticky("x"), 300.0 * i as f64, 0.0)).collect();
        let mut draft = room.ws.boards.get_mut(&room.canvas).unwrap().edit(Actor::Human, "Connect");
        let mut edge = Edge::new(End::on(ids[1].clone()), End::on(ids[2].clone()));
        edge.label = "next".into();
        let line = draft.put_edge(edge);
        draft.commit().unwrap();
        let count = |query: Value| room.read(query).unwrap()["connectors"].as_array().unwrap().len();
        assert_eq!((count(json!({"ids": [ids[0]]})), count(json!({"ids": [ids[1]]}))), (0, 1));
        let value = room.read(json!({"ids": [line]})).unwrap();
        assert_eq!(value["connectors"][0]["label"], "next");
        assert!(value["missing"].is_null());
    }

    #[test]
    fn things_an_agent_may_not_see_have_no_title() {
        let mut room = Room::new("view-hidden");
        let note = room.ws.pages.create(Shelf::Notes, "", "Salaries", "secret");
        let target = Ref::new(RefKind::Note, note);
        let id = room.put(Kind::Item { target: target.clone(), title: "Salaries".into() }, 0.0, 0.0);
        let mut draft = room.ws.boards.get_mut(&room.canvas).unwrap().edit(Actor::Human, "Link");
        draft.update(&id, |n| n.links.push(target));
        draft.commit().unwrap();
        for format in ["json", "outline", "svg"] {
            let query = json!({"format": format});
            assert!(room.read(query.clone()).unwrap().to_string().contains("Salaries"), "{format}");
            room.access.notes = Level::None;
            assert!(!room.read(query).unwrap().to_string().contains("Salaries"), "{format}");
            room.access.notes = Level::View;
        }
        room.access.notes = Level::None;
        assert_eq!(room.ids(json!({"text": "salaries"})).len(), 0);
        let node = room.ws.boards.get(&room.canvas).unwrap().node(&id).unwrap();
        assert!(!object(node, None, &room.access).to_string().contains("Salaries"));
    }

    #[test]
    fn an_outline_shows_maps_groups_and_connectors() {
        let mut room = Room::new("view-outline");
        let group = room.put(Kind::Group { title: "Week".into() }, 0.0, 500.0);
        let member = room.put(sticky("Call Ana\nabout the trip"), 20.0, 550.0);
        let mut draft = room.ws.boards.get_mut(&room.canvas).unwrap().edit(Actor::Human, "Fill");
        draft.update(&member, |n| n.group = Some(group.clone()));
        mind::from_outline(&mut draft, "Trip\n- Pack\n  - Socks", 0.0, 0.0).unwrap();
        draft.put_edge(Edge::new(End::on(member), End::Point { x: 0.0, y: 0.0 }));
        draft.commit().unwrap();
        let value = room.read(json!({"format": "outline"})).unwrap();
        let text = value["outline"].as_str().unwrap();
        for part in [
            "# Plan\n",
            "# Trip\n\n- Pack\n  - Socks",
            "- [group] Week",
            "\n  - [sticky] Call Ana",
            "\n    about the trip",
            "- Call Ana -> a free point",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        room.put_all((0..400).map(|i| Node::new(sticky(&format!("Line {i}")), 300.0 * i as f64, 2000.0)));
        let first = room.read(json!({"format": "outline"})).unwrap();
        assert!(first.to_string().len() <= REPLY_BYTES);
        let second = room.read(json!({"format": "outline", "cursor": first["next"]})).unwrap();
        assert_ne!(first["outline"], second["outline"]);
    }

    #[test]
    fn a_picture_is_drawn_and_a_huge_one_is_refused() {
        let mut room = Room::new("view-svg");
        room.put(sticky("Hello"), 0.0, 0.0);
        assert!(room.read(json!({"format": "svg"})).unwrap()["svg"].as_str().unwrap().contains("Hello"));
        room.put_all((0..3000).map(|i| Node::new(sticky(&format!("Line {i}")), 300.0 * i as f64, 2000.0)));
        assert_eq!(room.read(json!({"format": "svg"})).unwrap_err().code, Code::TooLarge);
        room.read(json!({"format": "svg", "region": [0, 0, 100, 100]})).unwrap();
    }

    #[test]
    fn long_descriptions_and_lists_do_not_fill_the_answer() {
        let mut room = Room::new("view-lists");
        let mut draft = room.ws.boards.get_mut(&room.canvas).unwrap().edit(Actor::Human, "Add");
        draft.info(|i| i.description = "d".repeat(50_000));
        let outline: String = (0..600).map(|i| format!("- t{i}\n")).collect();
        let root = mind::from_outline(&mut draft, &format!("Root\n{outline}"), 0.0, 0.0).unwrap();
        draft.commit().unwrap();
        let all: Vec<Id> = room.ws.boards.get(&room.canvas).unwrap().nodes().map(|n| n.id.clone()).collect();
        room.screen = Some(OnScreen { selected: all, ..OnScreen::default() });
        let value = room.read(json!({"ids": [root]})).unwrap();
        assert!(value.to_string().len() < REPLY_BYTES, "{}", value.to_string().len());
        assert_eq!(value["canvas"]["description_cut_from"], 50_000);
        assert_eq!(value["on_screen"]["selected_cut_from"], 601);
        let topic = &value["objects"][0];
        assert_eq!(
            (topic["children"].as_array().unwrap().len(), &topic["children_cut_from"]),
            (LISTED_IDS, &json!(600))
        );
        let full = room.read(json!({"ids": [root], "full_text": true})).unwrap();
        assert_eq!(full["canvas"]["description"].as_str().unwrap().len(), 50_000);
        let none: Vec<String> = (0..500).map(|i| format!("{i}{}", "x".repeat(200))).collect();
        assert!(room.read(json!({"ids": none})).unwrap()["missing"].to_string().len() < REPLY_BYTES);
    }

    #[test]
    fn a_very_long_line_of_an_outline_is_cut_unless_it_is_wanted() {
        let mut room = Room::new("view-line");
        room.put(sticky(&format!("First\n{}", "ä".repeat(40_000))), 0.0, 0.0);
        let short = room.read(json!({"format": "outline"})).unwrap();
        assert!(short["outline"].as_str().unwrap().ends_with("ä … (cut)") && short["next"].is_null());
        assert!(short.to_string().len() < REPLY_BYTES);
        let first = room.read(json!({"format": "outline", "full_text": true})).unwrap();
        let rest = json!({"format": "outline", "full_text": true, "cursor": first["next"]});
        assert_eq!(room.read(rest).unwrap()["outline"].as_str().unwrap().trim(), "ä".repeat(40_000));
    }
}
