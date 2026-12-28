mod runs;

use super::View;
use crate::agent::vouy::{self, State, Work};
use crate::agent::{self, guide};
use crate::icons;
use crate::kit::{
    Answer, Btn, Dialog, Field, IconBtn, Item, NARROW, RING, Row, TITLE_TOP, Txt, above_empty, column, confirm, empty,
    focus, group, group_row, letter, menu, right, section, segmented, select, tag_tint, toggle,
};
use crate::parts::outdent;
use crate::route::{AgentPlace, Part, Route};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use bridge::connect::Server;
use bridge::grants::{Access, Canvases, Grant, Grants, Level};
use core_model::{Id, brand, time};
use eframe::egui;
use egui::{Align, CornerRadius, Frame, Layout, Margin, Response, Role, ScrollArea, Sense, Ui, WidgetInfo, vec2};
use jiff::Timestamp;
use runs::{PAD, Runs};

const LEVELS: [(Level, &str); 3] = [(Level::None, "None"), (Level::View, "View"), (Level::Edit, "Edit")];
/// With more canvases than this, a field to find one is there.
const MANY: usize = 8;
const ROW: f32 = 30.0;
const COLUMN: f32 = 760.0;
const EVERYTHING: &str = "Everything they did";
const CONNECT: &str = "Connect a program";

/// What the page about agents keeps while it is shown.
#[derive(Default)]
pub struct Page {
    /// The frame it was drawn in last.
    seen: Option<u64>,
    sheet: Option<Sheet>,
    guide: guide::State,
    runs: Runs,
}

enum Sheet {
    Rights(Box<Form>),
    /// What another app needs to start the server.
    Settings {
        name: String,
        text: String,
    },
    Revoke {
        grant: Id,
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    Vouy,
    Other,
    Change(Id),
}

struct Form {
    purpose: Purpose,
    name: String,
    access: Access,
    /// The canvases that were chosen when the sheet opened.
    before: Vec<Id>,
    /// Kept while "All" is chosen, for the way back.
    chosen: Vec<Id>,
    find: String,
    problem: Option<String>,
    focused: bool,
}

/// What agents did, how a program is connected, and what each one may do.
#[derive(Default)]
pub struct AgentsView;

impl View for AgentsView {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Agents(place) = shell.route.clone() else { return };
        if super::settings::stands_alone(shell) {
            places(ui, shell, &place);
        }
        right(ui, |ui| {
            let on = shell.config.agents_enabled;
            if on {
                if Btn::secondary("Turn off for now").show(ui).clicked() {
                    agent::turn(shell, false);
                }
            } else if !is_unused(shell) && Btn::primary("Turn on").show(ui).clicked() {
                agent::turn(shell, true);
            }
            let more = IconBtn::new("more", "More about agents").show(ui);
            menu(&more, 220.0, |ui| {
                if Item::new("Connect a program").icon("plug").show(ui) {
                    shell.run(Cmd::Go(Route::Agents(AgentPlace::Connect)));
                }
                if Item::new("Settings of agents").icon("settings").show(ui) {
                    shell.run(Cmd::Go(Route::Settings(Part::Agents)));
                }
            });
        });
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Agents(place) = shell.route.clone() else { return };
        let mut page = std::mem::take(&mut shell.agents.page);
        let frame = ui.ctx().cumulative_frame_nr();
        if page.seen.is_none_or(|seen| seen + 1 < frame) {
            page.arrive(shell);
        }
        page.seen = Some(frame);
        shell.agents.records.refresh(shell.ws.root());
        if place == AgentPlace::Everything && is_unused(shell) {
            above_empty(ui);
            let text = "Programs that you allow can work in this workspace.";
            if empty(ui, "agent", "Agents are turned off", text, Some(("plug", "Turn on"))) {
                agent::turn(shell, true);
                shell.run(Cmd::Go(Route::Agents(AgentPlace::Connect)));
            }
        } else {
            let edge = if ui.available_width() < NARROW { PAD } else { 0.0 };
            column(ui, ("agents", format!("{place:?}")), COLUMN + PAD * 2.0, |ui| {
                outdent(ui, edge, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(TITLE_TOP);
                    page.show(ui, shell, &place);
                    ui.add_space(40.0);
                });
            });
        }
        page.sheets(shell);
        shell.agents.page = page;
    }
}

