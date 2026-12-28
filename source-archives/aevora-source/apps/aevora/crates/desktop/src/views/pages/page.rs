use super::actions;
use super::buffer::{self, Sel};
use super::common::{
    self, canvas_called, move_menu, open_outside, project_menu, reference, set_project, shelf_name, tag_menu,
};
use super::editor::{self, Around, Editor, Goal, Happened};
use super::find::Find;
use super::handles::{self, Handles};
use super::highlight::{Kind, Look};
use super::history::{Past, Versions};
use super::images::{self, Images, Place};
use super::inspector::{Facts, Tab};
use super::menus::{Choice, Menus, selection_bar};
use super::plain::{self, Plain};
use crate::files::{Ask, Pick};
use crate::icons;
use crate::kit::{
    Answer, Btn, IconBtn, Item, Property, Txt, above_empty, confirm, context, empty, focus_ring, icon_menu, menu,
    menu_line, popover, property, right, submenu, under_bar,
};
use crate::parts::project_share;
use crate::route::{self, Route};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::{View, inspector_button, path};
use core_model::history::Author;
use core_model::import::{self, PageFormat};
use core_model::pages::{Page, Shelf};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::{Id, Ref, RefKind, fsx, markdown};
use eframe::egui;
use egui::{Color32, Event, Key, Modifiers, Rect, Role, ScrollArea, Sense, TextEdit, Ui, WidgetInfo, pos2, vec2};
use jiff::civil::Date;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The widest a line of text gets, and with the setting "Wide".
const COLUMN: f32 = 700.0;
const WIDE: f32 = 1100.0;
/// Texts up to this size go to the workspace with every change, longer ones
/// after a short pause.
const SHORT: usize = 48 * 1024;
const PAUSE: f64 = 0.35;
/// How long a longer text waits at most while typing goes on.
const LONGEST: f64 = 2.0;
const UNTITLED: &str = "Untitled";

/// One note or document, to read and to write.
#[derive(Default)]
pub struct PageView {
    open: Option<Open>,
    images: Images,
    /// Where the cursor and the window were on pages that were open before.
    places: HashMap<Id, (Sel, f32)>,
    pub(super) facts: Facts,
    pub(super) tab: Tab,
    pub(super) versions: Versions,
    /// An earlier text that is read in the place of the page.
    pub(super) past: Option<Past>,
}

type Part<'a> = &'a mut dyn FnMut(&mut Ui, &mut Shell);

/// What stands around the text. The journal has its own.
#[derive(Default)]
pub(super) struct Dress<'a> {
    pub head: Option<Part<'a>>,
    pub foot: Option<Part<'a>>,
    pub hint: Option<&'a str>,
}

pub(super) struct Open {
    pub id: Id,
    /// The page of this day is made when something is written.
    pub day: Option<Date>,
    /// Where the page was last, in case it is removed outside.
    home: (Shelf, String),
    place: Place,
    pub editor: Editor,
    plain: Option<Plain>,
    title: String,
    /// The title is being typed and not taken over yet.
    naming: bool,
    title_last_row: bool,
    /// The version of the page that `base` is from.
    rev: u64,
    /// The text as the workspace had it last.
    base: Arc<str>,
    /// The version of the text that the workspace has.
    saved: u64,
    changed_at: f64,
    /// Since when a text waits to go to the workspace.
    waiting: Option<f64>,
    /// The last step of the workspace that is older than the text here.
    step: u64,
    /// Just made, and gone again when it is empty in the end.
    fresh: bool,
    start: Option<Start>,
    scroll: Option<f32>,
    scrolled: f32,
    pub find: Find,
    pub(super) menus: Menus,
    pub tag: String,
    /// Keys of the last frame that wait for a menu to open.
    later: Vec<Event>,
    missing: Option<String>,
    touched: bool,
    /// The frame in which it was put away.
    left: Option<u64>,
    /// How many boxes of this version are ticked, and how many there are.
    boxes: (u64, usize, usize),
    pub(super) handles: Handles,
}

const RESTORED: &str = "Restored. Undo brings the newer text back.";

#[derive(Clone, Copy, PartialEq)]
enum Start {
    Title,
}

impl Open {
    fn new(shell: &mut Shell, id: &Id, place: Option<(Sel, f32)>) -> Option<Self> {
        let base = shell.ws.pages.body(id)?;
        let page = shell.ws.pages.get(id)?;
        let plain = plain::is_needed(&base).then(|| Plain::new(base.clone()));
        let text = if plain.is_some() { "" } else { &base };
        let mut editor = Editor::new(egui::Id::unique(("page text", id.as_str())), text);
        let fresh = shell.fresh.take_if(|new| new == id).is_some();
        if let Some((sel, _)) = place {
            let len = editor.doc.buffer().len();
            editor.doc.sel = Sel {
                anchor: editor.doc.buffer().snap(sel.anchor.min(len)),
                head: editor.doc.buffer().snap(sel.head.min(len)),
            };
        }
        let mut open = Self {
            id: id.clone(),
            day: None,
            home: (page.shelf, page.folder.clone()),
            place: Place::new(&shell.ws, page.path()),
            title: shown_title(page),
            rev: page.rev,
            saved: editor.doc.version,
            editor,
            plain,
            naming: false,
            title_last_row: true,
            base,
            changed_at: 0.0,
            waiting: None,
            step: shell.ws.last_step(),
            fresh,
            start: fresh.then_some(Start::Title),
            scroll: place.map(|p| p.1),
            scrolled: 0.0,
            find: Find::default(),
            menus: Menus::default(),
            tag: String::new(),
            later: Vec::new(),
            missing: None,
            touched: place.is_some(),
            left: None,
            boxes: (u64::MAX, 0, 0),
            handles: Handles::default(),
        };
        open.take_steps(shell);
        Some(open)
    }

    /// A day in the journal with nothing written yet.
    fn blank(shell: &Shell, day: Date) -> Self {
        let id = Id::new("day");
        let editor = Editor::new(egui::Id::unique(("page text", day.to_string())), "");
        Self {
            day: Some(day),
            home: (Shelf::Notes, core_model::pages::JOURNAL.into()),
            place: Place::new(&shell.ws, &shell.ws.root().join("notes/Journal/day.md")),
            title: String::new(),
            rev: 0,
            saved: editor.doc.version,
            editor,
            plain: None,
            naming: false,
            title_last_row: true,
            base: "".into(),
            changed_at: 0.0,
            waiting: None,
            step: shell.ws.last_step(),
            fresh: false,
            start: None,
            scroll: None,
            scrolled: 0.0,
            find: Find::default(),
            menus: Menus::default(),
            tag: String::new(),
            later: Vec::new(),
            missing: None,
            touched: false,
            left: None,
            boxes: (u64::MAX, 0, 0),
            handles: Handles::default(),
            id,
        }
    }

    fn title_id(&self) -> egui::Id {
        egui::Id::unique(("page title", self.id.as_str()))
    }

    /// Hands the text to the workspace, which saves it.
    pub fn hand_over(&mut self, shell: &mut Shell) {
        if self.saved == self.editor.doc.version || self.plain.is_some() {
            return;
        }
        self.catch_up(shell);
        self.waiting = None;
        if self.saved == self.editor.doc.version {
            return;
        }
        self.saved = self.editor.doc.version;
        if let Some(day) = self.day.take() {
            self.id = shell.ws.pages.create_journal(day, self.editor.doc.text());
            if let Some(page) = shell.ws.pages.get(&self.id) {
                (self.title, self.place) = (page.title.clone(), Place::new(&shell.ws, page.path()));
            }
        }
        if shell.ws.pages.get(&self.id).is_none() {
            let (shelf, folder) = &self.home;
            shell.ws.pages.create(*shelf, folder, &self.title, self.editor.doc.text());
            return shell.toasts.error("This page was removed outside the app. What was typed is kept as a new page.");
        }
        shell.ws.pages.set_body(&self.id, self.editor.doc.text(), Author::You);
        self.step = shell.ws.last_step();
        if let Some(page) = shell.ws.pages.get(&self.id) {
            self.rev = page.rev;
        }
        if let Some(body) = shell.ws.pages.body(&self.id) {
            self.base = body;
        }
    }

    /// Hands the text over now, or a little later when it is long.
    fn keep(&mut self, ui: &Ui, shell: &mut Shell, changed: bool) {
        let now = ui.input(|i| i.time);
        if changed {
            self.changed_at = now;
        }
        if self.saved == self.editor.doc.version || self.editor.is_composing() {
            return;
        }
        let waited = now - self.changed_at;
        let too_long = now - *self.waiting.get_or_insert(now) >= LONGEST;
        if too_long || waited >= PAUSE || self.editor.doc.buffer().len() <= SHORT {
            self.hand_over(shell);
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(PAUSE - waited));
        }
    }

    /// Takes in what something else did to the page.
    fn catch_up(&mut self, shell: &mut Shell) {
        let Some(page) = shell.ws.pages.get(&self.id) else { return };
        if page.rev == self.rev {
            return;
        }
        let (rev, title) = (page.rev, page.title.clone());
        self.home = (page.shelf, page.folder.clone());
        self.place = Place::new(&shell.ws, page.path());
        if !self.naming {
            self.title = shown_title(page);
        }
        let Some(body) = shell.ws.pages.body(&self.id) else { return };
        self.rev = rev;
        if body == self.base {
            return;
        }
        if plain::is_needed(&body) || self.plain.is_some() {
            self.plain = Some(Plain::new(body.clone()));
        } else if self.saved == self.editor.doc.version {
            self.editor.doc.take_over(&body);
            self.saved = self.editor.doc.version;
        } else if let Some(both) = buffer::merge(&self.base, self.editor.doc.text(), &body) {
            self.editor.doc.take_over(&both);
        } else {
            let mine = self.editor.doc.text().to_string();
            let (shelf, folder) = &self.home;
            shell.ws.pages.create(*shelf, folder, &format!("{title} (what was typed here)"), &mine);
            shell.toasts.error("This page changed outside the app at the same place. Both versions are kept.");
            self.editor.doc.take_over(&body);
            self.saved = self.editor.doc.version;
        }
        self.base = body;
    }

    /// Leaves the steps back to the next time that the page is opened.
    fn keep_steps(&mut self, shell: &mut Shell) {
        let steps = self.editor.doc.take_steps();
        if !steps.is_empty() && self.day.is_none() {
            shell.steps.keep(&self.id, steps, self.editor.doc.text().into());
        }
    }

    /// Takes them again when the page did not go after all.
    fn take_steps(&mut self, shell: &mut Shell) {
        if let Some((steps, was)) = shell.steps.take(&self.id).filter(|_| self.plain.is_none()) {
            self.editor.doc.go_on(steps, &was);
        }
    }

    /// Brings everything that was typed into the page.
    fn settle(&mut self, shell: &mut Shell) {
        let now = shell.ctx.input(|i| i.time);
        self.editor.settle(std::mem::take(&mut self.later), now);
        self.name(shell);
        self.hand_over(shell);
    }

    /// Gives the page the title that was typed.
    fn name(&mut self, shell: &mut Shell) {
        if !std::mem::take(&mut self.naming) {
            return;
        }
        self.hand_over(shell);
        let changed = shell.ws.pages.rename(&self.id, &self.title, &shell.ws.writer);
        if !changed.is_empty() {
            let s = if changed.len() == 1 { "" } else { "s" };
            shell.toasts.info(format!("Links in {} page{s} follow the new title.", changed.len()));
        }
        self.catch_up(shell);
        if let Some(page) = shell.ws.pages.get(&self.id) {
            self.title = shown_title(page);
        }
    }

    fn is_untouched(&self, shell: &Shell) -> bool {
        self.fresh
            && self.editor.doc.text().trim().is_empty()
            && shell.ws.pages.get(&self.id).is_some_and(|p| p.title == UNTITLED && p.tags.is_empty() && !p.pinned)
    }

    /// Puts an earlier text back. It is one step that can be undone.
    pub fn restore(&mut self, ui: &Ui, shell: &mut Shell, text: &str) {
        if self.plain.is_some() {
            if shell.ws.pages.set_body(&self.id, text, Author::You)
                && let Some(open) = Self::new(shell, &self.id.clone(), None)
            {
                *self = open;
                shell.toasts.info("Restored. The newer text is in the history.");
            }
            return;
        }
        let all = 0..self.editor.doc.buffer().len();
        self.editor.apply(&buffer::Change::one(all, text, Sel::at(0)), ui.input(|i| i.time));
        self.hand_over(shell);
        shell.toasts.info(RESTORED);
    }

    /// How many boxes are ticked, and how many there are.
    fn boxes(&mut self) -> (usize, usize) {
        let doc = &self.editor.doc;
        if self.boxes.0 != doc.version {
            let ticked = doc.lines().iter().filter_map(|line| match line.kind {
                Kind::Todo(ticked) => Some(ticked),
                _ => None,
            });
            let (done, all) = ticked.fold((0, 0), |(done, all), ticked| (done + usize::from(ticked), all + 1));
            self.boxes = (doc.version, done, all);
        }
        (self.boxes.1, self.boxes.2)
    }

    fn go_to_open_box(&mut self, ui: &Ui) {
        let doc = &self.editor.doc;
        let open = doc.lines().iter().position(|line| line.kind == Kind::Todo(false));
        if let Some(line) = open.or_else(|| doc.lines().iter().position(|line| line.kind == Kind::Todo(true))) {
            let at = doc.words(line);
            self.editor.select(Sel::at(at));
            self.editor.focus_after_click(ui.ctx());
        }
    }

    pub fn duplicate(&mut self, shell: &mut Shell) {
        self.hand_over(shell);
        if let Some(copy) = super::common::duplicate(shell, &self.id) {
            shell.open(&copy);
        }
    }

    pub fn delete(&mut self, shell: &mut Shell) {
        let Some(page) = shell.ws.pages.get(&self.id) else { return };
        let (target, shelf) = (reference(page), page.shelf);
        // An empty new page goes away without a trace when it is left.
        shell.run(if page.journal.is_none() && self.is_untouched(shell) {
            Cmd::Go(Route::Shelf(shelf, route::Place::All))
        } else {
            Cmd::Delete(vec![target])
        });
    }

    // Putting things in

    fn put_files(&mut self, shell: &mut Shell, paths: &[PathBuf], now: f64) {
        for path in paths {
            match import::attachment(&mut shell.ws, path) {
                Ok(name) => self.put_attachment(&name, now),
                Err(problem) => shell.toasts.error(problem),
            }
        }
    }

    fn put_picture(&mut self, shell: &mut Shell, picture: &egui::ColorImage, now: f64) {
        let stored = images::to_png(picture)
            .ok_or_else(|| "The picture could not be read.".to_string())
            .and_then(|png| import::attachment_bytes(&mut shell.ws, &png, &format!("picture-{}.png", shell.today)));
        match stored {
            Ok(name) => self.put_attachment(&name, now),
            Err(problem) => shell.toasts.error(problem),
        }
    }

    /// Writes the link to an attachment at the cursor. Pictures get a line of
    /// their own.
    fn put_attachment(&mut self, name: &str, now: f64) {
        if !self.touched {
            self.editor.doc.sel = Sel::at(self.editor.doc.buffer().len());
            self.touched = true;
        }
        let address = import::attachment_link(name);
        let picture = is_picture(name);
        let doc = &self.editor.doc;
        let range = doc.sel.range();
        let line = doc.buffer().line_at(range.start);
        let text = if picture {
            let before = if doc.text()[doc.words(line)..range.start].trim().is_empty() { "" } else { "\n" };
            let after = if range.end == doc.buffer().end(doc.buffer().line_at(range.end)) { "\n" } else { "\n\n" };
            format!("{before}![]({address}){after}")
        } else {
            let label = name.replace(['[', ']'], " ");
            format!("[{label}]({address}) ")
        };
        let change = actions::insert(doc, &text);
        self.editor.apply(&change, now);
    }

    pub(super) fn choose(&mut self, ui: &Ui, shell: &mut Shell, choice: Choice, typed: Option<std::ops::Range<usize>>) {
        let now = ui.input(|i| i.time);
        let doc = &self.editor.doc;
        let typed = typed.unwrap_or_else(|| doc.sel.range());
        let change = match choice {
            Choice::Block(block) => actions::block(doc, typed, block),
            Choice::Date => {
                let text = shell.today.strftime("%A, %-d %B %Y").to_string();
                let at = typed.start + text.len();
                buffer::Change::one(typed, text, Sel::at(at))
            }
            Choice::Look(look) => actions::toggle(doc, look),
            Choice::Link => actions::link(doc),
            Choice::Heading(level) => actions::heading(doc, level),
            Choice::List => actions::list(doc, Kind::Bullet),
            Choice::Numbers => actions::list(doc, Kind::Number(1)),
            Choice::Checklist => actions::list(doc, Kind::Todo(false)),
            Choice::Quote => actions::quote(doc),
            Choice::Code => actions::code_block(doc),
            Choice::Tasks => return self.make_tasks(shell),
            Choice::Image => {
                let at = typed.start;
                self.editor.apply(&buffer::Change::one(typed, "", Sel::at(at)), now);
                return ask_image(shell, self.id.clone());
            }
        };
        self.editor.apply(&change, now);
    }

    fn make_tasks(&mut self, shell: &mut Shell) {
        self.hand_over(shell);
        let Some(page) = shell.ws.pages.get(&self.id) else { return };
        let (target, project) = (reference(page), page.project.clone());
        let tasks: Vec<_> = actions::task_titles(&self.editor.doc)
            .into_iter()
            .map(|title| {
                let mut task = Task::new(title);
                (task.links, task.project) = (vec![target.clone()], project.clone());
                core_model::workspace::Stored::wrap(task)
            })
            .collect();
        if tasks.is_empty() {
            return shell.toasts.info("There are no words in these lines.");
        }
        let count = tasks.len();
        if !shell.ws.put_all("Make tasks", tasks) {
            return;
        }
        let s = if count == 1 { "" } else { "s" };
        shell.offer_undo(format!("Made {count} task{s} from this page"));
    }

    // Links

    fn follow(&mut self, shell: &mut Shell, goal: &Goal) {
        let to = goal.to.trim();
        if goal.look == Look::Page {
            let (title, heading) = to.split_once('#').map_or((to, None), |(t, h)| (t.trim(), Some(h.trim())));
            if let Some((canvas, _)) = canvas_called(shell, title) {
                return shell.open(&Ref::new(RefKind::Canvas, canvas));
            }
            let Some(target) = shell.ws.pages.find_title(title).map(reference) else {
                self.missing = Some(title.to_string());
                return;
            };
            if target.id == self.id {
                return self.go_to_heading(heading.unwrap_or(""));
            }
            if let Some(heading) = heading {
                shell.ctx.data_mut(|d| d.insert_temp(heading_key(&target.id), heading.to_string()));
            }
            return shell.open(&target);
        }
        if let Some(heading) = to.strip_prefix('#') {
            return self.go_to_heading(heading);
        }
        if images::is_web(to) {
            let known = ["https:", "http:", "mailto:", "tel:"];
            let lower = to.to_lowercase();
            return match known.iter().any(|scheme| lower.starts_with(scheme)) {
                true => shell.ctx.open_url(egui::OpenUrl::new_tab(to)),
                false => shell.toasts.error(format!("This kind of link is not opened: {to}")),
            };
        }
        let Some(path) = self.place.file(to) else {
            return shell.toasts.error(format!("This link leads out of the workspace: {to}"));
        };
        let page = shell.ws.pages.iter().find(|p| p.path() == path).map(reference);
        match page {
            Some(target) => shell.open(&target),
            None => open_outside(shell, &path),
        }
    }

    fn go_to_heading(&mut self, heading: &str) {
        let same = |text: &str| markdown::same_title(text, heading) || markdown::slug(text) == heading.to_lowercase();
        if let Some(found) = markdown::headings(self.editor.doc.text()).iter().find(|h| same(&h.text)) {
            self.editor.go_to(found.at);
        }
    }

    fn ask_for_missing(&mut self, shell: &mut Shell) {
        let Some(title) = self.missing.clone() else { return };
        let text = "There is no page with this title yet.";
        let answer = confirm(&shell.ctx.clone(), "missing page", &title, text, "Create page", false);
        if answer != Answer::Waiting {
            self.missing = None;
        }
        if answer == Answer::Yes {
            create_linked(shell, &self.id, &title);
        }
    }
}

