//! The bar that is typed in, and the tools at the side while it is open.

use gpui::{
    AnyElement, ClickEvent, Context, ExternalPaths, Focusable, FontWeight, MouseButton, MouseDownEvent, PathBuilder, Role, Window, canvas, div, point,
    prelude::*, px,
};

use super::name_of;
use crate::commands::{AiCmd, Cmd};
use crate::overlays::menus::Menu;
use crate::shell::dock::GROUPS;
use crate::shell::{DOCK, EDGE};
use crate::theme::Theme;
use crate::ui::{self, GAP, Tips};
use crate::workspace::Workspace;

const WIDE: f32 = 600.;
/// The button beside the bar with its gap.
const BESIDE: f32 = 40.;
/// Under this width the bar shows signs in place of words.
const TIGHT: f32 = 470.;
/// The rail leaves out what has a key anyway when it has less room than this.
const LOW: f32 = 390.;
/// The least height of the canvas that stays free above an open chat.
const LEFT_FREE: f32 = 200.;

impl Workspace {
    /// How much of the canvas the open bar takes beyond the height of the tools.
    pub fn ai_room(&self) -> f32 {
        if !self.ai.open {
            return 0.;
        }
        let more = (self.ai.tall - DOCK).max(0.);
        let chat = if self.shows_chat() { self.chat_height() + GAP } else { 0. };
        let room = self.island().h - self.timeline_height() - DOCK - more - 3. * GAP;
        more + if room - chat >= LEFT_FREE { chat } else { 0. }
    }

    /// The height of the bar with what stands on it, for messages above.
    pub fn ai_height(&self) -> f32 {
        if !self.ai.open || self.preview || self.precise.points.is_some() {
            return 0.;
        }
        let above = if self.shows_chat() {
            self.chat_height() + GAP
        } else if self.ai.chat().is_some_and(|c| !c.is_empty()) || !self.ai.past.is_empty() {
            36. + GAP
        } else {
            0.
        };
        self.ai.tall.max(DOCK) + above
    }

