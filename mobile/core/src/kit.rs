use std::sync::atomic::{AtomicBool, Ordering};

use crate::app::{App, CrewStyle, Cx, Route, Screen, Theme};
use crate::ui::{
    Color, Fill, Mood, Node, Role, Span, act, black, center, col, div, eyes, hex, icon, image, rgba, rich, row, scroll, span, space,
    spinner, text, tile, toggle, web, white,
};

pub const EDGE: f32 = 20.;
pub const READ: f32 = 720.;

pub fn glass(n: Node, t: &Theme, r: f32) -> Node {
    tinted(n, t, t.tint, 10., r)
}

pub fn thick(n: Node, t: &Theme, r: f32) -> Node {
    tinted(n, t, t.thick, 26., r)
}

pub fn tinted(n: Node, t: &Theme, tint: Color, blur: f32, r: f32) -> Node {
    if t.solid {
        return n.bg(if t.dark { hex(0x2c2c2e) } else { hex(0xececef) }).round(r);
    }
    n.fill(Fill::Glass { tint, blur, rim: true, light: !t.dark }).round(r)
}

fn glyph(name: &str, size: f32) -> Node {
    if name == "back" { icon("chevron-right", size).turn(180.) } else { icon(name, size) }
}

pub fn circ(t: &Theme, name: &str, label: &str) -> Node {
    let face = glyph(name, if name == "back" { 25. } else if name == "menu" { 23. } else { 22. });
    glass(center().size(44.).shrink0().color(t.text).say(label).role(Role::Button), t, 22.).child(face)
}

pub fn back(t: &Theme) -> Node {
    circ(t, "back", "Back").does(|cx| cx.back())
}

pub fn close(t: &Theme) -> Node {
    circ(t, "close", "Close").does(|cx| cx.back())
}

pub fn side(t: &Theme) -> Node {
    circ(t, "menu", "Projects and tasks").go(Route::Side)
}

pub fn part(name: &str, label: &str) -> Node {
    center().wh(45., 44.).say(label).role(Role::Button).child(icon(name, if name == "menu" { 23. } else { 22. }))
}

pub fn clus(t: &Theme, parts: impl IntoIterator<Item = Node>) -> Node {
    glass(row().h(44.).px(4.).shrink0().color(t.text), t, 22.).kids(parts)
}

pub fn top(cx: &App, left: Node, title: &str, sub: &str, right: Option<Node>) -> Node {
    let t = &cx.t;
    let words = if title.is_empty() {
        space()
    } else {
        col().flex1().px(2.).child(text(title).font(16., 20.).weight(600).one_line()).when(!sub.is_empty(), |n| {
            n.child(text(sub).font(13., 17.).color(t.muted).one_line())
        })
    };
    row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(left).child(words).kids(right)
}

pub fn edge(cx: &App) -> f32 {
    if cx.pane { 24. } else { EDGE }
}

pub fn hi(words: impl Into<String>, size: f32) -> Node {
    text(words.into()).font(size, (size * 1.06).round()).weight(600).track(-0.022 * size).balance().lines(3).role(Role::Header)
}

pub fn title(words: impl Into<String>) -> Node {
    hi(words, 26.)
}

pub fn top_fade(cx: &App) -> Node {
    let (t, h) = (&cx.t, cx.room.top + 69.);
    let strip = |n: Node| n.abs().left(0.).right(0.).top(0.).h(h);
    div()
        .abs()
        .left(0.)
        .right(0.)
        .top(0.)
        .h(h)
        .child(strip(div()).blur(5.).fade(180., &[(0., 1.), (0.6, 1.), (1., 0.)]))
        .child(strip(div()).gradient(180., &[(0., t.bg.alpha(0.96)), (0.72, t.bg.alpha(0.9)), (1., t.bg.alpha(0.))]))
}

pub fn wave(cx: &App, name: &str) -> Node {
    let name = if name == "blue" { cx.t.wave } else { name };
    let (a, b) = if cx.t.dark { (0.8, 0.42) } else { (0.5, 0.28) };
    let strip = |side: &str, drift: f32, o: f32| {
        tile(format!("asset:wave-{name}-{side}"), 390., 260., drift).abs().left(0.).right(0.).bottom(-56.).h(260.).opacity(o)
    };
    div().abs().left(0.).right(0.).bottom(0.).h(204.).child(strip("a", 390. / 31., a)).child(strip("b", -390. / 47., b))
}

pub fn low(cx: &App) -> f32 {
    if cx.keyboard > 0. { cx.keyboard + 12. } else { (cx.room.bottom - 9.).max(24.) }
}

