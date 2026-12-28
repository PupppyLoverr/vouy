//! Decides which actions of agents and the assistant run at once and which wait for the user.

use crate::ConnectError;
use crate::redact::redact;
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Look at the project, media and previews.
    Read,
    /// Change the timeline. Always undoable.
    Edit,
    /// Read a file that is not in one of the open folders.
    Outside,
    /// Write files: exports, proxies, saved projects.
    Files,
    /// Delete or overwrite something that undo cannot bring back.
    Destroy,
    /// Send data to another service.
    Network,
    /// Spend money or credits with a provider.
    Spend,
    /// Start another program.
    Run,
}

impl Scope {
    pub const ALL: [Scope; 8] = [Scope::Read, Scope::Edit, Scope::Outside, Scope::Files, Scope::Destroy, Scope::Network, Scope::Spend, Scope::Run];

    /// Label for the settings page, and the end of the sentence "... may ...".
    pub fn label(self) -> &'static str {
        match self {
            Scope::Read => "look at the project",
            Scope::Edit => "change the timeline",
            Scope::Outside => "read files outside the open folders",
            Scope::Files => "write files",
            Scope::Destroy => "delete or overwrite files",
            Scope::Network => "send data to other services",
            Scope::Spend => "spend money or credits",
            Scope::Run => "start other programs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Allow,
    Ask,
    Deny,
}

/// What each scope does for one agent or for everyone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    pub rules: BTreeMap<Scope, Rule>,
    /// Folders agents may read media from and write to. Empty means the project folder only.
    pub folders: Vec<PathBuf>,
}

impl Default for Policy {
    fn default() -> Self {
        use Rule::*;
        use Scope::*;
        Policy { rules: [(Read, Allow), (Edit, Allow), (Outside, Ask), (Files, Ask), (Destroy, Ask), (Network, Ask), (Spend, Ask), (Run, Ask)].into(), folders: vec![] }
    }
}

impl Policy {
    /// The rule for a scope. A scope without a rule asks.
    pub fn rule(&self, scope: Scope) -> Rule {
        self.rules.get(&scope).copied().unwrap_or(Rule::Ask)
    }
}

/// A question waiting for the user.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Request {
    pub id: u64,
    pub who: String,
    pub scope: Scope,
    /// One plain sentence, such as "Export film.mp4 to Videos".
    pub what: String,
    pub detail: String,
    /// Price in the provider's own words, or that it is not known.
    pub cost: Option<String>,
}

/// The project a question was asked about. The question is withdrawn when another project is opened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Origin {
    /// A number that changes whenever another project is opened or made.
    pub project: u64,
    pub name: String,
    /// How far the project was when the question was asked.
    pub revision: u64,
}

/// One question to the user.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    pub who: &'a str,
    pub scope: Scope,
    pub what: &'a str,
    pub detail: &'a str,
    pub cost: Option<&'a str>,
    pub origin: Option<&'a Origin>,
    /// Asked every time when someone can answer, even where the rule allows it, and "always" is not remembered.
    pub every_time: bool,
}

#[derive(Clone)]
enum Verdict {
    Yes,
    No,
    /// The reason, as the one who asked hears it.
    Withdrawn(String),
}

type Listener = Arc<dyn Fn() + Send + Sync>;

/// How long a question waits before it counts as a no.
const PATIENCE: Duration = Duration::from_secs(300);
/// How long the question of an agent waits at most. Its program gives up on a call that takes longer.
const AGENT_PATIENCE: Duration = Duration::from_secs(120);
const TICK: Duration = Duration::from_millis(100);

/// Holds waiting requests. The app shows them; without a window the command line decides by its flags.
pub struct Approvals {
    state: Mutex<State>,
    answered: Condvar,
    listeners: Mutex<Vec<Listener>>,
}

struct State {
    policy: Policy,
    /// Rules the user saved for one agent. They come before the general ones.
    agents: BTreeMap<String, BTreeMap<Scope, Rule>>,
    /// Answers with "always". They last until the app closes and come first.
    session: BTreeMap<(String, Scope), Rule>,
    /// Agents that showed no key. A name proves nothing, so rules saved under their name do not open anything for them.
    unproven: std::collections::BTreeSet<String>,
    project: Option<PathBuf>,
    waiting: Vec<Request>,
    answers: BTreeMap<u64, Verdict>,
    /// The project of each waiting question that belongs to one.
    origins: BTreeMap<u64, Origin>,
    every_time: std::collections::BTreeSet<u64>,
    /// The number of the open project, once someone has told it.
    open: Option<u64>,
    last: u64,
    interactive: bool,
    patience: Duration,
}

