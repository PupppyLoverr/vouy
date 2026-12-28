//! A list of pages, as a table or as cards: sorted, grouped and filtered, with
//! folders, a menu for each column and a bar for several pages.

use super::columns::{Col, Keep, Look, turn};
use super::common::{
    Found, add_tags, folders, group_of, move_menu, move_pages, project_menu, reference, short_date, shown_title,
    tag_menu, when,
};
use super::folders::{Naming, children, is_in, name_of};
use super::gallery::{Gallery, Stand};
use super::plan::{Group, HEAD, Plan};
use crate::icons;
use crate::kit::drag::{self, Dragged};
use crate::kit::{
    self, Btn, Column, Dialog, Field, IconBtn, Item, Txt, above_empty, context, empty, menu, menu_field, menu_line,
    menu_scroll, menu_title, pick_box, popover, right, row_ring, segments, submenu, submitted, tag_chip, tag_tint,
    tag_width, touch,
};
use crate::parts::{named, project_name, shy};
use crate::route::icon_of;
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raise, raised_frame, theme};
use core_model::pages::{Page, Shelf};
use core_model::search::search;
use core_model::{Id, RefKind, time};
use eframe::egui;
use egui::{
    Align, Area, CornerRadius, EventFilter, Key, Layout, Margin, Modifiers, Order, Popup, Rangef, Rect, Response, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use jiff::civil::Date;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A search that takes longer than this waits until nothing was typed for a
/// while.
const SLOW: Duration = Duration::from_millis(25);
const PAUSE: f64 = 0.16;
/// The bar with what is shown and how.
const TOOLS: f32 = 48.0;
const PAD: f32 = 10.0;
/// Under these widths a table keeps the name and the day, or the name alone.
const FEW: f32 = 700.0;
const ONE: f32 = 480.0;
/// The folder of the pages of days, which have a place of their own.
const JOURNAL: &str = "Journal";

/// Which pages a list is about.
#[derive(Clone, Debug, PartialEq)]
struct Scope {
    shelf: Shelf,
    project: Option<Id>,
}

/// What the list depends on. While it stays the same nothing is sorted again.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    scope: Scope,
    generation: u64,
    root: PathBuf,
    filter: String,
    look: Look,
    folder: String,
    pinned: bool,
    folded: Vec<String>,
    today: Date,
}

#[derive(Default)]
struct List {
    key: Option<Wanted>,
    folders: Vec<(String, usize)>,
    pages: Vec<Id>,
    /// What stands over the pages, and which these are.
    groups: Vec<Group>,
    /// Where the filter was found in a page.
    lines: HashMap<Id, Found>,
    /// What the pages can be kept by, with how many have it.
    tags: Vec<(String, usize)>,
    projects: Vec<(Option<Id>, usize)>,
    places: Vec<(String, usize)>,
    /// How long it took to find all this.
    took: Duration,
}

/// Something in the list was picked for another place.
pub(super) enum Go {
    Folder(String),
    New,
}

/// Pages in a table or a gallery, and what is selected in it.
pub struct Table {
    scope: Scope,
    /// What the shelf shows of itself: a folder, or only what is pinned.
    folder: String,
    pinned: bool,
    /// The saved view that is open, whose look is changed instead.
    pub(super) view: Option<String>,
    filter: String,
    /// The filter as it was typed last, and when.
    typed: (String, f64),
    /// What is kept while no saved view is open.
    keep: Keep,
    list: List,
    folded: Vec<String>,
    chosen: HashSet<Id>,
    anchor: Option<Id>,
    new_tag: String,
    pub(super) naming: Option<Naming>,
    renaming: Option<(Id, String, bool)>,
    /// The folder whose menu is open. Its button stays while the pointer is in
    /// the menu.
    menu_of: Option<String>,
    /// The column whose menu is open, and what is typed in its field.
    head: Option<Col>,
    find: String,
    /// The row that Tab comes to.
    stop: usize,
    /// Gets the keyboard and comes into view.
    go_to: Option<usize>,
    /// Which menu of the bar for several pages opens next.
    ask: Option<&'static str>,
    focus_filter: bool,
    /// Whether the filter had the keyboard in the last frame.
    in_filter: bool,
    /// The filter has no room in the bar and stands over the list.
    below: bool,
    gallery: Gallery,
}

impl Table {
    /// The pages of a shelf that belong to `project`, or all of them.
    pub fn scoped(shelf: Shelf, project: Option<Id>) -> Self {
        Self {
            scope: Scope { shelf, project },
            folder: String::new(),
            pinned: false,
            view: None,
            filter: String::new(),
            typed: Default::default(),
            keep: Keep::default(),
            list: List::default(),
            folded: Vec::new(),
            chosen: HashSet::new(),
            anchor: None,
            new_tag: String::new(),
            naming: None,
            renaming: None,
            menu_of: None,
            head: None,
            find: String::new(),
            stop: 0,
            go_to: None,
            ask: None,
            focus_filter: false,
            in_filter: false,
            below: false,
            gallery: Gallery::default(),
        }
    }

