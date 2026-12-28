use crate::error::{ApiError, Code};
use crate::fields::{self, Flag, Many, Maybe, Num, Whole};
use crate::grants::{Access, Level};
use crate::place::{self, Block};
use crate::view;
use core_model::canvas::layout::{self, Align, Arrange, Axis};
use core_model::canvas::{
    Board, Change, Draft, Edge, End, Head, Invalid, Kind, Node, Rect, Route, ShapeKind, Side, TextSize, TreeDirection,
    TreeLayout, mind,
};
use core_model::projects::Tint;
use core_model::{Actor, Id, Ref, RefKind, Workspace};
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

pub const MAX_OPS: usize = 500;
const MAX_TOPICS: usize = 2_000;
const MAX_CHILDREN: usize = 200;
/// The core lays out no deeper maps.
const MAX_LEVELS: usize = 200;
/// The slow layouts take a second or two for this many.
const MAX_ARRANGED: usize = 5_000;
const MAX_TAGS: usize = 50;
/// The window of the app stands still while a batch runs.
const LONGEST: Duration = Duration::from_secs(3);
/// More revisions than this are left out of an answer.
const LISTED_REVS: usize = 200;

/// One step of a batch. A batch is one transaction: all of it happens, or
/// nothing does.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Add(Box<Add>),
    Update(Box<Update>),
    Move(Move),
    Connect(Box<Connect>),
    UpdateConnector(Box<UpdateConnector>),
    Disconnect(One),
    Group(Group),
    Ungroup(One),
    MindMap(Box<MindMap>),
    AddTopic(AddTopic),
    SetParent(SetParent),
    Fold(Fold),
    Arrange(ArrangeOp),
    Describe(Describe),
}

impl Op {
    fn name(&self) -> &'static str {
        match self {
            Op::Add(_) => "add",
            Op::Update(_) => "update",
            Op::Move(_) => "move",
            Op::Connect(_) => "connect",
            Op::UpdateConnector(_) => "update_connector",
            Op::Disconnect(_) => "disconnect",
            Op::Group(_) => "group",
            Op::Ungroup(_) => "ungroup",
            Op::MindMap(_) => "mind_map",
            Op::AddTopic(_) => "add_topic",
            Op::SetParent(_) => "set_parent",
            Op::Fold(_) => "fold",
            Op::Arrange(_) => "arrange",
            Op::Describe(_) => "describe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewKind {
    Card,
    Sticky,
    Text,
    Shape,
    Link,
    Item,
    Topic,
}

/// A new object. `id` is a name such as `$plan` for later steps.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Add {
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<NewKind>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub target: Option<Ref>,
    pub shape: Option<ShapeKind>,
    pub filled: Option<Flag>,
    pub size: Option<TextSize>,
    pub parent: Option<String>,
    pub x: Option<Num>,
    pub y: Option<Num>,
    pub w: Option<Num>,
    pub h: Option<Num>,
    pub near: Option<String>,
    pub group: Option<String>,
    pub tint: Option<Tint>,
    pub links: Vec<Ref>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Update {
    pub id: String,
    pub base_rev: Option<Whole>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
    pub alt: Option<String>,
    pub shape: Option<ShapeKind>,
    pub filled: Option<Flag>,
    pub size: Option<TextSize>,
    pub x: Option<Num>,
    pub y: Option<Num>,
    pub w: Option<Num>,
    pub h: Option<Num>,
    pub tint: Option<Tint>,
    pub group: Maybe<String>,
    pub links: Option<Vec<Ref>>,
}

/// To a place, or by a distance. With several objects the place is for the top
/// left corner of all of them together.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Move {
    pub id: Option<String>,
    pub ids: Many<String>,
    pub base_rev: Option<Whole>,
    pub x: Option<Num>,
    pub y: Option<Num>,
    pub dx: Option<Num>,
    pub dy: Option<Num>,
}

/// An object, or a free point on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub enum Tip {
    Object(String),
    Point(f64, f64),
}

impl<'de> Deserialize<'de> for Tip {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Point {
            x: Num,
            y: Num,
        }
        let problem = || serde::de::Error::custom("must be the id of an object, or a point {x, y}");
        match Value::deserialize(input)? {
            Value::String(id) => Ok(Tip::Object(id)),
            Value::Object(map) => fields::read::<Point>(&map).map(|p| Tip::Point(p.x.0, p.y.0)).map_err(|_| problem()),
            _ => Err(problem()),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connect {
    #[serde(default)]
    pub id: Option<String>,
    pub from: Tip,
    pub to: Tip,
    #[serde(default)]
    pub from_side: Side,
    #[serde(default)]
    pub to_side: Side,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub route: Option<Route>,
    #[serde(default)]
    pub dashed: Flag,
    #[serde(default)]
    pub start: Option<Head>,
    #[serde(default)]
    pub end: Option<Head>,
    #[serde(default)]
    pub tint: Option<Tint>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdateConnector {
    pub id: String,
    pub base_rev: Option<Whole>,
    pub from: Option<Tip>,
    pub to: Option<Tip>,
    pub from_side: Option<Side>,
    pub to_side: Option<Side>,
    pub label: Option<String>,
    pub route: Option<Route>,
    pub dashed: Option<Flag>,
    pub start: Option<Head>,
    pub end: Option<Head>,
    pub tint: Option<Tint>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct One {
    pub id: String,
    #[serde(default)]
    pub base_rev: Option<Whole>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default)]
    pub id: Option<String>,
    pub ids: Many<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub tint: Option<Tint>,
}

/// A topic with the topics below it. A plain text is a topic without any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branch {
    pub id: Option<String>,
    pub text: String,
    pub children: Vec<Branch>,
}

impl Branch {
    fn count(&self) -> usize {
        1 + self.children.iter().map(Branch::count).sum::<usize>()
    }
}

impl Branch {
    /// Takes no copy of what is below, because a deep map would have one for
    /// each level.
    fn read(value: &Value) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            #[serde(default)]
            id: Option<String>,
            text: String,
            #[serde(default, rename = "children")]
            _children: IgnoredAny,
        }
        let map = match value {
            Value::String(text) => return Ok(Branch { text: text.clone(), ..Branch::default() }),
            Value::Object(map) => map,
            _ => return Err("must be a text, or {text, children}".into()),
        };
        let own = map.iter().filter(|(key, _)| *key != "children").map(|(k, v)| (k.clone(), v.clone())).collect();
        let Full { id, text, .. } = fields::read(&own)?;
        let below = |children: &Value| fields::items(children)?.iter().map(Branch::read).collect();
        let children: Result<Vec<Branch>, String> = map.get("children").map_or(Ok(Vec::new()), below);
        let children = children.map_err(|problem| fields::plain(&problem, Some(&"children".into())))?;
        Ok(Branch { id, text, children })
    }
}

impl<'de> Deserialize<'de> for Branch {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        Branch::read(&Value::deserialize(input)?).map_err(serde::de::Error::custom)
    }
}

/// A whole map at once, from an indented list or from nested topics.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MindMap {
    pub id: Option<String>,
    pub outline: Option<String>,
    pub root: Option<Branch>,
    pub x: Option<Num>,
    pub y: Option<Num>,
    pub direction: Option<TreeDirection>,
    pub auto: Option<Flag>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AddTopic {
    pub id: Option<String>,
    pub parent: Option<String>,
    /// Puts the new topic right after this one instead.
    pub after: Option<String>,
    pub text: String,
    pub children: Many<Branch>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetParent {
    pub id: String,
    /// Null makes the topic the centre of a map of its own.
    pub parent: Maybe<String>,
    /// Place among the children, from 0. The end when it is left out.
    pub index: Option<Whole>,
    pub base_rev: Option<Whole>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fold {
    pub id: String,
    pub folded: Flag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Tidy,
    Grid,
    Row,
    Column,
    Flow,
    Organic,
    Align,
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Line {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Along {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrangeOp {
    pub how: How,
    pub ids: Many<String>,
    /// For `align`.
    #[serde(default)]
    pub to: Option<Line>,
    /// For `distribute`.
    #[serde(default)]
    pub axis: Option<Along>,
}

/// Changes the canvas itself.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Describe {
    pub title: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Many<String>>,
    pub project: Maybe<Id>,
}

pub fn parse(values: &[Value]) -> Result<Vec<Op>, ApiError> {
    if values.is_empty() {
        return Err(ApiError::invalid("There are no operations in \"ops\"."));
    }
    if values.len() > MAX_OPS {
        let text = format!("A batch holds at most {MAX_OPS} operations and this one has {}.", values.len());
        return Err(ApiError::new(Code::TooLarge, text));
    }
    let one = |(at, value): (usize, &Value)| {
        let Value::Object(map) = value else {
            return Err(located(at, "", ApiError::invalid("an operation must be an object with an \"op\" field")));
        };
        let name = map.get("op").and_then(Value::as_str).unwrap_or("");
        if matches!(name, "delete" | "remove") {
            let text = "objects are removed with delete_canvas_objects, not here";
            return Err(located(at, name, ApiError::invalid(text)));
        }
        fields::read(map).map_err(|problem| located(at, name, ApiError::invalid(problem)))
    };
    values.iter().enumerate().map(one).collect()
}

fn located(at: usize, name: &str, error: ApiError) -> ApiError {
    let place = if name.is_empty() { format!("ops[{at}]") } else { format!("ops[{at}] ({})", fields::short(name)) };
    ApiError { message: format!("{place}: {}", fields::ended(&error.message)), ..error }.at(at)
}

/// What an agent may touch on one canvas.
pub struct Rules<'a> {
    pub access: &'a Access,
    /// The objects a person is changing at this moment.
    pub editing: &'a [Id],
}

/// What a batch did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// Nothing when the canvas already looked like that.
    pub tx: Option<Id>,
    pub seq: u64,
    pub names: BTreeMap<String, Id>,
    /// Objects and connectors that are there now, with their revisions.
    pub revs: Vec<(Id, u64)>,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub connectors: usize,
    /// Of these, the ones that are new and the ones that are gone.
    pub connectors_added: usize,
    pub connectors_removed: usize,
}

impl Applied {
    pub fn to_value(&self, canvas: &Id) -> Value {
        let mut out = json!({"canvas": canvas, "tx": self.tx, "changed": self.tx.is_some()});
        if !self.names.is_empty() {
            out["ids"] = json!(self.names);
        }
        if !self.revs.is_empty() {
            let revs: Map<String, Value> =
                self.revs.iter().take(LISTED_REVS).map(|(id, rev)| (id.to_string(), json!(rev))).collect();
            out["revs"] = Value::Object(revs);
        }
        if self.revs.len() > LISTED_REVS {
            out["revs_left_out"] = json!(self.revs.len() - LISTED_REVS);
        }
        out
    }

    /// Such as "Added 3 objects and 1 connector, changed 1 object".
    pub fn summary(&self) -> String {
        let changed = self.connectors - self.connectors_added - self.connectors_removed;
        let verbs = [
            ("added", self.added, self.connectors_added),
            ("changed", self.changed, changed),
            ("removed", self.removed, self.connectors_removed),
        ];
        let parts = verbs.into_iter().filter_map(|(verb, objects, connectors)| match (objects, connectors) {
            (0, 0) => None,
            (n, 0) => Some(format!("{verb} {}", count(n, "object"))),
            (0, n) => Some(format!("{verb} {}", count(n, "connector"))),
            (n, m) => Some(format!("{verb} {} and {}", count(n, "object"), count(m, "connector"))),
        });
        let text = match parts.collect::<Vec<_>>().join(", ") {
            text if !text.is_empty() => text,
            _ if self.tx.is_some() => "changed the details".into(),
            _ => "changed nothing".into(),
        };
        fields::sentence(&text).trim_end_matches('.').into()
    }
}

pub fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn wanted_refs(ops: &[Op]) -> Vec<Ref> {
    let mut out = Vec::new();
    for op in ops {
        match op {
            Op::Add(add) => out.extend(add.target.iter().chain(&add.links).cloned()),
            Op::Update(update) => out.extend(update.links.iter().flatten().cloned()),
            Op::Describe(Describe { project: Maybe::Set(id), .. }) => out.push(Ref::new(RefKind::Project, id.clone())),
            _ => {}
        }
    }
    out
}

/// The things the batch refers to that exist and that the agent may see.
pub fn known_refs(ws: &Workspace, ops: &[Op], access: &Access) -> HashMap<Ref, String> {
    let found = |r: Ref| Some((access.sees(&r).then(|| ws.title_of(&r))??, r));
    wanted_refs(ops).into_iter().filter_map(found).map(|(title, r)| (r, title)).collect()
}

pub fn apply(
    ws: &mut Workspace,
    canvas: &Id,
    ops: &[Op],
    by: Actor,
    rules: &Rules<'_>,
    label: Option<&str>,
) -> Result<Applied, ApiError> {
    let refs = known_refs(ws, ops, rules.access);
    run(open(ws, canvas)?, ops, by, rules, &refs, label)
}

pub fn open<'w>(ws: &'w mut Workspace, canvas: &Id) -> Result<&'w mut Board, ApiError> {
    if ws.boards.summary(canvas).is_none() {
        return Err(no_canvas(canvas));
    }
    ws.boards
        .open(canvas, &mut ws.notices)
        .map_err(|problem| ApiError::unavailable(format!("The canvas could not be opened: {problem}")))
}

