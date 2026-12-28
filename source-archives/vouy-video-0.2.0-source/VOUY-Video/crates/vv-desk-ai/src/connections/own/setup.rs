//! Runs what the form asks for, on threads of its own, so that it goes on while the settings are closed.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, AppContext, Context, Entity, Global};
use vv_connect::ai::{self, Book, Entry, Group, KeyInfo, Next, Preset, Protocol, Start, State, Walk, preset, presets};

use super::form::{Doing, Form, Found, Step, Typed};
use super::links;
use crate::commands::complain;
use crate::{agents, prefs};

/// Where version 0.1 kept the id of the service that answered.
const OLD: &str = "assistant.service";

/// A program for language models that answers on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Here {
    pub preset: &'static Preset,
    pub models: usize,
}

#[derive(Default)]
pub struct Setup {
    pub form: Option<Form>,
    pub here: Vec<Here>,
    pub looking: bool,
    looked: bool,
    stop: Arc<AtomicBool>,
    /// Counts what was started, so that the result of something that was stopped is not taken.
    turn: u64,
    last: u64,
}

struct Handle(Entity<Setup>);

impl Global for Handle {}

pub fn setup(cx: &mut App) -> Entity<Setup> {
    if let Some(h) = cx.try_global::<Handle>() {
        return h.0.clone();
    }
    let e = cx.new(|_| Setup::default());
    cx.set_global(Handle(e.clone()));
    e
}

/// What there is to say about the key of a preset that has no connection yet.
fn key_of(book: &Book, p: &Preset) -> Option<KeyInfo> {
    book.key(p.name()).ok()
}

/// A name nobody uses yet: "OpenAI", then "OpenAI 2".
pub fn free_name(name: &str, taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.trim().eq_ignore_ascii_case(n));
    if !used(name) {
        return name.to_owned();
    }
    (2..).map(|i| format!("{name} {i}")).find(|n| !used(n)).unwrap_or_default()
}

/// Both steps on a thread: asks what the service has, and tries the model when there is one already.
fn walk(book: &Book, start: Option<Start>, name: &str, model: &str, go: &dyn Fn() -> bool) -> Result<Walk, String> {
    let begun = match start {
        Some(start) => {
            let walk = book.begin(&start, go).map_err(|e| e.to_string())?;
            let settled = walk.state.is_none() || walk.state == Some(State::NoModel);
            if !settled || model.is_empty() {
                return Ok(walk);
            }
            Some(walk)
        }
        None => None,
    };
    let mut walk = book.finish(name, model, go).map_err(|e| e.to_string())?;
    if walk.models.is_empty() {
        walk.models = begun.map(|b| b.models).unwrap_or_default();
    }
    Ok(walk)
}

