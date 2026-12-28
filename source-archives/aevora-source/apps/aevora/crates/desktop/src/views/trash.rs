use super::View;
use super::projects::since;
use super::search::long_list;
use crate::icons;
use crate::kit::{
    Answer, Btn, Column, IconBtn, Item, Table, Txt, above_empty, confirm, context, empty, list_bar, menu_line,
    menu_title, right, scroll,
};
use crate::parts::named;
use crate::route::icon_of;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::projects::Project;
use core_model::trash::{Entry, KEEP_DAYS};
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use egui::{Margin, Rect, Response, Sense, Ui, Vec2, vec2};
use jiff::Timestamp;
use std::collections::HashSet;

const ROW: f32 = 40.0;
const DAY: i64 = 86_400;
const EMPTY: &str = "Empty the trash";
const TIGHT: f32 = 560.0;

#[derive(Clone, Copy, PartialEq)]
enum By {
    Name,
    Kind,
    From,
    Deleted,
}

/// Deleted things, which can come back for some time.
pub struct TrashView {
    asking: Option<Question>,
    picked: HashSet<Id>,
    /// Where a range begins.
    anchor: Option<Id>,
    sort: (By, bool),
}

impl Default for TrashView {
    fn default() -> Self {
        Self { asking: None, picked: HashSet::new(), anchor: None, sort: (By::Deleted, false) }
    }
}

enum Question {
    Erase(Vec<Id>),
    Empty,
}

#[derive(Clone, Copy)]
enum Act {
    Restore,
    Erase,
    Pick,
}

impl View for TrashView {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let there: HashSet<&Id> = shell.ws.trash.entries().iter().map(|entry| &entry.id).collect();
        self.picked.retain(|id| there.contains(id));
        self.head(ui, shell);
        let count = shell.ws.trash.entries().len();
        if count == 0 {
            above_empty(ui);
            let text = format!("Deleted things wait here for {KEEP_DAYS} days.");
            empty(ui, "trash", "The trash is empty", &text, None);
        } else {
            self.table(ui, shell);
        }
        self.ask(shell);
    }

    fn leave(&mut self, _shell: &mut Shell) {
        *self = Self { sort: self.sort, ..Self::default() };
    }
}

impl TrashView {
    fn head(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let count = shell.ws.trash.entries().len();
        let tight = ui.available_width() < TIGHT;
        let words = if count > 0 { count.to_string() } else { String::new() };
        list_bar(ui, "Trash", &words, |ui| {
            if count == 0 {
                return;
            }
            if self.picked.is_empty() {
                let label = if tight { "Empty" } else { EMPTY };
                if Btn::danger(label).name(EMPTY).show(ui).clicked() {
                    self.asking = Some(Question::Empty);
                }
                return;
            }
            if IconBtn::new("close", "Clear the selection").show(ui).clicked() {
                self.picked.clear();
            }
            let ids = self.in_order(shell);
            let label = if tight { "Delete" } else { "Delete for good" };
            if Btn::danger(label).name("Delete the selected for good").show(ui).clicked() {
                self.asking = Some(Question::Erase(ids.clone()));
            }
            if Btn::secondary("Put back").name("Put the selected back").show(ui).clicked() {
                restore(shell, &ids);
            }
            Txt::detail(format!("{} selected", ids.len())).show(ui);
        });
    }

    fn in_order(&self, shell: &Shell) -> Vec<Id> {
        let entries = shell.ws.trash.entries().iter();
        entries.filter(|entry| self.picked.contains(&entry.id)).map(|entry| entry.id.clone()).collect()
    }

    /// The places of the entries in the order that the person chose.
    fn order(&self, shell: &Shell) -> Vec<usize> {
        let entries = shell.ws.trash.entries();
        let mut order: Vec<usize> = (0..entries.len()).collect();
        match self.sort.0 {
            By::Name => order.sort_by_cached_key(|i| entries[*i].title.to_lowercase()),
            By::Kind => order.sort_by_key(|i| entries[*i].kind.label()),
            By::From => order.sort_by_cached_key(|i| from(&entries[*i], shell).to_lowercase()),
            By::Deleted => order.sort_by_key(|i| entries[*i].deleted),
        }
        if !self.sort.1 {
            order.reverse();
        }
        if self.sort == (By::Deleted, false) {
            // What went together keeps its order.
            order = (0..entries.len()).collect();
        }
        order
    }

