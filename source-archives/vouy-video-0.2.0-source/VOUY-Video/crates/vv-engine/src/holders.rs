//! Agents that hold a part when the program ends hold it again at the next start, as agents that are away. Only the very
//! one that held it can go on with it: it is known by its key, or by the finger print of its connection, never by its name.

use crate::session::{Core, Session};
use crate::versions::{Holder, Holders};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use vv_core::control::{ASSISTANT, Agent, WorkState};
use vv_core::editor::PERSON;

/// The agents of this run that can be told from every other one.
#[derive(Default)]
pub(crate) struct Known {
    agents: Mutex<Vec<(Agent, String)>>,
    /// What was written last, with the film it is about.
    written: Mutex<(String, Holders)>,
}

impl Known {
    /// None is an agent of which only the name is known. It gets nothing back later.
    pub fn know(&self, a: &Agent, key: Option<&str>) {
        let mut all = self.agents.lock();
        all.retain(|x| x.0.id != a.id);
        all.extend(key.map(|k| (a.clone(), k.to_string())));
    }

    fn of(&self, who: &str) -> Option<(Agent, String)> {
        self.agents.lock().iter().find(|x| x.0.name == who).cloned()
    }
}

/// Stands for a connection wherever it is written down. Whoever reads it there cannot connect with it.
pub(crate) fn print(session: &str) -> String {
    Sha256::digest(session).iter().fold("print:".to_string(), |s, b| s + &format!("{b:02x}"))
}

impl Core {
    /// Writes down which agents hold a part now, when that changed.
    pub fn note_holders(&self) {
        let mut written = self.held.written.lock();
        let (uid, agents) = {
            let e = self.editor.lock();
            let live = e.control().jobs().iter().filter(|j| j.ended.is_none() && !j.done && !j.taken && j.who != ASSISTANT);
            let agents = live.filter_map(|j| {
                let (a, key) = self.held.of(&j.who)?;
                Some(Holder { job: j.id, name: a.name, key, proven: a.proven, waits: j.state() == WorkState::Asking, paused: j.paused })
            });
            (e.project().uid.clone(), agents.collect())
        };
        let now = (uid, Holders { session: self.session().into(), agents });
        if now.0.is_empty() || *written == now {
            return;
        }
        // Nothing was known of this film before, so there is nothing to put right.
        if now.1.agents.is_empty() && written.0 != now.0 {
            return;
        }
        if self.versions.write_held(&now.0, &now.1).is_ok() {
            *written = now;
        }
    }

    /// Another film came in, so the parts of the old one are the person's again.
    pub fn let_go(&self, old: &str) {
        let mut written = self.held.written.lock();
        if !old.is_empty() && written.0 == old && !written.1.agents.is_empty() {
            let _ = self.versions.write_held(old, &Holders { session: self.session().into(), agents: vec![] });
        }
        *written = Default::default();
    }
}

impl Session {
    /// The agents that held a part of this film when the program ended hold it again. They count as away until they come.
    ///
    /// A part stays with the person when they edited inside it, when another agent has the name now, or when no person is
    /// there to take it back.
    pub(crate) fn give_back(&self) {
        let core = self.core();
        if !self.person_present() {
            return;
        }
        let uid = self.project().uid.clone();
        let last = core.versions.read_held(&uid);
        if last.agents.is_empty() || last.session == core.session() || core.runs(&last.session) {
            return;
        }
        *core.held.written.lock() = (uid, last.clone());
        for h in last.agents {
            let known = core.held.of(&h.name);
            let again = self.held(PERSON, |e| {
                let c = e.control();
                let j = c.job(h.job).filter(|j| j.who == h.name && j.taken && j.holes.is_empty())?.clone();
                let here = c.agent(&h.name).cloned();
                if here.is_some() && known.as_ref().is_none_or(|k| k.1 != h.key) || c.job_of(&h.name).is_some() {
                    return None;
                }
                let c = e.control_mut();
                let a = if h.proven { c.admit(&h.name, Some(&h.key)) } else { c.admit_session(&h.name, &h.key) };
                if !here.is_some_and(|x| x.connected) {
                    c.gone(&a.name);
                }
                (a.name == h.name).then_some((a, j))
            });
            let Some((a, j)) = again else { continue };
            core.held.know(&a, Some(&h.key));
            if h.waits {
                // Its question ended with the program. It tells its plan again and waits for the yes, as at the beginning.
                let _ = self.hand_over(&h.name, j.part, Some(j.sequence), j.asks, &j.request);
            } else if self.hand_back(&h.name).is_ok() {
                // It never heard that the part was away.
                self.messages(&h.name);
            }
            if h.paused {
                self.pause(&h.name);
            }
        }
        core.note_holders();
    }
}
