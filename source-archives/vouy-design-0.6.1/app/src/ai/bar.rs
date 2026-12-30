//! The box that is typed in, the card it stands in over the canvas, and the tools at the side while that is open.

use gpui::{
    AnyElement, ClickEvent, Context, Div, ExternalPaths, Focusable, FontWeight, MouseButton, MouseDownEvent, PathBuilder, Role, Stateful, Window, canvas, div,
    point, prelude::*, px,
};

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
/// Under this width the box shows signs in place of words.
const TIGHT: f32 = 470.;
/// The rail leaves out what has a key anyway when it has less room than this.
const LOW: f32 = 390.;
/// The least height of the canvas that stays free above an open chat.
const LEFT_FREE: f32 = 200.;
/// The edge of the card around the box.
const RIM: f32 = 6.;

/// Where the box stands.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    /// Alone over the canvas.
    Bar,
    /// Under the chat over the canvas.
    Card,
    /// Under the chat at the side.
    Side,
    /// On the start screen.
    Home,
}

impl Workspace {
    /// How much of the canvas the open bar takes beyond the height of the tools.
    pub fn ai_room(&self) -> f32 {
        if !self.ai.open {
            return 0.;
        }
        let all = self.ai_height() - DOCK;
        let chat = if self.shows_chat() { self.chat_height() } else { 0. };
        if self.island().h - self.timeline_height() - DOCK - 3. * GAP - all >= LEFT_FREE { all } else { all - chat }
    }