    fn table(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let tight = ui.available_width() < TIGHT;
        let mut shown = vec![(By::Name, Column::new("Name", "text", 0.0))];
        if !tight {
            shown.push((By::Kind, Column::new("Kind", "tag", 120.0)));
            shown.push((By::From, Column::new("From", "folder", 180.0)));
        }
        shown.push((By::Deleted, Column::new("Deleted", "clock", if tight { 130.0 } else { 210.0 })));
        let columns: Vec<Column> =
            shown.iter().map(|(by, column)| column.sorted((self.sort.0 == *by).then_some(self.sort.1))).collect();
        let table = Table::new("trash", &columns).row_height(ROW);
        let side = crate::kit::side(ui.available_width()) as i8;
        scroll(ui, "trash", |ui| {
            egui::Frame::new().inner_margin(Margin { left: side, right: side, top: 8, bottom: 40 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, head) in table.head(ui, None) {
                    let by = shown[i].0;
                    if head.clicked() {
                        self.sort = (by, if self.sort.0 == by { !self.sort.1 } else { by != By::Deleted });
                    }
                }
                let order = self.order(shell);
                let mut chosen = None;
                long_list(ui, order.len(), ROW, None, |ui, i| {
                    let entry = &shell.ws.trash.entries()[order[i]];
                    let (row, act) = self.line(ui, &table, &shown, entry, shell);
                    if let Some(act) = act {
                        chosen = Some((act, entry.id.clone(), row));
                    }
                    None::<()>
                });
                if let Some((act, id, row)) = chosen {
                    self.act(act, id, &row, &order, shell);
                }
            });
        });
    }

    fn act(&mut self, act: Act, id: Id, row: &Response, order: &[usize], shell: &mut Shell) {
        let meant = if self.picked.contains(&id) { self.in_order(shell) } else { vec![id.clone()] };
        match act {
            Act::Restore => restore(shell, &meant),
            Act::Erase => self.asking = Some(Question::Erase(meant)),
            Act::Pick => {
                let keys = row.ctx.input(|i| i.modifiers);
                let entries = shell.ws.trash.entries();
                let place = |id: &Id| order.iter().position(|i| entries[*i].id == *id);
                if let (true, Some(from), Some(to)) = (keys.shift, self.anchor.as_ref().and_then(place), place(&id)) {
                    let range = &order[from.min(to)..=from.max(to)];
                    self.picked.extend(range.iter().map(|i| entries[*i].id.clone()));
                    return;
                }
                let only = self.picked.len() == 1 && self.picked.contains(&id);
                if !keys.command {
                    self.picked.clear();
                }
                if only || !self.picked.insert(id.clone()) {
                    self.picked.remove(&id);
                }
                self.anchor = Some(id);
            }
        }
    }

    fn line(
        &self,
        ui: &mut Ui,
        table: &Table,
        shown: &[(By, Column)],
        entry: &Entry,
        shell: &Shell,
    ) -> (Response, Option<Act>) {
        let t = theme();
        let name = named(&entry.title);
        let picked = self.picked.contains(&entry.id);
        let mut act = None;
        let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW));
        let over = ui.rect_contains_pointer(place);
        let row = table.row(ui, entry.id.as_str(), name, picked, |ui, i| match shown[i].0 {
            By::Name => {
                ui.spacing_mut().item_spacing.x = 4.0;
                right(ui, |ui| {
                    // They are always there for the keyboard and for a screen reader.
                    if tool(ui, over, |ui| IconBtn::new("trash", "Delete for good").small().show(ui)) {
                        act = Some(Act::Erase);
                    }
                    if tool(ui, over, |ui| Btn::secondary("Put back").small().show(ui)) {
                        act = Some(Act::Restore);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 9.0;
                        let (sign, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                        icons::paint(ui.painter(), icon_of(entry.kind), sign.center(), 15.0, t.muted, false);
                        Txt::new(name).medium().one_line().show(ui);
                    });
                });
            }
            By::Kind => _ = Txt::new(entry.kind.label()).size(13.0).muted().one_line().show(ui),
            By::From => _ = Txt::new(from(entry, shell)).size(13.0).muted().one_line().show(ui),
            By::Deleted => {
                ui.spacing_mut().item_spacing.x = 10.0;
                let day = since(entry.deleted, shell);
                let left = Txt::detail(days_left(entry.deleted, shell.now));
                if shown.len() > 2 {
                    Txt::new(day).size(13.0).muted().one_line().even().show(ui);
                }
                left.show(ui);
            }
        });
        if row.clicked() {
            act = act.or(Some(Act::Pick));
        }
        context(&row, 190.0, |ui| {
            if picked && self.picked.len() > 1 {
                menu_title(ui, &format!("{} things", self.picked.len()));
            }
            if Item::new("Put back").icon("restore").show(ui) {
                act = Some(Act::Restore);
            }
            menu_line(ui);
            if Item::new("Delete for good").icon("trash").danger().show(ui) {
                act = Some(Act::Erase);
            }
        });
        (row, act)
    }

    fn ask(&mut self, shell: &mut Shell) {
        // The last thing may have come back while the question was open.
        if shell.ws.trash.entries().is_empty() {
            self.asking = None;
        }
        let answer = match &self.asking {
            None => return,
            Some(Question::Erase(ids)) => {
                let text = match ids.as_slice() {
                    [id] => format!("\"{}\" cannot be brought back after this.", name(shell, id)),
                    _ => format!("{} things cannot be brought back after this.", ids.len()),
                };
                let answer = confirm(&shell.ctx, "erase", "Delete for good?", &text, "Delete", true);
                if answer == Answer::Yes {
                    ids.iter().rev().for_each(|id| shell.ws.erase(id));
                    shell.ws.lasts("Deleting for good");
                }
                answer
            }
            Some(Question::Empty) => {
                let text = match shell.ws.trash.entries().len() {
                    1 => "One thing is in it. It cannot be brought back after this.".to_string(),
                    n => format!("{n} things are in it. They cannot be brought back after this."),
                };
                let answer = confirm(&shell.ctx, "empty the trash", "Empty the trash?", &text, "Empty it", true);
                if answer == Answer::Yes {
                    erase_all(shell);
                }
                answer
            }
        };
        if answer != Answer::Waiting {
            self.asking = None;
        }
    }
}

