use serde_json::json;

use super::data::{Hats, Looks, Mate, Thing};
use super::look::{self, FURS, HEADS};
use crate::app::{Cx, Screen};
use crate::kit::{self, Look};
use crate::ui::{Color, Node, Role, center, col, div, hex, input, row, text, white};

pub struct Maker {
    edit: Option<Mate>,
    fur: String,
    hats: Hats,
    part: usize,
    name: String,
    job: String,
    rules: String,
    busy: bool,
}

impl Maker {
    pub fn new(edit: Option<Mate>) -> Self {
        match edit {
            Some(m) => Self {
                fur: if m.fur.is_empty() { "fur-teal".into() } else { m.fur.clone() },
                hats: m.hats.clone(),
                part: 0,
                name: m.name.clone(),
                job: m.job.clone(),
                rules: m.rules.clone(),
                busy: false,
                edit: Some(m),
            },
            None => Self {
                edit: None,
                fur: "fur-teal".into(),
                hats: Hats { head: Some("beanie".into()), ..Hats::default() },
                part: 0,
                name: String::new(),
                job: String::new(),
                rules: String::new(),
                busy: false,
            },
        }
    }

    pub fn example() -> Self {
        let mut m = Self::new(None);
        m.name = "Pixel".into();
        m.job = "Draws icons".into();
        m.rules = "Keep the shapes simple".into();
        m
    }

    fn look_fixed(&self) -> bool {
        self.edit.as_ref().is_some_and(|m| m.ready)
    }

