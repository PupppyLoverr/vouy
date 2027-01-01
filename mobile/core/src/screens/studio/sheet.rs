use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use super::calc::{self, cell_name, col_name};
use super::save::Saves;
use super::{Do, act, args};
use crate::app::{Asked, Cx, Screen, Theme};
use crate::kit;
use crate::ui::{Color, Drag, Node, Phase, Role, center, div, hex, input, row, text, white};

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct SheetFile {
    pub path: String,
    pub name: String,
    pub place: String,
    pub stamp: String,
    pub rows: usize,
    pub cols: usize,
    pub text: Vec<Vec<String>>,
    pub shown: Vec<Vec<String>>,
    pub cut: bool,
}

impl SheetFile {
    fn raw(&self, r: usize, c: usize) -> &str {
        self.text.get(r).and_then(|x| x.get(c)).map_or("", String::as_str)
    }

    fn seen(&self, r: usize, c: usize) -> &str {
        self.shown.get(r).and_then(|x| x.get(c)).map_or("", String::as_str)
    }
}

const NUM: f32 = 34.;
const HEAD: f32 = 28.;
const ROW: f32 = 36.;

fn width(c: usize) -> f32 {
    if c == 0 { 112. } else { 82. }
}

fn left_of(c: usize) -> f32 {
    if c == 0 { 0. } else { 112. + 82. * (c - 1) as f32 }
}

fn col_at(x: f32) -> usize {
    if x < 112. { 0 } else { 1 + ((x - 112.) / 82.) as usize }
}

pub fn order(file: &SheetFile, sort: Option<(usize, bool)>) -> Vec<usize> {
    let n = file.text.len();
    let mut rows: Vec<usize> = (0..n).collect();
    let Some((c, up)) = sort else { return rows };
    if n < 3 {
        return rows;
    }
    let formula = |r: usize| file.text[r].iter().any(|t| t.starts_with('='));
    let mut tail_from = n;
    while tail_from > 1 && formula(tail_from - 1) {
        tail_from -= 1;
    }
    let fixed = |r: usize| r == 0 || r >= tail_from;
    let mut middle: Vec<usize> = rows.iter().copied().filter(|r| !fixed(*r)).collect();
    middle.sort_by(|a, b| {
        let (x, y) = (file.seen(*a, c), file.seen(*b, c));
        match (x.trim().is_empty(), y.trim().is_empty()) {
            (true, true) => return std::cmp::Ordering::Equal,
            (true, false) => return std::cmp::Ordering::Greater,
            (false, true) => return std::cmp::Ordering::Less,
            _ => {}
        }
        let o = match (calc::number(x), calc::number(y)) {
            (Some(p), Some(q)) => p.total_cmp(&q),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => x.to_lowercase().cmp(&y.to_lowercase()),
        };
        if up { o } else { o.reverse() }
    });
    let tail: Vec<usize> = rows.iter().copied().filter(|r| *r != 0 && fixed(*r)).collect();
    rows = vec![0];
    rows.extend(middle);
    rows.extend(tail);
    rows
}

struct Colors {
    head: Color,
    edge: Color,
    grid: Color,
    pick: Color,
    pick_ink: Color,
}

fn colors(t: &Theme) -> Colors {
    if t.dark {
        Colors { head: hex(0x1d1d1f), edge: hex(0x2c2c2e), grid: hex(0x242426), pick: hex(0x23405c), pick_ink: white(1.) }
    } else {
        Colors { head: hex(0xf2f2f4), edge: hex(0xe0e0e4), grid: hex(0xe8e8ec), pick: hex(0xd6e4ff), pick_ink: hex(0x0d0d0d) }
    }
}


pub struct Sheet {
    path: String,
    pub sel: (usize, usize),
    x: f32,
    y: f32,
    start: (f32, f32),
    last: Option<(Instant, f32, f32)>,
    speed: (f32, f32),
    fling: u32,
    editing: Option<String>,
    sort: Option<(usize, bool)>,
    saves: Saves,
}

