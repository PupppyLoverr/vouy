//! The agents in the window: what is asked, who does it, and what comes of it in the document.

mod bar;
mod chat;
mod designs;
mod files;
mod hands;
mod markdown;
mod marks;
mod models;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(not(test))]
use futures::StreamExt;
use gpui::{Bounds, Context, Entity, Focusable, Image, Pixels, ScrollHandle, Window};
use vouy_design_agents::chats::{self, Chat, Entry, Item, Store};
use vouy_design_agents::{Agent, AgentId, Agents, End, Model, Note, Order, RunId, Saved, acp_registry};
use vouy_design_core::doc::{Document, NodeId};
use vouy_design_core::file::EXTENSION;
use vouy_design_core::prefs::Prefs;
use vouy_design_core::{adopt, paths, tools};

use crate::canvas::Gesture;
use crate::commands::AiCmd;
use crate::overlays::menus::Menu;
use crate::panels::right::{Key, RightTab};
use crate::workspace::{Workspace, blank};

pub use bar::Place;
pub use chat::ChatView;
pub use hands::Hand;
pub use models::Page;

/// The most lines the field shows at once.
pub const ROWS: usize = 6;
pub const DEFAULT_TEAM: usize = 4;
/// Notes that came together are drawn together, at most once in a frame.
#[cfg(not(test))]
const BREATH: Duration = Duration::from_millis(16);
const RETRY: Duration = Duration::from_millis(60);
#[cfg(not(test))]
const MAX_AT_ONCE: usize = 500;
const MAX_FILES: usize = 20;
const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_SELECTION: usize = 60;

pub enum Load<T> {
    Wait,
    Here(T),
    Failed(String),
}

/// A request that is worked on.
pub struct Run {
    pub id: RunId,
    pub chat: String,
    pub agent: AgentId,
    /// What the design is called for the agents.
    path: PathBuf,
    pub began: Instant,
    /// The design before the first change and with every change of the agents, but none of the person.
    states: Option<Box<[Document; 2]>>,
    /// The members that work now. The first agent is 0.
    pub team: Vec<usize>,
    /// Messages for the time after this request.
    pub next: Vec<(String, Vec<PathBuf>)>,
    pub stopping: bool,
}

pub struct Ai {
    /// The bar stands over the canvas.
    pub open: bool,
    /// The chat stands at the side. It is never both.
    pub beside: bool,
    pub folded: bool,
    /// What the chats that show are filed under. Empty until the bar opens.
    design: String,
    /// The chat that shows, and those that agents work on.
    chats: Vec<Chat>,
    now: String,
    pub runs: Vec<Run>,
    pub hands: Vec<Hand>,
    pub follow: Option<(RunId, usize)>,
    /// The page was empty, so the view goes with what is drawn until the person moves it.
    framing: bool,
    /// The person moved the view since the agents began, so new screens do not move it.
    moved: bool,
    agents: Option<Agents>,
    catalog: Option<Vec<Agent>>,
    models: HashMap<AgentId, Load<Vec<Model>>>,
    registry: Option<Load<Vec<acp_registry::Entry>>>,
    installing: BTreeSet<String>,
    page: Page,
    files: Vec<PathBuf>,
    shots: files::Shots,
    /// A selection that was taken out of the next request. It counts until something else is selected.
    left_out: Vec<NodeId>,
    /// The agents were looked for, and a request waits until they are found.
    looked: bool,
    eager: bool,
    made: chat::Made,
    view: Option<Entity<ChatView>>,
    scroll: ScrollHandle,
    scrolls: HashMap<&'static str, ScrollHandle>,
    /// The bar as it was drawn last.
    bar: Bounds<Pixels>,
    tall: f32,
    /// Notes that wait until the person lets go of the mouse.
    held: Vec<Note>,
    icons: HashMap<AgentId, Arc<Image>>,
    /// Rows of the chat that were opened.
    shown: HashSet<usize>,
    /// How many items at the end of the chat are drawn.
    depth: usize,
    naming: bool,
    past: Vec<Entry>,
    designs: Vec<PathBuf>,
    /// The program that connects agents, for tests.
    #[cfg(test)]
    pub program: Option<PathBuf>,
    #[cfg(test)]
    pub notes: Option<futures::channel::mpsc::UnboundedReceiver<Note>>,
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            open: false,
            beside: false,
            folded: true,
            design: String::new(),
            chats: Vec::new(),
            now: String::new(),
            runs: Vec::new(),
            hands: Vec::new(),
            follow: None,
            framing: false,
            moved: false,
            agents: None,
            catalog: None,
            models: HashMap::new(),
            registry: None,
            installing: BTreeSet::new(),
            page: Page::Small,
            files: Vec::new(),
            shots: Default::default(),
            left_out: Vec::new(),
            looked: false,
            eager: false,
            made: Default::default(),
            view: None,
            scroll: ScrollHandle::new(),
            scrolls: HashMap::new(),
            bar: Bounds::default(),
            tall: 0.,
            held: Vec::new(),
            icons: HashMap::new(),
            shown: HashSet::new(),
            depth: chat::DEPTH,
            naming: false,
            past: Vec::new(),
            designs: Vec::new(),
            #[cfg(test)]
            program: None,
            #[cfg(test)]
            notes: None,
        }
    }
}

