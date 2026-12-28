//! What the tests of the whole window look at here.

use crate::App;
use crate::route::Route;
use crate::shell::Shell;
use crate::views::cases::Case;
use core_model::canvas::Kind;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn first(shell: &Shell) -> Route {
    shell.ws.boards.list().first().map_or(Route::Canvases, |s| Route::Canvas(s.info.id.clone()))
}

fn nothing(_: &mut Harness<'static, App>) {}

/// Chooses a card, so that the bar over it and its details are there.
fn choose(h: &mut Harness<'static, App>) {
    let shell = &mut h.state_mut().shell;
    let card = shell.ws.boards.open_boards().next().and_then(|board| {
        let card = board.nodes().find(|n| matches!(n.kind, Kind::Card { .. } | Kind::Sticky { .. }))?;
        Some(card.id.clone())
    });
    shell.reveal = card;
    h.run_steps(6);
}

pub fn cases() -> Vec<Case> {
    let case = |name, route, act| Case { name, route, act, reach: true, look: true };
    // Tab goes through the objects here, and F6 to the bars. The tests of the canvas walk both.
    let open = |name, act| Case { name, route: first, act, reach: false, look: true };
    vec![
        case("canvases", |_| Route::Canvases, nothing),
        case(
            "canvases-table",
            |_| Route::Canvases,
            |h| {
                h.get_by_label("Table").click();
                h.run_steps(4);
            },
        ),
        open("canvas", nothing),
        open("canvas-chosen", choose),
        open("canvas-details", |h| {
            choose(h);
            h.state_mut().shell.inspector = true;
            h.run_steps(4);
        }),
    ]
}
