//! One question at the start. A new agent's first need (a part of the film, a folder, spending, sending) raises a single
//! sheet, and the person's answer covers the job: the part, how often the agent asks, the folders, a budget and the services
//! it may send to. What the terms cover needs no further question. What they do not cover is asked about when it comes up.
//!
//! A window that draws no sheet still shows every part of it in the lists it has: the part among the requests of the
//! engine, the rest as a permission question. An answer there answers that part alone. A sheet names those questions, so
//! that a window which draws it can leave them out of its other lists.

use crate::App;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vv_connect::permissions::{real_path, visible};
use vv_core::Id;
use vv_core::control::{Asks, Gets, Part};

/// A folder that an agent asks for, or that the person opens to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderAsk {
    pub path: PathBuf,
    /// False for reading only.
    #[serde(default)]
    pub write: bool,
}

/// The one question that a new agent raises. A window draws its sheet from this and answers with [`App::answer_sheet`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sheet {
    pub id: u64,
    /// The agent's name in this app. Unique.
    pub who: String,
    /// 1 to 8.
    pub colour: u8,
    /// True when a key proved who it is. False for a session agent, whose name proves nothing.
    pub proven: bool,
    pub connected: bool,
    /// The first need in one sentence, such as "Read /media/trip".
    pub need: String,
    /// What the agent said it wants to do, if it said so.
    pub words: String,
    /// The part of the film it asks for, if any, and the same in words.
    pub part: Option<Part>,
    pub sequence: Option<Id>,
    pub part_words: String,
    /// The kind of part that the person's settings give a new agent. A window can offer it when the agent named none.
    pub suggested: Gets,
    /// How often it would stop for a yes, from the person's settings.
    pub asks: Asks,
    pub folders: Vec<FolderAsk>,
    /// Paid requests it asks to make without another question. The answer holds 0 unless the person raises it.
    pub budget: u32,
    /// The price of the first paid request in the service's own words, when it is known.
    pub cost: Option<String>,
    /// Services it asks to send material to.
    pub send: Vec<String>,
    /// The permission questions of this agent that wait in the usual list. The answer to the sheet answers them, so a
    /// window that draws the sheet leaves them out of that list.
    pub questions: Vec<u64>,
    /// The film the question is about.
    pub project: String,
    /// Seconds since 1970.
    pub time: u64,
}

/// The person's answer to a sheet. It covers the job. Empty terms give nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Terms {
    #[serde(default)]
    pub part: Option<Part>,
    #[serde(default)]
    pub sequence: Option<Id>,
    #[serde(default)]
    pub asks: Option<Asks>,
    #[serde(default)]
    pub folders: Vec<FolderAsk>,
    /// Paid requests that need no further question. Nothing may be spent without one when this is 0.
    #[serde(default)]
    pub budget: u32,
    #[serde(default)]
    pub send: Vec<String>,
}

impl Terms {
    /// Everything the sheet asked for, with the budget it named.
    pub fn as_asked(sheet: &Sheet) -> Terms {
        Terms { part: sheet.part.clone(), sequence: sheet.sequence, asks: Some(sheet.asks), folders: sheet.folders.clone(), budget: sheet.budget, send: sheet.send.clone() }
    }
}

impl Sheet {
    /// True when the agent asked for more than a part of the film.
    pub fn has_extras(&self) -> bool {
        !(self.folders.is_empty() && self.budget == 0 && self.send.is_empty())
    }

    /// What it asked for beside a part, as one sentence.
    pub fn extras_words(&self) -> String {
        let mut all: Vec<String> = self.folders.iter().map(|f| format!("{} {}", if f.write { "write to" } else { "read" }, f.path.display())).collect();
        if self.budget > 0 {
            all.push(format!("make {} paid request{} without asking again", self.budget, if self.budget == 1 { "" } else { "s" }));
        }
        all.extend(self.send.iter().map(|s| format!("send material to {s}")));
        all.join(", ")
    }
}

/// What an agent may do without another question, and what it used of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Grant {
    pub folders: Vec<FolderAsk>,
    pub budget: u32,
    pub spent: u32,
    pub send: Vec<String>,
}

/// Something an agent needs that the general rules do not give.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Need {
    Read(PathBuf),
    Write(PathBuf),
    /// One paid request, with its price in the service's words and the service that material goes to with it.
    Spend { cost: Option<String>, sends_to: Option<String> },
    Send(String),
}

