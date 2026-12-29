//! Starting points, scrolling and the screen the prototype is shown on.

use super::*;
use crate::overlays::picker::Target;
use crate::panels::right::{Common, Prop};
use crate::ui::Tips;
use crate::ui::row;

const POSITIONS: [(ScrollPosition, &str, &str); 3] = [
    (ScrollPosition::Scrolls, "Scrolls", "Moves with the rest of the frame"),
    (ScrollPosition::Fixed, "Fixed", "Stays in its place while the frame scrolls"),
    (ScrollPosition::Sticky, "Sticky", "Scrolls until it reaches the edge and stays there"),
];

pub fn overflow_name(o: Overflow) -> &'static str {
    match o {
        Overflow::None => "Does not scroll",
        Overflow::Horizontal => "Scrolls sideways",
        Overflow::Vertical => "Scrolls up and down",
        Overflow::Both => "Scrolls both ways",
    }
}

pub fn device_name(d: &PrototypeDevice) -> String {
    match (&d.preset, d.size) {
        (Some(name), _) => name.clone(),
        (None, Some(_)) => "Custom size".into(),
        _ => "Size of the frame".into(),
    }
}

impl Workspace {
    pub fn flow_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let flows: Vec<(NodeId, String)> = self.ed.flows(self.ed.page()).into_iter().map(|f| (f.start, f.name.clone())).collect();
        let mut rows = Vec::new();
        if flows.is_empty() {
            rows.push(note("Select a frame to make it a starting point. Without one, presenting begins at the first frame.", cx));
        }
        let count = flows.len();
        for (i, (start, name)) in flows.into_iter().enumerate() {
            rows.push(self.flow_row(start, &name, (i, count), window, cx));
        }
        section("Flows", None, rows, cx)
    }

    fn flow_row(&mut self, start: NodeId, name: &str, (i, count): (usize, usize), window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.text_box(Text::Flow(start), name, "Name", "Name of the flow", window, cx);
        let step = |icon: &'static str, to: usize, tip: &'static str, cx: &mut Context<Self>| {
            ui::tool((icon, i), icon, false, true, cx).tip(tip).on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                let done = this.ed.move_flow(start, to);
                this.check(done, cx);
            }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                ui::tool(("flow-play", i), "play", false, true, cx)
                    .debug_selector(move || format!("flow-play-{i}"))
                    .tip("Present this flow")
                    .on_click(cx.listener(move |this, _, window, cx| this.present(Some(start), window, cx))),
            )
            .child(field)
            .when(i > 0, |d| d.child(step("arrow-up", i.saturating_sub(1), "Move up", cx)))
            .when(i == 0 && count > 1, |d| d.child(step("arrow-down", 1, "Move down", cx)))
            .child(
                ui::tool(("flow-remove", i), "minus", false, true, cx)
                    .debug_selector(move || format!("flow-remove-{i}"))
                    .tip("Remove this starting point")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        let done = this.ed.remove_flow(start);
                        this.check(done, cx);
                    })),
            )
            .into_any_element()
    }

    pub fn start_section(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let flows = self.ed.flows(self.ed.page());
        let Some(name) = flows.iter().find(|f| f.start == id).map(|f| f.name.clone()) else {
            let add = ui::tool("flow-add", "plus", false, true, cx)
                .debug_selector(|| "flow-add".into())
                .cmd_tip(crate::commands::Cmd::StartHere)
                .on_click(cx.listener(|this, _, window, cx| this.run(crate::commands::Cmd::StartHere, window, cx)))
                .into_any_element();
            return section("Starting point", Some(add), Vec::new(), cx);
        };
        let row = self.flow_row(id, &name, (0, 1), window, cx);
        section("Starting point", None, vec![row], cx)
    }

    /// Makes the selected frame a starting point, or takes that away.
    pub fn toggle_flow(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.lone_screen() else { return };
        let done = if self.ed.doc.flows.iter().any(|f| f.start == id) { self.ed.remove_flow(id) } else { self.ed.add_flow(id, None) };
        self.check(done, cx);
    }

    /// The selected layer, when it is a frame that a prototype can show.
    pub fn lone_screen(&self) -> Option<NodeId> {
        match self.ed.top_selection().as_slice() {
            [id] if screen_of(&self.ed.doc, *id) == Some(*id) => Some(*id),
            _ => None,
        }
    }

    pub fn device_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let device = self.ed.doc.prototype_device.clone();
        let mut rows = vec![row(vec![self.choose_proto(Pick::Device, device_name(&device), "The screen the prototype is shown on", cx)])];
        if device_size(&device).is_some() {
            rows.push(row(vec![
                self.num(Prop::Proto(Num::Width), "W", "Width of the screen", window, cx),
                self.num(Prop::Proto(Num::Height), "H", "Height of the screen", window, cx),
            ]));
        }
        rows.push(note("Color around it", cx));
        rows.push(row(vec![self.color_row(Target::Screen, window, cx)]));
        section("Screen", None, rows, cx)
    }

    /// Whether frames scroll, and what layers in a frame do while it scrolls.
    pub fn scroll_section(&mut self, ids: &[NodeId], cx: &mut Context<Self>) -> Option<AnyElement> {
        let node = |id: &NodeId| self.ed.doc.get(*id);
        let frames = ids.iter().filter_map(node).all(|n| n.kind.frame_props().is_some());
        let inside = ids.iter().filter_map(node).all(|n| n.parent.and_then(|p| self.ed.doc.get(p)).is_some_and(|p| p.kind.frame_props().is_some()));
        let mut rows = Vec::new();
        if frames {
            let name = match self.common(|n| self.ed.prototype(n.id).ok().map(|p| p.overflow)) {
                Common::One(o) => overflow_name(o),
                _ => "Mixed",
            };
            rows.push(row(vec![self.choose_proto(Pick::Scrolling, name, "What happens with more than the frame shows", cx)]));
        }
        if inside {
            let now = self.common(|n| Some(self.ed.scroll_position(n.id)));
            let items = POSITIONS.map(|(p, name, tip)| {
                ui::segment(name, now == Common::One(p), cx)
                    .debug_selector(move || format!("scroll-{name}"))
                    .text_size(px(12.5))
                    .aria_label(name)
                    .help(tip)
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        let ids = this.ed.top_selection();
                        let done = this.ed.set_scroll_position(&ids, p);
                        this.check(done, cx);
                    }))
            });
            rows.push(note("When the frame around it scrolls", cx));
            rows.push(ui::segments(cx).flex_none().children(items).into_any_element());
        }
        (!rows.is_empty()).then(|| section("Scrolling", None, rows, cx))
    }
}
