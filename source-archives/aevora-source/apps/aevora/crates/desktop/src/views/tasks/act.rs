use super::group::Put;
use super::picks::{Picks, plan_of};
use crate::kit::{
    Btn, IconBtn, Item, Txt, context, enter_menu, length_menu, menu, menu_field, menu_line, menu_title, plan_menu,
    popover, submitted,
};
use crate::parts::{priority_items, project_items};
use crate::shell::Shell;
use crate::theme::{Level, raised_frame};
use crate::views::details::act as details;
use core_model::tasks::{State, Task, TaskView};
use eframe::egui;
use egui::{Align, Align2, Area, Key, Layout, Margin, Order, Popup, Rect, Response, Sense, Ui, pos2, vec2};

/// Room that the bar takes at the bottom of the page.
pub const BAR: f32 = 72.0;

pub fn bar(ui: &Ui, shell: &mut Shell, picks: &mut Picks, view: &TaskView) {
    if picks.picked.is_empty() {
        return;
    }
    let page = ui.max_rect();
    let window = ui.ctx().content_rect();
    let offset = vec2(page.center().x - window.center().x, page.max.y - window.max.y - 16.0);
    let area = Area::new(egui::Id::unique("picked tasks")).order(Order::Middle).anchor(Align2::CENTER_BOTTOM, offset);
    area.show(ui.ctx(), |ui| {
        raised_frame(ui, Margin { left: 14, right: 6, top: 6, bottom: 6 }, 12, Level::Two, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_height(32.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                tools(ui, shell, picks, view, page.width() > 680.0);
            });
        });
    });
    shell.toasts.lift = BAR;
}

fn tools(ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, view: &TaskView, wide: bool) {
    let tool = |ui: &mut Ui, icon: &str, label: &str| {
        if wide { Btn::plain(label).icon(icon).show(ui) } else { IconBtn::new(icon, label).show(ui) }
    };
    let count = picks.picked.len();
    let text = if count == 1 { "1 task".into() } else { format!("{count} tasks") };
    Txt::new(text).medium().one_line().show(ui);
    ui.add_space(8.0);
    let now = picks.common(shell);
    let opener = tool(ui, "calendar", "Plan");
    if let Some(plan) = plan_menu(&opener, now.plan, shell.dates(true), shell.config.twelve_hour) {
        let ids = picks.targets();
        picks.plan(shell, view, &ids, &plan);
    }
    let opener = tool(ui, "projects", "Project");
    let project = now.project.as_ref().map(Option::as_ref);
    if let Some(project) = menu(&opener, 210.0, |ui| project_items(ui, shell, project)).flatten() {
        picks.put(shell, view, &Put::Project(project));
    }
    let opener = tool(ui, "board", "State");
    if let Some(state) = menu(&opener, 170.0, |ui| state_items(ui, now.state)).flatten() {
        picks.put(shell, view, &Put::State(state));
    }
    let opener = tool(ui, "timer", "Length");
    if let Some(minutes) = length_menu(&opener, now.minutes.flatten()) {
        picks.set_minutes(shell, minutes);
    }
    let (icon, label) = if now.done { ("restore", "Reopen") } else { ("check", "Done") };
    if tool(ui, icon, label).clicked() {
        picks.toggle(ui, shell);
        return;
    }
    let more = IconBtn::new("more", "More").show(ui);
    menu(&more, 200.0, |ui| {
        menu_title(ui, "Priority");
        if let Some(priority) = priority_items(ui, now.priority) {
            picks.put(shell, view, &Put::Priority(priority));
        }
        menu_line(ui);
        if Item::new("Someday").icon("someday").checked(now.someday).show(ui) {
            picks.put(shell, view, &Put::Someday);
        }
        details::last_items(ui, shell, &picks.targets());
    });
    if IconBtn::new("close", "Clear the selection").show(ui).clicked() {
        picks.picked.clear();
    }
}

fn state_items(ui: &mut Ui, now: Option<State>) -> Option<State> {
    let mut chosen = None;
    for state in State::ALL {
        let dot = crate::theme::theme().tint(super::group::state_tint(state)).solid;
        if Item::new(state.label()).dot(dot).checked(now == Some(state)).show(ui) {
            chosen = Some(state);
        }
    }
    chosen
}

/// The menu on right click. It is about all picked tasks when the row is one
/// of them.
pub fn row_menu(row: &Response, shell: &mut Shell, picks: &mut Picks, view: &TaskView) {
    context(row, 210.0, |ui| items(ui, shell, picks, view));
}

