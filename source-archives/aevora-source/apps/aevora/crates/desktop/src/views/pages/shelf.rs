use super::columns::{Look, set_views, views};
use super::common::{crumb, crumb_room, crumb_width, folders, forget_folders, shelf_name, slash};
use super::folders::{self, Naming, parent_of};
use super::page::dropped;
use super::table::{Go, Table};
use crate::icons;
use crate::kit::{
    Btn, Dialog, Field, IconBtn, Item, Txt, context, focus, list_bar, menu, menu_line, right, submitted,
    tab_words_with, view_bar,
};
use crate::route::{Place, Route};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::{View, main_action};
use core_model::import;
use core_model::pages::Shelf;
use eframe::egui;
use egui::{Key, Modifiers, Order, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;

/// The room for the search and the menu beside the button of the bar.
const TOOLS: f32 = 84.0;

/// Notes or documents, all of them.
pub struct ShelfView {
    notes: Table,
    documents: Table,
    saving: Option<Saving>,
}

/// The name that is asked for a saved view.
struct Saving {
    /// The view that gets another name. None makes a new one.
    of: Option<String>,
    name: String,
    fresh: bool,
}

impl Default for ShelfView {
    fn default() -> Self {
        let table = |shelf| Table::scoped(shelf, None);
        Self { notes: table(Shelf::Notes), documents: table(Shelf::Documents), saving: None }
    }
}

/// The folder that is open, or the nearest one over it that still is there.
fn current_folder(shell: &Shell, shelf: Shelf) -> String {
    let mut folder = match &shell.route {
        Route::Shelf(of, Place::Folder(folder)) if *of == shelf => folder.as_str(),
        _ => return String::new(),
    };
    let all = folders(shell, shelf);
    while !folder.is_empty() && !all.iter().any(|f| f == folder) {
        folder = parent_of(folder);
    }
    folder.to_string()
}

fn new_page(shell: &mut Shell, table: &Table, shelf: Shelf) {
    let folder = current_folder(shell, shelf);
    let id = shell.ws.pages.create(shelf, &folder, "", "");
    table.fit(shell, &id);
    shell.fresh = Some(id.clone());
    shell.run(Cmd::Go(Route::Page(id)));
}

/// Copies files that were dropped on the window into the workspace.
fn take_in(shell: &mut Shell, shelf: Shelf, folder: &str, paths: &[PathBuf]) {
    let (mut count, mut skipped) = (0, 0);
    for path in paths {
        let report = match import::markdown(&mut shell.ws, path, shelf) {
            Ok(report) => report,
            Err(problem) => {
                shell.toasts.error(problem);
                continue;
            }
        };
        count += report.added.len();
        skipped += report.skipped.len();
        if folder.is_empty() {
            continue;
        }
        let made = report.added.iter().filter_map(|r| shell.ws.pages.get(&r.id)).map(|p| p.folder.clone());
        let mut tops: Vec<String> = made.map(|f| f.split('/').next().unwrap_or("").to_string()).collect();
        tops.sort_unstable();
        tops.dedup();
        for top in tops.iter().filter(|top| !top.is_empty()) {
            let to = folders::free_name(shell, shelf, folder, top);
            if let Err(problem) = folders::rename(shell, shelf, top, &to) {
                shell.toasts.error(problem);
            }
        }
        for page in &report.added {
            if shell.ws.pages.get(&page.id).is_some_and(|p| p.folder.is_empty()) {
                shell.ws.pages.move_to(&page.id, shelf, folder, &shell.ws.writer);
            }
        }
    }
    if count > 0 {
        let s = if count == 1 { "" } else { "s" };
        let left = if skipped > 0 { format!(" {skipped} files could not be read.") } else { String::new() };
        shell.toasts.info(format!("Imported {count} page{s}.{left}"));
    }
}

impl ShelfView {
    fn table(&mut self, shelf: Shelf) -> &mut Table {
        if shelf == Shelf::Notes { &mut self.notes } else { &mut self.documents }
    }

    fn draw_bar(&mut self, ui: &mut Ui, shell: &mut Shell, shelf: Shelf) {
        let folder = current_folder(shell, shelf);
        let mut saving = None;
        let table = self.table(shelf);
        let mut make = false;
        let mut tools = |ui: &mut Ui, shell: &mut Shell, table: &mut Table| {
            let beside = TOOLS + if folder.is_empty() { 150.0 } else { 120.0 };
            make = main_action(ui, table.new_label(), beside).clicked();
            let more = IconBtn::new("more", "More").show(ui);
            menu(&more, 210.0, |ui| {
                if Item::new("New folder").icon("folder-add").show(ui) {
                    table.naming = Some(Naming::new_in(shelf, &folder));
                }
                let label = if shelf == Shelf::Notes { "Import notes" } else { "Import documents" };
                if Item::new(label).icon("import").show(ui) {
                    shell.run(Cmd::ImportNotes(shelf));
                }
                menu_line(ui);
                table.columns_menu(ui, shell);
                if let Some(name) = table.view.clone() {
                    menu_line(ui);
                    saving = view_items(ui, shell, shelf, &name);
                }
            });
            table.finder(ui, ui.available_width() - 130.0);
        };
        if folder.is_empty() {
            let count = table.count();
            let count = if count > 0 { count.to_string() } else { String::new() };
            list_bar(ui, shelf_name(shelf), &count, |ui| tools(ui, shell, table));
        } else {
            let mut drawn = None;
            view_bar(ui, |ui| drawn = Some(ui.available_rect_before_wrap()), |ui| tools(ui, shell, table));
            if let Some(room) = drawn {
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("trail").max_rect(room).layout(layout));
                trail(&mut ui, shell, shelf, table);
            }
        }
        if make {
            new_page(shell, table, shelf);
        }
        if saving.is_some() {
            self.saving = saving;
        }
    }

    /// Asks for the name of a view and keeps it.
    fn ask_name(&mut self, shell: &mut Shell, shelf: Shelf) {
        let Some(saving) = &mut self.saving else { return };
        let ctx = shell.ctx.clone();
        let (mut accepted, mut cancelled) = (false, false);
        let title = if saving.of.is_some() { "Rename this view" } else { "Save this view" };
        let open = Dialog::new("view name", title).width(360.0).show(&ctx, |ui| {
            if saving.of.is_none() {
                Txt::new("The filters, the order and the columns are kept under a name.").muted().show(ui);
                ui.add_space(12.0);
            }
            let field = Field::new("view name", "Name");
            let id = field.id();
            let response = field.show(ui, &mut saving.name);
            if std::mem::take(&mut saving.fresh) {
                focus(ui.ctx(), id, &saving.name);
            }
            accepted = submitted(ui, &response);
            ui.add_space(18.0);
            ui.allocate_ui(vec2(ui.available_width(), 30.0), |ui| {
                right(ui, |ui| {
                    accepted |= Btn::primary("Save").enabled(!saving.name.trim().is_empty()).show(ui).clicked();
                    cancelled = Btn::secondary("Cancel").show(ui).clicked();
                });
            });
        });
        let name = saving.name.trim().to_string();
        if accepted && !name.is_empty() {
            let of = saving.of.clone();
            let table = self.table(shelf);
            let mut all = views(&shell.ws, table.name());
            let is_taken = |name: &str| all.iter().any(|view| view.0 == name && Some(name) != of.as_deref());
            let mut free = name.clone();
            let mut n = 2;
            while is_taken(&free) {
                free = format!("{name} {n}");
                n += 1;
            }
            match all.iter_mut().find(|view| Some(&view.0) == of.as_ref()) {
                Some(view) => view.0.clone_from(&free),
                None => {
                    let look = table.look(shell);
                    all.push((free.clone(), look.clone()));
                    // The filters stand in the new view now.
                    table.set_look(shell, Look { keep: Default::default(), ..look });
                }
            }
            set_views(&mut shell.ws, table.name(), &all);
            shell.run(Cmd::Go(Route::Shelf(shelf, Place::View(free))));
            self.saving = None;
        } else if cancelled || !open {
            self.saving = None;
        }
    }
}