/// Nobody was ever let in, so there is nothing to look at.
fn is_unused(shell: &Shell) -> bool {
    let records = &shell.agents.records;
    !shell.config.agents_enabled && records.grants.is_empty() && records.problem.is_none() && records.runs().is_empty()
}

/// The places of the sidebar as a menu, while there is no sidebar.
fn places(ui: &mut Ui, shell: &mut Shell, now: &AgentPlace) {
    shell.agents.records.refresh(shell.ws.root());
    let (icon, label) = match now {
        AgentPlace::Everything => ("history", EVERYTHING),
        AgentPlace::Connect => ("plug", CONNECT),
        AgentPlace::One(name) => ("agent", name.as_str()),
    };
    select(ui, Some(icon), label, None, 240.0, |ui| {
        let mut line = |ui: &mut Ui, icon: &str, label: &str, place: AgentPlace| {
            if Item::new(label).icon(icon).checked(*now == place).show(ui) {
                shell.run(Cmd::Go(Route::Agents(place)));
            }
        };
        line(ui, "history", EVERYTHING, AgentPlace::Everything);
        line(ui, "plug", CONNECT, AgentPlace::Connect);
        let grants = shell.agents.records.grants.clone();
        for grant in grants.iter() {
            if Item::new(&grant.name)
                .icon("agent")
                .checked(matches!(now, AgentPlace::One(n) if *n == grant.name))
                .show(ui)
            {
                shell.run(Cmd::Go(Route::Agents(AgentPlace::One(grant.name.clone()))));
            }
        }
    });
}

/// The settings about agents: whether they are let in, and the ways to the rest.
pub fn settings(ui: &mut Ui, shell: &mut Shell) {
    shell.agents.records.refresh(shell.ws.root());
    let mut on = shell.config.agents_enabled;
    let detail = format!(
        "Agents that you allow can work in this workspace. {} never gives them other files and never runs commands \
         for them.",
        brand::NAME
    );
    group_row(ui, "Let agents in", &detail, |ui| {
        toggle(ui, &mut on, "Let agents in");
    });
    problem(ui, shell);
    if on != shell.config.agents_enabled {
        agent::turn(shell, on);
    }
    let runs = shell.agents.records.count(None);
    let did = match runs {
        0 => "Nothing yet.".into(),
        1 => "1 step is listed.".to_string(),
        n => format!("{n} steps are listed. The ones that can still be taken back have Undo."),
    };
    group_row(ui, EVERYTHING, &did, |ui| {
        if named(Btn::secondary("Show").show(ui), "Show what they did").clicked() {
            shell.run(Cmd::Go(Route::Agents(AgentPlace::Everything)));
        }
    });
    let names: Vec<&str> = shell.agents.records.grants.iter().map(|g| g.name.as_str()).collect();
    let who = if names.is_empty() { "No agent has access yet.".into() } else { format!("{}.", names.join(", ")) };
    group_row(ui, "Programs with access", &who, |ui| {
        if named(Btn::secondary("Show").show(ui), "Show who has access").clicked() {
            shell.run(Cmd::Go(Route::Agents(AgentPlace::Connect)));
        }
    });
}

fn problem(ui: &mut Ui, shell: &Shell) {
    if let Some(problem) = shell.agents.problem() {
        ui.add_space(10.0);
        Txt::new(problem).size(13.0).color(theme().danger).line(19.0).show(ui);
        ui.add_space(6.0);
    }
}

/// The title of a page, and what it is about under it.
fn intro(ui: &mut Ui, title: &str, about: &str) {
    lead(ui, |ui| {
        Txt::view(title).show(ui);
        ui.add_space(2.0);
        Txt::new(about).muted().show(ui);
    });
}

/// Content that begins where the words of the rows do.
fn lead<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::new().inner_margin(Margin::symmetric(PAD as i8, 0));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

