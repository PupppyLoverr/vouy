use serde::Deserialize;
use serde_json::{Value, json};

use super::{board, calc, design, model};
use crate::app::{Asked, Cx, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, Role, Row, col, div, hash, hex, one, row, scroll, stack, text, white};

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Item {
    pub path: String,
    pub kind: String,
    pub name: String,
    pub project: String,
    pub place: String,
    pub at: i64,
    pub size: u64,
    pub preview: Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Listing {
    pub items: Vec<Item>,
    pub cut: bool,
}

const KINDS: [(&str, &str); 6] = [("", "All"), ("sheet", "Sheets"), ("doc", "Documents"), ("model", "3D"), ("design", "Designs"), ("board", "Whiteboards")];

#[derive(Default)]
pub struct Studio {
    kind: usize,
}

fn card(t: &Theme) -> Node {
    div().h(142.).round(14.).clip().bg(if t.dark { hex(0x161618) } else { hex(0xf4f4f6) }).inner(0., 0., 0., 1., if t.dark { white(0.08) } else { crate::ui::black(0.06) })
}

fn sheet_face(t: &Theme, p: &Value) -> Node {
    let rows: Vec<Vec<String>> = serde_json::from_value(p["cells"].clone()).unwrap_or_default();
    let line = if t.dark { white(0.08) } else { crate::ui::black(0.08) };
    let n = rows.len();
    let kids = rows.iter().enumerate().map(|(r, cells)| {
        let head = r == 0;
        let last = r + 1 == n;
        let mut out = row().h(if last { 27. } else { 23. }).pb(if last { 2. } else { 0. }).when(!last, |x| x.edge(0., 0., 1., 0., line));
        if head {
            out = out.bg(if t.dark { white(0.06) } else { crate::ui::black(0.04) }).color(t.text).weight(600);
        }
        for c in 0..3 {
            let words = calc::pretty(cells.get(c).map_or("", String::as_str));
            let cell = text(words).one_line().px(9.).when(c > 0, |x| x.text_right().edge(0., 0., 0., 1., line));
            let cell = if c == 0 { cell.grow(1.5).shrink(1.).basis(0.).min_w(0.) } else { cell.flex1() };
            out = out.child(div().h_full().flex1().when(c == 0, |x| x.grow(1.5)).child(cell.h_full().leading(if last { 25. } else { 22. })));
        }
        out
    });
    col().inset(0.).font(10., 22.).color(if t.dark { hex(0xc9c9cd) } else { t.soft }).kids(kids.collect::<Vec<_>>())
}

fn doc_face(t: &Theme, p: &Value) -> Node {
    let mut kids = vec![text(p["title"].as_str().unwrap_or("").to_string()).font(15., 19.).weight(600).color(t.text).mb(6.).one_line()];
    for line in p["lines"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(h) = line.strip_prefix("## ") {
            kids.push(text(h.to_string()).font(10., 14.).weight(600).color(t.text).mt(8.).mb(3.).one_line());
        } else {
            kids.push(text(line.to_string()));
        }
    }
    col().inset(0.).pad(14., 15., 14., 15.).font(9., 13.).color(t.muted).clip().kids(kids)
}

fn motion_face() -> Node {
    let one = |x: f32, y: f32, o: f32| kit::mark(56.).color(white(1.)).abs().left(x).top(y).opacity(o);
    div().inset(0.).child(one(26., 76., 0.14)).child(one(42., 69., 0.32)).child(one(60., 60., 1.))
}

fn face(t: &Theme, item: &Item, w: f32) -> Node {
    let p = &item.preview;
    match item.kind.as_str() {
        "sheet" => sheet_face(t, p),
        "doc" => doc_face(t, p),
        "board" => board::preview(t, p, w, 142.),
        "design" => match p["svg"].as_str() {
            Some(svg) => design::preview(svg, w, 142.),
            None => motion_face(),
        },
        "model" => model::preview(p, w, 142.),
        _ => div(),
    }
}

fn tile(t: &Theme, item: &Item, sub: &str, w: f32) -> Node {
    let name = if item.name.is_empty() { super::stem(&item.path) } else { item.name.clone() };
    col()
        .w(w)
        .min_w(0.)
        .role(Role::Button)
        .key(&item.path)
        .say(name.clone())
        .child(card(t).child(face(t, item, w)))
        .child(text(name).font(16., 21.).weight(500).pad(9., 4., 0., 4.).one_line())
        .child(text(sub.to_string()).font(14., 19.).color(t.muted).px(4.).one_line())
        .go(super::route_for(&item.kind, &item.path))
}

fn when(cx: &Cx, item: &Item) -> String {
    let day = kit::day_name(cx, item.at);
    let day = if kit::days_ago(cx, item.at) < 2 { day.to_lowercase() } else { day };
    format!("{}, {day}", super::kind_word(&item.kind, &item.path))
}

pub struct New;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Folder {
    path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Projects {
    projects: Vec<Folder>,
}

fn place(cx: &mut Cx) -> String {
    let here = cx.parts.get::<crate::app::Here>().cwd.clone().unwrap_or_default();
    if !here.is_empty() {
        return here;
    }
    cx.get::<Projects>("files.projects", json!({})).data.and_then(|p| p.projects.first().map(|f| f.path.clone())).unwrap_or_default()
}

impl Screen for New {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        place(cx);
        let rows: Vec<Node> = [("st-sheet", "Sheet", "sheet"), ("st-doc", "Document", "doc"), ("st-board", "Whiteboard", "board"), ("st-design", "Design", "design")]
            .into_iter()
            .map(|(name, words, kind)| {
                kit::menu_row(&t, name, words, false).does(move |cx| {
                    let cwd = place(cx);
                    let mut a = json!({"kind": kind});
                    if !cwd.is_empty() {
                        a["cwd"] = json!(cwd);
                    }
                    cx.back();
                    cx.under::<Studio>(move |_, cx| {
                        cx.post("studio.new", a, move |_: &mut Studio, cx, got| match got {
                            Ok(v) => cx.open(super::route_for(kind, v["path"].as_str().unwrap_or(""))),
                            Err(why) => cx.sorry(why),
                        })
                    });
                })
            })
            .collect();
        let w = 230f32.min(cx.room.w - 40.);
        kit::menu(cx, col().left(cx.room.w - 16. - w).top(cx.room.top + 52.).w(w).kids(rows))
    }
}

impl Screen for Studio {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let kind = KINDS[self.kind].0;
        let a = if kind.is_empty() { json!({}) } else { json!({"kind": kind}) };
        let got: Asked<Listing> = cx.get("studio.list", a);
        let chips: Vec<Node> = KINDS
            .iter()
            .enumerate()
            .map(|(i, (_, words))| {
                let on = i == self.kind;
                let (bg, ink) = if on { (t.text, t.bg) } else { (t.fill, t.text) };
                text(*words)
                    .h(38.)
                    .px(14.)
                    .round(19.)
                    .shrink0()
                    .bg(bg)
                    .color(ink)
                    .font(15., 38.)
                    .weight(500)
                    .track(0.)
                    .nowrap()
                    .role(Role::Tab)
                    .picked(on)
                    .tap(move |s: &mut Studio, cx| {
                        s.kind = i;
                        cx.dirty();
                    })
            })
            .collect();
        let chip_row = scroll().across().key("kinds").fade(90., &[(0., 1.), (0.86, 1.), (1., 0.)]).child(row().gap(8.).pad(20., 24., 16., 24.).kids(chips));
        let room = cx.room.w.min(kit::READ);
        let w = ((room - 40. - 16.) / 2.).floor();
        let cols = if room >= 700. { ((room - 40. + 16.) / (w.min(200.) + 16.)).floor().max(2.) as u16 } else { 2 };
        let w = if cols > 2 { ((room - 40. - 16. * f32::from(cols - 1)) / f32::from(cols)).floor() } else { w };
        let body = match (&got.data, &got.error) {
            (Some(list), _) if list.items.is_empty() => {
                let what = if kind.is_empty() { "Nothing made yet" } else { "None of these yet" };
                col()
                    .child(kit::empty(&t, Mood::Idle, what, "Ask Vouy for one below, or start a blank one."))
                    .child(row().middle().mt(16.).child(kit::cap(&t, "New", false).does(|cx| cx.present(New, How::Menu))))
            }
            (Some(list), _) => {
                let rows: Vec<Row> = list
                    .items
                    .chunks(usize::from(cols))
                    .map(|items| {
                        let items: Vec<(Item, String)> = items.iter().map(|i| (i.clone(), when(cx, i))).collect();
                        let rev = hash((items.iter().map(|(i, sub)| (&i.path, &i.name, i.at, i.size, sub)).collect::<Vec<_>>(), w.to_bits(), t.dark));
                        let key = items[0].0.path.clone();
                        one(key, rev, move || row().items_start().gap(16.).kids(items.iter().map(|(i, sub)| tile(&t, i, sub, w)).collect::<Vec<_>>()))
                    })
                    .collect();
                let cut = list.cut.then(|| kit::note(&t, "Showing the newest 500.").pt(20.));
                col().px(20.).child(stack(28., rows)).kids(cut)
            }
            (None, Some(why)) => col().child(kit::failed(&t, why)).child(row().middle().mt(16.).child(kit::cap(&t, "Try again", false).w(110.).does(|cx| cx.forget("studio")))),
            (None, None) => kit::loading(&t),
        };
        let list = kit::list(cx, "Studio", 190., [col().child(chip_row).child(body)]);
        let search = kit::circ(&t, "search", "Search").go(Route::Search).hold(|_: &mut Studio, cx| cx.present(New, How::Menu));
        kit::page(cx, list, [kit::top(cx, kit::side(&t), "", "", Some(search)), kit::dock(cx, Tab::More, "Make something new")])
    }
}
