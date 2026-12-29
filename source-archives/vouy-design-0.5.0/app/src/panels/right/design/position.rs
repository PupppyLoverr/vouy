//! Place, size, rotation and how both follow the parent.

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::ops::{Align, Axis};

use crate::commands::Cmd;
use crate::panels::right::*;
use crate::ui::{self, Tips, pair, switch};
use crate::workspace::Workspace;

/// The name of the rare settings of place and size.
const MORE: &str = "Place";

impl Workspace {
    /// Buttons that align the selection, above the inspector.
    pub fn align_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let ids = self.ed.editable_selection();
        let inside = matches!(ids.as_slice(), [id] if self.ed.doc.get(*id).and_then(|n| n.parent).is_some_and(|p| p != self.ed.page()));
        let on = ids.len() > 1 || inside;
        let button = |cmd: Cmd, icon: &'static str, on: bool| {
            let on = self.aligns(cmd).unwrap_or(on);
            ui::tool(SharedString::from(icon), icon, false, on, cx)
                .cmd_tip(cmd)
                .when(on, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(8.))
            .pr(px(12.))
            .pt(px(2.))
            .pb(px(6.))
            .children(
                [
                    (Align::Left, "align-left"),
                    (Align::CenterX, "align-center-x"),
                    (Align::Right, "align-right"),
                    (Align::Top, "align-top"),
                    (Align::CenterY, "align-center-y"),
                    (Align::Bottom, "align-bottom"),
                ]
                .map(|(align, icon)| button(Cmd::Align(align), icon, on)),
            )
            .child(button(Cmd::Distribute(Axis::Horizontal), "distribute-x", ids.len() > 2))
            .child(button(Cmd::Distribute(Axis::Vertical), "distribute-y", ids.len() > 2))
            .into_any_element()
    }

    pub fn place_section(&mut self, nodes: &[Node], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let flow = |n: &Node| {
            !n.layout_child.absolute && n.parent.and_then(|p| self.ed.doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some())
        };
        let flowing = nodes.iter().all(flow);
        let framed = nodes.iter().all(|n| n.parent.and_then(|p| self.ed.doc.get(p)).is_some_and(|p| p.kind.frame_props().is_some()));
        let own_layout = nodes.iter().all(|n| n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()));
        let mut rows = Vec::new();
        if !flowing {
            rows.push(pair(self.num(Prop::X, "X", "Distance from the left", window, cx), self.num(Prop::Y, "Y", "Distance from the top", window, cx), None));
        }
        rows.push(pair(self.num(Prop::W, "W", "Width", window, cx), self.num(Prop::H, "H", "Height", window, cx), None));
        let limits = [Prop::MinW, Prop::MaxW, Prop::MinH, Prop::MaxH];
        let limited = (flowing || own_layout) && limits.iter().any(|p| self.read(*p).any());
        let outside = nodes.iter().any(|n| n.layout_child.absolute);
        let pinned = nodes.iter().any(|n| n.constraints != Constraints::default());
        let used = limited || outside || (framed && !flowing && pinned);
        let rare = framed || flowing || own_layout;
        let open = used || ui::shows_more(MORE, cx);
        let flips =
            div().flex_1().flex().gap(px(4.)).children([(Cmd::Flip(Axis::Horizontal), "flip-x"), (Cmd::Flip(Axis::Vertical), "flip-y")].map(|(cmd, icon)| {
                ui::tool(icon, icon, false, true, cx).cmd_tip(cmd).on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
            }));
        rows.push(pair(
            self.num(Prop::Rotation, "rotate", "Rotation", window, cx),
            flips.into_any_element(),
            rare.then(|| ui::more(MORE, used, cx).into_any_element()),
        ));
        if flowing || own_layout {
            let x = self.sizing(true);
            let y = self.sizing(false);
            rows.push(pair(
                self.choose(Choice::SizeX, name_of(&SIZINGS, x), "How the width is set", cx),
                self.choose(Choice::SizeY, name_of(&SIZINGS, y), "How the height is set", cx),
                None,
            ));
        }
        if open && (flowing || own_layout) {
            rows.push(pair(self.num(Prop::MinW, "≥", "Smallest width", window, cx), self.num(Prop::MaxW, "≤", "Largest width", window, cx), None));
            rows.push(pair(self.num(Prop::MinH, "≥", "Smallest height", window, cx), self.num(Prop::MaxH, "≤", "Largest height", window, cx), None));
        }
        if open && framed && !nodes.is_empty() && nodes.iter().all(|n| flow_parent(&self.ed, n)) {
            let on = nodes.iter().all(|n| n.layout_child.absolute);
            rows.push(switch("Outside the layout", on, cx, move |this, cx| this.change(cx, |n| n.layout_child.absolute = !on)));
        }
        if open && framed && !flowing {
            let pin = |vertical: bool| {
                let value = self.common(|n| Some(if vertical { n.constraints.vertical } else { n.constraints.horizontal }));
                match value {
                    Common::One(v) => PINS.iter().find(|p| p.0 == v).map(|p| if vertical { p.2 } else { p.1 }).unwrap_or_default(),
                    _ => "Mixed",
                }
            };
            let (x, y) = (pin(false), pin(true));
            rows.push(pair(
                self.choose(Choice::PinX, x, "What the layer keeps its distance to when the frame gets wider", cx),
                self.choose(Choice::PinY, y, "What the layer keeps its distance to when the frame gets taller", cx),
                None,
            ));
        }
        div().px(px(12.)).pb(px(14.)).flex().flex_col().gap(px(6.)).children(rows).into_any_element()
    }

    /// How a side is set. A frame with a layout hugs through its own layout, everything else through its place in the parent.
    pub fn sizing(&self, horizontal: bool) -> Common<Sizing> {
        self.common(|n| Some(sizing_of(n, horizontal)))
    }

    pub fn set_sizing(&mut self, horizontal: bool, to: Sizing, cx: &mut Context<Self>) {
        self.end_text(cx);
        let ids = self.ed.selection().to_vec();
        let (width, height) = if horizontal { (Some(to), None) } else { (None, Some(to)) };
        let done = self.ed.set_sizing(&ids, width, height);
        self.check(done, cx);
    }
}

pub fn flow_parent(ed: &Editor, n: &Node) -> bool {
    n.parent.and_then(|p| ed.doc.get(p)).and_then(|p| p.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some())
}

pub fn sizing_of(n: &Node, horizontal: bool) -> Sizing {
    let child = if horizontal { n.layout_child.horizontal } else { n.layout_child.vertical };
    if child == Sizing::Fill {
        return child;
    }
    match (n.kind.frame_props().and_then(|f| f.auto_layout), &n.kind) {
        (Some(l), _) if (l.direction == LayoutDirection::Horizontal) == horizontal => l.primary_sizing,
        (Some(l), _) => l.counter_sizing,
        (_, NodeKind::Text(t)) => match (t.auto_resize, horizontal) {
            (TextAutoResize::WidthAndHeight, _) | (TextAutoResize::Height, false) => Sizing::Hug,
            _ => Sizing::Fixed,
        },
        _ => child,
    }
}