impl Page {
    fn arrive(&mut self, shell: &mut Shell) {
        self.sheet = None;
        self.runs = Runs::default();
        self.guide = guide::state(&shell.agents.vouy.skills());
        shell.agents.records.forget();
        if shell.config.agents_enabled {
            vouy::look(shell);
        }
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell, place: &AgentPlace) {
        match place {
            AgentPlace::Everything => {
                let about = "What they did is kept on this computer. Steps that can still be taken back have Undo.";
                intro(ui, EVERYTHING, about);
                lead(ui, |ui| problem(ui, shell));
                self.runs.show(ui, shell, None);
            }
            AgentPlace::Connect => {
                let about = "A program that you connect can read and change what you allow here, and nothing else.";
                intro(ui, CONNECT, about);
                ui.add_space(10.0);
                lead(ui, |ui| self.programs(ui, shell));
            }
            AgentPlace::One(name) => self.one(ui, shell, name),
        }
    }

    fn programs(&mut self, ui: &mut Ui, shell: &mut Shell) {
        problem(ui, shell);
        if shell.config.agents_enabled {
            group(ui, |ui| self.connect(ui, shell));
        } else {
            quiet(ui, "Agents are turned off. Turn them on to connect a program.");
            ui.add_space(12.0);
            if Btn::secondary("Turn on").icon("plug").show(ui).clicked() {
                agent::turn(shell, true);
            }
        }
        let grants = shell.agents.records.grants.clone();
        super::settings::head(ui, "With access", false);
        group(ui, |ui| self.grants(ui, shell, &grants));
    }

