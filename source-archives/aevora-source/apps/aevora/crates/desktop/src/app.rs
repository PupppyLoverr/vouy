use crate::capture::Capture;
use crate::files::{Ask, Files, Pick};
use crate::kit::{self, IconBtn, Return, Txt};
use crate::palette::Palette;
use crate::rail::{self, RAIL};
use crate::remind::Reminders;
use crate::route::{ProjectTab, Route};
use crate::shell::{Cmd, Shell};
use crate::theme::{self, Level, raise, theme};
use crate::views::Views;
use crate::{agent, chrome, commands, fonts, sheets, sidebar, tabs, timer};
use core_model::canvas::Info;
use core_model::config::Config;
use core_model::pages::Shelf;
use core_model::projects::{Project, Tint};
use core_model::store::Writer;
use core_model::tasks::Task;
use core_model::workspace::{OpenError, Stored};
use core_model::{Id, Ref, RefKind, Workspace, calendar, import, search, time};
use eframe::egui;
use egui::{Align, CornerRadius, Frame, Layout, Margin, Rect, Ui, UiBuilder, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The height of the strip with the tabs.
const STRIP: f32 = sidebar::TOP;
/// Space right of the sheet and under it.
const EDGE: f32 = 8.0;
/// Up to this width the sidebar steps aside.
pub const NARROW: f32 = 760.0;
/// Below this the rail does too.
pub const TINY: f32 = 560.0;
/// Below this the sidebar and a side panel do not stand beside the page together.
const WIDE: f32 = 1000.0;
/// The least of the page that a panel stands beside, and not over.
const BESIDE: f32 = 560.0;
/// The same in a wide window, where the sidebar may take much.
const BESIDE_WIDE: f32 = 340.0;
/// How wide the sidebar is while it lies over the page.
const OVER: f32 = 280.0;
/// A panel that would leave less of the page than this takes all of it.
const SLIVER: f32 = 120.0;
/// How far an arrow key moves the edge of a panel.
const STEP: f32 = 16.0;
/// How long the sidebar says that something was saved.
const SAVED: Duration = Duration::from_millis(1600);

pub struct App {
    pub shell: Shell,
    views: Views,
    palette: Palette,
    capture: Capture,
    sheets: sheets::Sheets,
    reminders: Reminders,
    dark: Option<bool>,
    focused: bool,
    saved_at: Option<Instant>,
    /// Shows the sidebar in a narrow window until the person goes somewhere.
    over: bool,
    /// The panel lies over the page or takes its place.
    covered: bool,
    /// The sidebar made room for the panel.
    yields: bool,
    /// How wide the person made the panel of details, and the others.
    widths: [Option<f32>; 2],
    /// The room that the right end of the strip took in the last frame.
    tail: f32,
    /// Where the parts are that F6 goes to, and what had the keyboard in them.
    parts: [Option<(egui::LayerId, Rect)>; 6],
    left: [Option<egui::Id>; 6],
    /// What had the keyboard before a sheet or menu came up.
    from_menu: Return,
    from_inspector: Return,
    from_message: Return,
    ahead: commands::Ahead,
    quitting: bool,
}

/// What stands at the side of the page.
enum Panel {
    /// A task or an event.
    Details(Ref),
    /// What the view says about its page.
    Page,
}

fn close_of(panel: Option<&Panel>) -> Cmd {
    if matches!(panel, Some(Panel::Details(_))) { Cmd::CloseInspector } else { Cmd::ToggleInspector }
}

/// The controls of a part of the window that Tab stops at.
fn stops(ctx: &egui::Context, part: Option<(egui::LayerId, Rect)>) -> Vec<egui::Id> {
    let Some((layer, rect)) = part else { return Vec::new() };
    ctx.viewport(|viewport| {
        let widgets = viewport.this_pass.widgets.get_layer(layer);
        let fits = |w: &&egui::WidgetRect| {
            w.enabled && w.sense.is_focusable() && w.sense.senses_click() && rect.shrink(1.0).contains(w.rect.center())
        };
        widgets.filter(fits).map(|w| w.id).collect()
    })
}

/// An agent may have the workspace for a moment while the app is closed.
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 2000 });

/// Whether the person has the window in front of them. While it is minimized
/// only the raw input is up to date, and that can still say "focused".
pub fn in_front(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.raw.focused && i.raw.viewport().minimized != Some(true))
}

/// Opens the workspace with a writer that wakes the window.
pub fn open_workspace(ctx: &egui::Context, root: &Path) -> Result<Workspace, OpenError> {
    let until = Instant::now() + PATIENCE;
    loop {
        let ctx = ctx.clone();
        match Workspace::open(root, Writer::threaded(Arc::new(move || ctx.request_repaint()))) {
            Err(OpenError::Busy) if Instant::now() < until => std::thread::sleep(Duration::from_millis(30)),
            done => return done,
        }
    }
}

