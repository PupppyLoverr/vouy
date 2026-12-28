//! The built-in AI and the questions of agents, as the rest of the window reaches them.
//!
//! - `talk`: the talk with the AI of a connection, and the job that runs
//! - `step`: what a step of that AI did, in plain words
//! - `words`: the marks in an answer
//! - `desk`: the questions of agents that wait
//! - `generate`: making media with a connected service
//!
//! What the person sees of an AI at work is in `control`.

pub mod desk;
mod generate;
pub mod step;
pub mod talk;
pub mod words;

use std::time::Instant;

use futures::StreamExt;
use gpui::{AnyWindowHandle, App, Global, IntoElement, Window};
use vv_core::control::ASSISTANT;

use crate::commands::command;
use crate::registry::Registry;
use crate::state::{Page, app};
use crate::ui::{Tone, icon, toast};
use crate::{agents, commands, connections, control};
use desk::{Waiting, desk, now};

pub fn register(r: &mut Registry) {
    crate::asks::assistant::answer(crate::asks::assistant::Answers { start, badge: |_| None, connected: |cx| talk::room(cx).read(cx).entry().is_some(), send });
    let editing = |cx: &App| app(cx).read(cx).page == Page::Editor;
    r.command(command("assistant.ask", "Ask the AI", "AI", "message", |window, cx| crate::asks::palette::ask(window, cx)).when(editing));
    r.command(command("assistant.generate", "Make a picture or a clip", "AI", "video-plus", generate::open).when(editing));
    r.command(command("assistant.stop", "Stop the answer of the AI", "AI", "stop", |_, cx| {
        talk::room(cx).update(cx, |r, cx| r.stop(cx));
    }));
}

/// What the parts of the app that run on other threads have to say.
enum News {
    Approvals,
    Servers,
    Browse(String),
    Question(Box<connections::Asked>),
}

/// Set once everything is connected to the window.
struct Hub {
    window: AnyWindowHandle,
}

impl Global for Hub {}

/// Connects the hand-overs, the approvals and the servers with the window. Call it when the window opens; more calls do
/// nothing.
pub fn start(window: &mut Window, cx: &mut App) {
    if cx.has_global::<Hub>() {
        return;
    }
    let tools = agents::app(cx);
    connections::load_rules(cx);
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let say = |news: fn() -> News| {
        let tx = tx.clone();
        move || _ = tx.unbounded_send(news())
    };
    tools.approvals.on_change(say(|| News::Approvals));
    tools.servers.on_change(say(|| News::Servers));
    tools.servers.set_approvals(tools.approvals.clone());
    let browse = tx.clone();
    tools.servers.set_browser(move |url| browse.unbounded_send(News::Browse(url.to_owned())).is_ok());
    tools.servers.set_ask(move |q| {
        let (answer, wait) = std::sync::mpsc::channel();
        tx.unbounded_send(News::Question(Box::new(connections::Asked { question: q, answer }))).ok();
        wait.recv().unwrap_or(vv_connect::client::Answer::Cancel)
    });
    cx.set_global(Hub { window: window.window_handle() });
    cx.spawn(async move |cx| {
        while let Some(first) = rx.next().await {
            let mut batch = vec![first];
            while let Ok(n) = rx.try_recv() {
                batch.push(n);
            }
            cx.update(|cx| hear(batch, cx));
        }
    })
    .detach();
    let servers = tools.servers.clone();
    std::thread::spawn(move || servers.connect_all());
    control::start(window, cx);
    refresh_questions(cx);
}

fn hear(batch: Vec<News>, cx: &mut App) {
    let handle = cx.global::<Hub>().window;
    if batch.iter().any(|n| matches!(n, News::Approvals)) {
        refresh_questions(cx);
    }
    if batch.iter().any(|n| matches!(n, News::Servers)) {
        let states = agents::app(cx).servers.states();
        desk(cx).update(cx, |d, cx| {
            for s in states {
                let name = connections::status_name(s.status);
                let text = if s.message.is_empty() || s.message == name { name.to_owned() } else { format!("{name}. {}", s.message) };
                let last = d.server_log.iter().rev().find(|l| l.1 == s.name);
                if last.is_none_or(|l| l.2 != text) {
                    d.server_log.push((now(), s.name, text));
                }
            }
            let extra = d.server_log.len().saturating_sub(400);
            d.server_log.drain(..extra);
            cx.notify();
        });
    }
    for n in batch {
        match n {
            News::Browse(url) => cx.open_url(&url),
            News::Question(q) => {
                handle.update(cx, |_, window, cx| connections::ask(*q, window, cx)).ok();
            }
            _ => {}
        }
    }
}

/// Takes over the questions that wait, and puts a new one before the person.
fn refresh_questions(cx: &mut App) {
    let list = agents::app(cx).approvals.waiting();
    let fresh = desk(cx).update(cx, |d, cx| {
        let fresh = list.iter().any(|r| !d.waiting.iter().any(|w| w.request.id == r.id));
        d.waiting = list
            .into_iter()
            .map(|r| {
                let since = d.waiting.iter().find(|w| w.request.id == r.id).map_or_else(Instant::now, |w| w.since);
                Waiting { request: r, since }
            })
            .collect();
        cx.notify();
        fresh
    });
    control::refresh(cx);
    if fresh {
        let handle = cx.global::<Hub>().window;
        // The window can be busy with an update of its own right now.
        cx.defer(move |cx| _ = handle.update(cx, |_, window, cx| control::questions::fresh(window, cx)));
    }
}

/// Shows what the AIs changed, or the steps and the talk.
pub fn show(changes: bool, window: &mut Window, cx: &mut App) {
    if changes { commands::run("assistant.activity", window, cx) } else { control::go_to_steps(cx) }
}

/// Puts the caret into the field of the bottom line, for a request.
pub fn write(_: Option<&str>, window: &mut Window, cx: &mut App) {
    crate::asks::palette::ask(window, cx);
}

/// Takes a request that was written in the field of the bottom line. It is itself a hand-over. False when it did not
/// begin: then the person reads why, and the field keeps the words.
fn send(text: String, selection: bool, _: &mut Window, cx: &mut App) -> bool {
    match control::request(&text, selection, cx) {
        Ok(()) => true,
        Err(why) => {
            toast(Tone::Info, why, cx);
            false
        }
    }
}

/// The name of whoever acts, as people read it.
pub fn who_name(who: &str) -> String {
    match who {
        ASSISTANT => "The built-in AI".into(),
        "" => "An agent".into(),
        w => w.to_owned(),
    }
}

/// The icon of an agent or of the built-in AI.
pub fn face(who: &str, size: f32, color: gpui::Hsla) -> impl IntoElement {
    icon(if who == ASSISTANT { "wand" } else { "robot" }, size, color)
}
