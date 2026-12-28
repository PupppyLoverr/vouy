//! How a list of pages is shown: its columns, its order, its groups and what is
//! kept in it. The workspace remembers it as JSON.

use core_model::Id;
use core_model::Workspace;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Col {
    Name,
    Project,
    Tags,
    Changed,
    Words,
    Made,
    Folder,
    Date,
}

impl Col {
    pub const ALL: [Self; 8] =
        [Self::Name, Self::Project, Self::Tags, Self::Changed, Self::Words, Self::Made, Self::Folder, Self::Date];

    pub fn name(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Project => "Project",
            Self::Tags => "Tags",
            Self::Changed => "Changed",
            Self::Words => "Words",
            Self::Made => "Made",
            Self::Folder => "Folder",
            Self::Date => "Date",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Name => "text",
            Self::Project => "projects",
            Self::Tags => "tag",
            Self::Changed => "clock",
            Self::Words => "",
            Self::Made => "calendar",
            Self::Folder => "folder",
            Self::Date => "journal",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            Self::Name => 0.0,
            Self::Project => 160.0,
            Self::Tags => 190.0,
            Self::Words => 90.0,
            _ => 120.0,
        }
    }

    pub fn is_time(self) -> bool {
        matches!(self, Self::Changed | Self::Made | Self::Date)
    }

    /// What going up and going down are called.
    pub fn ways(self) -> [&'static str; 2] {
        match self {
            Self::Words => ["Fewest first", "Most first"],
            _ if self.is_time() => ["Oldest first", "Newest first"],
            _ => ["Sort A to Z", "Sort Z to A"],
        }
    }

    /// The words that make groups of it, when it can.
    pub fn grouping(self) -> Option<&'static str> {
        match self {
            Self::Project => Some("Group by project"),
            Self::Tags => Some("Group by tag"),
            Self::Changed | Self::Made => Some("Group by day"),
            Self::Folder => Some("Group by folder"),
            _ => None,
        }
    }

    /// The hint of the field over its values, when pages can be kept by them.
    pub fn filter(self) -> Option<&'static str> {
        match self {
            Self::Project => Some("Filter by project"),
            Self::Tags => Some("Filter by tag"),
            Self::Folder => Some("Filter by folder"),
            _ => None,
        }
    }

    fn of(value: &Value) -> Option<Self> {
        let name = value.as_str()?;
        Self::ALL.into_iter().find(|col| col.name().eq_ignore_ascii_case(name))
    }

    fn json(self) -> Value {
        self.name().to_lowercase().into()
    }
}

/// What a page has to have to stay in the list: one of each kind that is named.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    /// `None` stands for pages without a project.
    pub projects: Vec<Option<Id>>,
    pub tags: Vec<String>,
    /// The empty name stands for pages in no folder.
    pub folders: Vec<String>,
}

impl Keep {
    pub fn count(&self) -> usize {
        self.projects.len() + self.tags.len() + self.folders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }
}

/// Adds a value to a list, or takes it out.
pub fn turn<T: PartialEq>(list: &mut Vec<T>, value: T) {
    match list.iter().position(|one| *one == value) {
        Some(at) => _ = list.remove(at),
        None => list.push(value),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub gallery: bool,
    pub sort: Col,
    pub up: bool,
    pub group: Option<Col>,
    pub shown: Vec<Col>,
    pub keep: Keep,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            gallery: false,
            sort: Col::Changed,
            up: false,
            group: Some(Col::Changed),
            shown: vec![Col::Name, Col::Project, Col::Tags, Col::Changed, Col::Words],
            keep: Keep::default(),
        }
    }
}

impl Look {
    /// Sorts by a column. Groups of days only make sense while days are in order.
    pub fn sort_by(&mut self, col: Col, up: bool) {
        (self.sort, self.up) = (col, up);
        if self.group.is_none_or(Col::is_time) {
            self.group = Some(col).filter(|col| matches!(col, Col::Changed | Col::Made));
        }
    }