pub fn no_canvas(canvas: &Id) -> ApiError {
    ApiError::not_found(format!("There is no canvas {canvas} that you may see."))
}

pub fn run(
    board: &mut Board,
    ops: &[Op],
    by: Actor,
    rules: &Rules<'_>,
    refs: &HashMap<Ref, String>,
    label: Option<&str>,
) -> Result<Applied, ApiError> {
    run_within(board, ops, by, rules, refs, label, LONGEST)
}

pub(crate) fn run_within(
    board: &mut Board,
    ops: &[Op],
    by: Actor,
    rules: &Rules<'_>,
    refs: &HashMap<Ref, String>,
    label: Option<&str>,
    longest: Duration,
) -> Result<Applied, ApiError> {
    let until = Instant::now() + longest;
    let mut planned = Vec::new();
    let mut unplaced = 0;
    for op in ops {
        match op {
            Op::Add(add) => match (add.x, add.y) {
                (Some(x), Some(y)) => {
                    let (w, h) = (add.w.map_or(240.0, |n| n.0), add.h.map_or(180.0, |n| n.0));
                    planned.push(Rect::new(x.0, y.0, x.0 + w, y.0 + h));
                }
                _ => unplaced += 1,
            },
            Op::MindMap(map) if map.x.is_none() => unplaced += 1,
            _ => {}
        }
    }
    let label = label.map_or_else(|| default_label(ops).to_string(), |l| clean(l).chars().take(120).collect());
    let mut run = Run {
        draft: board.edit(by, label),
        rules,
        refs,
        names: BTreeMap::new(),
        at: 0,
        touched: HashMap::new(),
        wide: 0,
        block: None,
        planned,
        unplaced,
    };
    for (at, op) in ops.iter().enumerate() {
        if Instant::now() >= until {
            let text = "this batch takes too long, so nothing was changed; send fewer operations at a time";
            return Err(located(at, op.name(), ApiError::new(Code::TooLarge, text)));
        }
        run.at = at;
        run.step(op).map_err(|e| located(at, op.name(), e))?;
    }
    let locate = |at: usize, error: ApiError| located(at, ops.get(at).map_or("", Op::name), error);
    run.check_people().map_err(|(at, e)| locate(at, e))?;
    let Run { draft, names, touched, wide, .. } = run;
    let tx = draft.commit().map_err(|problem| {
        let at = problem.object.as_ref().and_then(|id| touched.get(id)).copied().unwrap_or(wide);
        locate(at, refused(&problem, &names))
    })?;
    Ok(result(board, tx, names))
}

fn default_label(ops: &[Op]) -> &'static str {
    if ops.iter().all(|o| matches!(o, Op::MindMap(_))) {
        "Make a mind map"
    } else if ops.iter().all(|o| matches!(o, Op::Add(_) | Op::Connect(_) | Op::AddTopic(_) | Op::Group(_))) {
        "Add objects"
    } else if ops.iter().all(|o| matches!(o, Op::Move(_) | Op::Arrange(_))) {
        "Arrange objects"
    } else {
        "Change the canvas"
    }
}

/// Says it with the name the agent gave, because it does not know the new id.
fn refused(problem: &Invalid, names: &BTreeMap<String, Id>) -> ApiError {
    let Some(object) = &problem.object else { return ApiError::invalid(problem.reason.clone()) };
    let name = names.iter().find(|(_, id)| *id == object).map_or(object.as_str(), |(name, _)| name);
    ApiError::invalid(format!("{name}: {}", problem.reason))
}

fn result(board: &Board, tx: Option<Id>, names: BTreeMap<String, Id>) -> Applied {
    let mut out = Applied { seq: board.seq(), names, ..Applied::default() };
    let last = board.next_undo().filter(|t| Some(&t.id) == tx.as_ref());
    for change in last.map(|t| t.changes.as_slice()).unwrap_or_default() {
        match change {
            Change::Node { id, before, after } => {
                match (before, after) {
                    (None, _) => out.added += 1,
                    (_, None) => out.removed += 1,
                    _ => out.changed += 1,
                }
                out.revs.extend(board.node(id).map(|n| (id.clone(), n.rev)));
            }
            Change::Edge { id, before, after } => {
                out.connectors += 1;
                out.connectors_added += usize::from(before.is_none());
                out.connectors_removed += usize::from(after.is_none());
                out.revs.extend(board.edge(id).map(|e| (id.clone(), e.rev)));
            }
            Change::Info { .. } => {}
        }
    }
    out.tx = tx;
    out
}

pub struct Removal<'b> {
    draft: Draft<'b>,
    /// Everything that goes, with its revision: the objects, what is inside or
    /// below them, and their connectors.
    pub gone: Vec<(Id, u64)>,
    pub objects: usize,
    pub titles: Vec<String>,
}

/// Prepares taking objects or connectors off a canvas. Nothing is removed
/// before [`Removal::commit`].
pub fn removal<'b>(
    board: &'b mut Board,
    ids: &[Id],
    base_revs: &BTreeMap<String, Whole>,
    by: Actor,
    rules: &Rules<'_>,
) -> Result<Removal<'b>, ApiError> {
    let mut known = HashSet::new();
    let ids: Vec<&Id> = ids.iter().filter(|id| known.insert(id.as_str())).collect();
    if let Some(other) = base_revs.keys().find(|k| !known.contains(k.as_str())) {
        return Err(ApiError::invalid(format!("\"base_revs\" names {other}, which is not in \"ids\".")));
    }
    let titles = ids.iter().filter_map(|id| board.node(id)).map(Node::title).collect();
    let mut draft = board.edit(by, if ids.len() == 1 { "Remove an object" } else { "Remove objects" });
    for id in ids {
        let base = base_revs.get(id.as_str()).map(|w| w.0);
        if let Some(node) = draft.board().node(id) {
            check_rev(base, node.rev, || view::object(node, None, rules.access))?;
            draft.remove(id);
        } else if let Some(edge) = draft.board().edge(id) {
            check_rev(base, edge.rev, || view::connector(edge))?;
            draft.remove_edge(id);
        } else {
            return Err(ApiError::not_found(format!("There is no object {id} on this canvas.")));
        }
    }
    let mut gone = Vec::new();
    for node in draft.board().nodes().filter(|n| draft.node(&n.id).is_none()) {
        check_person(node, rules).map_err(|e| ApiError { message: fields::sentence(&e.message), ..e })?;
        gone.push((node.id.clone(), node.rev));
    }
    let objects = gone.len();
    for edge in draft.board().edges().filter(|e| draft.edge(&e.id).is_none()) {
        if rules.editing.contains(&edge.id) {
            let error = busy(&edge.id);
            return Err(ApiError { message: fields::sentence(&error.message), ..error });
        }
        gone.push((edge.id.clone(), edge.rev));
    }
    gone.sort();
    Ok(Removal { draft, gone, objects, titles })
}

impl Removal<'_> {
    pub fn commit(self) -> Result<Option<Id>, ApiError> {
        self.draft.commit().map_err(|e| ApiError::invalid(fields::sentence(&e.to_string())))
    }
}

pub fn removed(board: &Board, tx: Option<Id>) -> Applied {
    result(board, tx, BTreeMap::new())
}

fn check_rev(base: Option<u64>, rev: u64, current: impl FnOnce() -> Value) -> Result<(), ApiError> {
    match base {
        Some(base) if base != rev => {
            let text = format!("this changed since you read it: base_rev is {base} and it is at {rev} now");
            Err(ApiError::new(Code::Conflict, text).with("current", current()))
        }
        _ => Ok(()),
    }
}

fn check_person(node: &Node, rules: &Rules<'_>) -> Result<(), ApiError> {
    if node.locked {
        return Err(ApiError::forbidden(format!("{} is locked, and only a person can unlock it", node.id)));
    }
    if rules.editing.contains(&node.id) {
        return Err(busy(&node.id));
    }
    Ok(())
}