    /// The page of one agent: what it may do and what it did.
    fn one(&mut self, ui: &mut Ui, shell: &mut Shell, name: &str) {
        let grants = shell.agents.records.grants.clone();
        let grants: Vec<&Grant> = grants.iter().filter(|g| g.name == name).collect();
        let used = grants.iter().filter_map(|g| g.last_used).max();
        let about = match (grants.is_empty(), used) {
            (true, _) => "It has no access any more. What it did stays listed.".to_string(),
            (_, None) => "It was never used.".into(),
            (_, Some(at)) => format!("Last used {}.", ago(at, shell.now)),
        };
        lead(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (tile, _) = ui.allocate_exact_size(vec2(28.0, 34.0), Sense::hover());
                letter(ui, tile.center(), 28.0, name, tag_tint(name));
                ui.add_space(12.0);
                Txt::view(name).show(ui);
            });
            ui.add_space(2.0);
            Txt::new(about).muted().show(ui);
            problem(ui, shell);
            ui.add_space(10.0);
            for grant in &grants {
                self.rights(ui, shell, grant);
            }
        });
        ui.add_space(20.0);
        lead(ui, |ui| section(ui, "What it did", |_| {}));
        self.runs.show(ui, shell, Some(name));
    }

    fn rights(&mut self, ui: &mut Ui, shell: &mut Shell, grant: &Grant) {
        ui.push_id(&grant.id, |ui| {
            let there = |id: &Id| shell.ws.boards.summary(id).is_some();
            let detail = may(&grant.access, there);
            group_row(ui, "What it may do", &detail, |ui| {
                if named(Btn::secondary("Change").show(ui), &format!("Change what {} may do", grant.name)).clicked() {
                    self.sheet = Some(Sheet::Rights(Box::new(Form::for_grant(grant))));
                }
            });
            if !shell.agents.vouy.uses(&grant.id) {
                group_row(ui, "Settings for the program", "What it needs to start the connection.", |ui| {
                    if named(Btn::secondary("Show").show(ui), "Show the settings").clicked() {
                        self.settings_of(shell, grant);
                    }
                });
            }
            group_row(ui, "Access", "Without it, it can no longer read or change anything here.", |ui| {
                if Btn::danger("Take access away").show(ui).clicked() {
                    self.sheet = Some(Sheet::Revoke { grant: grant.id.clone(), name: grant.name.clone() });
                }
            });
        });
    }

    // Connecting

    fn connect(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let state = vouy::state(shell);
        let work = shell.agents.vouy.work();
        if state == State::Unknown && work.is_none() {
            vouy::look(shell);
        }
        let detail = match (work, &state) {
            (Some(Work::Connecting), _) => "Connecting. This can take a few seconds.".to_string(),
            (Some(Work::Leaving), _) => "Disconnecting.".into(),
            (_, State::Unknown) => "Looking for it on this computer.".into(),
            (_, State::Missing) => "It was not found on this computer.".into(),
            (_, State::TooOld(version)) => format!("Version {version} is too old to be connected. Update it first."),
            (_, State::Ready(version)) => format!("Version {version} is on this computer. It has no access yet."),
            (_, State::Connected(_)) => "Connected. Open a new Vouy session to use it.".into(),
            (_, State::Elsewhere) => "It is connected to another workspace, or its access was taken away.".into(),
            (_, State::Problem(problem) | State::Silent(problem)) => problem.clone(),
        };
        let busy = matches!(work, Some(Work::Connecting | Work::Leaving));
        group_row(ui, "Vouy", &detail, |ui| match &state {
            _ if busy => {}
            State::Unknown => {}
            State::Missing | State::Silent(_) | State::TooOld(_) => {
                if Btn::secondary("Look again").enabled(work.is_none()).show(ui).clicked() {
                    vouy::look(shell);
                }
            }
            State::Ready(_) | State::Elsewhere | State::Problem(_) => {
                let (button, name) = match state {
                    State::Problem(_) => (Btn::secondary("Try again"), "Try again to connect Vouy"),
                    State::Elsewhere => (Btn::secondary("Connect here"), "Connect here instead"),
                    _ => (Btn::primary("Connect"), "Connect Vouy"),
                };
                if named(button.show(ui), name).clicked() {
                    self.sheet = Some(Sheet::Rights(Box::new(Form::for_vouy(shell))));
                }
            }
            State::Connected(_) => {
                if named(Btn::secondary("Disconnect").show(ui), "Disconnect Vouy").clicked() {
                    vouy::disconnect(shell);
                    self.guide = guide::state(&shell.agents.vouy.skills());
                }
            }
        });
        if matches!(state, State::Connected(_)) && !busy && self.guide != guide::State::Foreign {
            self.guide_row(ui, shell);
        }
        group_row(ui, "Another app", "Works with every app that can start MCP servers.", |ui| {
            if named(Btn::secondary("Add").show(ui), "Add another app").clicked() {
                self.sheet = Some(Sheet::Rights(Box::new(Form::for_other())));
            }
        });
    }

    fn guide_row(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let detail = "A short text that teaches Vouy to make tidy canvases. It is saved with the skills of Vouy.";
        group_row(ui, "Guide for Vouy", detail, |ui| {
            let skills = shell.agents.vouy.skills();
            let here = self.guide == guide::State::Here;
            let label = match self.guide {
                guide::State::Here => "Remove",
                guide::State::Old => "Update",
                _ => "Add",
            };
            if named(Btn::secondary(label).show(ui), &format!("{label} the guide for Vouy")).clicked() {
                let done = if here { guide::remove(&skills) } else { guide::install(&skills) };
                if let Err(problem) = done {
                    shell.toasts.error(problem);
                }
                self.guide = guide::state(&skills);
            }
        });
    }

    // Who has access

    fn grants(&mut self, ui: &mut Ui, shell: &mut Shell, grants: &[Grant]) {
        if let Some(problem) = shell.agents.records.problem.clone() {
            return quiet(ui, &problem);
        }
        if grants.is_empty() {
            return quiet(ui, "No agent has access yet.");
        }
        for grant in grants {
            let used = grant.last_used.map_or("Never used".into(), |at| format!("Last used {}", ago(at, shell.now)));
            let there = |id: &Id| shell.ws.boards.summary(id).is_some();
            let detail = format!("{}\n{used}", may(&grant.access, there));
            ui.push_id(&grant.id, |ui| {
                group_row(ui, &grant.name, &detail, |ui| {
                    let label = format!("More for {}", grant.name);
                    let more = IconBtn::new("more", &label).show(ui);
                    menu(&more, 220.0, |ui| {
                        if !shell.agents.vouy.uses(&grant.id) && Item::new("Show the settings").icon("code").show(ui) {
                            self.settings_of(shell, grant);
                        }
                        if Item::new("Take access away").icon("lock").danger().show(ui) {
                            let (grant, name) = (grant.id.clone(), grant.name.clone());
                            self.sheet = Some(Sheet::Revoke { grant, name });
                        }
                    });
                    let change = Btn::secondary("Change").show(ui);
                    if named(change, &format!("Change what {} may do", grant.name)).clicked() {
                        self.sheet = Some(Sheet::Rights(Box::new(Form::for_grant(grant))));
                    }
                });
            });
        }
    }

    fn settings_of(&mut self, shell: &mut Shell, grant: &Grant) {
        match Server::new(shell.ws.root(), &grant.id) {
            Ok(server) => {
                let text = serde_json::to_string_pretty(&server.snippet()).unwrap_or_default();
                self.sheet = Some(Sheet::Settings { name: grant.name.clone(), text });
            }
            Err(error) => shell.toasts.error(format!("The program to start could not be found: {error}.")),
        }
    }

    // Sheets

    fn sheets(&mut self, shell: &mut Shell) {
        let Some(sheet) = &mut self.sheet else { return };
        let open = match sheet {
            Sheet::Settings { name, text } => settings_sheet(shell, name, text),
            Sheet::Revoke { grant, name } => {
                let text = "It can no longer read or change anything here. What it made stays.";
                let title = format!("Take access away from {name}?");
                match confirm(&shell.ctx, "revoke", &title, text, "Take away", true) {
                    Answer::Waiting => true,
                    Answer::No => false,
                    Answer::Yes if shell.agents.vouy.uses(grant) => {
                        vouy::disconnect(shell);
                        false
                    }
                    Answer::Yes => {
                        agent::revoke(shell, grant);
                        false
                    }
                }
            }
            Sheet::Rights(form) => match form.show(shell) {
                Answer::Waiting => true,
                Answer::No => false,
                Answer::Yes => match form.save(shell) {
                    Ok(None) => false,
                    Ok(Some(grant)) => return self.settings_of(shell, &grant),
                    Err(problem) => {
                        form.problem = Some(problem);
                        true
                    }
                },
            },
        };
        if !open {
            self.sheet = None;
        }
    }
}