impl Drop for Ai {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Ai {
    pub fn chat(&self) -> Option<&Chat> {
        self.chats.iter().find(|c| c.id == self.now)
    }

    pub fn chat_mut(&mut self) -> Option<&mut Chat> {
        let now = &self.now;
        self.chats.iter_mut().find(|c| c.id == *now)
    }

    fn chat_of(&mut self, run: RunId) -> Option<&mut Chat> {
        let id = &self.runs.iter().find(|r| r.id == run)?.chat;
        self.chats.iter_mut().find(|c| c.id == *id)
    }

    /// The request of the chat that shows.
    pub fn run(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.chat == self.now)
    }

    fn agent(&self) -> Option<AgentId> {
        AgentId::from_slug(&self.chat()?.agent)
    }

    pub fn known(&self, id: AgentId) -> Option<&Agent> {
        self.catalog.as_ref()?.iter().find(|a| a.id == id)
    }

    fn stop_all(&mut self) {
        for run in &mut self.runs {
            run.stopping = true;
            if let Some(agents) = &self.agents {
                agents.stop(run.id);
            }
        }
    }
}

fn home() -> PathBuf {
    paths::data_dir().join("ai")
}

fn store() -> Store {
    Store::new(&home())
}

impl Workspace {
    pub fn can_ai(&self, cmd: AiCmd) -> bool {
        match cmd {
            AiCmd::Bar => !self.preview,
            AiCmd::Side | AiCmd::New => !self.preview && !self.home,
            AiCmd::Stop => !self.ai.runs.is_empty(),
            AiCmd::Undo => self.last_undo().is_some(),
        }
    }