impl Need {
    fn sentence(&self) -> String {
        match self {
            Need::Read(p) => format!("Read {}", p.display()),
            Need::Write(p) => format!("Write to {}", p.display()),
            Need::Spend { cost: Some(cost), .. } => format!("Make a paid request ({cost})"),
            Need::Spend { cost: None, .. } => "Make a paid request".into(),
            Need::Send(service) => format!("Send material to {service}"),
        }
    }
}

fn folder_of(path: &Path) -> PathBuf {
    let real = real_path(path).unwrap_or_else(|_| path.to_path_buf());
    if real.is_dir() { real } else { real.parent().map(Path::to_path_buf).unwrap_or(real) }
}

fn inside(path: &Path, folder: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).or_else(|_| real_path(p)).unwrap_or_else(|_| p.to_path_buf());
    real(path).starts_with(real(folder))
}

impl Grant {
    fn sends(&self, service: &str) -> bool {
        self.send.iter().any(|s| s.eq_ignore_ascii_case(service))
    }

    pub(crate) fn covers(&self, need: &Need) -> bool {
        match need {
            Need::Read(p) => self.folders.iter().any(|f| inside(p, &f.path)),
            Need::Write(p) => self.folders.iter().any(|f| f.write && inside(p, &f.path)),
            Need::Spend { sends_to, .. } => self.spent < self.budget && sends_to.as_ref().is_none_or(|s| self.sends(s)),
            Need::Send(service) => self.sends(service),
        }
    }
}

struct Open {
    sheet: Sheet,
}

#[derive(Default)]
struct State {
    last: u64,
    open: Vec<Open>,
    grants: BTreeMap<String, Grant>,
    /// Agents whose question at the start was answered, with a yes or a "not now".
    met: BTreeSet<String>,
    /// Agents that the person turned away, until they ask by themselves again.
    refused: BTreeSet<String>,
    /// What this app cannot judge, such as a model of a service, and the agents that the person let use it knowing that.
    unseen: BTreeSet<(String, String)>,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(crate) struct Starts {
    state: Mutex<State>,
    listeners: Mutex<Vec<Listener>>,
}

const ENGINE_SHEET: u64 = 1 << 40;

impl Starts {
    fn tell(&self) {
        let all = self.listeners.lock().clone();
        all.iter().for_each(|f| f());
    }

    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().push(Arc::new(f));
    }

    pub fn grant(&self, who: &str) -> Grant {
        self.state.lock().grants.get(who).cloned().unwrap_or_default()
    }

    /// Whether the person was told that this app cannot see what `what` copies, and agreed.
    pub fn knows_unseen(&self, who: &str, what: &str) -> bool {
        self.state.lock().unseen.contains(&(who.to_owned(), what.to_owned()))
    }

    pub fn agreed_unseen(&self, who: &str, what: &str) {
        self.state.lock().unseen.insert((who.to_owned(), what.to_owned()));
    }

    pub fn met(&self, who: &str) -> bool {
        self.state.lock().met.contains(who)
    }

    pub fn refused(&self, who: &str) -> bool {
        self.state.lock().refused.contains(who)
    }

    /// The question at the start was answered in another list: the sheet closes, and what the agent needs from now on is
    /// asked about when it comes up.
    pub fn close(&self, who: &str) {
        {
            let mut state = self.state.lock();
            state.open.retain(|o| o.sheet.who != who);
            state.met.insert(who.to_owned());
        }
        self.tell();
    }

    /// The call that raised the sheet is over without an answer: the sheet goes with it.
    pub fn drop_open(&self, who: &str) {
        self.state.lock().open.retain(|o| o.sheet.who != who);
        self.tell();
    }

    /// Uses the terms for a need, if they cover it. A paid request is counted.
    pub fn take(&self, who: &str, need: &Need) -> bool {
        let mut state = self.state.lock();
        let Some(grant) = state.grants.get_mut(who) else { return false };
        let covered = grant.covers(need);
        if covered && matches!(need, Need::Spend { .. }) {
            grant.spent += 1;
        }
        covered
    }

    /// A job is over: what was given for it ends, and the agent's next need raises a question at the start again.
    pub fn end(&self, who: &str) {
        {
            let mut state = self.state.lock();
            state.grants.remove(who);
            state.met.remove(who);
            state.unseen.retain(|(name, _)| name != who);
            state.open.retain(|o| o.sheet.who != who);
        }
        self.tell();
    }

    /// Terms that the person gave without being asked.
    pub fn give(&self, who: &str, terms: &Terms) {
        let folders = terms.folders.iter().map(|f| FolderAsk { path: real_path(&f.path).unwrap_or_else(|_| f.path.clone()), write: f.write }).collect();
        let mut state = self.state.lock();
        state.open.retain(|o| o.sheet.who != who);
        state.met.insert(who.to_owned());
        state.refused.remove(who);
        state.grants.insert(who.to_owned(), Grant { folders, budget: terms.budget, spent: 0, send: terms.send.clone() });
    }