    /// The name that its look is kept under.
    pub(super) fn name(&self) -> &'static str {
        match (&self.scope.project, self.scope.shelf) {
            (Some(_), _) => "project",
            (None, Shelf::Documents) => "documents",
            _ => "notes",
        }
    }

    pub(super) fn look(&self, shell: &Shell) -> Look {
        if let Some(name) = &self.view {
            let views = super::columns::views(&shell.ws, self.name());
            return views.into_iter().find(|view| view.0 == *name).map(|view| view.1).unwrap_or_default();
        }
        let look = match shell.ws.state(&format!("shelf.look.{}", self.name())) {
            Some(saved) => Look::read(saved),
            None => self.old_look(shell),
        };
        Look { keep: self.keep.clone(), ..look }
    }

    /// What was chosen before there were columns.
    fn old_look(&self, shell: &Shell) -> Look {
        let of = |what: &str| shell.ws.state(&format!("{} {what}", self.name())).and_then(Value::as_str);
        let mut look = Look { gallery: of("look") == Some("cards"), ..Look::default() };
        match of("sort") {
            Some("title") => look.sort_by(Col::Name, true),
            Some("created") => look.sort_by(Col::Made, false),
            _ => {}
        }
        look
    }

    pub(super) fn set_look(&mut self, shell: &mut Shell, look: Look) {
        if let Some(name) = &self.view {
            let mut views = super::columns::views(&shell.ws, self.name());
            if let Some(view) = views.iter_mut().find(|view| view.0 == *name) {
                view.1 = look;
            }
            return super::columns::set_views(&mut shell.ws, self.name(), &views);
        }
        self.keep = look.keep.clone();
        let look = Look { keep: Keep::default(), ..look };
        shell.ws.set_state(&format!("shelf.look.{}", self.name()), look.json());
    }

    fn change_look(&mut self, shell: &mut Shell, change: impl FnOnce(&mut Look)) {
        let mut look = self.look(shell);
        change(&mut look);
        self.set_look(shell, look);
    }

    /// How many pages the list has, whatever the filter keeps. The filter of a
    /// saved view belongs to it.
    pub(super) fn count(&self) -> usize {
        if self.view.is_some() {
            let groups = &self.list.groups;
            return if groups.is_empty() { self.list.pages.len() } else { groups.iter().map(|g| g.count).sum() };
        }
        self.list.projects.iter().map(|project| project.1).sum()
    }

    pub(super) fn forget(&mut self) {
        self.list.key = None;
    }

    pub(super) fn refresh(&mut self, shell: &mut Shell, at_once: bool) {
        let key = Wanted {
            scope: self.scope.clone(),
            generation: shell.ws.generation(),
            root: shell.ws.root().to_path_buf(),
            filter: self.filter.trim().to_string(),
            look: self.look(shell),
            folder: self.folder.clone(),
            pinned: self.pinned,
            folded: self.folded.clone(),
            today: shell.today,
        };
        if self.list.key.as_ref() == Some(&key) || (!at_once && self.waits(shell, &key)) {
            return;
        }
        let start = Instant::now();
        self.list = build(shell, &key);
        (self.list.key, self.list.took) = (Some(key), start.elapsed());
        if !self.chosen.is_empty() {
            let shown: HashSet<&Id> = self.list.pages.iter().collect();
            self.chosen.retain(|id| shown.contains(id));
        }
    }

    /// With very many pages the filter waits for a pause in the typing.
    fn waits(&mut self, shell: &Shell, key: &Wanted) -> bool {
        let Some(shown) = &self.list.key else { return false };
        let now = shell.ctx.input(|i| i.time);
        if self.typed.0 != key.filter {
            self.typed = (key.filter.clone(), now);
        }
        let same = Wanted { filter: shown.filter.clone(), ..key.clone() };
        if self.list.took < SLOW || key.filter.is_empty() || same != *shown || now - self.typed.1 >= PAUSE {
            return false;
        }
        shell.ctx.request_repaint_after(Duration::from_secs_f64(PAUSE - (now - self.typed.1)));
        true
    }

    fn clear_filters(&mut self, shell: &mut Shell) {
        self.filter.clear();
        self.change_look(shell, |look| look.keep = Keep::default());
    }

    /// Shows a folder, only what is pinned, or a saved view.
    pub(super) fn go(&mut self, folder: String, pinned: bool, view: Option<String>) {
        if (&self.folder, self.pinned, &self.view) != (&folder, pinned, &view) {
            self.leave();
            (self.folder, self.pinned, self.view) = (folder, pinned, view);
        }
    }

    /// Goes back to nothing chosen, for another place.
    pub(super) fn leave(&mut self) {
        self.chosen.clear();
        (self.anchor, self.naming, self.renaming, self.stop) = (None, None, None, 0);
    }

    /// Gives a new page what it needs to show up here.
    pub(super) fn fit(&self, shell: &mut Shell, id: &Id) {
        let keep = self.look(shell).keep;
        let project = self.scope.project.clone().or_else(|| keep.projects.iter().flatten().next().cloned());
        let pinned = self.pinned;
        if project.is_some() || pinned {
            shell.ws.pages.edit(id, |p| (p.project, p.pinned) = (project, pinned));
        }
        if let Some(tag) = keep.tags.first() {
            add_tags(shell, std::slice::from_ref(id), std::slice::from_ref(tag));
        }
    }

    // What is picked

    /// What an action on `id` applies to: the selection when it is part of it.
    fn meant(&self, id: &Id) -> Vec<Id> {
        if self.chosen.contains(id) { self.in_order() } else { vec![id.clone()] }
    }

    fn in_order(&self) -> Vec<Id> {
        self.list.pages.iter().filter(|id| self.chosen.contains(*id)).cloned().collect()
    }

    fn toggle(&mut self, id: &Id) {
        if !self.chosen.remove(id) {
            self.chosen.insert(id.clone());
        }
        self.anchor = Some(id.clone());
    }

    fn extend_to(&mut self, id: &Id) {
        let place = |id: &Id| self.list.pages.iter().position(|p| p == id);
        let Some(to) = place(id) else { return };
        let from = self.anchor.as_ref().and_then(place).unwrap_or(to);
        self.chosen.extend(self.list.pages[from.min(to)..=from.max(to)].iter().cloned());
        self.anchor.get_or_insert_with(|| id.clone());
    }

    /// The keys that work wherever the keyboard is in the list.
    pub(super) fn keys(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let shift = ui.input(|i| i.modifiers.shift);
        if !shift && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_filter = true;
        }
        if !self.is_free(ui) {
            return;
        }
        if !shift && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.chosen = self.list.pages.iter().cloned().collect();
        }
        if !self.chosen.is_empty() {
            if !self.in_filter && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.chosen.clear();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
                let ids = self.in_order();
                delete(shell, &ids);
            }
        }
    }

    /// Whether a key is for the list, and not for a field or a menu.
    pub(super) fn is_free(&self, ui: &Ui) -> bool {
        !(ui.ctx().text_edit_focused()
            || Popup::is_any_open(ui.ctx())
            || self.naming.is_some()
            || self.renaming.is_some())
    }

    /// Opens the first page that the filter finds, as it stands in the field now.
    fn open_first(&mut self, shell: &mut Shell) {
        if self.filter.trim().is_empty() {
            return;
        }
        self.refresh(shell, true);
        if let Some(page) = self.list.pages.first().and_then(|id| shell.ws.pages.get(id)) {
            shell.open(&reference(page));
        }
    }

    // The bars

    /// The button that opens the filter by words, and the filter while it is in
    /// use. For the right end of a bar.
    pub(super) fn finder(&mut self, ui: &mut Ui, room: f32) {
        let is_open = self.focus_filter || self.in_filter || !self.filter.is_empty();
        self.below = is_open && room < 170.0;
        if is_open && !self.below {
            ui.allocate_ui_with_layout(vec2(room.min(240.0), 32.0), Layout::left_to_right(Align::Center), |ui| {
                self.filter_field(ui);
            });
        } else if !is_open {
            self.in_filter = false;
            if IconBtn::new("search", self.hint()).keys("Ctrl F").show(ui).clicked() {
                self.focus_filter = true;
                ui.ctx().request_repaint();
            }
        }
    }

    fn hint(&self) -> &'static str {
        match self.scope.shelf {
            Shelf::Notes => "Filter notes",
            Shelf::Documents => "Filter documents",
        }
    }

    fn filter_field(&mut self, ui: &mut Ui) {
        let hint = self.hint();
        let field = Field::new(("filter", hint), hint).icon("search");
        let id = field.id();
        if std::mem::take(&mut self.focus_filter) {
            kit::focus(ui.ctx(), id, &self.filter);
        }
        self.in_filter = ui.memory(|m| m.has_focus(id));
        if self.in_filter && self.list.pages.len() + self.list.folders.len() > 0 {
            let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            if down {
                self.go_to = Some(0);
            }
        }
        let field = field.show(ui, &mut self.filter);
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.filter.clear();
        }
        if field.lost_focus() {
            // The key that left the field is not for the list.
            self.in_filter = true;
            ui.ctx().request_repaint();
        }
    }

    /// The row over the list: `left` draws what is shown, and at the right stand
    /// the filters, the order and the look.
    fn tools(&mut self, ui: &mut Ui, shell: &mut Shell, across: Rangef, left: impl FnOnce(&mut Ui, &mut Shell)) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), TOOLS));
        let row = Rect::from_x_y_ranges(across, rect.min.y..=rect.min.y + 44.0);
        let layout = Layout::left_to_right(Align::Center);
        let mut row = ui.new_child(UiBuilder::new().id_salt("tools").max_rect(row).layout(layout));
        row.spacing_mut().item_spacing.x = 4.0;
        let narrow = across.span() < 620.0;
        let look = self.look(shell);
        right(&mut row, |ui| {
            let mut gallery = look.gallery;
            if narrow {
                let (icon, label) = if gallery { ("table", "Table") } else { ("cards", "Gallery") };
                if IconBtn::new(icon, label).show(ui).clicked() {
                    gallery = !gallery;
                }
            } else {
                segments(ui, &mut gallery, &[(false, "table", "Table"), (true, "cards", "Gallery")]);
                ui.add_space(8.0);
            }
            if gallery != look.gallery {
                self.change_look(shell, |look| look.gallery = gallery);
            }
            let order = if narrow {
                IconBtn::new("sort", "Order").show(ui)
            } else {
                Btn::plain(look.sort.name()).name("Order").icon("sort").show(ui)
            };
            menu(&order, 210.0, |ui| self.order_menu(ui, shell, &look));
            let kept = look.keep.count();
            let words = if kept > 0 { format!("Filter, {kept}") } else { "Filter".into() };
            let filter = match (narrow, kept > 0) {
                (true, on) => IconBtn::new("filter", "Filter").on(on).show(ui),
                (false, true) => Btn::secondary(&words).name("Filter").icon("filter").show(ui),
                (false, false) => Btn::plain("Filter").icon("filter").show(ui),
            };
            menu(&filter, 210.0, |ui| self.filter_menu(ui, shell, &look));
            if self.scope.project.is_some() {
                self.finder(ui, ui.available_width() - 40.0);
            }
            ui.add_space(8.0);
            ui.with_layout(layout, |ui| {
                ui.set_clip_rect(ui.max_rect().expand2(vec2(3.0, 0.0)).intersect(ui.clip_rect()));
                left(ui, shell);
            });
        });
    }

    fn order_menu(&mut self, ui: &mut Ui, shell: &mut Shell, look: &Look) {
        for col in Col::ALL {
            if Item::new(col.name()).checked(look.sort == col).show(ui) {
                let up = !(col.is_time() || col == Col::Words);
                self.change_look(shell, |look| look.sort_by(col, up));
            }
        }
        menu_line(ui);
        for (up, words) in [true, false].into_iter().zip(look.sort.ways()) {
            let icon = if up { "arrow-up" } else { "arrow-down" };
            if Item::new(words).icon(icon).checked(look.up == up).show(ui) {
                self.change_look(shell, |look| look.up = up);
            }
        }
        menu_line(ui);
        submenu(ui, Item::new("Group").icon("group"), 180.0, |ui| {
            let day = if look.sort == Col::Made { Col::Made } else { Col::Changed };
            let choices =
                [(None, "No groups"), (Some(day), "Day"), (Some(Col::Project), "Project"), (Some(Col::Tags), "Tag")];
            for (group, words) in choices.into_iter().chain([(Some(Col::Folder), "Folder")]) {
                if Item::new(words).checked(look.group == group).show(ui) {
                    self.change_look(shell, |look| look.group = group);
                }
            }
        });
    }

    fn filter_menu(&mut self, ui: &mut Ui, shell: &mut Shell, look: &Look) {
        for col in [Col::Project, Col::Tags, Col::Folder] {
            if self.values_of(shell, col).is_empty() {
                continue;
            }
            submenu(ui, Item::new(col.name()).icon(col.icon()), 236.0, |ui| self.values(ui, shell, col, look, false));
        }
        if self.list.tags.is_empty() && self.list.places.is_empty() && self.list.projects.iter().all(|p| p.0.is_none())
        {
            menu_title(ui, "No projects, tags or folders yet");
        }
        if !look.keep.is_empty() {
            menu_line(ui);
            if Item::new("Clear the filters").icon("close").show(ui) {
                self.clear_filters(shell);
            }
        }
    }

    /// What a column has to choose from: a key, its words and how many pages have it.
    fn values_of(&self, shell: &Shell, col: Col) -> Vec<(Kept, String, usize)> {
        match col {
            Col::Project => {
                if self.scope.project.is_some() || self.list.projects.iter().all(|p| p.0.is_none()) {
                    return Vec::new();
                }
                let name = |id: &Option<Id>| match shell.ws.project(id.as_ref()) {
                    Some(project) => named(&project.name).to_string(),
                    None => "No project".into(),
                };
                self.list.projects.iter().map(|(id, n)| (Kept::Project(id.clone()), name(id), *n)).collect()
            }
            Col::Tags => self.list.tags.iter().map(|(tag, n)| (Kept::Tag(tag.clone()), tag.clone(), *n)).collect(),
            Col::Folder => {
                let name = |folder: &str| {
                    if folder.is_empty() { "No folder".into() } else { folder.replace('/', " / ") }
                };
                self.list.places.iter().map(|(f, n)| (Kept::Folder(f.clone()), name(f), *n)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Boxes for the values of a column. The menu stays open for the next one.
    fn values(&mut self, ui: &mut Ui, shell: &mut Shell, col: Col, look: &Look, top: bool) {
        let all = self.values_of(shell, col);
        if top || all.len() > 8 {
            menu_field(ui, ui.scope_id().with(("values", col)), col.filter().unwrap_or("Filter"), &mut self.find);
        }
        let typed = self.find.trim().to_lowercase();
        let fits: Vec<_> = all.into_iter().filter(|value| value.1.to_lowercase().contains(&typed)).collect();
        if fits.is_empty() {
            menu_title(ui, if typed.is_empty() { "Nothing to choose from yet" } else { "Nothing found" });
        }
        let mut turned = None;
        let height = 30.0 * fits.len() as f32;
        let rows = |ui: &mut Ui| {
            for (value, words, count) in fits {
                let on = value.is_in(&look.keep);
                if value_row(ui, shell, &value, &words, count, on) {
                    turned = Some(value);
                }
            }
        };
        if height > 240.0 {
            menu_scroll(ui, 240.0, rows);
        } else {
            rows(ui);
        }
        if let Some(value) = turned {
            self.change_look(shell, |look| value.turn(&mut look.keep));
        }
    }

    fn head_menu(&mut self, ui: &mut Ui, shell: &mut Shell, col: Col, look: &Look) {
        if col.filter().is_some() && !(col == Col::Project && self.scope.project.is_some()) {
            self.values(ui, shell, col, look, true);
            menu_line(ui);
        }
        for (up, words) in [true, false].into_iter().zip(col.ways()) {
            let icon = if up { "arrow-up" } else { "arrow-down" };
            if Item::new(words).icon(icon).checked(look.sort == col && look.up == up).show(ui) {
                self.change_look(shell, |look| look.sort_by(col, up));
            }
        }
        if let Some(words) = col.grouping() {
            let on = look.group == Some(col);
            if Item::new(words).icon("group").checked(on).show(ui) {
                self.change_look(shell, |look| look.group = (!on).then_some(col));
            }
        }
        if col != Col::Name {
            menu_line(ui);
            if Item::new("Hide this column").icon("eye-off").show(ui) {
                self.change_look(shell, |look| look.turn_column(col));
            }
        }
    }

    /// Which columns there are, for a menu.
    pub(super) fn columns_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let look = self.look(shell);
        submenu(ui, Item::new("Columns").icon("table"), 190.0, |ui| {
            for col in Col::ALL.into_iter().skip(1) {
                if Item::new(col.name()).checked(look.shown.contains(&col)).show(ui) {
                    self.change_look(shell, |look| look.turn_column(col));
                }
            }
        });
    }

    // The list

    /// The pages in the scope, for a part of another page.
    /// `left` stands before the filters.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, left: impl FnOnce(&mut Ui)) {
        self.refresh(shell, false);
        self.keys(ui, shell);
        self.show_with(ui, shell, |ui, _| left(ui));
    }

    /// `left` stands before the filters. Returns where the person wants to go.
    pub(super) fn show_with(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        left: impl FnOnce(&mut Ui, &mut Shell),
    ) -> Option<Go> {
        ui.spacing_mut().item_spacing.y = 0.0;
        let body = ui.max_rect();
        let side = crate::kit::side(body.width());
        let across = body.x_range().shrink(side);
        self.tools(ui, shell, across, left);
        if self.in_filter && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.open_first(shell);
        }
        self.refresh(shell, false);
        if self.below {
            let place = Rect::from_x_y_ranges(across, ui.cursor().min.y..=ui.cursor().min.y + 32.0);
            let row = UiBuilder::new().id_salt("filter").max_rect(place);
            self.filter_field(&mut ui.new_child(row.layout(Layout::left_to_right(Align::Center))));
            ui.add_space(44.0);
        }
        let look = self.look(shell);
        let shown: Vec<Col> = match across.span() {
            wide if wide < ONE - 40.0 => vec![Col::Name],
            wide if wide < FEW => vec![Col::Name, Col::Changed],
            // All of them are in the project that the page is about.
            _ if self.scope.project.is_some() => {
                look.shown.iter().copied().filter(|col| *col != Col::Project).collect()
            }
            _ => look.shown.clone(),
        };
        let columns: Vec<Column> = shown
            .iter()
            .map(|col| {
                let column = Column::new(col.name(), col.icon(), col.width());
                let column = column.sorted((look.sort == *col).then_some(look.up));
                if *col == Col::Words { column.right() } else { column }
            })
            .collect();
        let table = kit::Table::new(("pages", self.name()), &columns);
        if !look.gallery && !(self.list.pages.is_empty() && self.list.folders.is_empty() && look.keep.is_empty()) {
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
            let place = Rect::from_x_y_ranges(across, rect.y_range());
            let mut row = ui.new_child(UiBuilder::new().id_salt("heads").max_rect(place));
            let open = self.head.and_then(|open| shown.iter().position(|col| *col == open));
            let heads = table.head(&mut row, open);
            let mut is_open = None;
            for (i, response) in heads {
                let col = shown[i];
                if response.clicked() {
                    self.find.clear();
                }
                menu(&response, 236.0, |ui| self.head_menu(ui, shell, col, &look));
                if Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response)) {
                    is_open = Some(col);
                }
            }
            if self.head != is_open {
                self.head = is_open;
                ui.ctx().request_repaint();
            }
        }
        let go = self.items(ui, shell, across, &look, &shown, &table);
        self.bar_for_several(ui, shell, body);
        self.rename_page(shell);
        go
    }

    fn items(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        across: Rangef,
        look: &Look,
        shown: &[Col],
        table: &kit::Table,
    ) -> Option<Go> {
        let cards = look.gallery;
        if cards {
            self.gallery.arrived(ui);
            ui.add_space(4.0);
        }
        let mut go = None;
        let plan = Plan::new(self.list.folders.len(), self.list.pages.len(), &self.list.groups, across, cards);
        if plan.count() == 0 && self.list.groups.is_empty() {
            self.nothing(ui, shell, look, &mut go);
            return go;
        }
        let body = ui.available_rect_before_wrap();
        let place = (self.name(), &self.folder, &self.view, cards);
        let mut area = ScrollArea::vertical().id_salt(("pages", place)).auto_shrink(false);
        let key = egui::Id::unique(("pages view", place));
        if let Some(i) = self.go_to.filter(|i| *i < plan.count()) {
            let (rect, view) = (plan.place(i), ui.data(|d| d.get_temp::<Rect>(key)).unwrap_or(body));
            // The head of a group comes along with its first page.
            let top = rect.min.y - if i == 0 || plan.columns > 1 { HEAD } else { 0.0 };
            if rect.min.y < view.min.y {
                area = area.vertical_scroll_offset(top.max(0.0));
            } else if rect.max.y > view.max.y {
                area = area.vertical_scroll_offset(rect.max.y - view.height() + 12.0);
            }
            self.stop = i;
            ui.memory_mut(|m| m.request_focus(self.row_id(i, cards)));
            self.go_to = None;
        }
        let bottom = if self.chosen.is_empty() { 32.0 } else { 92.0 };
        area.show_viewport(ui, |ui, view| {
            let origin = ui.max_rect().min.y;
            ui.data_mut(|d| d.insert_temp(key, view));
            ui.set_height(plan.total + bottom);
            ui.set_width(ui.available_width());
            let mut seen = Vec::new();
            for block in &plan.blocks {
                if let Some(i) = block.group
                    && block.top - HEAD < view.max.y
                    && block.top > view.min.y
                {
                    let rect = Rect::from_x_y_ranges(across, block.top - HEAD..=block.top);
                    self.group_head(ui, i, rect.translate(vec2(0.0, origin)), !cards);
                }
                seen.extend(block.within(view));
            }
            // Tab comes to one row. When it is out of sight, to the first that is not.
            let stop = if seen.contains(&self.stop) { self.stop } else { seen.first().copied().unwrap_or(0) };
            for i in seen {
                let rect = plan.place(i).translate(vec2(0.0, origin));
                let id = self.row_id(i, cards);
                let sense = if i == stop { Sense::click_and_drag() } else { Sense::CLICK | Sense::DRAG };
                let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
                let response = ui.interact(rect, id, sense);
                match i.checked_sub(plan.folders) {
                    None => self.folder(&mut child, shell, i, cards, &response, &mut go),
                    Some(page) => self.page(&mut child, shell, page, cards, &response, (shown, table)),
                }
                self.walk(&child, &response, i, &plan);
            }
        });
        go
    }

    fn nothing(&mut self, ui: &mut Ui, shell: &mut Shell, look: &Look, go: &mut Option<Go>) {
        above_empty(ui);
        if !self.filter.trim().is_empty() || !look.keep.is_empty() {
            let text = "Take some of them away to see more.";
            if empty(ui, "search", "Nothing fits these filters", text, Some(("close", "Clear the filters"))) {
                self.clear_filters(shell);
            }
            return;
        }
        if self.pinned {
            let text = "Pin a page from its menu, and it stays at hand here.";
            _ = empty(ui, "pin", "Nothing is pinned", text, None);
            return;
        }
        let (icon, title, text, action) = match self.scope.shelf {
            _ if self.scope.project.is_some() => {
                let title = if self.scope.shelf == Shelf::Notes { "No notes yet" } else { "No documents yet" };
                (icon_of(self.scope.shelf.kind()), title, "Pages that belong to this project stand here.", None)
            }
            _ if !self.folder.is_empty() => (
                "folder",
                "This folder is empty",
                "Drag pages onto it, or start a new one here.",
                Some(self.new_label()),
            ),
            Shelf::Notes => {
                let text = "Write something down, or drop Markdown files here.";
                ("notes", "No notes yet", text, Some(self.new_label()))
            }
            Shelf::Documents => {
                let text = "Start one, or drop Markdown files here.";
                ("documents", "No documents yet", text, Some(self.new_label()))
            }
        };
        if empty(ui, icon, title, text, action.map(|label| ("plus", label))) {
            *go = Some(Go::New);
        }
    }

    pub(super) fn new_label(&self) -> &'static str {
        if self.scope.shelf == Shelf::Documents { "New document" } else { "New note" }
    }

    fn group_head(&mut self, ui: &mut Ui, i: usize, rect: Rect, line: bool) {
        let t = theme();
        let group = self.list.groups[i].clone();
        let name = Txt::section(group.name.as_str()).galley(ui, rect.width() * 0.6);
        let count = Txt::detail(group.count.to_string()).even().galley(ui, 80.0);
        let y = rect.center().y + 3.0;
        let words = vec2(24.0 + name.size().x + 8.0 + count.size().x + 14.0, 28.0);
        let place = Rect::from_min_size(pos2(rect.min.x + 4.0, y - 14.0), words);
        let response = ui.interact(place, ui.scope_id().with(("group", &group.name)), Sense::click());
        response.widget_info(|| {
            let spoken = format!("{}, {}", group.name, group.count);
            WidgetInfo::selected(Role::Button, true, !group.folded, spoken)
        });
        ui.painter().rect_filled(place, CornerRadius::same(6), touch(&response));
        let icon = if group.folded { "chevron-right" } else { "chevron-down" };
        icons::paint(ui.painter(), icon, pos2(rect.min.x + 14.5, y), 12.0, t.faint, false);
        let mut x = rect.min.x + 28.0;
        ui.painter().galley(pos2(x, y - name.size().y / 2.0), name.clone(), t.text);
        x += name.size().x + 8.0;
        ui.painter().galley(pos2(x, y - count.size().y / 2.0 + 0.5), count, t.faint);
        if line {
            ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
        }
        kit::focus_ring(ui, &response, place, 6);
        if response.clicked() {
            turn(&mut self.folded, group.name);
        }
    }

    fn row_id(&self, i: usize, cards: bool) -> egui::Id {
        let of = self.name();
        match i.checked_sub(self.list.folders.len()) {
            None => egui::Id::unique(("folder row", of, &self.list.folders[i].0, cards)),
            Some(i) => egui::Id::unique(("page row", of, self.list.pages[i].as_str(), cards)),
        }
    }

    /// Moves the keyboard from one item to the next with the arrows. With Shift
    /// they pick what they pass.
    fn walk(&mut self, ui: &Ui, response: &Response, i: usize, plan: &Plan) {
        if !response.has_focus() {
            return;
        }
        self.stop = i;
        let (columns, count) = (plan.columns, plan.count());
        let filter = EventFilter { tab: false, horizontal_arrows: columns > 1, vertical_arrows: true, escape: false };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
        let shift = ui.input(|i| i.modifiers.shift_only());
        let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
        let pressed = |key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
        let to = if pressed(Key::ArrowDown) {
            plan.beside(i, false)
        } else if pressed(Key::ArrowUp) {
            plan.beside(i, true)
        } else if columns > 1 && pressed(Key::ArrowRight) {
            i + 1
        } else if columns > 1 && pressed(Key::ArrowLeft) {
            i.wrapping_sub(1)
        } else if pressed(Key::Home) {
            0
        } else if pressed(Key::End) {
            count - 1
        } else {
            return;
        };
        if to >= count {
            return;
        }
        let page = |i: usize| i.checked_sub(plan.folders).map(|i| self.list.pages[i].clone());
        if shift && let (Some(from), Some(to)) = (page(i), page(to)) {
            if self.chosen.is_empty() {
                self.anchor = Some(from);
            }
            self.extend_to(&to);
        }
        self.go_to = Some(to);
        ui.ctx().request_repaint();
    }

    fn folder(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        i: usize,
        cards: bool,
        response: &Response,
        go: &mut Option<Go>,
    ) {
        let t = theme();
        let (folder, count) = self.list.folders[i].clone();
        let shelf = self.scope.shelf;
        let (name, rect) = (name_of(&folder), response.rect);
        response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, name));
        let radius = if cards {
            raise(ui.painter(), rect, 8, t.menu, Level::One);
            ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, t.line_strong), StrokeKind::Inside);
            8
        } else {
            ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
            7
        };
        ui.painter().rect_filled(rect, CornerRadius::same(radius), touch(response));
        let pad = if cards { 13.0 } else { PAD };
        let y = rect.center().y;
        icons::paint(ui.painter(), "folder", pos2(rect.min.x + pad + 8.0, y), 16.0, t.muted, false);
        let has_menu = self.menu_of.as_ref() == Some(&folder);
        let over = ui.rect_contains_pointer(rect) || response.has_focus() || has_menu;
        let inner = Rect::from_min_max(pos2(rect.min.x + pad + 24.0, rect.min.y), rect.max - vec2(pad - 4.0, 0.0));
        let layout = Layout::right_to_left(Align::Center);
        let mut tools = ui.new_child(UiBuilder::new().max_rect(inner).layout(layout));
        let more = shy(&mut tools, over, IconBtn::new("more", "Folder menu").small());
        let title = Txt::new(name).medium().one_line().galley(ui, inner.width() - 60.0);
        let after = inner.min.x + title.size().x + 8.0;
        ui.painter().galley(pos2(inner.min.x, y - title.size().y / 2.0), title, t.text);
        if count > 0 {
            let count = Txt::detail(count.to_string()).even().galley(ui, 60.0);
            let x = if cards { rect.max.x - pad - count.size().x } else { after };
            if !(cards && (over || more.has_focus())) {
                ui.painter().galley(pos2(x, y - count.size().y / 2.0 + 0.5), count, t.faint);
            }
        }
        row_ring(ui, response, rect, radius);
        self.take_drop(ui, shell, shelf, &folder, rect);
        if response.clicked() {
            *go = Some(Go::Folder(folder.clone()));
        }
        menu(&more, 200.0, |ui| self.folder_menu(ui, shell, shelf, &folder, count));
        if Popup::is_id_open(ui.ctx(), Popup::default_response_id(&more)) {
            self.menu_of = Some(folder.clone());
        } else if has_menu {
            self.menu_of = None;
        }
        context(response, 200.0, |ui| self.folder_menu(ui, shell, shelf, &folder, count));
    }

    /// Moves pages that are dropped on a folder.
    pub(super) fn take_drop(&mut self, ui: &Ui, shell: &mut Shell, shelf: Shelf, folder: &str, rect: Rect) {
        if matches!(drag::hovering(ui, rect), Some(Dragged::Page(_))) {
            drag::paint_place(ui, rect, 7);
            if let Some(Dragged::Page(id)) = drag::take_drop(ui, rect) {
                move_pages(shell, &self.meant(&id), shelf, folder);
            }
        }
    }

    fn folder_menu(&mut self, ui: &mut Ui, shell: &mut Shell, shelf: Shelf, folder: &str, count: usize) {
        if Item::new("Rename").icon("edit").show(ui) {
            self.naming = Some(Naming::rename(shelf, folder));
        }
        if Item::new("New folder inside").icon("folder-add").show(ui) {
            self.naming = Some(Naming::new_in(shelf, folder));
        }
        menu_line(ui);
        let is_empty = count == 0 && children(&folders(shell, shelf), folder).is_empty();
        let label = if is_empty { "Remove" } else { "Remove when empty" };
        if Item::new(label).icon("trash").danger().enabled(is_empty).show(ui) {
            match shell.ws.pages.remove_empty_folder(shelf, folder) {
                Ok(()) => shell.toasts.info(format!("Removed the folder {}.", name_of(folder))),
                Err(_) => shell.toasts.error("This folder still holds files, so it was kept."),
            }
        }
    }

    fn page(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        i: usize,
        cards: bool,
        response: &Response,
        (shown, table): (&[Col], &kit::Table),
    ) {
        let Some(page) = self.list.pages.get(i).and_then(|id| shell.ws.pages.get(id)).cloned() else { return };
        let chosen = self.chosen.contains(&page.id);
        let rect = response.rect;
        let name = shown_title(shell, &page);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, chosen, &name));
        let held = matches!(drag::current(ui.ctx()), Some(Dragged::Page(id)) if id == page.id || (chosen && self.chosen.contains(&id)));
        if held {
            ui.set_opacity(drag::LEFT);
        }
        let boxed = ui.rect_contains_pointer(rect) || response.has_focus() || !self.chosen.is_empty();
        let mut ticked = false;
        if cards {
            let stand = Stand { chosen, boxed };
            self.gallery.paint(ui, shell, &page, self.list.lines.get(&page.id), response, stand);
            let corner = Rect::from_center_size(rect.right_top() + vec2(-22.0, 24.0), vec2(22.0, 22.0));
            select_box(ui, corner, chosen, boxed, &mut ticked);
            row_ring(ui, response, rect, 8);
        } else {
            ui.ctx().accesskit_node_builder(response.id, |node| node.set_role(egui::accesskit::Role::Row));
            let t = theme();
            let fill = if chosen { t.picked } else { touch(response) };
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
            ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
            for cell in table.cells(rect) {
                if shown[cell.column] == Col::Name {
                    let mark = Rect::from_center_size(cell.rect.left_center() + vec2(8.0, 0.0), vec2(22.0, 22.0));
                    if !select_box(ui, mark, chosen, boxed, &mut ticked) {
                        let sign = shell.sign(&reference(&page));
                        let icon = if page.journal.is_some() { "journal" } else { sign.icon };
                        let color = sign.color().unwrap_or(t.muted);
                        icons::paint(ui.painter(), icon, mark.center(), 16.0, color, false);
                    }
                    self.name_cell(ui, &page, &name, cell.rect);
                } else {
                    draw_cell(ui, shell, &page, shown[cell.column], cell.rect);
                }
            }
            row_ring(ui, response, rect, 7);
        }
        if ticked {
            self.toggle(&page.id);
        } else if response.clicked() {
            let (toggle, extend) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
            if toggle {
                self.toggle(&page.id);
            } else if extend {
                self.extend_to(&page.id);
            } else {
                shell.open(&reference(&page));
            }
        }
        if response.has_focus() {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
                delete(shell, &self.meant(&page.id));
            }
            if page.journal.is_none() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
                self.renaming = Some((page.id.clone(), page.title.clone(), true));
            }
        }
        let many = self.meant(&page.id).len();
        let words = if many > 1 { format!("{many} pages") } else { name };
        drag::begin(ui, response, Dragged::Page(page.id.clone()), &words);
        context(response, 220.0, |ui| self.page_menu(ui, shell, &page));
    }

    /// The title and after it the first words, or what the filter found.
    fn name_cell(&self, ui: &Ui, page: &Page, name: &str, rect: Rect) {
        let t = theme();
        let found = self.list.lines.get(&page.id);
        let mut end = rect.max.x;
        if page.pinned && !self.pinned {
            icons::paint(ui.painter(), "pin", pos2(end - 7.0, rect.center().y), 13.0, t.faint, false);
            end -= 20.0;
        }
        let left = rect.min.x + 24.0;
        let room = (end - left).max(0.0);
        let (text, in_line) = line_of(page, found);
        let in_title = found.map_or(&[][..], |found| &found.title);
        let most = if text.is_empty() || room < 260.0 { room } else { room * 0.62 };
        let title = Txt::new(name).medium().marks(in_title).one_line().galley(ui, most);
        let after = left + title.size().x + 9.0;
        ui.painter().galley(pos2(left, rect.center().y - title.size().y / 2.0), title, t.text);
        if end - after > 60.0 {
            let words = Rect::from_min_max(pos2(after, rect.min.y + 1.0), pos2(end, rect.max.y));
            Txt::detail(text).marks(in_line).paint_in(ui, words);
        }
    }

    fn page_menu(&mut self, ui: &mut Ui, shell: &mut Shell, page: &Page) {
        let ids = self.meant(&page.id);
        if ids.len() > 1 {
            menu_title(ui, &format!("{} pages", ids.len()));
        } else {
            if Item::new("Open").icon(icon_of(page.shelf.kind())).show(ui) {
                shell.open(&reference(page));
            }
            if Item::new("Open in a new tab").icon("external").show(ui)
                && let Some(route) = shell.route_to(&reference(page))
            {
                shell.run(Cmd::OpenTab(route));
            }
            if page.journal.is_none() && Item::new("Rename").icon("edit").keys("F2").show(ui) {
                self.renaming = Some((page.id.clone(), page.title.clone(), true));
            }
            if page.journal.is_none() && Item::new("Duplicate").icon("duplicate").show(ui) {
                super::common::duplicate(shell, &page.id);
            }
            if Item::new("Select").icon("check").show(ui) {
                self.toggle(&page.id);
            }
        }
        let (icon, label) = if page.pinned { ("pin-off", "Unpin") } else { ("pin", "Pin to the sidebar") };
        if Item::new(label).icon(icon).show(ui) {
            pin(shell, &ids, !page.pinned);
        }
        menu_line(ui);
        for (icon, label) in [("folder-open", "Move to"), ("tag", "Tags"), ("projects", "Project")] {
            if Item::new(label).icon(icon).show(ui) {
                self.chosen = ids.iter().cloned().collect();
                self.ask = Some(label);
            }
        }
        menu_line(ui);
        if Item::new("Delete").icon("trash").danger().keys("Del").show(ui) {
            delete(shell, &ids);
        }
    }

    fn rename_page(&mut self, shell: &mut Shell) {
        let Some((id, text, fresh)) = &mut self.renaming else { return };
        let ctx = shell.ctx.clone();
        let (mut accepted, mut cancelled) = (false, false);
        let open = Dialog::new("page name", "Rename").width(360.0).show(&ctx, |ui| {
            let field = Field::new("page name", "Title");
            let own = field.id();
            let response = field.show(ui, text);
            if std::mem::take(fresh) {
                kit::focus(ui.ctx(), own, text);
            }
            accepted = submitted(ui, &response);
            ui.add_space(18.0);
            ui.allocate_ui(vec2(ui.available_width(), 30.0), |ui| {
                right(ui, |ui| {
                    accepted |= Btn::primary("Rename").enabled(!text.trim().is_empty()).show(ui).clicked();
                    cancelled = Btn::secondary("Cancel").show(ui).clicked();
                });
            });
        });
        let accepted = accepted && !text.trim().is_empty();
        if accepted {
            let (id, text) = (id.clone(), text.trim().to_string());
            shell.ws.pages.rename(&id, &text, &shell.ws.writer);
        }
        if accepted || cancelled || !open {
            self.renaming = None;
        }
    }

    /// What can be done with all selected pages.
    fn bar_for_several(&mut self, ui: &Ui, shell: &mut Shell, body: Rect) {
        if self.chosen.is_empty() {
            self.ask = None;
            return;
        }
        let ids = self.in_order();
        let narrow = body.width() < 560.0;
        let area = Area::new(egui::Id::unique(("several", self.name())))
            .order(Order::Middle)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(body.center().x, body.max.y - 24.0))
            .constrain_to(body);
        let bar = area.show(ui.ctx(), |ui| {
            raised_frame(ui, Margin::symmetric(8, 6), 10, Level::Two, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(8.0);
                    Txt::control(format!("{} selected", ids.len())).show(ui);
                    ui.add_space(8.0);
                    let button = |ui: &mut Ui, icon: &str, label: &str| {
                        if narrow { IconBtn::new(icon, label).show(ui) } else { Btn::plain(label).icon(icon).show(ui) }
                    };
                    let shown = button(ui, "folder-open", "Move to");
                    self.open_asked("Move to", &shown);
                    menu(&shown, 230.0, |ui| move_menu(ui, shell, &ids));
                    let shown = button(ui, "tag", "Tags");
                    self.open_asked("Tags", &shown);
                    popover(&shown, 220.0, |ui| tag_menu(ui, shell, &ids, &mut self.new_tag));
                    let shown = button(ui, "projects", "Project");
                    self.open_asked("Project", &shown);
                    menu(&shown, 220.0, |ui| project_menu(ui, shell, &ids));
                    if button(ui, "trash", "Delete").clicked() {
                        delete(shell, &ids);
                    }
                    let close = IconBtn::new("close", "Clear the selection").keys("Esc").small().show(ui);
                    if close.clicked() {
                        self.chosen.clear();
                    }
                });
            });
        });
        shell.toasts.lift = bar.response.rect.height() + 32.0;
    }

    fn open_asked(&mut self, label: &str, button: &Response) {
        if self.ask == Some(label) {
            self.ask = None;
            Popup::open_id(&button.ctx, Popup::default_response_id(button));
        }
    }
}

