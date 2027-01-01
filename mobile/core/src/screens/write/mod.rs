mod compose;
mod fake;
mod listen;
mod new;
mod pick;
mod place;
mod search;
mod send;
mod slash;

use serde_json::Value;

use super::Answer;
use crate::app::{App, Attached, Event, Route, Screen};

pub use compose::{Ask, composer, low};
pub use listen::{left, start as dictate};
pub use new::crew_place;
pub use send::{Ready, Up, needs_upload, plain, plan_first, prepare};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Write => Box::new(new::Write::default()),
        Route::Who => Box::new(pick::Who { key: new::KEY.into() }),
        Route::Attach(key) => Box::new(pick::Attach { key: key.clone(), wants: false }),
        Route::Model(key) => Box::new(pick::Model { key: key.clone(), again: false }),
        Route::Commands(key) => Box::new(pick::Commands { key: key.clone() }),
        Route::Search => Box::new(search::Search::default()),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    fake::mine(op, ask)
}

pub fn dictate_new(cx: &mut crate::app::Cx) {
    cx.open(Route::Write);
    listen::start(cx, new::KEY);
}

pub fn dictate_into(cx: &mut crate::app::Cx, start: impl FnOnce(&mut crate::app::Cx)) {
    start(cx);
    if cx.top_route() == Some(Route::Write) {
        listen::start(cx, new::KEY);
    }
}

pub fn dictate_search(cx: &mut crate::app::Cx, key: &str) {
    cx.draft(key).text.clear();
    listen::start(cx, key);
}

pub fn hush_search(cx: &mut crate::app::Cx) {
    if let Some(key) = listen::heard_into().filter(|k| k.starts_with("find:")) {
        listen::stop(cx, &key, false);
        cx.draft(&key).text.clear();
    }
}

pub type Heard<S> = std::sync::Arc<dyn Fn(&mut S, &mut crate::app::Cx, &str) + Send + Sync>;

pub fn hearing<S: Screen>(t: &crate::app::Theme, key: &str, done: Heard<S>) -> Option<crate::ui::Node> {
    use crate::ui::{level, rich, row, span};
    let (sure_words, live) = listen::state(key)?;
    let middle = if sure_words.trim().is_empty() && live.is_empty() {
        level(44, 3., t.info, t.faint).h(29.).w_full()
    } else {
        rich(vec![span(sure_words), span(live).color(t.muted)]).font(17., 24.).one_line().flex1().text_center()
    };
    let (k, k2) = (key.to_string(), key.to_string());
    let stop = compose::round(t, "close", "Cancel").does(move |cx| {
        listen::stop(cx, &k, false);
        cx.draft(&k).text.clear();
    });
    let keep = compose::sure(t, "check", "Use it", true).tap(move |s: &mut S, cx| {
        listen::stop(cx, &k2, true);
        let words = std::mem::take(&mut cx.draft(&k2).text);
        done(s, cx, &words);
    });
    Some(row().gap(8.).px(4.).child(stop).child(row().flex1().h(40.).px(6.).child(middle)).child(keep))
}

pub fn listening(key: &str) -> bool {
    listen::state(key).is_some()
}

pub fn picked_model(d: &crate::app::Draft) -> Option<String> {
    compose::pick(d, "model").and_then(|m| m.split_once('/')).map(|(_, m)| m.to_string()).filter(|m| !m.is_empty())
}

pub fn heard(event: &Event, app: &mut App) {
    listen::heard(event, app);
}

const SHOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/pictures/demo-shot.webp");

fn typing(app: &mut App, key: &str, words: &str) {
    app.draft(key).text = words.into();
    app.keyboard = 302.;
}

pub fn preview(name: &str, app: &mut App) -> bool {
    if let Some(dark) = name.strip_suffix("Light") {
        app.set_style(|s| s.mode = crate::app::Mode::Light);
        return preview(dark, app);
    }
    let key = new::KEY;
    listen::reset();
    match name {
        "XWrite" => {
            typing(app, key, "give the save button a press animation and fix the failing test");
            app.open(Route::Write);
        }
        "XWriteNew" => {
            typing(app, key, "");
            app.open(Route::Write);
        }
        "XWriteFiles" => {
            typing(app, key, "the save button feels dead when you press it. can you make it shrink a bit and spring back? the picture is how it looks now. then look at the failing test, i think it checks before the save has finished");
            let d = app.draft(key);
            d.plan = true;
            d.files = vec![
                Attached { name: "now.webp".into(), mime: "image/webp".into(), path: SHOT.into(), size: std::fs::metadata(SHOT).map_or(0, |m| m.len()) },
                Attached { name: "button.rs".into(), mime: send::REMOTE.into(), path: "/work/aurora/src/ui/button.rs".into(), size: 4010 },
                Attached { name: "save.rs".into(), mime: send::REMOTE.into(), path: "/work/aurora/tests/save.rs".into(), size: 1980 },
            ];
            app.open(Route::Write);
        }
        "XDictate" => {
            listen::pretend(key, "give the save button a press animation and fix the", 7);
            app.open(Route::Write);
        }
        "XWho" => {
            app.open(Route::Write);
            app.open(Route::Who);
        }
        "XAttach" => {
            app.open(Route::Home);
            app.open(Route::Attach(key.into()));
        }
        "XModel" => {
            app.open(Route::Home);
            app.open(Route::Model(key.into()));
        }
        "XCommands" => {
            typing(app, key, "/");
            app.open(Route::Write);
        }
        "XSearch" => {
            typing(app, search::KEY, "login");
            app.open(Route::Search);
        }
        _ => return false,
    }
    true
}
