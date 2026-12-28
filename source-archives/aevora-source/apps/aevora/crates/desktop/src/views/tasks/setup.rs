use super::group::Sort;
use crate::kit::{Btn, Item, Txt, focus_ring, menu, menu_line, menu_scroll, submenu, touch};
use crate::parts::{named, task_tags};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::tasks::{Priority, State, Task, TaskView, has_tag, is_same_tag};
use core_model::{Id, Workspace};
use eframe::egui;
use egui::{CornerRadius, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use serde_json::{Value, json};

/// How the tasks of a place are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    List,
    Board,
    Week,
    Matrix,
}

impl Layout {
    pub const ALL: [(Layout, &'static str, &'static str); 4] = [
        (Layout::List, "list", "List"),
        (Layout::Board, "board", "Board"),
        (Layout::Week, "week", "Week"),
        (Layout::Matrix, "matrix", "Matrix"),
    ];

    pub fn is_offered(self, view: &TaskView) -> bool {
        match view {
            TaskView::Completed => self == Layout::List,
            TaskView::Someday => matches!(self, Layout::List | Layout::Board),
            _ => true,
        }
    }

    fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    None,
    Short,
    Hour,
    Longer,
}

impl Length {
    const ALL: [Length; 4] = [Length::None, Length::Short, Length::Hour, Length::Longer];

    fn label(self) -> &'static str {
        match self {
            Length::None => "No length",
            Length::Short => "Up to 15 min",
            Length::Hour => "Up to 1 h",
            Length::Longer => "Longer than 1 h",
        }
    }

    fn holds(self, minutes: Option<u32>) -> bool {
        match (self, minutes) {
            (Length::None, minutes) => minutes.is_none(),
            (_, None) => false,
            (Length::Short, Some(minutes)) => minutes <= 15,
            (Length::Hour, Some(minutes)) => minutes <= 60,
            (Length::Longer, Some(minutes)) => minutes > 60,
        }
    }
}

/// One thing that a filter asks for. Those of one field are choices, those of
/// different fields must all be true.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    Project(Id),
    Tag(String),
    Priority(Priority),
    State(State),
    Length(Length),
    HasDue,
}

impl Wish {
    fn holds(&self, task: &Task) -> bool {
        match self {
            Wish::Project(id) => task.project.as_ref() == Some(id),
            Wish::Tag(tag) => has_tag(&task.tags, tag),
            Wish::Priority(priority) => task.priority == *priority,
            Wish::State(state) => !task.is_done() && task.state() == *state,
            Wish::Length(length) => length.holds(task.minutes()),
            Wish::HasDue => task.due.is_some(),
        }
    }

    fn label(&self, ws: &Workspace) -> String {
        match self {
            Wish::Project(id) => ws.project(Some(id)).map_or("Deleted project", |p| named(&p.name)).into(),
            Wish::Tag(tag) => format!("#{tag}"),
            Wish::Priority(Priority::None) => "No priority".into(),
            Wish::Priority(priority) => format!("{} priority", priority.label()),
            Wish::State(state) => state.label().into(),
            Wish::Length(length) => length.label().into(),
            Wish::HasDue => "Has a due day".into(),
        }
    }

    fn write(&self) -> Value {
        match self {
            Wish::Project(id) => json!({ "project": id.as_str() }),
            Wish::Tag(tag) => json!({ "tag": tag }),
            Wish::Priority(priority) => json!({ "priority": priority.label() }),
            Wish::State(state) => json!({ "state": state.name() }),
            Wish::Length(length) => json!({ "length": length.label() }),
            Wish::HasDue => json!({ "due": true }),
        }
    }

    fn read(value: &Value) -> Option<Self> {
        let (field, value) = value.as_object()?.iter().next()?;
        let text = value.as_str().unwrap_or_default();
        Some(match field.as_str() {
            "project" => Wish::Project(Id::parse(text)?),
            "tag" => Wish::Tag(text.into()),
            "priority" => Wish::Priority(Priority::ALL.into_iter().find(|p| p.label() == text)?),
            "state" => Wish::State(State::ALL.into_iter().find(|s| s.name() == text)?),
            "length" => Wish::Length(Length::ALL.into_iter().find(|l| l.label() == text)?),
            "due" => Wish::HasDue,
            _ => return None,
        })
    }
}

