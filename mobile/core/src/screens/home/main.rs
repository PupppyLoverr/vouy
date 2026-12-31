use serde::Deserialize;
use serde_json::json;

use crate::app::{App, Cx, Route, Screen, Theme, Wall};
use crate::core::{Connection, TaskRow, TaskState};
use crate::kit::{self, Pill, Tab};
use crate::ui::{Color, Mood, Node, Role, center, col, div, eyes, hex, rgba, row, space, spinner, text, white};

use super::{Seen, words};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Me {
    pub name: String,
}

#[derive(Default)]
pub struct Home {
    on_dark: bool,
}

pub fn away(cx: &mut App) -> bool {
    let here = cx.here();
    cx.servers().iter().find(|s| s.id == here).is_some_and(|s| matches!(s.line, Connection::Offline | Connection::Refused { .. }))
}

pub fn retry(cx: &mut Cx) {
    cx.core.on_foreground();
    cx.toast("Trying again");
}

pub fn chip(t: &Theme) -> Node {
    kit::glass(row().h(38.).pl(14.).pr(16.).gap(9.).text_size(15.).color(t.text).role(Role::Button), t, 19.)
        .child(spinner(15., t.wait, 2.))
        .child(text("Reconnecting").nowrap())
        .say("Reconnecting, try now")
        .does(retry)
}

pub fn photo_ink(wall: &Wall) -> Option<Color> {
    wall.photo.is_some().then_some(hex(0xece8ec))
}

fn band(cx: &App, wall: &Wall) -> Option<Node> {
    let h = cx.room.h;
    let full = |n: Node| n.abs().left(0.).right(0.).top(0.).h(h);
    match (&wall.photo, wall.name.as_str()) {
        (Some(_), _) => {
            let c = rgba(24, 14, 24, 1.);
            Some(full(div()).gradient(180., &[(230. / h, c.alpha(0.)), (335. / h, c.alpha(0.27)), (382. / h, c.alpha(0.27)), (470. / h, c.alpha(0.))]))
        }
        (None, "peaks" | "arches") => {
            let c = rgba(11, 11, 13, 1.);
            Some(full(div()).gradient(180., &[(250. / h, c.alpha(0.)), (325. / h, c.alpha(0.66)), (400. / h, c.alpha(0.66)), (620. / h, c.alpha(0.5)), (1., c.alpha(0.5))]))
        }
        (None, "vouy") if cx.t.dark => {
            let c = rgba(6, 10, 38, 1.);
            Some(div().abs().left(0.).right(0.).top(0.).h(150.).gradient(180., &[(0., c.alpha(0.34)), (0.4, c.alpha(0.28)), (1., c.alpha(0.))]))
        }
        _ => None,
    }
}

pub fn backdrop(cx: &mut App, wall: &Wall) -> Vec<Node> {
    let mut out: Vec<Node> = kit::wall(cx, wall).into_iter().collect();
    out.extend(band(cx, wall));
    out.extend(grain(wall));
    if cx.style().letters {
        out.push(letters(cx));
    }
    out
}

pub fn grain(wall: &Wall) -> Option<Node> {
    (wall.grain > 0.).then(|| div().inset(0.).clip().opacity(wall.grain.min(1.) * 0.6).child(crate::ui::tile("asset:wave-still-a", 390., 380., 0.).inset(0.)))
}

fn letters(cx: &mut App) -> Node {
    let t = cx.t;
    let drift = if cx.still { 0. } else { (cx.now() % 600) as f32 / 600. };
    let rows = ["vouy", "ouyv", "uyvo", "yvou"];
    let mut layer = div().inset(0.).clip().opacity(if t.dark { 0.05 } else { 0.06 }).key("letters");
    for (i, w) in rows.iter().enumerate() {
        let y = 120. + i as f32 * 170.;
        let x = -40. + (drift * 120. + i as f32 * 37.) % 120.;
        layer = layer.child(text(*w).abs().left(x).top(y).font(150., 150.).weight(600).track(-6.).color(t.text).nowrap());
    }
    layer
}

pub fn on_wall(wall: &Wall) -> bool {
    wall.photo.is_some() || !matches!(wall.name.as_str(), "plain" | "")
}

pub fn dock(cx: &App, on: Tab, hint: &str, wall: &Wall) -> Node {
    if !on_wall(wall) {
        return kit::dock(cx, on, hint);
    }
    let t = &cx.t;
    let base = if wall.photo.is_some() { rgba(16, 14, 24, 1.) } else { t.bg };
    let p = Pill { hint, search: false, last: None, to: Route::Write, key: "new" };
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(260.)
        .key("foot")
        .child(kit::foot_soft(232., base))
        .child(kit::wave(cx, "blue"))
        .child(div().abs().left(kit::EDGE + kit::read_side(cx)).right(kit::EDGE + kit::read_side(cx)).bottom(kit::low(cx)).child(kit::pill(t, p)).child(kit::tab_row(t, on)))
}