impl View for ShelfView {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Shelf(shelf, place) = shell.route.clone() else { return };
        ui.spacing_mut().item_spacing.y = 0.0;
        let files = dropped(ui);
        if !files.is_empty() {
            let folder = current_folder(shell, shelf);
            take_in(shell, shelf, &folder, &files);
        }
        let folder = current_folder(shell, shelf);
        let is_saved = |name: &String| views(&shell.ws, self.table(shelf).name()).iter().any(|view| view.0 == *name);
        let view = if let Place::View(name) = &place { Some(name.clone()).filter(is_saved) } else { None };
        let table = self.table(shelf);
        table.go(folder.clone(), place == Place::Pinned, view.clone());
        if ui.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            forget_folders(shell, shelf);
            table.forget();
        }
        table.keys(ui, shell);
        table.refresh(shell, false);
        if table.is_free(ui) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::N)) {
            new_page(shell, table, shelf);
        }
        self.draw_bar(ui, shell, shelf);
        let body = ui.available_rect_before_wrap();
        let mut saving = None;
        let table = self.table(shelf);
        let left = |ui: &mut Ui, shell: &mut Shell| {
            if folder.is_empty() {
                let now = view.map_or(if place == Place::Pinned { Place::Pinned } else { Place::All }, Place::View);
                saving = tabs(ui, shell, shelf, &now);
            } else {
                Txt::detail(match table_count(shell, shelf, &folder) {
                    1 => "1 page".into(),
                    n => format!("{n} pages"),
                })
                .show(ui);
            }
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        match table.show_with(&mut child, shell, left) {
            Some(Go::Folder(folder)) => shell.run(Cmd::Go(Route::Shelf(shelf, Place::folder(folder)))),
            Some(Go::New) => new_page(shell, table, shelf),
            None => {}
        }
        drop_hint(ui, body, "Drop to import");
        if let Some(naming) = &mut table.naming {
            let of = naming.of.clone();
            let (done, folder) = naming.show(shell);
            if done {
                table.naming = None;
            }
            if let Some(folder) = folder {
                table.forget();
                // The folder that is shown keeps being shown under its new name.
                if of.is_some_and(|of| shell.route == Route::Shelf(shelf, Place::Folder(of))) {
                    shell.route = Route::Shelf(shelf, Place::folder(folder));
                }
            }
        }
        if saving.is_some() {
            self.saving = saving;
        }
        self.ask_name(shell, shelf);
    }

    fn leave(&mut self, shell: &mut Shell) {
        if let Route::Shelf(shelf, _) = shell.route {
            self.table(shelf).leave();
        }
        self.saving = None;
    }
}

