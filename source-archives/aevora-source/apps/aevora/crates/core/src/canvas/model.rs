use crate::projects::Tint;
use crate::{Actor, Id, Ref};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use geometry::Rect;

/// The canvas file format. Raise it together with a step in
/// [`super::shelf::MIGRATIONS`].
pub const SCHEMA: u32 = 1;

pub struct Limits;

impl Limits {
    pub const COORDINATE: f64 = 1.0e9;
    pub const SIZE: f64 = 1.0e6;
    pub const MIN_SIZE: f64 = 4.0;
    pub const TEXT: usize = 100_000;
    pub const NODES: usize = 50_000;
    pub const EDGES: usize = 100_000;
    pub const INK_POINTS: usize = 20_000;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub id: Id,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Id>,
    pub created: Timestamp,
    pub updated: Timestamp,
    #[serde(default)]
    pub rev: u64,
}

impl Info {
    pub fn new(title: impl Into<String>) -> Self {
        let now = crate::time::now();
        Self {
            id: Id::new("c"),
            title: title.into(),
            description: String::new(),
            tags: Vec::new(),
            project: None,
            created: now,
            updated: now,
            rev: 0,
        }
    }

    /// These details with one change taken back, except for what was changed
    /// since. Also says if something was taken back and if something was kept.
    pub(super) fn without(&self, before: &Info, after: &Info) -> (Info, bool, bool) {
        let mut info = self.clone();
        let (mut undone, mut kept) = (false, false);
        macro_rules! field {
            ($($name:ident),*) => {$(
                if before.$name != after.$name {
                    if self.$name == after.$name {
                        info.$name = before.$name.clone();
                        undone = true;
                    } else {
                        kept = true;
                    }
                }
            )*};
        }
        field!(title, description, tags, project);
        (info, undone, kept)
    }
}

/// Says that an agent made or changed something that no person has looked at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub agent: String,
    pub tx: Id,
    pub at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Drawing order. Higher is closer to the viewer.
    pub z: f64,
    pub kind: Kind,
    #[serde(default)]
    pub tint: Tint,
    /// Where the lines of its text stand, when a person chose that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// The group this belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Tasks and pages made from this object, or attached to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub by: Actor,
    pub updated: Timestamp,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
    Huge,
}

impl TextSize {
    pub const ALL: [TextSize; 4] = [TextSize::Small, TextSize::Medium, TextSize::Large, TextSize::Huge];

    pub fn points(self) -> f64 {
        match self {
            TextSize::Small => 13.0,
            TextSize::Medium => 18.0,
            TextSize::Large => 28.0,
            TextSize::Huge => 44.0,
        }
    }
}

/// Where the lines of a text stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [TextAlign; 3] = [TextAlign::Left, TextAlign::Center, TextAlign::Right];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind {
    #[default]
    Rectangle,
    Rounded,
    Ellipse,
    Diamond,
    Hexagon,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 5] =
        [ShapeKind::Rectangle, ShapeKind::Rounded, ShapeKind::Ellipse, ShapeKind::Diamond, ShapeKind::Hexagon];

    pub fn label(self) -> &'static str {
        match self {
            ShapeKind::Rectangle => "Rectangle",
            ShapeKind::Rounded => "Rounded",
            ShapeKind::Ellipse => "Ellipse",
            ShapeKind::Diamond => "Diamond",
            ShapeKind::Hexagon => "Hexagon",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeDirection {
    #[default]
    Both,
    Right,
    Down,
}

/// How a mind map places its topics. With `auto` off, topics stay where the
/// person put them until they ask to tidy the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeLayout {
    #[serde(default)]
    pub direction: TreeDirection,
    #[serde(default)]
    pub auto: bool,
}