pub fn foot_fade(cx: &App, high: f32) -> Node {
    let (t, h) = (&cx.t, high.max(232.) - 26.);
    div().abs().left(0.).right(0.).bottom(0.).h(h).gradient(0., &[(0., t.bg), (0.87, t.bg), (1., t.bg.alpha(0.))])
}

pub fn foot_soft(high: f32, color: Color) -> Node {
    div().abs().left(0.).right(0.).bottom(0.).h(high.max(232.)).gradient(0., &[(0., color), (0.46, color), (1., color.alpha(0.))])
}

pub fn foot(cx: &App, wave_name: &str, inside: Node) -> Node {
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(260.)
        .key("foot")
        .child(foot_fade(cx, 232.))
        .child(wave(cx, wave_name))
        .child(div().abs().left(EDGE + read_side(cx)).right(EDGE + read_side(cx)).bottom(low(cx)).child(inside))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Tasks,
    Crew,
    More,
}

pub fn tab_row(t: &Theme, on: Tab) -> Node {
    let one = |tab: Tab, label: &str, to: Route| {
        let picked = on == tab;
        let c = if picked { t.text } else { t.muted };
        let face = match tab {
            Tab::Home => icon(if picked { "home-active" } else { "home" }, 24.),
            Tab::Tasks => mark(29.),
            Tab::Crew => icon(if picked { "crew-active" } else { "crew" }, 25.),
            Tab::More => icon(if picked { "grid-active" } else { "grid" }, 23.),
        };
        let face = if TAB_NAMES.load(Ordering::Relaxed) {
            col().items_center().gap(1.).child(face).child(text(label).font(11., 13.).weight(500))
        } else {
            face
        };
        let bg = if t.dark { hex(0x1f1f21) } else { t.fill2 };
        center().wh(66., 42.).color(c).say(label).role(Role::Tab).picked(picked).when(picked, |n| n.bg(bg).round(21.)).child(face).go(to)
    };
    let crew = TAB_CREW.load(Ordering::Relaxed) || on == Tab::Crew;
    row().middle().gap(12.).mt(11.).child(one(Tab::Home, "Home", Route::Home)).child(one(Tab::Tasks, "Tasks", Route::Tasks)).when(crew, |n| {
        n.child(one(Tab::Crew, "Crew", Route::Crew))
    }).child(one(Tab::More, "More", Route::More))
}

pub fn mark(w: f32) -> Node {
    crate::ui::picture(crate::ui::shape::icon("eyes"), w, (w * 0.36).floor())
}

pub fn pill_tint(t: &Theme) -> Color {
    if t.dark { rgba(26, 26, 29, 0.74) } else { white(0.82) }
}

pub struct Pill<'a> {
    pub hint: &'a str,
    pub search: bool,
    pub last: Option<Node>,
    pub to: Route,
    pub key: &'a str,
}

pub fn pill(t: &Theme, p: Pill) -> Node {
    let left = if p.search {
        center().wh(44., 46.).child(icon("search", 22.))
    } else {
        center().wh(44., 46.).say("Add").child(icon("plus", 25.)).go(Route::Attach(p.key.into()))
    };
    let pad = if p.last.is_some() { 40. } else { 0. };
    let words = text(p.hint).font(17., 24.).color(t.soft).text_center().one_line().flex1().pl(pad).go(p.to);
    let mic = center().wh(44., 46.).say("Dictate").color(t.text).child(icon("mic", 23.)).does(crate::screens::write::dictate_new);
    tinted(row().h(48.).px(4.), t, pill_tint(t), 10., 24.).child(left).child(words).child(mic).kids(p.last)
}

pub fn stop_mark() -> Node {
    div().size(13.).round(4.)
}

pub fn dock(cx: &App, on: Tab, hint: &str) -> Node {
    let t = &cx.t;
    let p = Pill { hint, search: false, last: None, to: Route::Write, key: "new" };
    let top = crate::screens::call_bar(cx).unwrap_or_else(|| pill(t, p));
    foot(cx, "blue", div().child(top).child(tab_row(t, on)))
}

pub fn dock_search(cx: &App, on: Tab, hint: &str) -> Node {
    let t = &cx.t;
    let p = Pill { hint, search: true, last: None, to: Route::Search, key: "new" };
    let top = crate::screens::call_bar(cx).unwrap_or_else(|| pill(t, p));
    foot(cx, "blue", div().child(top).child(tab_row(t, on)))
}