/// The words on a button are enough next to its line, but not when it is read
/// out by itself.
fn named(button: Response, name: &str) -> Response {
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    button
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    Txt::new(text).muted().line(19.0).show(ui);
    ui.add_space(12.0);
}

fn settings_sheet(shell: &mut Shell, name: &str, text: &str) -> bool {
    let mut done = false;
    let open = Dialog::new("agent settings", &format!("Settings for {name}")).width(520.0).show(&shell.ctx, |ui| {
        let help =
            "Add this to the MCP servers in the settings of the app, then start it again. There is no secret in it.";
        Txt::new(help).size(13.5).soft().line(21.0).show(ui);
        ui.add_space(12.0);
        let frame =
            Frame::new().fill(theme().code).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14));
        frame.show(ui, |ui| {
            let height = (ui.ctx().content_rect().height() - 330.0).clamp(90.0, 320.0);
            // Paths are long, and a break in them would look like a part of them.
            ScrollArea::both().id_salt("agent entry").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_max_width(f32::INFINITY);
                Txt::new(text).size(12.0).mono().line(18.0).show(ui);
            });
        });
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
            if Btn::primary("Copy").icon("copy").show(ui).clicked() {
                ui.ctx().copy_text(text.into());
                shell.toasts.info("Copied.");
            }
            done = Btn::secondary("Done").show(ui).clicked();
        });
    });
    open && !done
}

impl Form {
    fn new(purpose: Purpose, name: &str, access: Access) -> Self {
        let before = match &access.canvases {
            Canvases::All => Vec::new(),
            Canvases::Only(list) => list.clone(),
        };
        let chosen = before.clone();
        Self { purpose, name: name.into(), access, before, chosen, find: String::new(), problem: None, focused: false }
    }

    fn for_vouy(shell: &Shell) -> Self {
        let usual = Access {
            canvases: Canvases::All,
            level: Level::Edit,
            may_delete: false,
            tasks: Level::Edit,
            notes: Level::View,
        };
        let known = vouy::known_grant(shell).and_then(|id| Grants::of(shell.ws.root()).active(&id));
        Self::new(Purpose::Vouy, "Vouy", known.map_or(usual, |g| g.access))
    }

    fn for_other() -> Self {
        let access = Access {
            canvases: Canvases::All,
            level: Level::View,
            may_delete: false,
            tasks: Level::None,
            notes: Level::None,
        };
        Self::new(Purpose::Other, "", access)
    }

    fn for_grant(grant: &Grant) -> Self {
        Self::new(Purpose::Change(grant.id.clone()), &grant.name, grant.access.clone())
    }