/// A button of a row that shows under the pointer and with the keyboard on it.
fn tool(ui: &mut Ui, over: bool, add: impl FnOnce(&mut Ui) -> Response) -> bool {
    ui.scope(|ui| {
        let focused = ui.memory(|m| m.focused()) == Some(ui.next_auto_id());
        if !over && !focused {
            ui.set_opacity(0.0);
        }
        add(ui).clicked()
    })
    .inner
}

/// The oldest go first: they are at the end, where taking one out is cheap.
fn erase_all(shell: &mut Shell) {
    let ids: Vec<Id> = shell.ws.trash.entries().iter().rev().map(|e| e.id.clone()).collect();
    ids.iter().for_each(|id| shell.ws.erase(id));
    shell.ws.lasts("Emptying the trash");
}

/// Projects come first, so that what was in them finds them again.
fn restore(shell: &mut Shell, ids: &[Id]) {
    let entries = shell.ws.trash.entries().iter().filter(|entry| ids.contains(&entry.id));
    let mut list: Vec<(Id, String, bool)> =
        entries.map(|e| (e.id.clone(), named(&e.title).to_string(), e.kind == RefKind::Project)).collect();
    list.sort_by_key(|(_, _, project)| !project);
    let mut back: Vec<(Ref, String)> = Vec::new();
    let ids: Vec<Id> = list.iter().map(|(id, ..)| id.clone()).collect();
    for (target, (_, name, _)) in shell.ws.restore_all(&ids).into_iter().zip(list) {
        match target {
            Some(target) => back.push((target, name)),
            None => {
                shell.toasts.error(format!("Could not put back \"{name}\". Its file is gone or its place is taken."))
            }
        }
    }
    match back.as_slice() {
        [] => {}
        [(target, name)] => shell.toasts.offer(format!("Put back \"{name}\""), "Open", Cmd::Open(target.clone())),
        many => shell.toasts.info(format!("Put back {} things", many.len())),
    }
}

fn name(shell: &Shell, id: &Id) -> String {
    let entry = shell.ws.trash.entries().iter().find(|entry| entry.id == *id);
    entry.map_or("Untitled", |entry| named(&entry.title)).into()
}

/// The place that a thing goes back to.
fn from(entry: &Entry, shell: &Shell) -> String {
    let project = entry.record.as_ref().and_then(|record| record.get("project")).and_then(|id| id.as_str());
    let project = project.and_then(|id| shell.ws.projects.items().iter().find(|p: &&Project| p.id.as_str() == id));
    let inside =
        entry.from.as_deref().and_then(|path| path.replace('\\', "/").rsplit_once('/').map(|p| p.0.to_string()));
    let folder = inside.and_then(|path| path.split_once('/').map(|p| p.1.replace('/', " / ")));
    let shelf = match entry.kind {
        RefKind::Note => "Notes",
        RefKind::Document => "Documents",
        RefKind::Task => "Inbox",
        RefKind::Event => "Calendar",
        RefKind::Project => "Projects",
        RefKind::Canvas => "Canvases",
    };
    match (project, folder, entry.kind) {
        (Some(project), ..) => named(&project.name).into(),
        (None, Some(folder), RefKind::Note | RefKind::Document) => format!("{shelf} / {folder}"),
        _ => shelf.into(),
    }
}

