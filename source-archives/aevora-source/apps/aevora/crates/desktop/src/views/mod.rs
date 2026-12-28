pub mod agents;
pub mod calendar;
mod canvas;
#[cfg(test)]
pub mod cases;
mod details;
mod event_details;
mod home;
mod pages;
mod projects;
mod search;
mod settings;
mod tasks;
mod trash;

pub use pages::{KeptSteps, long_day};
pub use settings::rescanned;

use crate::commands::keys_for;
use crate::fonts::REGULAR;
use crate::kit::{Btn, IconBtn, Txt, focus_ring};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use eframe::egui;
use egui::{Response, Ui};

/// One part of the app. A view keeps only what is about showing things; the
/// things themselves live in the workspace.
pub trait View {
    /// The bar over the page, from left to right: a title, then tools.
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        title(ui, shell.section().label());
    }

    /// Whether `show` gets the whole sheet and draws its bar itself, as the
    /// lists do with `kit::list_bar`.
    fn draws_bar(&self) -> bool {
        false
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell);

    /// F6 brings the keyboard to the page. Returns false when the first
    /// control should have it.
    fn come_in(&mut self, _shell: &Shell, _back: bool) -> bool {
        false
    }

    /// Whether `inspector` has something to show now.
    fn has_inspector(&self, _shell: &Shell) -> bool {
        false
    }

    /// The words in the bar over `inspector`.
    fn inspector_bar(&mut self, ui: &mut Ui, _shell: &mut Shell) {
        Txt::control("Details").show(ui);
    }

    fn inspector(&mut self, _ui: &mut Ui, _shell: &mut Shell) {}

    /// Takes undo or redo when the view keeps its own history.
    fn undo(&mut self, _shell: &mut Shell, _redo: bool) -> bool {
        false
    }

    /// The person wants everything saved now. Hands over what is being typed.
    fn store(&mut self, _shell: &mut Shell) {}

    /// The person is going somewhere else or closing the app. Finish edits.
    fn leave(&mut self, _shell: &mut Shell) {}
}

/// Where a task or an event is, for the bar over its details.
pub fn details_title(shell: &Shell, target: &core_model::Ref) -> String {
    let list = details::Details::title(target);
    let project = match target.kind {
        core_model::RefKind::Event => shell.ws.events.get(&target.id).and_then(|event| event.project.clone()),
        _ => shell.ws.tasks.get(&target.id).and_then(|task| task.project.clone()),
    };
    match shell.ws.project(project.as_ref()) {
        Some(project) => format!("{list} / {}", crate::parts::named(&project.name)),
        None => list.into(),
    }
}

/// The button in the bar for what a view is mainly for. When its words do not
/// leave `beside` for the rest of the bar, or on a narrow sheet, it is a plus.
pub fn main_action(ui: &mut Ui, label: &str, beside: f32) -> Response {
    let button = Btn::primary(label).icon("plus");
    let narrow = ui.ctx().content_rect().width() < crate::kit::NARROW;
    if !narrow && button.width(ui) + beside <= ui.available_width() {
        button.show(ui)
    } else {
        IconBtn::new("plus", label).primary().show(ui)
    }
}

/// The button that opens what a page or a canvas says about itself.
fn inspector_button(ui: &mut Ui, shell: &mut Shell) {
    let on = shell.inspector && shell.peek.is_none();
    let keys = keys_for(&Cmd::ToggleInspector);
    if IconBtn::new("inspector", "Inspector").keys(keys).on(on).show(ui).clicked() {
        shell.run(Cmd::ToggleInspector);
    }
}

/// The name of a page in the bar.
pub fn title(ui: &mut Ui, text: &str) {
    Txt::control(text).size(14.0).show(ui);
}

/// Where a page is, such as "Notes / Bed layout". The last part is the page
/// itself. Returns the parent that was clicked.
pub fn path(ui: &mut Ui, parts: &[&str]) -> Option<usize> {
    let mut clicked = None;
    let (last, parents) = parts.split_last()?;
    ui.spacing_mut().item_spacing.x = 6.0;
    for (i, part) in parents.iter().enumerate() {
        let room = ui.available_width();
        let galley = Txt::control(*part).muted().galley(ui, 160.0);
        if galley.size().x + 90.0 > room {
            continue;
        }
        let (rect, response) = ui.allocate_exact_size(galley.size() + egui::vec2(4.0, 4.0), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, *part));
        let ink = if response.hovered() { theme().text } else { theme().muted };
        ui.painter().galley_with_override_text_color(rect.min + egui::vec2(2.0, 2.0), galley, ink);
        focus_ring(ui, &response, rect, 6);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
        Txt::control("/").weight(REGULAR).faint().show(ui);
    }
    Txt::control(*last).show(ui);
    clicked
}

#[derive(Default)]
pub struct Views {
    home: home::Home,
    calendar: calendar::Calendar,
    tasks: tasks::Tasks,
    shelf: pages::ShelfView,
    page: pages::PageView,
    journal: pages::JournalView,
    canvases: canvas::Gallery,
    canvas: canvas::CanvasView,
    projects: projects::Projects,
    project: projects::ProjectView,
    pub search: search::Search,
    trash: trash::TrashView,
    agents: agents::AgentsView,
    settings: settings::Settings,
    pub details: details::Details,
}

impl Views {
    pub fn at(&mut self, route: &Route) -> &mut dyn View {
        match route {
            Route::Home(_) => &mut self.home,
            Route::Journal(_) => &mut self.journal,
            Route::Calendar => &mut self.calendar,
            Route::Tasks(_) => &mut self.tasks,
            Route::Shelf(..) => &mut self.shelf,
            Route::Page(_) => &mut self.page,
            Route::Canvases => &mut self.canvases,
            Route::Canvas(_) => &mut self.canvas,
            Route::Projects => &mut self.projects,
            Route::Project(..) => &mut self.project,
            Route::Search => &mut self.search,
            Route::Trash => &mut self.trash,
            Route::Agents(_) => &mut self.agents,
            Route::Settings(_) => &mut self.settings,
        }
    }
}
