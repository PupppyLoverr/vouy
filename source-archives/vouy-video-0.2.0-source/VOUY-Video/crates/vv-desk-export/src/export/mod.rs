//! Export (`docs/design.md`, 6.9): the format, the file, what was checked before writing, and the queue, side by side.
//!
//! - `plan`: formats, file names, parts and guesses, without a window
//! - `formats`, `file`, `checks`, `other`: the columns
//! - `written`: the picture as the format will hold it
//! - `side`: the facts of the film

mod checks;
mod file;
mod formats;
mod other;
pub mod plan;
mod side;
mod view;
mod written;

pub(crate) use view::title as heading;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, FocusHandle, Global, SharedString, WeakEntity, Window};
use serde::{Deserialize, Serialize};
use vv_core::model::{Sequence, SequenceSettings};
use vv_engine::ai::planners::check_film;
use vv_engine::interchange::{self, Target};
use vv_engine::render::Options;
use vv_engine::{ExportRequest, Parts};

use self::checks::Checks;
use self::plan::{Format, Learnt, Plan, Span, requests, trouble};
use super::queue::Queue;
use super::queue::line::{LEARNT, at_rest, line, plain, promised};
use crate::commands::command;
use crate::file_dialog::Want;
use crate::names::length_name;
use crate::registry::{Registry, TimeSwitch, ToolDef, ToolHead};
use crate::state::{AppEvent, app};
use crate::ui::{InputEvent, Scroller, TextInput, Tone, toast};
use crate::{asks, files, forms, prefs};

const NO_CLIP: &str = "Add a clip to the film first";

pub fn register(r: &mut Registry) {
    r.tool(ToolDef {
        id: "export",
        name: "Export",
        key: "workspace.deliver",
        list: None,
        head: |cx| ToolHead { on: about(cx), facts: SharedString::default() },
        make: |window, cx| cx.new(|cx| Export::new(window, cx)).into(),
        side: Some(|_, cx| cx.new(side::Side::new).into()),
    });
    let film = |cx: &App| app(cx).read(cx).has_clips();
    r.command(command("export.start", "Export now", "Export", "export", |window, cx| with(window, cx, |e, _, cx| e.export(true, cx))).needs(film, NO_CLIP));
    r.command(command("export.queue", "Add the export to the queue", "Export", "plus", |window, cx| with(window, cx, |e, _, cx| e.export(false, cx))).needs_so(
        |cx| app(cx).read(cx).has_clips() && !timeline_chosen(cx),
        |cx| if timeline_chosen(cx) { other::NO_QUEUE.into() } else { NO_CLIP.into() },
    ));
    r.command(
        command("export.focus", "Name the export", "Export", "pencil", |window, cx| with(window, cx, |e, window, cx| e.name.update(cx, |i, cx| i.focus_all(window, cx))))
            .needs(film, NO_CLIP),
    );
    r.command(
        command("export.check", "Check the film", "Export", "circle-check", |window, cx| {
            with(window, cx, |e, _, cx| {
                e.checks.stale = true;
                cx.notify();
            })
        })
        .needs(film, NO_CLIP),
    );
    r.command(command("export.as_written", "As it will be written", "Export", "eye", |_, cx| written::turn(cx)).needs(film, NO_CLIP).checked(written::is_on));
    r.time_switch(TimeSwitch { tool: Some("export"), command: "export.as_written" });
    r.strip_marks(checks::marks);
    asks::export::answer(asks::export::Answers { over_picture: written::over_picture });
}

/// "the whole film, 5:02".
fn about(cx: &App) -> SharedString {
    let q = app(cx).read(cx).sequence().clone();
    let span = current(cx).map_or(Span::Film, |e| e.read(cx).span);
    let parts = plan::parts(&q, span);
    let long = length_name(parts.iter().map(|p| q.settings.rate.seconds(p.1[1] - p.1[0])).sum());
    match span {
        Span::Film => format!("the whole film, {long}"),
        Span::Marked if parts.is_empty() => "the marked part, nothing is marked".into(),
        Span::Marked => format!("the marked part, {long}"),
        Span::Scenes => format!("{}, {long}", count(parts.len(), "scene")),
        Span::Markers => format!("{}, {long}", count(parts.len(), "marker")),
    }
    .into()
}