/// Makes the page that a link on another page leads to, next to that page.
pub(super) fn create_linked(shell: &mut Shell, from: &Id, title: &str) {
    let Some(page) = shell.ws.pages.get(from) else { return };
    let (shelf, folder, project) = (page.shelf, page.folder.clone(), page.project.clone());
    let id = shell.ws.pages.create(shelf, &folder, title, "");
    if project.is_some() {
        shell.ws.pages.edit(&id, |p| p.project = project);
    }
    shell.open(&Ref::new(shelf.kind(), id));
}

/// Cuts the events of a frame at the key that leaves the title, and returns what
/// came after it.
fn after_title(events: &mut Vec<Event>, last_row: bool) -> Option<Vec<Event>> {
    let leaves = |event: &Event| match event {
        Event::Key { key: Key::Enter, pressed: true, .. } => true,
        Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() => {
            *key == Key::Tab || (last_row && *key == Key::ArrowDown)
        }
        _ => false,
    };
    let at = events.iter().position(leaves)?;
    let after = events.split_off(at);
    Some(after.into_iter().skip(1).collect())
}

fn heading_key(id: &Id) -> egui::Id {
    egui::Id::unique(("go to heading", id.as_str()))
}

/// Whether the page is so narrow that its title is smaller.
fn is_narrow(ui: &Ui) -> bool {
    ui.clip_rect().width() < 640.0
}

/// Where the text stands from the left of the page, and how wide it is.
fn column(room: f32, wide: bool) -> (f32, f32) {
    let least = if room < 560.0 { 20.0 } else { 40.0 };
    let width = if wide { (room - 120.0).clamp(COLUMN.min(room - least * 2.0), WIDE) } else { COLUMN };
    let width = width.min(room - least * 2.0).floor();
    (((room - width) / 2.0).round(), width)
}

pub(super) fn export_items(ui: &mut Ui, shell: &mut Shell, open: &mut Open) {
    for (label, kind) in
        [("As Markdown", Export::Markdown), ("As a web page", Export::Html), ("As plain text", Export::Text)]
    {
        if Item::new(label).show(ui) {
            open.hand_over(shell);
            export(shell, &open.id, kind);
        }
    }
}

fn shown_title(page: &Page) -> String {
    if page.title == UNTITLED { String::new() } else { page.title.clone() }
}

fn is_picture(name: &str) -> bool {
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending).to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp", "svg"].contains(&ending.as_str())
}

/// Files that were chosen for a page wait here until it is drawn next.
fn chosen_key(id: &Id) -> egui::Id {
    egui::Id::unique(("chosen files", id.as_str()))
}

fn ask_image(shell: &mut Shell, id: Id) {
    let ask = Ask {
        pick: Pick::Files,
        title: "Add images".into(),
        types: Some(("Images", &["png", "jpg", "jpeg", "gif", "webp", "svg"])),
        name: String::new(),
    };
    let ctx = shell.ctx.clone();
    shell.files.ask(&ctx, ask, move |shell, paths| {
        shell.ctx.data_mut(|d| d.insert_temp(chosen_key(&id), paths));
        shell.ctx.request_repaint();
    });
}

/// Files that were dropped on the window or chosen in a dialog.
pub(super) fn dropped(ui: &Ui) -> Vec<PathBuf> {
    let files = ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
    files.iter().map(|file| file.path().to_path_buf()).filter(|path| !path.as_os_str().is_empty()).collect()
}