pub fn tabs_only(cx: &App, on: Tab) -> Node {
    let t = &cx.t;
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(122.)
        .key("foot")
        .gradient(0., &[(0., t.bg), (0.7, t.bg), (1., t.bg.alpha(0.))])
        .child(div().abs().left(EDGE + read_side(cx)).right(EDGE + read_side(cx)).bottom(low(cx)).child(tab_row(t, on)))
}

pub fn page(cx: &App, list: Node, over: impl IntoIterator<Item = Node>) -> Node {
    div().bg(cx.t.bg).child(list).child(top_fade(cx)).kids(over)
}

pub fn list(cx: &App, head: &str, bottom: f32, kids: impl IntoIterator<Item = Node>) -> Node {
    let body = col().pt(cx.room.top + 69.).pb(bottom).when(!head.is_empty(), |n| n.child(title(head).px(24.).pb(10.))).kids(kids);
    scroll().inset(0.).key("list").child(column(body))
}

pub fn column(body: Node) -> Node {
    col().items_center().child(body.w_full().max_w(READ))
}

pub fn read_side(cx: &App) -> f32 {
    ((cx.room.w - READ) / 2.).max(0.)
}

pub fn chev(t: &Theme) -> Node {
    icon("chevron-right", 17.).color(t.faint).mr(-5.)
}

pub fn chev_down(t: &Theme) -> Node {
    icon("chevron-down", 17.).color(t.faint).mr(-3.)
}

pub fn val(t: &Theme, v: impl Into<String>) -> Node {
    row().shrink0().child(text(v.into()).mr(6.)).child(chev(t))
}

pub fn tog(t: &Theme, on: bool) -> Node {
    toggle(on, hex(0x34c759), t.fill2)
}

pub struct Line {
    pub title: String,
    pub sub: String,
    pub right: Option<Node>,
    pub left: Option<Node>,
    pub pad: f32,
    pub high: f32,
    pub weight: u16,
}

pub fn line(title: impl Into<String>, sub: impl Into<String>) -> Line {
    let sub = sub.into();
    let high = if sub.is_empty() { 52. } else { 64. };
    Line { title: title.into(), sub, right: None, left: None, pad: 18., high, weight: 400 }
}

impl Line {
    pub fn right(mut self, n: Node) -> Self {
        self.right = Some(n);
        self
    }

    pub fn left(mut self, n: Node) -> Self {
        self.left = Some(n);
        self
    }

    pub fn wide(mut self) -> Self {
        self.pad = 24.;
        self.high = if self.sub.is_empty() { 52. } else { 71. };
        self
    }

    pub fn strong(mut self) -> Self {
        self.weight = 500;
        self
    }

    pub fn node(self, t: &Theme) -> Node {
        let words = col().flex1().child(text(self.title).font(17., 24.).weight(self.weight).one_line());
        let words = if self.sub.is_empty() { words } else { words.child(text(self.sub).font(15., 21.).color(t.muted).one_line()) };
        row()
            .min_h(self.high)
            .px(self.pad)
            .color(t.text)
            .kids(self.left.map(|l| l.mr(16.)))
            .child(words)
            .kids(self.right.map(|r| row().ml(12.).shrink0().text_size(15.).color(t.muted).child(r)))
    }
}

pub fn grp(t: &Theme, rows: impl IntoIterator<Item = Node>) -> Node {
    let mut all = Vec::new();
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            all.push(div().h(1.).mx(18.).bg(t.line));
        }
        all.push(r);
    }
    col().mx(16.).py(4.).bg(t.fill).round(16.).clip().kids(all)
}

pub fn sec(t: &Theme, words: impl Into<String>) -> Node {
    row().mt(26.).px(24.).h(28.).items_end().color(t.muted).child(text(words.into()).font(16., 24.))
}

pub fn gh(t: &Theme, words: impl Into<String>, right: Option<Node>) -> Node {
    row().between().pad(16., 24., 5., 24.).font(16., 22.).color(t.muted).child(text(words.into())).kids(right)
}

pub fn note(t: &Theme, words: impl Into<String>) -> Node {
    text(words.into()).font(14., 20.).color(t.muted).pad(10., 34., 0., 34.)
}

pub fn mood_color(t: &Theme, mood: Mood) -> Color {
    match mood {
        Mood::Work => t.info,
        Mood::Need if t.dark => t.wait,
        Mood::Need => hex(0xcf7600),
        Mood::Done => t.good,
        Mood::Fail => t.bad,
        Mood::Idle => t.muted,
    }
}