    /// The button at the end of the tools.
    pub fn ai_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let busy = self.is_busy();
        ui::stop(div().id("ai"))
            .debug_selector(|| "ai".into())
            .role(Role::Button)
            .h(px(32.))
            .pl(px(9.))
            .pr(px(11.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(px(10.))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text)
            .hover(|s| s.bg(t.hover))
            .map(|d| if busy { d.tip("Agents are working") } else { d.cmd_tip(Cmd::Ai(AiCmd::Bar)) })
            .child(ui::mark(22., t.text))
            .child(if busy { super::chat::shimmer("ai-busy", "AI", 13., cx) } else { div().child("AI").into_any_element() })
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Ai(AiCmd::Bar), window, cx)))
            .into_any_element()
    }

    /// The tools of the dock, at the left side while the bar has their place.
    pub fn rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let island = self.island();
        let room = island.h - self.timeline_height();
        let left = island.x + GAP + if self.shows_rulers() { crate::canvas::rulers::SIDE } else { 0. };
        let mut parts: Vec<AnyElement> = Vec::new();
        for (g, group) in GROUPS.iter().enumerate() {
            let button = self.tool_button(g, cx).debug_selector(move || format!("rail-{g}"));
            if group.len() < 2 {
                parts.push(button.into_any_element());
                continue;
            }
            let open = move |this: &mut Self, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>| {
                let shut = this.shut_menu.take() == Some(Menu::Tools(g));
                this.menu = (!shut).then(|| (Menu::Tools(g), point(px(left + DOCK + GAP), at.y - px(14.))));
                this.menu_under = None;
                cx.notify();
            };
            let corner = canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let mut path = PathBuilder::fill();
                    let (r, d) = (b.right() - px(3.), b.bottom() - px(3.));
                    path.move_to(point(r, d));
                    path.line_to(point(r - px(4.), d));
                    path.line_to(point(r, d - px(4.)));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, t.muted.opacity(0.65));
                    }
                },
            );
            let more = ui::stop(div().id(("rail-more", g)))
                .debug_selector(move || format!("rail-more-{g}"))
                .role(Role::Button)
                .tip("More tools")
                .absolute()
                .right_0()
                .bottom_0()
                .size(px(12.))
                .cursor_pointer()
                .child(corner.size_full())
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    open(this, e.position(), cx);
                }));
            let right = cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                open(this, e.position, cx);
            });
            parts.push(div().relative().on_mouse_down(MouseButton::Right, right).child(button).child(more).into_any_element());
        }
        let line = || div().my(px(4.)).w(px(18.)).h(px(1.)).flex_none().bg(t.ring).into_any_element();
        parts.push(self.dock_import(cx));
        if room >= LOW {
            let [undo, redo, find] = self.dock_actions(cx);
            parts.extend([line(), undo, redo, line(), find]);
        }
        let rail = ui::card(&t).debug_selector(|| "rail".into()).w(px(DOCK)).py(px(5.)).flex().flex_col().items_center().gap(px(2.)).occlude().children(parts);
        div().absolute().left(px(left)).top(px(island.y)).h(px(room)).flex().items_center().child(ui::appear("rail-in", rail, 0., cx)).into_any_element()
    }

    pub fn ai_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let free = self.free();
        // The bar stands in the middle when the button beside it leaves the room.
        let even = free.w >= WIDE + 2. * BESIDE;
        let width = (free.w - BESIDE).clamp(220., WIDE);
        let chat = if self.shows_chat() { Some(self.chat_card(width, window, cx)) } else { self.chat_strip(width, cx) };
        let bar = self.ai_bar(width, window, cx);
        let t = Theme::get(cx);
        let close = ui::stop(div().id("ai-close"))
            .debug_selector(|| "ai-close".into())
            .role(Role::Button)
            .tip("Back to the tools (Esc)")
            .size(px(32.))
            .mb(px(6.))
            .ml(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(t.menu)
            .border_1()
            .border_color(t.ring)
            .shadow(t.shadow())
            .occlude()
            .cursor_pointer()
            .child(ui::icon("close", 13., t.muted))
            .on_click(cx.listener(|this, _, window, cx| this.ai_close(window, cx)));
        let row = div().flex().items_end().when(even, |d| d.pl(px(BESIDE))).child(bar).child(close);
        let above = div().flex().justify_center().w(px(width)).when(!even, |d| d.mr(px(BESIDE))).children(chat);
        div()
            .absolute()
            .left(px(free.x))
            .w(px(free.w))
            .bottom(px(EDGE + GAP + self.timeline_height()))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(GAP))
            .child(above)
            .child(row)
            .into_any_element()
    }

    fn ai_chip(&self, id: &'static str, open: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = Theme::get(cx);
        ui::stop(div().id(id))
            .debug_selector(move || id.into())
            .role(Role::Button)
            .h(px(28.))
            .px(px(7.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(t.soft)
            .when(open, |d| d.bg(t.selected))
            .hover(|s| s.bg(t.hover).text_color(t.text))
    }

    fn ai_bar(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let tight = width < TIGHT;
        let field = self.ai_field(window, cx);
        let empty = field.read(cx).text().trim().is_empty();
        let working = self.ai.run().map(|r| (r.id, r.stopping));
        let opened = |menu: Menu| self.menu.is_some_and(|(m, _)| m == menu);

        let add = ui::tool("ai-add", "plus", false, true, cx)
            .debug_selector(|| "ai-add".into())
            .tip("Add files")
            .on_click(cx.listener(|this, _, _, cx| this.ask_files(cx)));
        let name = self.file.path.as_deref().map_or_else(|| self.ed.doc.name.clone(), crate::documents::stem);
        let design = self
            .ai_chip("ai-design", opened(Menu::Designs), cx)
            .tip("Design and folder")
            .child(ui::icon("file", 14., t.muted))
            .children((!tight).then(|| div().max_w(px(110.)).truncate().child(name)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.find_designs();
                let left = this.ai.bar.left() + px(36.);
                this.ai_menu(Menu::Designs, left, cx);
            }));
        let picked = self.ed.top_selection();
        let picked = (!picked.is_empty()).then(|| {
            let names: Vec<&str> = picked.iter().filter_map(|id| Some(self.ed.doc.get(*id)?.name.as_str())).take(4).collect();
            let more = picked.len().saturating_sub(names.len());
            let names = names.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
            div()
                .id("ai-picked")
                .debug_selector(|| "ai-picked".into())
                .help(format!("The request is about what is selected: {names}"))
                .h(px(22.))
                .px(px(6.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .rounded(px(7.))
                .bg(t.picked)
                .text_size(px(12.))
                .child(ui::icon("st-select", 12., t.text))
                .child(picked.len().to_string())
        });
        let agent = self.ai.chat().and_then(|c| vouy_design_agents::AgentId::from_slug(&c.agent));
        let level = self.level().filter(|_| !tight);
        let model = self
            .ai_chip("ai-model", opened(Menu::Models), cx)
            .tip("Model")
            .children(agent.map(|id| self.ai.mark(id, 14., &t)))
            .child(div().max_w(px(if tight { 84. } else { 150. })).truncate().text_color(t.text).child(self.model_name()))
            .children(level.map(|l| div().text_color(t.faint).child(super::models::level_name(l))))
            .on_click(cx.listener(|this, _, _, cx| this.open_models(cx)));

        let stops = working.is_some() && empty;
        let live = !empty || stops;
        let send = ui::stop(div().id("ai-send"))
            .debug_selector(|| "ai-send".into())
            .role(Role::Button)
            .tip(if stops { "Stop the agents" } else { "Send" })
            .size(px(30.))
            .ml(px(4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if live { t.accent } else { t.selected })
            .when(live, |d| d.cursor_pointer())
            .map(|d| {
                if stops {
                    d.child(div().size(px(11.)).rounded(px(3.)).bg(t.on_accent))
                } else {
                    d.child(ui::icon("arrow-up", 15., if live { t.on_accent } else { t.faint }))
                }
            })
            .on_click(cx.listener(move |this, _, window, cx| match working {
                Some((run, _)) if stops => this.ai_stop(run, 0, cx),
                _ => this.ai_send(window, cx),
            }));

        let files: Vec<_> = self
            .ai
            .files
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let drop = ui::stop(div().id(("drop-file", i)))
                    .debug_selector(|| format!("drop-file-{i}"))
                    .role(Role::Button)
                    .tip("Remove")
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(ui::icon("close", 9., t.muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if i < this.ai.files.len() {
                            this.ai.files.remove(i);
                        }
                        cx.notify();
                    }));
                div()
                    .h(px(26.))
                    .pl(px(8.))
                    .pr(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(8.))
                    .bg(t.field)
                    .text_size(px(12.))
                    .text_color(t.soft)
                    .child(div().max_w(px(150.)).truncate().child(name_of(path)))
                    .child(drop)
            })
            .collect();
        let files = (!files.is_empty()).then(|| div().px(px(4.)).pb(px(6.)).flex().flex_wrap().gap(px(5.)).children(files));

        let this = cx.entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let old = this.read(cx).ai.bar;
                if old != bounds {
                    this.update(cx, |this, _| {
                        this.ai.bar = bounds;
                        this.ai.tall = bounds.size.height.into();
                    });
                }
                // What stands around the bar was drawn for its old height.
                if old.size.height != bounds.size.height {
                    let this = this.clone();
                    cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        );
        let line = div()
            .flex()
            .items_end()
            .gap(px(3.))
            .child(add.rounded(px(9.)))
            .child(design)
            .children(picked.map(|p| div().h(px(28.)).flex().items_center().child(p)))
            .child(div().flex_1().min_w(px(40.)).px(px(6.)).py(px(3.5)).child(field.clone()))
            .child(model)
            .child(send);
        let bar = div()
            .debug_selector(|| "ai-bar".into())
            .relative()
            .w(px(width))
            .min_h(px(DOCK))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(22.))
            .bg(t.menu)
            .border_1()
            .border_color(t.ring)
            .shadow(t.shadow())
            .occlude()
            .flex()
            .flex_col()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, window, cx| window.focus(&field.focus_handle(cx), cx)))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| this.ai_attach(dropped.paths().to_vec(), cx)))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.muted))
            .child(measure.absolute().inset_0())
            .children(files)
            .child(line);
        ui::appear("ai-in", bar, 0., cx)
    }
}