impl Default for TreeLayout {
    fn default() -> Self {
        Self { direction: TreeDirection::Both, auto: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum Kind {
    Card {
        #[serde(default)]
        title: String,
        #[serde(default)]
        text: String,
    },
    Sticky {
        #[serde(default)]
        text: String,
    },
    Text {
        #[serde(default)]
        text: String,
        #[serde(default)]
        size: TextSize,
    },
    Shape {
        #[serde(default)]
        shape: ShapeKind,
        #[serde(default)]
        text: String,
        #[serde(default)]
        filled: bool,
    },
    Image {
        /// A file name in the workspace's attachments folder.
        file: String,
        #[serde(default)]
        alt: String,
    },
    Link {
        url: String,
        #[serde(default)]
        title: String,
    },
    /// A note, document, task, event, project or canvas of this workspace.
    Item {
        target: Ref,
        /// The title when it was last seen, shown if the item is gone.
        #[serde(default)]
        title: String,
    },
    Group {
        #[serde(default)]
        title: String,
    },
    Topic {
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<Id>,
        /// Place among its siblings.
        #[serde(default)]
        order: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        collapsed: bool,
        /// On the left of a central topic.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        left: bool,
        /// Set on the central topic only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<TreeLayout>,
    },
    /// A freehand line. Points go from 0 to 1 across the node's box.
    Ink {
        points: Vec<[f32; 2]>,
        #[serde(default)]
        width: f32,
    },
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Card { .. } => "card",
            Kind::Sticky { .. } => "sticky",
            Kind::Text { .. } => "text",
            Kind::Shape { .. } => "shape",
            Kind::Image { .. } => "image",
            Kind::Link { .. } => "link",
            Kind::Item { .. } => "item",
            Kind::Group { .. } => "group",
            Kind::Topic { .. } => "topic",
            Kind::Ink { .. } => "ink",
        }
    }

    /// The size a new object of this kind starts with.
    pub fn default_size(&self) -> (f64, f64) {
        match self {
            Kind::Card { .. } => (240.0, 132.0),
            Kind::Sticky { .. } => (176.0, 176.0),
            Kind::Text { size, .. } => (240.0, size.points() * 1.5),
            Kind::Shape { .. } => (160.0, 100.0),
            Kind::Image { .. } => (320.0, 220.0),
            Kind::Link { .. } => (260.0, 76.0),
            Kind::Item { .. } => (260.0, 84.0),
            Kind::Group { .. } => (480.0, 320.0),
            Kind::Topic { .. } => (140.0, 40.0),
            Kind::Ink { .. } => (100.0, 100.0),
        }
    }

    /// The text a person edits in place, when there is one.
    pub fn text(&self) -> Option<&str> {
        match self {
            Kind::Card { text, .. }
            | Kind::Sticky { text }
            | Kind::Text { text, .. }
            | Kind::Shape { text, .. }
            | Kind::Topic { text, .. } => Some(text),
            Kind::Group { title } | Kind::Link { title, .. } | Kind::Item { title, .. } => Some(title),
            Kind::Image { alt, .. } => Some(alt),
            Kind::Ink { .. } => None,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Kind::Card { text, .. }
            | Kind::Sticky { text }
            | Kind::Text { text, .. }
            | Kind::Shape { text, .. }
            | Kind::Topic { text, .. } => Some(text),
            Kind::Group { title } | Kind::Link { title, .. } | Kind::Item { title, .. } => Some(title),
            Kind::Image { alt, .. } => Some(alt),
            Kind::Ink { .. } => None,
        }
    }
}

impl Node {
    /// A new object with its top left corner at `x`, `y`. The draft that adds
    /// it puts it on top.
    pub fn new(kind: Kind, x: f64, y: f64) -> Self {
        let (w, h) = kind.default_size();
        Self {
            id: Id::new("k"),
            x,
            y,
            w,
            h,
            z: f64::NAN,
            kind,
            tint: Tint::Neutral,
            align: None,
            group: None,
            locked: false,
            links: Vec::new(),
            mark: None,
            rev: 0,
            by: Actor::Human,
            updated: crate::time::now(),
            extra: Map::new(),
        }
    }

    pub fn sized(mut self, w: f64, h: f64) -> Self {
        (self.w, self.h) = (w, h);
        self
    }

    pub fn tinted(mut self, tint: Tint) -> Self {
        self.tint = tint;
        self
    }