fn busy(id: &Id) -> ApiError {
    ApiError::new(Code::Busy, format!("a person is working on {id} right now, so try again in a moment"))
}

/// Text without characters that cannot be shown.
pub fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// One line without spaces around it.
pub fn clean_line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters that turn the direction of the text after them.
pub fn turns(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The start of a text that may be long.
pub fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

pub fn clean_tags(tags: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = clean_line(tag).trim_start_matches('#').replace(' ', "-");
        if tag.is_empty() || tag.len() > 100 {
            return Err("a tag must have between 1 and 100 letters".into());
        }
        if !out.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
        }
        if out.len() > MAX_TAGS {
            return Err(format!("there can be at most {MAX_TAGS} tags"));
        }
    }
    Ok(out)
}

struct Run<'a, 'b> {
    draft: Draft<'b>,
    rules: &'a Rules<'a>,
    refs: &'a HashMap<Ref, String>,
    names: BTreeMap<String, Id>,
    at: usize,
    /// The last operation that named an object.
    touched: HashMap<Id, usize>,
    /// The last operation that may have changed objects it did not name.
    wide: usize,
    block: Option<Block>,
    planned: Vec<Rect>,
    unplaced: usize,
}

type Step<T = ()> = Result<T, ApiError>;

impl Run<'_, '_> {
    fn step(&mut self, op: &Op) -> Step {
        match op {
            Op::Add(op) => self.add(op),
            Op::Update(op) => self.update(op),
            Op::Move(op) => self.move_by_op(op),
            Op::Connect(op) => self.connect(op),
            Op::UpdateConnector(op) => self.update_connector(op),
            Op::Disconnect(op) => {
                let id = self.connector(&op.id, op.base_rev)?;
                self.draft.remove_edge(&id);
                Ok(())
            }
            Op::Group(op) => self.group(op),
            Op::Ungroup(op) => {
                let id = self.group_id(&op.id)?;
                self.editable(&id, op.base_rev)?;
                self.wide = self.at;
                self.draft.ungroup(&id);
                Ok(())
            }
            Op::MindMap(op) => self.mind_map(op),
            Op::AddTopic(op) => self.add_topic(op),
            Op::SetParent(op) => self.set_parent(op),
            Op::Fold(op) => self.fold(op),
            Op::Arrange(op) => self.arrange(op),
            Op::Describe(op) => self.describe(op),
        }
    }

    // Names

    fn find(&self, name: &str) -> Step<Id> {
        if name.is_empty() {
            return Err(ApiError::invalid("the field \"id\" is missing"));
        }
        if name.starts_with('$') {
            let known = self.names.get(name).cloned();
            return known.ok_or_else(|| ApiError::not_found(format!("no earlier operation made {name}")));
        }
        Id::parse(name).ok_or_else(|| ApiError::invalid(format!("\"{name}\" is not an id")))
    }

    fn object(&mut self, name: &str) -> Step<Id> {
        let id = self.find(name)?;
        if self.draft.node(&id).is_none() {
            return Err(ApiError::not_found(format!("there is no object {name} on this canvas")));
        }
        self.touched.insert(id.clone(), self.at);
        Ok(id)
    }

    fn objects(&mut self, names: &[String]) -> Step<Vec<Id>> {
        let mut out: Vec<Id> = Vec::with_capacity(names.len());
        let mut seen = HashSet::with_capacity(names.len());
        for name in names {
            let id = self.object(name)?;
            if seen.insert(id.clone()) {
                out.push(id);
            }
        }
        if out.is_empty() { Err(ApiError::invalid("\"ids\" is empty")) } else { Ok(out) }
    }

    fn group_id(&mut self, name: &str) -> Step<Id> {
        let id = self.object(name)?;
        let ok = self.draft.node(&id).is_some_and(Node::is_group);
        if ok { Ok(id) } else { Err(ApiError::invalid(format!("{name} is not a group"))) }
    }

    fn topic(&mut self, name: &str) -> Step<Id> {
        let id = self.object(name)?;
        let ok = self.draft.node(&id).is_some_and(Node::is_topic);
        if ok { Ok(id) } else { Err(ApiError::invalid(format!("{name} is not a topic of a mind map"))) }
    }

    fn connector(&mut self, name: &str, base: Option<Whole>) -> Step<Id> {
        let id = self.find(name)?;
        if self.draft.edge(&id).is_none() {
            return Err(ApiError::not_found(format!("there is no connector {name} on this canvas")));
        }
        if let Some(edge) = self.draft.board().edge(&id) {
            check_rev(base.map(|w| w.0), edge.rev, || view::connector(edge))?;
        }
        self.touched.insert(id.clone(), self.at);
        Ok(id)
    }

    /// Checks a name for a new object before anything is made with it.
    fn new_name(&self, name: &Option<String>) -> Step {
        let Some(name) = name else { return Ok(()) };
        let short = name.strip_prefix('$').is_some_and(|n| !n.is_empty() && n.len() <= 64);
        if !short {
            return Err(ApiError::invalid(format!(
                "\"{name}\" cannot name a new object; use a name that starts with $, such as $plan"
            )));
        }
        if self.names.contains_key(name) {
            return Err(ApiError::invalid(format!("{name} is already the name of another object in this batch")));
        }
        Ok(())
    }

    fn made(&mut self, name: &Option<String>, id: &Id) -> Step {
        self.new_name(name)?;
        self.touched.insert(id.clone(), self.at);
        if let Some(name) = name {
            self.names.insert(name.clone(), id.clone());
        }
        Ok(())
    }

    // People come first

    fn editable(&self, id: &Id, base: Option<Whole>) -> Step {
        let Some(node) = self.draft.board().node(id) else { return Ok(()) };
        check_person(node, self.rules)?;
        check_rev(base.map(|w| w.0), node.rev, || view::object(node, None, self.rules.access))
    }

    /// Looks at everything that changed, because arranging one thing can move
    /// another.
    fn check_people(&self) -> Result<(), (usize, ApiError)> {
        let at = |id: &Id| self.touched.get(id).copied().unwrap_or(self.wide);
        for before in self.draft.board().nodes() {
            let now = self.draft.node(&before.id);
            let same = now.is_some_and(|n| std::ptr::eq(n, before) || n.same_content(before));
            if !same {
                check_person(before, self.rules).map_err(|e| (at(&before.id), e))?;
            }
        }
        if self.rules.editing.is_empty() {
            return Ok(());
        }
        let (hidden, hidden_before) = (mind::hidden_in(&self.draft), self.draft.board().hidden());
        for id in self.rules.editing {
            let edge = self.draft.board().edge(id);
            if edge.is_some_and(|before| self.draft.edge(id).is_none_or(|e| !e.same_content(before))) {
                return Err((at(id), busy(id)));
            }
            if hidden.contains(id) && !hidden_before.contains(id) {
                return Err((self.wide, busy(id)));
            }
        }
        Ok(())
    }

    fn known(&self, what: &Ref) -> Step<String> {
        self.refs.get(what).cloned().ok_or_else(|| {
            let kind = what.kind.label().to_lowercase();
            ApiError::not_found(format!("there is no {kind} {} that you may see", what.id))
        })
    }

    fn known_links(&self, links: &[Ref]) -> Step<Vec<Ref>> {
        let mut out: Vec<Ref> = Vec::new();
        for link in links {
            self.known(link)?;
            if !out.contains(link) {
                out.push(link.clone());
            }
        }
        Ok(out)
    }

    // Objects

    fn spot(&mut self, w: f64, h: f64) -> Rect {
        let (planned, unplaced) = (&self.planned, self.unplaced);
        let draft = &self.draft;
        let block = self.block.get_or_insert_with(|| {
            let taken = planned.iter().copied().chain(place::bounds(draft)).reduce(Rect::union);
            Block::beside(taken, unplaced)
        });
        block.next(draft, w, h)
    }

    fn add(&mut self, op: &Add) -> Step {
        self.new_name(&op.id)?;
        let kind = self.new_kind(op)?;
        let place = both(op.x, op.y)?;
        let links = self.known_links(&op.links)?;
        let group = op.group.as_ref().map(|g| self.group_id(g)).transpose()?;
        let id = if let Kind::Topic { text, .. } = &kind {
            if group.is_some() || op.near.is_some() || op.w.is_some() || op.h.is_some() {
                return Err(ApiError::invalid("a topic takes its place and size from its map"));
            }
            match &op.parent {
                Some(_) if place.is_some() => {
                    return Err(ApiError::invalid("a topic with a parent takes its place from the map"));
                }
                Some(parent) => self.child(parent, text)?,
                None => self.new_map(place, |draft, x, y| Some(mind::create(draft, text, x, y)))?,
            }
        } else {
            let (w, h) = place::size_for(&kind);
            let (w, h) = (op.w.map_or(w, |n| n.0), op.h.map_or(h, |n| n.0));
            let spot = match (place, &op.near, &group) {
                (Some((x, y)), _, _) => Rect::new(x, y, x + w, y + h),
                (None, _, Some(group)) => self.in_group(group, w, h)?,
                (None, Some(near), None) => {
                    let near = self.object(near)?;
                    let beside = self.draft.node(&near).map(Node::rect).unwrap_or_default();
                    place::next_to(&self.draft, beside, w, h)
                }
                (None, None, None) => self.spot(w, h),
            };
            let mut node = Node::new(kind, spot.x0, spot.y0).sized(w, h);
            node.group = group;
            self.draft.put(node)
        };
        self.draft.update(&id, |n| {
            n.links = links;
            n.tint = op.tint.unwrap_or(n.tint);
        });
        self.made(&op.id, &id)
    }

    fn in_group(&mut self, group: &Id, w: f64, h: f64) -> Step<Rect> {
        let (spot, frame) = place::in_group(&self.draft, group, w, h)
            .ok_or_else(|| ApiError::not_found("the group is not there any more"))?;
        self.draft.update(group, |g| {
            (g.x, g.y, g.w, g.h) = (frame.x0, frame.y0, frame.width(), frame.height());
        });
        Ok(spot)
    }