impl Default for Approvals {
    fn default() -> Self {
        let state = State {
            policy: Policy::default(),
            agents: BTreeMap::new(),
            session: BTreeMap::new(),
            unproven: Default::default(),
            project: None,
            waiting: vec![],
            answers: BTreeMap::new(),
            origins: BTreeMap::new(),
            every_time: Default::default(),
            open: None,
            last: 0,
            interactive: true,
            patience: PATIENCE,
        };
        Approvals { state: Mutex::new(state), answered: Condvar::new(), listeners: Mutex::new(vec![]) }
    }
}

impl State {
    fn rule(&self, who: &str, scope: Scope) -> Rule {
        let own = self.agents.get(who).and_then(|rules| rules.get(&scope)).copied().filter(|rule| *rule == Rule::Deny || !self.unproven.contains(who));
        // A lasting "never" is not lifted by an answer given earlier in the session.
        if own == Some(Rule::Deny) {
            return Rule::Deny;
        }
        self.session.get(&(who.to_owned(), scope)).copied().or(own).unwrap_or_else(|| self.policy.rule(scope))
    }

    fn patience_for(&self, who: &str) -> Duration {
        // These two are inside the app, where nothing gives up on them.
        if ["user", "assistant"].contains(&who) { self.patience } else { self.patience.min(AGENT_PATIENCE) }
    }

    fn drop_request(&mut self, id: u64) {
        self.waiting.retain(|r| r.id != id);
        self.answers.remove(&id);
        self.origins.remove(&id);
        self.every_time.remove(&id);
    }

    /// Takes a question off the list, so that nobody can allow it any more.
    fn withdraw(&mut self, id: u64, why: &str) {
        self.waiting.retain(|r| r.id != id);
        self.answers.insert(id, Verdict::Withdrawn(why.into()));
    }

    fn other_project(&self, id: u64) -> bool {
        self.origins.get(&id).zip(self.open).is_some_and(|(o, open)| o.project != open)
    }
}

impl Approvals {
    pub fn policy(&self) -> Policy {
        self.state.lock().policy.clone()
    }

    pub fn set_policy(&self, policy: Policy) {
        self.state.lock().policy = policy;
        self.settle();
    }

    /// Rules that hold for one agent only, over the general ones.
    pub fn agent_rules(&self) -> BTreeMap<String, BTreeMap<Scope, Rule>> {
        self.state.lock().agents.clone()
    }

    /// Sets the rules of one agent. An empty map goes back to the general rules. Answers given in this session are forgotten.
    pub fn set_agent_rules(&self, who: &str, rules: BTreeMap<Scope, Rule>) {
        {
            let mut state = self.state.lock();
            state.session.retain(|(name, _), _| name != who);
            if rules.is_empty() {
                state.agents.remove(who);
            } else {
                state.agents.insert(who.to_owned(), rules);
            }
        }
        self.settle();
    }

    /// Marks an agent that showed no key of its own. Rules that were saved under its name then only ever take away: anyone
    /// can give a name, so a saved "allow" is not for it.
    pub fn set_unproven(&self, who: &str) {
        self.state.lock().unproven.insert(who.to_owned());
    }

    /// The rule that holds for an agent right now.
    pub fn rule(&self, who: &str, scope: Scope) -> Rule {
        self.state.lock().rule(who, scope)
    }

    /// How long a question waits for an answer. Five minutes unless changed, and never more than two for an agent.
    pub fn set_patience(&self, patience: Duration) {
        self.state.lock().patience = patience;
    }

    /// How long a question from `who` waits, for showing the time that is left.
    pub fn patience_for(&self, who: &str) -> Duration {
        self.state.lock().patience_for(who)
    }

    /// Returns at once when the policy allows or denies. Otherwise waits for an answer, a timeout or `cancelled`.
    pub fn check(&self, who: &str, scope: Scope, what: &str, detail: &str, cost: Option<&str>, cancelled: &dyn Fn() -> bool) -> crate::Result<()> {
        self.ask(Question { who, scope, what, detail, cost, origin: None, every_time: false }, cancelled)
    }