fn table_count(shell: &Shell, shelf: Shelf, folder: &str) -> usize {
    shell.ws.pages.iter().filter(|p| p.shelf == shelf && folders::is_in(&p.folder, folder)).count()
}

fn key_of(shelf: Shelf) -> &'static str {
    if shelf == Shelf::Notes { "notes" } else { "documents" }
}

/// What can be done with a saved view. Returns the view that gets a new name.
fn view_items(ui: &mut Ui, shell: &mut Shell, shelf: Shelf, name: &str) -> Option<Saving> {
    let rename = Item::new("Rename this view").icon("edit").show(ui);
    if Item::new("Remove this view").icon("trash").danger().show(ui) {
        let mut all = views(&shell.ws, key_of(shelf));
        all.retain(|view| view.0 != name);
        set_views(&mut shell.ws, key_of(shelf), &all);
        if shell.route == Route::Shelf(shelf, Place::View(name.into())) {
            shell.run(Cmd::Go(Route::Shelf(shelf, Place::All)));
        }
    }
    rename.then(|| Saving { of: Some(name.into()), name: name.into(), fresh: true })
}

/// All, Pinned and the saved views. Returns the view that is to get a name.
fn tabs(ui: &mut Ui, shell: &mut Shell, shelf: Shelf, now: &Place) -> Option<Saving> {
    let name = key_of(shelf);
    let mut places = vec![(Place::All, "All".to_string()), (Place::Pinned, "Pinned".to_string())];
    places.extend(views(&shell.ws, name).into_iter().map(|(name, _)| (Place::View(name.clone()), name)));
    let words: Vec<(Place, &str)> = places.iter().map(|(place, name)| (place.clone(), name.as_str())).collect();
    let needed: f32 = words.iter().map(|(_, name)| Txt::control(*name).galley(ui, 200.0).size().x + 22.0).sum();
    let mut place = now.clone();
    let mut save = false;
    let mut saving = None;
    if needed + 36.0 <= ui.available_width() {
        tab_words_with(ui, &mut place, &words, |place, word| {
            if let Place::View(name) = place {
                let renamed = context(word, 210.0, |ui| view_items(ui, shell, shelf, name));
                saving = saving.take().or(renamed.flatten());
            }
        });
        ui.add_space(4.0);
        save = IconBtn::new("plus", "Save this view").small().show(ui).clicked();
    } else {
        let label = words.iter().find(|word| word.0 == *now).map_or("All", |word| word.1);
        let shown = Btn::plain(label).name(&format!("View, {label}")).show(ui);
        menu(&shown, 200.0, |ui| {
            for (to, name) in &words {
                if Item::new(name).checked(to == now).show(ui) {
                    place = to.clone();
                }
            }
            menu_line(ui);
            save = Item::new("Save this view").icon("plus").show(ui);
        });
    }
    if place != *now {
        shell.run(Cmd::Go(Route::Shelf(shelf, place)));
    }
    if save { Some(Saving { of: None, name: String::new(), fresh: true }) } else { saving }
}

/// Where the open folder is. Each part of it takes pages that are dropped on it.
fn trail(ui: &mut Ui, shell: &mut Shell, shelf: Shelf, table: &mut Table) {
    let folder = current_folder(shell, shelf);
    ui.spacing_mut().item_spacing.x = 0.0;
    let mut names = vec![shelf_name(shelf)];
    names.extend(folder.split('/'));
    let here = names.pop().unwrap_or_default();
    let needed: f32 = names.iter().map(|name| crumb_width(ui, name) + 12.0).sum();
    let roomy = needed + crumb_width(ui, here) * 1.1 <= ui.available_width();
    let mut chosen = None;
    for (i, name) in names.iter().enumerate().skip(if roomy { 0 } else { names.len() - 1 }) {
        let path = names[1..=i].join("/");
        let room = if roomy { f32::INFINITY } else { crumb_room(ui, here) };
        let shown = crumb(ui, name, room);
        table.take_drop(ui, shell, shelf, &path, shown.rect);
        if shown.clicked() {
            chosen = Some(path);
        }
        slash(ui);
    }
    Txt::control(here).show(ui);
    if let Some(folder) = chosen {
        shell.run(Cmd::Go(Route::Shelf(shelf, Place::folder(folder))));
    }
}

