//! The view of the tool in the place of the timeline, and what its head says.

use gpui::{AnyView, App, AppContext, Context, Entity, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};

use crate::nodes::{Nodes, owner};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{ToolHead, named_command_button};

fn has_graph(cx: &App) -> bool {
    owner(cx).is_some_and(|c| c.graph.is_some())
}

pub fn head(head: ToolHead, window: &mut Window, cx: &mut App) -> ToolHead {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let graph = has_graph(cx);
    let room = window.viewport_size().width > px(1500.);
    let words = match (graph, room) {
        (true, true) => "Effects work from left to right. Drag from a dot to join two steps.",
        (false, true) => "Effects work from left to right. Drag a name to change the order.",
        (_, false) => "Effects work from left to right.",
    };
    let head = head.choices(z.body.on(div()).text_color(t.dim).child(words));
    if graph {
        return head.fact(named_command_button("nodes.remove", cx).ghost());
    }
    let paste = named_command_button("edit.paste_attributes", cx).ghost().with_key();
    head.fact(paste.on_open(|_, window, cx| crate::asks::inspector::paste_settings(window, cx)))
}

pub fn view(window: &mut Window, cx: &mut App) -> AnyView {
    let row = crate::asks::inspector::effect_columns(window, cx);
    cx.new(|cx| {
        cx.observe(&app(cx), |v: &mut Tool, _, cx| {
            let open = app(cx).read(cx).frame.tool.as_deref() == Some("effects");
            if open && !std::mem::replace(&mut v.open, open) {
                v.fresh = true;
                cx.notify();
            }
            v.open = open;
            let now = has_graph(cx);
            if now != v.graph {
                v.graph = now;
                cx.notify();
            }
        })
        .detach();
        Tool { row, nodes: cx.new(Nodes::new), graph: has_graph(cx), focus: cx.focus_handle(), open: true, fresh: true }
    })
    .into()
}

struct Tool {
    row: Option<AnyView>,
    nodes: Entity<Nodes>,
    graph: bool,
    focus: FocusHandle,
    open: bool,
    /// Opened, and not drawn since.
    fresh: bool,
}

impl Render for Tool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Opened with its key, the tool takes the keys that follow: Tab goes to its effects.
        if std::mem::take(&mut self.fresh) && window.last_input_was_keyboard() {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| {
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            });
        }
        div().size_full().track_focus(&self.focus).map(|d| if self.graph { d.child(self.nodes.clone()) } else { d.children(self.row.clone()) })
    }
}
