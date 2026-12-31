mod archive;
mod data;
mod demo;
mod ext;
mod extras;
mod import;
mod memory;
mod pet;
mod runtime;
pub mod sheets;
mod today;
mod usage;

pub use pet::{lock_eyes, sample as sample_pet};

use serde_json::Value;

use super::Answer;
use crate::app::{App, Cx, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, Role, center, col, div, icon, input, row, text, white};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Extensions | Route::Connectors => Box::new(ext::Ext::new(0)),
        Route::Skills => Box::new(ext::Ext::new(1)),
        Route::Helpers => Box::new(ext::Ext::new(2)),
        Route::Hooks => Box::new(ext::Ext::new(3)),
        Route::Memory => Box::new(memory::Memory::default()),
        Route::Pet => Box::new(pet::Pet::default()),
        Route::Usage => Box::new(usage::Usage::default()),
        Route::Today => Box::new(today::Today::default()),
        Route::Archive => Box::new(archive::Archive::default()),
        Route::Runtime => Box::new(runtime::Runtime::default()),
        Route::Import => Box::new(import::Import::default()),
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
    let route = match name {
        "XExt" => Route::Extensions,
        "XSkills" => {
            demo::skills_as_designed();
            Route::Skills
        }
        "XHelpers" => Route::Helpers,
        "XHooks" => Route::Hooks,
        "XMcp" => Route::Extensions,
        "XMemory" => Route::Memory,
        "XPet" => Route::Pet,
        "XUsage" => Route::Usage,
        "XArchive" => Route::Archive,
        "XRuntime" => Route::Runtime,
        "XImport" => Route::Import,
        _ => return false,
    };
    app.open(Route::More);
    app.open(route);
    if name == "XMcp" {
        let own = ext::Own { name: "Rain data".into(), address: "https://rain.example.com/mcp".into(), project: Some("umbrella".into()), ask: true, ..Default::default() };
        app.present(own, How::Sheet);
    }
    true
}

pub fn heading(words: &str) -> Node {
    kit::title(words).px(24.).pb(18.)
}

pub fn label(t: &Theme, words: impl Into<String>, mt: f32) -> Node {
    row().mt(mt).px(24.).h(28.).items_end().color(t.muted).child(text(words.into()).font(16., 24.))
}

pub fn item(t: &Theme, left: Option<Node>, title: &str, sub: &str, right: Option<Node>, hair: f32, last: bool) -> Node {
    let words = col()
        .flex1()
        .child(text(title).font(17., 24.).weight(500).color(t.text).one_line())
        .when(!sub.is_empty(), |n| n.child(text(sub).font(15., 21.).color(t.muted).one_line()));
    let inside = row()
        .min_h(71.)
        .px(24.)
        .kids(left.map(|l| l.mr(16.)))
        .child(words)
        .kids(right.map(|r| row().ml(12.).shrink0().text_size(15.).color(t.muted).child(r)));
    div().child(inside).when(!last, |n| n.child(kit::hair(t, hair, 24.)))
}

pub fn glyph(t: &Theme, name: &str) -> Node {
    icon(name, 23.).color(t.text).shrink0()
}

pub fn icon_box(t: &Theme, inside: Node) -> Node {
    center().size(42.).shrink0().round(13.).bg(t.fill).color(t.text).child(inside)
}

pub fn bt(t: &Theme, words: &str, look: kit::Look) -> Node {
    let (bg, ink) = match look {
        kit::Look::Main => (t.text, t.bg),
        kit::Look::Fill => (t.fill2, t.text),
        kit::Look::Bad => (t.bad_bg, t.bad),
    };
    center().flex1().h(44.).px(8.).bg(bg).round(14.).role(Role::Button).child(text(words.to_string()).font(16., 22.).weight(500).color(ink).nowrap())
}

pub fn small(t: &Theme, words: &str) -> Node {
    center().h(36.).px(15.).shrink0().bg(t.fill2).round(18.).role(Role::Button).child(text(words).text_size(15.).track(0.).weight(500).color(t.text).nowrap())
}

pub fn chosen_bg(t: &Theme) -> crate::ui::Color {
    if t.dark { white(0.18) } else { crate::ui::hex(0xffffff) }
}