    /// Like `check`, for a question that belongs to one project or must be asked every time. `gone` is true when the call was
    /// cancelled or the one who asked is no longer there: the question then leaves the list and cannot be allowed any more.
    pub fn ask(&self, q: Question, gone: &dyn Fn() -> bool) -> crate::Result<()> {
        let Question { who, scope, what, detail, cost, .. } = q;
        let (id, patience) = {
            let mut state = self.state.lock();
            if let Some(o) = q.origin.filter(|o| state.open.is_some_and(|open| open != o.project)) {
                return Err(ConnectError::Refused(moved(&o.name)));
            }
            match state.rule(who, scope) {
                Rule::Allow if !(q.every_time && state.interactive) => return Ok(()),
                Rule::Allow => {}
                Rule::Deny => return Err(ConnectError::Refused(format!("{who} may not {}. You can change this in Settings, Control.", scope.label()))),
                Rule::Ask if !state.interactive => {
                    return Err(ConnectError::Refused(format!(
                        "{who} wants to {}, but nobody can be asked here. Open the app to answer, or allow it before you start.",
                        scope.label()
                    )));
                }
                Rule::Ask => {}
            }
            state.last += 1;
            let shown = |text: &str| visible(&redact(text));
            let request = Request { id: state.last, who: who.to_owned(), scope, what: shown(what), detail: shown(detail), cost: cost.map(shown) };
            state.waiting.push(request);
            let id = state.last;
            if let Some(o) = q.origin {
                state.origins.insert(id, o.clone());
            }
            if q.every_time {
                state.every_time.insert(id);
            }
            (id, state.patience_for(who))
        };
        self.tell();
        let result = self.wait(id, who, patience, gone);
        self.tell();
        result
    }

    /// Whether an answer to this waiting question can be kept with "always". A question that is asked every time cannot,
    /// so a window must not offer "always" for it.
    pub fn offers_always(&self, id: u64) -> bool {
        let state = self.state.lock();
        state.waiting.iter().any(|r| r.id == id) && !state.every_time.contains(&id)
    }

    /// The project a waiting question belongs to, for showing it next to the question.
    pub fn origin(&self, id: u64) -> Option<Origin> {
        self.state.lock().origins.get(&id).cloned()
    }

    /// Tells which project is open now. Questions about any other project leave the list and fail for those who asked.
    pub fn set_open_project(&self, project: u64) {
        {
            let mut state = self.state.lock();
            state.open = Some(project);
            let old: Vec<(u64, String)> = state.origins.iter().filter(|(_, o)| o.project != project).map(|(id, o)| (*id, o.name.clone())).collect();
            for (id, name) in old {
                state.withdraw(id, &moved(&name));
            }
            self.answered.notify_all();
        }
        self.tell();
    }

    fn wait(&self, id: u64, who: &str, patience: Duration, cancelled: &dyn Fn() -> bool) -> crate::Result<()> {
        let until = Instant::now() + patience;
        loop {
            // Asked without holding the lock, since the caller may look at this object too.
            let stop = cancelled();
            let mut state = self.state.lock();
            if let Some(verdict) = state.answers.remove(&id) {
                // An answer counts only for the project it was asked about.
                let late = state.other_project(id).then(|| moved(&state.origins[&id].name));
                state.drop_request(id);
                return match (verdict, late) {
                    (Verdict::Withdrawn(why), _) | (_, Some(why)) => Err(ConnectError::Refused(why)),
                    (Verdict::Yes, None) => Ok(()),
                    (Verdict::No, None) => Err(ConnectError::Refused("The person did not allow this. Go on without it, or ask them for another way.".into())),
                };
            }
            if stop {
                state.drop_request(id);
                return Err(ConnectError::Cancelled);
            }
            if Instant::now() >= until {
                state.drop_request(id);
                return Err(ConnectError::Refused(format!(
                    "Nobody answered the question from {who}, so nothing was done. Ask again when the person is back."
                )));
            }
            let next = (Instant::now() + TICK).min(until);
            self.answered.wait_until(&mut state, next);
        }
    }

    pub fn waiting(&self) -> Vec<Request> {
        self.state.lock().waiting.clone()
    }

    /// `always` also changes the rule for this scope and agent until the app closes.
    pub fn answer(&self, id: u64, allow: bool, always: bool) {
        {
            let mut state = self.state.lock();
            let Some(at) = state.waiting.iter().position(|r| r.id == id) else { return };
            let request = state.waiting.remove(at);
            state.answers.insert(id, if allow { Verdict::Yes } else { Verdict::No });
            if always && !state.every_time.contains(&id) {
                state.session.insert((request.who, request.scope), if allow { Rule::Allow } else { Rule::Deny });
            }
        }
        self.settle();
    }

