//! The ready animations, each with a small picture that plays under the pointer.

use std::time::Instant;

use gpui::{AnyElement, Bounds, Context, PathBuilder, SharedString, canvas, div, point, prelude::*, px};
use vouy_design_core::doc::motion::{Preset, PresetGroup, base_position, evaluate_node, find_preset, presets_in};
use vouy_design_core::doc::{Node, NodeId, Rect, Vec2};
use vouy_design_core::ops::motion::end_of;

use crate::theme::Theme;
use crate::ui::{self, row, section};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    Enter,
    Emphasis,
    Loop,
    Exit,
}

/// The tiles that show before all are asked for.
const FIRST: usize = 9;

/// The least width of a tile, so that three fit into the narrowest panel.
const TILE: f32 = 66.;

/// The side of the layer that plays in a picture.
const SIDE: f32 = 40.;

impl Group {
    pub const ALL: [(Group, &str); 4] = [(Group::Enter, "Enter"), (Group::Emphasis, "Emphasis"), (Group::Loop, "Loop"), (Group::Exit, "Exit")];

    pub fn presets(self) -> Vec<&'static Preset> {
        match self {
            Group::Enter => presets_in(PresetGroup::Enter).chain(presets_in(PresetGroup::Basic)).collect(),
            // A circle or a slow drift has no use as a single round.
            Group::Emphasis => presets_in(PresetGroup::Cycle).filter(|p| !matches!(p.name, "Orbit" | "Float" | "Spin")).collect(),
            Group::Loop => presets_in(PresetGroup::Cycle).collect(),
            Group::Exit => presets_in(PresetGroup::Exit).collect(),
        }
    }
}

/// Where the corners of the little layer are at a moment, from -1 to 1 around the middle, and how solid it is.
fn pose(preset: &Preset, ms: f32) -> ([Vec2; 4], f32) {
    let mut node = Node::rectangle(NodeId(1), Rect::new(0., 0., SIDE, SIDE));
    node.motion.clips = preset.clips();
    let far = (0..=20).map(|i| base_position(&at(&node, i as f32 * 100.))).map(|p| p.x.abs().max(p.y.abs())).fold(0f32, f32::max);
    let n = at(&node, ms);
    let near = if far > 24. { 24. / far } else { 1. };
    let p = base_position(&n);
    // The way is cut short so that it fits, turns and sizes stay as they are.
    let shift = Vec2::new(p.x * near - p.x - SIDE / 2., p.y * near - p.y - SIDE / 2.);
    let corners = [Vec2::ZERO, Vec2::new(n.size.x, 0.), n.size, Vec2::new(0., n.size.y)].map(|c| {
        let c = n.transform.apply(c);
        Vec2::new((c.x + shift.x) / SIDE, (c.y + shift.y) / SIDE)
    });
    (corners, n.opacity.clamp(0., 1.))
}

fn at(node: &Node, ms: f32) -> Node {
    let mut out = node.clone();
    evaluate_node(node, ms).apply_to(node, &mut out);
    out
}

/// A few moments that show without moving where it comes from and where it goes, each with its ink.
fn trail(preset: &Preset, length: f32) -> [(([Vec2; 4], f32), f32); 3] {
    let all = [0.12, 0.4, 0.999].map(|part| pose(preset, length * part));
    let end = all[2].0;
    let near = |a: Vec2, b: Vec2| (a.x - b.x).abs() < 0.03 && (a.y - b.y).abs() < 0.03;
    let still = |p: &([Vec2; 4], f32)| p.0.iter().zip(end).all(|(a, b)| near(*a, b));
    let inside = |p: &([Vec2; 4], f32)| p.0.iter().all(|c| c.x >= end[0].x && c.y >= end[0].y && c.x <= end[2].x && c.y <= end[2].y);
    match all {
        // Only its ink changes, so the moments stand side by side.
        all if all.iter().all(still) => {
            let beside = |i: usize| (all[i].0.map(|c| Vec2::new(c.x + 1.2 * (i as f32 - 1.), c.y)), all[i].1.max(0.15));
            [0, 1, 2].map(|i| (beside(i), 0.85))
        }
        // It grows, and the end would hide the beginning.
        [first, second, last] if inside(&first) && inside(&second) => [(last, 0.25), (second, 0.35), ((first.0, first.1.max(0.5)), 0.85)],
        [first, second, last] => [(first, 0.22), (second, 0.3), (last, 0.85)],
    }
}