pub fn face(t: &Theme, mood: Mood, w: f32) -> Node {
    eyes(mood, w).color(mood_color(t, mood))
}

pub fn task_row(t: &Theme, mood: Mood, name: &str, sub: &str, right: Option<Node>, last: bool) -> Node {
    task_row_in(t, 24., mood, name, sub, right, last)
}

pub fn task_row_in(t: &Theme, edge: f32, mood: Mood, name: &str, sub: &str, right: Option<Node>, last: bool) -> Node {
    let words = col()
        .flex1()
        .child(text(name).font(17., 23.).weight(500).one_line())
        .child(text(sub).font(15., 21.).color(t.muted).one_line());
    let inside = row().gap(15.).min_h(71.).px(edge).child(face(t, mood, 34.)).child(words).kids(right);
    div().child(inside).when(!last, |n| n.child(hair(t, edge + 49., edge)))
}

pub fn hair(t: &Theme, left: f32, right: f32) -> Node {
    div().abs().left(left).right(right).bottom(0.).h(1.).bg(t.line)
}

pub fn spin(t: &Theme) -> Node {
    spinner(15., t.info, 15. / 18. * 2.)
}

pub fn tm(t: &Theme, words: impl Into<String>) -> Node {
    text(words.into()).text_size(15.).weight(500).color(t.muted).tabular().nowrap().shrink0()
}

pub fn tag(t: &Theme, words: impl Into<String>, color: Option<Color>) -> Node {
    text(words.into()).text_size(15.).weight(500).color(color.unwrap_or(t.muted)).nowrap().shrink0()
}

pub fn pm(t: &Theme, added: u32, removed: u32) -> Node {
    let mut spans = vec![span(format!("+{added}")).color(t.good)];
    if removed > 0 {
        spans.push(span(" "));
        spans.push(span(format!("-{removed}")).color(t.bad));
    }
    rich(spans).text_size(15.).weight(500).nowrap().shrink0()
}

pub fn cap(t: &Theme, words: &str, main: bool) -> Node {
    let (bg, ink, weight) = if main { (t.text, t.bg, 600) } else { (t.fill2, t.text, 500) };
    center().wh(80., 36.).shrink0().bg(bg).round(18.).role(Role::Button).child(text(words).text_size(15.).weight(weight).color(ink).nowrap())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Main,
    Fill,
    Bad,
}

pub fn bt(t: &Theme, words: impl Into<String>, look: Look) -> Node {
    let (bg, ink) = match look {
        Look::Main => (t.text, t.bg),
        Look::Fill => (t.fill2, t.text),
        Look::Bad => (t.bad_bg, t.bad),
    };
    center().flex1().h(52.).px(12.).bg(bg).round(14.).role(Role::Button).child(text(words.into()).font(17., 24.).weight(500).color(ink).nowrap())
}

pub fn seg<S: Screen>(t: &Theme, names: &[&str], on: usize, pick: impl Fn(&mut S, &mut Cx, usize) + Clone + Send + Sync + 'static) -> Node {
    let kids = names.iter().enumerate().map(|(i, name)| {
        let (picked, pick) = (i == on, pick.clone());
        let bg = if t.dark { white(0.18) } else { hex(0xffffff) };
        center()
            .flex1()
            .h(38.)
            .role(Role::Tab)
            .picked(picked)
            .when(picked, |n| n.bg(bg).round(19.))
            .child(text(*name).text_size(15.).weight(500).color(if picked { t.text } else { t.muted }).nowrap())
            .tap(move |s: &mut S, cx| pick(s, cx, i))
    });
    glass(row().p(4.), t, 24.).kids(kids.collect::<Vec<_>>())
}

pub fn chip(t: &Theme, kids: impl IntoIterator<Item = Node>) -> Node {
    glass(row().h(38.).px(15.).gap(8.).shrink0().text_size(15.).weight(500).track(0.).color(t.text), t, 19.).role(Role::Button).kids(kids)
}

pub fn round_button(t: &Theme, name: &str, label: &str, on: bool, off: bool) -> Node {
    let (bg, ink) = if on { (t.text, t.bg) } else { (rgba(140, 140, 150, 0.24), t.text) };
    center().size(40.).shrink0().bg(bg).round(20.).color(ink).say(label).role(Role::Button).when(off, |n| n.opacity(0.45)).child(icon(name, 21.))
}

pub fn say(words: impl Into<Span>) -> Node {
    text(words).font(17., 26.).can_pick()
}

