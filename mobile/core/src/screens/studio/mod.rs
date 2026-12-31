mod board;
mod calc;
mod demo;
mod design;
mod doc;
mod list;
mod model;
mod save;
mod review;
mod sheet;
mod tablet;
#[cfg(test)]
mod fuzz;

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::Answer;
use crate::app::{App, Cmd, Cx, How, Mode, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Node, Role, center, col, div, icon, rgba, row, text};

pub use tablet::wide;

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Review(id) => Box::new(review::Review::new(id)),
        Route::Studio => Box::new(list::Studio::default()),
        Route::Sheet(p) => Box::new(sheet::Sheet::new(p)),
        Route::Page(p) if p.ends_with(".csv") => Box::new(sheet::Sheet::new(p)),
        Route::Doc(p) | Route::Page(p) => Box::new(doc::Doc::new(p)),
        Route::Board(p) => Box::new(board::Board::new(p)),
        Route::Design(p) => Box::new(design::Design::new(p)),
        Route::Model3(p) => Box::new(model::Model::new(p)),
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
    let (base, light) = match name.strip_suffix("Light").or_else(|| name.strip_suffix('L').filter(|b| b.len() > 2)) {
        Some(b) => (b, true),
        None => (name, false),
    };
    let route = match base {
        "XStudio" => Route::Studio,
        "XSheet" => Route::Sheet("/work/aurora/budget.csv".into()),
        "XDoc" => Route::Doc("/work/aurora/release-notes.md".into()),
        "XBoard" => Route::Board("/work/site/pricing.vouyboard.json".into()),
        "XDesign" => Route::Design("/work/site/poster.svg".into()),
        "XModel3" => Route::Model3("/work/shop/bracket.stl".into()),
        "XTablet" => Route::Tasks,
        _ => return false,
    };
    if light {
        app.set_style(|s| s.mode = Mode::Light);
    }
    if base == "XTablet" {
        let id = format!("{}/button", crate::demo::ID);
        app.parts.set::<crate::screens::home::Seen>(|s| s.task = Some(id));
    }
    if let Route::Sheet(p) = &route {
        let mut s = sheet::Sheet::new(p);
        s.sel = (8, 2);
        app.present(s, route.how());
        return true;
    }
    if let Route::Design(p) = &route {
        let mut d = design::Design::new(p);
        d.sel = Some(1);
        app.present(d, route.how());
        return true;
    }
    app.open(route);
    true
}

pub fn route_for(kind: &str, path: &str) -> Route {
    let p = path.to_string();
    match kind {
        "sheet" => Route::Sheet(p),
        "board" => Route::Board(p),
        "design" => Route::Design(p),
        "model" => Route::Model3(p),
        _ => Route::Doc(p),
    }
}

pub fn args(path: &str) -> Value {
    json!({"path": path})
}

pub fn folder(path: &str) -> String {
    path.rsplit_once('/').map_or_else(|| path.to_string(), |(d, _)| d.to_string())
}

pub fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

pub fn stem(path: &str) -> String {
    let base = file_name(path);
    let base = base.strip_suffix(".vouyboard.json").unwrap_or(&base);
    let base = base.rsplit_once('.').map_or(base, |(a, _)| a).replace(['-', '_'], " ");
    let mut c = base.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

pub type Do = Arc<dyn Fn(&mut Cx) + Send + Sync>;

pub fn act(f: impl Fn(&mut Cx) + Send + Sync + 'static) -> Do {
    Arc::new(f)
}

pub struct Menu {
    pub rows: Vec<(&'static str, String, Do)>,
}

impl Screen for Menu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .rows
            .iter()
            .map(|(name, words, f)| {
                let f = f.clone();
                kit::menu_row(&t, name, words, false).does(move |cx| {
                    cx.back();
                    f(cx);
                })
            })
            .collect();
        let w = 250f32.min(cx.room.w - 40.);
        kit::menu(cx, col().left(cx.room.w - 16. - w).top(cx.room.top + 52.).w(w).kids(rows))
    }
}