pub fn tabs<S: Screen>(t: &Theme, names: &[String], on: usize, auto: bool, pick: impl Fn(&mut S, &mut Cx, usize) + Clone + Send + Sync + 'static) -> Node {
    let kids: Vec<Node> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (picked, pick) = (i == on, pick.clone());
            let cell = if auto { center().grow(1.) } else { center().flex1() };
            cell.h(38.)
                .role(Role::Tab)
                .picked(picked)
                .say(name.clone())
                .when(picked, |n| n.bg(chosen_bg(t)).round(19.))
                .child(text(name.clone()).text_size(15.).when(!auto, |n| n.track(0.)).weight(500).color(if picked { t.text } else { t.muted }).one_line())
                .tap(move |s: &mut S, cx| pick(s, cx, i))
        })
        .collect();
    kit::glass(row().p(4.), t, 24.).kids(kids)
}

pub struct Pill<'a> {
    pub hint: &'a str,
    pub text: &'a str,
    pub search: bool,
    pub key: &'a str,
}

pub fn pill<S: Screen>(
    cx: &App,
    p: Pill,
    typed: impl Fn(&mut S, &mut Cx, &str) + Send + Sync + 'static,
    done: impl Fn(&mut S, &mut Cx) + Clone + Send + Sync + 'static,
) -> Node {
    let t = &cx.t;
    let typed: crate::screens::write::Heard<S> = std::sync::Arc::new(typed);
    let ear = format!("find:{}:{}", p.key, p.hint);
    if let Some(bar) = crate::screens::write::hearing(t, &ear, typed.clone()) {
        let bar = kit::tinted(row().h(48.), t, kit::pill_tint(t), 10., 24.).child(bar);
        return kit::foot(cx, "blue", div().child(bar).child(kit::tab_row(t, Tab::More)));
    }
    let left = if p.search {
        center().wh(44., 46.).child(icon("search", 22.))
    } else {
        let done = done.clone();
        center().wh(44., 46.).say("Add").role(Role::Button).child(icon("plus", 25.)).tap(move |s: &mut S, cx| done(s, cx))
    };
    let field = input(p.text, p.hint)
        .flex1()
        .font(17., 24.)
        .color(t.text)
        .hint_color(t.soft)
        .text_center()
        .key(p.key)
        .focus_now(false)
        .typed(move |s: &mut S, cx, w| typed(s, cx, w))
        .submit(move |s: &mut S, cx| done(s, cx));
    let mic = center().wh(44., 46.).say("Dictate").color(t.text).role(Role::Button).child(icon("mic", 23.)).does(move |cx| crate::screens::write::dictate_search(cx, &ear));
    let bar = kit::tinted(row().h(48.).px(4.), t, kit::pill_tint(t), 10., 24.).child(left).child(field).child(mic);
    kit::foot(cx, "blue", div().child(bar).child(kit::tab_row(t, Tab::More)))
}

pub fn oops(t: &Theme, why: &str, area: &'static str) -> Node {
    col().items_center().child(kit::failed(t, why)).child(small(t, "Try again").mt(16.).does(move |cx| cx.forget(area)))
}

pub fn state<T>(t: &Theme, got: &crate::app::Asked<T>, area: &'static str) -> Option<Node> {
    if got.data.is_some() {
        return None;
    }
    Some(match &got.error {
        Some(why) => oops(t, why, area),
        None => kit::loading(t),
    })
}

pub fn nothing(t: &Theme, head: &str, words: &str) -> Node {
    kit::empty(t, Mood::Idle, head, words)
}

pub fn has(hay: &str, q: &str) -> bool {
    let q = q.trim();
    q.is_empty() || hay.to_lowercase().contains(&q.to_lowercase())
}

pub fn plain_day(cx: &App, at: i64) -> String {
    match kit::days_ago(cx, at) {
        0 => "today".into(),
        1 => "yesterday".into(),
        _ => kit::day_name(cx, at),
    }
}

#[cfg(test)]
mod tests {
    use super::has;

    #[test]
    fn search_ignores_case_and_space() {
        assert!(has("Release notes", " release "));
        assert!(has("Anything", ""));
        assert!(!has("Gmail", "slack"));
    }
}
