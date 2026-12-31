use serde_json::json;

use super::data::{Limits, Spent};
use super::{label, tabs};
use crate::app::{Cmd, Cx, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Color, Node, col, div, hex, icon, row, span, rich, text, white};

const RANGES: [&str; 3] = ["7d", "30d", "all"];

#[derive(Default)]
pub struct Usage {
    range: usize,
}

pub fn long_tokens(n: u64) -> String {
    let f = n as f64;
    let one = |v: f64| {
        let s = format!("{v:.1}");
        s.strip_suffix(".0").map_or(s.clone(), str::to_string)
    };
    match n {
        1_000_000_000.. => format!("{} billion tokens", one(f / 1e9)),
        1_000_000.. => format!("{} million tokens", one(f / 1e6)),
        1_000.. => format!("{} thousand tokens", (f / 1e3).round()),
        1 => "1 token".into(),
        _ => format!("{n} tokens"),
    }
}

pub fn short_tokens(n: u64) -> String {
    match n {
        50_000.. => format!("{:.1} M", n as f64 / 1e6),
        1_000.. => format!("{} K", (n as f64 / 1e3).round()),
        _ => n.to_string(),
    }
}

pub fn money(cost: f64) -> String {
    format!("${cost:.2}")
}

fn brand_for(provider: &str) -> &str {
    match provider {
        "anthropic" => "claude",
        "google" => "gemini",
        "xai" => "grok",
        "github" => "copilot",
        p => p,
    }
}

fn bar_blue(t: &Theme, top: bool) -> Color {
    let base = if t.dark { hex(0x5b84f5) } else { hex(0x3d68e0) };
    if top { base } else { base.alpha(0.62) }
}

fn chart(cx: &Cx, s: &Spent) -> Node {
    let t = cx.t;
    let n = s.days.len().max(1);
    let max = s.days.iter().map(|d| d.tokens).max().unwrap_or(0).max(1) as f64;
    let room = (cx.room.w - 48.).max(100.);
    let w = (room / n as f32 * 0.6).clamp(2., 24.);
    let cols: Vec<Node> = s
        .days
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let top = i == s.top && d.tokens > 0;
            let h = ((d.tokens as f64 / max) * 100.).round() as f32;
            let date = kit::date(cx, d.day);
            let name = if n <= 7 {
                date.weekday()[..3].to_string()
            } else if i == 0 || i + 1 == n || (n <= 31 && (n - 1 - i).is_multiple_of(7)) {
                format!("{} {}", date.date, &date.month_name()[..3])
            } else {
                String::new()
            };
            let r = w.min(8.) / 2.;
            col()
                .flex1()
                .h(150.)
                .items_center()
                .at_end()
                .text_size(14.)
                .color(if top { t.text } else { t.muted })
                .when(top, |c| c.child(text(short_tokens(d.tokens)).leading(18.).weight(500).mb(5.).nowrap()))
                .child(div().w(w).h(h.max(if d.tokens > 0 { 2. } else { 0. })).corners(r, r, 0., 0.).bg(bar_blue(&t, top)))
                .child(div().self_stretch().h(1.).bg(if t.dark { white(0.18) } else { t.line }))
                .child(text(name).leading(19.).mt(7.).nowrap())
        })
        .collect();
    row().pad(16., 24., 12., 24.).kids(cols)
}

fn use_row(t: &Theme, face: Node, name: &str, tokens: u64, cost: String, last: bool) -> Node {
    let inside = row()
        .gap(16.)
        .h(53.)
        .px(24.)
        .text_size(17.)
        .tabular()
        .child(face)
        .child(text(name.to_string()).one_line().flex1())
        .child(text(short_tokens(tokens)).w(60.).text_right().color(t.muted).text_size(15.).nowrap())
        .child(text(cost).w(56.).text_right().text_size(15.).nowrap());
    div().child(inside).when(!last, |n| n.child(kit::hair(t, 63., 24.)))
}

impl Usage {
    fn share(&self, cx: &mut Cx, s: &Spent) {
        let span_words = ["the last 7 days", "the last 30 days", "all time"][self.range.min(2)];
        let mut lines = vec![format!("Vouy used {} in {span_words}, about {} at pay-as-you-go prices.", long_tokens(s.tokens), money(s.cost))];
        for m in &s.models {
            lines.push(format!("{}: {}, {}", m.title, short_tokens(m.tokens), if m.free { "free".into() } else { money(m.cost) }));
        }
        cx.cmd(Cmd::Share { text: Some(lines.join("\n")), url: None, path: None });
    }
}

