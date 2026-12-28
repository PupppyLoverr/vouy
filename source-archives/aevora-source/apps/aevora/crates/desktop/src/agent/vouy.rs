//! Connects this app to Vouy when the person asks for it. Vouy is another
//! program that can take seconds to answer, so it is asked on a thread.

use super::{guide, keys_of, revoke};
use crate::shell::Shell;
use bridge::connect::{self, Entry, Server, VouyStatus};
use bridge::grants::{Access, Grants, read_key};
use core_model::Id;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// The grant that Vouy uses, in the state of the workspace.
const GRANT: &str = "vouy_grant";
const NAME: &str = "Vouy";

/// What can be asked of the Vouy on this computer.
pub trait Host: Send + Sync {
    fn status(&self) -> VouyStatus;
    fn entry(&self) -> Result<Entry, String>;
    fn connect(&self, server: &Server) -> Result<(), String>;
    fn disconnect(&self) -> Result<bool, String>;
    /// Where it looks for skills.
    fn skills(&self) -> PathBuf;
}

struct Installed;

impl Host for Installed {
    fn status(&self) -> VouyStatus {
        // Tests of the window leave the Vouy of the person alone.
        if cfg!(test) { VouyStatus::Missing } else { connect::status_vouy() }
    }

    fn entry(&self) -> Result<Entry, String> {
        connect::vouy_entry()
    }

    fn connect(&self, server: &Server) -> Result<(), String> {
        connect::connect_vouy(server)
    }

    fn disconnect(&self) -> Result<bool, String> {
        connect::disconnect_vouy()
    }

    fn skills(&self) -> PathBuf {
        core_model::config::home().join(".vouy/skills")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Looking,
    Connecting,
    Leaving,
}

/// What Vouy said about itself and about this app.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub status: VouyStatus,
    /// The entry it has for this app, when it has one.
    pub entry: Option<Entry>,
}

/// How the work on the thread ended.
enum Did {
    Looked,
    Connected(Id),
    /// With the grant that was made for this and is of no use now.
    Failed(Option<Id>),
}

struct Heard {
    seen: Seen,
    did: Did,
    problem: Option<String>,
}

pub struct Vouy {
    host: Arc<dyn Host>,
    seen: Option<Seen>,
    work: Option<Work>,
    problem: Option<String>,
    answer: Option<Receiver<Heard>>,
}

impl Default for Vouy {
    fn default() -> Self {
        Self::with(Arc::new(Installed))
    }
}

/// How the connection is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Unknown,
    Missing,
    /// It is there and gives no answer that helps.
    Silent(String),
    TooOld(String),
    /// It knows nothing about this app.
    Ready(String),
    Connected(Id),
    /// It starts this app with a grant that this workspace does not have.
    Elsewhere,
    Problem(String),
}

impl Vouy {
    pub fn with(host: Arc<dyn Host>) -> Self {
        Self { host, seen: None, work: None, problem: None, answer: None }
    }

    pub fn work(&self) -> Option<Work> {
        self.work
    }

    pub fn skills(&self) -> PathBuf {
        self.host.skills()
    }

    /// Whether Vouy starts this app with this grant.
    pub fn uses(&self, grant: &Id) -> bool {
        self.seen.as_ref().and_then(|s| s.entry.as_ref()?.grant.as_ref()) == Some(grant)
    }
}

pub fn state(shell: &Shell) -> State {
    let vouy = &shell.agents.vouy;
    if let Some(problem) = &vouy.problem {
        return State::Problem(problem.clone());
    }
    let Some(seen) = &vouy.seen else { return State::Unknown };
    match (&seen.status, &seen.entry) {
        (VouyStatus::Missing, _) => State::Missing,
        (VouyStatus::Failed { problem }, _) => State::Silent(problem.clone()),
        (VouyStatus::TooOld { version }, _) => State::TooOld(version.clone()),
        (VouyStatus::Found { version, .. }, None) => State::Ready(version.clone()),
        (_, Some(entry)) => {
            let here = |id: &&Id| shell.agents.records.grants.iter().any(|g| g.id == **id);
            match (entry.grant.as_ref().filter(here), &entry.problem) {
                (Some(_), Some(problem)) => State::Problem(problem.clone()),
                (Some(grant), None) => State::Connected(grant.clone()),
                (None, _) => State::Elsewhere,
            }
        }
    }
}

/// The grant that Vouy had here last and that can be used again.
pub fn known_grant(shell: &Shell) -> Option<Id> {
    let id = shell.ws.state(GRANT).and_then(|v| v.as_str()).and_then(Id::parse)?;
    let usable = Grants::of(shell.ws.root()).active(&id).is_some() && read_key(&keys_of(shell), &id).is_some();
    usable.then_some(id)
}