pub fn bubble(t: &Theme, words: impl Into<Span>) -> Node {
    row().at_end().pl(64.).child(
        div().bg(t.bub).round(20.).py(10.).px(16.).child(text(words).font(17., 25.).color(t.text).can_pick()),
    )
}

pub fn ran(t: &Theme, name: &str, verb: &str, what: &str, busy: bool, right: Option<Node>) -> Node {
    let left = if busy { center().size(19.).shrink0().child(spin(t)) } else { icon(name, 19.) };
    row()
        .gap(11.)
        .h(32.)
        .text_size(16.)
        .color(t.muted)
        .child(left)
        .child(text(verb).nowrap().shrink0())
        .child(text(what).mono().text_size(14.).color(t.text).one_line().shrink(1.))
        .kids(right.map(|r| r.ml_auto()))
}

pub fn summary(t: &Theme, words: impl Into<String>, open: bool) -> Node {
    row()
        .gap(8.)
        .h(30.)
        .text_size(16.)
        .color(t.muted)
        .role(Role::Button)
        .child(text(words.into()).one_line().shrink(1.))
        .child(icon(if open { "chevron-down" } else { "chevron-right" }, 17.))
}

pub fn scrim(a: f32, blur: f32) -> Node {
    div().inset(0.).bg(black(a)).blur(blur).key("scrim").flag(act::SCRIM).does(|cx| cx.back())
}

pub fn sheet(cx: &App, head: &str, top: Option<f32>, inside: impl IntoIterator<Item = Node>) -> Node {
    let t = &cx.t;
    let start = if head.is_empty() {
        div().h(18.)
    } else {
        text(head).font(20., 27.).weight(600).track(-0.015 * 20.).pad(20., 18., 12., 18.).role(Role::Header)
    };
    let side = sheet_side(cx);
    let panel = thick(col().abs().left(side).right(side).bottom(8. + cx.keyboard).clip().pb(22.), t, 34.)
        .key("panel")
        .flag(act::PANEL)
        .maybe(top, |n, y| n.top(y))
        .child(start)
        .kids(inside);
    div().child(scrim(0.45, 6.)).child(panel)
}

pub fn menu(cx: &App, inside: Node) -> Node {
    div().child(scrim(0.45, 6.)).child(thick(inside.abs().py(9.), &cx.t, 30.).key("panel").flag(act::PANEL | act::POP))
}

pub fn menu_row(t: &Theme, name: &str, words: &str, bad: bool) -> Node {
    row()
        .gap(14.)
        .h(44.)
        .px(18.)
        .text_size(17.)
        .color(if bad { t.bad } else { t.text })
        .role(Role::Button)
        .child(glyph(name, 20.))
        .child(text(words).one_line().flex1())
}

pub fn menu_line() -> Node {
    div().h(1.).my(5.).mx(18.).bg(rgba(140, 140, 145, 0.28))
}

pub fn crest(cx: &App, wave_name: &str, side: f32) -> Node {
    div()
        .abs()
        .left(-side)
        .right(-side)
        .top(-70.)
        .h(104.)
        .clip()
        .fade(180., &[(0., 1.), (0.62, 1.), (1., 0.)])
        .child(div().abs().left(0.).right(0.).top(100.).h(104.).child(wave(cx, wave_name).h(204.)))
}

pub fn grown(cx: &App, wave_name: &str, r: f32, inside: Node) -> Node {
    div()
        .abs()
        .left(12. + read_side(cx))
        .right(12. + read_side(cx))
        .bottom((low(cx) - 3.).max(12.))
        .key("grown")
        .child(crest(cx, wave_name, 12.))
        .child(thick(inside.p(10.), &cx.t, r))
}

pub fn place(t: &Theme, name: &str, size: f32, words: &str, value: &str) -> Node {
    row()
        .gap(16.)
        .h(44.)
        .px(24.)
        .text_size(17.)
        .track(-0.17)
        .child(center().size(23.).child(icon(name, size).color(t.soft)))
        .child(text(words).one_line().flex1())
        .child(text(value).text_size(15.).color(t.muted).nowrap().shrink0())
}

pub fn failed(t: &Theme, why: &str) -> Node {
    col()
        .items_center()
        .gap(14.)
        .pt(60.)
        .px(40.)
        .child(face(t, Mood::Fail, 48.))
        .child(text(why).font(16., 23.).color(t.muted).text_center().balance())
}

