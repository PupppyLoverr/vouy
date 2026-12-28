//! The tool Sound (`docs/design.md`, 6.4): the loudness of the whole film, a row for each sound track in its group, and
//! the film beside the rows with its waves and levels.
//!
//! - `sums`: where things stand and what a drag does, without drawing
//! - `rows`: the row of a track
//! - `lanes`: the ruler, the pictures, the clips and the playhead
//! - `waves`: the wave of a clip as it is heard
//! - `meters`: what is heard now, and the loudness of the film
//! - `menus`: the menus of tracks, clips and the whole film

mod lanes;
mod menus;
mod meters;
mod rows;
pub mod sums;
pub mod waves;

use std::rc::Rc;

use gpui::{AnyView, App, AppContext, Context, Entity, FocusHandle, Global, IntoElement, Render, SharedString, StyleRefinement, Window, div, prelude::*, px};
use vv_core::Id;
use vv_core::model::{TrackKind, TrackRole};

use crate::commands::Do;
use crate::registry::{Registry, ToolDef, ToolHead};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{command_button, h, placeholder, scroll_area, v};
use lanes::{Board, Head, Lanes, Top};
use meters::{Curve, Facts, Film};
use rows::{Columns, Row};
use sums::Line;

pub use menus::effects as effects_of;
pub use sums::group_name;

/// How high the curve of the loudness is.
const CURVE: f32 = 40.;

/// Room in the scrolled part above the first row, for the outline of what has the focus.
const ROOM: f32 = 3.;

pub fn register(r: &mut Registry) {
    r.tool(ToolDef {
        id: "sound",
        name: "Sound",
        key: "workspace.sound",
        list: Some("sound"),
        head: |cx| ToolHead { on: about(cx), facts: SharedString::default() },
        make: |_, cx| cx.new(Tool::new).into(),
        side: Some(|_, cx| cx.new(crate::side::Side::new).into()),
    });
    r.tool_head("sound", |head, _, cx| head.fact(facts(cx)));
}

struct Made(AnyView);
impl Global for Made {}

fn facts(cx: &mut App) -> AnyView {
    if cx.try_global::<Made>().is_none() {
        let view = cx.new(Facts::new).into();
        cx.set_global(Made(view));
    }
    cx.global::<Made>().0.clone()
}

/// "6 tracks in 3 groups".
fn about(cx: &App) -> SharedString {
    let q = app(cx).read(cx).sequence().clone();
    let groups: Vec<usize> = q.groups().into_iter().filter(|g| g.0.kind() == TrackKind::Audio).map(|g| g.1.len()).collect();
    count(groups.iter().sum(), groups.len()).into()
}

fn count(tracks: usize, groups: usize) -> String {
    let of = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    if tracks == 0 { "no tracks".into() } else { format!("{} in {}", of(tracks, "track"), of(groups, "group")) }
}

struct Tool {
    board: Entity<Board>,
    top: Entity<Top>,
    lanes: Entity<Lanes>,
    head: Entity<Head>,
    film: Entity<Film>,
    curve: Entity<Curve>,
    rows: Vec<(Id, Entity<Row>)>,
    focus: FocusHandle,
    /// The tool has been on show since it was opened.
    open: bool,
    turn: Rc<dyn Fn(TrackRole, &mut App)>,
    /// The lines the rows were made from.
    seen: Vec<sums::Place>,
}