impl Sheet {
    pub fn new(path: &str) -> Self {
        Self {
            path: path.into(),
            sel: (0, 0),
            x: 0.,
            y: 0.,
            start: (0., 0.),
            last: None,
            speed: (0., 0.),
            fling: 0,
            editing: None,
            sort: None,
            saves: Saves::default(),
        }
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<SheetFile> {
        cx.get("studio.read", args(path))
    }

    fn limits(&self, cx: &Cx, f: &SheetFile) -> (f32, f32) {
        let cols = (f.cols.max(1) + 6) as f32;
        let wide = 112. + 82. * (cols - 1.) - (cx.room.w - NUM);
        let rows = (f.rows.max(1) + 60) as f32;
        let tall = rows * ROW - (cx.room.h - cx.room.top - 57. - HEAD - 206. * cx.grow().max(1.));
        (wide.max(0.), tall.max(0.))
    }

    fn tall(cx: &Cx) -> f32 {
        (((cx.room.h - cx.room.top - 57. - HEAD - 206. * cx.grow().max(1.)) / ROW).floor() * ROW).max(ROW * 3.)
    }

    fn go_to(&mut self, cx: &Cx, r: usize, c: usize) {
        self.sel = (r, c);
        let above = (r.saturating_sub(1)) as f32 * ROW;
        self.y = self.y.max((r as f32 + 2.) * ROW - Self::tall(cx)).min(above).max(0.);
    }

    fn pan(&mut self, cx: &mut Cx, d: Drag) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let (mx, my) = self.limits(cx, &f);
        match d.phase {
            Phase::Start => {
                self.start = (self.x, self.y);
                self.fling += 1;
                self.last = Some((Instant::now(), d.dx, d.dy));
                self.speed = (0., 0.);
            }
            Phase::Move => {
                let now = Instant::now();
                if let Some((t, lx, ly)) = self.last {
                    let dt = now.duration_since(t).as_secs_f32().max(0.001);
                    self.speed = ((d.dx - lx) / dt, (d.dy - ly) / dt);
                }
                self.last = Some((now, d.dx, d.dy));
                self.x = (self.start.0 - d.dx).clamp(0., mx);
                self.y = (self.start.1 - d.dy).clamp(0., my);
            }
            Phase::End => {
                self.fling += 1;
                let n = self.fling;
                self.glide(cx, n);
            }
            Phase::Cancel => {}
        }
        cx.dirty();
    }

    fn glide(&mut self, cx: &mut Cx, n: u32) {
        if n != self.fling || (self.speed.0.abs() < 40. && self.speed.1.abs() < 40.) {
            return;
        }
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let (mx, my) = self.limits(cx, &f);
        self.x = (self.x - self.speed.0 * 0.016).clamp(0., mx);
        self.y = (self.y - self.speed.1 * 0.016).clamp(0., my);
        self.speed = (self.speed.0 * 0.93, self.speed.1 * 0.93);
        cx.dirty();
        cx.after(16, move |s: &mut Sheet, cx| s.glide(cx, n));
    }

    fn pick(&mut self, cx: &mut Cx, r: usize, c: usize) {
        if self.sel == (r, c) && self.editing.is_none() {
            let raw = Self::data(cx, &self.path).data.map(|f| f.raw(r, c).to_string()).unwrap_or_default();
            self.editing = Some(raw);
        } else {
            if self.editing.is_some() {
                self.commit(cx);
            }
            self.sel = (r, c);
        }
        cx.dirty();
    }

    fn commit(&mut self, cx: &mut Cx) {
        let Some(words) = self.editing.take() else { return };
        let (r, c) = self.sel;
        self.set(cx, r, c, words);
        cx.blur();
    }