fn days_left(deleted: Timestamp, now: Timestamp) -> String {
    let left = deleted.as_second() + KEEP_DAYS * DAY - now.as_second();
    match (left + DAY - 1).div_euclid(DAY) {
        ..=1 => "Last day".into(),
        n => format!("{} days left", n.min(KEEP_DAYS)),
    }
}

#[cfg(test)]
mod tests {
    use super::{DAY, days_left};
    use crate::App;
    use crate::route::Route;
    use crate::shell::Cmd;
    use crate::testing::{app, app_with, open, shot};
    use core_model::canvas::Info;
    use core_model::config::{Config, ThemeChoice};
    use core_model::pages::Shelf;
    use core_model::projects::{Project, Tint};
    use core_model::tasks::{Task, TaskView};
    use core_model::{Ref, RefKind, Workspace, trash};
    use eframe::egui::accesskit::Role;
    use eframe::egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use jiff::Timestamp;

    /// Deletes a note, then a task, then a canvas.
    fn three(ws: &mut Workspace) {
        let note = ws.pages.create(Shelf::Notes, "", "Compost", "Leaves and grass.\n");
        let task = ws.put("Add", Task::new("Peel the potatoes"));
        let canvas = ws.boards.create(Info::new("Garden map"));
        for (kind, id) in [(RefKind::Note, note), (RefKind::Task, task), (RefKind::Canvas, canvas)] {
            ws.remove(&[Ref::new(kind, id)]);
        }
    }