/// What narrows a list down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub wishes: Vec<Wish>,
    /// Typed into the field of the bar, in lower case. It is not kept.
    pub words: String,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.wishes.is_empty() && self.words.is_empty()
    }

    pub fn holds(&self, task: &Task) -> bool {
        let same = |a: &Wish, b: &Wish| std::mem::discriminant(a) == std::mem::discriminant(b);
        self.wishes.iter().all(|wish| self.wishes.iter().any(|w| same(w, wish) && w.holds(task)))
            && (self.words.is_empty() || task.title.to_lowercase().contains(&self.words))
    }

    fn has(&self, wish: &Wish) -> bool {
        self.wishes.iter().any(|w| match (w, wish) {
            (Wish::Tag(a), Wish::Tag(b)) => is_same_tag(a, b),
            _ => w == wish,
        })
    }

    fn toggle(&mut self, wish: Wish) {
        if self.has(&wish) {
            self.wishes.retain(|w| *w != wish);
        } else {
            self.wishes.push(wish);
        }
    }
}

/// How a place shows its tasks. Each place keeps its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub layout: Layout,
    /// The groups of the list.
    pub sort: Sort,
    /// The columns of the board.
    pub lanes: Sort,
    pub filter: Filter,
    /// The completed tasks stand at the end of the list.
    pub done: bool,
    /// The list shows the events of its days.
    pub events: bool,
}

fn key(view: &TaskView) -> String {
    let scope = match view {
        TaskView::Inbox => "inbox".into(),
        TaskView::Today => "today".into(),
        TaskView::Upcoming => "upcoming".into(),
        TaskView::Someday => "someday".into(),
        TaskView::Completed => "completed".into(),
        TaskView::All => "all".into(),
        TaskView::Project(id) => format!("project.{id}"),
        TaskView::Tag(tag) => format!("tag.{}", tag.to_lowercase()),
    };
    format!("tasks.look.{scope}")
}

impl Setup {
    pub fn load(ws: &Workspace, view: &TaskView) -> Self {
        let saved = ws.state(&key(view));
        let field = |name: &str| saved.and_then(|v| v.get(name));
        let text = |name: &str| field(name).and_then(Value::as_str);
        let sort = |name: &str| Sort::ALL.into_iter().find(|s| Some(s.label()) == text(name));
        let layout = Layout::ALL.iter().find(|l| Some(l.1) == text("layout")).map(|l| l.0);
        let wishes = field("filter").and_then(Value::as_array).into_iter().flatten().filter_map(Wish::read);
        // A project that is gone would hide everything.
        let exists = |wish: &Wish| !matches!(wish, Wish::Project(id) if ws.projects.get(id).is_none());
        Self {
            layout: layout.filter(|l| l.is_offered(view)).unwrap_or_default(),
            sort: sort("group").filter(|s| s.is_offered(view)).unwrap_or_else(|| Sort::load(ws, view)),
            lanes: sort("columns").filter(|s| s.is_lane(view)).unwrap_or(match view {
                TaskView::Someday => Sort::Project,
                _ => Sort::State,
            }),
            filter: Filter { wishes: wishes.filter(exists).collect(), words: String::new() },
            done: field("done").and_then(Value::as_bool).unwrap_or(false),
            events: field("events").and_then(Value::as_bool).unwrap_or(true),
        }
    }

    pub fn save(&self, ws: &mut Workspace, view: &TaskView) {
        let filter: Vec<Value> = self.filter.wishes.iter().map(Wish::write).collect();
        let value = json!({
            "layout": self.layout.name(),
            "group": self.sort.label(),
            "columns": self.lanes.label(),
            "filter": filter,
            "done": self.done,
            "events": self.events,
        });
        ws.set_state(&key(view), value);
    }

    /// The button "Group", which is about the columns of a board or the groups
    /// of a list.
    pub fn group_button(&mut self, ui: &mut Ui, view: &TaskView, short: bool) {
        let board = self.layout == Layout::Board;
        let now = if board { self.lanes } else { self.sort };
        let is_offered = |s: &Sort| if board { s.is_lane(view) } else { s.is_offered(view) };
        let all: Vec<Sort> = Sort::ALL.into_iter().filter(is_offered).collect();
        if all.len() < 2 {
            return;
        }
        let label = format!("Group: {}", now.label());
        let label = if short { "Group" } else { label.as_str() };
        let opener = Btn::plain(label).icon("sort").name("Group").show(ui);
        menu(&opener, 200.0, |ui| {
            for sort in all {
                if Item::new(sort.label()).checked(sort == now).show(ui) {
                    *if board { &mut self.lanes } else { &mut self.sort } = sort;
                }
            }
        });
    }