    /// Why this cannot be saved as it is.
    fn missing(&self) -> Option<&'static str> {
        let access = &self.access;
        let nothing = access.level == Level::None && access.tasks == Level::None && access.notes == Level::None;
        if nothing {
            return Some("Choose at least one thing that it may see.");
        }
        let empty = matches!(&access.canvases, Canvases::Only(list) if list.is_empty());
        if empty && access.level == Level::View {
            return Some("Choose at least one canvas.");
        }
        (self.purpose == Purpose::Other && self.name.trim().is_empty()).then_some("Give the app a name.")
    }

    fn show(&mut self, shell: &mut Shell) -> Answer {
        let (title, yes) = match self.purpose {
            Purpose::Vouy => ("Connect to Vouy".to_string(), "Connect"),
            Purpose::Other => ("Add another app".into(), "Add"),
            Purpose::Change(_) => (format!("What {} may do", self.name), "Save"),
        };
        let mut answer = Answer::Waiting;
        let open = Dialog::new("agent rights", &title).width(460.0).show(&shell.ctx, |ui| {
            let height = (ui.ctx().content_rect().height() - 210.0).max(120.0);
            ScrollArea::vertical().id_salt("rights").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                if self.purpose == Purpose::Other {
                    let field = Field::new("agent name", "Name of the app").lined();
                    let id = field.id();
                    field.show(ui, &mut self.name);
                    if !std::mem::replace(&mut self.focused, true) {
                        focus(ui.ctx(), id, &self.name);
                    }
                    ui.add_space(10.0);
                }
                self.rights(ui, shell);
            });
            ui.add_space(8.0);
            let missing = self.missing();
            if let Some(problem) = &self.problem {
                Txt::new(problem.as_str()).size(12.5).color(theme().danger).line(18.0).show(ui);
            } else if let Some(missing) = missing {
                Txt::new(missing).size(12.5).muted().line(18.0).show(ui);
            }
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
                if Btn::primary(yes).enabled(missing.is_none()).show(ui).clicked() {
                    answer = Answer::Yes;
                }
                if Btn::secondary("Cancel").show(ui).clicked() {
                    answer = Answer::No;
                }
            });
        });
        if !open && answer == Answer::Waiting { Answer::No } else { answer }
    }

    fn rights(&mut self, ui: &mut Ui, shell: &Shell) {
        let access = &mut self.access;
        choice(ui, "Canvases", "Boards and mind maps", |ui| segmented(ui, &mut access.level, &LEVELS));
        if access.level > Level::None {
            let mut all = access.canvases == Canvases::All;
            let label = if all || access.level != Level::Edit { "" } else { "And the ones it makes itself" };
            if choice(ui, "Which canvases", label, |ui| segmented(ui, &mut all, &[(true, "All"), (false, "Chosen")])) {
                access.canvases = if all { Canvases::All } else { Canvases::Only(self.chosen.clone()) };
            }
            if let Canvases::Only(list) = &mut access.canvases {
                canvas_list(ui, shell, list, &mut self.find);
                self.chosen.clone_from(list);
            }
        }
        if access.level == Level::Edit {
            let ways = [(false, "Ask me"), (true, "Allowed")];
            choice(ui, "Remove things", "From a canvas", |ui| segmented(ui, &mut access.may_delete, &ways));
        } else {
            access.may_delete = false;
        }
        choice(ui, "Tasks", "Projects and events can only be viewed", |ui| segmented(ui, &mut access.tasks, &LEVELS));
        choice(ui, "Notes", "And documents", |ui| segmented(ui, &mut access.notes, &LEVELS));
    }

    /// Returns the grant when it is new and its app has to be told.
    fn save(&self, shell: &mut Shell) -> Result<Option<Grant>, String> {
        let access = self.access.clone();
        let new = match &self.purpose {
            Purpose::Vouy => {
                vouy::connect(shell, access)?;
                None
            }
            Purpose::Other => {
                let keys = agent::keys_of(shell);
                Some(Grants::of(shell.ws.root()).add(self.name.trim(), access, &keys)?)
            }
            Purpose::Change(id) => {
                let known = Grants::of(shell.ws.root()).change(id, |now| *now = self.joined(access, now))?;
                if known.is_none() {
                    return Err("Its access was taken away in the meantime.".into());
                }
                None
            }
        };
        shell.agents.records.forget();
        Ok(new)
    }

    /// Keeps the canvases that the agent made while the sheet was open.
    fn joined(&self, mut wanted: Access, now: &Access) -> Access {
        if let (Canvases::Only(list), Canvases::Only(there)) = (&mut wanted.canvases, &now.canvases) {
            let made = there.iter().filter(|id| !self.before.contains(id));
            let made: Vec<Id> = made.filter(|id| !list.contains(id)).cloned().collect();
            list.extend(made);
        }
        wanted
    }
}

