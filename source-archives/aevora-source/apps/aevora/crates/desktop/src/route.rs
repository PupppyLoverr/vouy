use core_model::pages::Shelf;
use core_model::tasks::TaskView;
use core_model::{Id, Ref, RefKind};
use jiff::civil::Date;
use serde_json::{Map, Value};

/// A place in the app. Everything that Back and a tab can go to is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// The day it shows, or today.
    Home(Option<Date>),
    Journal(Option<Date>),
    Calendar,
    Tasks(TaskView),
    Shelf(Shelf, Place),
    Page(Id),
    Canvases,
    Canvas(Id),
    Projects,
    Project(Id, ProjectTab),
    Search,
    Trash,
    Agents(AgentPlace),
    Settings(Part),
}

/// What of a shelf is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    All,
    Pinned,
    Folder(String),
    /// A saved view, by its name.
    View(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectTab {
    #[default]
    Overview,
    Tasks,
    Calendar,
    Pages,
    Canvases,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentPlace {
    #[default]
    Everything,
    Connect,
    One(String),
}

/// A part of the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    General,
    Appearance,
    CalendarAndTasks,
    Canvas,
    Agents,
    Data,
    Shortcuts,
    About,
}

impl Place {
    /// A folder, or all when its name is empty.
    pub fn folder(folder: impl Into<String>) -> Self {
        let folder = folder.into();
        if folder.is_empty() { Place::All } else { Place::Folder(folder) }
    }
}

impl ProjectTab {
    pub const ALL: [ProjectTab; 5] =
        [ProjectTab::Overview, ProjectTab::Tasks, ProjectTab::Calendar, ProjectTab::Pages, ProjectTab::Canvases];

    pub fn label(self) -> &'static str {
        match self {
            ProjectTab::Overview => "Overview",
            ProjectTab::Tasks => "Tasks",
            ProjectTab::Calendar => "Calendar",
            ProjectTab::Pages => "Pages",
            ProjectTab::Canvases => "Canvases",
        }
    }
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::General,
        Part::Appearance,
        Part::CalendarAndTasks,
        Part::Canvas,
        Part::Agents,
        Part::Data,
        Part::Shortcuts,
        Part::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Part::General => "General",
            Part::Appearance => "Appearance",
            Part::CalendarAndTasks => "Calendar and tasks",
            Part::Canvas => "Canvas",
            Part::Agents => "Agents",
            Part::Data => "Data",
            Part::Shortcuts => "Shortcuts",
            Part::About => "About",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Part::General => "settings",
            Part::Appearance => "palette",
            Part::CalendarAndTasks => "calendar",
            Part::Canvas => "canvas",
            Part::Agents => "agent",
            Part::Data => "database",
            Part::Shortcuts => "keyboard",
            Part::About => "info",
        }
    }
}

/// The buttons of the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Home,
    Calendar,
    Tasks,
    Notes,
    Documents,
    Canvas,
    Projects,
    Search,
    Agents,
    Trash,
    Settings,
}

impl Section {
    pub const MAIN: [Section; 7] = [
        Section::Home,
        Section::Calendar,
        Section::Tasks,
        Section::Notes,
        Section::Documents,
        Section::Canvas,
        Section::Projects,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Calendar => "Calendar",
            Section::Tasks => "Tasks",
            Section::Notes => "Notes",
            Section::Documents => "Documents",
            Section::Canvas => "Canvases",
            Section::Projects => "Projects",
            Section::Search => "Search",
            Section::Agents => "Agents",
            Section::Trash => "Trash",
            Section::Settings => "Settings",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Calendar => "calendar",
            Section::Tasks => "tasks",
            Section::Notes => "notes",
            Section::Documents => "documents",
            Section::Canvas => "canvas",
            Section::Projects => "projects",
            Section::Search => "search",
            Section::Agents => "agent",
            Section::Trash => "trash",
            Section::Settings => "settings",
        }
    }

    /// The first place of it.
    pub fn route(self) -> Route {
        match self {
            Section::Home => Route::Home(None),
            Section::Calendar => Route::Calendar,
            Section::Tasks => Route::Tasks(TaskView::All),
            Section::Notes => Route::Shelf(Shelf::Notes, Place::All),
            Section::Documents => Route::Shelf(Shelf::Documents, Place::All),
            Section::Canvas => Route::Canvases,
            Section::Projects => Route::Projects,
            Section::Search => Route::Search,
            Section::Agents => Route::Agents(AgentPlace::Everything),
            Section::Trash => Route::Trash,
            Section::Settings => Route::Settings(Part::General),
        }
    }
}

