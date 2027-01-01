mod call;
mod echo;
mod fake;
mod flock;
pub mod live;
mod look;
mod pick;
mod say;
mod screen;
mod speech;
mod tide;
mod tides;

use serde_json::Value;

use super::Answer;
use crate::app::{App, Event, How, Route, Screen};
use crate::ui::Node;
use call::{Ask, Call, Line, Phase, To};
pub use flock::start as start_flock;
pub use live::{RATES, Voice as VoiceSet};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Voice(want) => Box::new(screen::Voice { want: want.clone() }),
        Route::VoicePick => Box::new(pick::Pick),
        Route::Tides => Box::new(tides::Tides),
        Route::Tide(id) => Box::new(tide::Sheet::new(id.clone())),
        Route::Flock(id) => Box::new(flock::FlockScreen { id: id.clone() }),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    if op.starts_with("tides.") || op.starts_with("flock.") {
        fake::demo(op, ask)
    } else if op.starts_with("screen.") {
        look::demo(op, ask)
    } else {
        None
    }
}

pub fn heard(event: &Event, app: &mut App) {
    live::heard(event, app);
}

pub fn tick(app: &mut App) {
    live::tick(app);
    screen::ticking(app);
}

pub fn bar(app: &App) -> Option<Node> {
    screen::bar(app)
}

fn pretend(app: &App, to: To, name: &str, ago: i64, phase: Phase, said: &str) -> Call {
    let mut c = Call::new(to, app.now() - ago).0;
    c.phase = phase;
    c.said = said.into();
    live::pretend(c.clone(), name);
    c
}

fn with(f: impl FnOnce(&mut Call)) {
    if let Some(l) = live::live().as_mut() {
        f(&mut l.call);
    }
}

pub fn reset() {
    fake::reset();
    look::reset();
}

pub fn preview(name: &str, app: &mut App) -> bool {
    let vouy = To::Vouy(Some("demo/button".into()));
    match name {
        "XVoice" | "XVoiceMini" => {
            pretend(app, vouy, "aurora", 134, Phase::Listening, "");
            with(|c| {
                c.heard = "Have a look at the cards page and tell me what looks off".into();
                c.sure = "Have a look at the cards page and tell me".into();
            });
            if name == "XVoiceMini" {
                with(|c| {
                    c.heard.clear();
                    c.small = true;
                });
                app.open(Route::Tasks);
                app.open(Route::Task("demo/button".into()));
            } else {
                app.open(Route::Voice(None));
            }
        }
        "XVoice2" | "XVoicePick" => {
            pretend(app, vouy, "aurora", if name == "XVoice2" { 141 } else { 134 }, Phase::Speaking, "The third card is shorter because it has less text. Want me to fix it?");
            app.open(Route::Voice(None));
            if name == "XVoicePick" {
                app.open(Route::VoicePick);
            }
        }
        "XVoiceWork" => {
            pretend(app, vouy, "aurora", 168, Phase::Working, "They're the same height now. I'm running the tests.");
            with(|c| {
                c.busy = true;
                c.doing = Some("cargo test cards".into());
            });
            app.open(Route::Voice(None));
        }
        "XVoiceText" => {
            pretend(app, vouy, "aurora", 172, Phase::Working, "They're the same height now. I'm running the tests.");
            with(|c| {
                c.words = true;
                c.log = vec![
                    Line::You("Have a look at the cards page and tell me what looks off".into()),
                    Line::Did("Looked at your screen".into()),
                    Line::Said("The third card is shorter because it has less text. Want me to fix it?".into()),
                    Line::You("Yes please".into()),
                    Line::Did("Edited 1 file".into()),
                    Line::Said("They're the same height now.\nI'm running the tests.".into()),
                ];
            });
            app.open(Route::Voice(None));
        }
        "XVoiceAsk" => {
            pretend(app, vouy, "aurora", 185, Phase::Asking, "The tests pass. Can I push it to main?");
            with(|c| {
                c.ask = Some(Ask {
                    id: "push".into(),
                    question: c.said.clone(),
                    detail: "git push origin main".into(),
                    note: "You can just say yes".into(),
                    more: "1 commit".into(),
                    yes: "allow_once".into(),
                    no: "reject_once".into(),
                });
            });
            app.open(Route::Voice(None));
        }
        "XVoiceMute" => {
            pretend(app, vouy, "aurora", 220, Phase::Working, "");
            with(|c| c.muted = true);
            app.open(Route::Voice(None));
        }
        "XControl" => {
            pretend(app, vouy, "aurora", 150, Phase::Speaking, "This one. The other two have more text, so they're taller.");
            if let Some(l) = live::live().as_mut() {
                l.look.shown = true;
                l.look.since = app.now();
            }
            app.open(Route::Voice(None));
        }
        "XTalkTo" => {
            pretend(app, To::Mate("scout".into()), "Scout", 68, Phase::Speaking, "Mainly the yearly toggle. About 60% of visitors clicked it last month.");
            app.open(Route::Voice(None));
        }
        "XTalkAll" => {
            pretend(app, To::Everyone, "Everyone", 272, Phase::Speaking, "Login works on all three sizes. I'll try the yearly toggle next.");
            with(|c| c.who = Some("Tester".into()));
            app.open(Route::Voice(None));
        }
        "XTides" => app.open(Route::Tides),
        "XTide" => {
            app.open(Route::Tides);
            let mut s = tide::Sheet::new(None);
            s.prompt = "Check the open pull requests and tell me which ones need my review.".into();
            s.set(tide::Field::Repeat, "Weekdays");
            s.set(tide::Field::Project, "site");
            app.present(s, How::Sheet);
        }
        "XFlock" => app.open(Route::Flock(None)),
        _ => return false,
    }
    true
}
