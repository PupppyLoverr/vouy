use crate::Id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    Note,
    Document,
    Task,
    Event,
    Project,
    Canvas,
}

impl RefKind {
    pub fn label(self) -> &'static str {
        match self {
            RefKind::Note => "Note",
            RefKind::Document => "Document",
            RefKind::Task => "Task",
            RefKind::Event => "Event",
            RefKind::Project => "Project",
            RefKind::Canvas => "Canvas",
        }
    }
}

/// A link from one thing in the workspace to another.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ref {
    pub kind: RefKind,
    pub id: Id,
}

impl Ref {
    pub fn new(kind: RefKind, id: Id) -> Self {
        Self { kind, id }
    }
}

/// Who made a change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "name")]
pub enum Actor {
    #[default]
    Human,
    Agent(String),
}

impl Actor {
    pub fn is_agent(&self) -> bool {
        matches!(self, Actor::Agent(_))
    }

    pub fn label(&self) -> &str {
        match self {
            Actor::Human => "You",
            Actor::Agent(name) => name,
        }
    }
}