pub fn empty(t: &Theme, mood: Mood, head: &str, words: &str) -> Node {
    col()
        .items_center()
        .pt(70.)
        .px(40.)
        .child(face(t, mood, 56.))
        .child(text(head).font(19., 26.).weight(600).text_center().mt(18.))
        .child(text(words).font(16., 23.).color(t.muted).text_center().balance().mt(4.))
}

pub fn loading(t: &Theme) -> Node {
    center().h(120.).say("Loading").child(spinner(20., t.muted, 2.))
}

const BODY: &str = "M7 47C5 31 11 19 21 17C19 9 28 5 33 11C38 4 48 9 45 17C54 21 59 32 57 47C56 58 47 60 32 60C17 60 8 58 7 47Z";

pub fn crew_color(id: &str) -> Color {
    match id {
        "scout" => hex(0xe0873a),
        "maker" => hex(0x4a78f0),
        "critic" => hex(0xa4a9bb),
        "tester" => hex(0x83b84a),
        "writer" => hex(0xe0608e),
        "keeper" => hex(0x8567e0),
        "vouy" => hex(0x26345e),
        "new" => hex(0x3fb6a8),
        _ => {
            const SOME: [u32; 6] = [0xe0873a, 0x4a78f0, 0x83b84a, 0xe0608e, 0x8567e0, 0x3fb6a8];
            hex(SOME[(crate::ui::hash(id) % 6) as usize])
        }
    }
}

pub fn crew_back(id: &str, dark: bool) -> Color {
    let (d, l) = match id {
        "scout" => (0x3a210e, 0xf7e2cd),
        "maker" => (0x0e2542, 0xd6e6f8),
        "critic" => (0x2e2d2c, 0xe6e5e3),
        "tester" => (0x282e0e, 0xe9f0cb),
        "writer" => (0x3a111e, 0xf8d9e1),
        "keeper" => (0x221c44, 0xe2def8),
        _ => (0x0c2e29, 0xcfeee9),
    };
    hex(if dark { d } else { l })
}

pub fn known_crew(id: &str) -> bool {
    matches!(id, "scout" | "maker" | "critic" | "tester" | "writer" | "keeper")
}

pub fn head(cx: &mut App, id: &str, size: f32, busy: bool) -> Node {
    if cx.style().crew == CrewStyle::Simple {
        return flat_head(id, size);
    }
    let busy = busy && cx.style().crew_move;
    let src = if known_crew(id) { format!("asset:crew-{id}{}", if busy { "-work" } else { "" }) } else { "asset:hat-beanie".into() };
    image(src).size(size).shrink0().round(size / 2.).bg(crew_back(id, cx.t.dark))
}

pub fn big_head(cx: &mut App, id: &str, w: f32) -> Node {
    if cx.style().crew == CrewStyle::Simple {
        return flat_head(id, w / 1.7);
    }
    let (src, ratio) = match id {
        "scout" => ("asset:crew-scout-big".to_string(), 441. / 600.),
        "critic" => ("asset:crew-critic-big".into(), 323. / 440.),
        "keeper" => ("asset:crew-keeper-big".into(), 327. / 440.),
        "maker" => ("asset:crew-maker-big".into(), 330. / 440.),
        "tester" => ("asset:crew-tester-big".into(), 373. / 440.),
        "writer" => ("asset:crew-writer-big".into(), 338. / 440.),
        _ => ("asset:crew-new-big".into(), 496. / 600.),
    };
    image(src).wh(w, w * ratio).shrink0()
}

pub fn flat_head(id: &str, size: f32) -> Node {
    flat_head_in(id, crew_color(id), size)
}

pub fn flat_head_in(id: &str, color: Color, size: f32) -> Node {
    let kind = if known_crew(id) || matches!(id, "vouy" | "new") { id } else { "new" };
    let body = div().size(size).shrink0();
    let shape = crate::ui::shape::made(&format!("flat-{kind}-{:08x}", color.0), || flat_svg(kind, color));
    body.child(crate::ui::picture(shape, size, size))
}