/// Work that is still going on is finished first, so that Vouy is told one thing
/// after the other.
fn start(shell: &mut Shell, work: Work, job: impl FnOnce(&dyn Host) -> Heard + Send + 'static) {
    let (send, receive) = channel();
    let (ctx, host) = (shell.ctx.clone(), shell.agents.vouy.host.clone());
    let earlier = shell.agents.vouy.answer.take();
    let run = move || {
        let _ = earlier.map(|e| e.recv());
        let _ = send.send(job(&*host));
        ctx.request_repaint();
    };
    let vouy = &mut shell.agents.vouy;
    match std::thread::Builder::new().name("vouy".into()).spawn(run) {
        Ok(_) => (vouy.work, vouy.problem, vouy.answer) = (Some(work), None, Some(receive)),
        Err(error) => vouy.problem = Some(format!("Vouy could not be asked: {error}.")),
    }
}

/// Asks what Vouy knows about this app.
fn see(host: &dyn Host) -> (Seen, Option<String>) {
    let status = host.status();
    let connected = matches!(status, VouyStatus::Found { connected: true, .. });
    match connected.then(|| host.entry()).transpose() {
        Ok(entry) => (Seen { status, entry }, None),
        Err(problem) => (Seen { status, entry: None }, Some(problem)),
    }
}

/// Looks for Vouy, unless something is going on with it already.
pub fn look(shell: &mut Shell) {
    if shell.agents.vouy.work.is_none() {
        start(shell, Work::Looking, |host| {
            let (seen, problem) = see(host);
            Heard { seen, did: Did::Looked, problem }
        });
    }
}

/// Lets Vouy in with this access and tells it how to start this app. A grant
/// it had before is used again, so that its name stays the same.
pub fn connect(shell: &mut Shell, access: Access) -> Result<(), String> {
    let (root, keys) = (shell.ws.root().to_path_buf(), keys_of(shell));
    let grants = Grants::of(&root);
    let (id, made) = match known_grant(shell) {
        Some(id) => {
            grants.change(&id, |a| *a = access)?;
            (id, None)
        }
        None => {
            let id = grants.add(NAME, access, &keys)?.id;
            // Kept before Vouy answers, because the window may be gone by then.
            shell.ws.set_state(GRANT, id.as_str().into());
            (id.clone(), Some(id))
        }
    };
    shell.agents.records.forget();
    let server = Server::new(&root, &id);
    start(shell, Work::Connecting, move |host| {
        let connected = server
            .map_err(|e| format!("The program to start could not be found: {e}."))
            .and_then(|server| host.connect(&server));
        let (seen, problem) = see(host);
        match connected {
            Ok(()) => Heard { seen, did: Did::Connected(id), problem },
            Err(problem) => Heard { seen, did: Did::Failed(made), problem: Some(problem) },
        }
    });
    Ok(())
}

/// Takes its access away at once, then its entry for this app.
pub fn disconnect(shell: &mut Shell) {
    let entry = shell.agents.vouy.seen.as_ref().and_then(|s| s.entry.as_ref()?.grant.clone());
    for grant in entry.into_iter().chain(known_grant(shell)) {
        if Grants::of(shell.ws.root()).active(&grant).is_some() {
            revoke(shell, &grant);
        }
    }
    shell.ws.set_state(GRANT, serde_json::Value::Null);
    if let Err(problem) = guide::remove(&shell.agents.vouy.skills()) {
        shell.toasts.error(problem);
    }
    start(shell, Work::Leaving, |host| {
        let gone = host.disconnect();
        let (seen, problem) = see(host);
        Heard { seen, did: Did::Looked, problem: gone.err().or(problem) }
    });
}

/// Takes over what the thread found out.
pub fn hear(shell: &mut Shell) {
    let Some(answer) = &shell.agents.vouy.answer else { return };
    let heard = match answer.try_recv() {
        Ok(heard) => heard,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            let vouy = &mut shell.agents.vouy;
            (vouy.work, vouy.answer) = (None, None);
            vouy.problem = Some("Vouy could not be asked.".into());
            return;
        }
    };
    let vouy = &mut shell.agents.vouy;
    (vouy.work, vouy.answer, vouy.problem) = (None, None, heard.problem);
    let before = vouy.seen.replace(heard.seen).and_then(|s| s.entry?.grant);
    match heard.did {
        Did::Looked => {}
        Did::Connected(id) => {
            let old = before.filter(|old| *old != id && Grants::of(shell.ws.root()).active(old).is_some());
            if let Some(old) = old {
                revoke(shell, &old);
            }
        }
        Did::Failed(made) => {
            if let Some(id) = made {
                revoke(shell, &id);
            }
        }
    }
    shell.agents.records.forget();
}