impl Screen for Usage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let names: Vec<String> = ["7 days", "30 days", "All"].iter().map(|s| s.to_string()).collect();
        let bar = tabs(&t, &names, self.range, false, |s: &mut Usage, _cx, i| s.range = i).mx(16.);
        if cx.get::<serde_json::Value>("team.me", json!({})).data.is_some_and(|v| v["role"] == "member") {
            let list = kit::list(cx, "", 200., [super::heading("Usage"), super::nothing(&t, "Only for admins", "An admin of this server can see what it used.")]);
            return kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", None), kit::dock(cx, Tab::More, "Tell Vouy")]);
        }
        let tz = cx.zone() / 60;
        let got = cx.get::<Spent>("usage.get", json!({"range": RANGES[self.range.min(2)], "tz": tz}));
        let limits = cx.get::<Limits>("usage.limits", json!({}));
        let mut kids = vec![super::heading("Usage"), div().pt(14.).child(bar)];
        let data = got.data.clone();
        match super::state(&t, &got, "usage") {
            Some(n) => kids.push(n),
            None => {
                let s = data.clone().unwrap_or_default();
                let sub = if s.cost > 0. { format!("About {} at pay-as-you-go prices", money(s.cost)) } else { "Nothing to pay at pay-as-you-go prices".into() };
                kids.push(
                    col()
                        .pad(24., 24., 0., 24.)
                        .child(text(long_tokens(s.tokens)).font(26., 32.).weight(600).track(-0.022 * 26.).one_line())
                        .child(text(sub).font(15., 21.).color(t.muted).mt(2.)),
                );
                if s.tokens == 0 {
                    kids.push(super::nothing(&t, "Nothing used yet", "Tasks you run show up here."));
                } else {
                    kids.push(chart(cx, &s));
                    let n = s.models.len();
                    for (i, m) in s.models.iter().enumerate() {
                        let face = kit::brand(brand_for(&m.provider), 23.).color(t.text).shrink0();
                        let cost = if m.free { "Free".to_string() } else { money(m.cost) };
                        kids.push(use_row(&t, face, &m.title, m.tokens, cost, i + 1 == n).key(("m", &m.provider, &m.model)));
                    }
                    if !s.projects.is_empty() {
                        kids.push(label(&t, "Projects", 40.));
                        let n = s.projects.len();
                        for (i, p) in s.projects.iter().enumerate() {
                            let face = icon("folder", 23.).color(t.text).shrink0();
                            kids.push(use_row(&t, face, &p.project, p.tokens, money(p.cost), i + 1 == n).key(("p", &p.project)));
                        }
                    }
                }
                if s.cut {
                    kids.push(kit::note(&t, "Only the last 500 days are shown."));
                }
            }
        }
        if let Some(l) = limits.data.filter(|l| !l.items.is_empty()) {
            kids.push(label(&t, "Limits", 40.));
            let n = l.items.len();
            for (i, x) in l.items.iter().enumerate() {
                let when = x.resets.map(|r| format!(", resets {} {}", if kit::days_ago(cx, r) == 0 { "at" } else { "on" }, kit::when(cx, r))).unwrap_or_default();
                let pct = (x.used * 100.).round().clamp(0., 100.) as u32;
                let face = kit::brand(&x.icon, 23.).color(t.text).shrink0();
                let color = if pct >= 90 { t.bad } else { t.text };
                let right = rich([span(format!("{pct}%")).color(color)]).text_size(15.).nowrap();
                kids.push(super::item(&t, Some(face), &x.title, &format!("{}{when}", x.window), Some(right), 63., i + 1 == n).key(("l", &x.title)));
            }
        }
        let list = kit::list(cx, "", 200., kids);
        let share = kit::circ(&t, "share", "Share").tap(move |s: &mut Usage, cx| {
            match data.clone() {
                Some(d) => s.share(cx, &d),
                None => cx.toast("Nothing to share yet"),
            }
        });
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(share)), kit::dock(cx, Tab::More, "Tell Vouy")])
    }
}

#[cfg(test)]
mod tests {
    use super::{long_tokens, money, short_tokens};

    #[test]
    fn token_words() {
        assert_eq!(long_tokens(4_200_000), "4.2 million tokens");
        assert_eq!(long_tokens(3_000_000), "3 million tokens");
        assert_eq!(long_tokens(820_000), "820 thousand tokens");
        assert_eq!(short_tokens(2_900_000), "2.9 M");
        assert_eq!(short_tokens(300_000), "0.3 M");
        assert_eq!(money(11.8), "$11.80");
    }
}
