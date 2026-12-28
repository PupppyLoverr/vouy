use crate::agent::{self, Agents};
use crate::files::Files;
use crate::kit::Choice;
use crate::route::{Route, Section};
use crate::tabs::{Tabs, Trail};
use crate::timer::Timer;
use crate::toast::Toasts;
use crate::views::KeptSteps;
use core_model::config::Config;
use core_model::pages::Shelf;
use core_model::tasks::TaskView;
use core_model::{Id, Ref, RefKind, Workspace, time};
use eframe::egui;
use geometry::Rect;
use jiff::Timestamp;
use jiff::civil::Date;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Something the app can do. Views, menus, shortcuts and the palette all send
/// the same commands, which run after the frame is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Go(Route),
    Back,
    Forward,
    /// Opens a place in a tab of its own.
    OpenTab(Route),
    /// Shows a tab, counted from the left.
    ShowTab(usize),
    NextTab,
    PrevTab,
    /// Closes the tab that is open.
    CloseTab,
    CloseTabAt(usize),
    CloseOtherTabs(usize),
    ReopenTab,
    /// Opens a thing where it belongs.
    Open(Ref),
    /// Opens a canvas with one object in view.
    OpenNode(Id, Id),
    CloseInspector,
    ToggleInspector,
    ToggleSidebar,
    NewNote,
    NewDocument,
    NewTask,
    NewEvent(Option<Date>),
    NewProject,
    NewCanvas,
    Capture,
    Palette,
    /// Looks for a text in everything.
    Search(String),
    Shortcuts,
    StartTimer(Id),
    PauseTimer,
    StopTimer,
    /// Starts the timer for the task at hand, or stops it.
    ToggleTimer,
    Favorite(Ref, bool),
    /// How many minutes count of a timer that ran on while the app was closed.
    KeepTime(u32),
    /// Reminds of an occurrence of an event once more at this time.
    RemindAgain(Id, Date, Timestamp),
    Undo,
    Redo,
    /// Takes back one step of the workspace, also when others came after it.
    TakeBack(u64),
    /// Takes back steps of agents, and nothing that others did since.
    TakeBackAgent(Vec<agent::Step>),
    Save,
    /// Moves things to the trash and offers to take it back.
    Delete(Vec<Ref>),
    ImportNotes(Shelf),
    ImportCalendar,
    ImportCanvas,
    /// Opens another workspace folder.
    Switch(PathBuf),
    Quit,
}

/// What the person sees and edits on the open canvas, so that agents can ask
/// for it and stay out of the way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Focus {
    pub canvas: Option<Id>,
    pub visible: Option<Rect>,
    pub selected: Vec<Id>,
    pub editing: Vec<Id>,
}

/// What every view can reach.
pub struct Shell {
    pub ctx: egui::Context,
    pub ws: Workspace,
    pub config: Config,
    config_path: PathBuf,
    /// The place, the way back and the way forward of the tab that is open.
    pub route: Route,
    pub trail: Trail,
    pub tabs: Tabs,
    pub timer: Timer,
    /// What the sidebar is about. Search and the trash keep what it was.
    pub mode: Section,
    /// When an agent did something last.
    pub agents_news: Option<Timestamp>,
    /// The task or event in the inspector.
    pub peek: Option<Ref>,
    /// Which occurrence of a repeating event the inspector is about.
    pub peek_day: Option<Date>,
    /// A day that the calendar shows when it is drawn next.
    pub open_day: Option<Date>,
    /// A day that the calendar goes to without another view.
    pub seek_day: Option<Date>,
    /// The inspector of the page or canvas that is open.
    pub inspector: bool,
    /// An object to bring into view when its canvas is drawn next.
    pub reveal: Option<Id>,
    pub focus: Focus,
    /// Something just made, whose name wants to be typed.
    pub fresh: Option<Id>,
    /// The journal of today was opened, to write in it.
    pub write: bool,
    /// The steps back of the pages that were open before.
    pub steps: KeptSteps,
    /// The look changed in the settings.
    pub restyle: bool,
    /// The person asked for changes on disk and waits for an answer.
    pub looking: bool,
    pub window: Option<[f32; 2]>,
    /// Text was being edited, something was dragged or a menu or sheet was open
    /// when the last frame ended, so Escape is about that.
    pub busy: bool,
    pub toasts: Toasts,
    pub files: Files,
    pub agents: Agents,
    /// `agents_enabled` as this window last read or wrote it.
    agents_known: bool,
    pub today: Date,
    pub now: Timestamp,
    queue: Vec<Cmd>,
}

