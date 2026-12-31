use crate::app::{App, Cx, Pane, Panes, Route, Screen};
use crate::core::TaskState;
use crate::ui::{Node, div, hex};

const SIDE: f32 = 336.;
const TASK: f32 = 518.;
const GAP: f32 = 14.;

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
    vec![SIDE, TASK, w - SIDE - TASK - GAP]
}

pub fn folder(app: &App, id: &str) -> Route {
    let cwd = app.tasks().into_iter().find(|r| r.id == id).map(|r| r.cwd).filter(|c| !c.is_empty()).or_else(|| app.task(id).map(|t| t.cwd()).filter(|c| !c.is_empty()));
    Route::Changes(cwd.unwrap_or_else(|| id.to_string()))
}

fn place(app: &App, route: &Route) -> Vec<(usize, Route)> {
    match route {
        Route::Task(id) => vec![(1, Route::Task(id.clone())), (2, folder(app, id))],
        Route::Changes(id) => vec![(2, Route::Changes(id.clone()))],
        _ => Vec::new(),
    }
}

fn frame(cx: &mut Cx, kids: Vec<Node>) -> Node {
    let t = cx.t;
    let wide = cx.app.wide();
    let w = cx.room.w;
    let mut it = kids.into_iter();
    let (side, task, changes) = (it.next(), it.next(), it.next());
    let mut root = div().inset(0.).bg(if wide { t.side } else { t.bg });
    if !wide {
        return root.kids(task.map(|n| div().inset(0.).key("task").child(n)));
    }
    if let Some(n) = side {
        root = root.child(div().abs().left(0.).top(0.).bottom(0.).w(SIDE).clip().key("side").child(n));
    }
    let card = if t.dark { hex(0x151515) } else { t.fill };
    let mut main = div().abs().left(SIDE).top(0.).bottom(0.).right(0.).bg(t.bg).corners(38., 0., 0., 38.).clip().key("main");
    if let Some(n) = task {
        main = main.child(div().abs().left(0.).top(0.).bottom(0.).w(TASK).clip().key("task").child(n));
    }
    if let Some(n) = changes {
        let cw = w - SIDE - TASK - GAP;
        main = main.child(div().abs().left(TASK).top(78.).bottom(GAP).w(cw).bg(card).round(16.).clip().key("changes").child(n));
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
        Route::Changes(id) if !id.starts_with('/') => Some(id.clone()),
        _ => return None,
    };
    let (task, changes) = match &id {
        Some(id) => (Pane::new(Route::Task(id.clone())), Pane::new(folder(app, id))),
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
