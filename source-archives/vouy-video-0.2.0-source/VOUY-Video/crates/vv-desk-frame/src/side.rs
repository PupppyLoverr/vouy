//! The left and the right side (3.6, 3.8, 3.11), and the tool that stands in the place of the timeline (6.0).

use gpui::{AnyElement, AnyView, App, Context, IntoElement, SharedString, Window, div, prelude::*, px};

use crate::commands;
use crate::frame::{self, LISTS, Rect, Row, TOOLS};
use crate::registry::{self, Selected};
use crate::shell::{Shell, fade_in, part, place};
use crate::state::app;
use crate::theme::{Sizes, T_FAST, Theme};
use crate::ui::{command_key, h, icon_button, key_cap, list_row, nth, placeholder, side_tab, side_tab_width, side_tabs, side_title, tip, tool_head, v};

/// Why a tool cannot open on what is selected. `None` when it can.
pub fn off_because(tool: &str, selected: Selected, cx: &App) -> Option<&'static str> {
    if registry::tool(tool, cx).is_none() {
        return Some("Not in this build");
    }
    (tool == "colour" && selected == Selected::Sound).then_some("A sound clip has no colour")
}

/// The rows at the end of the right side for a kind of selection: "All settings", then "Words" for a caption or
/// "Cameras" for a camera clip, then the five tools in their fixed order.
pub fn rows(selected: Selected) -> Vec<&'static frame::Tool> {
    TOOLS.iter().filter(|t| t.row == Row::First || t.row == Row::Always || t.row == Row::For(selected)).collect()
}

/// Whether the tools at the end of the right side are one row of signs with their names and keys in the tips. They are
/// where a side this high could not show every row of a picture clip above a list of six tools (3.8). It depends on the
/// window alone, so nothing moves when something else is selected.
pub fn as_signs(side: f32, z: &Sizes) -> bool {
    const TOOLS: f32 = 6.;
    // In, Out, Length, Size, Position, Rotation, Opacity, Speed.
    const VALUES: f32 = 8.;
    side < f32::from(z.h_btn) + 22. + 2. * f32::from(z.gap_rows) + (TOOLS + VALUES) * f32::from(z.h_row)
}

/// A number for each tool, so that what fades in knows when the tool changed.
fn tool_index(id: Option<&str>) -> u64 {
    id.map_or(0, |id| 1 + TOOLS.iter().position(|t| t.id == id).unwrap_or(TOOLS.len()) as u64)
}

/// The pin of a side: a switch that keeps the side open in the large picture.
fn pin(left: bool, on: bool, cx: &App) -> impl IntoElement + use<> {
    let wide = side_tab_width(cx);
    div().flex_none().w(wide).child(
        icon_button(if left { "pin-left" } else { "pin-right" }, "pin")
            .active(on)
            .tip(if on { "Pinned: stays open in the large picture" } else { "Keep open in the large picture" })
            .on_click(move |_, _, cx| app(cx).update(cx, |s, cx| s.turn_pin(left, cx))),
    )
}

impl Shell {
    /// The view of a list, made when the list is first opened. `None` for a list no region has filled.
    fn list_view(&mut self, id: &'static str, window: &mut Window, cx: &mut App) -> Option<AnyView> {
        if let Some(v) = self.lists.get(id) {
            return Some(v.clone());
        }
        let make = registry::lists(cx).into_iter().find(|l| l.id == id)?.make;
        let view = make(window, cx);
        self.lists.insert(id, view.clone());
        Some(view)
    }

    fn tool_view(&mut self, id: &'static str, window: &mut Window, cx: &mut App) -> Option<AnyView> {
        if let Some(v) = self.tools.get(id) {
            return Some(v.clone());
        }
        let view = (registry::tool(id, cx)?.make)(window, cx);
        self.tools.insert(id, view.clone());
        Some(view)
    }