/// Something that pages can be kept by.
#[derive(Clone, Debug, PartialEq)]
enum Kept {
    Project(Option<Id>),
    Tag(String),
    Folder(String),
}

impl Kept {
    fn is_in(&self, keep: &Keep) -> bool {
        match self {
            Self::Project(id) => keep.projects.contains(id),
            Self::Tag(tag) => keep.tags.contains(tag),
            Self::Folder(folder) => keep.folders.contains(folder),
        }
    }

    fn turn(self, keep: &mut Keep) {
        match self {
            Self::Project(id) => turn(&mut keep.projects, id),
            Self::Tag(tag) => turn(&mut keep.tags, tag),
            Self::Folder(folder) => turn(&mut keep.folders, folder),
        }
    }
}

fn value_row(ui: &mut Ui, shell: &Shell, value: &Kept, words: &str, count: usize, on: bool) -> bool {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), kit::MENU_ROW), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, words));
    if response.gained_focus() {
        response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), t.chosen);
    }
    let y = rect.center().y;
    let mark = Rect::from_center_size(pos2(rect.min.x + 14.5, y), vec2(13.0, 13.0));
    if on {
        ui.painter().rect_filled(mark, CornerRadius::same(4), t.text);
        icons::paint(ui.painter(), "check", mark.center(), 10.0, t.canvas, true);
    } else {
        ui.painter().rect_stroke(mark, CornerRadius::same(4), Stroke::new(1.2, t.box_line), StrokeKind::Inside);
    }
    let count = Txt::detail(count.to_string()).even().galley(ui, 60.0);
    let end = rect.max.x - 8.0 - count.size().x;
    ui.painter().galley(pos2(end, y - count.size().y / 2.0), count, t.faint);
    let place = Rect::from_min_max(pos2(rect.min.x + 30.0, rect.min.y), pos2(end - 8.0, rect.max.y));
    match value {
        Kept::Tag(tag) => {
            let layout = Layout::left_to_right(Align::Center);
            tag_chip(&mut ui.new_child(UiBuilder::new().max_rect(place).layout(layout)), words, tag_tint(tag));
        }
        Kept::Project(Some(id)) if shell.ws.project(Some(id)).is_some() => {
            let color = shell.ws.project(Some(id)).map_or(t.muted, |p| t.tint(p.color).solid);
            let dot = Rect::from_center_size(pos2(place.min.x + 4.0, y), vec2(8.0, 8.0));
            ui.painter().rect_filled(dot, CornerRadius::same(3), color);
            Txt::new(words).one_line().paint_in(ui, place.with_min_x(place.min.x + 15.0));
        }
        _ => _ = Txt::new(words).one_line().paint_in(ui, place),
    }
    row_ring(ui, &response, rect, 6);
    response.clicked()
}