impl Workspace {
    pub fn preset_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let now = self.motion.group;
        let tabs = Group::ALL.map(|(group, name)| {
            ui::segment(name, now == group, cx)
                .debug_selector(move || format!("presets-{name}"))
                .aria_label(name)
                .flex_auto()
                .px(px(6.))
                .text_size(px(12.5))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.motion.group = group;
                    cx.notify();
                }))
        });
        let presets = now.presets();
        let (count, all) = (presets.len(), ui::shows_more("Animations", cx));
        let shown = if all { count } else { FIRST };
        let tiles: Vec<AnyElement> = presets.into_iter().take(shown).map(|p| self.motion_tile(p, cx)).collect();
        // They keep the last row in line with the others.
        let rest = (0..3).map(|_| div().w(px(TILE)).flex_grow(1.));
        let mut rows = vec![
            row(vec![ui::segments(cx).children(tabs).into_any_element()]),
            div().flex().flex_wrap().gap(px(4.)).children(tiles).children(rest).into_any_element(),
        ];
        if count > FIRST {
            let label = if all { "Show fewer".to_string() } else { format!("Show all {count}") };
            let more = ui::word("presets-more", label, false, cx).debug_selector(|| "presets-more".into());
            rows.push(div().flex().justify_center().child(more.on_click(|_, window, cx| ui::flip_more("Animations", window, cx))).into_any_element());
        }
        if self.ed.editable_selection().len() > 1 {
            let slider = ui::slider(
                "stagger",
                Some(self.motion.step),
                0. ..=500.,
                10.,
                |this, v, cx| {
                    this.motion.step = v;
                    cx.notify();
                },
                cx,
            )
            .aria_label("Delay between the layers");
            let label = div().w(px(92.)).flex_none().text_color(t.muted).child("One by one");
            let value = div().w(px(48.)).flex().flex_none().justify_end().text_color(t.faint).child(format!("{} ms", self.motion.step.round()));
            rows.push(row(vec![label.into_any_element(), slider.into_any_element(), value.into_any_element()]));
        }
        section("Add an animation", None, rows, cx)
    }

    fn motion_tile(&self, preset: &'static Preset, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let name = preset.name;
        let since = self.motion.over.filter(|o| o.0 == name).map(|o| o.1);
        let still = cx.reduce_motion();
        let length = preset.clips().iter().filter_map(|c| c.total_ms()).max().unwrap_or(preset.base_duration_ms() * 2) as f32;
        let picture = canvas(
            |_, _, _| {},
            move |b: Bounds<_>, _, window, _| {
                let mut draw = |(corners, solid): ([Vec2; 4], f32), ink: f32| {
                    let unit = px(17.);
                    let place = corners.map(|c| point(b.center().x + unit * c.x, b.center().y + unit * c.y));
                    let mut path = PathBuilder::fill();
                    path.move_to(place[0]);
                    place[1..].iter().for_each(|p| path.line_to(*p));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, t.text.opacity(ink * solid));
                    }
                };
                match since.filter(|_| !still) {
                    Some(since) => {
                        let round = length + 350.;
                        draw(pose(preset, (since.elapsed().as_secs_f32() * 1000.) % round), 0.9);
                        window.request_animation_frame();
                    }
                    None => trail(preset, length).into_iter().for_each(|(pose, ink)| draw(pose, ink)),
                }
            },
        );
        ui::stop(div().id(gpui::ElementId::NamedChild(std::sync::Arc::new("presets".into()), name.into())))
            .debug_selector(move || format!("preset-{name}"))
            .role(gpui::Role::Button)
            .aria_label(SharedString::from(format!("Add {name}")))
            .w(px(TILE))
            .flex_grow(1.)
            .h(px(56.))
            .flex()
            .flex_col()
            .items_center()
            .rounded(px(10.))
            .bg(t.field)
            .cursor_pointer()
            .hover(|s| s.bg(t.selected))
            .overflow_hidden()
            .child(picture.w_full().h(px(36.)))
            .child(div().text_size(px(11.5)).text_color(t.muted).child(name))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.motion.over = Some((name, Instant::now()));
                } else if this.motion.over.is_some_and(|o| o.0 == name) {
                    this.motion.over = None;
                }
                this.right.update(cx, |_, cx| cx.notify());
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                let ids = this.ed.editable_selection();
                this.add_animation(name, &ids, cx);
            }))
            .into_any_element()
    }

    /// Adds a preset to layers and shows what it does. Several layers start one after the other.
    pub fn add_animation(&mut self, name: &'static str, ids: &[NodeId], cx: &mut Context<Self>) {
        self.settle(cx);
        if self.plays() {
            self.stand_at(None, cx);
        }
        let ids = self.ed.reading_order(ids);
        if ids.is_empty() {
            self.hint("Select a layer first.", cx);
            return;
        }
        let (group, step) = (self.motion.group, self.motion.step as u32);
        let length = find_preset(name).map_or(0, |p| p.clips().iter().filter_map(|c| c.total_ms()).max().unwrap_or(0));
        let start = match self.motion.at {
            Some(t) => t.round().max(0.) as u32,
            // What leaves does so at the end.
            None if group == Group::Exit => self.ed.timeline().duration_ms.saturating_sub(length + step * (ids.len() as u32 - 1)),
            None => 0,
        };
        let once = group == Group::Emphasis;
        let done = self.ed.one_step(|ed| {
            let mut all = Vec::new();
            for (i, id) in ids.iter().enumerate() {
                let at = start.saturating_add(step.saturating_mul(i as u32));
                all.extend(if once { ed.add_preset_once(&[*id], name, at)? } else { ed.add_preset(&[*id], name, at)? });
            }
            Ok(all)
        });
        let Some(made) = self.check(done, cx) else { return };
        self.motion.picked = made;
        let end = ids.iter().filter_map(|id| self.ed.doc.get(*id)).map(|n| end_of(&n.motion)).max().unwrap_or(0) as f32;
        let back = self.motion.at;
        if !cx.reduce_motion() {
            self.play_from(start as f32, back, cx);
            self.motion.once_until(end);
        }
    }

    /// Brings the selection in, or without one everything on the first screen.
    pub fn first_animation(&mut self, cx: &mut Context<Self>) {
        let mut ids = self.ed.editable_selection();
        if ids.is_empty() {
            let top: Vec<NodeId> = self.ed.page_node().children.clone();
            let screen = self.frames().into_iter().next().filter(|id| self.ed.doc.get(*id).is_some_and(|n| !n.children.is_empty()));
            let all = screen.and_then(|id| self.ed.doc.get(id)).map_or(top, |n| n.children.clone());
            ids = all.into_iter().filter(|id| self.ed.doc.get(*id).is_some_and(|n| n.visible) && !self.ed.is_locked(*id)).take(24).collect();
        }
        self.motion.group = Group::Enter;
        self.add_animation("Rise", &ids, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_of_presets_stay_in_their_tile() {
        for (group, _) in Group::ALL {
            assert!(group.presets().len() >= 9);
            for p in group.presets() {
                for i in 0..=20 {
                    let (corners, solid) = pose(p, i as f32 * 50.);
                    assert!((0. ..=1.).contains(&solid));
                    assert!(corners.iter().all(|c| c.x.abs() < 1.8 && c.y.abs() < 1.8), "{} at {i}: {corners:?}", p.name);
                }
            }
        }
    }
}