/// A line of a form: a name at the left and a control at the right.
fn choice<R>(ui: &mut Ui, title: &str, detail: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let height = if detail.is_empty() { 40.0 } else { 48.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(height);
        let done = ui.push_id(title, control).inner;
        ui.add_space(8.0);
        let text = vec2(ui.available_width(), if detail.is_empty() { 20.0 } else { 37.0 });
        ui.allocate_ui_with_layout(text, Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            Txt::new(title).size(13.5).medium().one_line().show(ui);
            if !detail.is_empty() {
                Txt::new(detail).size(12.0).muted().one_line().show(ui);
            }
        });
        done
    })
    .inner
}

fn canvas_list(ui: &mut Ui, shell: &Shell, chosen: &mut Vec<Id>, find: &mut String) {
    let all = shell.ws.boards.list();
    if all.is_empty() {
        return quiet(ui, "No canvases yet.");
    }
    if all.len() > MANY {
        Field::new("find canvas", "Find a canvas").icon("search").show(ui, find);
        ui.add_space(6.0);
    }
    let words = find.trim().to_lowercase();
    let list: Vec<_> = all.iter().filter(|s| s.info.title.to_lowercase().contains(&words)).collect();
    if list.is_empty() {
        return quiet(ui, "No canvas has this name.");
    }
    let t = theme();
    // Half a line shows that there is more.
    let height = ROW * 5.5;
    ui.spacing_mut().item_spacing.y = 0.0;
    let area = ScrollArea::vertical().id_salt("chosen canvases").max_height(height).auto_shrink([false, true]);
    let area = area.content_margin(RING);
    area.show_rows(ui, ROW, list.len(), |ui, rows| {
        for summary in list.get(rows).unwrap_or_default() {
            let info = &summary.info;
            let on = chosen.contains(&info.id);
            let title = if info.title.is_empty() { "Untitled canvas" } else { info.title.as_str() };
            let row = Row::new(("agent canvas", &info.id), title).height(ROW).selected(on).show(ui, |ui, _| {
                Txt::new(title).one_line().show(ui);
                right(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    if on {
                        icons::paint(ui.painter(), "check", rect.center(), 14.0, t.accent, false);
                    }
                });
            });
            if row.clicked() {
                if on { chosen.retain(|id| *id != info.id) } else { chosen.push(info.id.clone()) }
            }
        }
    });
    ui.add_space(12.0);
}

