mod cards;
mod chat;
mod data;
mod demo;
mod list;
mod look;
mod maker;
mod mate;
mod say;
mod team;

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use super::Answer;
use crate::app::{App, Mode, Route, Screen, Style};
use crate::kit;
use crate::ui::{Node, Role, act, col, div, text};

static TYPE_NEXT: AtomicBool = AtomicBool::new(false);

pub fn type_next() {
    TYPE_NEXT.store(true, Ordering::Relaxed);
}

pub fn take_type_next() -> bool {
    TYPE_NEXT.swap(false, Ordering::Relaxed)
}

pub fn busiest(app: &mut App) -> serde_json::Value {
    use serde_json::json;
    if app.here().is_empty() {
        return json!(null);
    }
    let got = app.get::<data::Crew>("crew.list", json!({}));
    let Some(m) = got.data.as_ref().and_then(|c| c.mates.iter().find(|m| m.busy())) else { return json!(null) };
    let id = look::key(&m.id);
    let simple = app.style().crew == crate::app::CrewStyle::Simple;
    let picture = match (simple, m.ready && kit::known_crew(id)) {
        (true, _) => String::new(),
        (_, true) => format!("asset:crew-{id}"),
        _ => look::small_src(&m.fur, m.hats.head.as_ref()),
    };
    let tint = if simple { look::colour(m) } else { kit::crew_back(if m.ready { id } else { "" }, true) };
    let line = m.doing.clone().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| "Working".into());
    json!({"name": m.name, "picture": picture, "line": line, "tint": format!("{:06x}", tint.0 >> 8), "link": format!("vouy://crew/{id}")})
}

pub fn draft_key(app: &mut App, with: &str) -> String {
    format!("{}/{with}", app.here())
}

pub fn call(id: &str) -> Route {
    let bare = id.trim_start_matches("crew:");
    Route::Voice(Some(if bare == "everyone" { bare.to_string() } else { format!("crew:{bare}") }))
}

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Crew => Box::new(list::CrewList::default()),
        Route::Chat(id) => Box::new(chat::ChatScreen::new(id)),
        Route::Everyone => Box::new(chat::ChatScreen::new("everyone")),
        Route::Mate(id) => Box::new(mate::MatePage::new(id)),
        Route::NewMate => Box::new(maker::Maker::new(None)),
        Route::Team(id) => Box::new(team::TeamPage::new(id)),
        Route::NewTeam => Box::new(team::NewTeam::new(team::Plan::default())),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    demo::answer(op, ask)
}

pub fn reset() {
    demo::reset();
}

pub fn preview(name: &str, app: &mut App) -> bool {
    let chat = |id: &str| Route::Chat(format!("crew:{id}"));
    if name.starts_with('X') {
        demo::reset();
    }
    match name {
        "XCrew" => app.open(Route::Crew),
        "XCrewSimple" => {
            app.set_style(|s: &mut Style| s.crew = crate::app::CrewStyle::Simple);
            app.open(Route::Crew);
        }
        "XCrewL" => {
            app.set_style(|s: &mut Style| s.mode = Mode::Light);
            app.open(Route::Crew);
        }
        "XScout" => {
            app.open(Route::Crew);
            app.open(chat("scout"));
        }
        "XMaker" | "XCritic" | "XTester" | "XWriter" | "XKeeper" => {
            app.open(Route::Crew);
            app.open(chat(&name[1..].to_lowercase()));
        }
        "XCrewChat" => {
            app.open(Route::Crew);
            app.open(Route::Everyone);
        }
        "XMate" => {
            app.open(Route::Crew);
            app.open(Route::Mate("crew:scout".into()));
        }
        "XNewMate" => {
            app.open(Route::Crew);
            app.present(maker::Maker::example(), crate::app::How::Sheet);
        }
        "XTeam" => {
            app.open(Route::Crew);
            app.open(Route::Team(demo::TASK.into()));
        }
        "XNewTeam" => {
            app.open(Route::Crew);
            app.present(team::NewTeam::new(team::Plan::example()), crate::app::How::Sheet);
        }
        "XTalkWrite" => {
            demo::before_asking("crew:scout");
            app.draft("demo/crew:scout").text = "did anyone ask for it back?".into();
            app.keyboard = 302.;
            app.open(Route::Crew);
            app.open(chat("scout"));
        }
        "XMention" => {
            app.draft("demo/everyone").text = "ok, bring it back then @".into();
            app.keyboard = 302.;
            app.open(Route::Crew);
            app.open(Route::Everyone);
        }
        _ => return false,
    }
    true
}

pub fn panel(cx: &App, head: &str, inside: impl IntoIterator<Item = Node>) -> Node {
    let start = text(head).font(20., 27.).weight(600).track(-0.3).pad(20., 18., 12., 18.).role(Role::Header);
    let room = (cx.room.h - cx.room.top - 16. - cx.keyboard).max(200.);
    let body = crate::ui::scroll().key("panel-body").shrink(1.).min_h(0.).child(col().kids(inside));
    let side = kit::sheet_side(cx);
    let p = kit::thick(col().abs().left(side).right(side).bottom(8. + cx.keyboard).max_h(room).clip().pb(18.), &cx.t, 34.)
        .key("panel")
        .flag(act::PANEL)
        .child(start.shrink0())
        .child(body);
    div().child(kit::scrim(0.6, 6.)).child(p)
}

pub fn side(cx: &App) -> f32 {
    ((cx.room.w - 720.) / 2.).max(0.)
}

pub fn pair(left: Node, right: Node) -> Node {
    crate::ui::row().gap(8.).px(18.).child(left.grow(0.).shrink(1.).basis(140.).min_w(96.)).child(right.flex1().min_w(0.))
}

pub fn short_day(cx: &App, at: i64) -> String {
    let d = kit::date(cx, at);
    match kit::days_ago(cx, at) {
        0 => d.clock(),
        1..7 => d.weekday()[..3].to_string(),
        _ => format!("{} {}", d.date, &d.month_name()[..3]),
    }
}

pub fn divider_words(cx: &App, at: i64) -> String {
    let d = kit::date(cx, at);
    let sep = if kit::days_ago(cx, at) < 7 { " " } else { ", " };
    format!("{}{sep}{}", kit::day_name(cx, at), d.clock())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_starts_once() {
        take_type_next();
        type_next();
        assert!(take_type_next());
        assert!(!take_type_next());
    }
}