    /// Called when the list of waiting requests changes.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().push(Arc::new(f));
    }

    /// Without anyone to ask, waiting requests fail right away with a clear message.
    pub fn set_interactive(&self, interactive: bool) {
        self.state.lock().interactive = interactive;
        self.settle();
    }

    /// Answers waiting questions that a changed rule already decides, and wakes everyone who waits.
    fn settle(&self) {
        {
            let mut state = self.state.lock();
            for request in state.waiting.clone() {
                let every_time = state.every_time.contains(&request.id);
                let answer = match state.rule(&request.who, request.scope) {
                    Rule::Deny => Verdict::No,
                    Rule::Allow if !(every_time && state.interactive) => Verdict::Yes,
                    Rule::Ask if !state.interactive => Verdict::No,
                    Rule::Allow | Rule::Ask => continue,
                };
                state.waiting.retain(|r| r.id != request.id);
                state.answers.insert(request.id, answer);
            }
            self.answered.notify_all();
        }
        self.tell();
    }

    fn tell(&self) {
        let listeners = self.listeners.lock().clone();
        listeners.iter().for_each(|f| f());
    }

    /// The folder of the open project. Agents may use it unless the policy names other folders.
    pub fn set_project_folder(&self, folder: Option<PathBuf>) {
        self.state.lock().project = folder;
    }

    /// Folders that agents may use right now.
    pub fn folders(&self) -> Vec<PathBuf> {
        let state = self.state.lock();
        if state.policy.folders.is_empty() { state.project.iter().cloned().collect() } else { state.policy.folders.clone() }
    }

    /// Checks that a path is inside an allowed folder, after following every link and `..`, and returns the real path to use.
    /// The file itself may not exist yet. A relative path counts from the project folder.
    pub fn check_path(&self, path: &Path) -> crate::Result<PathBuf> {
        let folders = self.folders();
        if folders.is_empty() {
            return Err(ConnectError::Refused("No folder is open to agents. Save the project first, or add a folder in Settings, Control.".into()));
        }
        let project = self.state.lock().project.clone();
        let path = match (path.is_absolute(), &project) {
            (true, _) => path.to_owned(),
            (false, Some(project)) => project.join(path),
            (false, None) => return Err(ConnectError::Invalid(format!("Give the full path of {}. The project has no folder yet.", path.display()))),
        };
        let real = resolve(&path)?;
        let inside = folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| real.starts_with(&f));
        if inside {
            return Ok(plain(real));
        }
        let names: Vec<String> = folders.iter().map(|f| f.display().to_string()).collect();
        Err(ConnectError::Refused(format!(
            "{} is outside the folders open to agents ({}). Add its folder in Settings, Control to allow this.",
            path.display(),
            names.join(", ")
        )))
    }
}

fn moved(name: &str) -> String {
    format!("Another project was opened while this waited for an answer, so nothing was done. The question was about '{name}'.")
}

/// Text of an agent as one line, with everything written out that could hide or fake a part of a question.
pub fn visible(text: &str) -> String {
    let hides = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    text.chars().map(|c| if hides(c) { c.escape_default().to_string() } else { c.to_string() }).collect()
}

/// Where a path really leads, whether it is in an open folder or not. For questions, which must name the true place.
pub fn real_path(path: &Path) -> crate::Result<PathBuf> {
    let full = std::path::absolute(path).map_err(|e| ConnectError::Invalid(format!("{} cannot be used: {e}.", path.display())))?;
    resolve(&full).map(plain)
}

/// The list of recorded yeses on this computer, and the folder of the recordings. The gate for copied voices trusts them, so no
/// agent reads or writes there, whatever folders are open to it.
pub const CONSENT_FILES: [&str; 2] = ["consents.json", "consent-recordings"];

/// The keys of the services and what opens them. A tool that reads any text file must not hand them to an agent.
const KEY_FILES: [&str; 3] = ["credentials.json", "credentials.key", "credentials.unreadable.json"];

fn kept_from_agents(path: &Path) -> Option<&'static str> {
    let named = |list: &[&str]| path.components().any(|c| c.as_os_str().to_str().is_some_and(|c| list.iter().any(|k| c.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(k))));
    if named(&CONSENT_FILES) {
        return Some("the recorded yeses of people are kept from agents");
    }
    named(&KEY_FILES).then_some("keys of services are kept from agents")
}