pub(crate) fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

struct Current(WeakEntity<Export>);

impl Global for Current {}

fn current(cx: &App) -> Option<Entity<Export>> {
    cx.try_global::<Current>().and_then(|c| c.0.upgrade())
}

/// The format is a timeline for another editor. It is written at once and never waits in the queue.
fn timeline_chosen(cx: &App) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some("export") && current(cx).is_some_and(|e| e.read(cx).other)
}

/// Opens the tool and does something with it once it is there.
fn with(window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Export, &mut Window, &mut Context<Export>) + 'static) {
    let open = app(cx).read(cx).frame.tool.as_deref() == Some("export");
    if let Some(e) = current(cx).filter(|_| open) {
        return e.update(cx, |e, cx| run(e, window, cx));
    }
    app(cx).update(cx, |s, cx| s.show_tool("export", cx));
    // The tool is made while the window is drawn.
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            if let Some(e) = current(cx) {
                e.update(cx, |e, cx| run(e, window, cx));
            }
        });
        window.refresh();
    });
    window.refresh();
}

/// The settings under which the choices of the last export and the own presets are kept.
const LAST: &str = "export.last";
const OWN_PRESETS: &str = "export.own";

/// What is remembered from one export to the next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    formats: Vec<Format>,
    span: Span,
    burn: bool,
    caption_files: Vec<String>,
    loudness: Option<f64>,
    replace: bool,
    chapters: bool,
    folder: Option<PathBuf>,
    artist: String,
    copyright: String,
    /// The timeline goes to another editor, and no film is written.
    other: bool,
    target: Target,
    interchange: Option<interchange::Format>,
}

impl Default for Kept {
    fn default() -> Self {
        Kept {
            formats: plan::short("web", &SequenceSettings::default()).into_iter().collect(),
            span: Span::Film,
            burn: true,
            caption_files: vec![],
            loudness: None,
            replace: false,
            chapters: false,
            folder: None,
            artist: String::new(),
            copyright: String::new(),
            other: false,
            target: Target::Any,
            interchange: None,
        }
    }
}

struct TimelineOut {
    target: Target,
    format: interchange::Format,
    /// What the report was made for.
    of: Option<(usize, Target, interchange::Format)>,
    report: Option<Result<interchange::Report, String>>,
}

/// How much of the film is there already from earlier exports.
#[derive(Default)]
struct Ahead {
    /// What was asked. None after the film changed, and then it is asked again.
    of: Option<Vec<ExportRequest>>,
    running: bool,
    found: Option<Parts>,
}

pub struct Export {
    focus: FocusHandle,
    name: Entity<TextInput>,
    /// The name when the caret went into the field, for Esc.
    name_before: String,
    /// Title, artist, copyright and comment, written into the file.
    details: [Entity<TextInput>; 4],
    formats: Vec<Format>,
    /// The format whose settings are shown.
    at: usize,
    /// The timeline goes to another editor.
    other: bool,
    /// The first column shows every format.
    all: bool,
    /// The second column shows the settings that are rarely needed.
    more: bool,
    folder: PathBuf,
    span: Span,
    burn: bool,
    caption_files: Vec<String>,
    loudness: Option<f64>,
    replace: bool,
    chapters: bool,
    linked: bool,
    checks: Checks,
    timeline: TimelineOut,
    scrolls: [Scroller; 3],
    queue: Entity<Queue>,
    ahead: Ahead,
    /// Which files are there already, looked up at most once a second.
    there: RefCell<BTreeMap<PathBuf, (Instant, bool)>>,
    open: bool,
}

const DETAILS: [(&str, &str); 4] = [("title", "Title"), ("artist", "Artist"), ("copyright", "Copyright"), ("comment", "Comment")];