fn flat_svg(kind: &str, color: Color) -> String {
    let (r, g, b) = color.parts();
    let eyes = r##"<path fill="#fff" transform="translate(11.500 32) scale(.512)" d="M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7M31 20Q40 28 49 20C49 32 31 32 31 20"/>"##;
    let line = r#"fill="none" stroke-linecap="round""#;
    let extra = match kind {
        "scout" => format!(
            r##"<path {line} stroke="#5a3210" stroke-width="3.500" d="M12 22H52"/><circle cx="23.500" cy="21" r="6.500" fill="#cfe6f5" stroke="#5a3210" stroke-width="3"/><circle cx="40.500" cy="21" r="6.500" fill="#cfe6f5" stroke="#5a3210" stroke-width="3"/><path {line} stroke="#fff" stroke-width="2" d="M20.500 20Q21 18.500 23 18.500M37.500 20Q38 18.500 40 18.500"/>"##
        ),
        "maker" => format!(
            r##"<path {line} stroke="#c6d0ec" stroke-width="4" d="M7 38C5 4 59 4 57 38"/><rect x="2" y="32" width="10" height="17" rx="5" fill="#c6d0ec"/><rect x="52" y="32" width="10" height="17" rx="5" fill="#c6d0ec"/>"##
        ),
        "critic" => format!(
            r##"<circle cx="21" cy="37" r="10.500" {line} stroke="#20232c" stroke-width="3"/><circle cx="43" cy="37" r="10.500" {line} stroke="#20232c" stroke-width="3"/><path {line} stroke="#20232c" stroke-width="3" d="M31 35Q32 34 33 35"/>"##
        ),
        "tester" => format!(r##"<path {line} stroke="#5d8f2c" stroke-width="3" d="M32 12V5"/><circle cx="32" cy="4" r="4.500" fill="#ffd84d"/>"##),
        "writer" => r##"<path fill="#c21f33" d="M9 24C8 9 36 2 53 13C60 18 56 24 48 23C36 21 22 23 14 28C11 29 9 27 9 24Z"/><path fill="none" stroke="#c21f33" stroke-width="3" stroke-linecap="round" d="M31 8L30 4"/>"##.into(),
        "keeper" => r##"<path fill="#3f57c4" d="M12 26C10 8 48 2 52 24Z"/><path fill="#fff" d="M9 25C22 20 44 19 57 24C59 28 56 29 52 28C40 25 26 26 14 30C9 31 7 27 9 25Z"/>"##.into(),
        _ => String::new(),
    };
    let top = if kind == "critic" { format!("{eyes}{extra}") } else { format!("{extra}{eyes}") };
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path fill="#{r:02x}{g:02x}{b:02x}" d="{BODY}"/>{top}</svg>"##)
}

pub fn brand(name: &str, size: f32) -> Node {
    for kind in ["providers", "brands", "langs", "files"] {
        let full = format!("{kind}/{name}");
        if crate::ui::shape::has(&full) {
            return icon(&full, size);
        }
    }
    icon("globe", size)
}

pub fn wall(cx: &App, wall: &crate::app::Wall) -> Option<Node> {
    let src = match (&wall.photo, wall.name.as_str()) {
        (Some(p), _) => p.clone(),
        (None, "plain" | "") => return None,
        (None, "vouy") if !cx.t.dark => "asset:wall-vouy-light".into(),
        (None, name) => format!("asset:wall-{name}"),
    };
    let veil = cx.t.veil(wall.dim);
    Some(div().inset(0.).key("wall").child(image(src).inset(0.).soften(wall.blur)).when(wall.dim > 0., |n| n.child(div().inset(0.).bg(veil))))
}

pub const DAY: i64 = 86_400;

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

pub struct Date {
    pub day: i64,
    pub year: i64,
    pub month: i64,
    pub date: i64,
    pub hour: i64,
    pub minute: i64,
}

pub fn date(cx: &App, at: i64) -> Date {
    let local = at + cx.zone_at(at);
    let day = local.div_euclid(DAY);
    let (year, month, date) = civil(day);
    let s = local.rem_euclid(DAY);
    Date { day, year, month, date, hour: s / 3600, minute: s / 60 % 60 }
}

pub fn day_start(cx: &App, day: i64) -> i64 {
    let flat = day * DAY;
    let near = flat - cx.zone_at(flat);
    flat - cx.zone_at(near)
}

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

impl Date {
    pub fn clock(&self) -> String {
        format!("{}:{:02}", self.hour, self.minute)
    }

    pub fn month_name(&self) -> &'static str {
        MONTHS[(self.month - 1).clamp(0, 11) as usize]
    }

    pub fn weekday(&self) -> &'static str {
        WEEK[(self.day + 3).rem_euclid(7) as usize]
    }
}

pub fn days_ago(cx: &App, at: i64) -> i64 {
    date(cx, cx.now()).day - date(cx, at).day
}

pub fn day_name(cx: &App, at: i64) -> String {
    let d = date(cx, at);
    match days_ago(cx, at) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        -1 => "Tomorrow".into(),
        2..7 => d.weekday().into(),
        _ if d.year == date(cx, cx.now()).year => format!("{} {}", d.date, d.month_name()),
        _ => format!("{} {} {}", d.date, d.month_name(), d.year),
    }
}

