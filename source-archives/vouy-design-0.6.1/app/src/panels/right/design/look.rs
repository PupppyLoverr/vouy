//! Opacity, blending, corners and points.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::LookChange;

use crate::panels::right::bind::Slot;
use crate::panels::right::*;
use crate::ui::{self, Tips, pair, row, section, wide};
use crate::workspace::Workspace;

const TITLE: &str = "Appearance";

impl Workspace {
    pub fn look_section(&mut self, nodes: &[Node], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let blend = self.common(|n| Some(n.blend));
        let mut rows = vec![pair(self.num_slider(Prop::Opacity, 0. ..=100., 1., cx), self.num(Prop::Opacity, "opacity", "Opacity", window, cx), None)];
        let mut mix = Some(self.choose(Choice::Blend, name_of(&BLENDS, blend), "How the layer mixes with what is below", cx));
        let round = |n: &Node| matches!(n.kind, NodeKind::Rectangle) || n.kind.frame_props().is_some();
        if nodes.iter().all(round) {
            let split = self.split_corners || nodes.iter().any(|n| n.corner_radii.iter().any(|r| *r != n.corner_radii[0]));
            let button =
                ui::tool("split-corners", "corners", split, true, cx).tip("Set each corner on its own").on_click(cx.listener(move |this, _, _, cx| {
                    this.split_corners = !split;
                    if split {
                        this.change(cx, |n| n.corner_radii = [n.corner_radii[0]; 4]);
                    }
                    cx.notify();
                }));
            if split {
                rows.extend(mix.take().map(|mix| wide(mix, None)));
                let fields = [(0, "Top left corner"), (1, "Top right corner"), (2, "Bottom right corner"), (3, "Bottom left corner")]
                    .into_iter()
                    .map(|(i, tip)| self.num(Prop::Corner(i), "", tip, window, cx))
                    .collect::<Vec<_>>();
                rows.push(div().flex().items_center().gap(px(6.)).children(fields).child(button).into_any_element());
            } else {
                let radius = self.num(Prop::Radius, "radius", "Corner radius", window, cx);
                rows.push(pair(mix.take().unwrap_or_else(|| div().into_any_element()), radius, Some(button.into_any_element())));
            }
        }
        rows.extend(mix.map(|mix| wide(mix, None)));
        let smooth = nodes.iter().all(|n| LookChange::Smoothing(0.).fits(n) && n.corner_radii.iter().any(|r| *r > 0.));
        let used = smooth && self.read(Prop::Fx(FxProp::Smoothing)) != Common::One(0.);
        let head = smooth.then(|| ui::more(TITLE, used, cx).into_any_element());
        if smooth && (used || ui::shows_more(TITLE, cx)) {
            rows.push(self.value_row("Smoothing", "How softly the corners begin", Prop::Fx(FxProp::Smoothing), 0. ..=100., 1., window, cx));
        }
        if self.common(|n| Prop::Points.read(n)).any() {
            let mut fields = vec![self.num(Prop::Points, "polygon", "Number of points", window, cx)];
            if nodes.iter().all(|n| matches!(n.kind, NodeKind::Star { .. })) {
                fields.push(self.num(Prop::Depth, "star", "Size of the inner radius", window, cx));
            }
            rows.push(row(fields));
        }
        rows.extend(self.bind_row(Slot::Shown, cx));
        section(TITLE, head, rows, cx)
    }
}