fn card(t: &Theme, r: &TaskRow, two: bool, wall: bool, ink: Color) -> Node {
    let line = if t.dark { white(0.08) } else { rgba(0, 0, 0, 0.06) };
    let (front, back) = match (wall, t.dark) {
        (true, true) => (rgba(38, 38, 42, 0.72), rgba(38, 38, 42, 0.72)),
        (true, false) => (white(0.78), white(0.78)),
        (false, true) => (hex(0x1b1b1c), hex(0x151516)),
        (false, false) => (t.fill, t.bub),
    };
    let behind = div()
        .abs()
        .left(18.)
        .right(18.)
        .top(66.)
        .h(12.)
        .bg(back)
        .corners(0., 0., 18., 18.)
        .edge(0., 1., 1., 1., line)
        .when(wall, |n| n.opacity(0.7));
    let words = col()
        .flex1()
        .child(text(r.title.clone()).font(17., 23.).weight(500).one_line())
        .child(text(words::wants(r)).font(15., 21.).color(ink).one_line());
    let face = eyes(Mood::Need, 36.).color(kit::mood_color(t, Mood::Need));
    let front = row()
        .abs()
        .left(0.)
        .right(0.)
        .top(0.)
        .h(67.)
        .gap(14.)
        .px(18.)
        .bg(front)
        .round(20.)
        .border(1., if t.dark { line } else { rgba(0, 0, 0, 0.07) })
        .when(!t.dark && !wall, |n| n.shadow(0., 6., 20., 0., rgba(0, 0, 0, 0.05)))
        .role(Role::Button)
        .child(face)
        .child(words)
        .child(kit::chev(t))
        .does(open_task(&r.id));
    div().h(78.).key(&r.id).when(two, |n| n.child(behind)).child(front)
}

pub fn open_task(id: &str) -> impl Fn(&mut Cx) + Send + Sync + 'static {
    let id = id.to_string();
    move |cx| {
        let id = id.clone();
        cx.parts.set::<Seen>(|s| s.task = Some(id.clone()));
        cx.open(Route::Task(id));
    }
}

impl Screen for Home {
    fn open(&mut self, cx: &mut Cx) {
        let here = cx.here();
        if let Some(s) = cx.servers().into_iter().find(|s| s.id == here && !s.agreed) {
            cx.app.open(Route::Confirm(s.id));
        }
    }

    fn dark(&self, cx: &App) -> bool {
        cx.t.dark || self.on_dark
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let style = cx.style();
        self.on_dark = crate::app::dark_wall(&style.wall);
        if !self.on_dark || cx.t.dark {
            return self.page(cx);
        }
        let was = cx.t;
        cx.t = was.as_dark();
        let page = self.page(cx);
        cx.t = was;
        page
    }
}

impl Home {
    fn page(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let style = cx.style();
        let wall = style.wall.clone();
        let name = cx.get::<Me>("team.me", json!({})).data.map(|m| m.name.clone());
        let here = cx.here();
        let mut open: Vec<TaskRow> =
            cx.rows().iter().filter(|r| r.server == here && !r.more.archived && matches!(r.state, TaskState::Waiting | TaskState::Working)).cloned().collect();
        words::open_first(&mut open);
        let need: Vec<&TaskRow> = open.iter().filter(|r| r.state == TaskState::Waiting).collect();
        let hour = kit::date(cx, cx.now()).hour;
        cx.again(60_000);
        let shown_wall = on_wall(&wall);
        let ink = photo_ink(&wall).unwrap_or(t.muted);
        let lost = cx.servers().into_iter().any(|s| s.id == here && s.trouble.is_some()) && cx.tasks().iter().all(|r| r.server != here);
        let quiet = away(cx).then(|| cx.servers().into_iter().find(|s| s.id == here)).flatten().filter(|_| open.is_empty());
        let (sub, to) = match (need.is_empty(), lost) {
            _ if quiet.is_some() => (words::silent(&quiet.map(|s| s.name).unwrap_or_default()), Route::Tasks),
            (true, true) => (words::LOST.to_string(), Route::Tasks),
            (true, false) => (words::working(open.len()), Route::Tasks),
            (false, _) => (words::waiting(need.len()), Route::Needs),
        };
        let top = ((cx.room.h - 844.) * 0.5 + 268.).max(cx.room.top + 80.);
        let greet = col()
            .abs()
            .left(24.)
            .right(24.)
            .top(top)
            .items_center()
            .text_center()
            .font(20., 29.)
            .track(-0.2)
            .child(eyes(Mood::Work, 66.).color(t.text).mb(24.).say("Vouy"))
            .child(text(words::hello(hour, name.as_deref())).one_line())
            .child(text(sub).color(ink).one_line().role(Role::Button).go(to));
        let w = (cx.room.w - 40.).min(520.);
        let stack = need.first().map(|r| div().abs().left((cx.room.w - w) / 2.).w(w).top(top + 132.).child(card(&t, r, need.len() > 1, shown_wall, ink)));
        let circle = |icon: &str, label: &str| {
            let n = kit::circ(&t, icon, label);
            if wall.photo.is_some() { n.fill(crate::ui::Fill::Glass { tint: white(0.14), blur: 10., rim: true, light: false }) } else { n }
        };
        let mid = if away(cx) { center().flex1().child(chip(&t)) } else { space() };
        let bar = row()
            .abs()
            .left(16.)
            .right(16.)
            .top(cx.room.top)
            .gap(10.)
            .key("top")
            .child(circle("menu", "Projects and tasks").go(Route::Side))
            .child(mid)
            .child(circle("wave", "Talk").go(Route::Voice(None)));
        div()
            .bg(t.bg)
            .color(t.text)
            .kids(backdrop(cx, &wall))
            .child(greet)
            .kids(stack)
            .child(dock(cx, Tab::Home, "Tell Vouy", &wall))
            .child(bar)
    }
}
