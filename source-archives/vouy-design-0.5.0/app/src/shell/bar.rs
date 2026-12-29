//! The small bar above the selection with the actions that are needed most for its kind.

use gpui::{AnyElement, ClickEvent, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::{Node, NodeId, NodeKind, Vec2};
use vouy_design_core::ops::{Align, Axis, ZMove};

use crate::canvas::fine::FineCmd;
use crate::canvas::is_component;
use crate::commands::{Cmd, Tool};
use crate::extra::ExtraCmd;
use crate::modes::Mode;
use crate::overlays::picker::{Target, swatch};
use crate::panels::right::{Key, Prop};
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const HEIGHT: f32 = 38.;
/// Room for the handles, the zone for turning and the name of a frame.
const ABOVE: f32 = 28.;
/// Room for the badge with the size.
const BELOW: f32 = 36.;
const NUMBER: f32 = 70.;
/// The height of the name over a frame.
const NAME: f32 = 24.;

enum Item {
    Do(Cmd, &'static str),
    Paint(Target),
    Number(Prop, &'static str, &'static str),
}

impl Workspace {
    fn bar_items(&self) -> Vec<Item> {
        let nodes: Vec<&Node> = self.nodes().collect();
        let all = |f: fn(&Node) -> bool| nodes.iter().all(|n| f(n));
        let fill = |i: &mut Vec<Item>| {
            // The topmost fill is the one that shows.
            let count = nodes.first().map_or(0, |n| crate::panels::right::paints(n, false).len());
            if count > 0 && self.paint_of(Target::Fill(count as u8 - 1)).is_some() {
                i.push(Item::Paint(Target::Fill(count as u8 - 1)));
            }
        };
        let mut items = Vec::new();
        if nodes.len() > 1 {
            items.extend([
                Item::Do(Cmd::Align(Align::Left), "align-left"),
                Item::Do(Cmd::Align(Align::CenterX), "align-center-x"),
                Item::Do(Cmd::Align(Align::Top), "align-top"),
                Item::Do(Cmd::Align(Align::CenterY), "align-center-y"),
                if nodes.len() > 2 { Item::Do(Cmd::Distribute(Axis::Horizontal), "distribute-x") } else { Item::Do(Cmd::Group, "group") },
                Item::Do(Cmd::AutoLayout, "layout-x"),
            ]);
            items.extend(self.can(Cmd::CombineVariants).then_some(Item::Do(Cmd::CombineVariants, "variants")));
        } else if all(|n| matches!(n.kind, NodeKind::Text(_))) {
            fill(&mut items);
            items.extend([
                Item::Number(Prop::FontSize, "st-text", "Text size"),
                Item::Number(Prop::LineHeight, "line-height", "Line height"),
                Item::Do(Cmd::Enter, "pencil"),
                Item::Do(Cmd::AutoLayout, "layout-x"),
            ]);
        } else if all(|n| matches!(n.kind, NodeKind::Instance { .. })) {
            items.extend([
                Item::Do(Cmd::MainComponent, "component"),
                Item::Do(Cmd::Detach, "unlink"),
                Item::Do(Cmd::ResetInstance, "retry"),
                Item::Do(Cmd::Extra(ExtraCmd::Repeat), "grid"),
                Item::Do(Cmd::Duplicate, "copy"),
                Item::Do(Cmd::Flip(Axis::Horizontal), "flip-x"),
            ]);
        } else if all(is_component) {
            fill(&mut items);
            items.extend([Item::Do(Cmd::Instance, "instance"), Item::Do(Cmd::AddVariant, "variants"), Item::Do(Cmd::AutoLayout, "layout-x")]);
        } else if all(|n| n.kind.frame_props().is_some()) {
            fill(&mut items);
            items.extend([
                Item::Number(Prop::Radius, "radius", "Corner radius"),
                Item::Do(Cmd::MakeGlass, "glass"),
                Item::Do(Cmd::AutoLayout, "layout-x"),
                if self.can(Cmd::Extra(ExtraCmd::Repeat)) {
                    Item::Do(Cmd::Extra(ExtraCmd::Repeat), "grid")
                } else {
                    Item::Do(Cmd::Extra(ExtraCmd::FillData), "list")
                },
                Item::Do(Cmd::Component, "component"),
                Item::Do(Cmd::Export, "download"),
            ]);
        } else if all(|n| matches!(n.kind, NodeKind::Group | NodeKind::BooleanOp(_))) {
            items.extend([
                Item::Do(Cmd::Ungroup, "ungroup"),
                Item::Do(Cmd::AutoLayout, "layout-x"),
                Item::Do(Cmd::Component, "component"),
                Item::Do(Cmd::Flatten, "vector"),
            ]);
            if self.can(Cmd::Unmask) {
                items.push(Item::Do(Cmd::Unmask, "mask"));
            }
        } else if all(|n| matches!(n.kind, NodeKind::Connector(_))) {
            items.extend([Item::Paint(Target::Stroke(0)), Item::Number(Prop::StrokeWeight, "weight", "Stroke width")]);
        } else if all(|n| matches!(n.kind, NodeKind::Line)) {
            items.extend([Item::Paint(Target::Stroke(0)), Item::Number(Prop::StrokeWeight, "weight", "Stroke width"), Item::Do(Cmd::Outline, "vector")]);
        } else {
            fill(&mut items);
            if all(|n| matches!(n.kind, NodeKind::Rectangle)) {
                items.push(Item::Number(Prop::Radius, "radius", "Corner radius"));
            }
            items.extend([
                Item::Number(Prop::Opacity, "opacity", "Opacity"),
                Item::Do(Cmd::Fine(FineCmd::EditPoints), "vector"),
                if self.can(Cmd::Crop) { Item::Do(Cmd::Crop, "crop") } else { Item::Do(Cmd::MakeGlass, "glass") },
                Item::Do(Cmd::Component, "component"),
                Item::Do(Cmd::Order(ZMove::Front), "layers"),
            ]);
        }
        items
    }

    /// The layer right on the page that holds this one.
    fn top_layer(&self, id: NodeId) -> Option<NodeId> {
        let mut at = id;
        loop {
            match self.ed.doc.get(at)?.parent? {
                parent if parent == self.ed.page() => return Some(at),
                parent => at = parent,
            }
        }
    }

    /// Where the bar goes: above the selection, else under it. Without room there is no bar.
    pub fn bar_place(&self, width: f32) -> Option<(f32, f32)> {
        let corners = self.selection_box()?;
        let (mut left, mut right, mut top, mut bottom) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in corners {
            (left, right, top, bottom) = (left.min(p.x), right.max(p.x), top.min(p.y), bottom.max(p.y));
        }
        let free = self.free();
        // A layer near the top of its frame would have the bar on the name of the frame, so it goes above that.
        let above = top - ABOVE - HEIGHT;
        let frame = self.ed.selection().first().and_then(|id| self.top_layer(*id)).and_then(|id| self.ed.bounds(id));
        let name = frame.map(|b| self.view.to_screen(Vec2::new(b.x, b.y)).y).filter(|y| above < *y && above + HEIGHT > y - NAME);
        let above = name.map_or(above, |y| y - NAME - HEIGHT);
        let y = [above, bottom + BELOW].into_iter().find(|y| *y >= free.y && *y + HEIGHT <= free.y + free.h)?;
        if right < free.x || left > free.x + free.w || width > free.w {
            return None;
        }
        let x = ((left + right) / 2. - width / 2.).clamp(free.x, free.x + free.w - width);
        Some((x.round(), y.round()))
    }

    pub fn selection_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let busy = self.gesture.is_some()
            || self.text.is_some()
            || self.pen.is_some()
            || self.crop.is_some()
            || self.precise.points.is_some()
            || self.space
            || self.preview
            // The panel has the same fields, and the bar would lie on what moves.
            || self.mode == Mode::Animate
            || self.linking()
            || self.flight.is_some()
            || self.finder.is_some();
        if busy || !self.prefs.selection_bar || self.tool != Tool::Select || self.dialog.is_some() || self.ed.editable_selection().is_empty() {
            return None;
        }
        let items = self.bar_items();
        let wide = |item: &Item| match item {
            Item::Number(..) => NUMBER,
            _ => 28.,
        };
        let width = items.iter().map(wide).sum::<f32>() + 2. * (items.len() as f32 - 1.) + 14.;
        let (x, y) = self.bar_place(width)?;
        let t = Theme::get(cx);
        let items = items.into_iter().map(|item| match item {
            Item::Do(cmd, icon) => ui::tool(SharedString::from(format!("bar-{icon}")), icon, false, self.can(cmd), cx)
                .debug_selector(move || format!("bar-{cmd:?}"))
                .size(px(28.))
                .cmd_tip(cmd)
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
                .into_any_element(),
            Item::Paint(target) => {
                let paint = self.paint_of(target);
                ui::stop(div().id("bar-paint"))
                    .size(px(28.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .tip("Color")
                    .child(swatch(paint.as_ref(), 16., cx))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.open_picker(target, e.position(), cx)))
                    .into_any_element()
            }
            Item::Number(prop, icon, help) => {
                div().w(px(NUMBER)).flex().flex_none().child(self.number_field(Key::Bar(prop), prop, icon, help, window, cx)).into_any_element()
            }
        });
        let items: Vec<_> = items.collect();
        let bar = ui::card(&t)
            .id("selection-bar")
            .debug_selector(|| "selection-bar".into())
            .w(px(width))
            .h(px(HEIGHT))
            .px(px(6.))
            .rounded(px(12.))
            .flex()
            .items_center()
            .gap(px(2.))
            .occlude()
            .children(items);
        Some(div().absolute().left(px(x)).top(px(y)).child(bar).into_any_element())
    }
}