    /// Another project was opened: questions about the one before are gone, and what was granted for it ends.
    pub fn forget(&self) {
        {
            let mut state = self.state.lock();
            state.open.clear();
            state.grants.clear();
            state.met.clear();
            state.refused.clear();
            state.unseen.clear();
        }
        self.tell();
    }
}

impl App {
    /// What an agent waits for from the person, in a few words. None when nothing of it waits.
    pub(crate) fn waits(&self, who: &str) -> Option<String> {
        if let Some(sheet) = self.sheets().into_iter().find(|s| s.who == who) {
            return Some(format!("the person's answer to: {}", if sheet.part_words.is_empty() { sheet.need } else { format!("hand over {}", sheet.part_words) }));
        }
        let view = self.session.control_view();
        let a = view.of(who)?;
        match (&a.question, a.state) {
            (Some(q), _) if q.gate => Some("the person's yes to go on".into()),
            (Some(q), _) => Some(format!("the person's answer to: {}", q.text)),
            (None, vv_core::control::WorkState::Paused) => Some("the person, who paused you".into()),
            _ => None,
        }
    }

    fn card(&self, who: &str) -> (u8, bool, bool) {
        self.session.control_view().known.iter().find(|a| a.name == who).map_or((1, false, false), |a| (a.colour, a.proven, a.connected))
    }

    fn blank_sheet(&self, id: u64, who: &str) -> Sheet {
        let (colour, proven, connected) = self.card(who);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Sheet {
            id,
            who: who.into(),
            colour,
            proven,
            connected,
            need: String::new(),
            words: String::new(),
            part: None,
            sequence: None,
            part_words: String::new(),
            asks: self.session.control_defaults().asks,
            suggested: self.session.control_defaults().gets,
            folders: vec![],
            budget: 0,
            cost: None,
            send: vec![],
            questions: vec![],
            project: self.session.project().name.clone(),
            time: now,
        }
    }

    /// The questions that new agents raised, one for each agent. A part that the agent asked the engine for is on the same
    /// sheet as the folders, the budget and the services it asked for.
    pub fn sheets(&self) -> Vec<Sheet> {
        let view = self.session.control_view();
        let project = self.session.project();
        let state = self.starts.state.lock();
        let mut out: Vec<Sheet> = state.open.iter().map(|o| o.sheet.clone()).collect();
        for r in &view.requests {
            let words = vv_core::control::words(&r.part, r.sequence, &project);
            match out.iter_mut().find(|s| s.who == r.who) {
                Some(s) => {
                    if s.part.is_none() {
                        (s.part, s.sequence, s.part_words) = (Some(r.part.clone()), Some(r.sequence), words);
                    }
                    if s.words.is_empty() {
                        s.words = r.words.clone();
                    }
                }
                None => {
                    let mut s = self.blank_sheet(ENGINE_SHEET + r.agent, &r.who);
                    s.need = format!("Edit {words}");
                    (s.part, s.sequence, s.part_words, s.asks, s.words, s.time) = (Some(r.part.clone()), Some(r.sequence), words, r.asks, r.words.clone(), r.time);
                    out.push(s);
                }
            }
        }
        drop(state);
        let waiting = self.approvals.waiting();
        for s in &mut out {
            s.questions = waiting.iter().filter(|r| r.who == s.who).map(|r| r.id).collect();
        }
        out.sort_by_key(|s| s.time);
        out
    }