/// Shows that files over the window can be dropped here.
pub(super) fn drop_hint(ui: &Ui, body: Rect, label: &str) {
    if ui.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let t = theme();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Foreground, egui::Id::unique("drop hint")));
    painter.rect_filled(body.shrink(6.0), 12, t.canvas.gamma_multiply(0.72));
    painter.rect_stroke(body.shrink(6.0), 12, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    let galley = Txt::new(label).size(14.0).medium().one_line().galley(ui, body.width());
    let at = body.center() - galley.size() / 2.0;
    icons::paint(&painter, "import", pos2(body.center().x, at.y - 18.0), 20.0, t.accent, false);
    painter.galley(at, galley, t.text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::testing;
    use core_model::config::Config;
    use core_model::fsx;
    use core_model::projects::{Project, Tint};
    use egui::Event;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    type App_ = Harness<'static, App>;

    #[test]
    fn a_folder_of_notes_is_opened_from_the_list() {
        let notes = [("Garden", "Beds", "x"), ("Garden/Old", "Hedge", "y"), ("", "Bread", "z")];
        let mut h = with("shelf-chips", Shelf::Notes, &notes);
        let names = ["Beds", "Hedge", "Bread"];
        assert_eq!(rows(&h, &names).len(), 3);
        press_row(&mut h, "Garden");
        assert_eq!(rows(&h, &names), ["Hedge", "Beds"]);
        click(&mut h, "New note");
        let Route::Page(id) = h.state().shell.route.clone() else { panic!("the page is not open") };
        assert_eq!(h.state().shell.ws.pages.get(&id).unwrap().folder, "Garden");
        shelf(&mut h, Shelf::Notes);
        assert_eq!(rows(&h, &names).len(), 3);
        row(&h, "Garden").click_secondary();
        h.run_ok();
        click(&mut h, "Rename");
        write(&mut h, "Yard");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(rows(&h, &["Yard", "Garden"]), ["Yard"]);
    }

    fn shelf(h: &mut App_, shelf: Shelf) {
        h.state_mut().shell.run(Cmd::Go(Route::Shelf(shelf, Place::All)));
        h.run();
    }

    fn with(name: &str, on: Shelf, pages: &[(&str, &str, &str)]) -> App_ {
        let mut h = testing::app_with(name, [1240.0, 700.0], Config::default(), |_| {});
        for (folder, title, body) in pages {
            h.state_mut().shell.ws.pages.create(on, folder, title, body);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        shelf(&mut h, on);
        h
    }

    /// The rows from top to bottom.
    fn rows(h: &App_, names: &[&str]) -> Vec<String> {
        let mut out: Vec<(f32, String)> = names
            .iter()
            .flat_map(|name| h.query_all_by_label(name).map(|n| (n.rect().min.y, n.rect().min.x, name.to_string())))
            .filter(|(y, x, _)| *x > 292.0 && *y > 130.0)
            .map(|(y, _, name)| (y, name))
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(_, name)| name).collect()
    }

    /// What has a name on the page, not in the sidebar beside it.
    fn row<'a>(h: &'a App_, name: &'a str) -> egui_kittest::Node<'a> {
        let on_page = |n: &egui_kittest::Node| n.rect().min.x > 292.0 && n.rect().min.y > 130.0;
        h.get_all_by_label(name).find(on_page).unwrap()
    }

    fn press_row(h: &mut App_, name: &str) {
        row(h, name).click();
        h.run_ok();
    }

    /// An entry of the menu that is open.
    fn choose(h: &mut App_, label: &str) {
        h.get_by_role_and_label(Role::MenuItem, label).click();
        h.run_ok();
    }

    fn press(h: &mut App_, modifiers: Modifiers, key: Key) {
        h.key_press_modifiers(modifiers, key);
        h.run_ok();
    }

    fn write(h: &mut App_, text: &str) {
        h.event(Event::Text(text.into()));
        h.run_ok();
    }

    fn click(h: &mut App_, label: &str) {
        // The sidebar says some names too.
        let on_page = |n: &egui_kittest::Node| n.rect().min.x > 292.0;
        let node = h.get_all_by_label(label).find(on_page).or_else(|| h.get_all_by_label(label).next());
        node.unwrap().click();
        h.run_ok();
    }

    /// In the bar for the picked rows, not at the head of the table.
    fn click_lowest(h: &mut App_, label: &str) {
        let nodes = h.query_all_by_label(label);
        nodes.max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).expect(label).click();
        h.run_ok();
    }

    fn folders_of(h: &App_) -> Vec<String> {
        let mut out: Vec<String> =
            h.state().shell.ws.pages.iter().map(|p| format!("{}/{}", p.folder, p.title)).collect();
        out.sort();
        out
    }

    const TREES: [(&str, &str, &str); 4] = [
        ("", "Oak", "strong #tree"),
        ("", "Birch", "white bark #tree"),
        ("", "Rose", "a flower with bark"),
        ("", "Moss", "green"),
    ];

    #[test]
    fn notes_are_filtered_sorted_and_opened() {
        let mut h = with("shelf-filter", Shelf::Notes, &TREES);
        let names = ["Oak", "Birch", "Rose", "Moss"];
        assert_eq!(rows(&h, &names), ["Moss", "Rose", "Birch", "Oak"]);
        click(&mut h, "Order");
        choose(&mut h, "Name");
        assert_eq!(rows(&h, &names), ["Birch", "Moss", "Oak", "Rose"]);
        let rose = h.state().shell.ws.pages.find_title("Rose").unwrap().id.clone();
        h.state_mut().shell.ws.pages.edit(&rose, |p| p.pinned = true);
        h.run();
        click(&mut h, "Pinned");
        assert_eq!(rows(&h, &names), ["Rose"]);
        click(&mut h, "All");
        press(&mut h, Modifiers::COMMAND, Key::F);
        write(&mut h, "bark");
        let mut found = rows(&h, &names);
        found.sort();
        assert_eq!(found, ["Birch", "Rose"]);
        click(&mut h, "Filter");
        choose(&mut h, "Tags");
        h.get_by_role_and_label(Role::CheckBox, "tree").click();
        h.run_ok();
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert_eq!(rows(&h, &names), ["Birch"]);
        press(&mut h, Modifiers::COMMAND, Key::F);
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert!(matches!(h.state().shell.route, Route::Page(_)));
        h.state_mut().shell.run(Cmd::Back);
        h.run();
        press(&mut h, Modifiers::COMMAND, Key::F);
        write(&mut h, "nothing like this");
        click(&mut h, "Clear the filters");
        assert_eq!(rows(&h, &names).len(), 4);
    }

    #[test]
    fn return_in_one_frame_with_the_letters_opens_what_they_find() {
        let mut h = with("shelf-filter-fast", Shelf::Notes, &TREES);
        press(&mut h, Modifiers::COMMAND, Key::F);
        let (key, modifiers) = (Key::Enter, Modifiers::NONE);
        let enter = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        h.input_mut().events.extend([Event::Text("Birch".into()), enter]);
        h.run_ok();
        let birch = h.state().shell.ws.pages.find_title("Birch").unwrap().id.clone();
        assert_eq!(h.state().shell.route, Route::Page(birch));
    }

    #[test]
    fn tags_stand_in_the_list_as_they_do_on_the_page() {
        let h = with("shelf-tag-order", Shelf::Notes, &[("", "Oak", "strong wood #tree #garden")]);
        let left = |tag: &str| {
            let mut texts = h.output().shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == tag => Some(text.pos.x),
                _ => None,
            });
            texts.next().unwrap()
        };
        let tags = &h.state().shell.ws.pages.find_title("Oak").unwrap().all_tags;
        assert!(left(&tags[0]) < left(&tags[1]), "{tags:?}");
    }

    #[test]
    fn several_pages_are_selected_and_changed_together() {
        let mut h = with("shelf-several", Shelf::Notes, &TREES);
        h.state_mut().shell.ws.put("Add project", Project::new("Garden", Tint::Green));
        h.run();
        row(&h, "Moss").click_modifiers(Modifiers::COMMAND);
        h.run_ok();
        row(&h, "Birch").click_modifiers(Modifiers::SHIFT);
        h.run_ok();
        assert!(h.query_by_label("3 selected").is_some());
        press(&mut h, Modifiers::COMMAND, Key::F);
        write(&mut h, "bark");
        assert!(h.query_by_label("2 selected").is_some(), "Delete never takes what is not shown");
        press(&mut h, Modifiers::NONE, Key::Escape);
        row(&h, "Moss").click_modifiers(Modifiers::COMMAND);
        h.run_ok();
        click_lowest(&mut h, "Project");
        h.get_all_by_label("Garden").last().unwrap().click();
        h.run_ok();
        click_lowest(&mut h, "Tags");
        write(&mut h, "c++");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert!(h.query_by_label_contains("A tag has").is_some());
        press(&mut h, Modifiers::COMMAND, Key::A);
        write(&mut h, "plant");
        press(&mut h, Modifiers::NONE, Key::Enter);
        press(&mut h, Modifiers::NONE, Key::Escape);
        let ws = &h.state().shell.ws;
        let changed = ws.pages.iter().filter(|p| p.project.is_some() && p.tags == ["plant"]).count();
        let all: Vec<_> = ws.pages.iter().map(|p| (&p.title, &p.project, &p.tags)).collect();
        assert_eq!(changed, 3, "{all:?}");
        assert!(ws.pages.find_title("Oak").unwrap().project.is_none());
        click(&mut h, "Delete");
        if h.query_by_label("Cancel").is_some() {
            press(&mut h, Modifiers::NONE, Key::Enter);
        }
        assert_eq!(h.state().shell.ws.pages.len(), 1);
        assert!(h.query_by_label("3 selected").is_none());
        click(&mut h, "Undo");
        assert_eq!(h.state().shell.ws.pages.len(), 4);
    }

    #[test]
    fn folders_are_made_renamed_and_removed() {
        let mut h = with("shelf-folders", Shelf::Documents, &[("Work", "Plan", "x"), ("Work/Old", "Draft", "y")]);
        click(&mut h, "More");
        click(&mut h, "New folder");
        write(&mut h, "Later");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(rows(&h, &["Work", "Later", "Plan"]), ["Later", "Work"]);
        row(&h, "Work").click_secondary();
        h.run_ok();
        click(&mut h, "Rename");
        write(&mut h, "Home");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(folders_of(&h), ["Home/Old/Draft", "Home/Plan"]);
        row(&h, "Later").click_secondary();
        h.run_ok();
        click(&mut h, "Remove");
        assert!(h.query_by_label("Later").is_none());
        let place = row(&h, "Home").rect();
        h.event(Event::PointerMoved(place.center()));
        row(&h, "Home").click();
        h.run_ok();
        assert_eq!(rows(&h, &["Old", "Plan", "Draft"]), ["Old", "Plan"]);
        click(&mut h, "New document");
        let Route::Page(id) = h.state().shell.route.clone() else { panic!("the page is not open") };
        assert_eq!(h.state().shell.ws.pages.get(&id).unwrap().folder, "Home");
    }

    #[test]
    fn the_menu_of_a_folder_stays_while_the_pointer_goes_to_it() {
        let mut h = with("shelf-folder-menu", Shelf::Documents, &[("Work", "Plan", "x"), ("Later", "Trip", "y")]);
        let row = row(&h, "Later").rect();
        h.hover_at(row.center());
        h.run_ok();
        h.get_all_by_label("Folder menu").find(|n| row.y_range().contains(n.rect().center().y)).unwrap().click();
        h.run_ok();
        h.hover_at(h.get_by_label("Rename").rect().center());
        for _ in 0..4 {
            h.step();
        }
        click(&mut h, "Rename");
        assert!(h.query_by_label("Rename folder").is_some());
    }

    #[test]
    fn the_last_entry_of_a_menu_is_shown_whole() {
        let folders = ["Apple", "Birch", "Cedar", "Date", "Elm"];
        let pages: Vec<_> = folders.iter().map(|f| (*f, "Page", "x")).chain([("", "Top", "y")]).collect();
        let mut h = with("shelf-long-menu", Shelf::Documents, &pages);
        row(&h, "Top").click_modifiers(Modifiers::COMMAND);
        h.run_ok();
        let bar = h.get_by_label("Move to").rect();
        click(&mut h, "Move to");
        let last = h.get_all_by_label("Elm").last().unwrap().rect();
        let edge = bar.min.y - 5.0;
        assert!(last.max.y < edge, "{last:?} goes over the edge at {edge}");
    }

    #[test]
    fn a_renamed_folder_takes_all_its_files_along() {
        let mut h =
            with("shelf-files", Shelf::Documents, &[("Work", "Plan", "![](photo.png)"), ("Work/Old", "Draft", "y")]);
        h.state_mut().shell.ws.save_and_wait().unwrap();
        let root = h.state().shell.ws.root().join("documents");
        std::fs::write(root.join("Work/photo.png"), "picture").unwrap();
        std::fs::create_dir_all(root.join("Work/Old/.data")).unwrap();
        std::fs::write(root.join("Work/Old/.data/x"), "x").unwrap();
        row(&h, "Work").click_secondary();
        h.run_ok();
        click(&mut h, "Rename");
        write(&mut h, "Home");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(folders_of(&h), ["Home/Old/Draft", "Home/Plan"]);
        assert_eq!(std::fs::read_to_string(root.join("Home/photo.png")).unwrap(), "picture");
        assert!(root.join("Home/Old/.data/x").is_file() && !root.join("Work").exists());
    }

    #[test]
    fn the_selection_ends_when_another_folder_is_opened() {
        let mut h = with("shelf-up", Shelf::Documents, &[("Work", "Plan", "x"), ("", "Top", "y")]);
        click(&mut h, "Work");
        row(&h, "Plan").click_modifiers(Modifiers::COMMAND);
        h.run_ok();
        assert!(h.query_by_label("1 selected").is_some());
        h.get_all_by_label("Documents").last().unwrap().click();
        h.run_ok();
        assert_eq!(rows(&h, &["Top", "Plan"]), ["Top"]);
        assert!(h.query_by_label("1 selected").is_none());
    }

    #[test]
    fn pages_are_moved_by_menu_and_by_dragging() {
        let pages = [("", "One", "1"), ("", "Two", "2"), ("Work", "Three", "3")];
        let mut h = with("shelf-move", Shelf::Documents, &pages);
        row(&h, "One").click_modifiers(Modifiers::COMMAND);
        h.run_ok();
        click(&mut h, "Move to");
        h.get_all_by_label_contains("Work").last().unwrap().click();
        h.run_ok();
        assert_eq!(folders_of(&h), ["/Two", "Work/One", "Work/Three"]);
        assert!(h.query_by_label("1 selected").is_none(), "it is no longer in the list");
        let (from, to) = (row(&h, "Two").rect().center(), row(&h, "Work").rect().center());
        h.hover_at(from);
        h.drag_at(from);
        h.step();
        for part in [0.3, 0.7, 1.0] {
            h.hover_at(from + (to - from) * part);
            h.step();
        }
        h.drop_at(to);
        h.run_ok();
        assert_eq!(folders_of(&h), ["Work/One", "Work/Three", "Work/Two"]);
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Documents, Place::All));
    }

    #[test]
    fn dropped_files_are_imported_into_the_open_folder() {
        #[derive(Debug)]
        struct Dropped(PathBuf);
        impl egui::DroppedFile for Dropped {
            fn path(&self) -> &std::path::Path {
                &self.0
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                std::fs::read(&self.0).map_err(|e| e.to_string())
            }
        }
        let mut h = with("shelf-drop", Shelf::Documents, &[("Work", "Plan", "x")]);
        click(&mut h, "Work");
        let dir = fsx::scratch("shelf-drop-files").join("Trip");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Route.md"), "# Route\n\nFrom here to there.\n").unwrap();
        let single = dir.with_file_name("Packing.md");
        std::fs::write(&single, "- socks\n").unwrap();
        let again = dir.clone();
        for path in [dir, single] {
            h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(path)));
        }
        h.run_ok();
        assert_eq!(folders_of(&h), ["Work/Packing", "Work/Plan", "Work/Trip/Route"]);
        h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(again)));
        h.run_ok();
        assert_eq!(folders_of(&h), ["Work/Packing", "Work/Plan", "Work/Trip 2/Route 2", "Work/Trip/Route"]);
    }

    #[test]
    fn the_keyboard_goes_through_the_list() {
        let mut h = with("shelf-keys", Shelf::Notes, &TREES);
        press(&mut h, Modifiers::COMMAND, Key::F);
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
        assert!(row(&h, "Moss").is_focused());
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
        press(&mut h, Modifiers::NONE, Key::ArrowUp);
        assert!(row(&h, "Rose").is_focused());
        press(&mut h, Modifiers::NONE, Key::Enter);
        let Route::Page(id) = h.state().shell.route.clone() else { panic!("the page is not open") };
        assert_eq!(h.state().shell.ws.pages.get(&id).unwrap().title, "Rose");
    }

    #[test]
    fn the_order_and_the_look_are_kept() {
        let dir = fsx::scratch("shelf-state");
        let mut h = testing::open(&dir, [1240.0, 700.0], Config::default(), |ws| {
            ws.pages.create(Shelf::Notes, "", "B", "");
            ws.pages.create(Shelf::Notes, "", "A", "");
        });
        shelf(&mut h, Shelf::Notes);
        click(&mut h, "Gallery");
        click(&mut h, "Order");
        choose(&mut h, "Name");
        h.state_mut().shell.ws.save_and_wait().unwrap();
        drop(h);
        let mut h = testing::open(&dir, [1240.0, 700.0], Config::default(), |_| {});
        shelf(&mut h, Shelf::Notes);
        let left = |name: &str| row(&h, name).rect().min.x;
        assert!(left("A") < left("B"));
    }

    /// The names of the columns, without their arrows.
    fn heads(h: &App_) -> Vec<String> {
        let mut out = Vec::new();
        for col in ["Name", "Project", "Tags", "Folder", "Words", "Made", "Changed"] {
            let here = |n: &egui_kittest::Node| n.rect().min.x > 292.0 && n.rect().height() > 28.0;
            if h.query_all_by_label_contains(col).any(|n| here(&n)) {
                out.push(col.to_string());
            }
        }
        out
    }

    #[test]
    fn a_column_filters_sorts_groups_and_hides() {
        let mut h = with("shelf-columns", Shelf::Notes, &TREES);
        let names = ["Oak", "Birch", "Rose", "Moss"];
        click(&mut h, "Name");
        choose(&mut h, "Sort Z to A");
        assert_eq!(rows(&h, &names), ["Rose", "Oak", "Moss", "Birch"]);
        assert!(h.query_by_label("Name, sorted down").is_some());
        click(&mut h, "Tags");
        h.get_by_role_and_label(Role::CheckBox, "tree").click();
        h.run_ok();
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert_eq!(rows(&h, &names), ["Oak", "Birch"]);
        click(&mut h, "Tags");
        h.get_by_role_and_label(Role::CheckBox, "tree").click();
        h.run_ok();
        choose(&mut h, "Group by tag");
        press(&mut h, Modifiers::NONE, Key::Escape);
        h.get_by_label("tree, 2").click();
        h.run_ok();
        assert_eq!(rows(&h, &names), ["Rose", "Moss"], "a folded group keeps its head only");
        h.get_by_label("tree, 2").click();
        h.run_ok();
        assert_eq!(rows(&h, &names).len(), 4);
        assert!(heads(&h).contains(&"Tags".into()));
        click(&mut h, "Tags");
        choose(&mut h, "Hide this column");
        assert!(!heads(&h).contains(&"Tags".into()));
        click(&mut h, "More");
        choose(&mut h, "Columns");
        choose(&mut h, "Tags");
        press(&mut h, Modifiers::NONE, Key::Escape);
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert!(heads(&h).contains(&"Tags".into()));
    }

    #[test]
    fn a_view_is_saved_renamed_and_removed() {
        let mut h = with("shelf-views", Shelf::Notes, &TREES);
        let names = ["Oak", "Birch", "Rose", "Moss"];
        click(&mut h, "Tags");
        h.get_by_role_and_label(Role::CheckBox, "tree").click();
        h.run_ok();
        press(&mut h, Modifiers::NONE, Key::Escape);
        click(&mut h, "Save this view");
        write(&mut h, "Trees");
        click(&mut h, "Save");
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::View("Trees".into())));
        let is_head = |n: &egui_kittest::Node| n.rect().min.x > 292.0 && n.rect().max.y < 100.0;
        assert_eq!(h.query_all_by_label("2").filter(is_head).count(), 1, "the head counts what is listed");
        assert_eq!(rows(&h, &names), ["Birch", "Oak"]);
        click(&mut h, "All");
        assert_eq!(rows(&h, &names).len(), 4, "the filter belongs to the view now");
        click(&mut h, "Trees");
        assert_eq!(rows(&h, &names), ["Birch", "Oak"]);
        click(&mut h, "More");
        choose(&mut h, "Rename this view");
        write(&mut h, "Wood");
        click(&mut h, "Save");
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::View("Wood".into())));
        assert_eq!(rows(&h, &names), ["Birch", "Oak"]);
        click(&mut h, "More");
        choose(&mut h, "Remove this view");
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::All));
        assert!(h.query_by_label("Wood").is_none());
    }

    #[test]
    fn a_right_click_on_a_view_renames_and_removes_it() {
        let mut h = testing::app_with("shelf-view-menu", [1240.0, 700.0], Config::default(), |ws| {
            ws.pages.create(Shelf::Notes, "", "Oak", "strong #tree");
            set_views(ws, "notes", &[("Trees".into(), Look::default())]);
        });
        shelf(&mut h, Shelf::Notes);
        let menu = |h: &mut App_, view: &str| {
            h.get_by_role_and_label(Role::RadioButton, view).click_secondary();
            h.run_ok();
        };
        menu(&mut h, "Trees");
        choose(&mut h, "Rename this view");
        write(&mut h, "Wood");
        click(&mut h, "Save");
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::View("Wood".into())));
        click(&mut h, "All");
        menu(&mut h, "Wood");
        choose(&mut h, "Remove this view");
        h.run_ok();
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::All));
        assert!(h.query_by_role_and_label(Role::RadioButton, "Wood").is_none());
    }

    #[test]
    fn a_card_of_the_gallery_opens_its_page() {
        let mut h = with("shelf-gallery", Shelf::Notes, &TREES);
        click(&mut h, "Gallery");
        assert!((row(&h, "Moss").rect().min.y - row(&h, "Rose").rect().min.y).abs() < 1.0, "cards stand in a row");
        press_row(&mut h, "Birch");
        let birch = h.state().shell.ws.pages.find_title("Birch").unwrap().id.clone();
        assert_eq!(h.state().shell.route, Route::Page(birch));
    }

    fn many(name: &str, count: usize) -> App_ {
        let mut h = testing::app_with(name, [1240.0, 700.0], Config::default(), |ws| {
            for i in 0..count {
                let body = format!("Line {i} of a note with a few more words in it. #tag{}", i % 40);
                ws.pages.create(Shelf::Notes, "", &format!("Note {i}"), &body);
            }
            ws.set_state("notes sort", "title".into());
        });
        shelf(&mut h, Shelf::Notes);
        h
    }

    fn notes(h: &App_) -> usize {
        h.query_all_by_label_contains("Note ").filter(|n| n.rect().min.x > 292.0).count()
    }

    #[test]
    fn only_the_rows_in_sight_are_drawn() {
        let mut h = many("shelf-many", 5_000);
        assert!(notes(&h) < 30);
        press(&mut h, Modifiers::COMMAND, Key::F);
        press(&mut h, Modifiers::NONE, Key::ArrowDown);
        press(&mut h, Modifiers::NONE, Key::End);
        assert!(row(&h, "Note 4999").is_focused());
        assert!(notes(&h) < 30);
    }

    fn scroll_through(h: &mut App_, what: &str) {
        let mut times = Vec::new();
        for _ in 0..200 {
            h.input_mut().events.push(Event::PointerMoved(pos2(600.0, 400.0)));
            h.input_mut().events.push(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -300.0),
                source: egui::MouseWheelSource::Wheel,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            });
            let start = std::time::Instant::now();
            h.step();
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!("{what}, scrolling: median {:.2} ms, slowest of 200 {:.2} ms", times[100], times[199]);
    }

    #[test]
    #[ignore = "measures time, run it by hand"]
    fn measure() {
        scroll_through(&mut many("shelf-measure-few", 100), "100 notes");
        let mut h = many("shelf-measure", 5_000);
        h.state_mut().shell.ws.save_and_wait().unwrap();
        scroll_through(&mut h, "5000 notes");
        press(&mut h, Modifiers::COMMAND, Key::A);
        let start = std::time::Instant::now();
        h.step();
        println!("with all selected: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
        press(&mut h, Modifiers::COMMAND, Key::F);
        write(&mut h, "words");
        let start = std::time::Instant::now();
        write(&mut h, " in");
        println!("filtering by three more letters: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    }
}