impl Setup {
    fn next_id(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Shows a service that is not set up yet.
    pub fn fresh(&mut self, p: &'static Preset, cx: &mut Context<Self>) {
        self.stop(cx);
        let key = key_of(links(cx).read(cx).book(), p);
        let id = self.next_id();
        self.form = Some(Form::new(id, p, key));
        cx.notify();
    }

    /// Version 0.1 kept the service of the assistant in the settings. It is offered once more, to be tried.
    fn old(cx: &mut App) -> Option<(&'static Preset, String)> {
        let id = prefs::get(cx).note::<String>(OLD).filter(|s| !s.is_empty())?;
        let found = preset(&id).or_else(|| agents::app(cx).providers.iter().map(|p| p.info()).find(|i| i.id == id).and_then(|i| preset(&i.name)))?;
        Some((found, links(cx).read(cx).book().store().setting(&id, "chat_model").unwrap_or_default()))
    }

    pub fn from_before(&mut self, cx: &mut Context<Self>) {
        if self.form.is_some() || !links(cx).read(cx).list().is_empty() {
            return;
        }
        if let Some((p, model)) = Self::old(cx) {
            self.fresh(p, cx);
            self.edit(cx, |f| {
                f.model = model;
                f.found = Some(Found { state: Some(State::Stopped), said: format!("You used {} before. Try it once more.", p.name()), next: Next::Again, wait: None });
            });
        }
    }

    /// Shows a connection the person has.
    pub fn open(&mut self, name: &str, cx: &mut Context<Self>) {
        self.stop(cx);
        let l = links(cx);
        let l = l.read(cx);
        let Some(entry) = l.entry(name).cloned() else { return };
        let key = l.book().key(name).ok();
        let made_from = preset(&entry.preset).or_else(|| preset(name));
        let id = self.next_id();
        self.form = Some(Form::of(id, entry, made_from, key));
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        self.form = None;
        cx.notify();
    }

    pub fn edit(&mut self, cx: &mut Context<Self>, act: impl FnOnce(&mut Form)) {
        if let Some(f) = &mut self.form {
            act(f);
            cx.notify();
        }
    }

    pub fn is_open(&self, name: &str) -> bool {
        self.form.as_ref().is_some_and(|f| f.entry.is_some() && f.name().eq_ignore_ascii_case(name))
    }

    /// Does what the main button says. The key is not kept here: it goes to the engine, which puts it away.
    pub fn press(&mut self, name: &str, address: &str, key: &str, cx: &mut Context<Self>) {
        let Some(f) = &mut self.form else { return };
        if f.doing.is_some() {
            return;
        }
        let typed = Typed { address: address.to_owned(), key: !key.trim().is_empty() };
        let used = links(cx).read(cx).is_used(&f.name());
        let step = f.step(&typed, used);
        let kept = f.entry.as_ref().map(|e| e.connection.name.clone());
        let text = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
        let start = match step {
            Step::Ask => Some(Start {
                preset: f.preset.map(|p| p.name().to_owned()).or_else(|| kept.clone()).unwrap_or_default(),
                name: kept.clone().or_else(|| text(name)),
                address: text(address).filter(|_| f.asks_address()),
                protocol: None,
                key: text(key),
            }),
            Step::Try => None,
            Step::Use => return self.put_to_use(cx),
            _ => return,
        };
        let name = kept.or_else(|| text(name)).unwrap_or_else(|| f.name());
        let model = f.model.clone();
        f.doing = Some(if start.is_some() && model.is_empty() { Doing::Listing } else { Doing::Trying });
        f.found = None;
        self.run(start, name, model, cx);
    }

    /// Tries a connection that is kept once more, as it is.
    pub fn again(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_mut().filter(|f| f.doing.is_none()) else { return };
        let Some(e) = &f.entry else { return };
        let (name, model) = (e.connection.name.clone(), e.connection.model.clone());
        (f.doing, f.found) = (Some(Doing::Trying), None);
        self.run(None, name, model, cx);
    }

    /// Asks a connection for its models without another key, to choose another one.
    pub fn list_models(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.form else { return };
        f.picking = true;
        if f.models.is_some() || f.doing.is_some() {
            return cx.notify();
        }
        let Some(name) = f.entry.as_ref().map(|e| e.connection.name.clone()) else { return };
        f.doing = Some(Doing::Listing);
        self.turn += 1;
        let (turn, book) = (self.turn, links(cx).read(cx).book().clone());
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move { book.models(&name) }).await;
            this.update(cx, |s, cx| {
                let Some(f) = s.form.as_mut().filter(|_| s.turn == turn) else { return };
                f.doing = None;
                match list {
                    Ok(list) => f.models = Some(list),
                    Err(e) => {
                        f.models = Some(vec![]);
                        f.found = Some(Found { state: None, said: e.to_string(), next: Next::Model, wait: None });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn run(&mut self, start: Option<Start>, name: String, model: String, cx: &mut Context<Self>) {
        self.turn += 1;
        self.stop = Arc::default();
        let (turn, stop, book) = (self.turn, self.stop.clone(), links(cx).read(cx).book().clone());
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let done = walk(&book, start, &name, &model, &|| !stop.load(Ordering::Relaxed));
            let key = done.as_ref().ok().and_then(|w| book.key(&w.entry.connection.name).ok());
            tx.send((done, key)).ok();
        });
        cx.spawn(async move |this, cx| {
            let got = rx.await;
            this.update(cx, |s, cx| {
                links(cx).update(cx, |l, cx| l.reload(cx));
                let Some(f) = s.form.as_mut().filter(|_| s.turn == turn) else { return };
                match got {
                    Ok((Ok(walk), key)) => {
                        if links(cx).read(cx).entry(&walk.entry.connection.name).is_some() {
                            f.take(walk, key);
                        } else {
                            f.refuse(walk);
                        }
                    }
                    Ok((Err(why), _)) => {
                        f.doing = None;
                        f.found = Some(Found { state: None, said: why, next: Next::Again, wait: None });
                    }
                    Err(_) => {
                        f.doing = None;
                        f.found = Some(Found { state: None, said: "This program made a fault while it tried. Nothing was changed. Try again.".into(), next: Next::Again, wait: None });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Stops a trial. The page is free at once, also when the service is slow to let go.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop.store(true, Ordering::Relaxed);
        self.turn += 1;
        if let Some(f) = &mut self.form
            && f.doing.take().is_some()
        {
            f.found = Some(Found { state: Some(State::Stopped), said: "Stopped.".into(), next: Next::Again, wait: None });
            cx.notify();
        }
    }

    /// Keeps the limits and the prices, and lets the connection answer.
    fn put_to_use(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.form else { return };
        let Some(entry) = f.settled() else { return };
        let name = entry.connection.name.clone();
        let book = links(cx).read(cx).book().clone();
        let done = book.save(entry).map_err(|e| e.to_string());
        links(cx).update(cx, |l, cx| l.reload(cx));
        match done.and_then(|e| super::choose(&name, cx).map(|()| e)) {
            Ok(e) => {
                f.entry = Some(e);
                // A new key that was refused is over, now that the old one is in use.
                f.found = f.found.take().filter(|x| x.state == Some(State::Answers));
            }
            Err(why) => complain(why, cx),
        }
        cx.notify();
    }

    /// Removes a connection. Its key goes too, unless something else in the app uses it.
    pub fn remove(&mut self, name: &str, cx: &mut Context<Self>) {
        let book = links(cx).read(cx).book().clone();
        let shared = book.key(name).is_ok_and(|k| !k.also_for.is_empty());
        let key = if shared { Ok(()) } else { book.forget_key(name).map(|_| ()) };
        if let Err(e) = key.and_then(|()| book.remove(name)) {
            complain(e.to_string(), cx);
        }
        if self.is_open(name) {
            self.close(cx);
        }
        links(cx).update(cx, |l, cx| l.reload(cx));
        cx.notify();
    }

    /// Looks once which programs for language models answer on this computer. Nothing outside it is asked.
    pub fn look(&mut self, again: bool, cx: &mut Context<Self>) {
        if self.looking || (self.looked && !again) {
            return;
        }
        (self.looking, self.looked) = (true, true);
        let store = links(cx).read(cx).book().store().clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let asked: Vec<_> = presets()
                        .iter()
                        .filter(|p| p.group == Group::ThisComputer && p.connection.protocol != Protocol::VouyApp && p.connection.local())
                        .map(|p| {
                            let store = store.clone();
                            std::thread::spawn(move || ai::models(&p.connection, &store).ok().map(|m| Here { preset: p, models: m.len() }))
                        })
                        .collect();
                    asked.into_iter().filter_map(|t| t.join().ok().flatten()).collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                (s.here, s.looking) = (found, false);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// Programs that were found and are not set up yet.
pub fn offers<'a>(here: &'a [Here], list: &[Entry]) -> Vec<&'a Here> {
    let mut seen: Vec<String> = list.iter().map(|e| e.connection.base()).collect();
    here.iter()
        .filter(|h| {
            // Two programs can have the same usual address, and only one of them can be there.
            let base = h.preset.connection.base();
            let new = !seen.contains(&base);
            seen.push(base);
            new
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::standin::StandIn;
    use super::*;
    use serde_json::{Value, json};
    use vv_connect::credentials::Store;

    fn book(name: &str) -> Book {
        let dir = std::env::temp_dir().join(format!("vv-own-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        Book::open(Arc::new(Store::open_with_key_file(dir)))
    }

    fn start(address: &str, key: &str) -> Option<Start> {
        Some(Start { preset: "Another address".into(), name: Some("Mine".into()), address: Some(address.into()), protocol: None, key: Some(key.into()).filter(|k: &String| !k.is_empty()) })
    }

    /// A model that uses a tool when it is asked to and reads what is there.
    fn script(turns: Value) -> Value {
        json!({"key": "right-key", "strict_models": true, "models": [{"id": "maker/edits", "pictures": true, "context": 128_000, "output": 8000, "pricing": {"prompt": "0.000003", "completion": "0.000015"}}, {"id": "maker/talks"}], "turns": turns})
    }

    const READY: fn() -> Value = || json!({"calls": [{"tool": "ready", "input": {}}], "usage": {"input": 40, "output": 5}});

    #[test]
    fn a_wrong_key_is_not_kept_and_the_right_one_is_proved() {
        let (b, service) = (book("walk"), StandIn::start(script(json!([READY()]))));
        let on = || true;
        let bad = walk(&b, start(&service.address(), "wrong-key"), "Mine", "", &on).unwrap();
        assert_eq!((bad.state, bad.next), (Some(State::KeyRefused), Next::Key));
        assert!(!bad.said.contains("wrong-key") && !b.key("Mine").unwrap().kept, "{}", bad.said);
        let listed = walk(&b, start(&service.address(), "right-key"), "Mine", "", &on).unwrap();
        assert_eq!((listed.state, listed.next, listed.models.len()), (None, Next::Model, 2));
        assert_eq!(service.left(), 1, "nothing was sent to a model yet");
        assert!(!listed.entry.reached());
        let good = walk(&b, None, "Mine", "maker/edits", &on).unwrap();
        assert_eq!(good.state, Some(State::Answers), "{}", good.said);
        assert!(good.entry.reached() && b.key("Mine").unwrap().kept);
        let file = std::fs::read_to_string(b.link_file().with_file_name("connections.json")).unwrap();
        assert!(!file.contains("right-key") && !file.contains("wrong-key"), "no key stands in the list");
    }

    #[test]
    fn another_key_for_a_connection_that_has_a_model_is_tried_at_once() {
        let (b, service) = (book("again"), StandIn::start(script(json!([READY(), READY()]))));
        let on = || true;
        walk(&b, start(&service.address(), "right-key"), "Mine", "", &on).unwrap();
        walk(&b, None, "Mine", "maker/edits", &on).unwrap();
        let bad = walk(&b, start(&service.address(), "worse-key"), "Mine", "maker/edits", &on).unwrap();
        assert_eq!(bad.state, Some(State::KeyRefused));
        assert!(b.get("Mine").unwrap().reached(), "the key that works stays at work: {}", bad.said);
        let good = walk(&b, start(&service.address(), "right-key"), "Mine", "maker/edits", &on).unwrap();
        assert_eq!((good.state, good.models.len()), (Some(State::Answers), 2));
    }

    #[test]
    fn stopping_and_a_dead_address_say_so() {
        let (b, service) = (book("stop"), StandIn::start(script(json!([{"slow_ms": 5000, "text": "late"}]))));
        walk(&b, start(&service.address(), "right-key"), "Mine", "", &|| true).unwrap();
        let begun = std::time::Instant::now();
        let stopped = walk(&b, None, "Mine", "maker/edits", &|| begun.elapsed().as_millis() < 300).unwrap();
        assert_eq!(stopped.state, Some(State::Stopped), "{}", stopped.said);
        assert!(begun.elapsed().as_secs() < 4, "a slow service does not hold the person");
        assert!(!stopped.entry.reached());
        let dead = walk(&b, start("http://127.0.0.1:9/v1", ""), "Mine", "", &|| true).unwrap();
        assert!(matches!(dead.state, Some(State::NoAnswer | State::NotRunning)) && !dead.said.is_empty());
    }

    #[test]
    fn a_second_connection_gets_a_name_of_its_own() {
        let taken = ["OpenAI".to_owned(), "openai 2".into()];
        assert_eq!((free_name("OpenAI", &taken), free_name("Groq", &taken)), ("OpenAI 3".into(), "Groq".into()));
    }

    #[test]
    fn a_program_that_is_set_up_is_not_offered_again() {
        let mut local = presets().iter().filter(|p| p.group == Group::ThisComputer && p.connection.local());
        let (a, b) = (Here { preset: local.next().unwrap(), models: 2 }, Here { preset: local.next().unwrap(), models: 1 });
        let twin = a.clone();
        let here = [a, twin, b];
        assert_eq!(offers(&here, &[]).len(), 2, "one address is offered once");
        let mut v = serde_json::to_value(&here[0].preset.connection).unwrap();
        v["origin"] = "person".into();
        let entry: Entry = serde_json::from_value(v).unwrap();
        assert_eq!(offers(&here, &[entry]).len(), 1);
    }
}
