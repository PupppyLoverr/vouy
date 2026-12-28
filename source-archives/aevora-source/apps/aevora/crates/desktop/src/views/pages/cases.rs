//! What the tests of the whole window look at here.

use crate::app::App;
use crate::route::{Place, Route};
use crate::shell::Shell;
use crate::views::cases::Case;
use core_model::pages::Shelf;
use eframe::egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type H = Harness<'static, App>;

fn notes(_: &Shell) -> Route {
    Route::Shelf(Shelf::Notes, Place::All)
}

fn page(shell: &Shell) -> Route {
    let page = shell.ws.pages.find_title("Bed layout").or_else(|| shell.ws.pages.iter().next());
    Route::Page(page.expect("the example has pages").id.clone())
}

fn click(h: &mut H, label: &str) {
    let nodes = h.query_all_by_label(label);
    if let Some(node) = nodes.max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x)) {
        node.click();
    }
    h.run_steps(4);
}

pub fn cases() -> Vec<Case> {
    let case = |name, route, act| Case { name, route, act, reach: true, look: true };
    // Tab writes in a text, so it does not go on to what comes after it.
    let text = |name, route, act| Case { reach: false, ..case(name, route, act) };
    vec![
        case("notes-table", notes, |h| h.run_steps(2)),
        case("notes-columns", notes, |h| click(h, "Tags")),
        case("notes-gallery", notes, |h| click(h, "Gallery")),
        text("page-slash", page, |h| {
            h.get_by_label("Text of the page").focus();
            h.run_steps(2);
            h.key_press_modifiers(Modifiers::COMMAND, Key::End);
            h.key_press(Key::Enter);
            h.run_steps(2);
            h.event(Event::Text("/".into()));
            h.run_steps(4);
        }),
        text("page-history", page, |h| {
            click(h, "Inspector");
            click(h, "History");
        }),
        text("journal", |_| Route::Journal(None), |h| h.run_steps(2)),
    ]
}
