//! The cursors of the agents, and the outlines of what they work on.

use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, FontWeight, Hsla, MouseDownEvent, PathBuilder, Pixels, Point, TextAlign, TextRun, Window, div, fill, font, point, prelude::*,
    px, rgb, size,
};
use vouy_design_agents::{NAMES, RunId};
use vouy_design_core::doc::{Document, NodeId, Rect, Vec2};

use crate::canvas::Gesture;
use crate::commands::Tool;
use crate::overlays::menus::Menu;
use crate::ui;
use crate::workspace::Workspace;

const COLORS: [u32; 8] = [0x1a8cf5, 0xd9468f, 0x7c5cf0, 0xd9822b, 0x1f9d6b, 0xd64545, 0x0e9bb0, 0x9a7b1c];
/// How long the cursor takes from one layer to the next, in seconds.
const LEG: f32 = 0.55;
const MAX_STOPS: usize = 5;
const MAX_OUTLINES: usize = 40;
const MAX_WORDS: usize = 44;

pub struct Hand {
    pub run: RunId,
    pub member: usize,
    pub ids: Vec<NodeId>,
    pub text: String,
    /// The places it goes to, in page units. The first is where it comes from.
    way: Vec<Vec2>,
    start: Instant,
    /// Where it was drawn last.
    drawn: Bounds<Pixels>,
}

pub fn color(member: usize) -> Hsla {
    rgb(COLORS[member % COLORS.len()]).into()
}

pub fn name(member: usize) -> &'static str {
    NAMES[member % NAMES.len()]
}

impl Hand {
    /// Where it is now, and whether it still moves.
    fn at(&self) -> (Vec2, bool) {
        let legs = self.way.len() - 1;
        let time = self.start.elapsed().as_secs_f32() / LEG;
        let leg = time as usize;
        if leg >= legs {
            return (self.way[legs], false);
        }
        let k = time.fract();
        // Slow at both ends.
        let k = k * k * (3. - 2. * k);
        let (a, b) = (self.way[leg], self.way[leg + 1]);
        (Vec2::new(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k), true)
    }
}

/// Whether an area shows all of another, with a hair to spare for rounding.
fn holds(area: Rect, part: Rect) -> bool {
    let e = 1.;
    part.x >= area.x - e && part.y >= area.y - e && part.x + part.w <= area.x + area.w + e && part.y + part.h <= area.y + area.h + e
}

impl Workspace {
    fn on_this_page(&self, id: NodeId) -> bool {
        let page = self.ed.page();
        let mut at = Some(id);
        while let Some(id) = at {
            if id == page {
                return true;
            }
            at = self.ed.doc.get(id).and_then(|n| n.parent);
        }
        false
    }

    /// The color of the agent that works on a layer.
    pub fn hand_on(&self, id: NodeId) -> Option<Hsla> {
        self.ai.hands.iter().find(|h| h.ids.contains(&id)).map(|h| color(h.member))
    }

    pub(super) fn point_hand(&mut self, run: RunId, member: usize, ids: Vec<NodeId>, text: String, cx: &mut Context<Self>) {
        let ids: Vec<NodeId> = ids.into_iter().filter(|id| *id != self.ed.page() && self.on_this_page(*id)).collect();
        let step = ids.len().div_ceil(MAX_STOPS).max(1);
        // The last layer is where it rests.
        let mut stops: Vec<Vec2> =
            ids.iter().rev().step_by(step).filter_map(|id| self.ed.bounds(*id)).map(|b| Vec2::new(b.x + b.w * 0.6, b.y + b.h * 0.6)).collect();
        stops.reverse();
        let old = self.ai.hands.iter().position(|h| h.run == run && h.member == member);
        let from = old.map(|i| self.ai.hands[i].at().0);
        let mut way: Vec<Vec2> = from.into_iter().collect();
        way.append(&mut stops);
        if way.is_empty() {
            way.push(self.middle());
        }
        if cx.reduce_motion() {
            way.drain(..way.len() - 1);
        }
        let hand = Hand { run, member, ids, text, way, start: Instant::now(), drawn: Bounds::default() };
        let near = hand.ids.last().copied();
        match old {
            Some(i) => {
                // A step without layers, such as a look at the design, leaves the outlines.
                let before = std::mem::replace(&mut self.ai.hands[i], hand);
                if near.is_none() {
                    self.ai.hands[i].ids = before.ids;
                }
            }
            None => self.ai.hands.push(hand),
        }
        if self.ai.follow == Some((run, member))
            && let Some(id) = near
        {
            self.follow_to(id, cx);
        }
        self.hover_changed(cx);
    }