    /// Called when the list of sheets may have changed.
    pub fn on_sheets_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.starts.on_change(f);
    }

    /// What the person gave an agent for its job, and how much of the budget it used.
    pub fn grant_of(&self, who: &str) -> Grant {
        self.starts.grant(who)
    }

    /// The person's answer to a sheet: terms, or None for "not now". The answer is a sentence for the person.
    pub fn answer_sheet(&self, id: u64, terms: Option<Terms>) -> Result<String, String> {
        let sheet = self.sheets().into_iter().find(|s| s.id == id).ok_or("That question is no longer open.")?;
        let who = sheet.who.clone();
        let asked = self.session.control_view().requests.iter().any(|r| r.who == who);
        let said = match terms {
            None => {
                if asked {
                    self.session.refuse(&who);
                }
                let mut state = self.starts.state.lock();
                state.open.retain(|o| o.sheet.who != who);
                state.met.insert(who.clone());
                state.refused.insert(who.clone());
                format!("{who} got nothing for now.")
            }
            Some(terms) => {
                let mut given = vec![];
                match &terms.part {
                    Some(part) => {
                        let handed = self.session.hand_over(&who, part.clone(), terms.sequence.or(sheet.sequence), terms.asks.unwrap_or(sheet.asks), &sheet.words).map_err(|e| e.to_string())?;
                        given.push(self.session.holds(&who));
                        if let Some(fault) = handed.fault {
                            given.push(format!("no version could be kept ({fault})"));
                        }
                    }
                    None if asked => self.session.refuse(&who),
                    None => {}
                }
                let folders: Vec<FolderAsk> = terms.folders.iter().map(|f| FolderAsk { path: real_path(&f.path).unwrap_or_else(|_| f.path.clone()), write: f.write }).collect();
                given.extend(folders.iter().map(|f| format!("{} {}", if f.write { "may write to" } else { "may read" }, f.path.display())));
                if terms.budget > 0 {
                    given.push(format!("may make {} paid request{} without asking", terms.budget, if terms.budget == 1 { "" } else { "s" }));
                }
                given.extend(terms.send.iter().map(|s| format!("may send material to {}", visible(s))));
                let mut state = self.starts.state.lock();
                state.open.retain(|o| o.sheet.who != who);
                state.met.insert(who.clone());
                state.refused.remove(&who);
                state.grants.insert(who.clone(), Grant { folders, budget: terms.budget, spent: 0, send: terms.send });
                if given.is_empty() { format!("{who} got nothing for now.") } else { format!("{who}: {}.", given.join(", ")) }
            }
        };
        self.starts.tell();
        // The calls that wait for one of its questions see the answer at their next look and go on by the terms.
        Ok(said)
    }

    /// Puts what an agent asks for on its sheet, without waiting. True when the sheet is new.
    pub(crate) fn ask_at_start(&self, who: &str, words: &str, folders: Vec<FolderAsk>, budget: u32, send: Vec<String>, need: Option<&Need>, cost: Option<&str>) -> bool {
        // The session is read before the lock is taken: it tells this list about a new project while it holds its own.
        let blank = self.blank_sheet(0, who);
        let new = {
            let mut state = self.starts.state.lock();
            state.refused.remove(who);
            let new = !state.open.iter().any(|o| o.sheet.who == who);
            if new {
                state.last += 1;
                let sheet = Sheet { id: state.last, ..blank };
                state.open.push(Open { sheet });
            }
            let open = state.open.iter_mut().find(|o| o.sheet.who == who).expect("just made");
            let s = &mut open.sheet;
            if s.need.is_empty() {
                s.need = need.map(Need::sentence).unwrap_or_else(|| "Start work".into());
            }
            if !words.trim().is_empty() {
                s.words = visible(words.trim());
            }
            for f in folders {
                let path = real_path(&f.path).unwrap_or(f.path);
                match s.folders.iter_mut().find(|x| x.path == path) {
                    Some(x) => x.write |= f.write,
                    None => s.folders.push(FolderAsk { path, write: f.write }),
                }
            }
            s.budget = s.budget.max(budget);
            if s.cost.is_none() {
                s.cost = cost.map(visible);
            }
            for service in send {
                if !s.send.iter().any(|x| x.eq_ignore_ascii_case(&service)) {
                    s.send.push(visible(&service));
                }
            }
            new
        };
        self.starts.tell();
        new
    }

    /// Puts the first need of a new agent on its sheet. False when its question at the start was answered already: the
    /// need is then asked about alone.
    pub(crate) fn open_start(&self, who: &str, need: &Need, cost: Option<&str>) -> bool {
        if self.starts.met(who) {
            return false;
        }
        let (folders, budget, send) = match need {
            Need::Read(p) => (vec![FolderAsk { path: folder_of(p), write: false }], 0, vec![]),
            Need::Write(p) => (vec![FolderAsk { path: folder_of(p), write: true }], 0, vec![]),
            Need::Spend { sends_to, .. } => (vec![], 1, sends_to.iter().cloned().collect()),
            Need::Send(s) => (vec![], 0, vec![s.clone()]),
        };
        self.ask_at_start(who, "", folders, budget, send, Some(need), cost);
        true
    }

    /// Gives an agent what its sheet asks for beside a part, and leaves the part to be answered where it is shown.
    pub(crate) fn give_extras(&self, who: &str) {
        let Some(sheet) = self.sheets().into_iter().find(|s| s.who == who) else { return };
        self.starts.give(who, &Terms { folders: sheet.folders, budget: sheet.budget, send: sheet.send, ..Terms::default() });
        self.starts.tell();
    }
}