    /// The height of the card with the bar, for messages above.
    pub fn ai_height(&self) -> f32 {
        if !self.ai.open || self.preview || self.precise.points.is_some() {
            return 0.;
        }
        let above = if self.shows_chat() {
            self.chat_height() + RIM
        } else if self.has_head() {
            super::chat::HEAD + RIM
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
            .when(self.chat_beside(), |d| d.bg(t.selected))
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
        let t = Theme::get(cx);
        let bar = if self.has_head() {
            let chat = self.shows_chat().then(|| self.chat_log(self.chat_height() - super::chat::HEAD, cx));
            let head = self.chat_head(window, cx);
            let name = if chat.is_some() { "chat" } else { "chat-strip" };
            let card = div()
                .debug_selector(move || name.into())
                .w(px(width))
                .px(px(RIM - 1.))
                .pb(px(RIM - 1.))
                .rounded(px(24.))
                .bg(t.panel)
                .border_1()
                .border_color(t.ring)
                .shadow(t.shadow())
                .occlude()
                .flex()
                .flex_col()
                .child(head)
                .children(chat)
                .child(self.message_box(Place::Card, width - 2. * RIM, window, cx));
            ui::appear("chat-in", card, 10., cx)
        } else {
            ui::appear("ai-in", self.message_box(Place::Bar, width, window, cx), 0., cx)
        };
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
        div()
            .absolute()
            .left(px(free.x))
            .w(px(free.w))
            .bottom(px(EDGE + GAP + self.timeline_height()))
            .flex()
            .justify_center()
            .child(div().flex().items_end().when(even, |d| d.pl(px(BESIDE))).child(bar).child(close))
            .into_any_element()
    }

    pub(super) fn ai_chip(&self, id: &'static str, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        ui::stop(div().id(id))
            .debug_selector(move || id.into())
            .role(Role::Button)
            .h(px(28.))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(t.soft)
            .when(open, |d| d.bg(t.selected))
            .hover(|s| s.bg(t.hover).text_color(t.text))
    }

    fn has_menu(&self, menu: Menu) -> bool {
        self.menu.is_some_and(|(m, _)| m == menu)
    }

    /// The open design. A click shows the others in its folder.
    pub(super) fn design_chip(&self, named: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let name = match &self.file.path {
            _ if self.home => "New design".into(),
            Some(path) => crate::documents::stem(path),
            None => self.ed.doc.name.clone(),
        };
        self.ai_chip("ai-design", self.has_menu(Menu::Designs), cx)
            .min_w_0()
            .tip("Design and folder")
            .child(ui::icon("file", 14., t.muted))
            .children(named.then(|| div().max_w(px(130.)).truncate().child(name)))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                this.find_designs();
                let left = ui::clicked(e).map_or(this.ai.bar.left(), |b| b.left());
                this.ai_menu(Menu::Designs, left, cx);
            }))
    }

    /// What is selected, which goes along with a request until it is taken out.
    fn picked_chip(&self, short: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let picked = self.ai_selection();
        if picked.is_empty() {
            return None;
        }
        let t = Theme::get(cx);
        let names: Vec<String> = picked.iter().take(4).filter_map(|id| Some(self.ed.doc.get(*id)?.name.clone())).collect();
        let more = picked.len().saturating_sub(names.len());
        let label = match (&names[..], more) {
            _ if short => picked.len().to_string(),
            ([one], 0) => one.clone(),
            _ => super::count(picked.len(), "layer"),
        };
        let names = names.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
        Some(
            self.ai_chip("ai-picked", false, cx)
                .min_w_0()
                .gap(px(5.))
                .help(format!("The request is about what is selected: {names}. Click to leave it out."))
                .child(ui::icon("st-select", 13., t.muted))
                .child(div().min_w_0().truncate().child(label))
                .child(ui::icon("close", 9., t.faint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ai.left_out.clone_from(&picked);
                    cx.notify();
                })),
        )
    }

    fn model_chip(&self, tight: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let agent = self.ai.chat().and_then(|c| vouy_design_agents::AgentId::from_slug(&c.agent));
        let level = self.level().filter(|_| !tight);
        self.ai_chip("ai-model", self.has_menu(Menu::Models), cx)
            .flex_none()
            .tip("Model")
            .children(agent.map(|id| self.ai.mark(id, 14., &t)))
            .child(div().max_w(px(if tight { 84. } else { 150. })).truncate().text_color(t.text).child(self.model_name()))
            .children(level.map(|l| div().text_color(t.faint).child(super::models::level_name(l))))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ai_look(cx);
                this.open_models(cx);
            }))
    }

    fn send_button(&self, empty: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let run = self.ai.run().filter(|_| !self.home).map(|r| (r.id, r.stopping));
        let stops = run.is_some() && empty;
        let ending = stops && run.is_some_and(|r| r.1);
        let live = !empty || (stops && !ending);
        let ink = if live { t.on_accent } else { t.faint };
        // Each state has its own id, so that no tooltip outlives what it is about.
        let (id, tip) = if ending {
            ("ai-ending", "Stopping")
        } else if stops {
            ("ai-stop", "Stop the agents")
        } else {
            ("ai-send", "Send")
        };
        ui::stop(div().id(id))
            .debug_selector(|| "ai-send".into())
            .role(Role::Button)
            .map(|d| if ending { d.aria_label(tip) } else { d.tip(tip) })
            .size(px(30.))
            .ml(px(4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if live { t.accent } else { t.selected })
            .when(live, |d| d.cursor_pointer())
            .child(if stops { div().size(px(11.)).rounded(px(3.)).bg(ink).into_any_element() } else { ui::icon("send", 16., ink).into_any_element() })
            .on_click(cx.listener(move |this, _, _, cx| match run {
                Some((run, ending)) if stops => {
                    if !ending {
                        this.ai_stop(run, 0, cx);
                    }
                }
                _ => this.ai_send(cx),
            }))
    }

    /// The box for messages, which is the same everywhere: one line, or a line of text over a line of buttons at the side.
    pub fn message_box(&mut self, place: Place, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = Theme::get(cx);
        let tight = width < if place == Place::Side { 330. } else { TIGHT };
        let field = self.ai_field(window, cx);
        let empty = field.read(cx).text().trim().is_empty() && self.ai.files.is_empty();
        let add = ui::tool("ai-add", "plus", false, true, cx)
            .debug_selector(|| "ai-add".into())
            .size(px(30.))
            .rounded(px(10.))
            .tip("Add a picture or file")
            .on_click(cx.listener(|this, _, _, cx| this.ask_files(cx)));
        let model = self.model_chip(tight, cx).my(px(1.));
        let send = self.send_button(empty, cx);
        let words = div().flex_1().min_w(px(40.)).px(px(6.)).py(px(4.5)).child(field.clone());
        let lines = if place == Place::Side {
            let line = div().flex().items_center().gap(px(2.)).child(add).child(div().flex_1()).child(model).child(send);
            div().flex().flex_col().gap(px(4.)).child(words.flex_none().w_full().px(px(8.))).child(line)
        } else {
            let design = (place == Place::Bar).then(|| self.design_chip(!tight, cx).flex_none().my(px(1.)));
            let picked = if place == Place::Home { None } else { self.picked_chip(true, cx) };
            div()
                .flex()
                .items_end()
                .gap(px(2.))
                .child(add)
                .children(picked.map(|p| p.flex_none().my(px(1.))))
                .child(words)
                .children(design)
                .child(model)
                .child(send)
        };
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
                // What stands around the box was drawn for its old height.
                if old.size.height != bounds.size.height {
                    let this = this.clone();
                    cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        );
        let files = self.box_files(width, cx);
        div()
            .debug_selector(|| "ai-bar".into())
            .relative()
            .w(px(width))
            .px(px(7.))
            .py(px(7.))
            .rounded(px(match place {
                Place::Card => 19.,
                Place::Side => 22.,
                _ => 24.,
            }))
            .map(|d| {
                if place == Place::Bar {
                    d.px(px(6.)).py(px(6.)).bg(t.menu).border_1().border_color(t.ring).shadow(t.shadow())
                } else {
                    d.bg(t.composer).border_1().border_color(gpui::transparent_black())
                }
            })
            .occlude()
            .flex()
            .flex_col()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, window, cx| window.focus(&field.focus_handle(cx), cx)))
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| this.ai_attach(dropped.paths().to_vec(), cx)))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.muted))
            .child(measure.absolute().inset_0())
            .children(files)
            .child(lines)
    }

    /// What the next request is about, under the box: the design and the selection, or the folder of a new design.
    pub fn under_box(&self, cx: &mut Context<Self>) -> Div {
        let t = Theme::get(cx);
        let turn = || ui::icon("chevron-down", 9., t.faint);
        let design = self.design_chip(true, cx).child(turn());
        let folder = self.home.then(|| {
            let folder = self.ai_folder();
            let name = folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned());
            self.ai_chip("home-folder", false, cx)
                .min_w_0()
                .tip(format!("New designs of the agents are saved in {}", folder.display()))
                .child(ui::icon("folder", 14., t.muted))
                .child(div().min_w_0().truncate().child(name))
                .child(turn())
                .on_click(cx.listener(|this, _, _, cx| this.ask_ai_folder(cx)))
        });
        let picked = if self.home { None } else { self.picked_chip(false, cx) };
        div().h(px(28.)).flex().items_center().gap(px(2.)).text_color(t.muted).child(design).children(folder).children(picked)
    }
}