const MAX_TRAIL: usize = 60;

impl Shell {
    pub fn new(ctx: egui::Context, ws: Workspace, config: Config, config_path: PathBuf, files: Files) -> Self {
        let (tabs, route) = Tabs::read(&ws, |route| exists(&ws, route));
        let timer = Timer::read(&ws);
        let agents_known = config.agents_enabled;
        let mut shell = Self {
            ctx,
            ws,
            config,
            config_path,
            route,
            trail: Trail::default(),
            tabs,
            timer,
            mode: Section::Home,
            agents_news: None,
            peek: None,
            peek_day: None,
            open_day: None,
            seek_day: None,
            inspector: false,
            reveal: None,
            focus: Focus::default(),
            fresh: None,
            write: false,
            steps: KeptSteps::default(),
            restyle: false,
            looking: false,
            window: None,
            busy: false,
            toasts: Toasts::default(),
            files,
            agents: Agents::default(),
            agents_known,
            today: time::today(),
            now: time::now(),
            queue: Vec::new(),
        };
        shell.ws.pages.history.limits.days = shell.config.history_days;
        shell.look_for_news();
        shell.settle_mode();
        shell.save_tabs();
        shell.ask_about_timer();
        shell
    }

    /// Lets the sidebar follow the place that is open.
    pub fn settle_mode(&mut self) {
        self.mode = match (&self.route, self.section()) {
            (_, Section::Search | Section::Trash) => self.mode,
            (Route::Journal(_), _) if self.mode == Section::Home => Section::Home,
            (_, section) => section,
        };
        if let (Section::Agents, true, Some(at)) = (self.section(), self.has_news(), self.agents_news) {
            self.ws.set_state("agents.seen", at.to_string().into());
        }
    }

    pub fn look_for_news(&mut self) {
        self.agents_news = bridge::activity::newest(self.ws.root()).map(|entry| entry.at);
    }

    /// Keeps the wish to be reminded once more, also for the next start.
    pub fn remind_again(&mut self, event: &Id, occurrence: Date, at: Timestamp) {
        let occurrence = occurrence.to_string();
        let mut list = self.ws.state("remind.again").and_then(|list| list.as_array()).cloned().unwrap_or_default();
        list.retain(|one| one["event"] != event.as_str() || one["occurrence"] != occurrence.as_str());
        list.push(json!({"event": event, "occurrence": occurrence, "at": at.to_string()}));
        self.ws.set_state("remind.again", list.into());
    }

    /// Whether an agent did something since the page about agents was open.
    pub fn has_news(&self) -> bool {
        let seen = self.ws.state("agents.seen").and_then(|at| at.as_str()?.parse::<Timestamp>().ok());
        self.agents_news.is_some_and(|news| seen.is_none_or(|seen| news > seen))
    }

    /// Runs `cmd` once this frame is done.
    pub fn run(&mut self, cmd: Cmd) {
        self.queue.push(cmd);
        self.ctx.request_repaint();
    }

    pub fn open(&mut self, target: &Ref) {
        self.run(Cmd::Open(target.clone()));
    }

    /// Says what was just done, with a button that takes back exactly that.
    pub fn offer_undo(&mut self, text: impl Into<String>) {
        let step = self.ws.last_step();
        self.toasts.offer(text, "Undo", Cmd::TakeBack(step));
    }

    pub fn take_commands(&mut self) -> Vec<Cmd> {
        std::mem::take(&mut self.queue)
    }

    pub fn dates(&self, none: bool) -> Choice {
        Choice { today: self.today, first: self.config.first_weekday(), none }
    }

    /// The command line can let agents in while the window is open. Takes that
    /// over, unless the person has just changed the switch here.
    pub fn read_agents_switch(&mut self) {
        if self.config.agents_enabled == self.agents_known
            && let Some(on) = agent::switch_on_disk(&self.config_path)
        {
            (self.config.agents_enabled, self.agents_known) = (on, on);
        }
    }