/// The icon that stands for a kind of thing everywhere.
pub fn icon_of(kind: RefKind) -> &'static str {
    match kind {
        RefKind::Note => "notes",
        RefKind::Document => "documents",
        RefKind::Task => "tasks",
        RefKind::Event => "calendar",
        RefKind::Project => "projects",
        RefKind::Canvas => "canvas",
    }
}

impl Route {
    /// The page of a thing. Tasks and events have none: they open in the
    /// inspector.
    pub fn of(target: &Ref) -> Option<Route> {
        let id = target.id.clone();
        match target.kind {
            RefKind::Note | RefKind::Document => Some(Route::Page(id)),
            RefKind::Canvas => Some(Route::Canvas(id)),
            RefKind::Project => Some(Route::Project(id, ProjectTab::Overview)),
            RefKind::Task | RefKind::Event => None,
        }
    }

    /// The place as it is kept between two runs.
    pub fn write(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, text: &str| {
            out.insert(key.into(), text.into());
        };
        match self {
            Route::Home(day) | Route::Journal(day) => {
                put("at", if matches!(self, Route::Home(_)) { "home" } else { "journal" });
                if let Some(day) = day {
                    put("day", &day.to_string());
                }
            }
            Route::Calendar => put("at", "calendar"),
            Route::Tasks(view) => {
                put("at", "tasks");
                put("view", view_name(view));
                match view {
                    TaskView::Project(id) => put("project", id.as_str()),
                    TaskView::Tag(tag) => put("tag", tag),
                    _ => {}
                }
            }
            Route::Shelf(shelf, place) => {
                put("at", "shelf");
                put("shelf", shelf.folder());
                match place {
                    Place::All => {}
                    Place::Pinned => put("place", "pinned"),
                    Place::Folder(folder) => put("folder", folder),
                    Place::View(view) => put("view", view),
                }
            }
            Route::Page(id) => {
                put("at", "page");
                put("id", id.as_str());
            }
            Route::Canvases => put("at", "canvases"),
            Route::Canvas(id) => {
                put("at", "canvas");
                put("id", id.as_str());
            }
            Route::Projects => put("at", "projects"),
            Route::Project(id, tab) => {
                put("at", "project");
                put("id", id.as_str());
                put("tab", &tab.label().to_lowercase());
            }
            Route::Search => put("at", "search"),
            Route::Trash => put("at", "trash"),
            Route::Agents(place) => {
                put("at", "agents");
                match place {
                    AgentPlace::Everything => {}
                    AgentPlace::Connect => put("place", "connect"),
                    AgentPlace::One(name) => put("agent", name),
                }
            }
            Route::Settings(part) => {
                put("at", "settings");
                put("part", &part.label().to_lowercase());
            }
        }
        Value::Object(out)
    }