    /// The left side: the seven tabs with the pin, the name of the open list, the list.
    pub(crate) fn left_side(&mut self, at: Rect, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let z = *Sizes::get(cx);
        let f = app(cx).read(cx).frame.clone();
        let on = LISTS.iter().position(|l| f.list == l.id).unwrap_or(0);
        let list = &LISTS[on];
        let view = self.list_view(list.id, window, cx);
        // A view of 0.1.0 that also stands in the open tool is shown there, and never twice.
        let below = view.as_ref().zip(self.shown_tool.as_ref()).filter(|(v, tool)| v.entity_id() == tool.1.entity_id()).map(|(_, tool)| tool.0);
        let tabs = side_tabs("lists", LISTS.iter().map(|l| side_tab(l.icon, l.name).command(l.command)).collect(), Some(on), |i, window, cx| {
            commands::run(LISTS[i].command, window, cx)
        });
        // A list that never held anything has no count.
        let count = registry::count(list.id, cx).filter(|_| registry::most(list.id, cx) > Some(0));
        let title = side_title(list.name, count, cx);
        let body: AnyElement = match (below, view) {
            (Some(tool), _) => placeholder(format!("Open below, in {tool}."), None, cx).into_any_element(),
            (None, Some(view)) => div().size_full().child(view).into_any_element(),
            (None, None) => placeholder(list.empty, None, cx).into_any_element(),
        };
        part(at, "left", "The left side", crate::hand::place::LEFT)
            .flex()
            .flex_col()
            .child(
                h().flex_none()
                    .h(z.h_btn)
                    .child(tabs)
                    .child(div().flex_1())
                    .child(pin(true, f.pin_left, cx)),
            )
            // On a line of its own, so that every name begins at the edge of the column.
            .child(h().flex_none().mt(px(4.)).h(px(22.)).child(title))
            // The surface of a row and the outline of a chosen card or of the search field reach a little out of the column.
            .child(div().flex_1().min_h_0().mt(px(3.)).mx(px(-8.)).child(fade_in(nth("list", on as u64), div().size_full().pt(px(3.)).px(px(8.)).overflow_hidden().child(body), T_FAST, cx)))
            .into_any_element()
    }

    /// The right side: the name of what is selected with the pin, its settings, and the fixed end with the tools.
    pub(crate) fn right_side(&mut self, at: Rect, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let (kind, name, what) = s.selected();
        let (f, has_clips) = (s.frame.clone(), s.has_clips());
        let open = f.tool.as_deref();
        // While a tool is open the rows are that tool's settings, where it has some.
        let own = open.and_then(|id| registry::tool(id, cx)).and_then(|d| d.side);
        // A tool that holds things that are not in the film says which of them is chosen.
        let (name, what) = open.and_then(|id| registry::chosen(id, cx)).unwrap_or((name.into(), what.into()));
        let face = own.or_else(|| registry::side_face(kind, cx).map(|f| f.make)).map(|make| self.faces.entry(make as usize).or_insert_with(|| make(window, cx)).clone());
        let face = face.filter(|v| self.shown_tool.as_ref().is_none_or(|tool| tool.1.entity_id() != v.entity_id()));
        let signs = as_signs(at.h, &z);
        let tools = rows(kind).into_iter().map(|tool| {
            let why = off_because(tool.id, kind, cx).or((!has_clips).then_some("The film has no clip yet"));
            let command = tool.command;
            if signs {
                let icon = commands::all(cx).iter().find(|c| c.id == command).map_or("", |c| c.icon);
                return icon_button(command, icon).tip(tool.name).command(command).active(open == Some(tool.id)).off(why.map(Into::into)).into_any_element();
            }
            let row = list_row(command, tool.name)
                .control()
                .chosen(open == Some(tool.id))
                .off(why.map(Into::into))
                .on_click(move |_, window, cx| commands::run(command, window, cx));
            let row = match command_key(command, cx) {
                Some(key) => row.trailing(key_cap(key, cx)),
                None => row,
            };
            div().id(tool.id).flex_none().child(row).when(why.is_none(), |d| d.tooltip(tip(tool.name, Some(command)))).into_any_element()
        });
        let mut tools: Vec<_> = tools.collect();
        // The steps of an AI, when the person asked for them or has nothing selected (7.4). They need the room, and every
        // tool keeps its key.
        let steps = crate::asks::control::side(window, cx);
        if steps.is_some() && !signs && tools.len() as f32 * f32::from(z.h_row) > at.h / 4. {
            tools.truncate(1);
        }
        let tools = if signs {
            // The first sign stands on the edge of the column, not its button.
            h().gap(px(4.)).ml(-(z.h_btn - z.icon) / 2.).children(tools)
        } else {
            v().mx(px(-8.)).children(tools)
        };
        let above = crate::asks::control::above_side(window, cx);
        let (name, what) = steps.as_ref().map_or((name, Some(what)), |s| (s.0.clone(), None));
        let body: AnyElement = match steps.map(|s| s.1).or(face) {
            Some(view) => div().size_full().child(view).into_any_element(),
            None => placeholder("The settings of what is selected will be listed here.", None, cx).into_any_element(),
        };
        part(at, "right", "The right side", "")
            .flex()
            .flex_col()
            .children(above)
            .child(h().flex_none().h(z.h_btn).child(z.title.on(div()).flex_1().min_w_0().truncate().text_color(t.text).child(name)).child(pin(false, f.pin_right, cx)))
            .children(what.map(|what| z.body.on(div()).flex_none().h(px(22.)).truncate().text_color(t.dim).child(what)))
            // A field that is open stands out of the column by its own padding (3.8), so the room is a little wider than the rows.
            // The outline of a field in the first row reaches out at the top as well.
            .child(div().flex_1().min_h_0().mt(px(-4.)).mx(px(-12.)).child(fade_in(nth("face", tool_index(open)), div().size_full().pt(px(4.)).px(px(12.)).overflow_hidden().child(body), T_FAST, cx)))
            .child(v().flex_none().mt(z.gap_rows).pt(if signs { px(4.) } else { z.gap_rows }).border_t_1().border_color(t.line).child(tools))
            .into_any_element()
    }