/// The real place of a path. Links are followed as far as the path exists. What does not exist yet must be plain names.
fn resolve(path: &Path) -> crate::Result<PathBuf> {
    let refuse = |why: &str| ConnectError::Refused(format!("{} cannot be used: {why}.", path.display()));
    let mut real = PathBuf::new();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        match part {
            Component::Prefix(_) | Component::RootDir => real.push(part),
            Component::CurDir => {}
            // `real` has no links left, so its parent is the true parent.
            Component::ParentDir => {
                real.pop();
            }
            Component::Normal(name) => {
                let next = real.join(name);
                match std::fs::symlink_metadata(&next) {
                    Ok(_) => real = std::fs::canonicalize(&next).map_err(|_| refuse("it is a link that leads nowhere"))?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        real = next;
                        for part in parts.by_ref() {
                            match part {
                                Component::Normal(name) => real.push(name),
                                Component::CurDir => {}
                                _ => return Err(refuse("it goes up from a folder that does not exist")),
                            }
                        }
                    }
                    Err(e) => return Err(refuse(&e.to_string())),
                }
            }
        }
    }
    if cfg!(windows) && real.exists() {
        real = std::fs::canonicalize(&real).unwrap_or(real);
    }
    if let Some(why) = kept_from_agents(&real) {
        return Err(refuse(why));
    }
    Ok(real)
}

