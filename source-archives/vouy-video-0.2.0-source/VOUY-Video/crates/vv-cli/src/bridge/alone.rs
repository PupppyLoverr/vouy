//! The own editor of the program, for the time without a window.

use super::{OWN, Router, Sent, lock};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, PipeWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use vv_tools::{AgentHost, App, Entry, Keeper};

pub struct Alone {
    pub number: u64,
    /// The answer to `initialize`.
    pub hello: Mutex<Value>,
    /// It goes on with a film that the agent made before.
    pub resumed: AtomicBool,
    to: Mutex<Option<PipeWriter>>,
    greeted: Mutex<Receiver<Value>>,
    /// None after the end.
    parts: Mutex<Option<Parts>>,
}

struct Parts {
    keeper: Keeper,
    threads: [JoinHandle<()>; 2],
}

impl Alone {
    pub fn begin(router: &Arc<Router>, number: u64, film: Option<String>) -> Result<Arc<Alone>, String> {
        let start = &router.start;
        let app = App::start(start.folders.clone(), false)?;
        app.set_listed(start.listed);
        (start.permit)(&app)?;
        app.servers.set_approvals(app.approvals.clone());
        app.servers.connect_all();
        let keeper = Keeper::new(&app);
        let resumed = film.is_some_and(|f| keeper.resume(&f));
        let host = AgentHost::with(app, Entry::One(start.agent.as_ref().map(|(card, _)| card.clone())));
        let pipe = || std::io::pipe().map_err(|e| e.to_string());
        let ((input, to), (from, output), (tell, greeted)) = (pipe()?, pipe()?, channel());
        let server = std::thread::spawn(move || {
            if let Err(e) = vv_mcp::serve_streams(host, input, output) {
                eprintln!("{e}");
            }
        });
        let router = Arc::downgrade(router);
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                let (Some(router), Ok(v)) = (router.upgrade(), serde_json::from_str::<Value>(&line)) else { continue };
                match v["id"].as_str() {
                    Some(id) if id == format!("{OWN}hello") && v.get("method").is_none() => drop(tell.send(v)),
                    _ => router.from(number, v),
                }
            }
        });
        let parts = Parts { keeper, threads: [server, reader] };
        Ok(Arc::new(Alone { number, hello: Mutex::default(), resumed: resumed.into(), to: Mutex::new(Some(to)), greeted: Mutex::new(greeted), parts: Mutex::new(Some(parts)) }))
    }

    pub fn write(&self, message: &Value) -> Sent {
        let line = format!("{message}\n");
        match lock(&self.to).as_mut().map(|to| to.write_all(line.as_bytes())) {
            Some(Ok(())) => Sent::Done,
            Some(Err(e)) => Sent::Not(e.to_string()),
            None => Sent::Not("it has ended".into()),
        }
    }

    /// Makes the client known, with what it said before.
    pub fn greet(&self, router: &Router) {
        for message in router.greeting() {
            self.write(&message);
            if message["method"] == "initialize" {
                let answer = lock(&self.greeted).recv_timeout(Duration::from_secs(20));
                *lock(&self.hello) = answer.unwrap_or_else(|_| json!({ "error": { "code": -32603, "message": "The editor did not start." } }));
            }
        }
    }

    pub fn note(&self) {
        if let Some(parts) = &*lock(&self.parts) {
            parts.keeper.note();
        }
    }

    /// Offers the film to the person. The answer names the offer.
    pub fn offer(&self) -> Option<String> {
        lock(&self.parts).as_ref()?.keeper.leave()
    }

    /// The agent comes back before the end. False when it has ended, or when the person has taken the film.
    pub fn back(&self) -> bool {
        let here = lock(&self.parts).as_ref().is_some_and(|parts| parts.keeper.back());
        self.resumed.fetch_or(here, SeqCst);
        here
    }

    /// Whether something still runs that takes longer than a call.
    pub fn busy(&self) -> bool {
        let parts = lock(&self.parts);
        let Some(parts) = &*parts else { return false };
        let s = &parts.keeper.app().session;
        s.jobs().iter().any(|j| !j.state.is_over()) || s.exports().iter().any(|e| !e.state.is_over() && e.held.is_none())
    }

    /// Ends the editor. What the agent made stays, for the person.
    pub fn end(&self) {
        let mut parts = lock(&self.parts);
        let Some(Parts { keeper, threads }) = parts.take() else { return };
        *lock(&self.to) = None;
        threads.into_iter().for_each(|t| drop(t.join()));
        keeper.app().servers.close();
        keeper.end();
    }
}