    /// Shows the frame on the page that a layer is in.
    fn follow_to(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let mut top = id;
        while let Some(parent) = self.ed.doc.get(top).and_then(|n| n.parent).filter(|p| *p != self.ed.page()) {
            top = parent;
        }
        self.fly_to(self.ed.bounds(top), cx);
    }

    /// Moves out until the screens that a request added are in view, beside those that are.
    pub(super) fn show_new_screens(&mut self, run: RunId, cx: &mut Context<Self>) {
        let Some(states) = self.ai.runs.iter().find(|r| r.id == run).and_then(|r| r.states.as_ref()) else { return };
        let (page, area) = (self.ed.page(), self.free_page());
        let children = |doc: &Document| doc.get(page).map(|p| p.children.clone()).unwrap_or_default();
        let old = children(&states[0]);
        let new: Vec<Rect> = self.ed.page_node().children.iter().filter(|id| !old.contains(id)).filter_map(|id| self.ed.bounds(*id)).collect();
        if new.iter().all(|b| holds(area, *b)) {
            return;
        }
        let seen = old.iter().filter_map(|id| self.ed.bounds(*id)).filter(|b| b.intersects(&area));
        let all = seen.chain(new).reduce(|a, b| a.union(&b));
        self.fly_to(all, cx);
    }

    /// The canvas got another shape. A page that was all in view stays so, and otherwise its middle stays in the middle.
    pub(super) fn keep_shown(&mut self, before: Rect, cx: &mut Context<Self>) {
        let after = self.free();
        let (was, now) = (self.page_part(before), self.free_page());
        let Some(all) = self.ed.page_bounds().filter(|_| before != after && !self.home) else { return };
        if holds(was, all) {
            if !holds(now, all) {
                self.fly_to(Some(all), cx);
            }
        } else if before.x + before.w != after.x + after.w {
            self.fly_by((before.x + before.w / 2.) - (after.x + after.w / 2.), cx);
        }
    }

    pub(super) fn drop_hand(&mut self, run: RunId, member: usize, cx: &mut Context<Self>) {
        self.ai.hands.retain(|h| h.run != run || h.member != member);
        if self.ai.follow == Some((run, member)) {
            self.ai.follow = None;
        }
        self.menu.take_if(|(m, _)| *m == Menu::Hand(run, member as u8));
        self.hover_changed(cx);
    }