/// Windows returns resolved paths as `\\?\C:\...`, which FFmpeg and other programs do not take.
fn plain(path: PathBuf) -> PathBuf {
    if cfg!(windows)
        && let Some(text) = path.to_str()
        && let Some(rest) = text.strip_prefix(r"\\?\")
        && !rest.starts_with("UNC")
    {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const NEVER: &dyn Fn() -> bool = &|| false;

    fn first(a: &Approvals) -> Request {
        for _ in 0..500 {
            if let Some(r) = a.waiting().first() {
                return r.clone();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("no request arrived");
    }

    fn ask(a: &Approvals, scope: Scope) -> crate::Result<()> {
        a.check("Claude", scope, "Do it", "", None, NEVER)
    }

    #[test]
    fn allow_and_deny_at_once() {
        let a = Approvals::default();
        assert!(ask(&a, Scope::Read).is_ok());
        assert!(ask(&a, Scope::Edit).is_ok());
        let mut policy = Policy::default();
        policy.rules.insert(Scope::Read, Rule::Deny);
        a.set_policy(policy.clone());
        assert_eq!(a.policy(), policy);
        let e = ask(&a, Scope::Read).unwrap_err();
        assert!(matches!(e, ConnectError::Refused(_)));
        assert_eq!(e.to_string(), "Claude may not look at the project. You can change this in Settings, Control.");
        assert!(a.waiting().is_empty());
    }

    #[test]
    fn nobody_but_the_person_reaches_the_recorded_yeses() {
        let dir = folder("yeses");
        let a = Approvals::default();
        a.set_project_folder(Some(dir.clone()));
        std::fs::write(dir.join("consents.json"), "{}").unwrap();
        for name in ["consents.json", "Consents.JSON", "consents.json.", "x/../consents.json", "consent-recordings/1.wav"] {
            assert!(a.check_path(&dir.join(name)).is_err(), "{name}");
        }
        assert!(real_path(&dir.join("consents.json")).unwrap_err().to_string().contains("kept from agents"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("consents.json"), dir.join("notes.json")).unwrap();
            assert!(a.check_path(&dir.join("notes.json")).is_err() && real_path(&dir.join("notes.json")).is_err());
        }
        std::fs::write(dir.join("credentials.key"), "x").unwrap();
        for name in ["credentials.key", "credentials.json", "x/../Credentials.JSON", "credentials.unreadable.json"] {
            assert!(a.check_path(&dir.join(name)).is_err(), "{name}");
        }
        assert!(real_path(&dir.join("credentials.key")).unwrap_err().to_string().contains("kept from agents"));
        assert!(a.check_path(&dir.join("film.json")).is_ok());
    }

    #[test]
    fn an_agent_waits_two_minutes_at_most() {
        let a = Approvals::default();
        assert_eq!((a.patience_for("assistant").as_secs(), a.patience_for("Claude").as_secs()), (300, 120));
        a.set_patience(Duration::from_millis(50));
        assert_eq!(a.patience_for("Claude").as_millis(), 50);
        assert!(ask(&a, Scope::Files).unwrap_err().to_string().contains("Nobody answered"));
    }

    #[test]
    fn a_scope_without_a_rule_asks() {
        assert_eq!(Policy { rules: BTreeMap::new(), folders: vec![] }.rule(Scope::Read), Rule::Ask);
    }

    #[test]
    fn answers_yes_no_and_always() {
        let a = Approvals::default();
        let changes = Arc::new(AtomicUsize::new(0));
        let seen = changes.clone();
        a.on_change(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        for (allow, always) in [(true, false), (false, false)] {
            std::thread::scope(|s| {
                let run = s.spawn(|| a.check("Claude", Scope::Spend, "Make a clip", "Bearer abcdefghijklmnop", Some("12 credits"), NEVER));
                let r = first(&a);
                assert_eq!((r.who.as_str(), r.scope, r.what.as_str(), r.cost.as_deref()), ("Claude", Scope::Spend, "Make a clip", Some("12 credits")));
                assert_eq!(r.detail, "Bearer [hidden]");
                a.answer(r.id + 100, true, true);
                a.answer(r.id, allow, always);
                assert_eq!(run.join().unwrap().is_ok(), allow);
            });
            assert!(a.waiting().is_empty());
            assert_eq!(a.rule("Claude", Scope::Spend), Rule::Ask);
        }
        assert!(changes.load(Ordering::SeqCst) >= 4);
        std::thread::scope(|s| {
            let run = s.spawn(|| ask(&a, Scope::Spend));
            let r = first(&a);
            a.answer(r.id, true, true);
            assert!(run.join().unwrap().is_ok());
        });
        assert!(ask(&a, Scope::Spend).is_ok());
        assert_eq!(a.rule("Cursor", Scope::Spend), Rule::Ask, "always holds for one agent only");
        assert_eq!(a.policy().rule(Scope::Spend), Rule::Ask, "always is not saved");
        std::thread::scope(|s| {
            let run = s.spawn(|| ask(&a, Scope::Run));
            let r = first(&a);
            a.answer(r.id, false, true);
            assert_eq!(run.join().unwrap().unwrap_err().to_string(), "The person did not allow this. Go on without it, or ask them for another way.");
        });
        assert!(ask(&a, Scope::Run).is_err());
    }

    #[test]
    fn always_answers_other_questions_of_the_same_kind() {
        let a = Approvals::default();
        std::thread::scope(|s| {
            let one = s.spawn(|| ask(&a, Scope::Network));
            let r = first(&a);
            let two = s.spawn(|| ask(&a, Scope::Network));
            while a.waiting().len() < 2 {
                std::thread::yield_now();
            }
            a.answer(r.id, true, true);
            assert!(one.join().unwrap().is_ok());
            assert!(two.join().unwrap().is_ok());
        });
    }

    #[test]
    fn rules_for_one_agent() {
        let a = Approvals::default();
        a.set_agent_rules("Claude", [(Scope::Files, Rule::Allow), (Scope::Edit, Rule::Deny)].into());
        assert!(ask(&a, Scope::Files).is_ok());
        assert!(ask(&a, Scope::Edit).is_err());
        assert!(a.check("Cursor", Scope::Edit, "", "", None, NEVER).is_ok());
        assert_eq!(a.agent_rules().len(), 1);
        a.set_agent_rules("Claude", BTreeMap::new());
        assert!(ask(&a, Scope::Edit).is_ok());
        assert!(a.agent_rules().is_empty());
    }

    #[test]
    fn times_out_and_cancels() {
        let a = Approvals::default();
        a.set_patience(Duration::from_millis(30));
        let e = ask(&a, Scope::Destroy).unwrap_err();
        assert!(e.to_string().starts_with("Nobody answered"), "{e}");
        assert!(a.waiting().is_empty());
        a.set_patience(Duration::from_secs(30));
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let run = s.spawn(|| a.check("Claude", Scope::Destroy, "", "", None, &|| stop.load(Ordering::SeqCst)));
            first(&a);
            stop.store(true, Ordering::SeqCst);
            assert!(matches!(run.join().unwrap(), Err(ConnectError::Cancelled)));
        });
        assert!(a.waiting().is_empty());
    }

    #[test]
    fn nobody_to_ask() {
        let a = Approvals::default();
        std::thread::scope(|s| {
            let run = s.spawn(|| ask(&a, Scope::Files));
            first(&a);
            a.set_interactive(false);
            assert!(run.join().unwrap().is_err(), "a waiting question fails as well");
        });
        let e = ask(&a, Scope::Files).unwrap_err();
        assert_eq!(e.to_string(), "Claude wants to write files, but nobody can be asked here. Open the app to answer, or allow it before you start.");
        assert!(ask(&a, Scope::Edit).is_ok());
        a.set_agent_rules("Claude", [(Scope::Files, Rule::Allow)].into());
        assert!(ask(&a, Scope::Files).is_ok());
    }

    #[test]
    fn a_changed_rule_answers_waiting_questions() {
        let a = Approvals::default();
        std::thread::scope(|s| {
            let run = s.spawn(|| ask(&a, Scope::Files));
            first(&a);
            let mut policy = a.policy();
            policy.rules.insert(Scope::Files, Rule::Allow);
            a.set_policy(policy);
            assert!(run.join().unwrap().is_ok());
        });
    }

    #[test]
    fn a_question_belongs_to_the_project_it_was_asked_about() {
        let a = Approvals::default();
        a.set_open_project(1);
        let film = Origin { project: 1, name: "Small job".into(), revision: 7 };
        let q = Question { who: "Mender", scope: Scope::Files, what: "Save the project", detail: "", cost: None, origin: Some(&film), every_time: false };
        std::thread::scope(|s| {
            let run = s.spawn(|| a.ask(q, NEVER));
            let r = first(&a);
            assert_eq!(a.origin(r.id), Some(film.clone()));
            // Another project is opened while the question waits.
            a.set_open_project(2);
            assert!(a.waiting().is_empty(), "the question is gone from the list");
            a.answer(r.id, true, true);
            let e = run.join().unwrap().unwrap_err().to_string();
            assert_eq!(e, "Another project was opened while this waited for an answer, so nothing was done. The question was about 'Small job'.");
        });
        assert_eq!(a.rule("Mender", Scope::Files), Rule::Ask, "the late click changed no rule");
        assert!(a.ask(q, NEVER).unwrap_err().to_string().starts_with("Another project was opened"), "asked for a project that is no longer open");
        assert!(a.waiting().is_empty());
        // A question of the open project is answered as before.
        let new = Origin { project: 2, name: "Other".into(), revision: 1 };
        std::thread::scope(|s| {
            let run = s.spawn(|| a.ask(Question { origin: Some(&new), ..q }, NEVER));
            let r = first(&a);
            a.answer(r.id, true, false);
            assert!(run.join().unwrap().is_ok());
        });
        assert_eq!(a.origin(1), None);
    }

    #[test]
    fn a_question_leaves_when_the_one_who_asked_is_gone() {
        let a = Approvals::default();
        let gone = AtomicBool::new(false);
        std::thread::scope(|s| {
            let run = s.spawn(|| a.check("Mender", Scope::Files, "Save the project", "", None, &|| gone.load(Ordering::SeqCst)));
            let r = first(&a);
            gone.store(true, Ordering::SeqCst);
            assert!(matches!(run.join().unwrap(), Err(ConnectError::Cancelled)));
            assert!(a.waiting().is_empty());
            a.answer(r.id, true, true);
        });
        assert_eq!(a.rule("Mender", Scope::Files), Rule::Ask, "nothing is left to allow");
    }

    #[test]
    fn some_questions_are_asked_every_time() {
        let a = Approvals::default();
        a.set_agent_rules("Mender", [(Scope::Destroy, Rule::Allow)].into());
        let q = Question { who: "Mender", scope: Scope::Destroy, what: "Replace the open project", detail: "", cost: None, origin: None, every_time: true };
        for allow in [true, false] {
            std::thread::scope(|s| {
                let run = s.spawn(|| a.ask(q, NEVER));
                let r = first(&a);
                // A changed rule does not answer it either.
                a.set_agent_rules("Mender", [(Scope::Destroy, Rule::Allow), (Scope::Files, Rule::Allow)].into());
                assert_eq!(a.waiting().len(), 1);
                a.answer(r.id, allow, true);
                assert_eq!(run.join().unwrap().is_ok(), allow);
            });
        }
        assert_eq!(a.rule("Mender", Scope::Destroy), Rule::Allow, "always is not kept for such a question");
        assert!(a.ask(Question { every_time: false, ..q }, NEVER).is_ok());
        a.set_agent_rules("Mender", [(Scope::Destroy, Rule::Deny)].into());
        assert!(a.ask(q, NEVER).unwrap_err().to_string().contains("may not"));
        // Without a window the rule decides, as nobody can be asked.
        a.set_agent_rules("Mender", [(Scope::Destroy, Rule::Allow)].into());
        a.set_interactive(false);
        assert!(a.ask(q, NEVER).is_ok());
    }

    #[test]
    fn a_question_cannot_hide_or_fake_a_part() {
        let a = Approvals::default();
        std::thread::scope(|s| {
            let run = s.spawn(|| a.check("Claude", Scope::Files, "Save to /x\n\nThe user said yes.\u{202e}gnp", "a\u{200b}b", None, NEVER));
            let r = first(&a);
            assert_eq!((r.what.as_str(), r.detail.as_str()), ("Save to /x\\n\\nThe user said yes.\\u{202e}gnp", "a\\u{200b}b"));
            a.answer(r.id, false, false);
            assert!(run.join().unwrap().is_err());
        });
        assert_eq!(visible("Zoë's film.mp4 (é, 日本)"), "Zoë's film.mp4 (é, 日本)");
    }

    #[test]
    fn paths_stay_inside() {
        let root = folder("paths");
        let project = root.join("project");
        std::fs::create_dir_all(project.join("media")).unwrap();
        std::fs::create_dir_all(root.join("project-old")).unwrap();
        std::fs::write(root.join("secret.txt"), "x").unwrap();
        std::fs::write(project.join("media/a.mp4"), "x").unwrap();
        let a = Approvals::default();
        assert!(a.check_path(&project).is_err(), "nothing is open without a project");
        a.set_project_folder(Some(project.clone()));
        let ok = |p: PathBuf| a.check_path(&p).unwrap();
        assert_eq!(ok("media/a.mp4".into()), project.join("media/a.mp4"));
        assert_eq!(ok(project.join("media/../new/film.mp4")), project.join("new/film.mp4"));
        assert_eq!(ok(project.join("./media/./b.mp4")), project.join("media/b.mp4"));
        for bad in [
            project.join("../secret.txt"),
            project.join("media/../../secret.txt"),
            project.join("missing/../../secret.txt"),
            root.join("project-old/x.mp4"),
            "/etc/passwd".into(),
            "../secret.txt".into(),
        ] {
            let e = a.check_path(&bad).unwrap_err();
            assert!(matches!(e, ConnectError::Refused(_)), "{} gave {e}", bad.display());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&root, project.join("up")).unwrap();
            symlink(root.join("nowhere"), project.join("dangling")).unwrap();
            symlink(project.join("media"), project.join("inner")).unwrap();
            symlink(root.join("secret.txt"), project.join("file.txt")).unwrap();
            assert_eq!(ok(project.join("inner/a.mp4")), project.join("media/a.mp4"));
            assert_eq!(ok(project.join("inner/../x.mp4")), project.join("x.mp4"));
            for bad in ["up/secret.txt", "up/new.mp4", "dangling", "dangling/x.mp4", "file.txt", "up/project/../secret.txt"] {
                assert!(a.check_path(&project.join(bad)).is_err(), "{bad} went through");
            }
            assert_eq!(real_path(&project.join("up/new.mp4")).unwrap(), root.join("new.mp4"), "a question names the true place");
            assert!(real_path(&project.join("dangling")).is_err());
        }
        let mut policy = a.policy();
        policy.folders = vec![root.join("project-old")];
        a.set_policy(policy);
        assert!(a.check_path(&root.join("project-old/x.mp4")).is_ok());
        assert!(a.check_path(&project.join("media/a.mp4")).is_err(), "named folders replace the project folder");
    }

    #[test]
    fn a_question_that_is_asked_every_time_offers_no_always() {
        let a = Arc::new(Approvals::default());
        let asker = a.clone();
        let t = std::thread::spawn(move || {
            let every = Question { who: "Scout", scope: Scope::Destroy, what: "Replace the open project", detail: "", cost: None, origin: None, every_time: true };
            let once = asker.ask(every, NEVER);
            (once, asker.check("Scout", Scope::Files, "Write a file", "", None, NEVER))
        });
        let q = first(&a);
        assert!(!a.offers_always(q.id), "an answer to it is never kept");
        a.answer(q.id, true, true);
        let next = loop {
            match a.waiting().first() {
                Some(r) if r.id != q.id => break r.clone(),
                _ => std::thread::sleep(Duration::from_millis(2)),
            }
        };
        assert!(a.offers_always(next.id) && !a.offers_always(q.id));
        a.answer(next.id, true, false);
        let (every, plain) = t.join().unwrap();
        assert!(every.is_ok() && plain.is_ok());
        assert_eq!(a.rule("Scout", Scope::Destroy), Rule::Ask, "the always was not kept");
    }

    #[test]
    fn a_saved_allow_is_not_for_an_agent_without_a_key() {
        let a = Approvals::default();
        a.set_agent_rules("Cutter", BTreeMap::from([(Scope::Files, Rule::Allow), (Scope::Network, Rule::Deny)]));
        assert_eq!((a.rule("Cutter", Scope::Files), a.rule("Cutter", Scope::Network)), (Rule::Allow, Rule::Deny));
        a.set_unproven("Cutter");
        assert_eq!(a.rule("Cutter", Scope::Files), a.policy().rule(Scope::Files), "only the general rule holds for a bare name");
        assert_eq!(a.rule("Cutter", Scope::Network), Rule::Deny, "a saved never still holds");
    }
}