    pub fn run_ai(&mut self, cmd: AiCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            AiCmd::Bar => {
                let writing = self.fields.get(&Key::AiText).is_some_and(|(f, _)| f.focus_handle(cx).is_focused(window));
                let there = self.ai.open || self.chat_beside();
                if there && writing { self.ai_close(window, cx) } else { self.ai_open(window, cx) }
            }
            AiCmd::Side => {
                if self.ai.beside {
                    self.ai_over(window, cx);
                } else {
                    self.ai_aside(window, cx);
                }
            }
            AiCmd::New => {
                self.ai_open(window, cx);
                self.ai_new(window, cx);
            }
            AiCmd::Stop => {
                self.ai.stop_all();
                self.hint("The agents stop. What they have drawn stays.", cx);
            }
            AiCmd::Undo => {
                if let Some(run) = self.last_undo() {
                    self.ai_undo(run, cx);
                }
            }
        }
    }

    /// Shows the agents where they were last: over the canvas or at its side.
    pub fn ai_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.home {
            self.ai_show_up(cx);
        }
        self.ai_write(window, cx);
    }

    fn ai_show_up(&mut self, cx: &mut Context<Self>) {
        if self.precise.points.is_some() {
            // The bar of the points has this place.
            self.settle_points();
            self.precise.points = None;
        }
        let new = !self.ai.open && !self.ai.beside;
        self.ai.beside = self.prefs.ai.side;
        self.ai.open = !self.prefs.ai.side;
        if new {
            self.ai.looked = false;
            self.ai_look(cx);
        }
        self.ai_meet();
        if self.ai.beside {
            self.right_tab = RightTab::Chat;
            self.show_panel(false, true, cx);
        }
        cx.notify();
    }

    /// Puts the keyboard into the box.
    pub fn ai_write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.ai_field(window, cx);
        window.focus(&field.focus_handle(cx), cx);
        cx.notify();
    }

    /// Looks for the agents on this computer, once until the bar is opened again.
    pub fn ai_look(&mut self, cx: &mut Context<Self>) {
        // Tests bring their own agents.
        if !cfg!(test) && !std::mem::replace(&mut self.ai.looked, true) {
            self.agents(cx).look();
        }
    }

    /// Moves the chat to the side of the canvas.
    pub fn ai_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_move(true, window, cx);
    }

    /// Moves the chat over the canvas.
    pub fn ai_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.right_tab = RightTab::Design;
        self.ai_move(false, window, cx);
        self.ai.folded = self.ai.chat().is_none_or(Chat::is_empty);
    }

    fn ai_move(&mut self, side: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let before = self.free();
        if self.prefs.ai.side != side {
            self.prefs.ai.side = side;
            self.save_ai(cx);
        }
        self.ai_open(window, cx);
        self.keep_shown(before, cx);
        self.ai.scroll.scroll_to_bottom();
    }

    pub fn ai_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai.open = false;
        if std::mem::take(&mut self.ai.beside) && self.right_tab == RightTab::Chat {
            self.right_tab = RightTab::Design;
        }
        self.menu = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// One step back: from the open chat to the bar, and from the bar to the tools. A chat at the side stays.
    pub fn ai_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.home || self.ai.beside {
            window.focus(&self.focus, cx);
            cx.notify();
        } else if self.shows_chat() {
            self.ai.folded = true;
            cx.notify();
        } else {
            self.ai_close(window, cx);
        }
    }

    pub(super) fn ai_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<crate::ui::field::Field> {
        let text = if self.home {
            "Describe a design, or paste a picture"
        } else if self.ai.run().is_some() {
            "Add or change something"
        } else if self.ai.chat().is_some_and(|c| !c.is_empty()) {
            "Ask for a change"
        } else {
            "Ask for a design or a change"
        };
        self.draft(Key::AiText, text, window, cx)
    }

    // Chats

    /// What chats about this design are filed under.
    fn design_key(&self) -> String {
        self.file.path.as_ref().map_or_else(|| self.file.key.clone(), |p| p.display().to_string())
    }

    /// Finds the chats of the design that is open now.
    pub fn ai_meet(&mut self) {
        let key = self.design_key();
        if self.ai.design == key && self.ai.chat().is_some() {
            return;
        }
        self.ai.design = key;
        self.ai.past = store().list(&self.ai.design);
        let last = self.ai.past.first().and_then(|e| store().load(&e.id));
        self.ai_show(last);
        self.ai.folded = true;
    }

    /// Shows a chat, or a new one.
    fn ai_show(&mut self, chat: Option<Chat>) {
        let busy: HashSet<String> = self.ai.runs.iter().map(|r| r.chat.clone()).collect();
        self.ai.chats.retain(|c| busy.contains(&c.id));
        let chat = chat.unwrap_or_else(|| {
            let mut chat = Chat::new(self.ai.design.clone());
            let last = &self.prefs.ai;
            chat.agent.clone_from(&last.agent);
            chat.model.clone_from(&last.model);
            chat.level = models::level_of(last.level.as_deref());
            chat.options = last.options.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect();
            chat
        });
        self.ai.now.clone_from(&chat.id);
        if !busy.contains(&chat.id) {
            self.ai.chats.push(chat);
        }
        self.find_agent();
        self.ai.shown.clear();
        self.ai.depth = chat::DEPTH;
        self.ai.naming = false;
        self.ai.scroll.scroll_to_bottom();
    }

    pub fn ai_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(last) = self.ai.chat().filter(|c| !c.is_empty()).cloned() {
            self.ai_show(None);
            // It goes on with the agent that shows in the bar.
            if let Some(chat) = self.ai.chat_mut() {
                (chat.agent, chat.model, chat.level, chat.options) = (last.agent, last.model, last.level, last.options);
            }
            self.ai.folded = true;
        }
        self.ai_write(window, cx);
    }

    fn ai_pick(&mut self, id: &str, cx: &mut Context<Self>) {
        self.menu = None;
        let here = self.ai.chats.iter().find(|c| c.id == id).cloned();
        match here.or_else(|| store().load(id)) {
            Some(chat) => {
                self.ai_show(Some(chat));
                self.ai.folded = false;
            }
            None => self.say("This chat can no longer be read.", true, cx),
        }
        cx.notify();
    }

    fn ai_forget_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.ai.runs.iter().any(|r| r.chat == id) {
            self.hint("Agents work on this chat. Stop them first.", cx);
            return;
        }
        store().remove(id);
        let _ = std::fs::remove_dir_all(home().join("files").join(id));
        self.ai.past.retain(|e| e.id != id);
        if self.ai.now == id {
            self.ai.chats.retain(|c| c.id != id);
            self.ai_show(None);
            self.ai.folded = true;
        }
        cx.notify();
    }

    pub fn ai_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.draft_text(Key::AiTitle, cx);
        if !title.trim().is_empty()
            && let Some(chat) = self.ai.chat_mut()
        {
            chat.name(title.trim());
            let id = chat.id.clone();
            self.keep_chat(&id, cx);
        }
        self.ai_name_left(window, cx);
    }

    pub fn ai_name_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ai.naming = false;
        self.ai_write(window, cx);
    }

    fn keep_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.ai.chats.iter().find(|c| c.id == id).filter(|c| !c.is_empty()) else { return };
        if let Err(e) = store().save(chat) {
            self.say(format!("The chat could not be kept. {e}"), true, cx);
        }
    }

    /// Another document takes this window.
    pub fn ai_left(&mut self) {
        self.ai.stop_all();
        for run in std::mem::take(&mut self.ai.runs) {
            if let Some(chat) = self.ai.chats.iter_mut().find(|c| c.id == run.chat) {
                chat.end(run.id, &End::Stopped, run.began.elapsed().as_secs(), false, Vec::new());
                let _ = store().save(chat);
            }
        }
        self.ai.held.clear();
        self.ai.hands.clear();
        self.ai.chats.clear();
        self.ai.design.clear();
        (self.ai.follow, self.ai.framing) = (None, false);
    }

    /// The design got a file, or another one. Its chats go with it.
    pub fn ai_moved(&mut self, to: &Path) {
        let (from, to) = (self.design_key(), to.display().to_string());
        if from == to {
            return;
        }
        store().moved(&from, &to);
        if self.ai.design == from {
            self.ai.design.clone_from(&to);
            for chat in &mut self.ai.chats {
                chat.design.clone_from(&to);
            }
        }
    }

    // Agents

    pub fn agents(&mut self, cx: &mut Context<Self>) -> Agents {
        if let Some(agents) = &self.ai.agents {
            return agents.clone();
        }
        let program = std::env::current_exe().unwrap_or_default();
        #[cfg(test)]
        let program = self.ai.program.clone().unwrap_or(program);
        let (agents, notes) = Agents::new(home(), program, Vec::new());
        self.ai.agents = Some(agents.clone());
        // Windows of tests may not be woken from another thread, so they look for notes themselves.
        #[cfg(test)]
        {
            self.ai.notes = Some(notes);
            let _ = cx;
        }
        #[cfg(not(test))]
        Self::hear_agents(notes, cx);
        agents
    }

    #[cfg(not(test))]
    fn hear_agents(mut notes: futures::channel::mpsc::UnboundedReceiver<Note>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(note) = notes.next().await {
                let mut all = vec![note];
                while all.len() < MAX_AT_ONCE
                    && let Some(Some(note)) = futures::FutureExt::now_or_never(notes.next())
                {
                    all.push(note);
                }
                let heard = this.update(cx, |this, cx| {
                    for note in all {
                        this.ai_note(note, cx);
                    }
                });
                if heard.is_err() {
                    return;
                }
                cx.background_executor().timer(BREATH).await;
            }
        })
        .detach();
    }

    pub fn ai_note(&mut self, note: Note, cx: &mut Context<Self>) {
        let of_design = matches!(note, Note::Open { .. } | Note::Save { .. });
        if of_design && (!self.ai.held.is_empty() || self.in_hand()) {
            self.hold(note, cx);
            return;
        }
        let stuck = self.at_end();
        match note {
            Note::Open { path, reply } => {
                let _ = reply.send(self.is_design(&path).then(|| {
                    self.store_text(cx);
                    (self.ed.doc.clone(), self.ed.rev())
                }));
            }
            Note::Save { run, path, base, doc, reply, .. } => {
                let done = self.take_work(run, &path, &base, *doc, cx);
                let _ = reply.send(done);
            }
            Note::Point { run, member, path, ids, text } => {
                if self.is_design(&path) {
                    self.point_hand(run, member, ids, text, cx);
                }
                return;
            }
            Note::Said { run, member, what } => {
                let Some(agent) = self.ai.runs.iter().find(|r| r.id == run).map(|r| r.agent) else { return };
                if let Some(chat) = self.ai.chat_of(run) {
                    chat.hear(agent.as_str(), member, what);
                }
                self.chat_changed(stuck, cx);
                return;
            }
            Note::Title { run, title } => {
                if let Some(chat) = self.ai.chat_of(run).filter(|c| !c.named) {
                    chat.name(&title);
                    let id = chat.id.clone();
                    self.keep_chat(&id, cx);
                }
            }
            Note::Joined { run, member, task } => {
                if let Some(r) = self.ai.runs.iter_mut().find(|r| r.id == run) {
                    r.team.push(member);
                }
                if let Some(chat) = self.ai.chat_of(run) {
                    chat.joined(member, task);
                }
            }
            Note::Left { run, member, failed } => {
                if let Some(r) = self.ai.runs.iter_mut().find(|r| r.id == run) {
                    r.team.retain(|m| *m != member);
                }
                self.drop_hand(run, member, cx);
                if let Some(chat) = self.ai.chat_of(run) {
                    chat.left(member, failed);
                }
            }
            Note::Ended { run, end } => self.ai_ended(run, end, cx),
            Note::Catalog(all) => self.met(all, cx),
            Note::Models { agent, models } => self.models_came(agent, models),
            Note::Installed { agent, problem } => {
                self.ai.installing.remove(&agent);
                match problem {
                    Some(why) => self.say(format!("It was not installed. {why}"), true, cx),
                    None => self.say("The agent is installed. Sign in to it once before you use it.", false, cx),
                }
                self.agents(cx).look();
            }
            Note::Registry(list) => self.ai.registry = Some(list.map_or_else(Load::Failed, Load::Here)),
        }
        self.chat_changed(stuck, cx);
        cx.notify();
    }

    /// The person is in the middle of a change, which must not be pulled away.
    fn in_hand(&self) -> bool {
        let still = matches!(self.gesture, None | Some(Gesture::Pan(_) | Gesture::Marquee { .. } | Gesture::Show(_)));
        !still || self.pull.is_some() || (self.ed.is_live() && self.text.is_none())
    }

    fn hold(&mut self, note: Note, cx: &mut Context<Self>) {
        self.ai.held.push(note);
        if self.ai.held.len() > 1 {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RETRY).await;
                let left = this.update(cx, |this, cx| {
                    if !this.in_hand() {
                        for note in std::mem::take(&mut this.ai.held) {
                            this.ai_note(note, cx);
                        }
                    }
                    !this.ai.held.is_empty()
                });
                if !left.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn is_design(&self, path: &Path) -> bool {
        self.ai.runs.iter().any(|r| r.path == path)
    }

    /// Puts an open text into the document, but leaves it open.
    fn store_text(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = &mut self.text {
            let stored = text.store(&mut self.ed);
            self.check(stored, cx);
        }
    }

    /// Puts the work of an agent into the open document. What the person changed meanwhile stays.
    fn take_work(&mut self, run: RunId, path: &Path, base: &Document, doc: Document, cx: &mut Context<Self>) -> Result<Saved, String> {
        if !self.is_design(path) || !self.ai.runs.iter().any(|r| r.id == run && !r.stopping) {
            return Err("This request has ended.".into());
        }
        self.store_text(cx);
        let page = self.ed.page();
        let empty = self.ed.page_node().children.is_empty();
        let before = self.ed.doc.clone();
        let merged = adopt::merge(base, &before, &doc, &BTreeSet::new())?;
        self.ed.take_help(merged.doc, run).map_err(|e| e.to_string())?;
        let Some(r) = self.ai.runs.iter_mut().find(|r| r.id == run) else { return Err("This request has ended.".into()) };
        match &mut r.states {
            Some(states) => states[1] = adopt::merge(base, &states[1], &doc, &BTreeSet::new())?.doc,
            None => r.states = Some(Box::new([before, self.ed.doc.clone()])),
        }
        if self.text.as_ref().is_some_and(|t| self.ed.doc.get(t.id()).is_none()) {
            self.text = None;
        }
        self.after_help(page);
        self.ai.framing |= empty;
        if self.ai.framing {
            self.fly_to(self.ed.page_bounds(), cx);
        } else if self.ai.follow.is_none() && !self.ai.moved && self.text.is_none() {
            self.show_new_screens(run, cx);
        }
        cx.notify();
        Ok(Saved { state: self.ed.rev(), kept: merged.conflicts.into_iter().map(|c| c.name).collect() })
    }

    /// The person moves the view, so it no longer goes by itself.
    pub fn ai_let_go(&mut self) {
        (self.ai.framing, self.ai.follow, self.ai.moved) = (false, None, true);
    }

    fn ai_ended(&mut self, id: RunId, end: End, cx: &mut Context<Self>) {
        let Some(at) = self.ai.runs.iter().position(|r| r.id == id) else { return };
        let mut run = self.ai.runs.remove(at);
        for hand in self.ai.hands.iter().filter(|h| h.run == id).map(|h| h.member).collect::<Vec<_>>() {
            self.drop_hand(id, hand, cx);
        }
        self.ai.framing = false;
        let changed =
            run.states.as_ref().is_some_and(|s| !adopt::changes(&s[0], &s[1]).is_empty() || s[0].variables != s[1].variables || s[0].styles != s[1].styles);
        let made = run.states.as_ref().map(|s| made_of(&s[0], &s[1])).unwrap_or_default();
        let mut kept = Ok(());
        if let Some(chat) = self.ai.chats.iter_mut().find(|c| c.id == run.chat) {
            // The steps that were open while they went on fold away.
            if chat.id == self.ai.now {
                let turn = chat.items.iter().rposition(|i| matches!(i, Item::End { .. })).map_or(0, |i| i + 1);
                self.ai.shown.remove(&turn);
            }
            chat.end(id, &end, run.began.elapsed().as_secs(), changed, made);
            if let Some(states) = run.states.take().filter(|_| changed) {
                kept = store().keep(chat, id, &states[0], &states[1]);
            }
        }
        if let Err(e) = kept {
            self.say(format!("This request cannot be undone from the chat. {e}"), true, cx);
        }
        self.keep_chat(&run.chat, cx);
        self.ai.past = store().list(&self.ai.design);
        let mut waiting = std::mem::take(&mut run.next);
        match &end {
            End::Done if !waiting.is_empty() => {
                let (text, files) = waiting.remove(0);
                self.ai_begin(&run.chat, &text, files, cx);
                if let Some(new) = self.ai.runs.iter_mut().find(|r| r.chat == run.chat) {
                    new.next = waiting;
                }
            }
            _ => {
                // What was not worked on goes back to where it was typed.
                if !waiting.is_empty()
                    && run.chat == self.ai.now
                    && let Some((field, _)) = self.fields.get(&Key::AiText)
                    && field.read(cx).text().is_empty()
                {
                    let (texts, files): (Vec<_>, Vec<_>) = waiting.into_iter().unzip();
                    field.clone().update(cx, |f, cx| f.sync(&texts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n"), cx));
                    self.ai.files.extend(files.into_iter().flatten());
                }
                let hidden = !(self.shows_chat() || self.chat_beside()) || run.chat != self.ai.now;
                if hidden {
                    match &end {
                        End::Done => self.say("The agents are done.", false, cx),
                        End::Failed(why) => self.say(why.clone(), true, cx),
                        End::Stopped => {}
                    }
                }
            }
        }
        if !busy_chat(&self.ai, &run.chat) && run.chat != self.ai.now {
            self.ai.chats.retain(|c| c.id != run.chat);
        }
        cx.notify();
    }

    // Asking

    pub fn ai_send(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(&Key::AiText).map(|f| f.0.clone()) else { return };
        let text = field.read(cx).text().trim().to_string();
        if text.is_empty() && self.ai.files.is_empty() {
            return;
        }
        // What waits goes first.
        let working = self.ai.run().map(|r| (r.id, r.agent, r.stopping || !r.next.is_empty()));
        if working.is_none() && !self.agent_ready(cx) {
            return;
        }
        if let Err(e) = self.design_place() {
            return self.say(e, true, cx);
        }
        if self.home {
            // The request is the start of a new design.
            self.begin(blank(cx));
            self.ai_show_up(cx);
        }
        let files = std::mem::take(&mut self.ai.files);
        field.update(cx, |f, cx| f.sync("", cx));
        self.ai.folded = false;
        match working {
            Some((run, agent, false)) if files.is_empty() && self.agents(cx).tell(run, agent, &text) => {
                if let Some(chat) = self.ai.chat_mut() {
                    chat.ask(&text, Vec::new());
                }
            }
            Some((run, ..)) => {
                if let Some(r) = self.ai.runs.iter_mut().find(|r| r.id == run) {
                    r.next.push((text, files));
                }
            }
            None => {
                let now = self.ai.now.clone();
                self.ai_begin(&now, &text, files, cx);
            }
        }
        self.chat_changed(true, cx);
        cx.notify();
    }

    /// The layers the next request is about.
    fn ai_selection(&self) -> Vec<NodeId> {
        let picked = self.ed.top_selection();
        if picked == self.ai.left_out { Vec::new() } else { picked }
    }

    fn ai_begin(&mut self, chat: &str, text: &str, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (path, folder) = match self.design_place() {
            Ok(place) => place,
            Err(e) => return self.say(e, true, cx),
        };
        let mut lost = Vec::new();
        let files: Vec<PathBuf> = files
            .into_iter()
            .filter_map(|f| {
                let kept = keep_file(&f, chat, &folder);
                match &kept {
                    Some(to) => self.ai.shots.moved(&f, to),
                    None => lost.push(name_of(&f)),
                }
                kept
            })
            .collect();
        if !lost.is_empty() {
            self.say(format!("{} could not be added.", lost.join(", ")), true, cx);
        }
        let selection: Vec<(u64, String)> =
            self.ai_selection().into_iter().filter_map(|id| Some((id.0, self.ed.doc.get(id)?.name.clone()))).take(MAX_SELECTION).collect();
        let team = self.team();
        let Some(c) = self.ai.chats.iter_mut().find(|c| c.id == chat) else { return };
        let Some(agent) = AgentId::from_slug(&c.agent) else { return };
        c.ask(text, files.iter().map(|f| f.display().to_string()).collect());
        let words = if text.is_empty() { "Look at the added files. If it is not clear what to make from them, ask one short question." } else { text };
        let resume = c.resume(agent.as_str());
        let before = if resume.is_none() { c.recap() } else { None };
        let run = chats::new_run();
        let order = Order {
            run,
            chat: chat.into(),
            agent,
            model: c.model.clone(),
            level: c.level,
            options: c.options.clone(),
            text: before.unwrap_or_default() + words,
            files,
            design: path.clone(),
            folder,
            selection,
            resume,
            team,
        };
        self.ai.moved = false;
        self.ai.runs.push(Run {
            id: run,
            chat: chat.into(),
            agent,
            path,
            began: Instant::now(),
            states: None,
            team: vec![0],
            next: Vec::new(),
            stopping: false,
        });
        self.agents(cx).start(order);
        self.keep_chat(chat, cx);
    }

    pub fn ai_stop(&mut self, run: RunId, member: usize, cx: &mut Context<Self>) {
        self.menu = None;
        if member == 0
            && let Some(r) = self.ai.runs.iter_mut().find(|r| r.id == run)
        {
            r.stopping = true;
        }
        self.agents(cx).stop_member(run, member);
        cx.notify();
    }

    pub fn team(&self) -> usize {
        match self.prefs.ai.team {
            0 => DEFAULT_TEAM,
            n => usize::from(n).min(vouy_design_agents::MAX_TEAM),
        }
    }

    // Undo

    /// The last request of the chat that can be undone.
    fn last_undo(&self) -> Option<RunId> {
        self.ai.chat()?.items.iter().rev().find_map(|i| if let Item::End { run, undo: chats::Undo::Can, .. } = i { Some(*run) } else { None })
    }

    /// Takes back what a request changed. What the person changed afterwards stays.
    pub fn ai_undo(&mut self, run: RunId, cx: &mut Context<Self>) {
        if !self.ai.runs.is_empty() {
            self.hint("Agents work on this design. Wait for them or stop them first.", cx);
            return;
        }
        let id = self.ai.now.clone();
        let Some([before, after]) = store().kept(&id, run) else {
            return self.say("The state from before this request is no longer there.", true, cx);
        };
        self.settle(cx);
        let page = self.ed.page();
        let merged = match adopt::merge(&after, &self.ed.doc, &before, &BTreeSet::new()) {
            Ok(m) => m,
            Err(e) => return self.say(e, true, cx),
        };
        let done = self.ed.take_help(merged.doc, chats::new_run());
        if self.check(done, cx).is_none() {
            return;
        }
        self.after_help(page);
        store().forget(&id, run);
        if let Some(chat) = self.ai.chat_mut() {
            chat.undone(run);
        }
        self.keep_chat(&id, cx);
        if merged.conflicts.is_empty() {
            self.say("The request is undone.", false, cx);
        } else {
            self.say(format!("The request is undone. {} that you changed since stay as they are.", count(merged.conflicts.len(), "layer")), false, cx);
        }
        cx.notify();
    }

    // Files

    /// The folder that agents may read, and the place of the design in it.
    fn design_place(&self) -> Result<(PathBuf, PathBuf), String> {
        let folder = self.ai_folder();
        let place = |name: &Path| {
            let space = tools::Workspace::new(vec![folder.clone()]).map_err(|e| e.to_string())?;
            space.place(&name.display().to_string(), &[EXTENSION]).map_err(|e| e.to_string())
        };
        if let Some(path) = &self.file.path {
            return Ok((place(path)?, folder));
        }
        let name = vouy_design_core::export::sanitize_file_name(&self.ed.doc.name);
        // The design has no file yet. It gets a name for the agents that no other design has.
        let free = (1..1000).map(|i| if i == 1 { format!("{name}.{EXTENSION}") } else { format!("{name} {i}.{EXTENSION}") });
        let name = free.into_iter().find(|n| !folder.join(n).exists()).ok_or("The folder is full.")?;
        Ok((place(Path::new(&name))?, folder))
    }

    /// The folder of the bar: the chosen one, or the one of the open design.
    pub fn ai_folder(&self) -> PathBuf {
        let chosen = self.prefs.ai.folder.clone().filter(|f| f.is_dir());
        match self.file.path.as_deref().and_then(Path::parent) {
            Some(own) => chosen.filter(|f| own.starts_with(f)).unwrap_or_else(|| own.to_path_buf()),
            None => chosen.or_else(|| self.project.as_ref().map(|p| p.root().to_path_buf())).unwrap_or_else(paths::documents_dir),
        }
    }

    pub fn ai_attach(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let closed: Vec<String> = files.iter().filter(|f| files::is_closed(f)).map(|f| name_of(f)).collect();
        if !closed.is_empty() {
            self.say(format!("Agents see only the name of {}, not what is in it.", closed.join(", ")), true, cx);
        }
        for file in files {
            if std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE) {
                if !self.ai.files.contains(&file) && self.ai.files.len() < MAX_FILES {
                    self.ai.files.push(file);
                }
            } else {
                self.say(format!("{} is not a file of up to 32 MB.", name_of(&file)), true, cx);
            }
        }
        cx.notify();
    }

    pub fn ai_paste(&mut self, picture: Arc<Image>, cx: &mut Context<Self>) {
        let ending = match picture.format {
            gpui::ImageFormat::Jpeg => "jpg",
            gpui::ImageFormat::Webp => "webp",
            gpui::ImageFormat::Gif => "gif",
            gpui::ImageFormat::Svg => "svg",
            gpui::ImageFormat::Png => "png",
            _ => return self.say("This kind of picture cannot be added. Use PNG, JPEG, WebP, GIF or SVG.", true, cx),
        };
        let dir = home().join("files").join(&self.ai.now);
        let path = dir.join(format!("Pasted {}.{ending}", chats::new_run() % 1_000_000));
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &picture.bytes)) {
            Ok(()) => self.ai_attach(vec![path], cx),
            Err(e) => self.say(format!("The picture could not be kept: {e}"), true, cx),
        }
    }

    fn ask_files(&mut self, cx: &mut Context<Self>) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Add".into()) };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let answer = picked.await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(Ok(Some(files))) => this.ai_attach(files, cx),
                Ok(Ok(None)) => {}
                _ => this.say("The system shows no dialog for files. Drop the file on the bar instead.", true, cx),
            });
        })
        .detach();
    }

    /// Saves what the bar remembers, and leaves the other settings as they are on disk.
    pub fn save_ai(&mut self, cx: &mut Context<Self>) {
        let ai = self.prefs.ai.clone();
        let disk = Prefs::load();
        self.merge_library_paths(&disk);
        self.prefs.recent = disk.recent;
        (self.prefs.figma_keys, self.prefs.shortcuts, self.prefs.ai) = (disk.figma_keys, disk.shortcuts, ai);
        self.write_prefs(cx);
    }

    /// Opens a list of the box above or under it.
    fn ai_menu(&mut self, menu: Menu, left: Pixels, cx: &mut Context<Self>) {
        // On the start screen the box stands high, and there is more room under it.
        let under = if menu == Menu::Designs { 42. } else { 8. };
        let top = if self.home { self.ai.bar.bottom() + gpui::px(under) } else { self.ai.bar.top() - gpui::px(8.) };
        let shut = self.shut_menu.take() == Some(menu) || self.menu.is_some_and(|(open, _)| open == menu);
        self.menu = (!shut).then(|| (menu, gpui::point(left, top)));
        self.menu_under = None;
        cx.notify();
    }
}