    pub fn paint_hands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for hand in &self.ai.hands {
            let ink = color(hand.member);
            for id in hand.ids.iter().take(MAX_OUTLINES).filter(|id| self.ed.doc.get(**id).is_some() && self.on_this_page(**id)) {
                self.outline(&self.screen_corners(*id), 1.5, ink, window);
            }
        }
        let (mut moving, mut taken) = (false, Vec::new());
        for i in 0..self.ai.hands.len() {
            let hand = &self.ai.hands[i];
            let (at, more) = hand.at();
            moving |= more;
            let drawn = self.paint_hand(self.at(at), hand.member, &hand.text, &mut taken, window, cx);
            self.ai.hands[i].drawn = drawn;
        }
        if moving {
            window.request_animation_frame();
        }
    }

    /// An arrow with a bubble that says who it is and what it does.
    fn paint_hand(
        &self,
        at: Point<Pixels>,
        member: usize,
        text: &str,
        taken: &mut Vec<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Bounds<Pixels> {
        let ink = color(member);
        let p = |x: f32, y: f32| point(at.x + px(x), at.y + px(y));
        for (mut path, tone) in [(PathBuilder::fill(), ink), (PathBuilder::stroke(px(1.4)), gpui::white())] {
            path.move_to(p(0., 0.));
            for (x, y) in [(4.6, 14.2), (7.3, 8.4), (13.2, 6.)] {
                path.line_to(p(x, y));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, tone);
            }
        }
        let mut words = text.replace('\n', " ");
        if words.chars().count() > MAX_WORDS {
            words = words.chars().take(MAX_WORDS - 1).chain(['…']).collect();
        }
        let name = name(member);
        let line = if words.is_empty() { name.to_string() } else { format!("{name}  {words}") };
        let run = |len, weight| TextRun {
            len,
            font: gpui::Font { weight, ..font("Geist") },
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = [run(name.len(), FontWeight::SEMIBOLD), run(line.len() - name.len(), FontWeight::NORMAL)];
        let runs = if words.is_empty() { &runs[..1] } else { &runs[..] };
        let line = window.text_system().shape_line(line.into(), px(11.), runs, None);
        let (w, h) = (line.width + px(16.), px(21.));
        // Near the right edge the bubble goes to the other side.
        let free = self.free();
        let left = at.x + px(12.) + w > self.area.origin.x + px(free.x + free.w);
        let x = if left { at.x - px(4.) - w } else { at.x + px(12.) };
        // It goes below the bubbles of the others.
        let mut bubble = Bounds::new(point(x, at.y + px(14.)), size(w, h));
        while let Some(other) = taken.iter().find(|b| b.intersects(&bubble)) {
            bubble.origin.y = other.bottom() + px(3.);
        }
        taken.push(bubble);
        let (sharp, round) = (px(4.), px(10.5));
        let corners =
            gpui::Corners { top_left: if left { round } else { sharp }, top_right: if left { sharp } else { round }, bottom_left: round, bottom_right: round };
        window.paint_quad(fill(bubble, ink).corner_radii(corners));
        let _ = line.paint(point(x + px(8.), bubble.top() + px(3.)), px(15.), TextAlign::Left, None, window, cx);
        bubble.union(&Bounds::new(at, size(px(14.), px(16.))))
    }

    /// A press on a cursor opens what can be done with its agent.
    pub fn hand_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if self.tool != Tool::Select || self.space || self.text.is_some() || matches!(self.gesture, Some(Gesture::Pan(_))) {
            return false;
        }
        let Some(hand) = self.ai.hands.iter().rev().find(|h| h.drawn.contains(&e.position)) else { return false };
        self.menu = Some((Menu::Hand(hand.run, hand.member as u8), point(hand.drawn.left(), hand.drawn.bottom() + px(4.))));
        self.menu_under = None;
        cx.notify();
        true
    }

    /// Keeps the view on what an agent works on, or stops that.
    pub(super) fn ai_follow(&mut self, run: RunId, member: usize, on: bool, cx: &mut Context<Self>) {
        self.ai.framing = false;
        self.ai.follow = on.then_some((run, member));
        let near = self.ai.hands.iter().find(|h| (h.run, h.member) == (run, member)).and_then(|h| h.ids.last().copied());
        if let Some(id) = near.filter(|_| on) {
            self.follow_to(id, cx);
        }
        cx.notify();
    }

    pub fn hand_menu(&mut self, run: RunId, member: usize, cx: &mut Context<Self>) -> AnyElement {
        let (who, on) = (name(member), self.ai.follow == Some((run, member)));
        let follow = ui::menu_row("hand-follow", if on { "Stop following".into() } else { format!("Follow {who}") }, None, false, true, cx)
            .debug_selector(|| "hand-follow".into())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.ai_follow(run, member, !on, cx);
            }));
        // The first agent leads the others, so all end with it.
        let several = member == 0 && self.ai.runs.iter().any(|r| r.id == run && r.team.len() > 1);
        let stop = ui::menu_row("hand-stop", if several { "Stop all agents".into() } else { format!("Stop {who}") }, None, false, true, cx)
            .debug_selector(|| "hand-stop".into())
            .on_click(cx.listener(move |this, _, _, cx| this.ai_stop(run, member, cx)));
        div().flex().flex_col().child(follow).child(stop).into_any_element()
    }
}