/// The same menu on the button "More" of a row.
pub fn more_menu(opener: &Response, shell: &mut Shell, picks: &mut Picks, view: &TaskView) {
    menu(opener, 210.0, |ui| items(ui, shell, picks, view));
}

fn items(ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, view: &TaskView) {
    let ids = picks.targets();
    let before: Vec<Task> = details::tasks(shell, &ids).cloned().collect();
    let plan = details::menu_items(ui, shell, &ids);
    picks.after_menu(ui, shell, view, &before, plan);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Plan,
    Length,
    Project,
    State,
    Rename,
}

/// A menu that a key opens on the row of the cursor.
pub struct Asked {
    what: What,
    /// It was drawn, so when it is closed now it is over.
    shown: bool,
    /// Its first line had the keyboard.
    begun: bool,
    title: String,
}

impl Asked {
    pub const KEYS: [(Key, What); 5] = [
        (Key::D, What::Plan),
        (Key::L, What::Length),
        (Key::P, What::Project),
        (Key::S, What::State),
        (Key::F2, What::Rename),
    ];

    pub fn new(what: What) -> Self {
        Self { what, shown: false, begun: false, title: String::new() }
    }
}

/// Draws the menu that a key asked for, once the rows are drawn.
pub fn asked_menu(ui: &Ui, shell: &mut Shell, picks: &mut Picks, view: &TaskView) {
    let Some(mut asked) = picks.asked.take() else { return };
    let Some(row) = picks.at.filter(|_| picks.cursor.is_some()) else { return };
    let place =
        Rect::from_min_max(pos2(row.min.x + 34.0, row.min.y), pos2(row.max.x, row.max.y.min(ui.max_rect().max.y)));
    let id = egui::Id::unique(("asked", asked.what as u8));
    let anchor = ui.interact(place, id, Sense::hover());
    let popup = Popup::menu(&anchor).get_id();
    if !asked.shown {
        ui.ctx().data_mut(|d| d.remove::<String>(popup.with("typed")));
        Popup::open_id(ui.ctx(), popup);
        let title = picks.cursor.as_ref().and_then(|id| shell.ws.tasks.get(id)).map(|t| t.title.clone());
        asked.title = title.unwrap_or_default();
    } else if !Popup::is_id_open(ui.ctx(), popup) {
        return;
    }
    asked.shown = true;
    let now = picks.common(shell);
    match asked.what {
        What::Plan => {
            let plan = match picks.targets().as_slice() {
                [one] => shell.ws.tasks.get(one).map(plan_of).unwrap_or_default(),
                _ => now.plan,
            };
            if let Some(plan) = plan_menu(&anchor, plan, shell.dates(true), shell.config.twelve_hour) {
                let ids = picks.targets();
                picks.plan(shell, view, &ids, &plan);
            }
        }
        What::Length => {
            if let Some(minutes) = length_menu(&anchor, now.minutes.flatten()) {
                picks.set_minutes(shell, minutes);
            }
        }
        What::Project => {
            let project = now.project.as_ref().map(Option::as_ref);
            let picked = menu(&anchor, 210.0, |ui| {
                // Many of them have a field over them, which has it then.
                if shell.ws.projects.items().iter().filter(|p| !p.archived).count() <= 8 {
                    begin(ui, &mut asked.begun);
                }
                project_items(ui, shell, project)
            });
            if let Some(project) = picked.flatten() {
                picks.put(shell, view, &Put::Project(project));
            }
        }
        What::State => {
            let picked = menu(&anchor, 170.0, |ui| {
                begin(ui, &mut asked.begun);
                state_items(ui, now.state)
            });
            if let Some(state) = picked.flatten() {
                picks.put(shell, view, &Put::State(state));
            }
        }
        What::Rename => {
            let title = &mut asked.title;
            let entered = popover(&anchor, 320.0, |ui| {
                let field = menu_field(ui, popup.with("typed"), "Title", title);
                let entered = submitted(ui, &field);
                if entered {
                    ui.close();
                }
                entered
            });
            if entered == Some(true) {
                picks.rename(shell, &asked.title);
            }
        }
    }
    picks.asked = Some(asked);
}

/// Gives the keyboard to the first line of a menu that a key opened.
fn begin(ui: &Ui, begun: &mut bool) {
    // A pass that only measures does not keep the keyboard.
    if !ui.is_sizing_pass() && !std::mem::replace(begun, true) {
        enter_menu(ui);
    }
}