    fn at_trash(name: &str, size: [f32; 2], config: Config) -> Harness<'static, App> {
        let mut harness = app_with(name, size, config, three);
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        harness
    }

    fn rows(harness: &Harness<'static, App>) -> Vec<String> {
        let rows = harness.query_all_by_role(Role::Row).filter_map(|row| row.accesskit_node().label());
        rows.filter(|label| ["Compost", "Peel the potatoes", "Garden map"].contains(&label.as_str())).collect()
    }

    fn click(harness: &mut Harness<'static, App>, label: &str, at: usize) {
        harness.query_all_by_label(label).nth(at).unwrap().click();
        harness.run_steps(4);
    }

    #[test]
    fn deleted_things_are_listed_with_the_newest_first() {
        let mut harness = at_trash("trash-list", [1180.0, 760.0], Config::default());
        assert_eq!(rows(&harness), ["Garden map", "Peel the potatoes", "Compost"]);
        assert_eq!(harness.query_all_by_label("30 days left").count(), 3);
        shot(&mut harness, "trash-dark");
    }

    #[test]
    fn a_restored_thing_is_back_and_can_be_opened_at_once() {
        let mut harness = at_trash("trash-restore", [1180.0, 760.0], Config::default());
        click(&mut harness, "Put back", 2);
        assert_eq!(rows(&harness), ["Garden map", "Peel the potatoes"]);
        shot(&mut harness, "trash-restored");
        click(&mut harness, "Open", 0);
        let shell = &harness.state().shell;
        let Route::Page(id) = &shell.route else { panic!("{:?}", shell.route) };
        assert_eq!(shell.ws.pages.get(id).unwrap().title, "Compost");
    }

    #[test]
    fn a_task_and_a_canvas_come_back_too() {
        let mut harness = at_trash("trash-kinds", [1180.0, 760.0], Config::default());
        click(&mut harness, "Put back", 0);
        click(&mut harness, "Put back", 0);
        let ws = &harness.state().shell.ws;
        assert_eq!(ws.boards.list().len(), 1);
        assert_eq!(ws.tasks.items().len(), 1);
        assert_eq!(rows(&harness), ["Compost"]);
    }

    #[test]
    fn one_thing_is_erased_only_after_a_yes() {
        let mut harness = at_trash("trash-erase", [1180.0, 760.0], Config::default());
        click(&mut harness, "Delete for good", 1);
        shot(&mut harness, "trash-ask");
        click(&mut harness, "Cancel", 0);
        assert_eq!(rows(&harness).len(), 3);
        click(&mut harness, "Delete for good", 1);
        harness.key_press(Key::Escape);
        harness.run_steps(4);
        assert_eq!(rows(&harness).len(), 3);
        click(&mut harness, "Delete for good", 1);
        click(&mut harness, "Delete", 0);
        assert_eq!(rows(&harness), ["Garden map", "Compost"]);
        assert!(harness.state().shell.ws.tasks.items().is_empty());
    }

    #[test]
    fn the_whole_trash_is_emptied_after_a_yes_and_stays_empty() {
        let dir = core_model::fsx::scratch("trash-empty");
        let mut harness = open(&dir, [1180.0, 760.0], Config::default(), three);
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        click(&mut harness, "Empty the trash", 0);
        click(&mut harness, "Empty it", 0);
        assert!(rows(&harness).is_empty());
        harness.get_by_label("The trash is empty");
        shot(&mut harness, "trash-empty");
        drop(harness);
        let harness = open(&dir, [1180.0, 760.0], Config::default(), |_| {});
        assert!(harness.state().shell.ws.trash.entries().is_empty());
    }

    #[test]
    fn undo_does_not_claim_to_bring_back_what_was_erased() {
        let mut harness = at_trash("trash-undo", [1180.0, 760.0], Config::default());
        let step = harness.state().shell.ws.last_step();
        click(&mut harness, "Empty the trash", 0);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.state().shell.ws.trash.entries().len(), 3, "the question is answered first");
        click(&mut harness, "Empty it", 0);
        harness.state_mut().shell.run(Cmd::TakeBack(step));
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(3);
        let shell = &harness.state().shell;
        let said = ["That cannot be taken back any more.", "Emptying the trash cannot be undone."];
        assert_eq!(shell.toasts.texts(), said);
        assert!(crate::welcome::is_empty(&shell.ws));
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(3);
        assert_eq!(harness.state().shell.toasts.texts().last(), Some(&"There is nothing to undo."));
    }

    #[test]
    fn a_project_is_put_back_in_its_place() {
        let mut harness = app_with("trash-project-place", [1180.0, 760.0], Config::default(), |ws| {
            for name in ["Attic", "Bakery", "Cellar"] {
                ws.put("Add", Project::new(name, Tint::Blue));
            }
        });
        harness.run();
        let bakery = harness.state().shell.ws.projects.items()[1].id.clone();
        harness.state_mut().shell.run(Cmd::Delete(vec![Ref::new(RefKind::Project, bakery)]));
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        click(&mut harness, "Put back", 0);
        let names: Vec<_> = harness.state().shell.ws.projects.items().iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, ["Attic", "Bakery", "Cellar"]);
    }

    #[test]
    fn undo_after_putting_back_moves_the_same_thing_to_the_trash() {
        let mut harness = app_with("trash-undo-back", [1180.0, 760.0], Config::default(), |ws| {
            three(ws);
            ws.put("Add task", Task::new("Learn to knit"));
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        let undo = |harness: &mut Harness<'static, App>, modifiers: Modifiers| {
            harness.key_press_modifiers(modifiers, Key::Z);
            harness.run_steps(4);
        };
        for (at, name) in [(0, "Garden map"), (1, "Peel the potatoes"), (2, "Compost")] {
            click(&mut harness, "Put back", at);
            assert_eq!(rows(&harness).len(), 2);
            undo(&mut harness, Modifiers::COMMAND);
            let said = format!("Undone: Put back {name}");
            assert_eq!(harness.state().shell.toasts.texts().last(), Some(&said.as_str()));
            assert_eq!(harness.state().shell.ws.tasks.items().len(), 1, "the older task stays");
            assert_eq!(rows(&harness).len(), 3);
            undo(&mut harness, Modifiers::COMMAND | Modifiers::SHIFT);
            assert_eq!(rows(&harness).len(), 2);
            undo(&mut harness, Modifiers::COMMAND);
            // It was deleted last now, so it is the first one again.
            assert_eq!(rows(&harness)[0], name);
        }
        undo(&mut harness, Modifiers::COMMAND);
        let texts = harness.state().shell.toasts.texts();
        assert_eq!(texts.last(), Some(&r#"Undone: Add task "Learn to knit""#));
    }

    #[test]
    fn a_task_from_a_project_that_is_gone_comes_back_to_the_inbox() {
        let mut harness = app_with("trash-project", [1180.0, 760.0], Config::default(), |ws| {
            let project = ws.put("Add", Project::new("House", Tint::Blue));
            let task = ws.put("Add", Task { project: Some(project.clone()), ..Task::new("Paint") });
            ws.remove(&[Ref::new(RefKind::Task, task)]);
            ws.remove(&[Ref::new(RefKind::Project, project)]);
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        click(&mut harness, "Put back", 1);
        let shell = &harness.state().shell;
        assert_eq!(TaskView::Inbox.select(shell.ws.tasks.items(), shell.today).len(), 1);
    }

    #[test]
    fn the_days_that_are_left_count_down_to_the_last() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let ago = |days: i64| Timestamp::from_second(now.as_second() - days * DAY - 60).unwrap();
        assert_eq!(days_left(now, now), "30 days left");
        assert_eq!(days_left(ago(0), now), "30 days left");
        assert_eq!(days_left(ago(1), now), "29 days left");
        assert_eq!(days_left(ago(28), now), "2 days left");
        assert_eq!(days_left(ago(29), now), "Last day");
        assert_eq!(days_left(ago(trash::KEEP_DAYS + 4), now), "Last day");
        assert_eq!(days_left(now, ago(1)), "30 days left", "a clock that was set back");
    }

    #[test]
    fn several_things_are_picked_and_put_back_together() {
        let mut harness = at_trash("trash-several", [1180.0, 760.0], Config::default());
        let pick = |harness: &mut Harness<'static, App>, label: &str| {
            harness.get_by_role_and_label(Role::Row, label).click_modifiers(Modifiers::COMMAND);
            harness.run_steps(3);
        };
        pick(&mut harness, "Garden map");
        pick(&mut harness, "Compost");
        harness.get_by_label("2 selected");
        shot(&mut harness, "trash-picked");
        click(&mut harness, "Put the selected back", 0);
        assert_eq!(rows(&harness), ["Peel the potatoes"]);
        assert_eq!(harness.state().shell.toasts.texts(), ["Put back 2 things"]);
        pick(&mut harness, "Peel the potatoes");
        click(&mut harness, "Delete the selected for good", 0);
        click(&mut harness, "Delete", 0);
        harness.get_by_label("The trash is empty");
    }

    #[test]
    fn the_columns_sort_and_say_where_things_were() {
        let mut harness = app_with("trash-from", [1180.0, 760.0], Config::default(), |ws| {
            let project = ws.put("Add", Project::new("House", Tint::Blue));
            let task = ws.put("Add", Task { project: Some(project), ..Task::new("Peel the potatoes") });
            let note = ws.pages.create(Shelf::Notes, "", "Compost", "Leaves.\n");
            ws.remove(&[Ref::new(RefKind::Task, task)]);
            ws.remove(&[Ref::new(RefKind::Note, note)]);
        });
        harness.run();
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(4);
        assert!(harness.query_all_by_label("House").any(|n| n.rect().min.x > 600.0));
        harness.get_by_role_and_label(Role::Button, "Name").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness), ["Compost", "Peel the potatoes"]);
        harness.get_by_role_and_label(Role::Button, "Name, sorted up").click();
        harness.run_steps(3);
        assert_eq!(rows(&harness), ["Peel the potatoes", "Compost"]);
    }

    #[test]
    fn it_looks_right_in_every_size() {
        let mut harness = app("trash-none");
        harness.state_mut().shell.run(Cmd::Go(Route::Trash));
        harness.run_steps(3);
        assert!(harness.query_by_label("Empty the trash").is_none());
        let words = harness.get_by_label("The trash is empty").rect();
        let title = |r: eframe::egui::Rect| r.max.y < words.min.y;
        assert!(harness.query_all_by_label("Trash").any(|n| title(n.rect())), "the page keeps its title");
        shot(&mut harness, "trash-none");
        let light = Config { theme: ThemeChoice::Light, ..Config::default() };
        shot(&mut at_trash("trash-light", [1180.0, 760.0], light), "trash-light");
        shot(&mut at_trash("trash-narrow", [480.0, 700.0], Config::default()), "trash-narrow");
        let zoomed = Config { zoom: 1.5, ..Config::default() };
        shot(&mut at_trash("trash-zoom", [1600.0, 900.0], zoomed.clone()), "trash-zoom");
        let mut harness = at_trash("trash-tight", [480.0, 700.0], zoomed);
        shot(&mut harness, "trash-tight");
        let title = harness.get_by_role_and_label(Role::Label, "Trash").rect();
        assert!(title.max.x < harness.get_by_label("Empty the trash").rect().min.x);
    }
}