/// A cell of a row, but for its name.
fn draw_cell(ui: &mut Ui, shell: &Shell, page: &Page, col: Col, rect: Rect) {
    let t = theme();
    let quiet = |text: String| Txt::new(text).size(13.0).muted().one_line();
    match col {
        Col::Name => {}
        Col::Project => {
            if let Some(project) = shell.ws.project(page.project.as_ref()) {
                project_name(ui, rect, named(&project.name), t.tint(project.color).solid);
            }
        }
        Col::Tags => {
            let layout = Layout::left_to_right(Align::Center);
            let mut row = ui.new_child(UiBuilder::new().id_salt("tags").max_rect(rect).layout(layout));
            row.spacing_mut().item_spacing.x = 5.0;
            for (i, tag) in page.all_tags.iter().enumerate() {
                let left = page.all_tags.len() - i;
                let more = if left > 1 { 24.0 } else { 0.0 };
                if tag_width(ui, tag) + more > row.available_width() && i > 0 {
                    Txt::detail(format!("+{left}")).show(&mut row);
                    break;
                }
                tag_chip(&mut row, tag, tag_tint(tag));
            }
        }
        Col::Changed => _ = quiet(when(shell, page.updated)).even().paint_in(ui, rect),
        Col::Made => _ = quiet(when(shell, page.created)).even().paint_in(ui, rect),
        Col::Date => {
            if let Some(day) = page.journal {
                quiet(short_date(day, shell.today)).even().paint_in(ui, rect);
            }
        }
        Col::Folder => _ = quiet(name_of(&page.folder).to_string()).paint_in(ui, rect),
        Col::Words => {
            let words = quiet(page.words.to_string()).even().galley(ui, rect.width());
            let at = pos2(rect.max.x - words.size().x, rect.center().y - words.size().y / 2.0);
            ui.painter().galley(at, words, t.muted);
        }
    }
}