impl Export {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.weak_entity();
        cx.set_global(Current(me));
        let name = cx.new(|cx| TextInput::new("File name", cx));
        let k: Kept = prefs::get(cx).note(LAST).unwrap_or_default();
        let details = [String::new(), k.artist.clone(), k.copyright.clone(), String::new()].map(|text| cx.new(|cx| TextInput::new("", cx).with_text(text)));
        for i in details.iter().chain([&name]) {
            cx.subscribe_in(i, window, |e: &mut Self, i, ev: &InputEvent, window, cx| match ev {
                InputEvent::Changed => {
                    e.keep(cx);
                    cx.notify();
                }
                // Enter keeps the name and gives the keys back to the tool, so that a second Enter exports.
                InputEvent::Submit(_) => window.focus(&e.focus, cx),
                InputEvent::Cancel => {
                    if *i == e.name {
                        let before = e.name_before.clone();
                        i.update(cx, |i, cx| i.set_text(before, cx));
                    }
                    window.focus(&e.focus, cx);
                }
            })
            .detach();
        }
        cx.on_focus(&gpui::Focusable::focus_handle(name.read(cx), cx), window, |e, _, cx| e.name_before = e.name.read(cx).text().to_string()).detach();
        cx.observe_in(&app(cx), window, |e: &mut Self, app, window, cx| {
            // Opened again, by a key or from the menu: Enter and Tab belong to the tool.
            let open = app.read(cx).frame.tool.as_deref() == Some("export");
            if open && !e.open {
                let focus = e.focus.clone();
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
            e.open = open;
            cx.notify();
        })
        .detach();
        cx.subscribe(&app(cx), |e: &mut Self, _, ev: &AppEvent, cx| match ev {
            AppEvent::Opened => {
                e.rename(cx);
                e.checks = Checks { stale: true, frame_seconds: e.checks.frame_seconds, ..Default::default() };
                e.ahead = Ahead::default();
                checks::mark(None, cx);
                cx.notify();
            }
            AppEvent::Changed { .. } | AppEvent::Media(_) => {
                e.checks.stale = true;
                e.ahead.of = None;
                cx.notify();
            }
            AppEvent::Export(job) => {
                e.there.borrow_mut().clear();
                if job.state.is_over() {
                    e.ahead.of = None;
                }
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let formats = if k.formats.is_empty() { Kept::default().formats } else { k.formats };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut e = Self {
            focus,
            open: true,
            name,
            name_before: String::new(),
            details,
            at: 0,
            formats,
            other: k.other,
            all: false,
            more: false,
            folder: k.folder.filter(|f| f.is_dir()).unwrap_or_else(|| home_for_films(cx)),
            span: k.span,
            burn: k.burn,
            caption_files: k.caption_files,
            loudness: k.loudness,
            replace: k.replace,
            chapters: k.chapters,
            linked: true,
            checks: Checks { stale: true, ..Default::default() },
            timeline: TimelineOut { target: k.target, format: k.interchange.filter(|f| k.target.formats().contains(f)).unwrap_or(k.target.formats()[0]), of: None, report: None },
            scrolls: std::array::from_fn(|_| Scroller::new()),
            queue: cx.new(Queue::new),
            ahead: Ahead::default(),
            there: RefCell::default(),
        };
        e.rename(cx);
        e
    }

    /// Takes the name of the project for the file.
    fn rename(&mut self, cx: &mut Context<Self>) {
        let p = app(cx).read(cx).project.clone();
        let mut name = p.name.clone();
        // A title is a sequence too, but not one that somebody would export.
        if p.sequences.iter().filter(|s| !s.title).count() > 1 {
            name = format!("{name} {}", p.active().name);
        }
        for f in &mut self.formats {
            plan::settle(f, &p.active().settings);
        }
        self.name.update(cx, |i, cx| i.set_text(plan::clean(&name), cx));
    }

    fn keep(&self, cx: &mut Context<Self>) {
        let text = |i: usize| self.details[i].read(cx).text().to_string();
        let k = Kept {
            formats: self.formats.clone(),
            span: self.span,
            burn: self.burn,
            caption_files: self.caption_files.clone(),
            loudness: self.loudness,
            replace: self.replace,
            chapters: self.chapters,
            folder: Some(self.folder.clone()),
            artist: text(1),
            copyright: text(2),
            other: self.other,
            target: self.timeline.target,
            interchange: Some(self.timeline.format),
        };
        prefs::set(cx, |p| p.remember(LAST, k));
    }

    /// Changes a choice of the page and remembers it.
    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Self)) {
        f(self);
        self.at = self.at.min(self.formats.len().saturating_sub(1));
        self.keep(cx);
        cx.notify();
    }

    fn plan(&self, cx: &App) -> Plan {
        Plan {
            folder: self.folder.clone(),
            name: self.name.read(cx).text().to_string(),
            span: self.span,
            burn: self.burn,
            caption_files: self.caption_files.clone(),
            loudness: self.loudness,
            replace: self.replace,
            metadata: DETAILS.iter().zip(&self.details).map(|(d, i)| (d.0.to_string(), i.read(cx).text().to_string())).collect(),
            chapters: self.chapters,
        }
    }

    fn exists(&self, path: &Path) -> bool {
        let mut there = self.there.borrow_mut();
        match there.get(path) {
            Some((at, yes)) if at.elapsed() < Duration::from_secs(1) => *yes,
            _ => {
                let yes = path.exists();
                there.insert(path.into(), (Instant::now(), yes));
                yes
            }
        }
    }

    /// Starts the export, or adds it to the end of the queue.
    fn export(&mut self, now: bool, cx: &mut Context<Self>) {
        if self.other {
            return if now { self.write_timeline(cx) } else { toast(Tone::Info, other::NO_QUEUE, cx) };
        }
        let q: Arc<Sequence> = app(cx).read(cx).project.sequence(app(cx).read(cx).project.active_sequence).cloned().expect("the open sequence");
        let plan = self.plan(cx);
        if let Some(why) = trouble(&plan, &self.formats, &q) {
            return toast(Tone::Warn, why, cx);
        }
        self.there.borrow_mut().clear();
        let l = line(cx);
        let names = promised(cx);
        let list = requests(&plan, &self.formats, &q, &|p| names.iter().any(|n| n == p) || self.exists(p));
        let mut bad = None;
        l.update(cx, |l, cx| {
            for r in list {
                if let Err(e) = if now { l.start(r, cx) } else { l.add(r, cx) } {
                    bad.get_or_insert(e);
                }
            }
        });
        if let Some(e) = bad {
            return toast(Tone::Bad, plain(&e), cx);
        }
        cx.notify();
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        files::pick(Want::folder("Choose where the film goes"), window, cx, move |paths, _, cx| {
            if let Some(p) = paths.into_iter().next() {
                me.update(cx, |e, cx| e.change(cx, |e| e.folder = p));
            }
        });
    }

    fn own(cx: &App) -> Vec<Format> {
        prefs::get(cx).note(OWN_PRESETS).unwrap_or_default()
    }

    fn save_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.formats.get(self.at).cloned() else { return };
        let me = cx.entity();
        let now = f.name.clone();
        forms::ask("Save a preset", "Name", &now, "Save", window, cx, move |name, _, cx| {
            let own = Format { id: format!("own:{name}"), name, ..f.clone() };
            let mut all = Self::own(cx);
            all.retain(|o| o.id != own.id);
            all.push(own.clone());
            prefs::set(cx, |p| p.remember(OWN_PRESETS, all));
            me.update(cx, |e, cx| {
                e.change(cx, |e| {
                    let at = e.at;
                    e.formats[at] = own;
                });
            });
        });
    }

