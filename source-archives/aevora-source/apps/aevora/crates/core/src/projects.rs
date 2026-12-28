use crate::Id;
use crate::clock::Kept;
use crate::store::Record;
use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: Tint,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// The name of a drawn icon.
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub icon: Kept<String>,
    /// "later", or nothing for a project that is worked on.
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub status: Kept<String>,
    /// The day it should be done.
    #[serde(default, skip_serializing_if = "Kept::is_unset")]
    pub target: Kept<Date>,
    pub created: Timestamp,
    pub updated: Timestamp,
    #[serde(default)]
    pub rev: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Project {
    pub fn new(name: impl Into<String>, color: Tint) -> Self {
        let now = crate::time::now();
        Self {
            id: Id::new("p"),
            name: name.into(),
            description: String::new(),
            color,
            archived: false,
            icon: Kept::Unset,
            status: Kept::Unset,
            target: Kept::Unset,
            created: now,
            updated: now,
            rev: 0,
            extra: Map::new(),
        }
    }

    pub fn icon(&self) -> Option<&str> {
        self.icon.get().map(|text| split_icon(text).0).filter(|name| !name.is_empty())
    }

    pub fn is_later(&self) -> bool {
        self.status.get().is_some_and(|s| s == LATER)
    }

    pub fn set_later(&mut self, later: bool) {
        self.status.set(later.then(|| LATER.into()));
    }

    pub fn target(&self) -> Option<Date> {
        self.target.get().copied()
    }
}

const LATER: &str = "later";

/// Splits "tag teal" into the name of an icon and its tint.
pub fn split_icon(text: &str) -> (&str, Option<Tint>) {
    let mut words = text.split_whitespace();
    let name = words.next().unwrap_or_default();
    (name, words.next().and_then(Tint::named))
}

impl Record for Project {
    const FORMAT: &'static str = "aevora-projects";
    const VERSION: u32 = 1;
    fn id(&self) -> &Id {
        &self.id
    }
}

/// The named colors used for projects, events and canvas objects. Each theme
/// decides how a tint looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tint {
    #[default]
    Neutral,
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
}

impl Tint {
    pub const ALL: [Tint; 9] = [
        Tint::Neutral,
        Tint::Red,
        Tint::Orange,
        Tint::Yellow,
        Tint::Green,
        Tint::Teal,
        Tint::Blue,
        Tint::Purple,
        Tint::Pink,
    ];

    /// The tint that is written as `name` in a file.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(name))
    }

    pub fn label(self) -> &'static str {
        match self {
            Tint::Neutral => "Neutral",
            Tint::Red => "Red",
            Tint::Orange => "Orange",
            Tint::Yellow => "Yellow",
            Tint::Green => "Green",
            Tint::Teal => "Teal",
            Tint::Blue => "Blue",
            Tint::Purple => "Purple",
            Tint::Pink => "Pink",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_icon_may_have_a_tint() {
        assert_eq!(split_icon("tag teal"), ("tag", Some(Tint::Teal)));
        assert_eq!(split_icon("tag"), ("tag", None));
        assert_eq!(split_icon("tag plaid"), ("tag", None));
        assert_eq!(split_icon(" "), ("", None));
    }

    #[test]
    fn values_of_a_later_version_stay() {
        let mut stored = serde_json::to_value(Project::new("House", Tint::Blue)).unwrap();
        for name in ["icon", "status", "target"] {
            assert!(stored.get(name).is_none(), "{name} is only written when it is set");
        }
        (stored["icon"], stored["status"], stored["target"]) =
            (json!({"file": "a.png"}), json!("resting"), json!("Q3"));
        let mut project: Project = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!((project.icon(), project.is_later(), project.target()), (None, false, None));
        assert_eq!(serde_json::to_value(&project).unwrap(), stored);
        project.set_later(true);
        assert!(project.is_later());
        assert_eq!(serde_json::to_value(&project).unwrap()["target"], "Q3");
    }
}