    pub fn filter_button(&mut self, ui: &mut Ui, shell: &Shell, view: &TaskView) {
        let opener = Btn::plain("Filter").icon("filter").show(ui);
        let filter = &mut self.filter;
        menu(&opener, 200.0, |ui| {
            let mut chosen = None;
            let mut choose = |ui: &mut Ui, item: Item, wish: Wish| {
                if item.checked(filter.has(&wish)).show(ui) {
                    chosen = Some(wish);
                }
            };
            let mut projects: Vec<_> = shell.ws.projects.items().iter().filter(|p| !p.archived).collect();
            projects.sort_by_key(|p| p.name.to_lowercase());
            if !projects.is_empty() && !matches!(view, TaskView::Project(_) | TaskView::Inbox) {
                submenu(ui, Item::new("Project").icon("projects"), 220.0, |ui| {
                    menu_scroll(ui, 380.0, |ui| {
                        for project in projects {
                            let item = Item::new(named(&project.name)).dot(theme().tint(project.color).solid);
                            choose(ui, item, Wish::Project(project.id.clone()));
                        }
                    });
                });
            }
            let tags = task_tags(shell);
            if !tags.is_empty() {
                submenu(ui, Item::new("Tag").icon("tag"), 200.0, |ui| {
                    menu_scroll(ui, 380.0, |ui| {
                        for (tag, count) in tags {
                            let name = format!("#{tag}");
                            choose(ui, Item::new(&name).keys(count.to_string()), Wish::Tag(tag));
                        }
                    });
                });
            }
            submenu(ui, Item::new("Priority").icon("flag"), 180.0, |ui| {
                for priority in Priority::ALL.into_iter().rev() {
                    let label = if priority == Priority::None { "No priority" } else { priority.label() };
                    choose(ui, Item::new(label), Wish::Priority(priority));
                }
            });
            if *view != TaskView::Completed {
                submenu(ui, Item::new("State").icon("board"), 180.0, |ui| {
                    for state in State::ALL {
                        choose(ui, Item::new(state.label()), Wish::State(state));
                    }
                });
            }
            submenu(ui, Item::new("Length").icon("timer"), 180.0, |ui| {
                for length in Length::ALL {
                    choose(ui, Item::new(length.label()), Wish::Length(length));
                }
            });
            menu_line(ui);
            choose(ui, Item::new("Has a due day").icon("calendar"), Wish::HasDue);
            if let Some(wish) = chosen {
                filter.toggle(wish);
            }
        });
    }

    /// What the filter asks for, as chips that a click takes away.
    pub fn filter_chips(&mut self, ui: &mut Ui, shell: &Shell) {
        let mut gone = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (i, wish) in self.filter.wishes.iter().enumerate() {
                if chip(ui, &wish.label(&shell.ws)) {
                    gone = Some(i);
                }
            }
            if Btn::word("Clear").name("Clear the filters").show(ui).clicked() {
                self.filter.wishes.clear();
                gone = None;
            }
        });
        if let Some(i) = gone {
            self.filter.wishes.remove(i);
        }
    }
}

fn chip(ui: &mut Ui, label: &str) -> bool {
    let t = theme();
    let words = Txt::detail(label).medium().color(t.text).galley(ui, 200.0);
    let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + 34.0, 24.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Remove the filter {label}")));
    let round = CornerRadius::same(5);
    ui.painter().rect_filled(rect, round, t.picked);
    ui.painter().rect_filled(rect, round, touch(&response));
    ui.painter().rect_stroke(rect, round, Stroke::new(1.0, t.line), StrokeKind::Inside);
    ui.painter().galley(pos2(rect.min.x + 9.0, rect.center().y - words.size().y / 2.0), words, t.text);
    crate::icons::paint(ui.painter(), "close", pos2(rect.max.x - 13.0, rect.center().y), 12.0, t.muted, false);
    focus_ring(ui, &response, rect, 5);
    response.clicked()
}