pub fn more(rows: Vec<(&'static str, String, Do)>) -> Do {
    let rows = Arc::new(rows);
    act(move |cx| cx.present(Menu { rows: (*rows).clone() }, How::Menu))
}

pub fn bar(cx: &App, title: &str, sub: &str, share: Do, more: Do) -> Node {
    let t = &cx.t;
    let tools = kit::clus(t, [kit::part("share", "Share").does(move |cx| share(cx)), kit::part("more", "More").does(move |cx| more(cx))]);
    let left = if cx.pane { div().w(0.).ml(-10.) } else { kit::back(t) };
    kit::top(cx, left, title, sub, Some(tools))
}

pub fn haze(cx: &App) -> Node {
    div().abs().left(0.).right(0.).top(0.).h(cx.room.top + 57.).blur(5.).fade(180., &[(0., 1.), (0.6, 1.), (1., 0.)]).key("haze")
}

pub fn share_file(cx: &mut App, got: Result<Value, String>) {
    let saved = got.and_then(|v| {
        let name = file_name(v["name"].as_str().unwrap_or("file"));
        let data = STANDARD.decode(v["data"].as_str().unwrap_or("")).map_err(|_| "The file came back broken.".to_string())?;
        let dir = cx.cache.join("share");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(if name.is_empty() { "file".into() } else { name });
        std::fs::write(&path, data).map_err(|e| e.to_string())?;
        Ok(path.display().to_string())
    });
    match saved {
        Ok(path) => cx.cmd(Cmd::Share { text: None, url: None, path: Some(path) }),
        Err(why) => cx.sorry(why),
    }
}

pub fn export(path: &str, how: Option<&'static str>) -> Do {
    let path = path.to_string();
    act(move |cx| {
        let mut a = args(&path);
        a["op"] = json!("studio.export");
        if let Some(h) = how {
            a["as"] = json!(h);
        }
        let server = cx.here();
        let work = cx.core.call(&server, a);
        cx.app.spawn(work, share_file);
    })
}

pub fn ask_vouy(path: &str, words: &str) -> Do {
    let (dir, words) = (folder(path), words.to_string());
    act(move |cx| {
        let server = cx.here();
        let d = cx.draft("new");
        d.work_in(&server, &dir);
        if d.text.trim().is_empty() {
            d.text = words.clone();
        }
        cx.open(Route::Write);
    })
}

pub fn pill(t: &Theme, hint: &str, ask: Do) -> Node {
    let left = center().wh(44., 46.).say("Add").child(icon("plus", 25.)).go(Route::Attach("new".into()));
    let again = ask.clone();
    let words = text(hint).font(17., 24.).color(t.soft).text_center().one_line().flex1().role(Role::Button).does(move |cx| ask(cx));
    let mic = center().wh(44., 46.).say("Dictate").color(t.text).child(icon("mic", 23.)).does(move |cx| crate::screens::write::dictate_into(cx, |cx| again(cx)));
    kit::tinted(row().h(48.).px(4.), t, kit::pill_tint(t), 10., 24.).child(left).child(words).child(mic)
}

pub fn foot(cx: &App, hint: &str, ask: Do, above: Option<Node>) -> Node {
    let t = &cx.t;
    let inside = div().kids(above.map(|a| row().middle().mb(10.).child(a))).child(pill(t, hint, ask)).when(!cx.pane, |n| n.child(kit::tab_row(t, Tab::More)));
    kit::foot(cx, "blue", inside)
}

pub fn bare_foot(cx: &App, hint: &str, ask: Do, above: Option<Node>) -> Node {
    let t = &cx.t;
    let inside = div().kids(above.map(|a| row().middle().mb(10.).child(a))).child(pill(t, hint, ask)).when(!cx.pane, |n| n.child(kit::tab_row(t, Tab::More)));
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(260.)
        .key("foot")
        .child(kit::wave(cx, "blue"))
        .child(div().abs().left(kit::EDGE + kit::read_side(cx)).right(kit::EDGE + kit::read_side(cx)).bottom(kit::low(cx)).child(inside))
}

pub fn tools(t: &Theme, kids: impl IntoIterator<Item = Node>) -> Node {
    kit::tinted(row().h(44.).px(4.).shrink0().color(t.text), t, kit::pill_tint(t), 10., 22.).kids(kids)
}

pub fn lit(t: &Theme) -> crate::ui::Color {
    if t.dark { rgba(255, 255, 255, 0.16) } else { rgba(0, 0, 0, 0.08) }
}

pub fn tool(t: &Theme, name: &str, label: &str, on: bool) -> Node {
    let n = center().wh(45., if on { 36. } else { 44. }).say(label).role(Role::Button).picked(on).child(icon(name, 22.));
    if on { n.bg(lit(t)).round(18.) } else { n }
}

pub fn chip(t: &Theme, name: &str, words: &str) -> Node {
    kit::tinted(row().h(38.).px(15.).gap(8.).shrink0().text_size(15.).weight(500).color(t.text), t, kit::pill_tint(t), 10., 19.)
        .role(Role::Button)
        .say(words)
        .when(!name.is_empty(), |n| n.child(icon(name, 17.)))
        .child(text(words).nowrap().track(0.))
}

pub fn waiting(cx: &App, title: &str, error: Option<String>, retry: Do) -> Node {
    let t = cx.t;
    let body = match error {
        Some(why) => col().pt(cx.room.top + 120.).child(kit::failed(&t, &why)).child(
            row().middle().mt(18.).child(kit::cap(&t, "Try again", false).w(110.).does(move |cx| retry(cx))),
        ),
        None => col().pt(cx.room.top + 160.).child(kit::loading(&t)),
    };
    div().bg(t.bg).child(body).child(kit::top(cx, kit::back(&t), title, "", None))
}

pub fn kind_word(kind: &str, path: &str) -> &'static str {
    match kind {
        "sheet" => "Sheet",
        "doc" => "Document",
        "board" => "Whiteboard",
        "model" => "3D model",
        "design" if path.ends_with(".html") => "Motion",
        _ => "Design",
    }
}

pub fn color(hex: &str, or: crate::ui::Color) -> crate::ui::Color {
    crate::ui::shape::color(hex).unwrap_or(or)
}
