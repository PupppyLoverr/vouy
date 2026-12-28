//! The scenes that are written and not in the film yet: outlines under the map of the whole film.

use std::sync::Arc;

use gpui::{App, Div, IntoElement, MouseButton, SharedString, Stateful, div, prelude::*, px};
use vv_core::Id;
use vv_core::papers::SceneCard;

use crate::map::Map;
use crate::names::length_name;
use crate::papers::{self, total};
use crate::state::app;
use crate::theme::{BW, R_CLIP, Sizes, Theme};
use crate::ui::{Item, Place, command_item, frame_line, h, item, nth, open_menu, v};

/// No outline is narrower: its name can be read.
const LEAST: f32 = 132.;
const TALL: f32 = 78.;
const GAP: f32 = 8.;
/// The line that says what follows.
const HEAD: f32 = 30.;

#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub card: Id,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    row: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub all: Vec<Outline>,
    /// The names of the chapters and where they stand.
    chapters: Vec<(f32, String)>,
    top: f32,
    pub height: f32,
}

impl Plan {
    /// `scale` is how wide a second is, `top` where the map ends.
    pub fn new(cards: &[&Arc<SceneCard>], left: f32, width: f32, scale: f32, top: f32) -> Plan {
        if cards.is_empty() {
            return Plan::default();
        }
        let mut plan = Plan { top, ..Default::default() };
        let (mut x, mut row) = (left, 0);
        let at = |row: usize| top + HEAD + row as f32 * (TALL + GAP);
        for (i, c) in cards.iter().enumerate() {
            let w = (c.seconds as f32 * scale).clamp(LEAST.min(width), width);
            let new = i == 0 || cards[i - 1].chapter != c.chapter;
            if i > 0 && (new || x + w > left + width + 0.5) {
                (x, row) = (left, row + 1);
            }
            if new && !c.chapter.is_empty() {
                plan.chapters.push((at(row), c.chapter.clone()));
            }
            plan.all.push(Outline { card: c.id, x, y: at(row), w, row });
            x += w + GAP;
        }
        plan.height = at(row) + TALL + GAP * 2. - top;
        plan
    }

    /// The card an arrow key goes to. None at the edge.
    pub fn step(&self, card: Id, dx: isize, dy: isize) -> Option<Id> {
        let at = self.all.iter().position(|o| o.card == card)?;
        if dx != 0 {
            return self.all.get(at.checked_add_signed(dx)?).map(|o| o.card);
        }
        let own = &self.all[at];
        let row = own.row.checked_add_signed(dy)?;
        let far = |o: &&Outline| (o.x + o.w / 2. - own.x - own.w / 2.).abs();
        self.all.iter().filter(|o| o.row == row).min_by(|a, b| far(a).total_cmp(&far(b))).map(|o| o.card)
    }
}

/// How wide a second is: as on the map, or so that most cards have room for a few words where there is no map.
pub fn scale(map: &Map, fps: f64, cards: &[&Arc<SceneCard>]) -> f32 {
    if map.cells.iter().any(|c| c.scene.is_some()) {
        return (map.scale * fps) as f32;
    }
    let mut all: Vec<f64> = cards.iter().map(|c| c.seconds).collect();
    all.sort_by(f64::total_cmp);
    190. / all.get(all.len() / 2).copied().unwrap_or(1.).max(1.) as f32
}

/// The menu of a planned scene.
fn menu(cx: &App) -> Vec<Item> {
    vec![
        item("Rename", |w, cx| crate::commands::run("card.rename", w, cx)).keys("F2").into(),
        command_item("card.lay", cx),
        Item::Line,
        command_item("card.earlier", cx),
        command_item("card.later", cx),
        command_item("card.new", cx),
        Item::Line,
        command_item("card.remove", cx),
    ]
}