impl Tool {
    fn new(cx: &mut Context<Self>) -> Self {
        let board = cx.new(Board::new);
        cx.observe(&board, |t: &mut Self, _, cx| {
            if t.follow(cx) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&app(cx), |t: &mut Self, s, cx| t.open &= s.read(cx).frame.tool.as_deref() == Some("sound")).detach();
        let to = board.downgrade();
        let turn: Rc<dyn Fn(TrackRole, &mut App)> = Rc::new(move |role, cx| _ = to.update(cx, |b, cx| b.turn(role, cx)));
        let mut t = Self {
            top: cx.new(|cx| Top::new(board.clone(), cx)),
            lanes: cx.new(|cx| Lanes::new(board.clone(), cx)),
            head: cx.new(|cx| Head::new(board.clone(), cx)),
            film: cx.new(Film::new),
            curve: cx.new(Curve::new),
            rows: vec![],
            focus: cx.focus_handle(),
            open: false,
            turn,
            seen: vec![],
            board,
        };
        t.follow(cx);
        t
    }

    /// Keeps one row for each track that is shown. True when something stands elsewhere now.
    fn follow(&mut self, cx: &mut Context<Self>) -> bool {
        let places = self.board.read(cx).places.clone();
        if places == self.seen {
            return false;
        }
        let mut old = std::mem::take(&mut self.rows);
        for p in &places {
            let Line::Track { track, role, first, last } = p.line else { continue };
            let row = match old.iter().position(|r| r.0 == track) {
                Some(i) => old.swap_remove(i).1,
                None => {
                    let turn = self.turn.clone();
                    cx.new(|cx| Row::new(track, role, turn, cx))
                }
            };
            row.update(cx, |r, cx| r.stand(role, first, last, cx));
            self.rows.push((track, row));
        }
        self.seen = places;
        true
    }
}

impl Render for Tool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let c = Columns::of(&z);
        let still = || StyleRefinement::default().size_full();
        let above = lanes::top_tall(cx);
        let tall = sums::tall_of(&self.seen);
        let right = meters::film_wide(z.small);
        let focus = self.focus.clone();
        if !std::mem::replace(&mut self.open, true) {
            // The keys go to the tool that was opened: Tab walks through its rows.
            let focus = focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        let root = v()
            .id("sound-tool")
            .size_full()
            .track_focus(&self.focus)
            // The lanes keep a press for themselves. The keys of the tool work after it too.
            .capture_any_mouse_down(move |_, window, cx| {
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx)
                }
            })
            .key_context(crate::hand::place::TOOL)
            .on_action(cx.listener(|t, a: &Do, _, cx| match a.0 {
                "timeline.zoom_in" => t.board.update(cx, |b, cx| b.zoom(1.5, cx)),
                "timeline.zoom_out" => t.board.update(cx, |b, cx| b.zoom(1. / 1.5, cx)),
                "timeline.fit" => t.board.update(cx, |b, cx| b.whole(cx)),
                _ => cx.propagate(),
            }))
            .child(div().flex_none().h(px(CURVE)).pt(px(2.)).child(gpui::AnyView::from(self.curve.clone()).cached(still())));
        if self.seen.is_empty() {
            return root.child(div().flex_1().child(placeholder("The film has no sound track yet.", Some(command_button("timeline.add_audio", cx).into_any_element()), cx)));
        }
        let mut lines: Vec<gpui::AnyElement> = vec![];
        for p in &self.seen {
            let row = match &p.line {
                Line::Track { track, .. } => match self.rows.iter().find(|r| r.0 == *track) {
                    Some(r) => gpui::AnyView::from(r.1.clone()).cached(still()).into_any_element(),
                    None => continue,
                },
                Line::Folded { role, tracks } => rows::folded(*role, tracks, self.turn.clone(), window, cx),
            };
            lines.push(div().absolute().left_0().right_0().top(px(p.top)).h(px(p.tall)).child(row).into_any_element());
        }
        let wide = c.whole();
        root.child(
            h().flex_1()
                .min_h_0()
                .items_stretch()
                .border_t_1()
                .border_color(t.line)
                .child(
                    v().flex_1()
                        .min_w_0()
                        .relative()
                        .child(
                            h().flex_none()
                                .h(px(above - ROOM))
                                .items_stretch()
                                .child(
                                    h().flex_none()
                                        .w(px(wide))
                                        .items_end()
                                        .pl(px(c.margin + c.group))
                                        .pr(px(16.))
                                        .child(z.label.on(h()).flex_1().h(z.h_btn).text_color(t.dim).child("Pictures"))
                                        .child(rows::all_tracks(cx)),
                                )
                                .child(div().flex_1().min_w_0().child(gpui::AnyView::from(self.top.clone()).cached(still()))),
                        )
                        .child(
                            div().flex_1().min_h_0().child(
                                scroll_area("tracks").track(&self.board.read(cx).scroller).on(t.bg).child(
                                    h().flex_none()
                                        .w_full()
                                        .h(px(ROOM + tall + 6.))
                                        .pt(px(ROOM))
                                        .items_start()
                                        .child(div().relative().flex_none().w(px(wide)).h(px(tall)).children(lines))
                                        .child(div().flex_1().min_w_0().h(px(tall)).child(gpui::AnyView::from(self.lanes.clone()).cached(still()))),
                                ),
                            ),
                        )
                        .child(div().absolute().top_0().bottom_0().left(px(wide)).right_0().child(self.head.clone())),
                )
                .child(div().flex_none().w(px(right)).child(self.film.clone())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_counts_tracks_and_groups() {
        assert_eq!(count(6, 3), "6 tracks in 3 groups");
        assert_eq!(count(1, 1), "1 track in 1 group");
        assert_eq!(count(0, 0), "no tracks");
    }
}
