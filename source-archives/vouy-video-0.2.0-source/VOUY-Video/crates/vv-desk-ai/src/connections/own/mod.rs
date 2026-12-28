//! The connections of the built-in AI, as the window sees them. The engine keeps and tries them (`vv_connect::ai::Book`).
//!
//! - `form`: one connection while it is set up or changed, without a window
//! - `setup`: runs what the form asks for, and looks for programs on this computer
//! - `page`: the section of the settings
//!
//! What is sent goes to the address of the connection, and only after a press of the person. Opening the page knocks on
//! the usual ports of this computer, with no key, to see which programs run here.

mod form;
mod page;
mod setup;
#[cfg(test)]
#[path = "../../../../vv-connect/tests/standin/mod.rs"]
mod standin;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext, Context, Entity, Global};
use vv_connect::ai::book::{LINK_FILE, Origin};
use vv_connect::ai::{Book, Connection, Entry, Protocol};

use crate::agents;
pub use page::Own;

/// What the page puts into the field for the budget of one job. Nothing is spent before the person took the number.
pub const SUGGESTED: u64 = 200_000;
/// How often the files are looked at, since the command line and other windows change them too.
const LOOK: Duration = Duration::from_secs(3);

/// The connections a person has, and the one that answers.
pub struct Links {
    book: Arc<Book>,
    list: Vec<Entry>,
    chosen: Option<String>,
    problem: Option<String>,
    stamp: Stamp,
}

type Stamp = [Option<(SystemTime, u64)>; 2];

struct Handle(Entity<Links>);

impl Global for Handle {}

pub fn links(cx: &mut App) -> Entity<Links> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(Links::new);
    cx.set_global(Handle(e.clone()));
    e
}

impl Links {
    fn new(cx: &mut Context<Self>) -> Self {
        let book = Arc::new(Book::open(agents::app(cx).credentials.clone()));
        let mut l = Self { book, list: vec![], chosen: None, problem: None, stamp: Stamp::default() };
        l.reload(cx);
        let book = l.book.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let book = book.clone();
                let now = cx.background_executor().spawn(async move { stamp(&book) }).await;
                let went = this.update(cx, |l, cx| {
                    if l.stamp != now {
                        l.reload(cx);
                    }
                });
                if went.is_err() {
                    return;
                }
            }
        })
        .detach();
        l
    }

    /// Reads everything again. Call it after each change.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.list = self.book.list().into_iter().filter(|e| e.origin != Origin::Preset).collect();
        self.problem = self.book.problem();
        self.chosen = self.book.chosen().map(|e| e.connection.name);
        self.stamp = stamp(&self.book);
        cx.notify();
    }

    pub fn book(&self) -> &Arc<Book> {
        &self.book
    }

    pub fn list(&self) -> &[Entry] {
        &self.list
    }

    /// What is wrong with a link file or the list, in words.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.list.iter().find(|e| e.connection.name.eq_ignore_ascii_case(name))
    }

    /// The connection that answers, or None while no one was chosen.
    pub fn answers(&self) -> Option<&Entry> {
        self.chosen.as_deref().and_then(|n| self.entry(n))
    }

    pub fn is_used(&self, name: &str) -> bool {
        self.answers().is_some_and(|e| e.connection.name.eq_ignore_ascii_case(name))
    }
}

fn stamp(book: &Book) -> Stamp {
    let link = book.link_file();
    ["connections.json", LINK_FILE].map(|f| std::fs::metadata(link.with_file_name(f)).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
}

/// The connection that answers now.
pub fn answers(cx: &mut App) -> Option<Entry> {
    links(cx).read(cx).answers().cloned()
}

/// Lets a connection answer from now on. One that cannot be used yet is not taken, and the reason comes back.
pub fn choose(name: &str, cx: &mut App) -> Result<(), String> {
    links(cx).update(cx, |l, cx| {
        l.entry(name).ok_or("This connection is gone.")?.ready()?;
        l.book.choose(name).map_err(|e| e.to_string())?;
        l.reload(cx);
        Ok(())
    })
}

/// A job ended. The engine keeps what it met, so the lists have to show it at once.
pub fn job_ended(cx: &mut App) {
    links(cx).update(cx, |l, cx| l.reload(cx));
}

/// "OpenAI, some-model". The name of the connection alone while there is no model.
pub fn called(e: &Entry) -> String {
    let c = &e.connection;
    if c.model.trim().is_empty() { c.name.clone() } else { format!("{}, {}", c.name, c.model) }
}

/// The host of an address, with its port when it has one.
pub fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.rsplit('@').next().unwrap_or(host).to_owned()
}

/// Where the requests of a connection go, in words.
pub fn whereto(c: &Connection) -> String {
    if c.protocol == Protocol::VouyApp { "the Vouy app on this computer".into() } else { host(&c.base()) }
}

/// Whether requests stay on this computer.
pub fn stays(c: &Connection) -> bool {
    c.protocol == Protocol::VouyApp || c.local()
}

/// One sentence about what goes where.
pub fn sent_to(e: &Entry) -> String {
    let to = whereto(&e.connection);
    if e.connection.protocol == Protocol::VouyApp {
        return format!("What you write and what its tools answer about the film go to {to}.");
    }
    let place = if stays(&e.connection) { format!("{to}, on this computer") } else { to };
    let frames = if e.connection.abilities.pictures == Some(false) { "words about" } else { "pictures of" };
    format!("What you write, what its tools answer about the film, and {frames} the frames it asks for go to {place}.")
}

/// The fault with these words is one that does not go away by itself.
pub fn lasts(e: &Entry, said: &str) -> bool {
    e.trouble.as_ref().is_some_and(|t| t.said == said && t.state.next() != vv_connect::ai::Next::Again)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fault_that_stays_leads_to_the_connection() {
        let entry = |state: &str| -> Entry {
            let mut v = serde_json::to_value(&vv_connect::ai::presets()[0].connection).unwrap();
            v["origin"] = "person".into();
            v["trouble"] = serde_json::json!({ "at": 1, "state": state, "said": "It said no." });
            serde_json::from_value(v).unwrap()
        };
        assert!(lasts(&entry("no_money"), "It said no.") && lasts(&entry("key_refused"), "It said no."));
        assert!(!lasts(&entry("broke_off"), "It said no.") && !lasts(&entry("too_many"), "It said no."), "the same may work in a moment");
        assert!(!lasts(&entry("no_money"), "You stopped it."), "an old fault did not end this job");
    }

    #[test]
    fn a_host_is_named_without_the_rest() {
        assert_eq!(host("https://api.example.com/v1/x?key=abc"), "api.example.com");
        assert_eq!(host("http://127.0.0.1:8080"), "127.0.0.1:8080");
        assert_eq!(host("https://me:secret@example.com/v1"), "example.com", "a name and a password stay out of sight");
    }
}