    fn new_kind(&self, op: &Add) -> Step<Kind> {
        let kind = op.kind.ok_or_else(|| ApiError::invalid("the field \"type\" is missing"))?;
        let allowed: &[&str] = match kind {
            NewKind::Card => &["title", "text"],
            NewKind::Sticky => &["text"],
            NewKind::Text => &["text", "size"],
            NewKind::Shape => &["text", "shape", "filled"],
            NewKind::Link => &["url", "title"],
            NewKind::Item => &["target"],
            NewKind::Topic => &["text", "parent"],
        };
        let given = [
            ("title", op.title.is_some()),
            ("text", op.text.is_some()),
            ("url", op.url.is_some()),
            ("target", op.target.is_some()),
            ("shape", op.shape.is_some()),
            ("filled", op.filled.is_some()),
            ("size", op.size.is_some()),
            ("parent", op.parent.is_some()),
        ];
        if let Some((name, _)) = given.iter().find(|(name, set)| *set && !allowed.contains(name)) {
            let kind = format!("{kind:?}").to_lowercase();
            return Err(ApiError::invalid(format!(
                "an object of type {kind} has no \"{name}\"; besides its place it has {}",
                allowed.join(", ")
            )));
        }
        let text = op.text.as_deref().map(clean).unwrap_or_default();
        let title = op.title.as_deref().map(clean_line).unwrap_or_default();
        Ok(match kind {
            NewKind::Card => Kind::Card { title, text },
            NewKind::Sticky => Kind::Sticky { text },
            NewKind::Text => Kind::Text { text, size: op.size.unwrap_or_default() },
            NewKind::Shape => {
                Kind::Shape { shape: op.shape.unwrap_or_default(), text, filled: op.filled.unwrap_or_default().0 }
            }
            NewKind::Link => {
                let url = op.url.clone().ok_or_else(|| ApiError::invalid("a link needs a \"url\""))?;
                Kind::Link { url: url.trim().into(), title }
            }
            NewKind::Item => {
                let target = op.target.clone().ok_or_else(|| {
                    ApiError::invalid("an item needs a \"target\", such as {\"kind\": \"note\", \"id\": \"n_1\"}")
                })?;
                let title = self.known(&target)?;
                Kind::Item { target, title }
            }
            NewKind::Topic => topic(text, None, 0.0),
        })
    }

    fn update(&mut self, op: &Update) -> Step {
        let id = self.object(&op.id)?;
        self.editable(&id, op.base_rev)?;
        let words = op.title.is_some() || op.text.is_some() || op.url.is_some() || op.alt.is_some();
        if words
            && op.base_rev.is_none()
            && let Some(node) = self.draft.board().node(&id)
        {
            let text = format!("\"base_rev\" is needed to change words that are there; {id} is at {} now", node.rev);
            return Err(ApiError::invalid(text).with("current", view::object(node, None, self.rules.access)));
        }
        let links = op.links.as_deref().map(|l| self.known_links(l)).transpose()?;
        let group = match &op.group {
            Maybe::Missing => None,
            Maybe::Null => Some(None),
            Maybe::Set(name) => Some(Some(self.group_id(name)?)),
        };
        let access = self.rules.access;
        let mut problem = None;
        self.draft.update(&id, |node| {
            problem = set_content(&mut node.kind, op).err();
            node.tint = op.tint.unwrap_or(node.tint);
            node.w = op.w.map_or(node.w, |n| n.0);
            node.h = op.h.map_or(node.h, |n| n.0);
            if let Some(links) = links {
                node.links = access.with_hidden(&node.links, links);
            }
            if let Some(group) = group {
                node.group = group;
            }
        });
        if let Some(problem) = problem {
            return Err(ApiError::invalid(problem));
        }
        if op.x.is_some() || op.y.is_some() {
            self.shift(std::slice::from_ref(&id), op.x, op.y, None, None)?;
        }
        if op.text.is_some() && self.draft.node(&id).is_some_and(Node::is_topic) {
            self.wide = self.at;
            if op.w.is_none() && op.h.is_none() {
                mind::fit_text(&mut self.draft, &id);
            }
            mind::refresh(&mut self.draft, &id);
        }
        Ok(())
    }

    fn move_by_op(&mut self, op: &Move) -> Step {
        let names: Vec<String> = op.id.iter().chain(&op.ids.0).cloned().collect();
        let ids = self.objects(&names)?;
        if op.base_rev.is_some() && ids.len() > 1 {
            return Err(ApiError::invalid("\"base_rev\" works with one object; move the others on their own"));
        }
        for id in &ids {
            self.editable(id, op.base_rev)?;
        }
        self.shift(&ids, op.x, op.y, op.dx, op.dy)
    }

    fn shift(&mut self, ids: &[Id], x: Option<Num>, y: Option<Num>, dx: Option<Num>, dy: Option<Num>) -> Step {
        let to_place = x.is_some() || y.is_some();
        if to_place == (dx.is_some() || dy.is_some()) {
            return Err(ApiError::invalid("give a place with x and y, or a distance with dx and dy"));
        }
        let given: HashSet<&Id> = ids.iter().collect();
        for id in ids.iter().filter(|id| self.draft.node(id).is_some_and(Node::is_topic)) {
            let root = mind::root_of(&self.draft, id).unwrap_or_else(|| id.clone());
            if !given.contains(&root) && mind::layout_of(&self.draft, &root).auto {
                return Err(ApiError::invalid(format!(
                    "the map places {id} by itself; use set_parent to put it elsewhere, or move the central topic {root}"
                )));
            }
        }
        let below = mind::children_of(self.draft.nodes());
        let mut moving = HashSet::new();
        let mut open = ids.to_vec();
        while let Some(id) = open.pop() {
            open.extend(below.get(&id).filter(|_| !moving.contains(&id)).into_iter().flatten().cloned());
            moving.insert(id);
        }
        let mut all: Vec<Id> = moving.into_iter().collect();
        all.sort();
        let corner = ids.iter().filter_map(|id| self.draft.node(id)).map(Node::rect).reduce(Rect::union);
        let corner = corner.unwrap_or_default();
        let dx = dx.map_or(0.0, |n| n.0) + x.map_or(0.0, |n| n.0 - corner.x0);
        let dy = dy.map_or(0.0, |n| n.0) + y.map_or(0.0, |n| n.0 - corner.y0);
        self.wide = self.at;
        layout::translate(&mut self.draft, &all, dx, dy);
        Ok(())
    }

    // Connectors

    fn end(&mut self, tip: &Tip, side: Side) -> Step<End> {
        Ok(match tip {
            Tip::Object(name) => End::Node { node: self.object(name)?, side },
            Tip::Point(x, y) => End::Point { x: *x, y: *y },
        })
    }

    fn connect(&mut self, op: &Connect) -> Step {
        self.new_name(&op.id)?;
        let mut edge = Edge::new(self.end(&op.from, op.from_side)?, self.end(&op.to, op.to_side)?);
        edge.label = op.label.as_deref().map(clean).unwrap_or_default();
        edge.route = op.route.unwrap_or_default();
        edge.dashed = op.dashed.0;
        edge.start = op.start.unwrap_or(edge.start);
        edge.end = op.end.unwrap_or(edge.end);
        edge.tint = op.tint.unwrap_or_default();
        let id = self.draft.put_edge(edge);
        self.made(&op.id, &id)
    }

    fn update_connector(&mut self, op: &UpdateConnector) -> Step {
        let id = self.connector(&op.id, op.base_rev)?;
        let label = op.label.as_deref().map(clean);
        if op.base_rev.is_none()
            && let Some(edge) = self.draft.board().edge(&id)
            && label.as_ref().is_some_and(|l| !edge.label.is_empty() && *l != edge.label)
        {
            let text = format!("\"base_rev\" is needed to change a label; {id} is at {} now", edge.rev);
            return Err(ApiError::invalid(text).with("current", view::connector(edge)));
        }
        let ends = self.draft.edge(&id).map(|e| (e.from.clone(), e.to.clone()));
        let Some((from, to)) = ends else { return Ok(()) };
        let from = self.new_end(from, &op.from, op.from_side)?;
        let to = self.new_end(to, &op.to, op.to_side)?;
        self.draft.update_edge(&id, |e| {
            (e.from, e.to) = (from, to);
            e.label = label.unwrap_or_else(|| std::mem::take(&mut e.label));
            e.route = op.route.unwrap_or(e.route);
            e.dashed = op.dashed.map_or(e.dashed, |f| f.0);
            e.start = op.start.unwrap_or(e.start);
            e.end = op.end.unwrap_or(e.end);
            e.tint = op.tint.unwrap_or(e.tint);
        });
        Ok(())
    }

    fn new_end(&mut self, old: End, tip: &Option<Tip>, side: Option<Side>) -> Step<End> {
        match (tip, old) {
            (Some(tip), _) => self.end(tip, side.unwrap_or_default()),
            (None, End::Node { node, side: old }) => Ok(End::Node { node, side: side.unwrap_or(old) }),
            (None, old) => Ok(old),
        }
    }

    // Groups

    fn group(&mut self, op: &Group) -> Step {
        self.new_name(&op.id)?;
        let ids = self.objects(&op.ids.0)?;
        for id in &ids {
            self.editable(id, None)?;
        }
        self.wide = self.at;
        let id = layout::group(&mut self.draft, &ids, &clean_line(&op.title))
            .ok_or_else(|| ApiError::invalid("these objects cannot be a group"))?;
        if let Some(tint) = op.tint {
            self.draft.update(&id, |n| n.tint = tint);
        }
        self.made(&op.id, &id)
    }

    // Mind maps

    fn child(&mut self, parent: &str, text: &str) -> Step<Id> {
        let parent = self.topic(parent)?;
        self.wide = self.at;
        mind::add_child(&mut self.draft, &parent, text)
            .ok_or_else(|| ApiError::invalid(format!("nothing can be added below {parent}")))
    }

    fn grow(&mut self, parent: &Id, children: &[Branch]) -> Step {
        for branch in children {
            self.new_name(&branch.id)?;
            let id = mind::add_child(&mut self.draft, parent, &clean(&branch.text))
                .ok_or_else(|| ApiError::invalid(format!("nothing can be added below {parent}")))?;
            self.made(&branch.id, &id)?;
            self.grow(&id, &branch.children)?;
        }
        Ok(())
    }

    fn level_of(&self, topic: &Id) -> usize {
        let above = |id: &Id| self.draft.node(id).and_then(Node::topic_parent);
        std::iter::successors(above(topic), |id| above(id)).take(MAX_LEVELS).count()
    }