/// The box that selects a page. Returns whether it can be seen.
fn select_box(ui: &mut Ui, rect: Rect, chosen: bool, shown: bool, clicked: &mut bool) -> bool {
    let mut child = ui.new_child(UiBuilder::new().id_salt("select").max_rect(rect));
    let shown = shown || child.memory(|m| m.has_focus(child.next_auto_id()));
    if !shown {
        child.set_opacity(0.0);
    }
    *clicked = pick_box(&mut child, chosen, "Select").clicked();
    shown
}

pub(super) fn pin(shell: &mut Shell, ids: &[Id], pinned: bool) {
    for id in ids {
        if let Some(page) = shell.ws.pages.get(id).filter(|page| page.pinned != pinned).map(reference) {
            shell.set_favorite(&page, pinned);
        }
    }
}

fn delete(shell: &mut Shell, ids: &[Id]) {
    let what = ids.iter().filter_map(|id| shell.ws.pages.get(id)).map(reference).collect();
    shell.run(Cmd::Delete(what));
}

/// The first words of a page, or what the filter found in it.
fn line_of<'a>(page: &'a Page, found: Option<&'a Found>) -> (&'a str, &'a [Range<usize>]) {
    let Some(found) = found.filter(|found| !found.line.is_empty()) else {
        return (without_tags(page, &page.excerpt), &[]);
    };
    let short = without_tags(page, &found.line);
    let is_shown = found.in_line.iter().all(|mark| mark.end <= short.len());
    (if is_shown { short } else { &found.line }, &found.in_line)
}