pub(super) fn export(shell: &mut Shell, id: &Id, kind: Export) {
    let Some(page) = shell.ws.pages.get(id) else { return };
    let (name, types): (_, (&'static str, &'static [&'static str])) = match kind {
        Export::Markdown => ("md", ("Markdown", &["md"])),
        Export::Html => ("html", ("Web page", &["html"])),
        Export::Text => ("txt", ("Text", &["txt"])),
    };
    let ask = Ask {
        pick: Pick::Save,
        title: "Export this page".into(),
        types: Some(types),
        name: format!("{}.{name}", fsx::file_stem(&page.title)),
    };
    let (ctx, id) = (shell.ctx.clone(), id.clone());
    shell.files.ask(&ctx, ask, move |shell, paths| {
        let Some(path) = paths.first() else { return };
        let done = match kind {
            Export::Markdown => import::export_page(&mut shell.ws, &id, PageFormat::Markdown, path, true),
            Export::Html => import::export_page(&mut shell.ws, &id, PageFormat::Html, path, true),
            Export::Text => export_text(shell, &id, path),
        };
        match done {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                shell.toasts.info(format!("Exported as {name}."));
            }
            Err(problem) => shell.toasts.error(problem),
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Export {
    Markdown,
    Html,
    Text,
}

fn export_text(shell: &mut Shell, id: &Id, path: &Path) -> Result<PathBuf, String> {
    let body = shell.ws.pages.body(id).ok_or("This page is no longer there.")?;
    let lines: Vec<String> = markdown::lines(&body)
        .map(|line| if line.code { line.text.to_string() } else { markdown::plain_line(line.text) })
        .collect();
    let path = if path.extension().is_some() { path.to_path_buf() } else { path.with_extension("txt") };
    fsx::write_atomic(&path, lines.join("\n").as_bytes())
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

impl PageView {
    pub(super) fn open(&mut self) -> Option<&mut Open> {
        self.open.as_mut()
    }

    /// Finishes what is open. It stays at hand in case the page does not go.
    fn put_away(&mut self, shell: &mut Shell) {
        let Some(mut open) = self.open.take() else { return };
        open.settle(shell);
        self.images.clear();
        self.past = None;
        shell.ws.pages.close_version(&open.id, &shell.ws.writer);
        if open.is_untouched(shell) {
            let ws = &mut shell.ws;
            if let Some(entry) = ws.pages.trash(&open.id, &mut ws.trash, &ws.writer) {
                ws.erase(&entry);
            }
            return;
        }
        if self.places.len() > 200 {
            self.places.clear();
        }
        self.places.insert(open.id.clone(), (open.editor.doc.sel, open.scrolled));
        open.keep_steps(shell);
        open.left = Some(shell.ctx.cumulative_frame_nr());
        self.open = Some(open);
    }

    fn title(ui: &mut Ui, open: &mut Open, shell: &mut Shell) {
        let t = theme();
        let id = open.title_id();
        let down = open.title_last_row;
        let after =
            if ui.memory(|m| m.has_focus(id)) { ui.input_mut(|i| after_title(&mut i.events, down)) } else { None };
        let format = Txt::title("").narrow(is_narrow(ui)).format();
        let hint = egui::RichText::new(UNTITLED)
            .color(t.faint)
            .font(format.font_id.clone())
            .extra_letter_spacing(format.extra_letter_spacing)
            .line_height(format.line_height);
        let mut lay = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| {
            let mut job = egui::text::LayoutJob::single_section(text.as_str().to_owned(), format.clone());
            job.wrap.max_width = width;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let shown = TextEdit::multiline(&mut open.title)
            .id(id)
            .font(format.font_id.clone())
            .layouter(&mut lay)
            .hint_text(hint)
            .desired_rows(1)
            .desired_width(f32::INFINITY)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .show(ui);
        let response = shown.response.response;
        ui.ctx().accesskit_node_builder(id, |node| node.set_label("Title"));
        open.title_last_row = shown
            .cursor_range
            .is_none_or(|cursor| shown.galley.layout_from_cursor(cursor.primary).row + 1 >= shown.galley.rows.len());
        if response.changed() {
            open.naming = true;
            if open.title.contains('\n') {
                open.title = open.title.replace('\n', " ");
            }
        }
        if let Some(after) = after {
            ui.input_mut(|i| {
                i.events.retain(|event| !editor::takes(event));
                i.events.extend(after);
            });
            open.name(shell);
            open.editor.select(Sel::at(0));
            open.editor.focus(ui.ctx());
        } else if response.lost_focus() {
            open.name(shell);
        }
        if open.start.take() == Some(Start::Title) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    /// The icon of the page over its title. Without one there is a quiet button
    /// that comes when the pointer is near.
    fn icon(ui: &mut Ui, shell: &mut Shell, page: &Page, hovered: bool) {
        let t = theme();
        let id = ui.scope_id().with("icon");
        let response = match page.icon() {
            Some((name, tint)) => {
                let (_, rect) = ui.allocate_space(vec2(40.0, 40.0));
                let response = ui.interact(rect, id, Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Icon of the page"));
                let ink = t.tint(tint.unwrap_or_default());
                ui.painter().rect_filled(rect, 9, ink.paper);
                if response.hovered() {
                    ui.painter().rect_filled(rect, 9, t.hover);
                }
                let known = crate::kit::ICONS.contains(&name);
                let name = if known { name } else { route::icon_of(page.shelf.kind()) };
                icons::paint(ui.painter(), name, rect.center(), 20.0, ink.text, false);
                focus_ring(ui, &response, rect, 9);
                ui.add_space(12.0);
                response
            }
            None => {
                let word = Txt::detail("Add an icon").galley(ui, 200.0);
                let size = vec2(word.size().x + 32.0, 24.0);
                let place = Rect::from_min_size(ui.cursor().min - vec2(6.0, 25.0), size);
                let response = ui.interact(place, id, Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add an icon"));
                let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
                if hovered || response.hovered() || response.has_focus() || open {
                    ui.painter().rect_filled(place, 6, if open { t.picked } else { crate::kit::touch(&response) });
                    let y = place.center().y;
                    icons::paint(ui.painter(), "sticky", pos2(place.min.x + 13.0, y), 14.0, t.faint, false);
                    ui.painter().galley(pos2(place.min.x + 25.0, y - word.size().y / 2.0), word, t.faint);
                    focus_ring(ui, &response, place, 6);
                }
                response
            }
        };
        menu(&response, 272.0, |ui| {
            let (name, tint) = page.icon().map_or((None, None), |(name, tint)| (Some(name), tint));
            if let Some((name, tint)) = icon_menu(ui, name, tint) {
                let tint = tint.filter(|tint| *tint != Tint::Neutral);
                // A color alone needs something to show it on.
                let name = name.or(tint.map(|_| route::icon_of(page.shelf.kind())));
                let icon = name.map(|name| match tint {
                    Some(tint) => format!("{name} {}", tint.label().to_lowercase()),
                    None => name.to_string(),
                });
                shell.ws.mark_page("Change icon", &page.id, icon, page.pinned);
            }
        });
    }

    /// What the page belongs to, under its title.
    fn chips(ui: &mut Ui, open: &mut Open, shell: &mut Shell, page: &Page) {
        let ids = [open.id.clone()];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let is_open = |ui: &Ui, name: &str| ui.data(|d| d.get_temp(ui.scope_id().with(name)).unwrap_or(false));
            let keep = |ui: &Ui, name: &str, on: bool| ui.data_mut(|d| d.insert_temp(ui.scope_id().with(name), on));
            let project = shell.ws.project(page.project.as_ref()).cloned();
            let sign = match &project {
                Some(p) => {
                    let share = project_share(shell, &p.id).unwrap_or(0.0);
                    Property::Ring(theme().tint(p.color).solid, share)
                }
                None => Property::Icon("projects"),
            };
            let name = project.as_ref().map(|p| crate::parts::named(&p.name));
            let on = is_open(ui, "project");
            let (shown, cleared) = property(ui, sign, "Project", name, on);
            let shows = menu(&shown, 220.0, |ui| project_menu(ui, shell, &ids)).is_some();
            keep(ui, "project", shows);
            if cleared {
                set_project(shell, &ids, None);
            }
            let tags = page.tags.join(", ");
            let on = is_open(ui, "tags");
            let value = Some(tags.as_str()).filter(|tags| !tags.is_empty());
            let (shown, cleared) = property(ui, Property::Icon("tag"), "Tags", value, on);
            let shows = popover(&shown, 220.0, |ui| tag_menu(ui, shell, &ids, &mut open.tag)).is_some();
            keep(ui, "tags", shows);
            if cleared {
                shell.ws.pages.edit(&page.id, |p| p.tags.clear());
            }
            let (done, all) = open.boxes();
            if all > 0 {
                let text = format!("{done} of {all} done");
                let (shown, _) = property(ui, Property::Icon("tasks"), "Boxes", Some(&text), false);
                if shown.on_hover_text("Go to the first open one").clicked() {
                    open.go_to_open_box(ui);
                }
            }
            if let Some(day) = page.journal {
                let text = day.strftime("%-d %B %Y").to_string();
                if property(ui, Property::Icon("calendar"), "Date", Some(&text), false).0.clicked() {
                    shell.run(Cmd::Go(Route::Journal(Some(day))));
                }
            }
        });
    }

    /// The icon, the title and the facts of the page.
    fn head(ui: &mut Ui, open: &mut Open, shell: &mut Shell) {
        let Some(page) = shell.ws.pages.get(&open.id).cloned() else { return };
        ui.add_space(26.0);
        let near = Rect::from_min_size(ui.cursor().min - vec2(8.0, 26.0), vec2(ui.available_width() + 16.0, 80.0));
        let hovered = ui.rect_contains_pointer(near);
        Self::icon(ui, shell, &page, hovered);
        if page.journal.is_some() {
            Txt::title(common::shown_title(shell, &page)).narrow(is_narrow(ui)).show(ui);
        } else {
            Self::title(ui, open, shell);
        }
        ui.add_space(12.0);
        Self::chips(ui, open, shell, &page);
        ui.add_space(22.0);
    }

    /// Sees to it that a menu opens before the keys arrive that are for it, even
    /// when both came in one frame.
    fn sort_keys(ui: &Ui, open: &mut Open) {
        let mut events = std::mem::take(&mut open.later);
        if !ui.memory(|m| m.has_focus(open.editor.id)) {
            return open.editor.settle(events, ui.input(|i| i.time));
        }
        let opens = |event: &Event| matches!(event, Event::Text(text) if text.contains(['/', '[']));
        ui.input_mut(|i| {
            events.append(&mut i.events);
            if open.menus.is_open() || events.iter().any(opens) {
                open.later = editor::split_typing(&mut events);
            }
            i.events = events;
        });
        if !open.later.is_empty() {
            ui.ctx().request_repaint();
        }
    }

    /// `room` is the height of the window that is left for the text.
    fn text(ui: &mut Ui, open: &mut Open, shell: &mut Shell, images: &mut Images, room: f32, hint: &str) -> Happened {
        Self::sort_keys(ui, open);
        let chosen = open.menus.keys(ui, &mut open.editor);
        if let Some((choice, typed)) = chosen {
            open.choose(ui, shell, choice, Some(typed));
        }
        let around =
            Around { images, place: &open.place, found: &open.find.found, found_at: open.find.current(), room };
        let (response, happened) = open.editor.show(ui, around);
        if open.editor.is_focused() {
            open.touched = true;
        }
        if open.editor.doc.text().is_empty() && !open.editor.is_composing() {
            let at = response.rect.min + vec2(super::layout::MARGIN, 0.0);
            let galley = Txt::read(hint).faint().one_line().galley(ui, response.rect.width() - super::layout::MARGIN);
            ui.painter().galley(at, galley, theme().faint);
        }
        Self::text_menu(ui, open, shell, &response);
        happened
    }

    /// The menu on right click.
    fn text_menu(ui: &Ui, open: &mut Open, shell: &mut Shell, response: &egui::Response) {
        let some = !open.editor.doc.sel.is_empty();
        let now = ui.input(|i| i.time);
        let mut choice = None;
        context(response, 210.0, |ui| {
            if Item::new("Cut").icon("cut").keys("Ctrl X").enabled(some).show(ui) {
                open.editor.copy(ui.ctx());
                open.editor.apply(&actions::insert(&open.editor.doc, ""), now);
            }
            if Item::new("Copy").icon("copy").keys("Ctrl C").enabled(some).show(ui) {
                open.editor.copy(ui.ctx());
            }
            if Item::new("Paste").icon("paste").keys("Ctrl V").show(ui) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                open.editor.focus(ui.ctx());
            }
            if Item::new("Select all").icon("select").keys("Ctrl A").show(ui) {
                open.editor.select_all();
                open.editor.focus(ui.ctx());
            }
            menu_line(ui);
            for (icon, label, keys, what) in [
                ("bold", "Bold", "Ctrl B", Choice::Look(Look::Strong)),
                ("italic", "Italic", "Ctrl I", Choice::Look(Look::Emphasis)),
                ("link", "Link", "Ctrl Shift K", Choice::Link),
                ("checklist", "Checklist", "", Choice::Checklist),
                ("tasks", "Make tasks", "", Choice::Tasks),
            ] {
                if Item::new(label).icon(icon).keys(keys).show(ui) {
                    choice = Some(what);
                }
            }
            menu_line(ui);
            if Item::new("Add an image").icon("image").show(ui) {
                choice = Some(Choice::Image);
            }
        });
        if let Some(choice) = choice {
            open.choose(ui, shell, choice, None);
            open.editor.focus(ui.ctx());
        }
    }

    /// Everything that can be done with the whole page.
    fn more(ui: &mut Ui, open: &mut Open, shell: &mut Shell) {
        let Some(page) = shell.ws.pages.get(&open.id).cloned() else { return };
        if open.plain.is_none() && Item::new("Find in this page").icon("search").keys("Ctrl F").show(ui) {
            open.find.start(&open.editor);
        }
        if Item::new("Duplicate").icon("duplicate").show(ui) {
            open.duplicate(shell);
        }
        if Item::new("Copy a link to this page").icon("link").show(ui) {
            ui.ctx().copy_text(format!("[[{}]]", page.title));
            shell.toasts.info("Copied. Paste it into another page.");
        }
        menu_line(ui);
        let ids = [page.id.clone()];
        submenu(ui, Item::new("Move to").icon("folder"), 230.0, |ui| move_menu(ui, shell, &ids));
        submenu(ui, Item::new("Export").icon("export"), 200.0, |ui| export_items(ui, shell, open));
        if Item::new("Show the file in its folder").icon("folder-open").show(ui)
            && let Some(folder) = page.path().parent()
        {
            open_outside(shell, folder);
        }
        menu_line(ui);
        if Item::new("Delete").icon("trash").danger().show(ui) {
            open.delete(shell);
        }
    }

    /// The menu "More" of the journal, for a day that is written.
    pub(super) fn more_of_day(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(open) = self.open.as_mut().filter(|open| open.day.is_none()) else {
            Txt::detail("Nothing is written on this day yet.").show(ui);
            return;
        };
        let target = Ref::new(RefKind::Note, open.id.clone());
        if Item::new("Open as a page").icon("notes").show(ui) {
            shell.run(Cmd::Go(Route::Page(open.id.clone())));
        }
        if Item::new("Find in this page").icon("search").keys("Ctrl F").show(ui) {
            open.find.start(&open.editor);
        }
        submenu(ui, Item::new("Export").icon("export"), 200.0, |ui| export_items(ui, shell, open));
        menu_line(ui);
        if Item::new("Delete").icon("trash").danger().show(ui) {
            open.hand_over(shell);
            shell.run(Cmd::Delete(vec![target]));
        }
    }

    fn large(ui: &mut Ui, open: &mut Open, shell: &mut Shell) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                let size = open.base.len() as f64 / (1024.0 * 1024.0);
                let title = if open.title.is_empty() { UNTITLED } else { &open.title };
                let text = format!(
                    "{title} is very large ({size:.1} MB). It is shown as plain text and cannot be edited here."
                );
                Txt::new(text).muted().show(ui);
                ui.add_space(8.0);
                if Btn::secondary("Open in another program").small().show(ui).clicked()
                    && let Some(page) = shell.ws.pages.get(&open.id)
                {
                    let path = page.path().to_path_buf();
                    open_outside(shell, &path);
                }
            });
        });
        ui.add_space(12.0);
        if let Some(plain) = &mut open.plain {
            plain.show(ui, open.editor.id);
        }
    }

    pub(super) fn write_at_end(&mut self, ui: &Ui) {
        self.past = None;
        if let Some(open) = self.open.as_mut().filter(|open| open.plain.is_none()) {
            open.editor.select(Sel::at(open.editor.doc.buffer().len()));
            open.editor.focus(ui.ctx());
        }
    }

    /// Opens the page of a day, or nothing but its place when there is none.
    pub(super) fn open_day(&mut self, ui: &Ui, shell: &mut Shell, day: Date) {
        let written = shell.ws.pages.journal(day).map(|page| page.id.clone());
        let frame = ui.ctx().cumulative_frame_nr();
        let is_here = |open: &Open| match &written {
            Some(id) => open.id == *id,
            None => open.day == Some(day),
        };
        let is_gone = |open: &Open| !is_here(open) || open.left.is_some_and(|left| frame > left + 1);
        if self.open.as_ref().is_none_or(is_gone) {
            self.put_away(shell);
            let known = written.and_then(|id| Open::new(shell, &id, self.places.get(&id).copied()));
            self.open = Some(known.unwrap_or_else(|| Open::blank(shell, day)));
        }
    }

    /// The page that is open, with what stands around its text.
    pub(super) fn sheet(&mut self, ui: &mut Ui, shell: &mut Shell, mut around: Dress<'_>) {
        let Some(open) = self.open.as_mut() else { return };
        let id = open.id.clone();
        if open.left.take().is_some() {
            open.take_steps(shell);
        }
        self.past.take_if(|past| past.id != id);
        if self.images.arrived(ui.ctx()) {
            open.editor.images_changed();
        }
        open.catch_up(shell);
        if let Some(heading) = shell.ctx.data_mut(|d| d.remove_temp::<String>(heading_key(&id))) {
            open.go_to_heading(&heading);
        }
        if open.plain.is_some() {
            return Self::large(ui, open, shell);
        }
        let now = ui.input(|i| i.time);
        let version = open.editor.doc.version;
        let mut files = dropped(ui);
        files.extend(shell.ctx.data_mut(|d| d.remove_temp::<Vec<PathBuf>>(chosen_key(&id))).unwrap_or_default());
        if !files.is_empty() {
            self.past = None;
            open.put_files(shell, &files, now);
        }
        let find = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
        if ui.input_mut(|i| !i.modifiers.shift && i.consume_shortcut(&find)) {
            self.past = None;
            open.find.start(&open.editor);
        }
        if self.past.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.past = None;
            open.editor.focus(ui.ctx());
        }
        let body = ui.max_rect();
        let mut area = ScrollArea::vertical().id_salt(("page", open.editor.id)).auto_shrink(false);
        if let Some(offset) = open.scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let (side, inner) = column(body.width(), shell.config.text_wide);
        let images = &mut self.images;
        let past = &mut self.past;
        let shown = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let top = ui.cursor().min.y;
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(inner);
                    match &mut around.head {
                        Some(head) => head(ui, shell),
                        None => Self::head(ui, open, shell),
                    }
                    let left = body.height() - (ui.cursor().min.y - top) - 1.0;
                    if let Some(past) = past {
                        let place = &open.place;
                        let around = editor::Around { images, place, found: &[], found_at: None, room: left };
                        past.editor.show(ui, around);
                        return Happened::default();
                    }
                    let left = if around.foot.is_some() { editor::TIGHT } else { left };
                    let hint = around.hint.unwrap_or("Write, or press / for blocks");
                    let happened = Self::text(ui, open, shell, images, left, hint);
                    if let Some(foot) = &mut around.foot {
                        foot(ui, shell);
                    }
                    happened
                })
                .inner
            })
            .inner
        });
        let happened = shown.inner;
        open.scrolled = shown.state.clamped_offset().y;
        if open.scrolled > 0.0 {
            under_bar(ui, body, open.scrolled);
        }
        if self.past.is_some() {
            return;
        }
        if happened.shift.abs() > 0.01 {
            open.scrolled = (open.scrolled + happened.shift).max(0.0);
            open.scroll = Some(open.scrolled);
            ui.ctx().request_repaint();
        }
        if let Some(picture) = &happened.picture {
            open.put_picture(shell, picture, now);
        }
        if let Some(goal) = &happened.goal {
            open.follow(shell, goal);
        }
        if let Some(redo) = happened.undo {
            shell.run(if redo { Cmd::Redo } else { Cmd::Undo });
        }
        // The page of a day has no title to write in.
        if happened.above && shell.ws.pages.get(&id).is_some_and(|page| page.journal.is_none()) {
            ui.memory_mut(|m| m.request_focus(open.title_id()));
        }
        open.menus.update(shell, &id, &open.editor, happened.typed);
        let chosen = open.menus.show(ui, &mut open.editor);
        if let Some((choice, typed)) = chosen {
            open.choose(ui, shell, choice, Some(typed));
        }
        if !open.menus.is_open()
            && let Some(choice) = selection_bar(ui, &mut open.editor, body)
        {
            open.choose(ui, shell, choice, None);
        }
        let free = body.with_min_y(body.min.y.max(shell.agents.reach()));
        open.find.show(ui.ctx(), free, open.editor.id, &mut open.editor);
        super::shelf::drop_hint(ui, body, "Drop to add to this page");
        handles::show(ui, body, open, shell);
        open.ask_for_missing(shell);
        let changed = open.editor.doc.version != version;
        open.keep(ui, shell, changed);
    }
}