fn outline(o: &Outline, c: &SceneCard, number: usize, chosen: bool, cx: &App) -> Stateful<Div> {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let id = c.id;
    let says = if c.purpose.is_empty() { c.words.first().map(|w| w.text.clone()).unwrap_or_default() } else { c.purpose.clone() };
    let name = if chosen { s.body.medium() } else { s.body };
    let long = length_name(c.seconds);
    let head = h()
        .w_full()
        .gap(px(7.))
        .child(div().flex_none().text_color(t.dim).child(number.to_string()))
        .child(name.on(div()).flex_1().min_w_0().truncate().child(c.name.clone()))
        .child(s.label.number().on(div()).flex_none().text_color(t.dim).child(long.clone()));
    v().id(nth("planned", id))
        .absolute()
        .left(px(o.x))
        .top(px(o.y))
        .w(px(o.w))
        .h(px(TALL))
        .occlude()
        .px(px(8.))
        .py(px(6.))
        .gap(px(2.))
        .rounded(R_CLIP)
        .border(BW)
        .border_color(t.line2)
        .hover(|d| d.bg(t.hover))
        .child(head)
        .child(s.label.on(div()).w_full().line_clamp(2).text_ellipsis().text_color(t.dim).child(says))
        .when(chosen, |d| d.child(frame_line(R_CLIP, px(0.), px(2.), t.hand)))
        .role(gpui::Role::ListItem)
        .aria_label(format!("{}, planned, {long}", c.name))
        .aria_selected(chosen)
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            papers::pick(Some(id), cx);
            if let Some(f) = crate::whole_film::focus(cx) {
                window.focus(&f, cx);
            }
            if e.click_count == 2 {
                crate::commands::run("card.rename", window, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
            cx.stop_propagation();
            papers::pick(Some(id), cx);
            open_menu(Place::At(e.position), menu(cx), window, cx);
        })
}

/// The outlines with their line and the names of their chapters, in the coordinates of the map.
pub fn draw(plan: &Plan, chosen: Option<Id>, left: f32, cx: &App) -> Vec<gpui::AnyElement> {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    let a = app(cx).read(cx);
    let cards = papers::planned(&a.project);
    if cards.is_empty() {
        return vec![];
    }
    let first = a.sequence().scenes.len() + 1;
    let line = h()
        .absolute()
        .left(px(left))
        .top(px(plan.top))
        .h(px(HEAD - 8.))
        .gap(px(12.))
        .child(s.body.medium().on(div()).child("Planned, not in the film yet"))
        .child(s.label.number().on(div()).text_color(t.dim).child(total(&cards)));
    let names = plan.chapters.iter().map(|(y, name)| {
        let name: SharedString = name.clone().into();
        s.title.on(div()).absolute().left(s.margin).top(px(*y)).w(s.w_chapter - px(12.)).truncate().text_color(t.dim).child(name).into_any_element()
    });
    let all = plan.all.iter().zip(&cards).enumerate().map(|(i, (o, c))| outline(o, c, first + i, chosen == Some(c.id), cx).into_any_element());
    std::iter::once(line.into_any_element()).chain(names).chain(all).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(n: u64, chapters: u64) -> Vec<Arc<SceneCard>> {
        let one = |i| SceneCard { id: 10 + i, name: format!("Scene {i}"), chapter: format!("Part {}", i * chapters / n), seconds: 10. + (i * 7 % 50) as f64, ..Default::default() };
        (0..n).map(|i| Arc::new(one(i))).collect()
    }

    #[test]
    fn forty_outlines_stand_in_rows_and_do_not_touch() {
        for (width, chapters) in [(836., 1), (836., 6), (1_200., 6), (100., 2)] {
            let all = cards(40, chapters);
            let list: Vec<&Arc<SceneCard>> = all.iter().collect();
            let p = Plan::new(&list, 120., width, scale(&Map::default(), 24., &list), 200.);
            assert_eq!((p.all.len(), p.chapters.len()), (40, chapters as usize));
            for w in p.all.windows(2) {
                assert!(w[1].row == w[0].row && w[1].x >= w[0].x + w[0].w + GAP - 0.1 || w[1].row == w[0].row + 1 && w[1].x == 120.);
            }
            assert!(p.all.iter().all(|o| o.x + o.w <= 120. + width + 1. && o.y + TALL < 200. + p.height));
        }
    }

    #[test]
    fn arrow_keys_reach_every_outline_and_stop_at_the_edge() {
        let all = cards(40, 6);
        let list: Vec<&Arc<SceneCard>> = all.iter().collect();
        let p = Plan::new(&list, 0., 836., 5., 0.);
        let (mut at, mut seen) = (10, 1);
        while let Some(next) = p.step(at, 1, 0) {
            (at, seen) = (next, seen + 1);
        }
        assert_eq!((at, seen), (49, 40));
        assert_eq!((p.step(10, -1, 0), p.step(10, 0, -1), p.step(49, 0, 1)), (None, None, None));
        let down = p.step(10, 0, 1).unwrap();
        assert_eq!(p.all.iter().find(|o| o.card == down).unwrap().row, 1);
        assert_eq!(Plan::new(&[], 0., 800., 5., 0.).height, 0.);
    }
}