/// The text without the tags at its end, which stand on their own beside it.
fn without_tags<'a>(page: &Page, text: &'a str) -> &'a str {
    let mut text = text.trim_end();
    while let Some(at) = text.rfind(char::is_whitespace).map(|at| at + 1).or((!text.is_empty()).then_some(0))
        && let Some(tag) = text[at..].strip_prefix('#')
        && page.all_tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    {
        text = text[..at].trim_end_matches([' ', '·']);
    }
    text
}

// Making the list

/// What pages are put in order by. Nothing comes last, whatever the direction.
#[derive(Clone, PartialEq, PartialOrd)]
enum Rank {
    Words(Vec<(u64, String)>),
    Number(i64),
    Nothing,
}

fn rank(shell: &Shell, page: &Page, col: Col) -> Rank {
    let words = |text: &str| if text.is_empty() { Rank::Nothing } else { Rank::Words(natural(text)) };
    match col {
        Col::Name => Rank::Words(natural(&page.title)),
        Col::Project => shell.ws.project(page.project.as_ref()).map_or(Rank::Nothing, |p| words(named(&p.name))),
        Col::Tags => page.all_tags.first().map_or(Rank::Nothing, |tag| words(tag)),
        Col::Folder => words(&page.folder),
        Col::Changed => Rank::Number(page.updated.as_microsecond()),
        Col::Made => Rank::Number(page.created.as_microsecond()),
        Col::Words => Rank::Number(page.words as i64),
        Col::Date => page.journal.map_or(Rank::Nothing, |day| {
            Rank::Number(i64::from(day.year()) * 10_000 + i64::from(day.month()) * 100 + i64::from(day.day()))
        }),
    }
}