impl View for PageView {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Page(id) = shell.route.clone() else { return };
        let Some(page) = shell.ws.pages.get(&id).cloned() else { return };
        right(ui, |ui| {
            if let Some(open) = self.open.as_mut().filter(|open| open.id == id) {
                let more = IconBtn::new("more", "More").show(ui);
                menu(&more, 230.0, |ui| Self::more(ui, open, shell));
            }
            inspector_button(ui, shell);
            if ui.available_width() > 260.0
                && let Some(open) = self.open.as_mut().filter(|open| open.id == id && open.plain.is_none())
                && IconBtn::new("search", "Find in the page").keys("Ctrl F").show(ui).clicked()
            {
                self.past = None;
                open.find.start(&open.editor);
            }
            let target = reference(&page);
            let on = shell.is_favorite(&target);
            let star = IconBtn::new("star", if on { "Remove from favorites" } else { "Add to favorites" });
            let star = if on { star.color(Color32::TRANSPARENT) } else { star };
            let star = star.show(ui);
            if on {
                icons::paint_full(ui.painter(), "star", star.rect.center(), 16.0, theme().text);
            }
            if star.clicked() {
                shell.set_favorite(&target, !on);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let folders = page.folder.split('/').filter(|name| !name.is_empty());
                let name = common::shown_title(shell, &page);
                let mut names = vec![shelf_name(page.shelf)];
                names.extend(folders);
                names.push(&name);
                if let Some(up) = path(ui, &names) {
                    let folder = names[1..=up].join("/");
                    shell.run(Cmd::Go(Route::Shelf(page.shelf, route::Place::folder(folder))));
                }
            });
        });
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Page(id) = shell.route.clone() else { return };
        let frame = ui.ctx().cumulative_frame_nr();
        let is_gone = |open: &Open| open.id != id || open.left.is_some_and(|left| frame > left + 1);
        if self.open.as_ref().is_none_or(is_gone) {
            self.put_away(shell);
            self.open = Open::new(shell, &id, self.places.get(&id).copied());
        }
        if self.open.is_none() {
            above_empty(ui);
            let (title, text) = ("This page could not be read", "Its file may have been moved.");
            if empty(ui, "warning", title, text, Some(("documents", "Show all pages"))) {
                shell.run(Cmd::Go(shell.section().route()));
            }
            return;
        }
        self.sheet(ui, shell, Dress::default());
    }

    fn has_inspector(&self, _shell: &Shell) -> bool {
        true
    }

    fn inspector_bar(&mut self, ui: &mut Ui, _shell: &mut Shell) {
        let tabs = [(Tab::Page, "", "Page"), (Tab::Linked, "", "Linked"), (Tab::History, "", "History")];
        if crate::kit::segments(ui, &mut self.tab, &tabs) {
            self.past = None;
        }
    }

    fn inspector(&mut self, ui: &mut Ui, shell: &mut Shell) {
        super::inspector::show(self, ui, shell);
    }

    fn undo(&mut self, shell: &mut Shell, redo: bool) -> bool {
        self.past = None;
        let Some(open) = self.open.as_mut().filter(|open| open.plain.is_none()) else { return false };
        if open.left.is_some() {
            open.take_steps(shell);
        }
        let older = open.step;
        let is_newer = |step: Option<(u64, _)>| step.is_some_and(|(number, _)| number > older);
        // The icon and the pin of this page are steps of the workspace.
        let is_marked = shell.ws.marked_page(redo) == Some(&open.id);
        if !redo && is_newer(shell.ws.undo_step()) || redo && is_marked && !is_newer(shell.ws.redo_step()) {
            return false;
        }
        if open.editor.step(redo) {
            open.hand_over(shell);
            open.step = older;
            shell.toasts.drop_text(RESTORED);
            return true;
        }
        if is_marked || redo && is_newer(shell.ws.redo_step()) {
            return false;
        }
        shell.toasts.info(format!("There is nothing to {} on this page.", if redo { "redo" } else { "undo" }));
        true
    }

    fn store(&mut self, shell: &mut Shell) {
        if let Some(open) = self.open.as_mut().filter(|open| !open.editor.is_composing()) {
            open.name(shell);
            open.hand_over(shell);
        }
    }

    fn leave(&mut self, shell: &mut Shell) {
        self.put_away(shell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::testing;
    use core_model::config::{Config, ThemeChoice};
    use core_model::markdown::word_count;
    use core_model::time;
    use egui::{ImeEvent, Pos2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use std::time::Instant;

    type App_ = Harness<'static, App>;

    const CTRL: Modifiers = Modifiers::COMMAND;
    const PNG: &[u8] = include_bytes!("../../../assets/icon-256.png");

    const SAMPLE: &str = "\
Most of the work happens before anyone writes a line. This page keeps the **decisions**, *why* we made them and ~~what we dropped~~, with a `config.toml` next to it. See [[Reading list]] and [the site](https://example.org), or [[A missing page]].

## What we want

- A window that opens at once
- Text that stays **yours**
  - plain files, in folders you can see
  - nothing that needs an account
- [ ] Try it with a long page
- [x] Try it with *no* network
- [ ] Ask Mira about the `export`

1. First the shelf
2. Then the page
3. Then the rest

> A tool should do its work and get out of the way.
> That is all.

### How it is built

```rust
fn main() {
    let page = Page::open(\"notes/today.md\");
    println!(\"{} words\", page.words());
}
```

| Part | Who | When |
|---|---|---|
| Shelf | Mira | Monday |
| Editor | Jonas and Lea | Thursday |

---

That is it for now. #planning
";

    /// The app with one document open.
    fn with(name: &str, title: &str, body: &str) -> (App_, Id) {
        let mut h = testing::app_with(name, [1000.0, 760.0], Config::default(), |_| {});
        any_letters(&h);
        let id = h.state_mut().shell.ws.pages.create(Shelf::Documents, "", title, body);
        visit(&mut h, &id);
        (h, id)
    }

    /// Tests have no fonts of the system, so some letters show as boxes.
    fn any_letters(h: &App_) {
        h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    }

    fn visit(h: &mut App_, id: &Id) {
        h.state_mut().shell.run(Cmd::Go(Route::Page(id.clone())));
        settle(h);
    }

    /// Long pages take a while to find the height of every line.
    fn settle(h: &mut App_) {
        for _ in 0..50 {
            if h.run_ok().is_some() {
                return;
            }
        }
        panic!("the page never comes to rest");
    }

    /// Puts the cursor into the text, at its end.
    fn write_at_end(h: &mut App_) {
        h.get_by_label("Text of the page").focus();
        h.run();
        press(h, CTRL, Key::End);
    }

    fn press(h: &mut App_, modifiers: Modifiers, key: Key) {
        h.key_press_modifiers(modifiers, key);
        h.run_ok();
    }

    fn write(h: &mut App_, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                h.key_press(Key::Enter);
            } else {
                h.event(Event::Text(c.to_string()));
            }
            h.step();
        }
        h.run_ok();
    }

    /// Everything comes in one frame, as it does when the window is slow.
    fn write_at_once(h: &mut App_, text: &str) {
        for c in text.chars() {
            let key = if c == '\n' { Key::Enter } else { Key::A };
            let pressed =
                |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
            h.input_mut().events.push(pressed(true));
            if c != '\n' {
                h.input_mut().events.push(Event::Text(c.to_string()));
            }
            h.input_mut().events.push(pressed(false));
        }
        h.run();
    }

    fn body(h: &mut App_, id: &Id) -> String {
        h.state_mut().shell.ws.pages.body(id).unwrap().to_string()
    }

    fn page(h: &App_, id: &Id) -> Page {
        h.state().shell.ws.pages.get(id).unwrap().clone()
    }

    fn file(h: &mut App_, id: &Id) -> String {
        h.state_mut().shell.ws.save_and_wait().unwrap();
        std::fs::read_to_string(page(h, id).path()).unwrap()
    }

    fn rescan(h: &mut App_) {
        h.state_mut().shell.ws.start_rescan(|| {});
        for _ in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            if h.state_mut().shell.ws.finish_rescan().is_some() {
                break;
            }
        }
        h.run();
    }

    fn toasts(h: &App_) -> String {
        h.state().shell.toasts.texts().join("\n")
    }

    fn click_at(h: &mut App_, pos: Pos2, modifiers: Modifiers) {
        h.event(Event::ModifiersChanged(modifiers));
        for pressed in [true, false] {
            h.event(Event::PointerMoved(pos));
            h.event(Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers });
            h.step();
        }
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.run_ok();
    }

    /// Where the text starts on the screen.
    fn origin(h: &App_) -> Pos2 {
        h.get_by_label("Text of the page").rect().min + vec2(super::super::layout::MARGIN, 0.0)
    }

    #[test]
    fn a_new_page_starts_in_its_title_and_goes_on_in_the_text() {
        let dir = fsx::scratch("page-new");
        let mut h = testing::open(&dir, [1000.0, 760.0], Config::default(), |_| {});
        h.state_mut().shell.run(Cmd::NewNote);
        h.run();
        let Route::Page(id) = h.state().shell.route.clone() else { panic!("the page is not open") };
        write(&mut h, "Bread\nFlour and *water*\n- salt\n");
        assert_eq!(page(&h, &id).title, "Bread");
        assert_eq!(body(&mut h, &id), "Flour and *water*\n- salt\n- ");
        write(&mut h, "\nDone");
        assert_eq!(body(&mut h, &id), "Flour and *water*\n- salt\nDone");
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        h.state_mut().shell.ws.save_and_wait().unwrap();
        drop(h);
        let mut h = testing::open(&dir, [1000.0, 760.0], Config::default(), |_| {});
        assert_eq!(body(&mut h, &id), "Flour and *water*\n- salt\nDone");
        assert_eq!(page(&h, &id).path().file_name().unwrap(), "Bread.md");
    }

    #[test]
    fn keys_that_come_in_one_frame_keep_their_order() {
        let mut h = testing::app("page-fast");
        h.state_mut().shell.run(Cmd::NewNote);
        h.run();
        let Route::Page(id) = h.state().shell.route.clone() else { panic!("the page is not open") };
        write_at_once(&mut h, "Bread\nFlour and water\n/quo\nOf a baker\n\n/list\nSalt\nOil");
        assert_eq!(page(&h, &id).title, "Bread");
        assert_eq!(body(&mut h, &id), "Flour and water\n> Of a baker\n- Salt\n- Oil");
    }

    #[test]
    fn a_click_that_starts_and_ends_in_one_frame_counts() {
        let (mut h, id) = with("page-quick", "P", "one two\n\nsee [[Other]]");
        let other = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Other", "x");
        h.run();
        let click = |h: &mut App_, down: f32, modifiers: Modifiers| {
            let pos = origin(h) + vec2(40.0, down);
            h.event(Event::PointerMoved(pos));
            h.run_ok();
            for pressed in [true, false] {
                let button = Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };
                h.input_mut().events.push(button);
            }
            h.run_ok();
        };
        click(&mut h, 10.0, Modifiers::NONE);
        write(&mut h, "!");
        assert!(body(&mut h, &id).lines().next().unwrap().contains('!'));
        click(&mut h, 60.0, CTRL);
        assert_eq!(h.state().shell.route, Route::Page(other));
    }

    #[test]
    fn a_page_scrolls_only_when_it_is_longer_than_the_window() {
        let (mut h, id) = with("page-short", "Short", "one\ntwo");
        let long = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Long", &"line\n".repeat(200));
        let fits = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Fits", &"line\n".repeat(15));
        let mut scrolled = |id: &Id| {
            h.state_mut().shell.run(Cmd::Go(Route::Page(id.clone())));
            settle(&mut h);
            let before = origin(&h).y;
            h.event(Event::PointerMoved(origin(&h) + vec2(100.0, 100.0)));
            h.event(Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -200.0),
                source: egui::MouseWheelSource::Wheel,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            });
            settle(&mut h);
            before - origin(&h).y
        };
        assert_eq!((scrolled(&id), scrolled(&fits)), (0.0, 0.0));
        assert!(scrolled(&long) > 150.0);
    }

    #[test]
    fn a_new_page_that_stays_empty_leaves_no_trace() {
        let mut h = testing::app("page-empty");
        for touch in [false, true] {
            h.state_mut().shell.run(Cmd::NewNote);
            h.run();
            if touch {
                write(&mut h, "x");
                press(&mut h, Modifiers::NONE, Key::Backspace);
                press(&mut h, Modifiers::NONE, Key::Enter);
                write(&mut h, "y");
                h.state_mut().shell.ws.save_and_wait().unwrap();
                press(&mut h, Modifiers::NONE, Key::Backspace);
            }
            h.state_mut().shell.ws.save_and_wait().unwrap();
            h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
            h.run();
            let ws = &mut h.state_mut().shell.ws;
            ws.save_and_wait().unwrap();
            assert!(ws.pages.is_empty() && ws.trash.entries().is_empty());
            assert_eq!(std::fs::read_dir(ws.root().join("notes")).unwrap().count(), 0);
        }
        h.state_mut().shell.run(Cmd::NewNote);
        h.run();
        write(&mut h, "Kept");
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        assert_eq!(h.state().shell.ws.pages.len(), 1);
    }

    #[test]
    fn only_what_is_edited_changes_in_a_file_with_windows_line_ends() {
        let dir = fsx::scratch("page-crlf");
        let path = dir.join("workspace/notes/Old.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let raw = "\u{feff}---\r\ncustom:   kept as it is\r\ntitle: Old\r\n---\r\n# T\r\n\r\n* a  \r\n+ b\t👩‍👩‍👧\r\nend";
        let raw = raw.replace("# T", &format!("# T{}", " t".repeat(200)));
        std::fs::write(&path, raw).unwrap();
        // Home shows the first lines of a page in its first frame.
        let mut h = testing::open_any_letters(&dir, [1000.0, 760.0], Config::default());
        let id = h.state().shell.ws.pages.iter().next().unwrap().id.clone();
        visit(&mut h, &id);
        write_at_end(&mut h);
        write(&mut h, "\nx");
        let saved = file(&mut h, &id);
        assert!(saved.contains("custom:   kept as it is\r\n"), "{saved:?}");
        assert!(saved.ends_with(" t\r\n\r\n* a  \r\n+ b\t👩‍👩‍👧\r\nend\r\nx"), "{saved:?}");
        assert_eq!(saved.matches('\n').count(), saved.matches("\r\n").count());
    }

    #[test]
    fn typing_goes_on_while_a_save_runs() {
        let (mut h, id) = with("page-save", "P", "");
        write_at_end(&mut h);
        for part in ["one ", "two ", "three "] {
            write(&mut h, part);
            h.state_mut().shell.ws.save();
            write(&mut h, "and ");
        }
        assert_eq!(body(&mut h, &id), "one and two and three and ");
        assert!(file(&mut h, &id).ends_with("one and two and three and "));
        assert_eq!(h.state().shell.ws.pages.len(), 1);
        assert_eq!(toasts(&h), "");
    }

    #[test]
    fn pages_keep_their_own_text_cursor_and_undo() {
        let (mut h, a) = with("page-two", "A", "first ");
        let b = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "B", "second ");
        write_at_end(&mut h);
        h.event(Event::Text("x".into()));
        h.state_mut().shell.run(Cmd::Go(Route::Page(b.clone())));
        h.run();
        assert_eq!((body(&mut h, &a).as_str(), body(&mut h, &b).as_str()), ("first x", "second "));
        write_at_end(&mut h);
        press(&mut h, CTRL, Key::Z);
        assert_eq!((body(&mut h, &a).as_str(), body(&mut h, &b).as_str()), ("first x", "second "));
        assert!(toasts(&h).contains("nothing to undo"));
        h.state_mut().shell.run(Cmd::Back);
        h.run();
        h.get_by_label("Text of the page").focus();
        h.run();
        write(&mut h, "y");
        assert_eq!(body(&mut h, &a), "first xy");
    }

    fn go(h: &mut App_, route: Route) {
        h.state_mut().shell.run(Cmd::Go(route));
        h.run_ok();
    }

    #[test]
    fn undo_goes_on_after_leaving_a_page_and_coming_back() {
        let (mut h, id) = with("page-undo-back", "P", "one");
        write_at_end(&mut h);
        write(&mut h, "zebra");
        for route in [Route::Calendar, Route::Home(None)] {
            go(&mut h, route);
            visit(&mut h, &id);
        }
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "one");
        go(&mut h, Route::Home(None));
        visit(&mut h, &id);
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::Z);
        assert_eq!(body(&mut h, &id), "onezebra");
    }

    #[test]
    fn undo_after_coming_back_leaves_what_an_agent_wrote() {
        let (mut h, id) = with("page-undo-agent", "P", "top\n\nmiddle\n\nend");
        write_at_end(&mut h);
        write(&mut h, "zebra");
        go(&mut h, Route::Home(None));
        let agent = || Author::Agent("Helper".into());
        h.state_mut().shell.ws.pages.set_body(&id, "new top\n\nmiddle\n\nendzebra", agent());
        visit(&mut h, &id);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "new top\n\nmiddle\n\nend");
        write_at_end(&mut h);
        write(&mut h, "lion");
        go(&mut h, Route::Home(None));
        h.state_mut().shell.ws.pages.set_body(&id, "new top\n\nmiddle\n\nend tiger", agent());
        visit(&mut h, &id);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "new top\n\nmiddle\n\nend tiger");
        assert!(toasts(&h).contains("nothing to undo"));
    }

    #[test]
    fn an_icon_and_a_favorite_can_be_undone() {
        let (mut h, id) = with("page-undo-icon", "P", "one");
        write_at_end(&mut h);
        write(&mut h, "x");
        let target = reference(&page(&h, &id));
        h.state_mut().shell.set_favorite(&target, true);
        click(&mut h, "Add an icon");
        click(&mut h, "bulb");
        write_at_end(&mut h);
        write(&mut h, "y");
        let now = |h: &mut App_| (body(h, &id), page(h, &id).icon, page(h, &id).pinned);
        let bulb = Some("bulb".to_string());
        assert_eq!(now(&mut h), ("onexy".into(), bulb.clone(), true));
        for _ in 0..6 {
            press(&mut h, CTRL, Key::Z);
        }
        assert_eq!(now(&mut h), ("one".into(), None, false));
        for _ in 0..6 {
            press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::Z);
        }
        assert_eq!(now(&mut h), ("onexy".into(), bulb, true));
    }

    #[test]
    fn undo_takes_back_formatting_and_then_what_was_typed() {
        let (mut h, id) = with("page-undo", "P", "a 👩‍👩‍👧 é b");
        write_at_end(&mut h);
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::Home);
        press(&mut h, CTRL, Key::B);
        assert_eq!(body(&mut h, &id), "**a 👩‍👩‍👧 é b**");
        press(&mut h, CTRL.plus(Modifiers::ALT), Key::Num2);
        assert_eq!(body(&mut h, &id), "## **a 👩‍👩‍👧 é b**");
        press(&mut h, CTRL, Key::Z);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "a 👩‍👩‍👧 é b");
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::Z);
        assert_eq!(body(&mut h, &id), "**a 👩‍👩‍👧 é b**");
        assert!(matches!(h.state().shell.route, Route::Page(_)), "a shortcut of the app ran too");
    }

    #[test]
    fn a_pasted_picture_is_stored_and_undo_takes_the_link_away() {
        let (mut h, id) = with("page-picture", "P", "text");
        write_at_end(&mut h);
        let picture = egui::ColorImage::filled([40, 20], egui::Color32::RED);
        h.event(Event::PasteImage(Arc::new(picture)));
        h.run_ok();
        let text = body(&mut h, &id);
        assert!(text.starts_with("text\n![](attachments/picture-") && text.ends_with(".png)\n"), "{text:?}");
        let ws = &h.state().shell.ws;
        assert_eq!(std::fs::read_dir(ws.attachments()).unwrap().count(), 1);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "text");
        press(&mut h, CTRL, Key::Y);
        assert_eq!(body(&mut h, &id), text);
        write(&mut h, "on");
        assert_eq!(body(&mut h, &id), format!("{text}on"));
    }

    #[test]
    fn dropped_files_become_attachments_with_a_link() {
        #[derive(Debug)]
        struct Dropped(PathBuf);
        impl egui::DroppedFile for Dropped {
            fn path(&self) -> &Path {
                &self.0
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                std::fs::read(&self.0).map_err(|e| e.to_string())
            }
        }
        let (mut h, id) = with("page-drop", "P", "text\n");
        let dir = fsx::scratch("page-drop-files");
        for (name, bytes) in [("a photo.png", PNG), ("report [1].pdf", b"%PDF-1.4".as_slice())] {
            std::fs::write(dir.join(name), bytes).unwrap();
            h.input_mut().dropped_files.push(Arc::new(Dropped(dir.join(name))));
        }
        h.run_ok();
        let text = body(&mut h, &id);
        assert_eq!(text, "text\n![](attachments/a-photo.png)\n[report-1.pdf](attachments/report-1.pdf) ");
    }

    #[test]
    fn a_title_can_have_any_letters_and_links_follow_it() {
        let (mut h, id) = with("page-title", "Plan", "x");
        let other = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Other", "see [[Plan]] and [[Plan|it]]");
        h.get_by_label("Title").focus();
        h.run();
        press(&mut h, CTRL, Key::A);
        write(&mut h, "Q1/Q2: \"the\" plan\n");
        assert_eq!(page(&h, &id).title, "Q1/Q2: \"the\" plan");
        assert_eq!(body(&mut h, &other), "see [[Q1/Q2: \"the\" plan]] and [[Q1/Q2: \"the\" plan|it]]");
        assert!(toasts(&h).contains("Links in 1 page follow"), "{}", toasts(&h));
        assert!(file(&mut h, &id).contains("Q1/Q2"));
        assert!(!page(&h, &id).path().file_name().unwrap().to_string_lossy().contains(':'));
        write(&mut h, "y");
        assert_eq!(body(&mut h, &id), "yx", "Enter goes to the text");
        h.get_by_label("Title").focus();
        h.run();
        press(&mut h, CTRL, Key::A);
        write(&mut h, "a [[b]] #c\n");
        let title = page(&h, &id).title;
        let linked = body(&mut h, &other);
        assert!(!linked.contains("Q1"), "{title} {linked}");
        assert!(file(&mut h, &id).ends_with("yx"));
    }

    #[test]
    fn what_changed_outside_is_shown_and_nothing_is_lost() {
        let (mut h, id) = with("page-outside", "P", "one\n\ntwo\n\nthree\n");
        let raw = file(&mut h, &id);
        let path = page(&h, &id).path().to_path_buf();
        write_at_end(&mut h);
        std::fs::write(&path, raw.replace("one", "ONE and more")).unwrap();
        rescan(&mut h);
        write(&mut h, "x");
        assert_eq!(body(&mut h, &id), "ONE and more\n\ntwo\n\nthree\nx");
        assert_eq!(toasts(&h), "");

        let raw = file(&mut h, &id);
        write(&mut h, "y");
        std::fs::write(&path, raw.replace("two", "2")).unwrap();
        rescan(&mut h);
        h.state_mut().shell.ws.save_and_wait().unwrap();
        h.run();
        let ws = &mut h.state_mut().shell.ws;
        let ids: Vec<Id> = ws.pages.iter().map(|p| p.id.clone()).collect();
        let all: Vec<String> = ids.iter().map(|id| ws.pages.body(id).unwrap().to_string()).collect();
        assert!(all.iter().any(|t| t.ends_with("three\nxy")), "{all:?}");
        assert!(all.iter().any(|t| t.contains("\n2\n")), "{all:?}");
    }

    #[test]
    fn words_that_are_still_composed_are_not_saved() {
        let (mut h, id) = with("page-ime", "P", "a ");
        write_at_end(&mut h);
        for text in ["に", "にほ", "日本"] {
            h.event(Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None }));
            h.run_ok();
            assert_eq!(body(&mut h, &id), "a ");
        }
        h.event(Event::Ime(ImeEvent::Commit("日本".into())));
        h.run_ok();
        write(&mut h, " b");
        assert_eq!(body(&mut h, &id), "a 日本 b");
    }

    /// A page that is too long to go to the workspace with every key.
    fn long() -> String {
        "first line\n".to_string() + &"some words in a long page\n".repeat(2_500)
    }

    /// The file is read again before the next frame.
    fn change_outside(h: &mut App_, id: &Id, change: impl FnOnce(&str) -> Option<String>) {
        let path = page(h, id).path().to_path_buf();
        match change(&std::fs::read_to_string(&path).unwrap()) {
            Some(text) => std::fs::write(&path, text).unwrap(),
            None => std::fs::remove_file(&path).unwrap(),
        }
        h.state_mut().shell.ws.start_rescan(|| {});
        std::thread::sleep(std::time::Duration::from_millis(150));
    }

    fn close(h: &mut App_) {
        let root = h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        root.events.push(egui::ViewportEvent::Close);
        h.step();
    }

    #[test]
    fn closing_the_window_loses_neither_what_was_typed_nor_what_changed_outside() {
        let (mut h, id) = with("page-close", "P", &long());
        file(&mut h, &id);
        write_at_end(&mut h);
        h.event(Event::Text("x".into()));
        h.step();
        change_outside(&mut h, &id, |text| Some(text.replacen("first", "FIRST", 1)));
        close(&mut h);
        let saved = std::fs::read_to_string(page(&h, &id).path()).unwrap();
        assert!(saved.contains("FIRST line"), "the change from outside is gone");
        assert!(saved.ends_with("page\nx"), "what was typed is gone");
    }

    #[test]
    fn a_long_page_is_saved_while_typing_goes_on() {
        let (mut h, id) = with("page-steady", "P", &long());
        write_at_end(&mut h);
        for _ in 0..24 {
            h.event(Event::Text("x".into()));
            h.step();
        }
        assert!(body(&mut h, &id).ends_with("xxxx"), "nothing was saved for six seconds");
    }

    #[test]
    fn what_was_typed_in_a_page_that_is_removed_outside_is_kept() {
        let (mut h, id) = with("page-removed", "Plan", &long());
        file(&mut h, &id);
        write_at_end(&mut h);
        h.event(Event::Text("x".into()));
        h.step();
        change_outside(&mut h, &id, |_| None);
        h.run();
        let ids: Vec<Id> = h.state().shell.ws.pages.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 1, "{}", toasts(&h));
        assert!(body(&mut h, &ids[0]).ends_with("page\nx"));
        assert_eq!(page(&h, &ids[0]).title, "Plan");
    }

    #[test]
    fn keys_that_wait_for_a_menu_are_written_when_the_page_is_left() {
        let (mut h, id) = with("page-later", "P", "");
        write_at_end(&mut h);
        for c in "see [[you\nthere".chars() {
            let key = if c == '\n' { Key::Enter } else { Key::A };
            h.input_mut().events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            if c != '\n' {
                h.input_mut().events.push(Event::Text(c.to_string()));
            }
        }
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        assert_eq!(body(&mut h, &id), "see [[you\nthere");
    }

    #[test]
    fn a_menu_that_is_open_survives_a_change_from_outside() {
        let (mut h, id) = with("page-menu-outside", "P", "one two three four\n");
        write_at_end(&mut h);
        write(&mut h, "see [[ab");
        file(&mut h, &id);
        change_outside(&mut h, &id, |text| Some(text.replace("one two three four\nsee [[ab", "é")));
        h.event(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.run();
        assert_eq!(body(&mut h, &id), "é\n");
    }

    #[test]
    fn undo_takes_back_tasks_and_text_in_their_order() {
        let (mut h, id) = with("page-order", "P", "one\ntwo");
        write_at_end(&mut h);
        write(&mut h, "!");
        press(&mut h, CTRL, Key::A);
        for _ in 0..2 {
            h.get_by_label("Make tasks").click();
            h.run_ok();
        }
        let left = |h: &App_| h.state().shell.ws.tasks.items().len();
        assert_eq!(left(&h), 4);
        for count in [2, 0] {
            press(&mut h, CTRL, Key::Z);
            assert_eq!((left(&h), body(&mut h, &id).as_str()), (count, "one\ntwo!"));
        }
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "one\ntwo");
    }

    #[test]
    fn a_save_that_fails_keeps_the_text_the_cursor_and_undo() {
        let (mut h, id) = with("page-failing", "P", "one two");
        file(&mut h, &id);
        let folder = page(&h, &id).path().parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&folder).unwrap();
        std::fs::write(&folder, "in the way").unwrap();
        write_at_end(&mut h);
        press(&mut h, CTRL.plus(Modifiers::CTRL), Key::ArrowLeft);
        write(&mut h, "x");
        close(&mut h);
        h.run();
        assert!(h.query_all_by_label_contains("If you leave now").count() > 0);
        press(&mut h, Modifiers::NONE, Key::Escape);
        h.get_by_label("Text of the page").focus();
        h.run();
        write(&mut h, "y");
        assert_eq!(body(&mut h, &id), "one xytwo");
        press(&mut h, CTRL, Key::Z);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "one two");
        std::fs::remove_file(&folder).unwrap();
        write(&mut h, "z");
        assert!(file(&mut h, &id).ends_with("one ztwo"));
    }

    #[test]
    fn undo_goes_on_after_something_else_was_deleted() {
        let (mut h, id) = with("page-undo-delete", "P", "one");
        let task = h.state_mut().shell.ws.put("Add task", Task::new("Call"));
        write_at_end(&mut h);
        write(&mut h, "x");
        h.state_mut().shell.run(Cmd::Delete(vec![Ref::new(core_model::RefKind::Task, task)]));
        h.run();
        press(&mut h, CTRL, Key::Z);
        assert_eq!((h.state().shell.ws.tasks.items().len(), body(&mut h, &id).as_str()), (1, "onex"));
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "one");
    }

    #[test]
    fn undo_after_the_message_took_a_step_back_goes_on_with_the_text() {
        let (mut h, id) = with("page-undo-message", "P", "one");
        h.state_mut().shell.ws.put("Add task", Task::new("Call"));
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        h.state_mut().shell.run(Cmd::Go(Route::Page(id.clone())));
        h.run();
        write_at_end(&mut h);
        write(&mut h, "x");
        press(&mut h, CTRL, Key::A);
        h.get_by_label("Make tasks").click();
        h.run_ok();
        h.get_by_label("Undo").click();
        h.run_ok();
        press(&mut h, CTRL, Key::Z);
        let left: Vec<_> = h.state().shell.ws.tasks.items().iter().map(|t| t.title.clone()).collect();
        assert_eq!((left, body(&mut h, &id).as_str()), (vec!["Call".to_string()], "one"));
    }

    #[test]
    fn redo_in_a_page_does_not_do_again_what_was_undone_elsewhere() {
        let (mut h, id) = with("page-redo-elsewhere", "P", "one");
        let task = h.state_mut().shell.ws.put("Add task", Task::new("Call"));
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.state_mut().shell.run(Cmd::Delete(vec![Ref::new(core_model::RefKind::Task, task)]));
        h.state_mut().shell.run(Cmd::Undo);
        h.run();
        h.state_mut().shell.run(Cmd::Go(Route::Page(id)));
        h.run();
        write_at_end(&mut h);
        h.state_mut().shell.run(Cmd::Redo);
        h.run();
        assert_eq!(h.state().shell.ws.tasks.items().len(), 1);
        assert!(toasts(&h).contains("nothing to redo"));
    }

    #[test]
    fn words_that_are_composed_stay_when_the_cursor_or_the_person_goes() {
        let (mut h, id) = with("page-ime-leave", "P", "one\ntwo ");
        let compose = |h: &mut App_, text: &str| {
            h.event(Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None }));
            h.run_ok();
        };
        write_at_end(&mut h);
        compose(&mut h, "日本");
        let start = origin(&h) + vec2(2.0, 12.0);
        click_at(&mut h, start, Modifiers::NONE);
        assert_eq!(body(&mut h, &id), "one\ntwo 日本");
        h.event(Event::Ime(ImeEvent::Commit("\n".into())));
        h.run_ok();
        assert_eq!(body(&mut h, &id), "one\ntwo 日本");
        press(&mut h, CTRL, Key::End);
        compose(&mut h, "語");
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        assert_eq!(body(&mut h, &id), "one\ntwo 日本語");
    }

    #[test]
    fn a_title_is_shown_as_it_was_kept() {
        let (mut h, id) = with("page-spaces", "P", "x");
        h.get_by_label("Title").focus();
        h.run();
        press(&mut h, CTRL, Key::End);
        write(&mut h, "  \n");
        assert_eq!(page(&h, &id).title, "P");
        assert_eq!(h.get_by_label("Title").value().unwrap(), "P");
    }

    #[test]
    fn a_box_is_ticked_with_a_click_or_a_key() {
        let (mut h, id) = with("page-box", "P", "- [ ] milk\n- [x] bread\n1. [ ] eggs");
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "milk").click();
        h.run_ok();
        assert_eq!(body(&mut h, &id), "- [x] milk\n- [x] bread\n1. [ ] eggs");
        write_at_end(&mut h);
        press(&mut h, CTRL, Key::Enter);
        assert_eq!(body(&mut h, &id), "- [x] milk\n- [x] bread\n1. [x] eggs");
        press(&mut h, CTRL, Key::Z);
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "- [ ] milk\n- [x] bread\n1. [ ] eggs");
    }

    #[test]
    fn a_slash_opens_the_blocks_and_brackets_the_titles() {
        let (mut h, id) = with("page-menus", "P", "");
        h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Reading list", "");
        write_at_end(&mut h);
        write(&mut h, "/tod");
        assert!(h.query_by_label("Checklist").is_some());
        write(&mut h, "\nmilk\n");
        assert_eq!(body(&mut h, &id), "- [ ] milk\n- [ ] ");
        write(&mut h, "\n/");
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert!(h.query_by_label("Checklist").is_none());
        write(&mut h, "x\nsee [[rea");
        assert!(h.query_by_label("Reading list").is_some(), "{}", body(&mut h, &id));
        write(&mut h, "\n!");
        assert_eq!(body(&mut h, &id), "- [ ] milk\n/x\nsee [[Reading list]]!");
        write(&mut h, "\n/");
        for _ in 0..3 {
            press(&mut h, Modifiers::NONE, Key::ArrowDown);
        }
        press(&mut h, Modifiers::NONE, Key::ArrowUp);
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert!(body(&mut h, &id).ends_with("!\n### "));
    }

    #[test]
    fn a_new_table_has_no_bars_and_waits_for_a_selection() {
        let (mut h, id) = with("page-new-table", "P", "words above\n\n");
        write_at_end(&mut h);
        write(&mut h, "/tab\n");
        assert!(body(&mut h, &id).contains("| Column 1 | Column 2 |"));
        let bar = |shape: &egui::Shape| matches!(shape, egui::Shape::Text(text) if text.galley.text() == "|");
        assert!(!h.output().shapes.iter().any(|s| bar(&s.shape)));
        assert!(h.query_by_label("Turn into").is_none(), "nobody selected anything");
        press(&mut h, Modifiers::NONE, Key::Tab);
        assert!(h.query_by_label("Turn into").is_none(), "the next cell");
        press(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
        assert!(h.query_by_label("Turn into").is_some());
        press(&mut h, CTRL, Key::B);
        assert!(h.query_by_label("Turn into").is_some());
    }

    #[test]
    fn the_menu_of_links_always_shows_the_row_for_a_new_note() {
        let (mut h, id) = with("page-link-new", "P", &"line\n".repeat(60));
        for n in 0..9 {
            h.state_mut().shell.ws.pages.create(Shelf::Notes, "", &format!("Seed {n}"), "");
        }
        h.set_size(vec2(1100.0, 300.0));
        write_at_end(&mut h);
        write(&mut h, "[[see");
        let room = h.ctx.content_rect();
        assert!(room.contains_rect(h.get_by_label("Make the note: see").rect()));
        h.get_by_label("Make the note: see").click();
        h.run_ok();
        h.run_steps(2);
        assert!(body(&mut h, &id).ends_with("[[see]]"));
    }

    /// Where the text cursor is on the screen.
    fn caret(h: &App_) -> Rect {
        h.output().platform_output.ime.expect("the page takes keys").cursor_rect
    }

    const MIXED: &str = "\
Most of the work happens before anyone writes a line, and this one is long enough that it goes on in a second row of the page.

## What we **want**

- A window that opens *at once*
  - plain files
- [ ] Try it
1. First

> A tool should do its work and get out of the way.

| Part | Who has it now | When |
|---|---|---|
| Shelf | Mira | Monday, or when the rain is over and everyone who wants to help is back from the long way round |
| Editor | Jonas and Lea | Thursday |

```rust
let a = 1;
```

The end.";

    #[test]
    fn a_click_puts_the_cursor_where_it_is_seen() {
        let (mut h, _) = with("page-round", "P", MIXED);
        h.set_size(vec2(1000.0, 1200.0));
        h.get_by_label("Text of the page").focus();
        h.run();
        press(&mut h, CTRL, Key::Home);
        let mut wrong = Vec::new();
        for (place, letter) in MIXED.char_indices() {
            let before = caret(&h);
            // Beside a row of a table there is no text, and a click goes into its cell.
            let is_beside = before.height() < 14.5;
            if !is_beside {
                click_at(&mut h, before.center() + vec2(0.6, 0.0), Modifiers::NONE);
                let after = caret(&h);
                if (after.center() - before.center()).length() > 1.5 {
                    wrong.push(format!("{place} {letter:?}: {before:?} {after:?}"));
                    press(&mut h, CTRL, Key::Home);
                    for _ in 0..place {
                        press(&mut h, Modifiers::NONE, Key::ArrowRight);
                    }
                }
            }
            press(&mut h, Modifiers::NONE, Key::ArrowRight);
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_arrows_go_through_a_table_with_cells_of_many_rows() {
        let (mut h, _) = with("page-table-walk", "P", MIXED);
        h.set_size(vec2(1000.0, 1200.0));
        h.get_by_label("Text of the page").focus();
        h.run();
        for right in [0, 3, 30, 70] {
            press(&mut h, CTRL, Key::Home);
            for _ in 0..right {
                press(&mut h, Modifiers::NONE, Key::ArrowRight);
            }
            for key in [Key::ArrowDown, Key::ArrowUp] {
                let mut places = vec![caret(&h)];
                for _ in 0..60 {
                    press(&mut h, Modifiers::NONE, key);
                    let now = caret(&h);
                    if now == places[places.len() - 1] {
                        break;
                    }
                    places.push(now);
                }
                let (first, last) = (places[0].center().y, places[places.len() - 1].center().y);
                assert!((last - first).abs() > 450.0, "{right} {key:?}: {places:#?}");
            }
        }
    }

    #[test]
    fn a_cell_with_nothing_but_a_wide_space_can_be_shown() {
        let body = "| a | b |\n|---|---|\n|\u{a0}|\u{3000}|\n";
        let (mut h, id) = with("page-wide-space", "P", body);
        write_at_end(&mut h);
        for _ in 0..12 {
            press(&mut h, Modifiers::NONE, Key::ArrowLeft);
        }
        assert_eq!(super::tests::body(&mut h, &id), body);
    }

    #[test]
    fn a_menu_stays_where_it_opened_while_typing_goes_on() {
        let (mut h, _) = with("page-menu-place", "P", "");
        h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Reading list", "");
        write_at_end(&mut h);
        write(&mut h, "see [[r");
        let first = h.get_by_label("Reading list").rect().min;
        write(&mut h, "eading");
        assert_eq!(h.get_by_label("Reading list").rect().min, first);
    }

    #[test]
    fn links_open_pages_and_offer_to_make_missing_ones() {
        let (mut h, id) =
            with("page-links", "P", "[[Reading list]]\n[[Nothing yet]]\n[somewhere else](../../../../etc/passwd)");
        let list = h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Reading list", "# Top\n");
        let at = origin(&h);
        click_at(&mut h, at + vec2(20.0, 12.0), Modifiers::NONE);
        assert_eq!(h.state().shell.route, Route::Page(list), "{at:?} {}", toasts(&h));
        visit(&mut h, &id);
        click_at(&mut h, at + vec2(20.0, 62.0), Modifiers::NONE);
        assert!(toasts(&h).contains("out of the workspace"), "{}", toasts(&h));
        write_at_end(&mut h);
        click_at(&mut h, at + vec2(20.0, 37.0), CTRL);
        h.get_by_label("Create page").click();
        h.run();
        let Route::Page(new) = h.state().shell.route.clone() else { panic!("the new page is not open") };
        assert_eq!(page(&h, &new).title, "Nothing yet");
        assert_eq!(page(&h, &new).shelf, Shelf::Documents);
    }

    #[test]
    fn links_that_run_something_or_read_other_files_are_refused() {
        for (i, link) in
            ["file:///etc/passwd", "JavaScript:alert(1)", "data:text/html,x", "smb://host/x", "/etc/passwd"]
                .iter()
                .enumerate()
        {
            let (mut h, _) = with(&format!("page-refused-{i}"), "P", &format!("[a long name](<{link}>)"));
            let at = origin(&h) + vec2(20.0, 12.0);
            click_at(&mut h, at, Modifiers::NONE);
            let said = toasts(&h);
            assert!(said.contains("is not opened") || said.contains("out of the workspace"), "{link}: {said}");
            let opened = |c: &egui::OutputCommand| matches!(c, egui::OutputCommand::OpenUrl(_));
            assert!(!h.output().platform_output.commands.iter().any(opened), "{link}");
        }
    }

    #[test]
    fn a_wide_picture_fills_the_column() {
        let (mut h, id) = with("page-wide-picture", "P", "x\n![](attachments/a.png)\nx");
        put_wide_picture(&h);
        h.state_mut().shell.run(Cmd::Go(Route::Home(None)));
        h.run();
        visit(&mut h, &id);
        let column = h.get_by_label("Text of the page").rect().shrink2(vec2(super::super::layout::MARGIN, 0.0));
        let drawn = wide_pictures(&mut h);
        assert!((drawn[0].width() - column.width()).abs() < 1.0, "{drawn:?} in {column:?}");
    }

    fn put_wide_picture(h: &App_) {
        let picture = egui::ColorImage::filled([1500, 100], egui::Color32::RED);
        let folder = h.state().shell.ws.attachments();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.png"), images::to_png(&picture).unwrap()).unwrap();
    }

    /// The large pictures on the screen, once there is one.
    fn wide_pictures(h: &mut App_) -> Vec<egui::Rect> {
        for _ in 0..100 {
            h.step();
            let drawn: Vec<egui::Rect> = h.output().shapes.iter().filter_map(|s| wide_picture(&s.shape)).collect();
            if !drawn.is_empty() {
                return drawn;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no picture is drawn");
    }

    fn wide_picture(shape: &egui::Shape) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Vec(all) => all.iter().find_map(wide_picture),
            egui::Shape::Rect(r) => r.brush.as_ref().and(Some(r.rect)).filter(|r| r.width() > 300.0),
            _ => None,
        }
    }

    #[test]
    fn a_picture_that_was_missing_shows_when_it_is_there() {
        let (mut h, _) = with("page-late-picture", "P", "x\n![](attachments/a.png)\nx");
        settle(&mut h);
        put_wide_picture(&h);
        assert_eq!(wide_pictures(&mut h).len(), 1);
    }

    #[test]
    fn tasks_are_made_from_the_selected_lines() {
        let (mut h, id) = with("page-tasks", "P", "- call **Mira**\n\n- [ ] buy milk\nrest");
        write_at_end(&mut h);
        press(&mut h, Modifiers::NONE, Key::ArrowUp);
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::Home);
        write_nothing(&mut h);
        h.get_by_label("Make tasks").click();
        h.run_ok();
        let tasks: Vec<Task> = h.state().shell.ws.tasks.items().to_vec();
        let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["call Mira", "buy milk"]);
        assert!(tasks.iter().all(|t| t.links == [Ref::new(core_model::RefKind::Document, id.clone())]));
        press(&mut h, CTRL, Key::Z);
        assert!(h.state().shell.ws.tasks.items().is_empty(), "undo takes back the last thing done");
        assert_eq!(body(&mut h, &id), "- call **Mira**\n\n- [ ] buy milk\nrest");
    }

    fn write_nothing(h: &mut App_) {
        h.run_ok();
    }

    #[test]
    fn words_are_found_in_the_page() {
        let (mut h, id) = with("page-find", "P", &"one two\nTWO three\n".repeat(3));
        write_at_end(&mut h);
        press(&mut h, CTRL, Key::F);
        write(&mut h, "two");
        assert!(h.query_by_label("1 of 6").is_some());
        press(&mut h, Modifiers::NONE, Key::Enter);
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert!(h.query_by_label("3 of 6").is_some());
        press(&mut h, Modifiers::SHIFT, Key::Enter);
        assert!(h.query_by_label("2 of 6").is_some());
        press(&mut h, Modifiers::NONE, Key::Escape);
        write(&mut h, "2");
        assert_eq!(body(&mut h, &id), "one two\n2 three\none two\nTWO three\none two\nTWO three\n");
    }

    #[test]
    fn the_panel_shows_what_belongs_to_a_page() {
        let (mut h, id) = with("page-inspector", "Plan P", "# One\n\n[[Q]] [[Gone]]\n\n## Two\n");
        h.set_size(vec2(1300.0, 800.0));
        h.run_ok();
        let ws = &mut h.state_mut().shell.ws;
        let q = ws.pages.create(Shelf::Notes, "", "Q", "- read [[Plan P]] first");
        ws.pages.create(Shelf::Notes, "", "R", "one\n\nThis is about plan p too.");
        let mut task = Task::new("Finish P");
        task.links = vec![Ref::new(core_model::RefKind::Document, id.clone())];
        ws.put("Add task", task);
        let today = time::today();
        let mut event = core_model::calendar::Event::new(
            "Talk about P",
            core_model::calendar::When::Day { first: today, last: today },
        );
        event.links = vec![Ref::new(core_model::RefKind::Document, id.clone())];
        ws.put("Add event", event);
        click(&mut h, "Inspector");
        assert!(h.query_by_label("Tasks from here, 1").is_some() && h.query_by_label("Events from here, 1").is_some());
        for label in ["One", "Two", "Finish P", "Talk about P", "File, Plan P.md", "Words, 4", "Place, Documents"] {
            assert!(h.query_all_by_label(label).count() > 0, "{label} is missing");
        }
        click(&mut h, "Linked");
        for label in ["Linked from, 1", "Links to, 2", "Gone", "Not linked yet, 1"] {
            assert!(h.query_all_by_label(label).count() > 0, "{label} is missing");
        }
        panel_row(&h, "R").click();
        h.run_ok();
        assert_eq!(h.state().shell.ws.pages.get(&at(&h)).unwrap().title, "R");
        visit(&mut h, &id);
        panel_row(&h, "Q").click();
        h.run_ok();
        assert_eq!(h.state().shell.route, Route::Page(q));
    }

    fn at(h: &App_) -> Id {
        match &h.state().shell.route {
            Route::Page(id) => id.clone(),
            route => panic!("{route:?}"),
        }
    }

    /// Something in the panel, not in the sidebar.
    fn panel_row<'a>(h: &'a App_, label: &'a str) -> egui_kittest::Node<'a> {
        h.query_all_by_label(label).max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x)).expect(label)
    }

    #[test]
    fn an_earlier_text_is_read_and_put_back() {
        let (mut h, id) = with("page-history", "P", "We print the most difficult one first.\n");
        for (text, by) in [
            ("We print the largest one first.\n", Author::Agent("Helper".into())),
            ("We print nothing.\n", Author::You),
        ] {
            let ws = &mut h.state_mut().shell.ws;
            ws.pages.set_body(&id, text, by);
            ws.pages.close_version(&id, &ws.writer);
        }
        h.run_ok();
        click(&mut h, "Inspector");
        click(&mut h, "History");
        assert!(h.query_by_label("Restore this one").is_none(), "what is written now is chosen");
        h.get_by_label_contains("Helper, 2 words").click();
        h.run_ok();
        let paper = theme().tint(Tint::Purple).paper;
        let marked = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(rect) if rect.fill == paper => Some(rect.rect.width()),
            _ => None,
        });
        let marked: Vec<f32> = marked.collect();
        assert!(!marked.is_empty() && marked.iter().all(|width| *width > 12.0), "{marked:?}");
        let shown = h.get_by_label("An earlier text of the page").value().unwrap();
        assert!(shown.contains("difficult") && shown.contains("largest") && !shown.contains("nothing"), "{shown}");
        h.get_by_label("An earlier text of the page").focus();
        h.run_ok();
        write(&mut h, "no");
        assert_eq!(body(&mut h, &id), "We print nothing.\n", "it can only be read");
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert!(h.query_by_label("Text of the page").is_some());
        h.get_by_label_contains("Helper, 2 words").click();
        h.run_ok();
        click(&mut h, "Restore this one");
        assert_eq!(body(&mut h, &id), "We print the largest one first.\n");
        h.get_by_label("Text of the page").focus();
        h.run_ok();
        assert!(toasts(&h).contains("Undo brings the newer text back"));
        press(&mut h, CTRL, Key::Z);
        assert_eq!(body(&mut h, &id), "We print nothing.\n");
        assert!(!toasts(&h).contains("Undo brings the newer text back"), "{}", toasts(&h));
    }

    #[test]
    fn an_earlier_text_of_a_very_large_page_is_put_back() {
        let (mut h, id) = with("page-large-history", "Log", "short\n");
        let large = "a line of plain text\n".repeat(110_000);
        let ws = &mut h.state_mut().shell.ws;
        ws.pages.set_body(&id, &large, Author::Outside);
        ws.pages.close_version(&id, &ws.writer);
        h.run_ok();
        assert!(h.query_by_label_contains("very large").is_some());
        click(&mut h, "Inspector");
        click(&mut h, "History");
        h.get_by_label_contains("the first one").click();
        h.run_ok();
        click(&mut h, "Restore this one");
        assert_eq!(body(&mut h, &id), "short\n");
        assert!(h.query_by_label("Text of the page").is_some());
        assert!(!toasts(&h).contains("Undo"), "{}", toasts(&h));
        let ws = &h.state().shell.ws;
        assert!(ws.pages.versions(&id, &ws.writer).iter().any(|version| *version.text == *large));
    }

    #[test]
    fn the_history_says_how_long_it_is_kept() {
        let (mut h, _) = with("page-history-days", "P", "text");
        click(&mut h, "Inspector");
        click(&mut h, "History");
        for (days, words) in [(90, "for 90 days."), (30, "for 30 days."), (365, "for 1 year.")] {
            h.state_mut().shell.config.history_days = days;
            h.run_ok();
            assert!(h.query_by_label_contains(words).is_some(), "{words}");
        }
    }

    #[test]
    fn the_icon_the_star_and_the_boxes_are_on_the_page() {
        let text = format!("- [x] one\n{}- [ ] two\n- [ ] three", "words\n\n".repeat(60));
        let (mut h, id) = with("page-chips", "P", &text);
        click(&mut h, "Add an icon");
        click(&mut h, "Teal");
        click(&mut h, "bulb");
        assert_eq!(page(&h, &id).icon.as_deref(), Some("bulb teal"));
        click(&mut h, "Icon of the page");
        click(&mut h, "No icon");
        assert_eq!(page(&h, &id).icon, None);
        click(&mut h, "Add to favorites");
        assert!(page(&h, &id).pinned);
        let place = h.get_by_label("Remove from favorites").rect();
        let orange = format!("{:?}", theme().accent);
        let star = h.output().shapes.iter().filter(|s| place.contains_rect(s.shape.visual_bounding_rect()));
        assert!(
            !star.into_iter().any(|s| format!("{:?}", s.shape).contains(&orange)),
            "the star has the color of the text"
        );
        click(&mut h, "Remove from favorites");
        assert!(!page(&h, &id).pinned);
        let before = origin(&h).y;
        click(&mut h, "Boxes, 1 of 3 done");
        settle(&mut h);
        assert!(origin(&h).y < before - 500.0, "it goes to the first open one");
        press(&mut h, CTRL, Key::Enter);
        assert!(h.query_by_label("Boxes, 2 of 3 done").is_some());
    }

    #[test]
    fn a_line_has_handles_to_add_and_to_move() {
        let (mut h, id) = with("page-handles", "P", "one\n\ntwo\n\nthree");
        h.set_size(vec2(1300.0, 800.0));
        h.run_ok();
        let hover = |h: &mut App_, line: f32| {
            let at = origin(h) + vec2(20.0, 12.0 + line * 35.0);
            h.hover_at(at);
            h.run_ok();
        };
        assert!(h.query_by_label("Move this block").is_none());
        hover(&mut h, 1.0);
        click(&mut h, "Move this block");
        click(&mut h, "Move up");
        assert_eq!(body(&mut h, &id), "two\n\none\n\nthree");
        hover(&mut h, 0.0);
        let from = h.get_by_label("Move this block").rect().center();
        h.hover_at(from);
        h.run_ok();
        h.drag_at(from);
        h.run_ok();
        for y in [20.0, 60.0, 90.0] {
            h.hover_at(from + vec2(0.0, y));
            h.run_ok();
        }
        h.drop_at(from + vec2(0.0, 90.0));
        h.run_ok();
        assert_eq!(body(&mut h, &id), "one\n\nthree\n\ntwo");
        hover(&mut h, 0.0);
        click(&mut h, "Add a line below");
        assert!(h.query_by_role_and_label(egui::accesskit::Role::MenuItem, "Heading 1").is_some());
        write(&mut h, "check");
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(body(&mut h, &id), "one\n\n- [ ] \n\nthree\n\ntwo");
    }

    #[test]
    fn tags_project_and_place_are_edited_under_the_title() {
        let (mut h, id) = with("page-facts", "P", "text #inline");
        let ws = &mut h.state_mut().shell.ws;
        let project = core_model::projects::Project::new("Garden", core_model::projects::Tint::Green);
        let project = ws.put("Add project", project);
        ws.pages.create(Shelf::Documents, "Work", "Other", "");
        h.run();
        h.get_by_label("Tags, not set").click();
        h.run_ok();
        write(&mut h, "one, #two\n");
        write(&mut h, "three\n");
        assert_eq!(page(&h, &id).tags, ["one", "two", "three"]);
        h.get_by_label("two").click();
        h.run_ok();
        press(&mut h, Modifiers::NONE, Key::Escape);
        assert_eq!(page(&h, &id).tags, ["one", "three"]);
        h.get_by_label("Project, not set").click();
        h.run_ok();
        h.get_all_by_label("Garden").last().unwrap().click();
        h.run_ok();
        assert_eq!(page(&h, &id).project, Some(project));
        click(&mut h, "Inspector");
        click(&mut h, "Place, Documents");
        h.get_all_by_label_contains("Work").last().unwrap().click();
        h.run_ok();
        assert_eq!(page(&h, &id).folder, "Work");
        assert_eq!(body(&mut h, &id), "text #inline");
        write_at_end(&mut h);
        write(&mut h, "x");
        assert!(file(&mut h, &id).ends_with("text #inlinex"));
    }

    #[test]
    fn a_very_large_page_can_only_be_read() {
        let text = "a line of plain text\n".repeat(110_000);
        let (mut h, id) = with("page-large", "Log", &text);
        assert!(h.query_by_label_contains("very large").is_some());
        assert!(h.query_by_label("Text of the page").is_none());
        h.event(Event::Text("x".into()));
        h.run_ok();
        assert_eq!(body(&mut h, &id), text);
        h.get_by_label("More").click();
        h.run_ok();
        assert!(h.query_by_label("Duplicate").is_some());
        assert!(h.query_by_label("Find in this page").is_none());
    }

    /// Rolls numbers that are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, most: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % most as u64) as usize
        }

        fn one<T: Copy>(&mut self, of: &[T]) -> T {
            of[self.below(of.len())]
        }
    }

    fn some_key(dice: &mut Dice) -> Event {
        let key = dice.one(&[
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::Enter,
            Key::Enter,
            Key::Backspace,
            Key::Delete,
            Key::Tab,
            Key::Escape,
            Key::B,
            Key::I,
            Key::K,
            Key::A,
            Key::Backtick,
            Key::Num1,
        ]);
        let letter = matches!(key, Key::B | Key::I | Key::K | Key::A | Key::Backtick | Key::Num1);
        let mut modifiers = if letter { CTRL } else { dice.one(&[Modifiers::NONE, Modifiers::NONE, CTRL]) };
        // Without Shift, Ctrl+K belongs to the palette.
        modifiers.shift = key == Key::K || dice.below(3) == 0;
        modifiers.alt = key == Key::Num1;
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    /// Does what a hasty person may do. Whatever comes, the page holds what
    /// the editor shows, and undo leads back to the first text.
    #[test]
    fn a_page_holds_its_text_whatever_is_pressed() {
        const WORDS: [&str; 16] = [
            "a",
            "é",
            "e\u{301}",
            "👩‍👩‍👧",
            " ",
            "/",
            "/ta",
            "[[",
            "[[R",
            "- ",
            "- [ ] ",
            "| a | b |",
            "**",
            "`",
            "> ",
            "1. ",
        ];
        for round in 0..4 {
            let mut dice = Dice(0x2545_F491_4F6C_DD1D + round);
            let text =
                if round % 2 == 0 { SAMPLE } else { "one\n\n| a | b |\n| --- | --- |\n| c | d |\n\n```\nx\n```" };
            let (mut h, id) = with(&format!("page-hasty-{round}"), "P", text);
            let mut start = text.to_string();
            h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Reading list", "");
            write_at_end(&mut h);
            for _ in 0..120 {
                if h.ctx.memory(|m| m.focused()).is_none() {
                    h.get_by_label("Text of the page").focus();
                    h.step();
                }
                match dice.below(12) {
                    0 => {
                        let area = h.get_by_label("Text of the page").rect().intersect(h.ctx.content_rect());
                        let part = vec2(dice.below(100) as f32, dice.below(100) as f32) / 100.0;
                        click_at(&mut h, area.lerp_inside(part), dice.one(&[Modifiers::NONE, Modifiers::SHIFT]));
                    }
                    1 => h.input_mut().events.push(Event::Paste("two\r\nlines\r".into())),
                    2 => h.input_mut().events.push(Event::Cut),
                    3..=6 => {
                        let word = dice.one(&WORDS);
                        h.input_mut().events.push(Event::Text(word.into()));
                    }
                    _ => {
                        let key = some_key(&mut dice);
                        h.input_mut().events.push(key);
                    }
                }
                h.step();
                if let Some(cancel) = h.query_by_label("Cancel") {
                    cancel.click();
                    h.run_ok();
                }
                if h.state().shell.route != Route::Page(id.clone()) {
                    // Every visit has its own undo.
                    visit(&mut h, &id);
                    start = body(&mut h, &id);
                }
            }
            h.get_by_label("Text of the page").focus();
            h.run();
            press(&mut h, Modifiers::NONE, Key::ArrowLeft);
            let after = body(&mut h, &id);
            assert!(!after.contains('\r'));
            assert!(file(&mut h, &id).ends_with(&after));
            for _ in 0..200 {
                press(&mut h, CTRL, Key::Z);
            }
            assert_eq!(body(&mut h, &id), start, "round {round}");
            for _ in 0..200 {
                press(&mut h, CTRL, Key::Y);
            }
            assert_eq!(body(&mut h, &id), after, "round {round}");
        }
    }

    #[test]
    fn an_idle_page_is_not_drawn_again() {
        let (mut h, _) = with("page-idle", "P", SAMPLE);
        write_at_end(&mut h);
        h.state_mut().shell.ws.save_and_wait().unwrap();
        let quiet = |h: &App_| h.output().viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
        for _ in 0..12 {
            std::thread::sleep(quiet(&h).min(std::time::Duration::from_secs(2)));
            h.run();
        }
        assert!(quiet(&h) > std::time::Duration::from_secs(5), "drawn again after {:?}", quiet(&h));
    }

    /// Prints how long a frame takes while typing at the end of a page. The last
    /// page is one long table.
    #[test]
    #[ignore = "measures time, run it by hand"]
    fn measure() {
        let table = format!("| Part | Who |\n|---|---|\n{}", "| Shelf | Mira and Jonas |\n".repeat(20_000));
        let pages = [5, 100, 500, 1024].map(|size| SAMPLE.repeat(size * 1024 / SAMPLE.len() + 1));
        for (i, text) in pages.into_iter().chain([table]).enumerate() {
            let (mut h, id) = with(&format!("page-measure-{i}"), "P", &text);
            h.set_size(vec2(1440.0, 900.0));
            write_at_end(&mut h);
            settle(&mut h);
            let type_on = |h: &mut App_| {
                let mut times = Vec::new();
                for i in 0..200 {
                    h.event(Event::Text(if i % 6 == 5 { " ".into() } else { "a".into() }));
                    let start = Instant::now();
                    h.step();
                    times.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(f64::total_cmp);
                (times[100], times[199])
            };
            let (median, slowest) = type_on(&mut h);
            let start = Instant::now();
            h.step();
            let idle = start.elapsed().as_secs_f64() * 1000.0;
            press(&mut h, CTRL, Key::F);
            write(&mut h, "é");
            h.get_by_label("Text of the page").focus();
            h.run_ok();
            let (with_find, slowest_with_find) = type_on(&mut h);
            println!(
                "{} KB, {} words: median {median:.2} ms, slowest of 200 {slowest:.2} ms, a frame without typing \
                 {idle:.2} ms, with the find bar open {with_find:.2} ms, slowest {slowest_with_find:.2} ms",
                text.len() / 1024,
                word_count(&body(&mut h, &id)),
            );
        }
    }

    // What it looks like

    fn furnished(name: &str, size: [f32; 2], theme: ThemeChoice, zoom: f32) -> (App_, Id) {
        let mut made = None;
        let config = Config { theme, zoom, ..Config::default() };
        let mut h = testing::app_with(name, size, config, |ws| {
            let project = core_model::projects::Project::new("Spring release", core_model::projects::Tint::Green);
            let project = ws.put("Add project", project);
            ws.pages.create(
                Shelf::Notes,
                "",
                "Reading list",
                "Next to [[Plan for the spring]] there is more to read.\n",
            );
            let png = import::attachment_bytes(ws, PNG, "mark.png").unwrap();
            let body = SAMPLE.replacen(
                "## What we want",
                &format!("![]({})\n\n## What we want", import::attachment_link(&png)),
                1,
            );
            let id = ws.pages.create(Shelf::Documents, "Work/Plans", "Plan for the spring", &body);
            ws.pages.edit(&id, |p| (p.project, p.tags) = (Some(project), vec!["plan".into(), "work".into()]));
            let mut task = Task::new("Go through the plan with Lea");
            task.links = vec![Ref::new(core_model::RefKind::Document, id.clone())];
            ws.put("Add task", task);
            made = Some(id);
        });
        let id = made.unwrap();
        visit(&mut h, &id);
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        (h, id)
    }

    #[test]
    #[ignore = "draws pictures to look at, run it by hand"]
    fn shots() {
        let (mut h, _) = furnished("pages-shot-1", [1180.0, 900.0], ThemeChoice::Dark, 1.0);
        testing::shot(&mut h, "pages-page-dark");
        h.state_mut().shell.inspector = true;
        write_at_end(&mut h);
        press(&mut h, Modifiers::NONE, Key::ArrowUp);
        write(&mut h, "/");
        testing::shot(&mut h, "pages-page-slash");
        write(&mut h, "head");
        press(&mut h, Modifiers::NONE, Key::Escape);
        press(&mut h, CTRL, Key::Z);
        testing::shot(&mut h, "pages-page-end");
        let (mut h, _) = furnished("pages-shot-2", [1180.0, 900.0], ThemeChoice::Light, 1.0);
        h.state_mut().shell.inspector = true;
        write_at_end(&mut h);
        press(&mut h, CTRL, Key::Home);
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::ArrowRight);
        press(&mut h, CTRL.plus(Modifiers::SHIFT), Key::ArrowRight);
        testing::shot(&mut h, "pages-page-light");
        let (mut h, _) = furnished("pages-shot-3", [480.0, 800.0], ThemeChoice::Dark, 1.0);
        testing::shot(&mut h, "pages-page-narrow");
        let (mut h, _) = furnished("pages-shot-4", [1600.0, 900.0], ThemeChoice::Light, 1.5);
        write_at_end(&mut h);
        press(&mut h, CTRL, Key::F);
        write(&mut h, "the");
        testing::shot(&mut h, "pages-page-wide");
        let text = "## Marks near the cursor\n\n![A photo](attachments/gone.png)\n\n- one\n- **two** and `three`\n\n> said\n\nSee [[rea";
        let (mut h, _) = with("pages-shot-5", "Links", text);
        h.state_mut().shell.ws.pages.create(Shelf::Notes, "", "Reading list", "");
        h.state_mut().shell.ws.pages.create(Shelf::Documents, "Work", "Research about readers", "");
        write_at_end(&mut h);
        write(&mut h, "d");
        testing::shot(&mut h, "pages-page-complete");
        press(&mut h, Modifiers::NONE, Key::Escape);
        write(&mut h, " me]]");
        press(&mut h, CTRL, Key::Home);
        for _ in 0..5 {
            press(&mut h, Modifiers::NONE, Key::ArrowDown);
        }
        for _ in 0..3 {
            press(&mut h, Modifiers::NONE, Key::ArrowRight);
        }
        testing::shot(&mut h, "pages-page-marks");
        let (mut h, _) = with("pages-shot-6", "Log", &"a line of plain text\n".repeat(110_000));
        testing::shot(&mut h, "pages-page-large");
    }

    const BEDS: &str = "\
Three beds along the south wall. The long one gets sun from ten until four, the two short ones lose it after lunch.

## What goes where

| Bed | Size | First | Then |
|---|---|---|---|
| **Long** | 4.8 by 1.2 m | Peas | Beans and sweetcorn |
| **Left** | 2.4 by 1.2 m | Lettuce | Leeks |
| **Right** | 2.4 by 1.2 m | Early potatoes | Kale |

## Before we dig

- [x] Measure the wall twice
- [ ] Move the old path 30 cm to the left
- [ ] Ask if the tap can stay on in October

The path matters more than it looks. If the barrow cannot turn at the end of the long bed, every load of compost is carried by hand, *and we did that last year.* So the [[Garden map]] now shows a wider corner by the tap.

## After the frost

Beans go out in the second week of May.
";

    /// A workspace with notes of some weeks. The first one is about beds.
    pub fn garden(name: &str, size: [f32; 2], theme: ThemeChoice) -> (App_, Id) {
        let dir = fsx::scratch(name);
        let notes = [
            ("Garden", "Bed layout", 20, BEDS),
            (
                "Studio",
                "Card texts",
                130,
                "- [x] Spring, front and back\n- [ ] Thank you, short one\n- [ ] Open studios invitation\n- [ ] Birthday, the one with the hare\n",
            ),
            (
                "Recipes",
                "Bread that works",
                170,
                "500 g flour, 350 g water, 10 g salt.\n\nFold it four times, then leave it cold until morning.\n",
            ),
            (
                "Studio",
                "Paper and ink samples",
                1500,
                "- Rough white, 300 g, takes ink well\n- Smooth cream is too yellow\n- Ask for the grey again\n",
            ),
            (
                "Garden",
                "Things the neighbour said",
                1600,
                "The hedge can come down to a metre. She has a ladder we can use, and apples in September.\n",
            ),
            (
                "Garden",
                "Seed list",
                5000,
                "- [x] Beans, saved from last year\n- [ ] Seed potatoes, 3 kg\n- [ ] Two kinds of tomatoes\n",
            ),
            ("Studio", "New room, first look", 8000, "North light, dry walls, one stubborn window.\n"),
            ("Recipes", "Soup for ten", 9000, "Double the leeks. Bring the big pot back. #winter\n"),
            ("Studio", "Names for the hare", 9500, "- Bramble\n- Thursday\n- Mr. Oats\n"),
            ("Garden", "Planting guide", 90_000, "See the [[Bed layout]] before sowing the beans.\n"),
            ("Recipes", "Plum jam", 91_000, "Equal parts, less sugar than they say.\n"),
        ];
        for (folder, title, minutes, body) in notes {
            let folder = dir.join("workspace/notes").join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let at = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(minutes);
            let front = format!("---\ncreated: {at}\nupdated: {at}\n---\n");
            std::fs::write(folder.join(format!("{title}.md")), front + body).unwrap();
        }
        let mut made = None;
        let config = Config { theme, ..Config::default() };
        let mut h = testing::open(&dir, size, config, |ws| {
            let project = core_model::projects::Project::new("Garden plan", core_model::projects::Tint::Green);
            let project = ws.put("Add project", project);
            for (title, done) in [("Order seeds", true), ("Move the old path 30 cm to the left", false)] {
                let mut task = Task::new(title);
                task.project = Some(project.clone());
                if done {
                    task.done = Some(time::now());
                } else {
                    let page = ws.pages.find_title("Bed layout").unwrap();
                    (task.links, task.due) = (vec![reference(page)], Some(time::add_days(time::today(), 2)));
                    made = Some(page.id.clone());
                }
                ws.put("Add task", task);
            }
            ws.pages.edit(made.as_ref().unwrap(), |p| (p.project, p.tags) = (Some(project), vec!["beds".into()]));
            let board = ws.boards.create(core_model::canvas::Info::new("Garden map"));
            let board = ws.boards.open(&board, &mut Vec::new()).unwrap();
            let mut draft = board.edit(core_model::Actor::Human, "Fill");
            for (i, words) in ["Beds", "Water", "Path", "Compost", "Shed"].into_iter().enumerate() {
                let kind = core_model::canvas::Kind::Sticky { text: words.into() };
                let mut node = core_model::canvas::Node::new(kind, 260.0 * (i % 3) as f64, 180.0 * (i / 3) as f64);
                node.tint = core_model::projects::Tint::ALL[i + 1];
                draft.put(node);
            }
            draft.commit().unwrap();
        });
        any_letters(&h);
        // The small pictures of canvases are made when their list is shown.
        h.state_mut().shell.run(Cmd::Go(Route::Canvases));
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.step();
        }
        let id = made.unwrap();
        visit(&mut h, &id);
        h.run_ok();
        (h, id)
    }

    fn click(h: &mut App_, label: &str) {
        h.get_by_label(label).click();
        h.run_ok();
    }

    #[test]
    fn the_outline_goes_to_a_heading() {
        let text = (1..9).map(|i| format!("## Part {i}\n\n{}", "words\n\n".repeat(12))).collect::<String>();
        let (mut h, _) = with("page-outline", "Parts", &text);
        h.set_size(vec2(1300.0, 760.0));
        h.run_ok();
        click(&mut h, "Inspector");
        let before = origin(&h).y;
        click(&mut h, "Part 7");
        settle(&mut h);
        assert!(origin(&h).y < before - 500.0);
        assert!(h.get_by_label("Part 7").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    }

    const SIZES: [(&str, [f32; 2]); 5] = [
        ("wide", [1440.0, 900.0]),
        ("middle", [1180.0, 760.0]),
        ("small", [900.0, 700.0]),
        ("tall", [760.0, 900.0]),
        ("narrow", [480.0, 800.0]),
    ];

    #[test]
    #[ignore = "draws pictures to look at, run it by hand"]
    fn pictures() {
        for (theme, look) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            for (size, window) in SIZES {
                let (mut h, id) = garden(&format!("garden-{look}-{size}"), window, theme);
                testing::shot(&mut h, &format!("note-{size}-{look}"));
                h.state_mut().shell.run(Cmd::Go(Route::Shelf(Shelf::Notes, route::Place::All)));
                h.run_ok();
                testing::shot(&mut h, &format!("notes-list-{size}-{look}"));
                h.state_mut().shell.ws.set_state("notes look", "cards".into());
                h.run_ok();
                testing::shot(&mut h, &format!("notes-{size}-{look}"));
                if size != "wide" {
                    continue;
                }
                h.get_by_label("Card texts").click_modifiers(CTRL);
                h.run_ok();
                h.get_by_label("Seed list").click_modifiers(CTRL);
                h.run_ok();
                testing::shot(&mut h, &format!("notes-selected-{look}"));
                press(&mut h, Modifiers::NONE, Key::Escape);
                h.state_mut().shell.run(Cmd::ToggleSidebar);
                visit(&mut h, &id);
                testing::shot(&mut h, &format!("note-{look}"));
                write_at_end(&mut h);
                write(&mut h, "\n/");
                testing::shot(&mut h, &format!("note-slash-{look}"));
                press(&mut h, Modifiers::NONE, Key::Escape);
                press(&mut h, CTRL, Key::Home);
                press(&mut h, Modifiers::CTRL.plus(Modifiers::SHIFT), Key::ArrowRight);
                press(&mut h, Modifiers::CTRL.plus(Modifiers::SHIFT), Key::ArrowRight);
                h.state_mut().shell.inspector = true;
                h.run_ok();
                testing::shot(&mut h, &format!("note-inspector-{look}"));
                h.state_mut().shell.inspector = false;
                press(&mut h, CTRL, Key::F);
                write(&mut h, "the");
                testing::shot(&mut h, &format!("note-find-{look}"));
            }
        }
    }

    #[test]
    #[ignore = "draws pictures to look at, run it by hand"]
    fn more_pictures() {
        for (theme, look) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            for (size, window) in [("wide", [1440.0, 900.0]), ("least", [360.0, 640.0])] {
                let (mut h, id) = garden(&format!("more-{look}-{size}"), window, theme);
                press(&mut h, Modifiers::NONE, Key::Tab);
                testing::shot(&mut h, &format!("more-note-{size}-{look}"));
                h.state_mut().shell.run(Cmd::Go(Route::Shelf(Shelf::Notes, route::Place::All)));
                h.state_mut().shell.ws.set_state("notes look", "cards".into());
                h.run_ok();
                press(&mut h, CTRL, Key::F);
                write(&mut h, "the");
                h.run_ok();
                testing::shot(&mut h, &format!("more-filter-{size}-{look}"));
                press(&mut h, Modifiers::NONE, Key::Escape);
                for (folder, title) in
                    [("Work", "Plan for the spring"), ("Work/Old", "Hours"), ("House", "Rent"), ("", "Letters")]
                {
                    h.state_mut().shell.ws.pages.create(Shelf::Documents, folder, title, "The first words of it.\n");
                }
                h.state_mut().shell.run(Cmd::Go(Route::Shelf(Shelf::Documents, route::Place::All)));
                h.run_ok();
                testing::shot(&mut h, &format!("more-documents-{size}-{look}"));
                h.state_mut().shell.ws.set_state("documents look", "cards".into());
                h.state_mut().shell.ws.set_state("documents folder", "Work".into());
                h.run_ok();
                testing::shot(&mut h, &format!("more-folder-{size}-{look}"));
                if size == "wide" {
                    visit(&mut h, &id);
                    h.get_by_label("Outline").click();
                    h.run_ok();
                    testing::shot(&mut h, &format!("more-outline-{look}"));
                }
            }
        }
        let mut h = testing::app("more-empty");
        h.state_mut().shell.run(Cmd::Go(Route::Shelf(Shelf::Notes, route::Place::All)));
        h.run_ok();
        testing::shot(&mut h, "more-empty");
    }
}
