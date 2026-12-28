use super::act;
use crate::kit::{
    IconBtn, Item, Property, Txt, about, clock_text, date_menu, length_menu, length_text, menu, menu_line, menu_title,
    plan_menu, property,
};
use crate::parts::{flag, named, priority_items, project_items, project_share, tag_menu};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::tasks::{Priority, State, Task, TaskView};
use core_model::{Id, time};
use eframe::egui;
use egui::{Popup, Pos2, Rect, Response, Ui, UiBuilder, pos2, vec2};
use jiff::civil::Date;

const HEIGHT: f32 = 28.0;
const GAP: f32 = 6.0;

/// Where the next chip stands. They go on in a new line when one is full.
struct Chips {
    left: f32,
    right: f32,
    at: Pos2,
}

impl Chips {
    fn room(&mut self, width: f32) -> Rect {
        if self.at.x + width > self.right && self.at.x > self.left {
            self.at = pos2(self.left, self.at.y + HEIGHT + GAP);
        }
        let rect = Rect::from_min_size(self.at, vec2(width, HEIGHT));
        self.at.x += width + GAP;
        rect
    }

    /// One field. `group` is what a screen reader calls the part of the page.
    fn show(&mut self, ui: &mut Ui, group: &str, sign: Property, name: &str, value: Option<&str>) -> (Response, bool) {
        let words = Txt::new(value.unwrap_or(name)).size(13.0).one_line().galley(ui, 220.0).size().x;
        let lead = if matches!(sign, Property::None) { 0.0 } else { 20.0 };
        let rect = self.room(words + lead + 18.0);
        let mut child = ui.new_child(UiBuilder::new().id_salt(group).max_rect(rect));
        about(&child, group);
        let open = Popup::is_id_open(ui.ctx(), child.next_auto_id().with("popup"));
        property(&mut child, sign, name, value, open)
    }
}

/// Everything about a task that is chosen and not written.
pub fn show(ui: &mut Ui, shell: &mut Shell, task: &Task) {
    let room = ui.available_rect_before_wrap();
    let mut chips = Chips { left: room.min.x, right: room.max.x, at: room.min };
    let row = &mut chips;
    project(ui, row, shell, task);
    state(ui, row, shell, task);
    start(ui, row, shell, task);
    length(ui, row, shell, task);
    priority(ui, row, shell, task);
    due(ui, row, shell, task);
    tags(ui, row, shell, task);
    ui.advance_cursor_after_rect(Rect::from_min_max(room.min, pos2(room.max.x, chips.at.y + HEIGHT)));
}

fn day(date: Date, today: Date) -> String {
    let is_near = (-1..=6).contains(&today.until(date).map_or(99, |span| span.get_days()));
    if is_near {
        time::friendly_date(date, today)
    } else {
        date.strftime(if date.year() == today.year() { "%-d %B" } else { "%-d %B %Y" }).to_string()
    }
}

fn project(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let now = shell.ws.project(task.project.as_ref());
    let sign = now.map_or(Property::Icon("projects"), |p| {
        Property::Ring(theme().tint(p.color).solid, project_share(shell, &p.id).unwrap_or(0.0))
    });
    let name = now.map(|p| named(&p.name).to_string());
    let (chip, cleared) = chips.show(ui, "Project", sign, "Project", name.as_deref());
    let picked = menu(&chip, 210.0, |ui| {
        if shell.ws.projects.items().iter().all(|p| p.archived) && task.project.is_none() {
            menu_title(ui, "No projects yet.");
            return None;
        }
        project_items(ui, shell, Some(task.project.as_ref()))
    });
    let to: Option<Option<Id>> = if cleared { Some(None) } else { picked.flatten() };
    if let Some(project) = to {
        act::set_project(shell, std::slice::from_ref(&task.id), project);
    }
}

fn state(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let now = act::state_of(task);
    let value = (now != Some(State::Todo)).then(|| act::state_label(now));
    let (chip, cleared) = chips.show(ui, "State", Property::None, "State", value);
    let picked = menu(&chip, 170.0, |ui| act::state_items(ui, Some(now))).flatten();
    if let Some(state) = if cleared { Some(Some(State::Todo)) } else { picked } {
        act::set_state(shell, std::slice::from_ref(&task.id), state);
    }
}

/// "Today, 11:30", "This evening" or "Someday".
pub fn planned(task: &Task, today: Date, twelve: bool) -> Option<String> {
    if task.is_someday() {
        return Some("Someday".into());
    }
    let date = task.start?;
    let name = day(date, today);
    Some(match task.at() {
        Some(at) => format!("{name}, {}", clock_text(at, twelve)),
        None if task.is_evening(date) && date == today => "This evening".into(),
        None if task.is_evening(date) => format!("{name}, evening"),
        None => name,
    })
}