fn compare(a: &Rank, b: &Rank, up: bool) -> Ordering {
    match (a, b) {
        (Rank::Nothing, Rank::Nothing) => Ordering::Equal,
        (Rank::Nothing, _) => Ordering::Greater,
        (_, Rank::Nothing) => Ordering::Less,
        _ => {
            let order = a.partial_cmp(b).unwrap_or(Ordering::Equal);
            if up { order } else { order.reverse() }
        }
    }
}

/// The name of the group that a page is in.
fn group_name(shell: &Shell, page: &Page, by: Col) -> String {
    let first = shell.config.first_weekday();
    match by {
        Col::Project => shell.ws.project(page.project.as_ref()).map_or("No project", |p| named(&p.name)).into(),
        Col::Tags => page.all_tags.first().cloned().unwrap_or_else(|| "No tag".into()),
        Col::Folder if page.folder.is_empty() => "No folder".into(),
        Col::Folder => page.folder.replace('/', " / "),
        Col::Made => group_of(time::local(page.created).date(), shell.today, first),
        _ => group_of(time::local(page.updated).date(), shell.today, first),
    }
}

fn build(shell: &mut Shell, key: &Wanted) -> List {
    let Wanted { scope, look, folder, .. } = key;
    let filtered = !key.filter.is_empty() || !look.keep.is_empty() || key.pinned;
    // Notes stand together whatever their folder, documents as they lie.
    let deep = filtered || scope.shelf != Shelf::Documents;
    let in_scope = |p: &Page| {
        p.shelf == scope.shelf && (scope.project.is_none() || p.project == scope.project) && (!key.pinned || p.pinned)
    };
    let here = |p: &Page| p.folder == *folder || (deep && (folder.is_empty() || is_in(&p.folder, folder)));
    let keep = &look.keep;
    let mut list = List::default();
    let (mut tags, mut projects, mut places) = (HashMap::new(), HashMap::new(), HashMap::new());
    // The folders of documents stand in the list, but all of them are counted.
    let counted = |p: &&Page| in_scope(p) && (folder.is_empty() || is_in(&p.folder, folder));
    for page in shell.ws.pages.iter().filter(counted) {
        for tag in &page.all_tags {
            tags.entry(tag.to_lowercase()).or_insert((tag.clone(), 0)).1 += 1;
        }
        *projects.entry(project_of(shell, page)).or_insert(0) += 1;
        *places.entry(page.folder.clone()).or_insert(0) += 1;
    }
    list.tags = tags.into_values().collect();
    list.tags.sort_by(|a, b| (b.1, a.0.to_lowercase()).cmp(&(a.1, b.0.to_lowercase())));
    list.projects = projects.into_iter().collect();
    let name = |id: &Option<Id>| shell.ws.project(id.as_ref()).map(|p| p.name.to_lowercase());
    list.projects.sort_by_key(|(id, _)| (id.is_none(), name(id), id.clone()));
    if places.keys().any(|place| !place.is_empty()) {
        list.places = places.into_iter().collect();
        list.places.sort_by_key(|(place, _)| (place.is_empty(), place.to_lowercase()));
    }
    let fits = |shell: &Shell, p: &Page| in_scope(p) && here(p) && is_kept(shell, keep, p);
    if !key.filter.is_empty() {
        for hit in search(&mut shell.ws, &key.filter, 5_000) {
            if matches!(hit.target.kind, RefKind::Note | RefKind::Document)
                && shell.ws.pages.get(&hit.target.id).is_some_and(|p| fits(shell, p))
            {
                let found = Found { title: hit.title_marks, line: hit.snippet, in_line: hit.snippet_marks };
                list.lines.insert(hit.target.id.clone(), found);
                list.pages.push(hit.target.id);
            }
        }
        return list;
    }
    let group = look.group.filter(|by| !(look.gallery && by.is_time()));
    let mut pages: Vec<(Option<Rank>, Rank, &Page)> = shell
        .ws
        .pages
        .iter()
        .filter(|p| fits(shell, p))
        .map(|p| (group.map(|by| rank(shell, p, by)), rank(shell, p, look.sort), p))
        .collect();
    let by_day = group.is_some_and(Col::is_time);
    pages.sort_by(|a, b| {
        let groups = match (&a.0, &b.0) {
            // Days are in order already when the pages are sorted by them.
            (Some(one), Some(other)) if group != Some(look.sort) => {
                if by_day {
                    let day = |p: &Page| group.map(|by| group_name(shell, p, by));
                    if day(a.2) == day(b.2) { Ordering::Equal } else { compare(one, other, false) }
                } else {
                    compare(one, other, true)
                }
            }
            _ => Ordering::Equal,
        };
        groups.then_with(|| compare(&a.1, &b.1, look.up)).then_with(|| {
            let order = a.2.updated.cmp(&b.2.updated).reverse();
            order.then_with(|| b.2.id.cmp(&a.2.id))
        })
    });
    for (_, _, page) in pages {
        if let Some(by) = group {
            let name = group_name(shell, page, by);
            if list.groups.last().is_none_or(|group| group.name != name) {
                let at = list.pages.len();
                let folded = key.folded.contains(&name);
                list.groups.push(Group { name, count: 0, folded, range: at..at });
            }
            let Some(group) = list.groups.last_mut() else { continue };
            group.count += 1;
            if group.folded {
                continue;
            }
            group.range.end += 1;
        }
        list.pages.push(page.id.clone());
    }
    if !filtered && scope.project.is_none() {
        list.folders = folders_in(shell, scope.shelf, folder);
    }
    list
}

