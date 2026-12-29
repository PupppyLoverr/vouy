//! The tools at the bottom. Tools of one kind share a place, which remembers the one used last.

use gpui::{AnyElement, ClickEvent, Context, Div, Role, SharedString, Stateful, div, point, prelude::*, px};
use vouy_design_core::canvas::Shape;

use crate::commands::{Cmd, Tool};
use crate::overlays::menus::Menu;
use crate::shell::{DOCK, EDGE};
use crate::theme::Theme;
use crate::ui::{self, GAP, Tips};
use crate::workspace::Workspace;

/// Up to this many layers on the page, a tool says what to do with it.
const FEW: usize = 3;

pub const GROUPS: [&[(Tool, &str)]; 6] = [
    &[(Tool::Select, "st-select"), (Tool::Hand, "hand"), (Tool::Scale, "scale")],
    &[(Tool::Draw(Shape::Frame), "frame")],
    &[
        (Tool::Draw(Shape::Rectangle), "st-box"),
        (Tool::Draw(Shape::Ellipse), "st-ellipse"),
        (Tool::Draw(Shape::Line), "line"),
        (Tool::Draw(Shape::Polygon), "polygon"),
        (Tool::Draw(Shape::Star), "star"),
    ],
    &[(Tool::Pen, "pen"), (Tool::Pencil, "pencil")],
    &[(Tool::Text, "st-text")],
    &[(Tool::Comment, "comment")],
];

pub fn tool_icon(tool: Tool) -> &'static str {
    GROUPS.iter().flat_map(|g| g.iter()).find(|(t, _)| *t == tool).map_or("st-select", |(_, icon)| icon)
}

impl Workspace {
    /// What to do with the tool in hand, as long as the page has only a few layers.
    fn tool_hint(&self) -> Option<&'static str> {
        if self.ed.page_node().children.len() > FEW || self.toast.is_some() {
            return None;
        }
        Some(match self.tool {
            Tool::Draw(Shape::Frame) => "Drag to draw a frame. Layers drawn inside belong to it.",
            Tool::Draw(Shape::Line) => "Drag to draw a line. Shift keeps it straight.",
            Tool::Draw(_) => "Drag to draw. Shift keeps the sides equal, Alt draws from the middle.",
            Tool::Pen => "Click to set points, drag to bend. Click the first point to close, Escape to end.",
            Tool::Pencil => "Drag to draw freely.",
            Tool::Text => "Click to type a line, or drag to set the width.",
            Tool::Comment => "Click where the comment belongs.",
            Tool::Select | Tool::Hand | Tool::Scale => return None,
        })
    }

    pub fn pick_tool(&mut self, tool: Tool) {
        self.tool = tool;
        for (last, group) in self.last_tools.iter_mut().zip(GROUPS) {
            if let Some(i) = group.iter().position(|(t, _)| *t == tool) {
                *last = i;
            }
        }
    }

    /// The button of a group, with the tool of it that was used last.
    pub fn tool_button(&self, g: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let group = GROUPS[g];
        let (tool, icon) = *group.iter().find(|(t, _)| *t == self.tool).unwrap_or(&group[self.last_tools[g].min(group.len() - 1)]);
        let on = self.tool == tool;
        ui::stop(div().id(SharedString::from(icon)))
            .size(px(32.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .cursor_pointer()
            .map(|d| if on { d.bg(t.accent) } else { d.hover(|s| s.bg(t.hover)) })
            .role(Role::Button)
            .cmd_tip(Cmd::Pick(tool))
            .child(ui::icon(icon, 16., if on { t.on_accent } else { t.soft }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run(Cmd::Pick(tool), window, cx);
                window.focus(&this.focus, cx);
            }))
    }

    pub fn dock_import(&self, cx: &mut Context<Self>) -> AnyElement {
        ui::tool("import", "image", false, true, cx)
            .size(px(32.))
            .rounded(px(10.))
            .cmd_tip(Cmd::Import)
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Import, window, cx)))
            .into_any_element()
    }

    /// Undo, redo and the search.
    pub fn dock_actions(&self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        [(Cmd::Undo, "st-undo"), (Cmd::Redo, "redo"), (Cmd::Palette, "search")].map(|(cmd, icon)| {
            let on = cmd == Cmd::Palette || self.can(cmd);
            ui::tool(SharedString::from(format!("dock-{icon}")), icon, false, on, cx)
                .debug_selector(move || format!("dock-{icon}"))
                .size(px(32.))
                .rounded(px(10.))
                .cmd_tip(cmd)
                .when(on, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
                .into_any_element()
        })
    }

    pub fn dock(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let groups = GROUPS.iter().enumerate().map(|(g, group)| {
            let button = self.tool_button(g, cx);
            let open = self.menu.is_some_and(|(m, _)| m == Menu::Tools(g));
            let more = (group.len() > 1).then(|| {
                ui::stop(div().id(("tools", g)))
                    .debug_selector(|| format!("tools-{g}"))
                    .h(px(32.))
                    .w(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(open, |d| d.bg(t.selected))
                    .hover(|s| s.bg(t.hover))
                    .role(Role::Button)
                    .tip("More tools")
                    .child(ui::icon("chevron-down", 9., t.muted))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        this.open_menu(Menu::Tools(g), e, cx);
                        // The list stands on the dock, wherever the arrow was hit.
                        let top = this.area.bottom() - px(DOCK + 2. * GAP + EDGE);
                        if let Some((_, at)) = &mut this.menu {
                            *at = point(at.x - px(24.), top);
                        }
                    }))
            });
            div().flex().items_center().child(button).children(more)
        });
        let groups: Vec<_> = groups.collect();
        let import = self.dock_import(cx);
        let [undo, redo, find] = self.dock_actions(cx);
        let ai = self.ai_button(cx);
        let line = || div().mx(px(4.)).w(px(1.)).h(px(18.)).flex_none().bg(t.ring);
        let bar = ui::card(&t)
            .h(px(DOCK))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(2.))
            .occlude()
            .children(groups)
            .child(import)
            .child(line())
            .children([undo, redo])
            .child(line())
            .child(find)
            .child(line())
            .child(ai);
        let free = self.free();
        let hint = self.tool_hint().map(|text| ui::hint(text, cx).debug_selector(|| "tool-hint".into()));
        div()
            .absolute()
            .left(px(free.x))
            .w(px(free.w))
            .bottom(px(EDGE + GAP + self.timeline_height()))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .children(hint)
            .child(bar)
            .into_any_element()
    }
}