    /// Puts all topics below one that has none yet down and lays the map out
    /// once.
    fn plant(&mut self, top: &Id, children: &[Branch]) -> Step {
        let Some(above) = self.draft.node(top).cloned().filter(|_| !children.is_empty()) else { return Ok(()) };
        let mut z = above.z;
        let mut open = vec![(top.clone(), self.level_of(top) + 1, children)];
        while let Some((parent, level, children)) = open.pop() {
            if level > MAX_LEVELS && !children.is_empty() {
                return Err(ApiError::invalid(format!("a mind map can have at most {MAX_LEVELS} levels")));
            }
            for (at, branch) in children.iter().enumerate() {
                self.new_name(&branch.id)?;
                let text = clean(&branch.text);
                let (w, h) = mind::topic_size(&text, level);
                z += 1.0;
                let kind = topic(text, Some(parent.clone()), at as f64);
                let mut node = Node::new(kind, above.x, above.y).sized(w, h).tinted(above.tint);
                node.z = z;
                node.group.clone_from(&above.group);
                let id = self.draft.put(node);
                self.made(&branch.id, &id)?;
                open.push((id, level + 1, &branch.children));
            }
        }
        mind::refresh(&mut self.draft, top);
        Ok(())
    }

    /// Makes a map and, when it has no place yet, moves all of it to a free one.
    fn new_map(
        &mut self,
        place: Option<(f64, f64)>,
        make: impl FnOnce(&mut Draft<'_>, f64, f64) -> Option<Id>,
    ) -> Step<Id> {
        let (x, y) = place.unwrap_or_default();
        let id = make(&mut self.draft, x, y).filter(|id| self.draft.node(id).is_some());
        let id = id.ok_or_else(|| ApiError::invalid("there is no topic in this outline"))?;
        if place.is_none() {
            self.settle(&id);
        }
        Ok(id)
    }

    fn settle(&mut self, root: &Id) {
        let ids = mind::with_branch(&self.draft, root);
        let nodes: Vec<Node> = ids.iter().filter_map(|id| self.draft.node(id)).cloned().collect();
        let Some(frame) = nodes.iter().map(Node::rect).reduce(Rect::union) else { return };
        // Taken out first, so that the map does not stand in its own way.
        self.draft.remove(root);
        let spot = self.spot(frame.width(), frame.height());
        for mut node in nodes {
            node.x += spot.x0 - frame.x0;
            node.y += spot.y0 - frame.y0;
            self.draft.put(node);
        }
    }

    fn mind_map(&mut self, op: &MindMap) -> Step {
        self.new_name(&op.id)?;
        let place = both(op.x, op.y)?;
        let (x, y) = place.unwrap_or_default();
        self.wide = self.at;
        let id = match (&op.outline, &op.root) {
            (Some(outline), None) => {
                if outline.lines().count() > 2 * MAX_TOPICS {
                    return Err(too_many_topics());
                }
                self.new_map(Some((x, y)), |draft, x, y| mind::from_outline(draft, &clean(outline), x, y))?
            }
            (None, Some(root)) => {
                if root.count() > MAX_TOPICS {
                    return Err(too_many_topics());
                }
                self.new_name(&root.id)?;
                let text = clean(&root.text);
                let id = self.new_map(Some((x, y)), |draft, x, y| Some(mind::create(draft, &text, x, y)))?;
                self.made(&root.id, &id)?;
                self.plant(&id, &root.children)?;
                id
            }
            _ => return Err(ApiError::invalid("a mind map needs either an \"outline\" or a \"root\"")),
        };
        if op.direction.is_some() || op.auto.is_some() {
            let old = mind::layout_of(&self.draft, &id);
            // Laid out once in the wanted direction, also when it stays by hand after that.
            let layout = TreeLayout { direction: op.direction.unwrap_or(old.direction), auto: true };
            mind::set_layout(&mut self.draft, &id, layout);
            if op.auto == Some(Flag(false)) {
                mind::set_layout(&mut self.draft, &id, TreeLayout { auto: false, ..layout });
            }
        }
        if place.is_none() {
            self.settle(&id);
        }
        if op.id.is_some() && op.id != op.root.as_ref().and_then(|r| r.id.clone()) {
            self.made(&op.id, &id)?;
        }
        Ok(())
    }

    fn add_topic(&mut self, op: &AddTopic) -> Step {
        self.new_name(&op.id)?;
        if op.children.0.iter().map(Branch::count).sum::<usize>() > MAX_CHILDREN {
            let text = format!("at most {MAX_CHILDREN} topics can come with one add_topic");
            return Err(ApiError::new(Code::TooLarge, text));
        }
        let text = clean(&op.text);
        let id = match (&op.parent, &op.after) {
            (Some(parent), None) => self.child(parent, &text)?,
            (None, Some(after)) => {
                let after = self.topic(after)?;
                self.wide = self.at;
                mind::add_sibling(&mut self.draft, &after, &text)
                    .ok_or_else(|| ApiError::invalid(format!("nothing can be added after {after}")))?
            }
            _ => return Err(ApiError::invalid("a topic needs either a \"parent\" or an \"after\"")),
        };
        self.made(&op.id, &id)?;
        let root = mind::root_of(&self.draft, &id).unwrap_or_else(|| id.clone());
        if mind::layout_of(&self.draft, &root).auto {
            self.plant(&id, &op.children.0)
        } else {
            self.grow(&id, &op.children.0)
        }
    }

    fn set_parent(&mut self, op: &SetParent) -> Step {
        let id = self.topic(&op.id)?;
        self.editable(&id, op.base_rev)?;
        let parent = match &op.parent {
            Maybe::Missing => return Err(ApiError::invalid("the field \"parent\" is missing; null is possible")),
            Maybe::Null => None,
            Maybe::Set(name) => Some(self.topic(name)?),
        };
        if let Some(parent) = &parent
            && mind::with_branch(&self.draft, &id).contains(parent)
        {
            return Err(ApiError::invalid("a topic cannot go below itself"));
        }
        self.wide = self.at;
        let index = op.index.map(|w| usize::try_from(w.0).unwrap_or(usize::MAX));
        mind::connect(&mut self.draft, &id, parent.as_ref(), index);
        let now = self.draft.node(&id).and_then(Node::topic_parent).cloned();
        if now == parent { Ok(()) } else { Err(ApiError::invalid(format!("{id} cannot go there"))) }
    }

    fn fold(&mut self, op: &Fold) -> Step {
        let id = self.topic(&op.id)?;
        self.editable(&id, None)?;
        let folded = matches!(self.draft.node(&id).map(|n| &n.kind), Some(Kind::Topic { collapsed: true, .. }));
        if folded != op.folded.0 {
            self.wide = self.at;
            mind::toggle(&mut self.draft, &id);
        }
        Ok(())
    }

    // Order

    fn arrange(&mut self, op: &ArrangeOp) -> Step {
        let ids = self.objects(&op.ids.0)?;
        if ids.len() > MAX_ARRANGED {
            let text = format!("at most {MAX_ARRANGED} objects can be arranged at a time");
            return Err(ApiError::new(Code::TooLarge, text));
        }
        if (op.to.is_some() && op.how != How::Align) || (op.axis.is_some() && op.how != How::Distribute) {
            return Err(ApiError::invalid("\"to\" goes with align and \"axis\" goes with distribute"));
        }
        self.wide = self.at;
        let how = match op.how {
            How::Tidy => {
                for id in &ids {
                    if !self.draft.node(id).is_some_and(Node::is_topic) {
                        return Err(ApiError::invalid(format!("{id} is not a topic of a mind map")));
                    }
                }
                let mut roots: Vec<Id> = ids.iter().filter_map(|id| mind::root_of(&self.draft, id)).collect();
                roots.sort();
                roots.dedup();
                for root in &roots {
                    mind::tidy(&mut self.draft, root);
                }
                return Ok(());
            }
            How::Align => {
                let to = match op.to.ok_or_else(|| ApiError::invalid("align needs a \"to\", such as left"))? {
                    Line::Left => Align::Left,
                    Line::Center => Align::Center,
                    Line::Right => Align::Right,
                    Line::Top => Align::Top,
                    Line::Middle => Align::Middle,
                    Line::Bottom => Align::Bottom,
                };
                layout::align(&mut self.draft, &ids, to);
                return Ok(());
            }
            How::Distribute => {
                let axis = match op.axis.ok_or_else(|| ApiError::invalid("distribute needs an \"axis\""))? {
                    Along::Horizontal => Axis::Horizontal,
                    Along::Vertical => Axis::Vertical,
                };
                layout::distribute(&mut self.draft, &ids, axis);
                return Ok(());
            }
            How::Grid => Arrange::Grid,
            How::Row => Arrange::Row,
            How::Column => Arrange::Column,
            How::Flow => Arrange::Flow,
            How::Organic => Arrange::Organic,
        };
        layout::arrange(&mut self.draft, &ids, how);
        Ok(())
    }

    fn describe(&mut self, op: &Describe) -> Step {
        let title = op.title.as_deref().map(clean_line);
        if title.as_ref().is_some_and(String::is_empty) {
            return Err(ApiError::invalid("the title of a canvas cannot be empty"));
        }
        let tags = op.tags.as_ref().map(|t| clean_tags(&t.0)).transpose().map_err(ApiError::invalid)?;
        if !op.project.is_missing() && self.rules.access.tasks < Level::View {
            return Err(ApiError::forbidden(
                "this agent may not see projects, so it cannot change the project of a canvas",
            ));
        }
        if let Maybe::Set(id) = &op.project {
            self.known(&Ref::new(RefKind::Project, id.clone()))?;
        }
        self.wide = self.at;
        self.draft.info(|info| {
            if let Some(title) = title {
                info.title = title;
            }
            if let Some(text) = &op.description {
                info.description = clean(text);
            }
            if let Some(tags) = tags {
                info.tags = tags;
            }
            match &op.project {
                Maybe::Missing => {}
                Maybe::Null => info.project = None,
                Maybe::Set(id) => info.project = Some(id.clone()),
            }
        });
        Ok(())
    }
}

fn topic(text: String, parent: Option<Id>, order: f64) -> Kind {
    Kind::Topic { text, parent, order, collapsed: false, left: false, layout: None }
}

fn too_many_topics() -> ApiError {
    ApiError::new(Code::TooLarge, format!("a mind map can start with at most {MAX_TOPICS} topics"))
}

fn both(x: Option<Num>, y: Option<Num>) -> Step<Option<(f64, f64)>> {
    match (x, y) {
        (Some(x), Some(y)) => Ok(Some((x.0, y.0))),
        (None, None) => Ok(None),
        _ => Err(ApiError::invalid("\"x\" and \"y\" go together")),
    }
}

fn set_content(kind: &mut Kind, op: &Update) -> Result<(), String> {
    let mut left: Vec<&str> = [
        ("title", op.title.is_some()),
        ("text", op.text.is_some()),
        ("url", op.url.is_some()),
        ("alt", op.alt.is_some()),
        ("shape", op.shape.is_some()),
        ("filled", op.filled.is_some()),
        ("size", op.size.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, set)| set.then_some(name))
    .collect();
    let mut used = |name: &str| left.retain(|n| *n != name);
    let name = kind.name();
    match kind {
        Kind::Card { title, .. } | Kind::Link { title, .. } | Kind::Group { title } => {
            used("title");
            if let Some(new) = &op.title {
                *title = clean_line(new);
            }
        }
        _ => {}
    }
    match kind {
        Kind::Card { text, .. }
        | Kind::Sticky { text }
        | Kind::Text { text, .. }
        | Kind::Shape { text, .. }
        | Kind::Topic { text, .. } => {
            used("text");
            if let Some(new) = &op.text {
                *text = clean(new);
            }
        }
        _ => {}
    }
    match kind {
        Kind::Link { url, .. } => {
            used("url");
            if let Some(new) = &op.url {
                *url = new.trim().into();
            }
        }
        Kind::Image { alt, .. } => {
            used("alt");
            if let Some(new) = &op.alt {
                *alt = clean_line(new);
            }
        }
        Kind::Text { size, .. } => {
            used("size");
            *size = op.size.unwrap_or(*size);
        }
        Kind::Shape { shape, filled, .. } => {
            used("shape");
            used("filled");
            *shape = op.shape.unwrap_or(*shape);
            *filled = op.filled.map_or(*filled, |f| f.0);
        }
        _ => {}
    }
    match left.first() {
        Some(field) => Err(format!("an object of type {name} has no \"{field}\"")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::everything;
    use core_model::canvas::Info;

    fn board() -> Board {
        Board::new(Info::new("Test"))
    }

    fn agent() -> Actor {
        Actor::Agent("Vouy".into())
    }

    fn run_with(board: &mut Board, editing: Option<&Id>, steps: Value) -> Result<Applied, ApiError> {
        let access = everything();
        let note = Ref::new(RefKind::Note, Id::parse("n_1").unwrap());
        let refs = HashMap::from([(note, "Meeting".to_string())]);
        let steps = parse(steps.as_array().unwrap())?;
        run(
            board,
            &steps,
            agent(),
            &Rules { access: &access, editing: editing.map_or(&[], std::slice::from_ref) },
            &refs,
            None,
        )
    }

    fn go(board: &mut Board, steps: Value) -> Result<Applied, ApiError> {
        run_with(board, None, steps)
    }

    fn fails(board: &mut Board, steps: Value) -> (Code, String) {
        let before = board.seq();
        let error = go(board, steps).unwrap_err();
        assert_eq!(board.seq(), before, "a failed batch changed something");
        (error.code, error.message)
    }

    /// Something a person made.
    fn by_hand(board: &mut Board, change: impl FnOnce(&mut Draft<'_>) -> Id) -> Id {
        let mut draft = board.edit(Actor::Human, "By hand");
        let id = change(&mut draft);
        draft.commit().unwrap();
        id
    }

    fn sticky(board: &mut Board, text: &str, x: f64, y: f64) -> Id {
        by_hand(board, |d| d.put(Node::new(Kind::Sticky { text: text.into() }, x, y)))
    }

    fn overlaps(board: &Board) -> usize {
        let nodes: Vec<&Node> = board.nodes().filter(|n| !n.is_group()).collect();
        let pairs = nodes.iter().enumerate().flat_map(|(i, a)| nodes[..i].iter().map(move |b| (a, b)));
        pairs.filter(|(a, b)| a.rect().grow(-1.0).touches(b.rect().grow(-1.0))).count()
    }

    fn text_of(board: &Board, id: &Id) -> String {
        board.node(id).unwrap().title()
    }

    #[test]
    fn a_batch_can_use_the_names_it_gives() {
        let mut b = board();
        sticky(&mut b, "Old", 0.0, 0.0);
        let done = go(
            &mut b,
            json!([
                {"op": "add", "type": "card", "id": "$plan", "title": "Plan", "text": "First\nSecond"},
                {"op": "add", "type": "sticky", "id": "$idea", "text": "Idea", "tint": "yellow"},
                {"op": "add", "type": "shape", "shape": "diamond", "text": "OK?", "filled": "true"},
                {"op": "add", "type": "item", "target": {"kind": "note", "id": "n_1"}},
                {"op": "connect", "id": "$line", "from": "$plan", "to": "$idea", "label": "leads to", "to_side": "left"},
                {"op": "connect", "from": "$idea", "to": {"x": 10, "y": "20.5"}, "end": "dot", "dashed": true},
                {"op": "group", "id": "$box", "ids": ["$plan", "$idea"], "title": "Start"},
            ]),
        )
        .unwrap();
        assert_eq!((done.added, done.connectors, b.len(), b.edges().count()), (5, 2, 6, 2));
        let plan = b.node(&done.names["$plan"]).unwrap();
        assert_eq!((plan.title().as_str(), plan.group.as_ref()), ("Plan", done.names.get("$box")));
        assert_eq!(plan.mark.as_ref().unwrap().agent, "Vouy");
        assert_eq!(b.edge(&done.names["$line"]).unwrap().label, "leads to");
        assert!(b.nodes().any(|n| n.title() == "Meeting"));
        assert_eq!(overlaps(&b), 0);
        assert_eq!(b.log().len(), 1);
        assert_eq!(done.revs.len(), 7);
        assert_eq!(done.summary(), "Added 5 objects and 2 connectors");
    }

    #[test]
    fn a_wrong_step_undoes_the_whole_batch_and_is_named() {
        let mut b = board();
        let card = json!({"op": "add", "type": "card", "title": "A"});
        for (step, code, wanted) in [
            (
                json!({"op": "add", "type": "card", "colour": "red"}),
                Code::Invalid,
                "ops[1] (add): there is no field \"colour\" here; the fields are id, type, title,",
            ),
            (
                json!({"op": "add", "type": "card", "shape": "ellipse"}),
                Code::Invalid,
                "ops[1] (add): an object of type card has no \"shape\"; besides its place it has title, text.",
            ),
            (json!({"op": "add", "title": "x"}), Code::Invalid, "ops[1] (add): the field \"type\" is missing."),
            (
                json!({"op": "add", "type": "cloud"}),
                Code::Invalid,
                "ops[1] (add): \"cloud\" does not fit \"type\"; use one of card, sticky,",
            ),
            (
                json!({"op": "add", "type": "card", "x": "wide", "y": 1}),
                Code::Invalid,
                "ops[1] (add): \"x\" must be a number.",
            ),
            (json!({"op": "add", "type": "card", "x": 1}), Code::Invalid, "ops[1] (add): \"x\" and \"y\" go together."),
            (
                json!({"op": "add", "type": "card", "id": "plan"}),
                Code::Invalid,
                "ops[1] (add): \"plan\" cannot name a new object; use a name that starts with $",
            ),
            (json!({"op": "add", "type": "card", "x": 0, "y": 0, "w": -5}), Code::Invalid, "ops[1] (add): "),
            (
                json!({"op": "add", "type": "card", "id": "$far", "x": 1e300, "y": 0}),
                Code::Invalid,
                "ops[1] (add): $far: ",
            ),
            (json!({"op": "add", "type": "link", "url": "file:///etc/passwd"}), Code::Invalid, "ops[1] (add): "),
            (json!({"op": "add", "type": "link"}), Code::Invalid, "ops[1] (add): a link needs a \"url\"."),
            (
                json!({"op": "add", "type": "item", "target": {"kind": "note", "id": "n_2"}}),
                Code::NotFound,
                "ops[1] (add): there is no note n_2 that you may see.",
            ),
            (
                json!({"op": "connect", "from": "$who", "to": "$plan"}),
                Code::NotFound,
                "ops[1] (connect): no earlier operation made $who.",
            ),
            (
                json!({"op": "move", "id": "k_1", "dx": 1}),
                Code::NotFound,
                "ops[1] (move): there is no object k_1 on this canvas.",
            ),
            (json!({"op": "move", "id": "../x", "dx": 1}), Code::Invalid, "ops[1] (move): \"../x\" is not an id."),
            (
                json!({"op": "delete", "ids": ["k_1"]}),
                Code::Invalid,
                "ops[1] (delete): objects are removed with delete_canvas_objects, not here.",
            ),
            (
                json!({"op": "explode"}),
                Code::Invalid,
                "ops[1] (explode): \"explode\" does not fit it; use one of add, update,",
            ),
            (json!({"type": "card"}), Code::Invalid, "ops[1]: the field \"op\" is missing."),
            (json!("add a card"), Code::Invalid, "ops[1]: an operation must be an object with an \"op\" field."),
            (
                json!({"op": "mind_map"}),
                Code::Invalid,
                "ops[1] (mind_map): a mind map needs either an \"outline\" or a \"root\".",
            ),
            (
                json!({"op": "mind_map", "outline": "  \n "}),
                Code::Invalid,
                "ops[1] (mind_map): there is no topic in this outline.",
            ),
            (
                json!({"op": "mind_map", "root": {"text": "a", "kids": []}}),
                Code::Invalid,
                "ops[1] (mind_map): in \"root\", there is no field \"kids\" here; the fields are id, text, children.",
            ),
        ] {
            let (got, message) = fails(&mut b, json!([card, step]));
            assert_eq!(got, code, "{message}");
            assert!(message.starts_with(wanted), "{message}\n{wanted}");
            assert!(message.ends_with('.'), "{message}");
        }
        assert!(b.is_empty());
    }

    #[test]
    fn a_batch_has_a_limit() {
        let steps: Vec<Value> = (0..=MAX_OPS).map(|_| json!({"op": "add", "type": "sticky"})).collect();
        assert_eq!(parse(&steps).unwrap_err().code, Code::TooLarge);
        assert_eq!(parse(&[]).unwrap_err().code, Code::Invalid);
        let mut b = board();
        go(&mut b, json!(steps[1..])).unwrap();
        assert_eq!((b.len(), overlaps(&b)), (MAX_OPS, 0));
    }

    #[test]
    fn text_changes_need_the_revision_that_was_read() {
        let mut b = board();
        let id = sticky(&mut b, "Mine", 0.0, 0.0);
        let error = go(&mut b, json!([{"op": "update", "id": id, "text": "New"}])).unwrap_err();
        assert_eq!((error.code, error.more["current"]["rev"].as_u64()), (Code::Invalid, Some(1)));

        by_hand(&mut b, |d| {
            d.update(&id, |n| n.kind = Kind::Sticky { text: "Changed by hand".into() });
            id.clone()
        });
        let error = go(&mut b, json!([{"op": "update", "id": id, "base_rev": 1, "text": "New"}])).unwrap_err();
        assert_eq!(error.code, Code::Conflict);
        assert_eq!(error.more["current"]["text"], "Changed by hand");
        assert_eq!(error.operation, Some(0));

        let steps = json!([
            {"op": "update", "id": id, "base_rev": "2", "text": "Merged"},
            {"op": "update", "id": id, "base_rev": 2, "tint": "green", "w": 300},
        ]);
        let done = go(&mut b, steps).unwrap();
        assert_eq!((text_of(&b, &id).as_str(), b.node(&id).unwrap().w), ("Merged", 300.0));
        assert_eq!(done.revs, [(id.clone(), 3)]);
        // Place and colour are safe to change without it.
        go(&mut b, json!([{"op": "update", "id": id, "tint": "red"}, {"op": "move", "id": id, "dx": 5}])).unwrap();
        assert_eq!(fails(&mut b, json!([{"op": "move", "id": id, "dx": 5, "base_rev": 3}])).0, Code::Conflict);
    }

    #[test]
    fn a_change_that_changes_nothing_is_no_step() {
        let mut b = board();
        let id = sticky(&mut b, "Mine", 0.0, 0.0);
        let done = go(&mut b, json!([{"op": "update", "id": id, "tint": "neutral"}])).unwrap();
        assert_eq!((&done.tx, done.summary().as_str(), b.log().len()), (&None, "Changed nothing", 0));
    }

    #[test]
    fn fields_that_an_object_does_not_have_are_refused() {
        let mut b = board();
        let id = sticky(&mut b, "Mine", 0.0, 0.0);
        let (code, message) = fails(&mut b, json!([{"op": "update", "id": id, "base_rev": 1, "url": "https://a.b"}]));
        assert_eq!(
            (code, message.as_str()),
            (Code::Invalid, "ops[0] (update): an object of type sticky has no \"url\".")
        );
    }

    #[test]
    fn a_group_moves_with_its_members() {
        let mut b = board();
        let (one, two) = (sticky(&mut b, "1", 0.0, 0.0), sticky(&mut b, "2", 300.0, 0.0));
        let done = go(&mut b, json!([{"op": "group", "id": "$g", "ids": [one, two], "title": "Pair"}])).unwrap();
        let group = &done.names["$g"];
        go(&mut b, json!([{"op": "move", "id": group, "dx": 10, "dy": "20"}])).unwrap();
        assert_eq!((b.node(&two).unwrap().x, b.node(&two).unwrap().y), (310.0, 20.0));
        go(&mut b, json!([{"op": "move", "ids": [one, two], "x": 1000, "y": 500}])).unwrap();
        assert_eq!((b.node(&one).unwrap().x, b.node(&two).unwrap().x), (1000.0, 1300.0));
        let (_, message) = fails(&mut b, json!([{"op": "move", "id": one, "x": 1, "dx": 1}]));
        assert_eq!(message, "ops[0] (move): give a place with x and y, or a distance with dx and dy.");
        go(&mut b, json!([{"op": "ungroup", "id": group}])).unwrap();
        assert!(b.node(group).is_none() && b.node(&one).unwrap().group.is_none());
        assert!(fails(&mut b, json!([{"op": "ungroup", "id": one}])).1.ends_with("is not a group."));
    }

    #[test]
    fn a_new_object_in_a_group_lands_inside_it() {
        let mut b = board();
        let group = by_hand(&mut b, |d| d.put(Node::new(Kind::Group { title: "g".into() }, 0.0, 0.0)));
        let add = json!({"op": "add", "type": "card", "title": "In", "group": group});
        go(&mut b, json!([add, add, add, add, add])).unwrap();
        let frame = b.node(&group).unwrap().rect();
        assert_eq!(b.members(&group).filter(|n| frame.contains(n.rect())).count(), 5);
        assert_eq!(overlaps(&b), 0);
    }

    #[test]
    fn locked_objects_refuse_every_change() {
        let mut b = board();
        let id = by_hand(&mut b, |d| {
            let mut node = Node::new(Kind::Sticky { text: "Fixed".into() }, 0.0, 0.0);
            node.locked = true;
            d.put(node)
        });
        let other = sticky(&mut b, "Free", 500.0, 40.0);
        for step in [
            json!({"op": "update", "id": id, "tint": "red"}),
            json!({"op": "update", "id": id, "base_rev": 1, "text": "x"}),
            json!({"op": "move", "id": id, "dx": 4}),
            json!({"op": "group", "ids": [id, other]}),
        ] {
            let (code, message) = fails(&mut b, json!([step]));
            assert_eq!(code, Code::Forbidden, "{message}");
            assert!(message.contains("is locked, and only a person can unlock it"), "{message}");
        }
        go(&mut b, json!([{"op": "arrange", "how": "align", "to": "top", "ids": [id, other]}])).unwrap();
        assert_eq!((b.node(&id).unwrap().y, b.node(&other).unwrap().y), (0.0, 0.0));
        go(&mut b, json!([{"op": "connect", "from": id, "to": other}])).unwrap();
    }

    #[test]
    fn an_object_that_a_person_is_changing_is_busy() {
        let mut b = board();
        let id = sticky(&mut b, "Typing", 0.0, 0.0);
        let error = run_with(&mut b, Some(&id), json!([{"op": "update", "id": id, "tint": "red"}])).unwrap_err();
        assert_eq!((error.code, error.operation), (Code::Busy, Some(0)));
        run_with(&mut b, Some(&id), json!([{"op": "add", "type": "sticky", "near": id}])).unwrap();
    }

    #[test]
    fn a_layout_that_would_move_a_busy_topic_is_refused_with_its_step() {
        let mut b = board();
        let outline = "Root\n- One\n- Two\n- Three\n- Four";
        go(&mut b, json!([{"op": "mind_map", "outline": outline, "direction": "right"}])).unwrap();
        let topic = |b: &Board, text: &str| b.nodes().find(|n| n.title() == text).unwrap().id.clone();
        let (one, four) = (topic(&b, "One"), topic(&b, "Four"));
        let steps = json!([
            {"op": "add", "type": "sticky"},
            {"op": "add_topic", "after": one, "text": "New", "children": ["Below", {"text": "Also", "children": ["Deep"]}]},
        ]);
        let error = run_with(&mut b, Some(&four), steps.clone()).unwrap_err();
        assert_eq!((error.code, error.operation), (Code::Busy, Some(1)), "{error}");
        let fold = json!([{"op": "add", "type": "sticky"}, {"op": "fold", "id": topic(&b, "Root"), "folded": true}]);
        let error = run_with(&mut b, Some(&four), fold).unwrap_err();
        assert_eq!((error.code, error.operation), (Code::Busy, Some(1)), "{error}");
        go(&mut b, steps).unwrap();
        assert_eq!(b.len(), 10);
    }

    #[test]
    fn a_deep_map_with_many_topics_is_read_quickly() {
        let mut root =
            json!({"text": "Deep", "children": (0..100_000).map(|n| json!(format!("t{n}"))).collect::<Vec<_>>()});
        for _ in 0..55 {
            root = json!({"text": "Up", "children": [root]});
        }
        let began = std::time::Instant::now();
        let read = Branch::read(&root).unwrap();
        assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
        assert_eq!(read.count(), 100_056);
        let wrong = json!([{"op": "add_topic", "parent": "a", "text": "b", "children": [{"text": "c", "children": [{"text": 1}]}]}]);
        let text = parse(wrong.as_array().unwrap()).unwrap_err().message;
        assert_eq!(
            text,
            "ops[0] (add_topic): in \"children\", in \"children\", \"text\" must be a string, not integer `1`."
        );
    }

    #[test]
    fn a_mind_map_comes_from_an_outline_or_from_nested_topics() {
        let mut b = board();
        sticky(&mut b, "Here first", 0.0, 0.0);
        let done = go(
            &mut b,
            json!([
                {"op": "mind_map", "id": "$a", "outline": "# Trip\n- Pack\n  - Socks\n- Book"},
                {"op": "mind_map", "id": "$b", "direction": "down", "root": {"text": "Work", "children": [
                    "Mail", {"id": "$dev", "text": "Build", "children": ["Test", "Ship"]}]}},
                {"op": "add_topic", "parent": "$dev", "text": "Sleep"},
                {"op": "add", "type": "topic", "text": "Alone"},
            ]),
        )
        .unwrap();
        assert_eq!((b.len(), overlaps(&b)), (12, 0));
        let children = mind::children_map(&b);
        let below = |id: &Id| children.get(id).into_iter().flatten().map(|c| text_of(&b, c)).collect::<Vec<_>>();
        assert_eq!(below(&done.names["$a"]), ["Pack", "Book"]);
        assert_eq!(below(&done.names["$dev"]), ["Test", "Ship", "Sleep"]);
        assert!(mind::to_outline(&b, &done.names["$b"]).contains("- Build\n  - Test\n  - Ship\n  - Sleep"));
    }

    #[test]
    fn a_mind_map_with_a_place_stays_there() {
        let mut b = board();
        let done = go(&mut b, json!([{"op": "mind_map", "id": "$a", "outline": "Trip\n- Pack", "x": 500, "y": 300}]));
        let (x, y) = b.node(&done.unwrap().names["$a"]).unwrap().center();
        assert!((x - 500.0).abs() < 1.0 && (y - 300.0).abs() < 1.0, "{x} {y}");
    }

    #[test]
    fn topics_change_places_but_never_go_below_themselves() {
        let mut b = board();
        let root = json!({"text": "R", "children": [{"id": "$a", "text": "A", "children": [{"id": "$b", "text": "B"}]}, {"id": "$c", "text": "C"}]});
        let names = go(&mut b, json!([{"op": "mind_map", "id": "$r", "root": root}])).unwrap().names;
        let (r, a, below, c) = (&names["$r"], &names["$a"], &names["$b"], &names["$c"]);
        let (_, message) = fails(&mut b, json!([{"op": "set_parent", "id": a, "parent": below}]));
        assert_eq!(message, "ops[0] (set_parent): a topic cannot go below itself.");
        go(&mut b, json!([{"op": "set_parent", "id": c, "parent": a, "index": 0}])).unwrap();
        assert_eq!(mind::children_map(&b)[a], [c.clone(), below.clone()]);
        go(&mut b, json!([{"op": "set_parent", "id": a, "parent": null}])).unwrap();
        assert_eq!(b.node(a).unwrap().topic_parent(), None);
        assert_eq!(overlaps(&b), 0);
        go(&mut b, json!([{"op": "fold", "id": a, "folded": true}, {"op": "fold", "id": a, "folded": true}])).unwrap();
        assert_eq!(b.hidden().len(), 2);
        let (_, message) = fails(&mut b, json!([{"op": "move", "id": below, "dx": 5}]));
        assert!(message.contains("the map places"), "{message}");
        let before = (b.node(a).unwrap().x, b.node(below).unwrap().x);
        go(&mut b, json!([{"op": "move", "id": a, "dx": 50}])).unwrap();
        assert_eq!((b.node(a).unwrap().x, b.node(below).unwrap().x), (before.0 + 50.0, before.1 + 50.0));
        assert!(fails(&mut b, json!([{"op": "set_parent", "id": r}])).1.contains("null is possible"));
    }

    #[test]
    fn objects_can_be_put_in_order() {
        let mut b = board();
        let ids: Vec<Id> = (0..4).map(|i| sticky(&mut b, "x", 37.0 * i as f64, 91.0 * i as f64)).collect();
        for how in ["grid", "row", "column", "flow", "organic"] {
            go(&mut b, json!([{"op": "arrange", "how": how, "ids": ids}])).unwrap();
            assert_eq!(overlaps(&b), 0, "{how}");
        }
        go(&mut b, json!([{"op": "arrange", "how": "row", "ids": ids}])).unwrap();
        go(&mut b, json!([{"op": "arrange", "how": "distribute", "axis": "horizontal", "ids": ids}])).unwrap();
        assert!(
            fails(&mut b, json!([{"op": "arrange", "how": "align", "ids": ids}])).1.contains("align needs a \"to\"")
        );
        assert!(fails(&mut b, json!([{"op": "arrange", "how": "tidy", "ids": ids}])).1.contains("is not a topic"));
        assert!(fails(&mut b, json!([{"op": "arrange", "how": "grid", "ids": []}])).1.contains("\"ids\" is empty"));
    }

    #[test]
    fn connectors_change_and_go() {
        let mut b = board();
        let (one, two) = (sticky(&mut b, "1", 0.0, 0.0), sticky(&mut b, "2", 300.0, 0.0));
        let names = go(&mut b, json!([{"op": "connect", "id": "$l", "from": one, "to": two, "label": "a"}])).unwrap();
        let line = &names.names["$l"];
        assert_eq!(fails(&mut b, json!([{"op": "update_connector", "id": line, "label": "b"}])).0, Code::Invalid);
        let step = json!({"op": "update_connector", "id": line, "base_rev": 1, "label": "b", "to_side": "top", "route": "elbow"});
        go(&mut b, json!([step])).unwrap();
        assert_eq!(b.edge(line).unwrap().to, End::Node { node: two.clone(), side: Side::Top });
        assert_eq!(fails(&mut b, json!([step])).0, Code::Conflict);
        go(&mut b, json!([{"op": "disconnect", "id": line}])).unwrap();
        assert_eq!(b.edges().count(), 0);
    }

    #[test]
    fn the_canvas_itself_can_be_described() {
        let mut b = board();
        let step = json!({"op": "describe", "title": " New\nname ", "tags": ["#one", "One", "two words"]});
        go(&mut b, json!([step])).unwrap();
        assert_eq!((b.info().title.as_str(), b.info().tags.len()), ("New name", 2));
        assert_eq!(b.info().tags, ["one", "two-words"]);
        assert_eq!(fails(&mut b, json!([{"op": "describe", "title": " "}])).0, Code::Invalid);
        assert_eq!(fails(&mut b, json!([{"op": "describe", "project": "p_9"}])).0, Code::NotFound);
    }

    fn take(b: &mut Board, ids: &[&Id], revs: Value) -> Result<Vec<Id>, ApiError> {
        let access = everything();
        let rules = Rules { access: &access, editing: &[] };
        let ids: Vec<Id> = ids.iter().map(|id| (*id).clone()).collect();
        let revs = serde_json::from_value(revs).unwrap();
        let removal = removal(b, &ids, &revs, agent(), &rules)?;
        let gone = removal.gone.iter().map(|(id, _)| id.clone()).collect();
        removal.commit()?;
        Ok(gone)
    }

    #[test]
    fn removing_takes_what_is_inside_and_checks_all_of_it() {
        let mut b = board();
        let (one, two, three) =
            (sticky(&mut b, "1", 0.0, 0.0), sticky(&mut b, "2", 300.0, 0.0), sticky(&mut b, "3", 900.0, 0.0));
        let steps =
            json!([{"op": "group", "id": "$g", "ids": [one, two]}, {"op": "connect", "from": two, "to": three}]);
        let group = go(&mut b, steps).unwrap().names["$g"].clone();
        let lock = |b: &mut Board, locked: bool| {
            by_hand(b, |d| {
                d.update(&two, |n| n.locked = locked);
                two.clone()
            });
        };
        lock(&mut b, true);
        assert_eq!(take(&mut b, &[&group], json!({})).unwrap_err().code, Code::Forbidden);
        lock(&mut b, false);
        assert_eq!(take(&mut b, &[&one], json!({one.as_str(): 1})).unwrap_err().code, Code::Conflict);
        assert_eq!(take(&mut b, &[&one], json!({two.as_str(): 1})).unwrap_err().code, Code::Invalid);
        assert_eq!(b.len(), 4);
        assert_eq!(take(&mut b, &[&group, &one], json!({one.as_str(): 2})).unwrap().len(), 4);
        assert_eq!((b.len(), b.edges().count()), (1, 0));
        assert_eq!(take(&mut b, &[&one], json!({})).unwrap_err().code, Code::NotFound);
    }

    #[test]
    fn topics_that_come_together_lie_as_if_they_came_one_by_one() {
        let places = |b: &Board| {
            let mut all: Vec<_> = b.nodes().map(|n| (n.title(), n.rect(), n.tint, n.group.is_some())).collect();
            all.sort_by(|x, y| x.0.cmp(&y.0));
            all
        };
        let mut boards = Vec::new();
        for steps in [
            json!([{"op": "add_topic", "parent": "$m", "text": "New", "children":
                [{"text": "One", "children": ["Deep", "Deeper"]}, {"text": "Two"}]}]),
            json!([
                {"op": "add_topic", "id": "$n", "parent": "$m", "text": "New"},
                {"op": "add_topic", "id": "$one", "parent": "$n", "text": "One"},
                {"op": "add_topic", "parent": "$n", "text": "Two"},
                {"op": "add_topic", "parent": "$one", "text": "Deep"},
                {"op": "add_topic", "parent": "$one", "text": "Deeper"},
            ]),
        ] {
            let mut b = board();
            let mut all = vec![
                json!({"op": "mind_map", "id": "$m", "outline": "Root\n- a\n  - b\n- c", "x": 0, "y": 0}),
                json!({"op": "update", "id": "$m", "tint": "blue"}),
                json!({"op": "group", "ids": ["$m"], "title": "Map"}),
            ];
            all.extend(steps.as_array().unwrap().iter().cloned());
            go(&mut b, json!(all)).unwrap();
            assert_eq!((b.len(), overlaps(&b)), (10, 0));
            boards.push(b);
        }
        assert_eq!(places(&boards[0]), places(&boards[1]));
    }

    #[test]
    fn a_map_cannot_grow_deeper_than_it_can_be_laid_out() {
        let mut b = board();
        let outline: String = (0..MAX_LEVELS).map(|i| format!("{}- t{i}\n", " ".repeat(2 * i))).collect();
        go(&mut b, json!([{"op": "mind_map", "outline": outline}])).unwrap();
        let last = b.nodes().find(|n| n.title() == format!("t{}", MAX_LEVELS - 1)).unwrap().id.clone();
        let step = json!([{"op": "add_topic", "parent": last, "text": "Fits", "children": ["Too deep"]}]);
        assert_eq!(fails(&mut b, step).0, Code::Invalid);
        go(&mut b, json!([{"op": "add_topic", "parent": last, "text": "Fits"}])).unwrap();
    }

    #[test]
    fn a_batch_that_takes_too_long_stops_and_changes_nothing() {
        let (mut b, access) = (board(), everything());
        let steps = parse(&[json!({"op": "add", "type": "card"})]).unwrap();
        let (rules, refs) = (Rules { access: &access, editing: &[] }, HashMap::new());
        let error = run_within(&mut b, &steps, agent(), &rules, &refs, None, Duration::ZERO).unwrap_err();
        assert_eq!((error.code, error.operation, b.len()), (Code::TooLarge, Some(0), 0));
    }

    #[test]
    fn a_huge_number_of_objects_is_not_arranged_at_once() {
        let mut b = board();
        let mut draft = b.edit(Actor::Human, "Add");
        let sticky = |i: usize| Node::new(Kind::Sticky { text: String::new() }, 200.0 * i as f64, 0.0);
        let ids: Vec<Id> = (0..=MAX_ARRANGED).map(|i| draft.put(sticky(i))).collect();
        draft.commit().unwrap();
        assert_eq!(fails(&mut b, json!([{"op": "arrange", "how": "grid", "ids": ids}])).0, Code::TooLarge);
    }

    #[test]
    fn what_an_agent_may_not_see_is_not_lost_when_it_changes_the_rest() {
        let (mut b, access) = (board(), Access { notes: Level::None, tasks: Level::None, ..everything() });
        let [note, canvas] =
            [(RefKind::Note, "n_1"), (RefKind::Canvas, "c_1")].map(|(kind, id)| Ref::new(kind, Id::parse(id).unwrap()));
        let id = by_hand(&mut b, |d| {
            d.info(|i| i.project = Id::parse("p_1"));
            let mut node = Node::new(Kind::Sticky { text: "a".into() }, 0.0, 0.0);
            node.links = vec![note.clone()];
            d.put(node)
        });
        let refs = HashMap::from([(canvas.clone(), "Other".to_string())]);
        let mut go = |steps: Value| {
            let steps = parse(steps.as_array().unwrap()).unwrap();
            run(&mut b, &steps, agent(), &Rules { access: &access, editing: &[] }, &refs, None)
        };
        go(json!([{"op": "update", "id": id, "links": [canvas]}])).unwrap();
        assert_eq!(go(json!([{"op": "describe", "project": null}])).unwrap_err().code, Code::Forbidden);
        go(json!([{"op": "describe", "title": "New"}])).unwrap();
        assert_eq!(b.node(&id).unwrap().links, [canvas, note]);
        assert_eq!((b.info().title.as_str(), b.info().project.is_some()), ("New", true));
    }
}