    /// Where the lines of its text stand. Without a choice that is the middle of
    /// shapes and topics, and the left side of everything else.
    pub fn text_align(&self) -> TextAlign {
        let is_middle = matches!(self.kind, Kind::Shape { .. } | Kind::Topic { .. });
        self.align.unwrap_or(if is_middle { TextAlign::Center } else { TextAlign::Left })
    }

    pub fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.x + self.w, self.y + self.h)
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn is_group(&self) -> bool {
        matches!(self.kind, Kind::Group { .. })
    }

    pub fn topic_parent(&self) -> Option<&Id> {
        match &self.kind {
            Kind::Topic { parent, .. } => parent.as_ref(),
            _ => None,
        }
    }

    pub fn is_topic(&self) -> bool {
        matches!(self.kind, Kind::Topic { .. })
    }

    /// One line that names this object for lists and screen readers.
    pub fn title(&self) -> String {
        let text = match &self.kind {
            Kind::Card { title, text } if title.is_empty() => text,
            Kind::Card { title, .. } => title,
            Kind::Link { url, title } if title.is_empty() => url,
            Kind::Ink { .. } => return "Drawing".into(),
            other => other.text().unwrap_or(""),
        };
        let line = text.lines().map(crate::markdown::plain_line).find(|l| !l.is_empty());
        line.map(|l| l.chars().take(80).collect()).unwrap_or_else(|| format!("Empty {}", self.kind.name()))
    }

    /// All words in this object, for search.
    pub fn all_text(&self) -> String {
        match &self.kind {
            Kind::Card { title, text } => format!("{title}\n{text}"),
            Kind::Link { url, title } => format!("{title}\n{url}"),
            other => other.text().unwrap_or("").to_string(),
        }
    }

    /// Equal apart from who changed it and when.
    pub fn same_content(&self, other: &Node) -> bool {
        self.id == other.id
            && (self.x, self.y, self.w, self.h, self.z) == (other.x, other.y, other.w, other.h, other.z)
            && self.kind == other.kind
            && self.tint == other.tint
            && self.align == other.align
            && self.group == other.group
            && self.locked == other.locked
            && self.links == other.links
            && self.extra == other.extra
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Auto,
    Top,
    Right,
    Bottom,
    Left,
}

/// Where a connector starts or stops. An end on a node follows the node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum End {
    Node {
        node: Id,
        #[serde(default)]
        side: Side,
    },
    Point {
        x: f64,
        y: f64,
    },
}

impl End {
    pub fn on(node: Id) -> Self {
        End::Node { node, side: Side::Auto }
    }

    pub fn node(&self) -> Option<&Id> {
        match self {
            End::Node { node, .. } => Some(node),
            End::Point { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    #[default]
    Curve,
    Straight,
    Elbow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Head {
    #[default]
    None,
    Arrow,
    Dot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub id: Id,
    pub from: End,
    pub to: End,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default)]
    pub route: Route,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dashed: bool,
    #[serde(default)]
    pub start: Head,
    #[serde(default)]
    pub end: Head,
    #[serde(default)]
    pub tint: Tint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<Mark>,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub by: Actor,
    pub updated: Timestamp,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Edge {
    pub fn new(from: End, to: End) -> Self {
        Self {
            id: Id::new("l"),
            from,
            to,
            label: String::new(),
            route: Route::Curve,
            dashed: false,
            start: Head::None,
            end: Head::Arrow,
            tint: Tint::Neutral,
            mark: None,
            rev: 0,
            by: Actor::Human,
            updated: crate::time::now(),
            extra: Map::new(),
        }
    }

    pub fn touches(&self, id: &Id) -> bool {
        self.from.node() == Some(id) || self.to.node() == Some(id)
    }

    pub fn same_content(&self, other: &Edge) -> bool {
        let strip = |e: &Edge| {
            let mut e = e.clone();
            (e.mark, e.rev, e.by, e.updated) = (None, 0, Actor::Human, Timestamp::UNIX_EPOCH);
            e
        };
        strip(self) == strip(other)
    }
}
