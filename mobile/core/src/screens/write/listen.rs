use std::sync::Mutex;

use crate::app::{App, Cmd, Cx, Event, Need};

#[derive(Clone, Default)]
struct Ear {
    at: u32,
    key: String,
    base: String,
    last: String,
    sure: usize,
    done: bool,
}

static EAR: Mutex<Option<Ear>> = Mutex::new(None);

fn ear() -> std::sync::MutexGuard<'static, Option<Ear>> {
    EAR.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn steady(was: &str, now: &str, before: usize) -> usize {
    let a: Vec<&str> = was.split_whitespace().collect();
    let b: Vec<&str> = now.split_whitespace().collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let total = b.len();
    let kept = same.min(total.saturating_sub(1)).max(before.min(same));
    kept.min(total)
}

fn split(text: &str, sure: usize) -> (String, String) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let cut = sure.min(words.len());
    let head = words[..cut].join(" ");
    let tail = words[cut..].join(" ");
    match (head.is_empty(), tail.is_empty()) {
        (_, true) => (head, String::new()),
        (true, _) => (String::new(), tail),
        _ => (format!("{head} "), tail),
    }
}

pub fn state(key: &str) -> Option<(String, String)> {
    let e = ear();
    let e = e.as_ref().filter(|e| e.key == key)?;
    let sure = if e.done { usize::MAX } else { e.sure };
    let (head, tail) = split(&e.last, sure);
    let base = if e.base.is_empty() || e.base.ends_with(char::is_whitespace) { e.base.clone() } else { format!("{} ", e.base) };
    Some((format!("{base}{head}"), tail))
}

pub fn start(cx: &mut Cx, key: &str) {
    let base = cx.draft(key).text.clone();
    *ear() = Some(Ear { at: cx.at, key: key.into(), base, ..Default::default() });
    cx.blur();
    cx.tap(crate::app::Tap::Light);
    cx.cmd(Cmd::Listen { on: true });
    cx.dirty();
}

pub fn stop(cx: &mut Cx, key: &str, keep: bool) {
    let Some(e) = ear().take() else { return };
    cx.cmd(Cmd::Listen { on: false });
    if keep && e.key == key {
        cx.draft(key).text = kept(e);
    }
    cx.dirty();
}

fn kept(e: Ear) -> String {
    let words = e.last.split_whitespace().collect::<Vec<_>>().join(" ");
    match (e.base.trim_end().is_empty(), words.is_empty()) {
        (_, true) => e.base,
        (true, _) => words,
        _ => format!("{} {words}", e.base.trim_end()),
    }
}

pub fn reset() {
    *ear() = None;
}

pub fn pretend(key: &str, heard: &str, sure: usize) {
    *ear() = Some(Ear { at: 0, key: key.into(), base: String::new(), last: heard.into(), sure, done: false });
}

pub fn listening() -> bool {
    ear().is_some()
}

pub fn heard_into() -> Option<String> {
    ear().as_ref().map(|e| e.key.clone())
}

pub fn heard(event: &Event, app: &mut App) {
    let mut e = ear();
    let Some(ear) = e.as_mut() else { return };
    match event {
        Event::Heard { text, done } => {
            ear.sure = steady(&ear.last, text, ear.sure);
            ear.last = text.clone();
            ear.done = *done;
        }
        Event::Back => {
            let gone = e.take();
            drop(e);
            keep(app, gone);
            app.cmd(Cmd::Listen { on: false });
        }
        Event::HeardError { reason } => {
            let why = reason.clone();
            let gone = e.take();
            drop(e);
            keep(app, gone);
            app.sorry(why);
        }
        Event::Allowed { need: Need::Microphone | Need::Speech, yes: false } => {
            let gone = e.take();
            drop(e);
            keep(app, gone);
            crate::screens::settings::no_mic(app);
        }
        _ => return,
    }
    app.dirty();
}

pub fn left(app: &mut App, at: u32) {
    let gone = {
        let mut e = ear();
        if e.as_ref().is_none_or(|e| e.at != at) {
            return;
        }
        e.take()
    };
    keep(app, gone);
    app.cmd(Cmd::Listen { on: false });
}

fn keep(app: &mut App, gone: Option<Ear>) {
    if let Some(e) = gone {
        let key = e.key.clone();
        app.draft(&key).text = kept(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_settle_when_they_stop_changing() {
        assert_eq!(steady("", "give the", 0), 0);
        assert_eq!(steady("give the", "give the save button", 0), 2);
        assert_eq!(steady("give the save button", "give the save button a press", 2), 4);
        assert_eq!(steady("give the save", "give a", 2), 1);
    }

    #[test]
    fn split_keeps_a_space_between() {
        assert_eq!(split("give the save button", 2), ("give the ".into(), "save button".into()));
        assert_eq!(split("give", 5), ("give".into(), String::new()));
        assert_eq!(split("give", 0), (String::new(), "give".into()));
    }
}