    fn set(&mut self, cx: &mut Cx, r: usize, c: usize, words: String) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        if f.raw(r, c) == words {
            return;
        }
        let w2 = words.clone();
        self.change(cx, json!({"cell": cell_name(r, c), "text": words}), move |grid| {
            while grid.len() <= r {
                grid.push(Vec::new());
            }
            if grid[r].len() <= c {
                grid[r].resize(c + 1, String::new());
            }
            grid[r][c] = w2;
        });
    }

    fn change(&mut self, cx: &mut Cx, edit: Value, local: impl FnOnce(&mut Vec<Vec<String>>) + 'static) {
        cx.guess("studio.read", &args(&self.path), move |v| {
            let mut grid: Vec<Vec<String>> = serde_json::from_value(v["text"].clone()).unwrap_or_default();
            local(&mut grid);
            let wide = grid.iter().map(Vec::len).max().unwrap_or(0);
            grid.iter_mut().for_each(|row| row.resize(wide, String::new()));
            v["shown"] = json!(calc::work(&grid));
            v["rows"] = json!(grid.len());
            v["cols"] = json!(wide);
            v["text"] = json!(grid);
        });
        let path = self.path.clone();
        self.saves.push(cx, &path, edit);
    }

    fn add_row(&mut self, cx: &mut Cx) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let formula = |r: usize| f.text.get(r).is_some_and(|row| row.iter().any(|t| t.starts_with('=')));
        let mut tail = f.rows;
        while tail > 1 && formula(tail - 1) {
            tail -= 1;
        }
        let mut cells = Vec::new();
        for i in tail..f.rows {
            for j in 0..f.cols {
                let now = f.raw(i, j);
                let next = shift_refs(now, tail.saturating_sub(1));
                if next != now || now.starts_with('=') {
                    cells.push((i + 1, j, next));
                }
            }
        }
        let sent: Vec<Value> = cells.iter().map(|(r, c, t)| json!({"cell": cell_name(*r, *c), "text": t})).collect();
        let cols = f.cols;
        self.change(cx, json!({"insert_row": tail + 1, "cells": sent}), move |grid| {
            grid.insert(tail.min(grid.len()), vec![String::new(); cols]);
            for (r, c, t) in cells {
                if let Some(cell) = grid.get_mut(r).and_then(|row| row.get_mut(c)) {
                    *cell = t;
                }
            }
        });
        self.go_to(cx, tail, 0);
        self.editing = Some(String::new());
        cx.dirty();
    }

    fn delete_row(&mut self, cx: &mut Cx) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let r = self.sel.0;
        if r >= f.rows || f.rows < 2 {
            return;
        }
        self.change(cx, json!({"delete_row": r + 1}), move |grid| {
            if r < grid.len() {
                grid.remove(r);
            }
        });
        self.sel = (r.min(f.rows - 2), self.sel.1);
        cx.dirty();
    }

    fn sort_by(&mut self, cx: &mut Cx, c: usize, up: bool) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        self.sort = Some((c, up));
        let order = order(&f, Some((c, up)));
        if order.iter().enumerate().all(|(i, r)| i == *r) {
            cx.dirty();
            return;
        }
        self.change(cx, json!({"sort": {"col": col_name(c), "down": !up}}), move |grid| {
            let old = grid.clone();
            *grid = order.iter().filter_map(|r| old.get(*r).cloned()).collect();
        });
        cx.dirty();
    }

    fn total(&mut self, cx: &mut Cx) {
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let c = self.sel.1;
        let last = (1..f.rows).rev().find(|r| calc::number(f.seen(*r, c)).is_some() && !f.raw(*r, c).starts_with('=')).unwrap_or(1);
        let at = (last + 1..f.rows + 1).find(|r| f.raw(*r, c).is_empty()).unwrap_or(f.rows);
        let formula = format!("=SUM({}2:{}{})", col_name(c), col_name(c), last + 1);
        self.set(cx, at, c, formula);
        self.go_to(cx, at, c);
    }
}