impl App {
    pub fn new(ctx: &egui::Context, ws: Workspace, config: Config, config_path: PathBuf, files: Files) -> Self {
        fonts::install(ctx);
        ctx.add_plugin(kit::Steps::default());
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.quit_shortcuts.clear();
        });
        let shell = Shell::new(ctx.clone(), ws, config, config_path, files);
        let reminders = Reminders::new(&shell);
        Self {
            shell,
            views: Views::default(),
            palette: Palette::default(),
            capture: Capture::default(),
            sheets: sheets::Sheets::default(),
            reminders,
            dark: None,
            focused: true,
            saved_at: None,
            over: false,
            covered: false,
            yields: false,
            widths: [None; 2],
            tail: 0.0,
            parts: [None; 6],
            left: [None; 6],
            from_menu: Return::covering(),
            from_inspector: Return::default(),
            from_message: Return::default(),
            ahead: commands::Ahead::default(),
            quitting: false,
        }
    }

    fn restyle(&mut self, ctx: &egui::Context) {
        let wanted = theme::choose(ctx, self.shell.config.theme);
        if self.dark != Some(wanted.dark) || self.shell.restyle {
            self.dark = Some(wanted.dark);
            self.shell.restyle = false;
            theme::apply(ctx, wanted, self.shell.config.reduce_motion);
            ctx.set_zoom_factor(self.shell.config.zoom);
        }
    }

    // Work between frames

    fn tick(&mut self, ctx: &egui::Context) {
        let shell = &mut self.shell;
        shell.now = time::now();
        let today = time::today();
        if today != shell.today {
            shell.today = today;
        }
        let unsaved = shell.ws.has_unsaved_work();
        if let Some(wait) = shell.ws.tick(Instant::now()) {
            ctx.request_repaint_after(wait + Duration::from_millis(5));
        }
        if unsaved && !shell.ws.has_unsaved_work() {
            self.saved_at = Some(Instant::now());
        }
        // Reads new texts for the search a little at a time, so that the first one is quick.
        if !search::prepare(&mut shell.ws, Duration::from_millis(4)) {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        let focused = in_front(ctx);
        if focused && !self.focused {
            let wake = ctx.clone();
            shell.ws.start_rescan(move || wake.request_repaint());
            agent::look_again(shell);
            shell.look_for_news();
        }
        self.focused = focused;
        if let Some(rescan) = shell.ws.finish_rescan() {
            let asked = std::mem::take(&mut shell.looking);
            if let Some(text) = crate::views::rescanned(&rescan, asked) {
                shell.toasts.info(text);
            }
        }
        for notice in std::mem::take(&mut shell.ws.notices) {
            shell.toasts.notice(notice.level, notice.text);
        }
        if let Some((paths, then)) = shell.files.poll() {
            then(shell, paths);
        }
        if agent::tick(shell) {
            self.saved_at = Some(Instant::now());
            shell.look_for_news();
        }
        if let Some(wait) = shell.tick_timer() {
            ctx.request_repaint_after(wait);
        }
        if let Some(wait) = self.reminders.check(shell) {
            ctx.request_repaint_after(wait.min(Duration::from_secs(3600)));
        }
        let midnight = time::local(shell.now)
            .end_of_day()
            .ok()
            .and_then(|end| Duration::try_from(end.timestamp().duration_since(shell.now)).ok());
        if let Some(wait) = midnight {
            ctx.request_repaint_after(wait + Duration::from_secs(1));
        }
    }

    // Commands

    fn run_commands(&mut self) {
        let asked = (crate::kit::is_asking(&self.shell.ctx) && !self.palette.is_open()) || self.shell.agents.asking();
        let pressed = commands::pressed(&self.shell.ctx);
        if let Some(cmd) = pressed.filter(|cmd| !asked || matches!(cmd, Cmd::Save | Cmd::Quit)) {
            self.shell.run(cmd);
        }
        for cmd in self.shell.take_commands() {
            self.run(cmd);
        }
    }

    fn go(&mut self, route: Route) {
        if route == self.shell.route {
            self.arrived();
        } else {
            self.move_by(|shell| shell.go(route));
        }
    }

    /// Finishes the edits of the page, and goes on with what `act` does.
    fn move_by(&mut self, act: impl FnOnce(&mut Shell)) {
        let (from, tab) = (self.shell.route.clone(), self.shell.tabs.key());
        self.views.at(&from).leave(&mut self.shell);
        act(&mut self.shell);
        if (&self.shell.route, self.shell.tabs.key()) != (&from, tab) {
            // The details belong to the place where they were opened.
            (self.shell.peek, self.shell.peek_day) = (None, None);
        }
        if let Route::Page(id) = &from
            && self.shell.route != from
        {
            self.shell.ws.pages.close_version(id, &self.shell.ws.writer);
        }
        self.arrived();
    }

    /// Makes sure that the page can be seen.
    fn arrived(&mut self) {
        self.over = false;
        if std::mem::take(&mut self.covered) {
            (self.shell.peek, self.shell.peek_day, self.shell.inspector) = (None, None, false);
        }
    }

    fn open(&mut self, target: &Ref) {
        if self.shell.ws.title_of(target).is_none() {
            return self.shell.toasts.info("That does not exist any more.");
        }
        match self.shell.route_to(target) {
            Some(route) => self.go(route),
            None => {
                if target.kind == RefKind::Task {
                    self.shell.peek_day = None;
                }
                self.shell.peek = Some(target.clone());
            }
        }
    }

    /// The project that new things made here belong to.
    fn project_here(&self) -> Option<Id> {
        match &self.shell.route {
            Route::Project(id, _) => Some(id.clone()),
            Route::Tasks(core_model::tasks::TaskView::Project(id)) => Some(id.clone()),
            _ => None,
        }
    }

    fn run(&mut self, cmd: Cmd) {
        let project = self.project_here();
        match cmd {
            Cmd::Go(route) => {
                self.shell.write = route == Route::Journal(None);
                self.go(route);
            }
            Cmd::Search(text) => {
                self.go(Route::Search);
                self.views.search.look_for(text);
            }
            Cmd::Back => self.move_by(Shell::go_back),
            Cmd::Forward => self.move_by(Shell::go_forward),
            Cmd::OpenTab(route) if !self.shell.config.show_tabs => self.go(route),
            Cmd::OpenTab(route) => {
                let new = route == Route::Home(None);
                self.move_by(|shell| shell.open_tab(route));
                if new {
                    self.palette.open();
                }
            }
            Cmd::ShowTab(at) => self.move_by(|shell| shell.show_tab(at)),
            Cmd::NextTab => self.move_by(|shell| shell.step_tab(1)),
            Cmd::PrevTab => self.move_by(|shell| shell.step_tab(-1)),
            Cmd::CloseTab => self.move_by(Shell::close_this_tab),
            Cmd::CloseTabAt(at) => self.move_by(|shell| shell.close_tab(at)),
            Cmd::CloseOtherTabs(at) => self.move_by(|shell| shell.close_other_tabs(at)),
            Cmd::ReopenTab => self.move_by(Shell::reopen_tab),
            Cmd::StartTimer(task) => self.shell.start_timer(&task),
            Cmd::PauseTimer => self.shell.pause_timer(),
            Cmd::StopTimer => self.shell.stop_timer(),
            Cmd::Favorite(target, on) => self.shell.set_favorite(&target, on),
            Cmd::ToggleTimer => self.shell.toggle_timer(),
            Cmd::KeepTime(minutes) => self.shell.keep_time(minutes),
            Cmd::RemindAgain(event, occurrence, at) => self.shell.remind_again(&event, occurrence, at),
            Cmd::Open(target) => self.open(&target),
            Cmd::OpenNode(canvas, node) => {
                self.open(&Ref::new(RefKind::Canvas, canvas));
                self.shell.reveal = Some(node);
            }
            Cmd::CloseInspector => (self.shell.peek, self.shell.peek_day) = (None, None),
            Cmd::ToggleInspector => {
                self.shell.peek_day = None;
                let route = self.shell.route.clone();
                let had_peek = self.shell.peek.take().is_some();
                if self.views.at(&route).has_inspector(&self.shell) {
                    self.shell.inspector ^= !had_peek;
                } else if !had_peek {
                    self.shell.toasts.info("This page has no details to show.");
                }
            }
            Cmd::ToggleSidebar => {
                if self.shell.ctx.content_rect().width() <= NARROW {
                    self.over = !self.over;
                } else if self.yields {
                    // The person asks for the sidebar in place of the panel.
                    (self.shell.peek, self.shell.peek_day, self.shell.inspector) = (None, None, false);
                    self.shell.config.sidebar_open = true;
                } else {
                    self.shell.config.sidebar_open = !self.shell.config.sidebar_open;
                    self.shell.save_config();
                }
            }
            Cmd::NewNote | Cmd::NewDocument => {
                let shelf = if cmd == Cmd::NewNote { Shelf::Notes } else { Shelf::Documents };
                let id = self.shell.ws.pages.create(shelf, "", "", "");
                self.shell.ws.pages.edit(&id, |p| p.project = project);
                self.shell.fresh = Some(id.clone());
                self.go(Route::Page(id));
            }
            Cmd::NewTask => {
                let mut task = Task::new("");
                task.project = project;
                match &self.shell.route {
                    Route::Tasks(view) => crate::parts::fit_task(&mut task, view, self.shell.today),
                    Route::Home(Some(day)) => task.plan(Some(*day), None),
                    _ => {}
                }
                let id = self.shell.ws.put("Add task", task);
                self.shell.peek = Some(Ref::new(RefKind::Task, id));
                self.views.details.fresh = true;
            }
            Cmd::NewEvent(date) => {
                let mut event = crate::parts::new_event(&self.shell, date);
                event.project = project;
                let day = event.when.first_date();
                let id = self.shell.ws.put("Add event", event);
                self.shell.peek_day = Some(day);
                self.shell.peek = Some(Ref::new(RefKind::Event, id));
                self.views.details.fresh = true;
            }
            Cmd::NewProject => {
                let color = self.next_color();
                let id = self.shell.ws.put("Add project", Project::new("", color));
                self.shell.fresh = Some(id.clone());
                self.go(Route::Project(id, ProjectTab::Overview));
            }
            Cmd::NewCanvas => {
                let mut info = Info::new("");
                info.project = project;
                let id = self.shell.ws.boards.create(info);
                self.shell.fresh = Some(id.clone());
                self.go(Route::Canvas(id));
            }
            Cmd::Capture => self.capture.open(&self.shell),
            Cmd::Palette => self.palette.open(),
            Cmd::Shortcuts => self.sheets.shortcuts = true,
            Cmd::Undo | Cmd::Redo => self.undo(cmd == Cmd::Redo),
            Cmd::TakeBack(step) => {
                if self.shell.ws.take_back(step).is_none() {
                    self.shell.toasts.info("That cannot be taken back any more.");
                }
            }
            Cmd::TakeBackAgent(steps) => {
                // What is being typed counts as a later change.
                let route = self.shell.route.clone();
                self.views.at(&route).store(&mut self.shell);
                self.views.details.store(&mut self.shell);
                agent::take_back(&mut self.shell, &steps);
            }
            Cmd::Save => {
                let route = self.shell.route.clone();
                self.views.at(&route).store(&mut self.shell);
                let stored = self.views.details.store(&mut self.shell);
                match self.shell.ws.save_and_wait() {
                    Ok(()) if !stored => {}
                    Ok(()) => self.shell.toasts.info("Everything is saved."),
                    Err(problem) => self.shell.toasts.error(problem),
                }
            }
            Cmd::Delete(what) => self.delete(&what),
            Cmd::ImportNotes(shelf) => self.import_notes(shelf),
            Cmd::ImportCalendar => self.import_calendar(),
            Cmd::ImportCanvas => self.import_canvas(),
            Cmd::Switch(folder) => self.switch(&folder),
            Cmd::Quit => self.shell.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// Finishes the edits of the page and of the inspector.
    fn leave(&mut self) {
        let route = self.shell.route.clone();
        self.views.at(&route).leave(&mut self.shell);
        self.views.details.leave(&mut self.shell);
    }

    fn undo(&mut self, redo: bool) {
        self.views.details.write_draft(&mut self.shell);
        let route = self.shell.route.clone();
        if self.views.at(&route).undo(&mut self.shell, redo) {
            return;
        }
        if !redo && let Some(what) = self.shell.ws.take_lasting() {
            return self.shell.toasts.info(format!("{what} cannot be undone."));
        }
        let done = if redo { self.shell.ws.redo() } else { self.shell.ws.undo() };
        let done = done.and_then(|_| self.shell.ws.said(redo));
        let ws = &self.shell.ws;
        self.shell.toasts.drop_offers(|cmd| match cmd {
            Cmd::TakeBack(step) => !ws.can_take_back(*step),
            Cmd::Open(target) => ws.title_of(target).is_none(),
            _ => false,
        });
        self.shell.toasts.info(match (done, redo) {
            (Some(label), false) => format!("Undone: {label}"),
            (Some(label), true) => format!("Done again: {label}"),
            (None, false) => "There is nothing to undo.".into(),
            (None, true) => "There is nothing to redo.".into(),
        });
    }

    fn delete(&mut self, what: &[Ref]) {
        let title = what.first().and_then(|one| self.shell.name_of(one)).unwrap_or_default();
        let route = self.shell.route.clone();
        self.leave();
        let count = self.shell.ws.remove(what);
        if count == 0 {
            return;
        }
        if self.shell.peek.as_ref().is_some_and(|p| what.contains(p)) {
            (self.shell.peek, self.shell.peek_day) = (None, None);
        }
        if !self.shell.exists(&route) {
            self.shell.go(crate::tabs::list_of(&route, what));
            (self.shell.peek, self.shell.peek_day) = (None, None);
        }
        self.shell.leave_gone(what);
        self.shell.offer_undo(match (what.len(), count) {
            (1, _) => format!("Moved \"{}\" to the trash", crate::parts::named(&title)),
            (_, 1) => "Moved 1 item to the trash".into(),
            _ => format!("Moved {count} items to the trash"),
        });
    }

    fn switch(&mut self, folder: &Path) {
        if crate::welcome::is_same(folder, self.shell.ws.root()) {
            return self.shell.toasts.info("This workspace is open already.");
        }
        self.leave();
        if self.shell.ws.save_and_wait().is_err() {
            let text = "This workspace stays open, because its last changes could not be saved.";
            return self.shell.toasts.error(text);
        }
        match open_workspace(&self.shell.ctx, folder) {
            Ok(ws) => {
                agent::close(&mut self.shell);
                let mut config = self.shell.config.clone();
                config.workspace = Some(ws.root().to_path_buf());
                let path = self.shell.config_path().to_path_buf();
                let files = std::mem::take(&mut self.shell.files);
                self.shell = Shell::new(self.shell.ctx.clone(), ws, config, path, files);
                self.shell.save_config();
                self.views = Views::default();
                self.reminders = Reminders::new(&self.shell);
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                self.shell.toasts.info(format!("Opened \"{name}\"."));
            }
            Err(error) => self.shell.toasts.error(crate::describe_open_error(&error, folder)),
        }
    }

    // Import

    fn import_notes(&mut self, shelf: Shelf) {
        let title = if shelf == Shelf::Notes { "Import notes" } else { "Import documents" };
        let ask = Ask {
            pick: Pick::Files,
            title: title.into(),
            types: Some(("Text", &["md", "markdown", "txt"])),
            name: String::new(),
        };
        let ctx = self.shell.ctx.clone();
        self.shell.files.ask(&ctx, ask, move |shell, paths| {
            let (mut pages, mut skipped, mut last) = (0, 0, None);
            for path in &paths {
                match import::markdown(&mut shell.ws, path, shelf) {
                    Ok(report) => {
                        pages += report.added.len();
                        skipped += report.skipped.len();
                        last = report.added.last().cloned().or(last);
                    }
                    Err(problem) => shell.toasts.error(problem),
                }
            }
            if let (1, Some(page)) = (pages, last) {
                shell.open(&page);
            }
            if pages > 0 {
                let left = if skipped > 0 { format!(" {skipped} could not be read.") } else { String::new() };
                let s = if pages == 1 { "" } else { "s" };
                shell.toasts.info(format!("Imported {pages} page{s}.{left}"));
            }
        });
    }

    fn import_calendar(&mut self) {
        let ask = Ask {
            pick: Pick::File,
            title: "Import a calendar file".into(),
            types: Some(("Calendar", &["ics"])),
            name: String::new(),
        };
        let ctx = self.shell.ctx.clone();
        self.shell.files.ask(&ctx, ask, |shell, paths| {
            let Some(path) = paths.first() else {
                return;
            };
            let read = std::fs::read(path).map_err(|e| format!("Could not read the file: {e}"));
            match read.and_then(|bytes| calendar::ics::import_bytes(&bytes, &time::local_zone())) {
                Ok(found) => {
                    let count = found.events.len();
                    let items = found.events.into_iter().map(Stored::wrap).collect();
                    if !shell.ws.put_all("Import calendar", items) {
                        return;
                    }
                    let s = if count == 1 { "" } else { "s" };
                    let left = match found.skipped.len() {
                        0 => String::new(),
                        n => format!(" {n} could not be taken over fully: {}", found.skipped[0]),
                    };
                    shell.offer_undo(format!("Imported {count} event{s}.{left}"));
                    shell.run(Cmd::Go(Route::Calendar));
                }
                Err(problem) => shell.toasts.error(problem),
            }
        });
    }

    /// The color that the fewest projects have.
    fn next_color(&self) -> Tint {
        let projects = self.shell.ws.projects.items();
        let used = |tint: &&Tint| projects.iter().filter(|p| p.color == **tint).count();
        Tint::ALL.iter().skip(1).min_by_key(used).copied().unwrap_or_default()
    }

    fn import_canvas(&mut self) {
        let ask = Ask {
            pick: Pick::File,
            title: "Import a canvas".into(),
            types: Some(("Canvas", &["json", "vouyboard"])),
            name: String::new(),
        };
        let ctx = self.shell.ctx.clone();
        self.shell.files.ask(&ctx, ask, |shell, paths| {
            if let Some(path) = paths.first() {
                match import::canvas(&mut shell.ws, path) {
                    Ok(id) => shell.run(Cmd::Go(Route::Canvas(id))),
                    Err(problem) => shell.toasts.error(problem),
                }
            }
        });
    }

    // Drawing

    /// Leaves what is gone, and lets the sidebar follow the place.
    fn settle(&mut self) {
        let route = self.shell.route.clone();
        if !self.shell.exists(&route) {
            self.go(self.shell.section().route());
        }
        if self.shell.peek.as_ref().is_some_and(|p| self.shell.ws.title_of(p).is_none()) {
            self.shell.peek = None;
        }
        self.views.details.settle(&mut self.shell);
        self.shell.settle_mode();
    }

    fn frame(&mut self, ui: &mut Ui) {
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0, theme().sidebar);
        self.settle();
        let route = self.shell.route.clone();
        let width = window.width();
        let tiny = width < TINY;
        let panel = self.panel(&route);
        self.yields = panel.is_some() && width > NARROW && width < WIDE && self.shell.config.sidebar_open;
        let sidebar = width > NARROW && self.shell.config.sidebar_open && !self.yields;
        let rail = window.with_max_x(window.min.x + if tiny { 0.0 } else { RAIL });
        let beside = window.with_min_x(rail.max.x);
        let mut side = ui.new_child(UiBuilder::new().id_salt("beside the rail").max_rect(beside));
        let left = if sidebar { beside.min.x + sidebar::width(&side, &self.shell) } else { beside.min.x };
        self.parts = [None; 6];
        let layer = ui.layer_id();

        let strip = Rect::from_min_max(pos2(left, window.min.y), pos2(window.max.x, window.min.y + STRIP));
        self.strip(ui, strip, sidebar);
        self.parts[0] = Some((layer, strip));
        if !tiny {
            rail::show(ui, &mut self.shell, rail);
            self.parts[1] = Some((layer, rail));
        }
        if sidebar {
            let saved = self.just_saved();
            let taken = sidebar::show(&mut side, &mut self.shell, saved);
            self.parts[2] = Some((layer, taken));
        }
        let mut sheet = Rect::from_min_max(pos2(left, strip.max.y), window.max - egui::Vec2::splat(EDGE));
        let mut round = CornerRadius::same(kit::SHEET);
        if tiny {
            sheet = Rect::from_min_max(pos2(window.min.x, strip.max.y), window.max);
            round = CornerRadius { sw: 0, se: 0, ..round };
        }
        self.sheet(ui, sheet, round, &route, panel.as_ref());
        if !self.shell.config.system_frame {
            chrome::resize_edges(ui);
        }
        ui.advance_cursor_after_rect(window);
    }

    /// What the panel at the side is about now.
    fn panel(&mut self, route: &Route) -> Option<Panel> {
        if let Some(target) = &self.shell.peek {
            return Some(Panel::Details(target.clone()));
        }
        (self.shell.inspector && self.views.at(route).has_inspector(&self.shell)).then_some(Panel::Page)
    }

    /// The page, and the panel beside it, over it or in its place.
    fn sheet(&mut self, ui: &mut Ui, sheet: Rect, round: CornerRadius, route: &Route, panel: Option<&Panel>) {
        let (kind, first, least, most) = match (panel, route) {
            (Some(Panel::Details(_)), _) => (0, 400.0, 344.0, sheet.width() * 0.4),
            (_, Route::Page(_) | Route::Canvas(_)) => (1, 296.0, 260.0, 400.0),
            _ => (1, 320.0, 280.0, 420.0),
        };
        let mut wide = self.widths[kind].unwrap_or(first).clamp(least, f32::max(least, most)).round();
        let stays = if ui.max_rect().width() < WIDE { BESIDE } else { BESIDE_WIDE };
        let over = panel.is_some() && sheet.width() - wide < stays;
        if over {
            wide = self.widths[kind].unwrap_or(first).max(least);
        }
        let whole = over && sheet.width() - wide < SLIVER;
        self.covered = over;
        if over && !self.shell.busy && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.shell.run(close_of(panel));
        }
        let at = sheet.with_min_x(if whole { sheet.min.x } else { sheet.max.x - wide });
        kit::sheet_with(ui, sheet, round, "main", |ui| {
            if !whole {
                let page = if panel.is_some() && !over { sheet.with_max_x(at.min.x) } else { sheet };
                let seen = if over { at.min.x } else { page.max.x };
                let mut main = ui.new_child(UiBuilder::new().id_salt("page").max_rect(page));
                main.set_clip_rect(page.intersect(ui.clip_rect()));
                self.page(&mut main, route, page, seen);
            }
            if let Some(panel) = panel.filter(|_| !over || whole) {
                if !whole {
                    ui.painter().vline(at.min.x, at.y_range(), egui::Stroke::new(1.0, theme().line));
                    self.edge(ui, at, kind, wide);
                }
                let mut side = ui.new_child(UiBuilder::new().id_salt("side").max_rect(at));
                side.set_clip_rect(at.intersect(ui.clip_rect()));
                self.inspector(&mut side, route, panel, at);
            }
        });
        if let Some(panel) = panel.filter(|_| over && !whole) {
            self.panel_over(ui.ctx(), route, panel, at);
        }
    }

    /// The bar of a view and the view. The tools in the bar stay left of
    /// `seen`, where a panel lies over the page.
    fn page(&mut self, ui: &mut Ui, route: &Route, page: Rect, seen: f32) {
        let layer = ui.layer_id();
        let mut body = page;
        if !self.views.at(route).draws_bar() {
            let bar = page.with_max_y(page.min.y + kit::BAR).with_max_x(seen);
            let inner = Rect::from_min_max(bar.min + vec2(14.0, 0.0), bar.max - vec2(10.0, 0.0));
            // An id of its own, so that an open menu in the bar stays when the panel comes or goes.
            let place = UiBuilder::new()
                .scope_id(egui::Id::unique(("view bar", format!("{route:?}"))))
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center));
            let mut child = ui.new_child(place);
            child.set_clip_rect(bar.intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing.x = 6.0;
            self.views.at(route).bar(&mut child, &mut self.shell);
            body.min.y = bar.max.y;
            self.parts[3] = Some((layer, bar));
        }
        // Where a list was scrolled to belongs to the tab too.
        let id = ("page", self.shell.tabs.key(), format!("{route:?}"));
        let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        self.views.at(route).show(&mut child, &mut self.shell);
        if self.views.at(route).draws_bar() {
            self.parts[3] = Some((layer, body.with_max_y(page.min.y + kit::LIST_BAR)));
            body.min.y += kit::LIST_BAR;
        }
        self.parts[4] = Some((layer, body));
    }

    /// The edge of the panel, which the pointer and the arrows move.
    fn edge(&mut self, ui: &mut Ui, panel: Rect, kind: usize, wide: f32) {
        let handle = Rect::from_x_y_ranges(panel.min.x - 3.0..=panel.min.x + 3.0, panel.y_range());
        let id = egui::Id::unique("edge of the panel");
        let response = ui.interact(handle, id, egui::Sense::drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Splitter, true, "Edge of the panel"));
        let mut by = -response.drag_delta().x;
        if response.has_focus() {
            let filter = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, key)) as f32;
            by += (pressed(egui::Key::ArrowLeft) - pressed(egui::Key::ArrowRight)) * STEP;
            ui.painter().vline(panel.min.x, panel.y_range(), egui::Stroke::new(3.0, theme().accent));
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if by != 0.0 {
            self.widths[kind] = Some(wide + by);
            ui.ctx().request_repaint();
        }
    }

    /// The panel over the right side of the sheet, when both do not fit.
    fn panel_over(&mut self, ctx: &egui::Context, route: &Route, panel: &Panel, at: Rect) {
        let area = egui::Area::new(egui::Id::unique("panel over the page")).order(egui::Order::Middle);
        area.fixed_pos(at.min).constrain(false).show(ctx, |ui| {
            let round = CornerRadius::same(kit::SHEET);
            raise(ui.painter(), at, round, theme().canvas, Level::Three);
            // What is under it takes no clicks.
            ui.interact(at, egui::Id::unique("under the panel"), egui::Sense::CLICK);
            let mut side = ui.new_child(UiBuilder::new().max_rect(at));
            side.set_clip_rect(at);
            self.inspector(&mut side, route, panel, at);
            ui.advance_cursor_after_rect(at);
        });
    }

    fn strip(&mut self, ui: &mut Ui, rect: Rect, sidebar: bool) {
        chrome::drag_area(ui, rect, "strip");
        let window = ui.max_rect();
        let (tiny, few) = (window.width() < TINY, window.width() <= NARROW);
        let buttons = !self.shell.config.system_frame;
        let mut x = rect.min.x + if tiny { 8.0 } else { 0.0 };
        if cfg!(target_os = "macos") && buttons && !sidebar {
            x = x.max(window.min.x + 78.0);
        }
        let layout = Layout::left_to_right(Align::Center);
        let mut lead = ui.new_child(UiBuilder::new().id_salt("lead").max_rect(rect.with_min_x(x)).layout(layout));
        lead.spacing_mut().item_spacing.x = 2.0;
        if tiny {
            self.mark(&mut lead);
        } else if !sidebar {
            let keys = commands::keys_for(&Cmd::ToggleSidebar);
            if IconBtn::new("sidebar", "Show the sidebar").keys(keys).show(&mut lead).clicked() {
                self.shell.run(Cmd::ToggleSidebar);
            }
        }
        let ways = [
            ("arrow-left", "Back", self.shell.can_go_back(), Cmd::Back),
            ("arrow-right", "Forward", self.shell.can_go_forward(), Cmd::Forward),
        ];
        // The way forward has a key too.
        for (icon, label, on, cmd) in ways.into_iter().take(if tiny { 1 } else { 2 }) {
            let button = IconBtn::new(icon, label).keys(commands::keys_for(&cmd)).enabled(on);
            if button.show(&mut lead).clicked() {
                self.shell.run(cmd);
            }
        }
        let end = rect.max.x - if buttons { chrome::BUTTONS_WIDTH } else { 8.0 };
        let room = Rect::from_min_max(pos2(lead.min_rect().max.x + 6.0, rect.min.y), pos2(end - self.tail, rect.max.y));
        if self.shell.config.show_tabs {
            tabs::show(ui, &mut self.shell, room, few || room.width() < tabs::NEED);
        } else {
            tabs::breadcrumb(ui, &mut self.shell, room);
        }
        let y = rect.center().y;
        let mut begin = timer::pill(ui, &mut self.shell, room.min.x + tabs::NEED + 8.0, end, y, few);
        begin = self.save_state(ui, begin, y);
        let tail = if begin < end { end - begin + 8.0 } else { 0.0 };
        if (std::mem::replace(&mut self.tail, tail) - tail).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        if buttons {
            chrome::window_buttons(ui, window.right_top());
        }
    }

    /// The mark of the app in place of the rail. It opens the rail and the
    /// sidebar together.
    fn mark(&mut self, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Show the sidebar"));
        ui.painter().rect_filled(rect, CornerRadius::same(8), kit::touch(&response));
        crate::brand::paint(ui.painter(), Rect::from_center_size(rect.center(), egui::Vec2::splat(22.0)));
        kit::focus_ring(ui, &response, rect, 8);
        let keys = commands::keys_for(&Cmd::ToggleSidebar);
        if kit::tooltip(response, "Show the sidebar", &keys).clicked() {
            self.shell.run(Cmd::ToggleSidebar);
        }
    }

    /// Says when something could not be saved. Returns where it begins.
    fn save_state(&mut self, ui: &mut Ui, end: f32, y: f32) -> f32 {
        let Some(problem) = self.shell.ws.save_problem().map(ToString::to_string) else { return end };
        let words = Txt::detail("Not saved").medium().color(theme().danger).galley(ui, 90.0);
        let rect = Rect::from_min_size(pos2(end - 8.0 - words.size().x, y - 9.0), words.size());
        let label = ui.interact(rect, egui::Id::unique("not saved"), egui::Sense::hover());
        label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Not saved"));
        ui.painter().galley(rect.min, words, theme().danger);
        label.on_hover_text(format!("{problem}\nIt is tried again every few seconds."));
        rect.min.x
    }

    fn just_saved(&mut self) -> bool {
        self.saved_at = self.saved_at.filter(|at| at.elapsed() < SAVED);
        if let Some(at) = self.saved_at {
            self.shell.ctx.request_repaint_after(SAVED.saturating_sub(at.elapsed()));
        }
        self.saved_at.is_some() && self.shell.ws.save_problem().is_none()
    }

    fn inspector(&mut self, ui: &mut Ui, route: &Route, panel: &Panel, rect: Rect) {
        self.parts[5] = Some((ui.layer_id(), rect));
        ui.add_space(kit::BAR);
        let bar = rect.with_max_y(rect.min.y + kit::BAR);
        let inner = Rect::from_min_max(bar.min + vec2(18.0, 0.0), bar.max - vec2(10.0, 0.0));
        let layout = Layout::right_to_left(Align::Center);
        let mut tools = ui.new_child(UiBuilder::new().id_salt("panel bar").max_rect(inner).layout(layout));
        tools.spacing_mut().item_spacing.x = 6.0;
        if IconBtn::new("close", "Close the inspector").show(&mut tools).clicked() {
            self.shell.run(close_of(Some(panel)));
        }
        match panel {
            Panel::Details(target) => {
                self.views.details.tools(&mut tools, &mut self.shell, target);
                let words = crate::views::details_title(&self.shell, target);
                Txt::detail(words).muted().one_line().show(
                    &mut tools.new_child(
                        UiBuilder::new()
                            .max_rect(tools.available_rect_before_wrap())
                            .layout(Layout::left_to_right(Align::Center)),
                    ),
                );
            }
            Panel::Page => {
                let room = tools.available_rect_before_wrap();
                let words = UiBuilder::new().max_rect(room).layout(Layout::left_to_right(Align::Center));
                self.views.at(route).inspector_bar(&mut tools.new_child(words), &mut self.shell);
            }
        }
        Frame::new().inner_margin(Margin { left: 18, right: 14, top: 4, bottom: 10 }).show(ui, |ui| {
            kit::arrive(ui, egui::Id::unique("inspector"), 0.12);
            ui.take_available_space();
            match panel {
                Panel::Details(target) => self.views.details.show(ui, &mut self.shell, target),
                Panel::Page => self.views.at(route).inspector(ui, &mut self.shell),
            }
        });
    }

    /// In a narrow window the sidebar lies over the page, until the person
    /// goes somewhere or on with the page. In a tiny one the rail comes too.
    fn sidebar_over(&mut self, ctx: &egui::Context) {
        let window = ctx.content_rect();
        self.over &= window.width() <= NARROW;
        if !self.over {
            return;
        }
        let tiny = window.width() < TINY;
        let saved = self.just_saved();
        let from = window.min + vec2(if tiny { 0.0 } else { RAIL }, 0.0);
        let area = egui::Area::new(egui::Id::unique("sidebar over the page")).order(egui::Order::Foreground);
        let shown = area.fixed_pos(from).show(ctx, |ui| {
            let t = theme();
            let under = window.with_min_x(from.x);
            ui.painter().rect_filled(under, 0, t.scrim);
            // The page under it takes no clicks.
            ui.interact(under, egui::Id::unique("beside the sidebar"), egui::Sense::CLICK);
            let wide = if tiny { OVER + RAIL } else { OVER };
            let rect = Rect::from_min_size(from, vec2(wide.min(under.width() - 24.0), window.height()));
            let corners = CornerRadius { ne: kit::SHEET, se: kit::SHEET, ..CornerRadius::ZERO };
            raise(ui.painter(), rect, corners, t.sidebar, Level::Three);
            let mut room = rect;
            if tiny {
                room.min.x += RAIL;
                rail::show(ui, &mut self.shell, rect.with_max_x(room.min.x));
            }
            let mut room = ui.new_child(UiBuilder::new().max_rect(room));
            sidebar::over(&mut room, &mut self.shell, saved);
            ui.advance_cursor_after_rect(rect);
            (ui.layer_id(), rect)
        });
        let (layer, rect) = shown.inner;
        self.parts[2] = Some((layer, rect));
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let left = ctx.input(|i| i.key_pressed(egui::Key::Escape)) || pressed.is_some_and(|at| !rect.contains(at));
        if !self.shell.busy && left {
            self.over = false;
        }
    }

    /// Escape closes the details beside the page, once nothing else wants it.
    fn leave_details(&mut self, ctx: &egui::Context) {
        let free = !self.shell.busy && !self.covered && ctx.memory(|m| m.focused().is_none());
        if free && self.shell.peek.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.shell.run(Cmd::CloseInspector);
        }
    }

    /// F6 brings the keyboard to the next part of the window: the strip, the
    /// rail, the sidebar, the bar, the page and the panel. A view that has
    /// parts of its own takes the key first.
    fn next_part(&mut self, ctx: &egui::Context) {
        let pressed = |modifiers| ctx.input_mut(|i| i.consume_key(modifiers, egui::Key::F6));
        let back = pressed(egui::Modifiers::SHIFT);
        if !back && !pressed(egui::Modifiers::NONE) {
            return;
        }
        let stops: Vec<Vec<egui::Id>> = self.parts.iter().map(|part| stops(ctx, *part)).collect();
        let focused = ctx.memory(|m| m.focused());
        let now = focused.and_then(|id| stops.iter().position(|part| part.contains(&id)));
        if let Some(now) = now {
            self.left[now] = focused;
        }
        let (now, count) = (now.unwrap_or(4), stops.len());
        let mut ways = (1..=count).map(|by| (now + if back { count - by } else { by }) % count);
        if let Some(next) = ways.find(|part| !stops[*part].is_empty()) {
            let route = self.shell.route.clone();
            if next == 4 && self.views.at(&route).come_in(&self.shell, back) {
                return;
            }
            let kept = self.left[next].filter(|id| stops[next].contains(id));
            kit::bring(ctx, kept.unwrap_or(stops[next][0]));
        }
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        self.sidebar_over(ctx);
        if let Some((paths, then)) = self.shell.files.show(ctx) {
            then(&mut self.shell, paths);
        }
        self.views.details.overlay(&mut self.shell);
        self.sheets.show(&mut self.shell);
        self.capture.show(&mut self.shell);
        self.palette.show(&mut self.shell);
        agent::ask(&mut self.shell);
        if let Some(cmd) = self.shell.toasts.show(ctx) {
            self.shell.run(cmd);
        }
    }

    /// Everything of one frame, also used by the tests.
    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.restyle(&ctx);
        self.ahead.hold(&ctx);
        ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Tab)).then(|| {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        });
        self.frame(ui);
        self.overlays(&ctx);
        self.leave_details(&ctx);
        kit::drag::paint_copy(&ctx);
        let sheet = crate::kit::is_asking(&ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        let over = sheet || egui::Popup::is_any_open(&ctx);
        self.shell.busy = ctx.text_edit_focused() || over || ctx.dragged_id().is_some();
        self.from_menu.settle(&ctx, over);
        self.from_inspector.settle(&ctx, over || self.shell.peek.is_some());
        self.from_message.settle(&ctx, over || self.shell.toasts.focused);
        if !over {
            self.next_part(&ctx);
        }
        self.run_commands();
        self.shell.save_tabs();
    }

    /// Finishes edits and saves before the window goes away. Returns false
    /// when something could not be saved.
    fn finish(&mut self) -> bool {
        self.leave();
        self.shell.beat();
        match self.shell.ws.save_and_wait() {
            Ok(()) => true,
            Err(problem) => {
                self.sheets.unsaved = Some(problem);
                false
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.finish() || self.sheets.leave_anyway {
                self.quitting = true;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if self.sheets.leave_anyway && !self.quitting {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let zoom = ctx.zoom_factor();
        let size = ctx.input(|i| i.viewport().inner_rect.map(|r| (r.size() * zoom).round()));
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if let Some(size) = size.filter(|_| !maximized) {
            self.shell.window = Some([size.x, size.y]);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.draw(ui);
        crate::measure::frame(ui.ctx().cumulative_frame_nr() == 0, frame.info().cpu_usage);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.leave();
        agent::close(&mut self.shell);
        let window = self.shell.window.take();
        if window.is_some() && window != self.shell.config.window {
            self.shell.config.window = window;
            self.shell.save_config();
        }
    }
}