pub fn when(cx: &App, at: i64) -> String {
    if days_ago(cx, at) == 0 { date(cx, at).clock() } else { day_name(cx, at) }
}

pub fn ago(now: i64, then: i64) -> String {
    let s = (now - then).max(0);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{} min", s / 60),
        3600..86_400 => format!("{} h", s / 3600),
        86_400..604_800 => format!("{} d", s / 86_400),
        _ => format!("{} w", s / 604_800),
    }
}

pub fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn site(url: &str) -> Node {
    web(url)
}


static TAB_NAMES: AtomicBool = AtomicBool::new(false);
static TAB_CREW: AtomicBool = AtomicBool::new(true);

pub fn tab_look(names: bool, crew: bool) {
    TAB_NAMES.store(names, Ordering::Relaxed);
    TAB_CREW.store(crew, Ordering::Relaxed);
}

pub fn or_default<'de, D: serde::Deserializer<'de>, T: Default + serde::Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(<Option<T> as serde::Deserialize>::deserialize(d)?.unwrap_or_default())
}

pub fn sheet_side(cx: &App) -> f32 {
    ((cx.room.w - 600.) / 2.).max(8.)
}

fn kept_key(cx: &mut App, key: &str) -> String {
    format!("kept:{}/{key}", cx.here())
}

pub fn keep(cx: &mut App, key: &str, text: Option<&str>) {
    let key = kept_key(cx, key);
    match text {
        Some(words) => cx.draft(&key).text = words.to_string(),
        None => {
            cx.drafts.remove(&key);
        }
    }
}

pub fn kept(cx: &mut App, key: &str) -> Option<String> {
    let key = kept_key(cx, key);
    cx.drafts.remove(&key).map(|d| d.text)
}

pub fn ask_later(q: &str, asked: &str, pending: &mut String) -> bool {
    if q == asked {
        *pending = q.to_string();
        return false;
    }
    if q == pending {
        return false;
    }
    *pending = q.to_string();
    true
}

pub fn retry(t: &Theme, why: &str, area: &'static str) -> Node {
    col().child(failed(t, why)).child(center().pt(16.).child(cap(t, "Try again", false).say("Try again").does(move |cx| cx.forget(area))))
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Shot {
    pub image: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Default)]
pub struct Shots {
    last: Option<(std::sync::Arc<Shot>, String)>,
    kept: Vec<String>,
}

impl Shots {
    pub fn keep(&mut self, dir: &std::path::Path, name: &str, shot: &std::sync::Arc<Shot>) -> Option<String> {
        use base64::Engine;
        if let Some((s, p)) = &self.last
            && std::sync::Arc::ptr_eq(s, shot)
        {
            return Some(p.clone());
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(shot.image.trim()).ok()?;
        std::fs::create_dir_all(dir).ok()?;
        let ext = if shot.mime.contains("png") {
            "png"
        } else if shot.mime.contains("webp") {
            "webp"
        } else {
            "jpg"
        };
        let path = dir.join(format!("{name}-{:x}.{ext}", crate::ui::hash(&shot.image)));
        std::fs::write(&path, bytes).ok()?;
        let path = path.display().to_string();
        self.kept.retain(|k| *k != path);
        self.kept.push(path.clone());
        while self.kept.len() > 2 {
            let old = self.kept.remove(0);
            let _ = std::fs::remove_file(old);
        }
        self.last = Some((shot.clone(), path.clone()));
        Some(path)
    }

    pub fn last(&self) -> Option<String> {
        self.last.as_ref().map(|s| s.1.clone())
    }

    pub fn clear(&mut self) {
        self.last = None;
        for p in self.kept.drain(..) {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Drop for Shots {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{ask_later, title};
    use crate::ui::Inside;

    #[test]
    fn a_long_title_stops_after_three_lines() {
        let n = title("x".repeat(300));
        assert!(matches!(n.inside, Inside::Text { most: 3, .. }));
    }

    #[test]
    fn a_search_typed_again_still_asks() {
        let mut pending = String::new();
        assert!(ask_later("a", "", &mut pending));
        assert!(!ask_later("a", "", &mut pending));
        assert!(!ask_later("", "", &mut pending));
        assert!(ask_later("a", "", &mut pending));
        assert!(ask_later("ab", "", &mut pending));
        assert!(!ask_later("ab", "ab", &mut pending));
    }
}
