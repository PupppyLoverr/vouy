use crate::app::{App, Cx, Pane, Panes, Route, Screen};
use crate::core::TaskState;
use crate::ui::{Node, div};

const SIDE: f32 = 336.;
const TASK: f32 = 518.;

fn chosen(app: &mut App) -> Option<String> {
    let seen = app.parts.get::<crate::screens::home::Seen>().task.clone();
    let rows = app.tasks();
    seen.or_else(|| rows.iter().find(|r| r.state == TaskState::Working).or(rows.first()).map(|r| r.id.clone()))
}

fn widths(app: &App) -> Vec<f32> {
    let w = app.room.w;
    if !app.wide() {
        return vec![0., w, 0.];
    }
    vec![SIDE, TASK, w - SIDE - TASK]
}

fn place(app: &App, route: &Route) -> Vec<(usize, Route)> {
    match route {
        Route::Task(id) if app.wide() => vec![(1, Route::Task(id.clone())), (2, Route::Review(id.clone()))],
        Route::Task(id) => vec![(1, Route::Task(id.clone()))],
        _ => Vec::new(),
    }
}

fn frame(cx: &mut Cx, kids: Vec<Node>) -> Node {
    let t = cx.t;
    let wide = cx.app.wide();
    let mut it = kids.into_iter();
    let (side, task, changes) = (it.next(), it.next(), it.next());
    let mut root = div().inset(0.).bg(if wide { t.side } else { t.bg });
    if !wide {
        return root.kids(task.map(|n| div().inset(0.).key("task").child(n.inset(0.))));
    }
    if let Some(n) = side {
        root = root.child(div().abs().left(0.).top(0.).bottom(0.).w(SIDE).clip().key("side").child(n.inset(0.)));
    }
    let mut main = div().abs().left(SIDE).top(0.).bottom(0.).right(0.).bg(t.bg).corners(38., 0., 0., 38.).clip().key("main");
    if let Some(n) = task {
        main = main.child(div().abs().left(0.).top(0.).bottom(0.).w(TASK).clip().key("task").child(n.inset(0.)));
    }
    if let Some(n) = changes {
        main = main.child(div().abs().left(TASK).top(0.).bottom(0.).right(0.).key("changes").child(n.inset(0.)));
    }
    root.child(main)
}

pub fn wide(route: &Route, app: &mut App) -> Option<Box<dyn Screen>> {
    if !app.wide() {
        return None;
    }
    let id = match route {
        Route::Tasks => chosen(app),
        Route::Task(id) => Some(id.clone()),
        _ => return None,
    };
    let (task, changes) = match &id {
        Some(id) => (Pane::new(Route::Task(id.clone())), Pane::new(Route::Review(id.clone()))),
        None => (Pane::new(Route::Tasks), Pane::of(Blank)),
    };
    Some(Box::new(Panes { panes: vec![Pane::new(Route::Side), task, changes], widths, place, frame }))
}

struct Blank;

impl Screen for Blank {
    fn view(&mut self, _: &mut Cx) -> Node {
        div()
    }
}