    fn save(&mut self, cx: &mut Cx) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return cx.sorry("A teammate needs a name.");
        }
        self.busy = true;
        let mut args = json!({"name": name, "rules": self.rules.trim()});
        if !self.look_fixed() {
            args["job"] = json!(self.job.trim());
            args["fur"] = json!(self.fur);
            args["hats"] = serde_json::to_value(&self.hats).unwrap_or_default();
        }
        let op = match &self.edit {
            Some(m) => {
                args["mate"] = json!(m.id);
                "crew.edit"
            }
            None => {
                args["model"] = json!(null);
                args["access"] = json!("read");
                args["first"] = json!(true);
                "crew.new"
            }
        };
        cx.post(op, args, |s: &mut Maker, cx, got| {
            s.busy = false;
            match got {
                Ok(v) => {
                    let made: Mate = serde_json::from_value(v).unwrap_or_default();
                    let fresh = s.edit.is_none();
                    cx.forget("crew");
                    cx.back();
                    if fresh && !made.id.is_empty() {
                        cx.open(crate::app::Route::Chat(made.id));
                    }
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

fn colours(looks: Option<&Looks>) -> Vec<(String, String, Color)> {
    match looks.filter(|l| !l.colours.is_empty()) {
        Some(l) => l.colours.iter().map(|c| (c.fur.clone(), c.name.clone(), look::parse_hex(&c.colour).unwrap_or(hex(0x1d9f8c)))).collect(),
        None => FURS.iter().map(|(f, n, c)| (f.to_string(), n.to_string(), hex(*c))).collect(),
    }
}

fn things(looks: Option<&Looks>, part: usize) -> Vec<Thing> {
    let none = Thing { id: String::new(), name: "Nothing".into() };
    let given: Vec<Thing> = looks.map(|l| l.part(part).to_vec()).unwrap_or_default();
    let given = if given.is_empty() && part == 0 {
        HEADS[1..].iter().map(|h| Thing { id: h.to_string(), name: name_of(h) }).collect()
    } else {
        given
    };
    std::iter::once(none).chain(given).collect()
}

fn name_of(h: &str) -> String {
    match h {
        "party" => "Party hat".into(),
        _ => {
            let mut c = h.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

fn ring(n: Node, on: bool, ink: Color) -> Node {
    n.when(on, |n| n.inner(0., 0., 0., 2., ink))
}

fn field(t: &crate::app::Theme, label: &str, value: &str, hint: &str, f: fn(&mut Maker, &str)) -> Node {
    row()
        .h(50.)
        .px(18.)
        .text_size(17.)
        .child(text(label.to_string()).w(64.).shrink0().color(t.muted))
        .child(input(value.to_string(), hint.to_string()).say(label).flex1().font(17., 24.).typed(move |s: &mut Maker, _cx, w| f(s, w)))
}

impl Screen for Maker {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let ink = if t.dark { white(1.) } else { t.text };
        let got = cx.get::<Looks>("crew.looks", json!({}));
        let looks = got.data.as_ref().map(|l| (**l).clone());
        let mut kids = Vec::new();
        let fixed = self.look_fixed();
        if fixed {
            if let Some(m) = self.edit.clone() {
                kids.push(row().middle().pb(18.).child(look::big(cx, &m, 170.)));
            }
        } else {
            let palette = colours(looks.as_ref());
            let color = palette.iter().find(|(f, _, _)| *f == self.fur).map_or(hex(0x1d9f8c), |c| c.2);
            let size = if cx.room.h < 700. { 120. } else { 170. };
            kids.push(row().middle().mt(-6.).pb(18.).child(look::big_made(cx, &self.fur, self.hats.head.as_ref(), color, size)));
            let dot = ((cx.room.w.min(560.) - 52.) / 8.).min(36.);
            let dots: Vec<Node> = palette
                .into_iter()
                .map(|(fur, name, c)| {
                    let on = fur == self.fur;
                    let d = if on { dot - 9. } else { dot - 6. };
                    ring(center().size(dot).round(dot / 2.).say(name).role(Role::Button).picked(on), on, ink)
                        .child(div().size(d).round(d / 2.).bg(c))
                        .tap(move |s: &mut Maker, _cx| s.fur = fur.clone())
                })
                .collect();
            kids.push(row().between().px(18.).pb(16.).kids(dots));
            kids.push(kit::seg::<Maker>(&t, &["Head", "Face", "Neck", "Feet"], self.part, |s, _cx, i| s.part = i).mx(18.));
            let part = self.part;
            let picked = self.hats.get(part).cloned().unwrap_or_default();
            let options = things(looks.as_ref(), part);
            let (drawn, named): (Vec<Thing>, Vec<Thing>) = options.into_iter().partition(|th| part == 0 && (th.id.is_empty() || HEADS.contains(&th.id.as_str())));
            if !drawn.is_empty() {
                let cell = ((cx.room.w.min(560.) - 52.) / 6.).min(52.);
                let mut pics = Vec::new();
                for th in drawn {
                    let on = th.id == picked;
                    let d = if on { cell - 9. } else { cell - 4. };
                    let hat = (!th.id.is_empty()).then(|| th.id.clone());
                    let pic = look::made(cx, &self.fur, hat.as_ref(), d);
                    pics.push(
                        ring(center().size(cell).round(cell / 2.).say(th.name.clone()).role(Role::Button).picked(on), on, ink)
                            .child(pic)
                            .tap(move |s: &mut Maker, _cx| s.hats.set(0, hat.clone())),
                    );
                }
                kids.push(row().between().wrap_kids().pad(12., 18., 18., 18.).kids(pics));
            }
            if !named.is_empty() {
                let chips: Vec<Node> = named
                    .into_iter()
                    .map(|th| {
                        let on = th.id == picked;
                        let id = (!th.id.is_empty()).then(|| th.id.clone());
                        center()
                            .h(38.)
                            .px(15.)
                            .round(19.)
                            .bg(if on { t.fill2 } else { t.veil(0.2) })
                            .when(on, |n| n.inner(0., 0., 0., 1.5, ink))
                            .role(Role::Button)
                            .picked(on)
                            .child(text(th.name).text_size(15.).weight(500).nowrap())
                            .tap(move |s: &mut Maker, _cx| s.hats.set(part, id.clone()))
                    })
                    .collect();
                let top = if part == 0 { 0. } else { 12. };
                kids.push(row().wrap_kids().gap(8.).pad(top, 18., 18., 18.).when(part > 0, |n| n.min_h(82.)).kids(chips));
            }
        }
        let line = || div().h(1.).mx(18.).bg(t.line);
        let mut rows = vec![field(&t, "Name", &self.name, "Pixel", |s, w| s.name = w.into())];
        if !fixed {
            rows.push(line());
            rows.push(field(&t, "Job", &self.job, "Draws icons", |s, w| s.job = w.into()));
        }
        rows.push(line());
        rows.push(field(&t, "Rules", &self.rules, "Keep the shapes simple", |s, w| s.rules = w.into()));
        kids.push(col().mx(18.).py(4.).round(16.).clip().bg(t.veil(0.34)).kids(rows));
        let words = match (&self.edit, cx.room.w < 360.) {
            (Some(_), _) => "Save",
            (None, true) => "Add",
            (None, false) => "Add to the crew",
        };
        let go = kit::bt(&t, words, Look::Main).when(self.busy, |n| n.opacity(0.6)).tap(|s: &mut Maker, cx| {
            if !s.busy {
                s.save(cx);
            }
        });
        let cancel = kit::bt(&t, "Cancel", Look::Fill).does(|cx| cx.back());
        kids.push(super::pair(cancel, go).pt(16.));
        let head = if self.edit.is_some() { "Edit teammate" } else { "New teammate" };
        super::panel(cx, head, kids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_options_start_with_nothing() {
        let all = things(None, 0);
        assert_eq!(all[0].name, "Nothing");
        assert_eq!(all.len(), 6);
        assert_eq!(all[5].name, "Party hat");
        assert_eq!(things(None, 2).len(), 1);
    }
}