/// The project of a page, when there still is one.
fn project_of(shell: &Shell, page: &Page) -> Option<Id> {
    page.project.clone().filter(|id| shell.ws.project(Some(id)).is_some())
}

fn is_kept(shell: &Shell, keep: &Keep, p: &Page) -> bool {
    (keep.projects.is_empty() || keep.projects.contains(&project_of(shell, p)))
        && (keep.tags.is_empty() || keep.tags.iter().any(|tag| p.all_tags.iter().any(|t| t.eq_ignore_ascii_case(tag))))
        && (keep.folders.is_empty() || keep.folders.contains(&p.folder))
}

/// The folders right in another one, and how many pages each has.
fn folders_in(shell: &Shell, shelf: Shelf, folder: &str) -> Vec<(String, usize)> {
    let count = |folder: String| {
        let inside = |p: &&Page| p.shelf == shelf && !p.folder.is_empty() && is_in(&p.folder, &folder);
        (folder.clone(), shell.ws.pages.iter().filter(inside).count())
    };
    let shown = |folder: &String| shelf != Shelf::Notes || folder != JOURNAL;
    children(&folders(shell, shelf), folder).into_iter().filter(shown).map(count).collect()
}

/// A key that puts "Part 2" before "Part 10".
fn natural(title: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let (mut number, mut text) = (None::<u64>, String::new());
    for c in title.to_lowercase().chars() {
        match c.to_digit(10) {
            Some(digit) => {
                if !text.is_empty() {
                    out.push((u64::MAX, std::mem::take(&mut text)));
                }
                number = Some(number.unwrap_or(0).saturating_mul(10).saturating_add(digit.into()));
            }
            None => {
                if let Some(number) = number.take() {
                    out.push((number, String::new()));
                }
                text.push(c);
            }
        }
    }
    out.extend(number.map(|number| (number, String::new())));
    if !text.is_empty() {
        out.push((u64::MAX, text));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part of another page that has the table in it.
    struct Part(crate::app::App, Table);

    impl eframe::App for Part {
        fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
            self.1.show(ui, &mut self.0.shell, |_| {});
        }
    }

    #[test]
    fn a_table_of_a_project_has_only_its_pages() {
        use core_model::config::Config;
        use core_model::projects::{Project, Tint};
        use core_model::store::Writer;
        use egui_kittest::kittest::Queryable;
        let dir = core_model::fsx::scratch("table-scoped");
        let mut ws = core_model::Workspace::open(&dir.join("workspace"), Writer::inline()).unwrap();
        let garden = ws.put("Add project", Project::new("Garden", Tint::Green));
        for title in ["Beds", "Hedge", "Bread"] {
            let id = ws.pages.create(Shelf::Notes, "", title, "");
            ws.pages.edit(&id, |p| p.project = (title != "Bread").then(|| garden.clone()));
        }
        let table = Table::scoped(Shelf::Notes, Some(garden));
        let path = dir.join("config.json");
        let mut h = egui_kittest::Harness::builder().with_size([900.0, 600.0]).build_eframe(|cc| {
            let config = Config { reduce_motion: true, welcomed: true, ..Config::default() };
            Part(crate::app::App::new(&cc.egui_ctx, ws, config, path, Default::default()), table)
        });
        h.run_ok();
        assert!(h.query_by_label("Beds").is_some() && h.query_by_label("Hedge").is_some());
        assert!(h.query_by_label("Bread").is_none());
        h.get_by_label("Hedge").click();
        h.run_ok();
        let asked = h.state_mut().0.shell.take_commands();
        assert!(asked.iter().any(|cmd| matches!(cmd, Cmd::Open(_) | Cmd::Go(_))), "{asked:?}");
    }

    #[test]
    fn numbers_in_titles_count_as_numbers() {
        let mut titles = ["Part 10", "part 2", "Part", "Åre", "2 things", "10 things"];
        titles.sort_by_key(|t| natural(t));
        assert_eq!(titles, ["2 things", "10 things", "Part", "part 2", "Part 10", "Åre"]);
    }

    #[test]
    fn nothing_comes_last_in_both_directions() {
        let (some, none) = (Rank::Number(1), Rank::Nothing);
        assert_eq!([compare(&some, &none, true), compare(&some, &none, false)], [Ordering::Less; 2]);
        assert_eq!(compare(&some, &Rank::Number(2), false), Ordering::Greater);
    }

    #[test]
    fn tags_at_the_end_of_a_line_are_shown_once() {
        let mut ws =
            core_model::Workspace::open(&core_model::fsx::scratch("table-line"), core_model::store::Writer::inline())
                .unwrap();
        let id = ws.pages.create(Shelf::Notes, "", "Oak", "strong wood #tree");
        let page = ws.pages.get(&id).unwrap();
        let found = |part: &str| {
            let line = "strong wood #tree".to_string();
            let mark = line.find(part).map(|at| at..at + part.len()).unwrap();
            Found { title: Vec::new(), line, in_line: vec![mark] }
        };
        assert_eq!(line_of(page, None).0, "strong wood");
        assert_eq!(line_of(page, Some(&found("wood"))).0, "strong wood");
        assert_eq!(line_of(page, Some(&found("tree"))).0, "strong wood #tree", "it is what was found");
    }
}