    pub fn save_config(&mut self) {
        self.read_agents_switch();
        self.agents_known = self.config.agents_enabled;
        if let Err(error) = self.config.save(&self.config_path) {
            self.toasts.error(format!("Could not save the settings: {error}"));
        }
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    // Moving around

    pub fn go(&mut self, route: Route) {
        if route == self.route {
            return;
        }
        let before = std::mem::replace(&mut self.route, route);
        self.trail.back.push(before);
        if self.trail.back.len() > MAX_TRAIL {
            self.trail.back.remove(0);
        }
        self.trail.forward.clear();
        self.arrived();
    }

    pub fn can_go_back(&self) -> bool {
        !self.trail.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.trail.forward.is_empty()
    }

    pub fn go_back(&mut self) {
        while let Some(route) = self.trail.back.pop() {
            if self.exists(&route) {
                self.trail.forward.push(std::mem::replace(&mut self.route, route));
                return self.arrived();
            }
        }
    }

    pub fn go_forward(&mut self) {
        while let Some(route) = self.trail.forward.pop() {
            if self.exists(&route) {
                self.trail.back.push(std::mem::replace(&mut self.route, route));
                return self.arrived();
            }
        }
    }

    pub fn arrived(&mut self) {
        self.reveal = None;
        self.focus = Focus::default();
        let target = match &self.route {
            Route::Page(id) => self.ws.pages.get(id).map(|p| Ref::new(p.shelf.kind(), id.clone())),
            Route::Canvas(id) => Some(Ref::new(RefKind::Canvas, id.clone())),
            Route::Project(id, _) => Some(Ref::new(RefKind::Project, id.clone())),
            _ => None,
        };
        if let Some(target) = target {
            self.remember_visit(&target);
        }
    }

    /// Whether the place can still be shown.
    pub fn exists(&self, route: &Route) -> bool {
        exists(&self.ws, route)
    }

    pub fn section(&self) -> Section {
        self.section_of(&self.route)
    }

    /// The button of the rail that a place belongs to.
    pub fn section_of(&self, route: &Route) -> Section {
        match route {
            Route::Home(_) => Section::Home,
            Route::Calendar => Section::Calendar,
            Route::Tasks(_) => Section::Tasks,
            Route::Journal(_) | Route::Shelf(Shelf::Notes, _) => Section::Notes,
            Route::Shelf(Shelf::Documents, _) => Section::Documents,
            Route::Page(id) => match self.ws.pages.get(id).map(|p| p.shelf) {
                Some(Shelf::Documents) => Section::Documents,
                _ => Section::Notes,
            },
            Route::Canvases | Route::Canvas(_) => Section::Canvas,
            Route::Projects | Route::Project(..) => Section::Projects,
            Route::Search => Section::Search,
            Route::Agents(_) => Section::Agents,
            Route::Trash => Section::Trash,
            Route::Settings(_) => Section::Settings,
        }
    }

    // What was open last

    fn remember_visit(&mut self, target: &Ref) {
        let mut recent = self.recent();
        recent.retain(|r| r != target);
        recent.insert(0, target.clone());
        recent.truncate(20);
        if let Ok(value) = serde_json::to_value(&recent) {
            self.ws.set_state("recent", value);
        }
    }

    /// Pages, canvases and projects, the last opened first. Gone ones are left out.
    pub fn recent(&self) -> Vec<Ref> {
        let saved = self.ws.state("recent").cloned().unwrap_or_default();
        let recent: Vec<Ref> = serde_json::from_value(saved).unwrap_or_default();
        recent.into_iter().filter(|r| self.ws.title_of(r).is_some()).collect()
    }

    /// The project a person worked in last.
    pub fn current_project(&self) -> Option<Id> {
        self.recent().into_iter().find(|r| r.kind == RefKind::Project).map(|r| r.id)
    }
}

fn exists(ws: &Workspace, route: &Route) -> bool {
    match route {
        Route::Page(id) => ws.pages.get(id).is_some(),
        Route::Canvas(id) => ws.boards.summary(id).is_some(),
        Route::Project(id, _) | Route::Tasks(TaskView::Project(id)) => ws.projects.get(id).is_some(),
        _ => true,
    }
}