    pub fn turn_column(&mut self, col: Col) {
        if col != Col::Name {
            turn(&mut self.shown, col);
            self.shown.sort_by_key(|col| Col::ALL.iter().position(|one| one == col));
        }
    }

    /// Reads what fits. The rest is as it is at first.
    pub fn read(value: &Value) -> Self {
        let mut look = Self::default();
        let strings = |value: &Value| -> Vec<String> {
            value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
        };
        look.gallery = value["gallery"].as_bool().unwrap_or(false);
        if let Some(sort) = Col::of(&value["sort"]) {
            look.sort_by(sort, value["up"].as_bool().unwrap_or(false));
        }
        match &value["group"] {
            Value::Null => {}
            group => look.group = Col::of(group).filter(|col| col.grouping().is_some()),
        }
        let shown: Vec<Col> = value["columns"].as_array().into_iter().flatten().filter_map(Col::of).collect();
        if shown.contains(&Col::Name) {
            look.shown = Col::ALL.into_iter().filter(|col| shown.contains(col)).collect();
        }
        let project = |id: String| if id.is_empty() { Some(None) } else { Id::parse(&id).map(Some) };
        look.keep.projects = strings(&value["projects"]).into_iter().filter_map(project).collect();
        look.keep.tags = strings(&value["tags"]);
        look.keep.folders = strings(&value["folders"]);
        look
    }

    pub fn json(&self) -> Value {
        let columns: Vec<Value> = self.shown.iter().map(|col| col.json()).collect();
        let mut out = json!({
            "gallery": self.gallery,
            "sort": self.sort.json(),
            "up": self.up,
            "group": self.group.map_or("none".into(), Col::json),
            "columns": columns,
        });
        let projects: Vec<&str> = self.keep.projects.iter().map(|id| id.as_ref().map_or("", Id::as_str)).collect();
        for (key, list) in
            [("projects", json!(projects)), ("tags", json!(self.keep.tags)), ("folders", json!(self.keep.folders))]
        {
            if list.as_array().is_some_and(|list| !list.is_empty()) {
                out[key] = list;
            }
        }
        out
    }
}

/// The looks that were saved under a name, in their order.
pub fn views(ws: &Workspace, of: &str) -> Vec<(String, Look)> {
    let saved = ws.state(&format!("shelf.views.{of}")).and_then(Value::as_array);
    let read = |view: &Value| Some((view["name"].as_str()?.to_string(), Look::read(&view["look"])));
    saved.into_iter().flatten().filter_map(read).collect()
}

pub fn set_views(ws: &mut Workspace, of: &str, views: &[(String, Look)]) {
    let list: Vec<Value> = views.iter().map(|(name, look)| json!({ "name": name, "look": look.json() })).collect();
    ws.set_state(&format!("shelf.views.{of}"), list.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_comes_back_from_what_was_kept() {
        let mut look = Look { gallery: true, group: Some(Col::Tags), ..Look::default() };
        look.sort_by(Col::Words, true);
        look.turn_column(Col::Folder);
        look.turn_column(Col::Project);
        look.keep =
            Keep { projects: vec![None, Some(Id::new("p"))], tags: vec!["one".into()], folders: vec!["A/B".into()] };
        assert_eq!(Look::read(&look.json()), look);
        look.group = None;
        assert_eq!(Look::read(&look.json()), look);
        assert_eq!(Look::read(&Look::default().json()), Look::default());
        for other in [json!(null), json!([1, 2]), json!({ "sort": 4, "columns": ["words"], "tags": "x", "group": 1 })] {
            let read = Look::read(&other);
            assert_eq!((read.sort, read.shown.len(), read.keep), (Col::Changed, 5, Keep::default()), "{other}");
        }
    }

    #[test]
    fn days_make_groups_only_while_days_are_in_order() {
        let mut look = Look::default();
        look.sort_by(Col::Name, true);
        assert_eq!(look.group, None);
        look.sort_by(Col::Made, false);
        assert_eq!(look.group, Some(Col::Made));
        look.group = Some(Col::Project);
        look.sort_by(Col::Name, true);
        assert_eq!(look.group, Some(Col::Project));
    }
}