fn shift_refs(v: &str, from: usize) -> String {
    if !v.starts_with('=') {
        return v.to_string();
    }
    let mut out = String::new();
    let cs: Vec<char> = v.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_uppercase() && (i == 0 || !cs[i - 1].is_ascii_alphanumeric()) {
            let s = i;
            while i < cs.len() && cs[i].is_ascii_uppercase() {
                i += 1;
            }
            let d = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            let letters: String = cs[s..d].iter().collect();
            let digits: String = cs[d..i].iter().collect();
            match digits.parse::<usize>() {
                Ok(n) if n > from => out.push_str(&format!("{letters}{}", n + 1)),
                _ => out.push_str(&format!("{letters}{digits}")),
            }
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

impl Screen for Sheet {
    fn close(&mut self, cx: &mut Cx) {
        self.commit(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        self.saves.sync(&f.stamp);
        let k = colors(&t);
        let top = cx.room.top + 57.;
        let w = cx.room.w;
        let body_h = Self::tall(cx);
        let (sx, sy) = (self.x, self.y);
        let c0 = col_at(sx);
        let c1 = col_at(sx + w - NUM) + 1;
        let max_c = f.cols.max(1) + 6;
        let cols: Vec<usize> = (c0..c1.min(max_c)).collect();
        let order: Vec<usize> = (0..f.text.len()).collect();
        let r0 = (sy / ROW).floor() as usize;
        let r1 = ((sy + body_h) / ROW).ceil() as usize + 1;

        let mut head = div().abs().left(0.).right(0.).top(top).h(HEAD).bg(k.head).color(t.muted).text_size(13.).keep_look().clip().key("head").drag(|s: &mut Sheet, cx, d| s.pan(cx, d));
        head = head.child(div().abs().left(0.).top(0.).wh(NUM, HEAD).edge(0., 1., 0., 0., k.edge));
        for &c in &cols {
            let on = c == self.sel.1;
            let x = NUM + left_of(c) - sx;
            let mark = self.sort.filter(|s| s.0 == c).map(|s| if s.1 { " \u{2191}" } else { " \u{2193}" }).unwrap_or("");
            head = head.child(
                center()
                    .abs()
                    .left(x)
                    .top(0.)
                    .wh(width(c), HEAD)
                    .pr(1.)
                    .edge(0., 1., 0., 0., k.edge)
                    .when(on, |n| n.bg(k.pick).color(k.pick_ink))
                    .child(text(format!("{}{mark}", col_name(c))).leading(HEAD))
                    .key(("h", c))
                    .tap(move |s: &mut Sheet, cx| {
                        let up = !matches!(s.sort, Some((sc, true)) if sc == c);
                        s.sort_by(cx, c, up);
                    }),
            );
        }
        head = head.child(div().abs().left(0.).top(0.).wh(NUM, HEAD).bg(k.head).edge(0., 1., 0., 0., k.edge));

        let mut body = div().abs().left(0.).right(0.).top(top + HEAD).h(body_h).clip().key("grid").drag(|s: &mut Sheet, cx, d| s.pan(cx, d));
        for vr in r0..r1 {
            let r = order.get(vr).copied().unwrap_or(vr);
            let y = vr as f32 * ROW - sy;
            let bold = r == 0 || f.text.get(r).is_some_and(|x| x.iter().any(|t| t.starts_with('=')));
            let mut line = div().abs().left(0.).right(0.).top(y).h(ROW).text_size(15.).keep_look().key(("r", vr));
            for &c in &cols {
                let x = NUM + left_of(c) - sx;
                let raw = f.seen(r, c);
                let num = calc::number(raw).is_some() || raw.starts_with('#');
                let words = if num { calc::pretty(raw) } else { raw.to_string() };
                let picked = (r, c) == self.sel;
                let mut cell = row()
                    .abs()
                    .left(x)
                    .top(0.)
                    .wh(width(c), ROW)
                    .pad(0., 11., 1., 10.)
                    .edge(0., 1., 1., 0., k.grid)
                    .weight(if bold { 600 } else { 400 })
                    .key(("c", c))
                    .role(Role::Button)
                    .say(cell_name(r, c))
                    .tap(move |s: &mut Sheet, cx| s.pick(cx, r, c));
                if num || (r == 0 && c > 0) {
                    cell = cell.at_end();
                }
                if raw.starts_with('#') {
                    cell = cell.color(t.bad);
                }
                cell = cell.child(text(words).one_line());
                if picked {
                    cell = cell.inner(0., 0., 0., 2., t.info);
                }
                line = line.child(cell);
            }
            let on = r == self.sel.0;
            line = line.child(
                center()
                    .abs()
                    .left(0.)
                    .top(0.)
                    .wh(NUM, ROW)
                    .bg(if on { k.pick } else { k.head })
                    .color(if on { k.pick_ink } else { t.muted })
                    .text_size(13.)
                    .pb(1.)
                    .edge(0., 0., 1., 0., k.edge)
                    .child(text(format!("{}", r + 1)))
                    .key("n"),
            );
            body = body.child(line);
        }

        let (r, c) = self.sel;
        let raw = f.raw(r, c).to_string();
        let above = match &self.editing {
            Some(words) => kit::tinted(row().h(44.).w(cx.room.w - 40.).px(15.).gap(10.), &t, kit::pill_tint(&t), 10., 22.)
                .child(text(cell_name(r, c)).text_size(15.).color(t.muted).nowrap())
                .child(
                    input(words.clone(), "Text, a number or =SUM(...)")
                        .flex1()
                        .h(44.)
                        .font(15., 44.)
                        .focus_now(true)
                        .key("edit")
                        .typed(|s: &mut Sheet, _, w| s.editing = Some(w.to_string()))
                        .submit(|s: &mut Sheet, cx| s.commit(cx)),
                )
                .child(text("Done").text_size(15.).weight(600).nowrap().role(Role::Button).tap(|s: &mut Sheet, cx| s.commit(cx))),
            None => {
                let shown = if raw.is_empty() { "Empty".to_string() } else { raw.clone() };
                kit::tinted(row().h(38.).px(15.).gap(8.).shrink0().text_size(15.).weight(500), &t, kit::pill_tint(&t), 10., 19.)
                    .role(Role::Button)
                    .say(format!(" {}  {} ", cell_name(r, c), shown))
                    .child(text(cell_name(r, c)).weight(400).track(0.).color(t.muted).nowrap())
                    .child(text(shown).mono().track(0.).weight(400).nowrap().one_line().color(if raw.is_empty() { t.muted } else { t.text }))
                    .tap(move |s: &mut Sheet, cx| {
                        s.editing = Some(raw.clone());
                        cx.dirty();
                    })
            }
        };
        let path = self.path.clone();
        let menu: Vec<(&'static str, String, Do)> = vec![
            ("plus", "Add a row".into(), act(|cx| _ = cx.under::<Sheet>(|s, cx| s.add_row(cx)))),
            ("st-sheet", format!("Add a total to {}", col_name(c)), act(|cx| _ = cx.under::<Sheet>(|s, cx| s.total(cx)))),
            ("filter", format!("Sort by {}", col_name(c)), act(move |cx| _ = cx.under::<Sheet>(move |s, cx| {
                let up = s.sort != Some((c, true));
                s.sort_by(cx, c, up);
            }))),
            ("trash", format!("Delete row {}", r + 1), act(|cx| _ = cx.under::<Sheet>(|s, cx| s.delete_row(cx)))),
            ("download", "Export as CSV".into(), super::export(&path, Some("csv"))),
        ];
        let sub = match (f.cut, f.place.is_empty()) {
            (true, _) => format!("Only the first {} rows shown", f.text.len()),
            (false, true) => String::new(),
            (false, false) => format!("Saved to {}", f.place),
        };
        let name = if f.name.is_empty() { super::stem(&self.path) } else { f.name.clone() };
        let ask = super::ask_vouy(&self.path, &format!("In {}, ", if f.place.is_empty() { name.clone() } else { f.place.clone() }));
        div()
            .bg(t.bg)
            .child(body)
            .child(head)
            .child(div().abs().left(0.).right(0.).top(0.).h(top).bg(t.bg).key("cover"))
            .child(super::bar(cx, &name, &sub, super::export(&self.path, Some("csv")), super::more(menu)))
            .child(super::foot(cx, "Ask about this sheet", ask, Some(above)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_move_down() {
        assert_eq!(shift_refs("=SUM(C2:C8)", 5), "=SUM(C2:C9)");
        assert_eq!(shift_refs("=A1+B7", 6), "=A1+B8");
        assert_eq!(shift_refs("Total", 1), "Total");
    }

    #[test]
    fn sort_keeps_head_and_totals() {
        let text: Vec<Vec<String>> = [["Item", "Q1"], ["b", "30"], ["a", "5"], ["Total", "=SUM(B2:B3)"]].iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
        let f = SheetFile { shown: calc::work(&text), rows: 4, cols: 2, text, ..Default::default() };
        assert_eq!(order(&f, Some((1, true))), vec![0, 2, 1, 3]);
        assert_eq!(order(&f, Some((0, false))), vec![0, 1, 2, 3]);
        assert_eq!(order(&f, None), vec![0, 1, 2, 3]);
    }

    #[test]
    fn sort_matches_the_server_and_its_answer_fits() {
        let text: Vec<Vec<String>> = [["n", "x"], ["10", "=A2*2"], ["9", "b"], ["", "c"], ["zed", "d"]].iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
        let f = SheetFile { shown: calc::work(&text), rows: 5, cols: 2, text, ..Default::default() };
        assert_eq!(order(&f, Some((0, true))), vec![0, 2, 1, 4, 3]);
        assert_eq!(order(&f, Some((0, false))), vec![0, 4, 1, 2, 3]);
        let real: SheetFile = serde_json::from_value(json!({"rows": 4, "cols": 2, "text": [["Item", "Q1"], ["Tools", "310"], ["Hosting", "420"], ["Total", "=SUM(B2:B3)"]], "shown": [["Item", "Q1"], ["Tools", "310"], ["Hosting", "420"], ["Total", "730"]], "cut": false, "path": "/home/sam/work/aurora/c.csv", "kind": "sheet", "name": "C", "project": "aurora", "place": "aurora/c.csv", "at": 1798720388u64, "stamp": "14de9b676921e002ba708e71"})).unwrap();
        assert_eq!((real.rows, real.seen(3, 1), real.stamp.as_str()), (4, "730", "14de9b676921e002ba708e71"));
        assert_eq!(order(&real, Some((1, true))), vec![0, 1, 2, 3]);
    }
}