    fn remove_preset(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut all = Self::own(cx);
        all.retain(|o| o.id != id);
        prefs::set(cx, |p| p.remember(OWN_PRESETS, all));
        cx.notify();
    }

    /// Takes a preset. With `more` it joins the ones that are chosen, or leaves them.
    fn take(&mut self, f: Format, more: bool, cx: &mut Context<Self>) {
        let more = more && !self.other;
        self.other = false;
        self.change(cx, |e| match e.formats.iter().position(|x| x.id == f.id) {
            Some(i) if more && e.formats.len() > 1 => {
                e.formats.remove(i);
                e.at = e.at.min(e.formats.len() - 1);
            }
            Some(i) if e.formats.len() == 1 || more => e.at = i,
            _ if more => {
                e.formats.push(f);
                e.at = e.formats.len() - 1;
            }
            _ => (e.formats, e.at) = (vec![f], 0),
        });
    }

    fn learnt(f: &Format, cx: &App) -> Option<Learnt> {
        prefs::get(cx).note::<BTreeMap<String, Learnt>>(LEARNT)?.get(&plan::lesson(&f.settings)).copied()
    }

    /// Counts the parts that this export would find, away from the window. Runs from `render`, so only while the page is shown.
    fn look_ahead(&mut self, q: &Sequence, cx: &mut Context<Self>) {
        if self.ahead.running {
            return;
        }
        // The file, what is written into it and the captions beside it change no picture.
        let mut plan = Plan { metadata: vec![], chapters: false, caption_files: vec![], loudness: None, replace: true, ..self.plan(cx) };
        plan.name = "Film".into();
        let list = requests(&plan, &self.formats, q, &|_| false);
        if self.ahead.of.as_ref() == Some(&list) {
            return;
        }
        self.ahead.of = Some(list.clone());
        self.ahead.running = true;
        let state = app(cx);
        let (session, project) = (state.read(cx).session.clone(), state.read(cx).project.clone());
        cx.spawn(async move |me, cx| {
            // Several changes in a row are looked at once.
            cx.background_executor().timer(Duration::from_millis(400)).await;
            let found = cx.background_executor().spawn(async move { together(list.iter().map(|r| session.parts_ahead(&project, r))) }).await;
            me.update(cx, |e, cx| {
                e.ahead.running = false;
                e.ahead.found = found;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Looks through the film away from the window. Runs from `render`, so only while the page is shown.
    fn check(&mut self, cx: &mut Context<Self>) {
        self.checks.stale = false;
        self.checks.running = true;
        let state = app(cx);
        let (session, project) = (state.read(cx).session.clone(), state.read(cx).project.clone());
        let id = project.active_sequence;
        let measure = self.checks.frame_seconds.is_none() && at_rest(&session);
        cx.spawn(async move |me, cx| {
            // Several changes in a row are looked at once.
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let found = cx
                .background_executor()
                .spawn(async move {
                    let q = project.sequence(id).cloned();
                    let issues = check_film(&project, id, session.toolbox()).map(|mut v| {
                        v.extend(q.iter().flat_map(|q| plan::captions_outside(q)));
                        v.sort_by_key(|i| (!i.serious, i.frame));
                        v
                    });
                    let n = q.map_or(0, |q| q.duration());
                    let speed = (measure && n > 0).then(|| {
                        let options = Options { scale: 1., draft: false, transparent: false, sdr_preview: false };
                        // Parts of a film differ much, so it is measured at four places. The first frame at each also
                        // opens the files, so it does not count.
                        let mut took = 0.;
                        for at in (1..=4).map(|i| n * i / 5) {
                            session.render_frame(id, at, options);
                            let began = Instant::now();
                            session.render_frame(id, (at + 1).min(n - 1), options);
                            took += began.elapsed().as_secs_f64();
                        }
                        took / 4.
                    });
                    (issues, speed)
                })
                .await;
            me.update(cx, |e, cx| {
                e.checks.running = false;
                e.checks.done = Some(Instant::now());
                e.checks.next = [0; checks::KINDS];
                match found.0 {
                    Ok(v) => e.checks.set(v),
                    Err(x) => {
                        e.checks.set(vec![]);
                        e.checks.error = Some(x.to_string());
                    },
                }
                e.checks.frame_seconds = found.1.or(e.checks.frame_seconds);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The parts of all files of one export. Nothing when one of them is written in one piece, because then no count is true.
fn together(all: impl Iterator<Item = Parts>) -> Option<Parts> {
    let mut sum = Parts::default();
    for p in all {
        if p.whole.is_some() {
            return None;
        }
        (sum.all, sum.kept) = (sum.all + p.all, sum.kept + p.kept);
    }
    Some(sum).filter(|p| p.kept > 0)
}

/// Where films go until the user picks a folder.
fn home_for_films(cx: &App) -> PathBuf {
    let own = app(cx).read(cx).path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
    let home = std::env::home_dir().unwrap_or_default();
    let mut all = own.into_iter().chain(["Videos", "Movies"].map(|n| home.join(n)));
    all.find(|p| p.is_dir()).unwrap_or(home)
}