fn start(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let twelve = shell.config.twelve_hour;
    let text = planned(task, shell.today, twelve);
    let (chip, cleared) = chips.show(ui, "Start", Property::Icon("calendar"), "Planned", text.as_deref());
    let picked = plan_menu(&chip, act::plan_of(task), shell.dates(true), twelve);
    if let Some(plan) = if cleared { Some(crate::kit::Plan::default()) } else { picked } {
        act::plan(shell, std::slice::from_ref(&task.id), plan);
    }
}

fn length(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let text = task.minutes().map(length_text);
    let (chip, cleared) = chips.show(ui, "Length", Property::Icon("timer"), "Length", text.as_deref());
    if let Some(minutes) = if cleared { Some(None) } else { length_menu(&chip, task.minutes()) } {
        act::set_length(shell, std::slice::from_ref(&task.id), minutes);
    }
}

fn priority(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let now = task.priority;
    let value = (now != Priority::None).then(|| now.label());
    let (chip, cleared) = chips.show(ui, "Priority", Property::Icon("flag"), "Priority", value);
    flag(ui.painter(), chip.rect.left_center() + vec2(16.0, 0.0), now, 14.0);
    let picked = menu(&chip, 170.0, |ui| priority_items(ui, Some(now))).flatten();
    if let Some(priority) = if cleared { Some(Priority::None) } else { picked } {
        act::set_priority(shell, std::slice::from_ref(&task.id), priority);
    }
}

fn near(day: &str) -> bool {
    ["Today", "Tomorrow", "Yesterday"].iter().any(|name| day.starts_with(name))
}

fn due(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let late = task.is_overdue(shell.today);
    let text = task.due.map(|date| match late {
        true => format!("{}, late", day(date, shell.today)),
        false => day(date, shell.today),
    });
    // "Planned" stands beside it, so a day alone would not say which one it is.
    let text = text.map(|text| match near(&text) {
        true => format!("Due {}", text.to_lowercase()),
        false => format!("Due {text}"),
    });
    let (chip, cleared) = chips.show(ui, "Date", Property::Icon("bell"), "Due", text.as_deref());
    let picked = date_menu(&chip, task.due, task.due.is_some(), shell.dates(true));
    if let Some(due) = if cleared { Some(None) } else { picked } {
        act::change(shell, std::slice::from_ref(&task.id), "Set the last day", |t| t.due = due);
    }
}

fn tags(ui: &mut Ui, chips: &mut Chips, shell: &mut Shell, task: &Task) {
    let mut tags = task.tags.clone();
    let mut remove = None;
    for (i, tag) in task.tags.iter().enumerate() {
        let (chip, cleared) = chips.show(ui, &format!("Tag {tag}"), Property::Icon("tag"), "Tag", Some(tag));
        menu(&chip, 200.0, |ui| {
            if Item::new("Show its tasks").icon("tasks").show(ui) {
                shell.run(Cmd::Go(Route::Tasks(TaskView::Tag(tag.clone()))));
            }
            menu_line(ui);
            if Item::new("Remove the tag").icon("close").show(ui) {
                remove = Some(i);
            }
        });
        if cleared {
            remove = Some(i);
        }
    }
    if let Some(i) = remove {
        tags.remove(i);
    }
    let add = if task.tags.is_empty() {
        chips.show(ui, "Tags", Property::Icon("tag"), "Tags", None).0
    } else {
        let rect = chips.room(HEIGHT);
        let mut child = ui.new_child(UiBuilder::new().id_salt("Tags").max_rect(rect));
        IconBtn::new("plus", "Add a tag").sized(HEIGHT, 14.0).show(&mut child)
    };
    // The first tag turns the chip into a plus. The menu stays open over it.
    let (seen, popup) = (egui::Id::unique("tags popup"), add.id.with("popup"));
    let before = ui.data(|d| d.get_temp::<egui::Id>(seen));
    ui.data_mut(|d| d.insert_temp(seen, popup));
    if before.is_some_and(|id| id != popup && egui::Popup::is_id_open(ui.ctx(), id)) {
        egui::Popup::open_id(ui.ctx(), popup);
    }
    menu(&add, 200.0, |ui| tag_menu(ui, shell, &mut tags));
    if tags != task.tags {
        shell.ws.change::<Task>("Change the tags", &task.id, |t| t.tags = tags);
    }
}