    /// The button that a closed side leaves in the upper corner of the stage.
    pub(crate) fn closed_side(&self, left: bool, at: Rect, cx: &App) -> AnyElement {
        let list = app(cx).read(cx).frame.list.clone();
        let (id, icon, name, command) = match left {
            true => ("open-left", "layout-sidebar", "Open the left side", frame::list(&list).map_or(frame::LEFT, |l| l.command)),
            false => ("open-right", "layout-sidebar-right", "Open the right side", frame::RIGHT),
        };
        place(at).child(icon_button(id, icon).tip(name).command(command)).into_any_element()
    }

    /// The tool in the place of the timeline: its head, then its view. `None` when its region is not in this build.
    pub(crate) fn tool(&mut self, id: &SharedString, at: Rect, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let def = registry::tool(id, cx)?;
        let view = self.tool_view(def.id, window, cx)?;
        let said = (def.head)(cx);
        let name = frame::tool(def.id).map_or(def.name, |t| t.name);
        self.shown_tool = Some((name, view.clone()));
        let mut head = tool_head(name);
        if !said.on.is_empty() {
            head = head.about(said.on);
        }
        if !said.facts.is_empty() {
            head = head.fact(Sizes::get(cx).body.number().on(div()).text_color(t.dim).child(said.facts));
        }
        if let Some(dress) = registry::tool_head(def.id, cx) {
            head = dress(head, window, cx);
        }
        let body = v().size_full().bg(t.bg).child(head).child(div().flex_1().min_h_0().border_t_1().border_color(t.line).child(view));
        Some(part(at, "tool", name, "").child(fade_in(nth("tool", tool_index(Some(def.id))), body, T_FAST, cx)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_window_has_the_tools_as_one_row_of_signs() {
        let signs = |w: f32, h: f32| {
            let r = frame::regions(w, h, 16. / 9., &frame::FrameState::default());
            let z = Sizes::fit(crate::theme::SizeChoice::ByWindow, px(w), px(h));
            let side = r.right.unwrap().h;
            let on = as_signs(side, &z);
            // With the signs there is room for all eight rows of a picture clip.
            let left = side - f32::from(z.h_btn) - 22. - f32::from(z.gap_rows) - 5. - f32::from(z.h_btn);
            assert!(!on || left >= 8. * f32::from(z.h_row), "{w} by {h}: {left} for eight rows of {:?}", z.h_row);
            on
        };
        assert!(signs(1280., 800.) && signs(1366., 768.));
        assert!(!signs(1680., 1050.) && !signs(1920., 1080.));
    }

    #[test]
    fn the_end_of_the_right_side_by_what_is_selected() {
        let names = |s: Selected| rows(s).into_iter().map(|t| t.name).collect::<Vec<_>>();
        let five = ["Colour", "Sound", "Movement", "Masks and tracking", "Effects"];
        assert_eq!(names(Selected::Picture), [&["All settings"][..], &five].concat());
        assert_eq!(names(Selected::Nothing), names(Selected::Picture));
        assert_eq!(names(Selected::Caption), [&["All settings", "Words"][..], &five].concat());
        assert_eq!(names(Selected::Camera), [&["All settings", "Cameras"][..], &five].concat());
    }
}