/// Leaves out the place in the call, like `ops[2]: `, which only an agent needs.
fn plain(summary: &str) -> String {
    let place = |p: &str| p.ends_with(']') && !p.contains(' ');
    let text = summary.split_once(": ").filter(|(p, _)| place(p)).map_or(summary, |(_, rest)| rest);
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub fn changes(tool: &str) -> bool {
    bridge::tools::find(tool).is_some_and(|t| t.changes)
}

/// What a grant allows, in short sentences. `there` says which canvases still
/// exist.
fn may(access: &Access, there: impl Fn(&Id) -> bool) -> String {
    let canvases = match &access.canvases {
        Canvases::All => "all canvases".to_string(),
        Canvases::Only(list) => match list.iter().filter(|id| there(id)).count() {
            0 if access.level == Level::Edit => "canvases of its own".into(),
            0 => "no canvas".into(),
            1 => "1 canvas".into(),
            n => format!("{n} canvases"),
        },
    };
    let parts = [(access.level, canvases), (access.tasks, "tasks".into()), (access.notes, "notes".into())];
    let with = |level: Level| {
        let names: Vec<String> = parts.iter().filter(|(l, _)| *l == level).map(|(_, name)| name.clone()).collect();
        match names.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    };
    let mut out = Vec::new();
    for (level, verb) in [(Level::Edit, "Edits"), (Level::View, "Views")] {
        let what = with(level);
        if !what.is_empty() {
            out.push(format!("{verb} {what}."));
        }
    }
    if access.level == Level::Edit {
        out.push(if access.may_delete { "Removes without asking." } else { "Asks before removing." }.into());
    }
    out.join(" ")
}

/// How long ago something was, in words.
fn ago(at: Timestamp, now: Timestamp) -> String {
    let minutes = (now.as_second() - at.as_second()) / 60;
    let (then, today) = (time::local(at).date(), time::local(now).date());
    match minutes {
        ..=0 => "just now".into(),
        1..=59 => format!("{minutes} min ago"),
        _ if then == today => format!("{} h ago", minutes / 60),
        _ if then == time::add_days(today, -1) => "yesterday".into(),
        _ => {
            format!("on {}", time::local(at).strftime(if then.year() == today.year() { "%-d %b" } else { "%-d %b %Y" }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(level: Level, tasks: Level, notes: Level) -> Access {
        Access { canvases: Canvases::All, level, may_delete: false, tasks, notes }
    }

    #[test]
    fn rights_read_as_sentences() {
        let may = |access: &Access| may(access, |id| id.as_str() != "c_gone");
        let all = access(Level::Edit, Level::Edit, Level::View);
        assert_eq!(may(&all), "Edits all canvases and tasks. Views notes. Asks before removing.");
        let free = Access { may_delete: true, ..all };
        assert!(may(&free).ends_with("Removes without asking."));
        let one =
            Access { canvases: Canvases::Only(vec![Id::new("c")]), ..access(Level::View, Level::None, Level::None) };
        assert_eq!(may(&one), "Views 1 canvas.");
        let gone = Access { canvases: Canvases::Only(vec![Id::parse("c_gone").unwrap()]), ..one };
        assert_eq!(may(&gone), "Views no canvas.");
        let own = Access { level: Level::Edit, tasks: Level::Edit, ..gone };
        assert_eq!(may(&own), "Edits canvases of its own and tasks. Asks before removing.");
        assert_eq!(may(&access(Level::View, Level::View, Level::View)), "Views all canvases, tasks and notes.");
        assert_eq!(may(&access(Level::None, Level::Edit, Level::None)), "Edits tasks.");
    }

    #[test]
    fn refusals_read_without_the_place_in_the_call() {
        assert_eq!(plain("items[0]: this agent may not change notes."), "This agent may not change notes.");
        assert_eq!(plain("ops[12]: \"x\": 3 is odd."), "\"x\": 3 is odd.");
        assert_eq!(plain("Created the canvas \"a]: b\""), "Created the canvas \"a]: b\"");
        assert_eq!(plain(""), "");
    }

    #[test]
    fn times_read_naturally() {
        let now: Timestamp = "2026-12-24T12:00:00Z".parse().unwrap();
        let back = |seconds: i64| ago(Timestamp::from_second(now.as_second() - seconds).unwrap(), now);
        assert_eq!((back(-5), back(30), back(65)), ("just now".into(), "just now".into(), "1 min ago".into()));
        assert_eq!(back(59 * 60), "59 min ago");
        assert_eq!(back(400 * 86400), "on 19 Nov 2025");
    }

    #[test]
    fn a_canvas_made_while_the_sheet_was_open_stays_allowed() {
        let [old, taken, made] = ["c_1", "c_2", "c_3"].map(|id| Id::parse(id).unwrap());
        let only = |list: &[&Id]| Access {
            canvases: Canvases::Only(list.iter().map(|id| (*id).clone()).collect()),
            ..access(Level::Edit, Level::None, Level::None)
        };
        let form = Form::new(Purpose::Other, "x", only(&[&old, &taken]));
        assert_eq!(form.joined(only(&[&old]), &only(&[&old, &taken, &made])), only(&[&old, &made]));
    }

    #[test]
    fn a_form_says_what_is_missing() {
        let mut form = Form::for_other();
        assert_eq!(form.missing(), Some("Give the app a name."));
        form.name = "Editor".into();
        assert_eq!(form.missing(), None);
        form.access.canvases = Canvases::Only(Vec::new());
        assert_eq!(form.missing(), Some("Choose at least one canvas."));
        form.access.level = Level::Edit;
        assert_eq!(form.missing(), None);
        form.access.level = Level::None;
        assert!(form.missing().unwrap().starts_with("Choose at least one thing"));
    }
}