/// The most frames a request shows as pictures.
const MAX_MADE: usize = 6;

/// The top layers that hold something new or changed, in the order they have on their pages.
fn made_of(before: &Document, after: &Document) -> Vec<(u64, String)> {
    let mut tops = HashSet::new();
    for (id, touch) in adopt::changes(before, after) {
        if touch == adopt::Touch::Removed {
            continue;
        }
        let mut at = id;
        while let Some(parent) = after.get(at).and_then(|n| n.parent).filter(|p| !after.pages.contains(p)) {
            at = parent;
        }
        tops.insert(at);
    }
    let all = after.pages.iter().filter_map(|p| after.get(*p)).flat_map(|p| &p.children);
    all.filter(|id| tops.contains(id)).filter_map(|id| Some((id.0, after.get(*id)?.name.clone()))).take(MAX_MADE).collect()
}

fn busy_chat(ai: &Ai, id: &str) -> bool {
    ai.runs.iter().any(|r| r.chat == id)
}

pub fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The place of an added file that agents may read. A file from outside the folder is copied, so that they
/// do not get to see what lies next to it.
fn keep_file(file: &Path, chat: &str, folder: &Path) -> Option<PathBuf> {
    let own = home().join("files").join(chat);
    if file.starts_with(folder) || file.starts_with(&own) {
        return Some(file.to_path_buf());
    }
    std::fs::create_dir_all(&own).ok()?;
    let name = name_of(file);
    let mut to = own.join(&name);
    let mut i = 2;
    while to.exists() {
        to = own.join(format!("{i} {name}"));
        i += 1;
    }
    std::fs::copy(file, &to).ok()?;
    Some(to)
}

/// What tests need to set a scene without an agent.
#[cfg(test)]
impl Ai {
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub fn play(&mut self, _: &mut Context<Workspace>) -> RunId {
        let run = chats::new_run();
        let now = self.now.clone();
        if let Some(chat) = self.chat_mut() {
            chat.ask("Make four screens for a trail app: the list, a map, one trip and a profile.", Vec::new());
        }
        let (path, began) = (PathBuf::from("/Trail app.vouydesign"), Instant::now());
        self.runs.push(Run { id: run, chat: now, agent: AgentId::ClaudeCode, path, began, states: None, team: vec![0], next: Vec::new(), stopping: false });
        self.folded = false;
        run
    }

    pub fn show_list(&mut self, id: AgentId) {
        self.page = Page::List(models::Tab::Agent(id));
    }

    pub fn set_designs(&mut self, designs: Vec<PathBuf>) {
        self.designs = designs;
    }
}

#[cfg(test)]
impl Run {
    pub fn path(&self) -> &Path {
        &self.path
    }
}