    /// Reads what [`Route::write`] wrote. What is missing or strange in a known
    /// place gives the first place of its kind.
    pub fn read(value: &Value) -> Option<Route> {
        let text = |key: &str| value.get(key).and_then(Value::as_str);
        let id = || text("id").and_then(Id::parse);
        let day = || text("day").and_then(|day| day.parse::<Date>().ok());
        Some(match text("at")? {
            "home" => Route::Home(day()),
            "journal" => Route::Journal(day()),
            "calendar" => Route::Calendar,
            "tasks" => Route::Tasks(match (text("view"), text("project").and_then(Id::parse), text("tag")) {
                (Some("project"), Some(id), _) => TaskView::Project(id),
                (Some("tag"), _, Some(tag)) => TaskView::Tag(tag.into()),
                (name, ..) => {
                    let named = |view: &TaskView| Some(view_name(view)) == name;
                    PLAIN_VIEWS.into_iter().find(named).unwrap_or(TaskView::All)
                }
            }),
            "shelf" => {
                let shelf = Shelf::ALL.into_iter().find(|s| Some(s.folder()) == text("shelf"))?;
                let place = match (text("place"), text("folder"), text("view")) {
                    (_, Some(folder), _) => Place::Folder(folder.into()),
                    (_, _, Some(view)) => Place::View(view.into()),
                    (Some("pinned"), ..) => Place::Pinned,
                    _ => Place::All,
                };
                Route::Shelf(shelf, place)
            }
            "page" => Route::Page(id()?),
            "canvases" => Route::Canvases,
            "canvas" => Route::Canvas(id()?),
            "projects" => Route::Projects,
            "project" => {
                let named = |tab: &ProjectTab| text("tab").is_some_and(|t| t == tab.label().to_lowercase());
                Route::Project(id()?, ProjectTab::ALL.into_iter().find(named).unwrap_or_default())
            }
            "search" => Route::Search,
            "trash" => Route::Trash,
            "agents" => Route::Agents(match (text("place"), text("agent")) {
                (_, Some(name)) => AgentPlace::One(name.into()),
                (Some("connect"), _) => AgentPlace::Connect,
                _ => AgentPlace::Everything,
            }),
            "settings" => {
                let named = |part: &Part| text("part").is_some_and(|p| p == part.label().to_lowercase());
                Route::Settings(Part::ALL.into_iter().find(named).unwrap_or_default())
            }
            _ => return None,
        })
    }
}

const PLAIN_VIEWS: [TaskView; 6] =
    [TaskView::Today, TaskView::Inbox, TaskView::Upcoming, TaskView::Someday, TaskView::All, TaskView::Completed];

fn view_name(view: &TaskView) -> &'static str {
    match view {
        TaskView::Inbox => "inbox",
        TaskView::Today => "today",
        TaskView::Upcoming => "upcoming",
        TaskView::Someday => "someday",
        TaskView::Completed => "completed",
        TaskView::All => "all",
        TaskView::Project(_) => "project",
        TaskView::Tag(_) => "tag",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_place_comes_back_the_same() {
        let id = || Id::parse("x-1").unwrap();
        let day = Some(jiff::civil::date(2026, 11, 18));
        let mut all = vec![Route::Home(None), Route::Home(day), Route::Journal(None), Route::Journal(day)];
        all.extend([Route::Calendar, Route::Canvases, Route::Projects, Route::Search, Route::Trash]);
        all.extend([Route::Page(id()), Route::Canvas(id())]);
        all.extend(PLAIN_VIEWS.map(Route::Tasks));
        all.extend([TaskView::Project(id()), TaskView::Tag("rush".into())].map(Route::Tasks));
        for shelf in Shelf::ALL {
            let places = [Place::All, Place::Pinned, Place::Folder("Cards/Spring".into()), Place::View("Late".into())];
            all.extend(places.map(|place| Route::Shelf(shelf, place)));
        }
        all.extend(ProjectTab::ALL.map(|tab| Route::Project(id(), tab)));
        all.extend([AgentPlace::Everything, AgentPlace::Connect, AgentPlace::One("Helper".into())].map(Route::Agents));
        all.extend(Part::ALL.map(Route::Settings));
        for (i, route) in all.iter().enumerate() {
            assert_eq!(Route::read(&route.write()).as_ref(), Some(route));
            assert!(!all[..i].contains(route), "{route:?}");
        }
        let folder = Route::Shelf(Shelf::Documents, Place::Folder("Spring cards".into()));
        assert_eq!(folder.write(), json!({"at": "shelf", "shelf": "documents", "folder": "Spring cards"}));
    }

    #[test]
    fn a_place_from_another_version_is_read_as_far_as_it_goes() {
        let read = |value| Route::read(&value);
        assert_eq!(read(json!({"at": "home", "day": "soon", "new": 1})), Some(Route::Home(None)));
        assert_eq!(read(json!({"at": "tasks", "view": "someone"})), Some(Route::Tasks(TaskView::All)));
        let project = Route::Project(Id::parse("p").unwrap(), ProjectTab::Overview);
        assert_eq!(read(json!({"at": "project", "id": "p"})), Some(project));
        for gone in [json!({"at": "moon"}), json!({"at": "page"}), json!({}), json!(3)] {
            assert_eq!(read(gone), None);
        }
    }
}
