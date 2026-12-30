//! The chat, over the canvas or at its side. Its rows look and move like those of Vouy (`app/src/view_chat.rs`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, ElementId, Entity, Focusable, FontWeight, RenderImage, Role, SharedString, StyleRefinement, WeakEntity,
    Window, div, img, prelude::*, px,
};
use vouy_design_agents::chats::{self, Item, State, Undo};
use vouy_design_agents::{Progress, RunId};

use vouy_design_core::doc::NodeId;

use super::bar::Place;
use super::hands;
use super::markdown::markdown;
use crate::commands::{AiCmd, Cmd};
use crate::overlays::menus::Menu;
use crate::panels::right::{Key, RightTab};
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// How many items at the end of a chat are drawn at first, and how many more on demand.
pub const DEPTH: usize = 60;
/// The line with the title.
pub const HEAD: f32 = 42.;
/// The end of the chat counts as in view within this distance.
const NEAR: f32 = 40.;

fn repeated(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).repeat()
}

/// Words that glow while something goes on.
pub fn shimmer(id: impl Into<SharedString>, text: impl Into<SharedString>, size: f32, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    let words = div().h(px(size + 8.)).flex().items_center().flex_none().text_size(px(size)).line_height(px(size + 8.)).text_color(t.soft).child(text.into());
    if cx.reduce_motion() {
        return words.into_any_element();
    }
    words
        .with_animation(ElementId::from(id.into()), repeated(1400).with_easing(gpui::ease_in_out), |d, p| {
            d.opacity(0.42 + ((p * std::f32::consts::TAU).sin() * 0.5 + 0.5) * 0.58)
        })
        .into_any_element()
}

fn pulse(id: SharedString, ms: u64, low: f32, el: gpui::Svg, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return el.into_any_element();
    }
    let wave = move |p: f32| low + ((p * std::f32::consts::TAU).sin() * 0.5 + 0.5) * (1. - low);
    div().flex_none().child(el).with_animation(ElementId::from(id), repeated(ms), move |d, p| d.opacity(wave(p))).into_any_element()
}

/// The dots of Vouy with what goes on beside them.
fn working(text: String, cx: &App) -> AnyElement {
    let t = Theme::get(cx);
    let still = cx.reduce_motion();
    let dots = div().size(px(13.)).flex().flex_col().justify_between().children((0..4usize).map(|r| {
        div().flex().justify_between().children((0..4usize).map(move |c| {
            let dot = div().size(px(2.2)).rounded_full().bg(t.accent);
            if still {
                return dot.opacity(0.6).into_any_element();
            }
            let late = (r + c) as f32 * 0.16;
            let id = SharedString::from(format!("work-{r}-{c}"));
            dot.with_animation(ElementId::from(id), repeated(1150), move |d, p| {
                let w = (((p - late) * std::f32::consts::TAU).sin() * 0.5 + 0.5).powf(1.6);
                d.opacity(0.16 + w * 0.84)
            })
            .into_any_element()
        }))
    }));
    div().flex().items_center().gap(px(8.)).child(dots).child(shimmer("working", text, 13., cx)).into_any_element()
}

fn time(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

fn tool_icon(tool: &str) -> &'static str {
    match tool.trim_start_matches("design_") {
        "create" | "write" | "blocks" | "add" => "plus",
        "read" | "inspect" | "find" | "diff" => "search",
        "export" => "eye",
        "review" => "check-circle",
        "guide" | "skill" => "page",
        "arrange" => "layout-x",
        "style" | "colors" | "variables" | "system" | "tokens" => "variable",
        "component" => "component",
        "motion" => "mode-animate",
        "site" => "mode-site",
        "prototype" | "arrows" => "link",
        "import" | "replicate" | "compare" => "image",
        "undo" => "st-undo",
        _ => "pencil",
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    User,
    Tool,
    Helper,
    Other,
}

fn sort(item: &Item) -> Sort {
    match item {
        Item::User { .. } => Sort::User,
        Item::Tool { .. } | Item::Thought { .. } => Sort::Tool,
        Item::Helper { .. } => Sort::Helper,
        _ => Sort::Other,
    }
}

/// The parts of a finished turn that show while its steps are folded away: requests, problems and the last words.
fn stays(turn: &[Item]) -> Vec<bool> {
    let step = |i: &Item| matches!(i, Item::Tool { .. } | Item::Thought { .. } | Item::Plan { .. } | Item::Helper { .. });
    let said = |i: &Item| matches!(i, Item::Text { .. });
    let last_step = turn.iter().rposition(step);
    // An agent that ends with a step has said its last words before it.
    let from = turn.iter().rposition(said).map_or(0, |last| last_step.filter(|s| *s < last).map_or(if last_step.is_some() { last } else { 0 }, |s| s + 1));
    turn.iter().enumerate().map(|(i, item)| !step(item) && (!said(item) || i >= from)).collect()
}

/// A request that waits, in one line.
fn next_words(text: &str, files: usize) -> String {
    match (text, files) {
        (_, 0) => text.into(),
        ("", n) => super::count(n, "file"),
        (_, n) => format!("{text} ({})", super::count(n, "file")),
    }
}

/// Small pictures of what the agents made, for the chat that shows.
#[derive(Default)]
pub struct Made {
    chat: String,
    asked: HashSet<RunId>,
    images: HashMap<(RunId, u64), Arc<RenderImage>>,
}

const MADE: (f32, f32) = (74., 94.);

/// The rows of the chat are drawn only when they change, not with every move on the canvas.
pub struct ChatView {
    ws: WeakEntity<Workspace>,
    _watch: gpui::Subscription,
}

impl ChatView {
    fn new(ws: &Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        Self { ws: ws.downgrade(), _watch: cx.observe(ws, |_, _, cx| cx.notify()) }
    }
}

impl Render for ChatView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.ws.update(cx, |ws, cx| ws.chat_rows(cx));
        div().size_full().children(rows.ok())
    }
}

impl Workspace {
    /// The chat is open over the canvas.
    pub fn shows_chat(&self) -> bool {
        self.ai.open && !self.ai.folded && self.ai.chat().is_some_and(|c| !c.is_empty())
    }

    /// The chat is open at the side.
    pub fn chat_beside(&self) -> bool {
        self.ai.beside && self.right_tab == RightTab::Chat && self.shows(false)
    }

    /// The height of the chat over the canvas with its title.
    pub(super) fn chat_height(&self) -> f32 {
        ((self.island().h - self.timeline_height()) * 0.42).clamp(150., 318.)
    }

    /// Whether a line with the title stands on the bar: a chat has begun, or there are earlier ones.
    pub(super) fn has_head(&self) -> bool {
        self.ai.chat().is_some_and(|c| !c.is_empty()) || !self.ai.past.is_empty()
    }

    /// Whether the end of the chat is in view, so that it stays there when more comes.
    pub(super) fn at_end(&self) -> bool {
        let scroll = &self.ai.scroll;
        f32::from(scroll.max_offset().y + scroll.offset().y) < NEAR
    }

    pub(super) fn chat_changed(&mut self, stuck: bool, cx: &mut Context<Self>) {
        if stuck {
            self.ai.scroll.scroll_to_bottom();
        }
        if let Some(view) = &self.ai.view {
            view.update(cx, |_, cx| cx.notify());
        }
    }

    /// What the agents of the chat do now, in a few words.
    fn busy_words(&self) -> Option<String> {
        let run = self.ai.run()?;
        Some(match run.team.len() {
            _ if run.stopping => "Stopping".into(),
            0 | 1 => "Working".into(),
            n => format!("{n} agents working"),
        })
    }

    /// The rows of the chat in a view of their own.
    fn chat_view(&mut self, place: StyleRefinement, cx: &mut Context<Self>) -> AnyElement {
        let view = match &self.ai.view {
            Some(view) => view.clone(),
            None => {
                let ws = cx.entity();
                let view = cx.new(|cx| ChatView::new(&ws, cx));
                self.ai.view.insert(view).clone()
            }
        };
        view.cached(place).into_any_element()
    }

    pub(super) fn chat_log(&mut self, height: f32, cx: &mut Context<Self>) -> AnyElement {
        self.chat_view(StyleRefinement::default().w_full().h(px(height)), cx)
    }

    /// The title of the chat, or the field for it.
    fn chat_title(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.ai.naming {
            let field = self.draft(Key::AiTitle, "Title", window, cx);
            return div().flex_1().min_w_0().px(px(8.)).child(field).into_any_element();
        }
        div().flex_1().min_w_0().flex().items_center().child(self.title_button(cx)).into_any_element()
    }

    fn new_chat_button(&self, cx: &mut Context<Self>) -> AnyElement {
        ui::tool("new-chat", "plus", false, true, cx)
            .debug_selector(|| "new-chat".into())
            .tip("New chat")
            .on_click(cx.listener(|this, _, window, cx| this.ai_new(window, cx)))
            .into_any_element()
    }

    /// The line on the bar: the design, the title of the chat, and where it goes.
    pub(super) fn chat_head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let title = self.chat_title(window, cx);
        let some = self.ai.chat().is_some_and(|c| !c.is_empty());
        let folded = !self.shows_chat();
        let doing = self.busy_words().filter(|_| folded).map(|w| shimmer("strip-busy", w, 12., cx));
        let (id, icon, tip) = if folded { ("show-chat", "chevron-up", "Show chat") } else { ("fold-chat", "chevron-down", "Hide chat") };
        let fold = some.then(|| {
            ui::tool(id, icon, false, true, cx).debug_selector(move || id.into()).tip(tip).on_click(cx.listener(move |this, _, _, cx| {
                this.ai.folded = !folded;
                this.ai.scroll.scroll_to_bottom();
                cx.notify();
            }))
        });
        div()
            .h(px(HEAD))
            .flex_none()
            .pl(px(3.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.design_chip(true, cx).flex_none().text_size(px(13.)).text_color(t.muted))
            .child(div().flex_none().text_size(px(12.)).text_color(t.faint).child("/"))
            .child(title)
            .children(doing.map(|d| div().px(px(6.)).child(d)))
            .child(self.new_chat_button(cx))
            .child(
                ui::tool("chat-aside", "sidebar-right", false, true, cx)
                    .debug_selector(|| "chat-aside".into())
                    .cmd_tip(Cmd::Ai(AiCmd::Side))
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Ai(AiCmd::Side), window, cx))),
            )
            .children(fold)
            .into_any_element()
    }

    /// The buttons at the end of the tabs while the chat stands at the side.
    pub fn chat_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let back = ui::tool("chat-over", "minimize", false, true, cx)
            .debug_selector(|| "chat-over".into())
            .cmd_tip(Cmd::Ai(AiCmd::Side))
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Ai(AiCmd::Side), window, cx)));
        div().ml_auto().flex().flex_none().child(self.new_chat_button(cx)).child(back).into_any_element()
    }

    /// The chat as a panel at the side.
    pub fn chat_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = self.chat_title(window, cx);
        let place = StyleRefinement::default().w_full().flex_1().min_h_0();
        let rows = self.chat_view(place, cx);
        let width = self.panel_width(false);
        div()
            .debug_selector(|| "chat-side".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().h(px(34.)).px(px(8.)).flex().flex_none().items_center().child(title))
            .child(rows)
            .child(
                div()
                    .flex_none()
                    .px(px(10.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(self.message_box(Place::Side, width - 20., window, cx))
                    .child(self.under_box(cx).px(px(4.))),
            )
            .into_any_element()
    }

    /// What a new chat could begin with. A click writes it into the box.
    fn chat_ideas(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let ideas = if self.ed.page_node().children.is_empty() {
            ["A phone app with three screens", "A landing page for a small shop", "A pitch deck with six slides"]
        } else {
            ["Make a second version of this screen", "Check spacing and contrast", "Turn the phone screens into a website"]
        };
        let rows = ideas.into_iter().enumerate().map(|(i, text)| {
            ui::stop(div().id(("idea", i)))
                .debug_selector(move || format!("idea-{i}"))
                .role(Role::Button)
                .px(px(12.))
                .py(px(6.))
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(px(13.5))
                .text_color(t.muted)
                .hover(|s| s.bg(t.hover).text_color(t.text))
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let field = this.ai_field(window, cx);
                    field.update(cx, |f, cx| {
                        f.sync(text, cx);
                        window.focus(&f.focus_handle(cx), cx);
                    });
                    cx.notify();
                }))
        });
        div().size_full().px(px(8.)).pb(px(10.)).flex().flex_col().justify_end().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    fn title_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let open = self.menu.is_some_and(|(m, _)| m == Menu::Chats);
        let title = self.ai.chat().map_or(chats::NEW.into(), |c| c.title.clone());
        ui::stop(div().id("chat-title"))
            .debug_selector(|| "chat-title".into())
            .role(Role::Button)
            .aria_label(title.clone())
            .h(px(26.))
            .max_w_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(open, |d| d.bg(t.selected))
            .hover(|s| s.bg(t.hover))
            .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title))
            .child(ui::icon("chevron-down", 9., t.faint))
            .on_click(cx.listener(|this, e, _, cx| {
                this.ai.past = super::store().list(&this.ai.design);
                this.open_menu(Menu::Chats, e, cx);
            }))
            .into_any_element()
    }

    fn chat_rows(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(chat) = self.ai.chat() else { return div().into_any_element() };
        if chat.is_empty() {
            return if self.ai.beside { self.chat_ideas(cx) } else { div().into_any_element() };
        }
        let is_end = |i: &Item| matches!(i, Item::End { .. });
        let mut from = chat.items.len().saturating_sub(self.ai.depth);
        let first = chat.items[..from].iter().rposition(is_end).map_or(0, |i| i + 1);
        // A finished turn shows from its request on.
        if chat.items[from..].iter().any(is_end) {
            from = first;
        }
        let items = chat.items[from..].to_vec();
        if self.ai.made.chat != self.ai.now {
            for image in std::mem::take(&mut self.ai.made).images.into_values() {
                cx.drop_image(image, None);
            }
            self.ai.made.chat.clone_from(&self.ai.now);
            let waiting = self.ai.files.clone();
            self.ai.shots.keep_only(&waiting, cx);
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        if from > 0 {
            let more = ui::button("earlier", "Show earlier", false, cx).on_click(cx.listener(|this, _, _, cx| {
                this.ai.depth += DEPTH;
                cx.notify();
            }));
            rows.push(div().flex().justify_center().child(more).into_any_element());
        }
        let mut start = 0;
        while start < items.len() {
            let end = items[start..].iter().position(is_end).map(|i| start + i);
            let turn = &items[start..end.map_or(items.len(), |e| e + 1)];
            self.turn_rows(if start == 0 { first } else { from + start }, from + start, turn, &mut rows, cx);
            start += turn.len();
        }
        if let Some(words) = self.busy_words() {
            rows.push(div().debug_selector(|| "working".into()).mt(px(14.)).child(working(words, cx)).into_any_element());
        }
        let t = Theme::get(cx);
        let next: Vec<String> = self.ai.run().map(|r| r.next.iter().map(|(text, files)| next_words(text, files.len())).collect()).unwrap_or_default();
        for (n, text) in next.into_iter().enumerate() {
            let drop = ui::tool(("drop-next", n), "close", false, true, cx).tip("Remove").on_click(cx.listener(move |this, _, _, cx| {
                let now = this.ai.now.clone();
                if let Some(run) = this.ai.runs.iter_mut().find(|r| r.chat == now).filter(|r| n < r.next.len()) {
                    run.next.remove(n);
                }
                cx.notify();
            }));
            let words = div().flex_1().min_w_0().truncate().child(format!("Next: {text}"));
            rows.push(div().mt(px(8.)).flex().items_center().gap(px(8.)).text_size(px(13.)).text_color(t.muted).child(words).child(drop).into_any_element());
        }
        let scroll = self.ai.scroll.clone();
        let side = if self.ai.beside { 20. } else { 14. };
        div()
            .size_full()
            .relative()
            .child(ui::scrolls(div().id("chat-log"), &scroll).size_full().px(px(side)).pt(px(6.)).pb(px(22.)).children(rows))
            .child(ui::scroll_bar(&scroll, cx))
            .into_any_element()
    }

    /// One request with all that came of it. Once it is done, its steps fold into the line that says how long it took.
    /// It began with item `first`, and shows from item `at` on.
    fn turn_rows(&mut self, first: usize, at: usize, turn: &[Item], rows: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let done = match turn.last() {
            Some(Item::End { secs, stopped, .. }) => Some(format!("{} {}", if *stopped { "Stopped after" } else { "Worked for" }, time(*secs))),
            _ => None,
        };
        let running = self.ai.run().filter(|_| done.is_none()).map(|r| format!("Working for {}", time(r.began.elapsed().as_secs())));
        let line = done.as_ref().or(running.as_ref()).cloned();
        let turned = self.ai.shown.contains(&first);
        let open = turned != done.is_none();
        let stays = stays(turn);
        let folds = stays.iter().any(|s| !s);
        let asked = turn.iter().take_while(|i| matches!(i, Item::User { .. })).count();
        let mut last: Option<Sort> = None;
        let mut i = 0;
        while i < turn.len() {
            if i == asked
                && let Some(line) = &line
            {
                rows.push(div().mt(px(20.)).child(self.time_line(first, line.clone(), folds.then_some(open), cx)).into_any_element());
                last = None;
            }
            if folds && !open && !stays[i] {
                i += 1;
                continue;
            }
            let now = sort(&turn[i]);
            let gap = match (last, now) {
                (None, Sort::User) if rows.is_empty() => 0.,
                (_, Sort::User) => 20.,
                (None, _) if i >= asked && line.is_some() => 4.,
                (None, _) => 14.,
                (Some(Sort::User), _) => 14.,
                (Some(Sort::Tool), Sort::Tool) => 3.,
                (_, Sort::Tool) => 8.,
                _ => 12.,
            };
            let row = if now == Sort::Helper {
                let team: Vec<&Item> = turn[i..].iter().take_while(|x| sort(x) == Sort::Helper).collect();
                i += team.len();
                self.team_block(&team, done.is_none(), cx)
            } else {
                i += 1;
                self.chat_row(at + i - 1, &turn[i - 1], cx)
            };
            rows.push(div().mt(px(gap)).child(row).into_any_element());
            last = Some(now);
        }
    }

    /// Says how long the agents work, and folds or opens their steps.
    fn time_line(&self, at: usize, text: String, open: Option<bool>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let line = div().id(("turn", at)).h(px(24.)).flex().items_center().gap(px(6.)).text_size(px(13.)).text_color(t.muted).child(text);
        let line = match open {
            None => line,
            Some(open) => line
                .debug_selector(move || format!("turn-{at}"))
                .role(Role::Button)
                .aria_expanded(open)
                .cursor_pointer()
                .hover(|s| s.text_color(t.text))
                .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 10., t.faint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.ai.shown.remove(&at) {
                        this.ai.shown.insert(at);
                    }
                    cx.notify();
                })),
        };
        div().flex().child(line).into_any_element()
    }

    /// Draws the pictures of a request once, away from the main thread.
    fn draw_made(&mut self, run: RunId, made: &[(u64, String)], cx: &mut Context<Self>) {
        if !self.ai.made.asked.insert(run) {
            return;
        }
        let ids: Vec<u64> = made.iter().map(|m| m.0).filter(|id| self.ed.doc.get(NodeId(*id)).is_some()).collect();
        if ids.is_empty() {
            return;
        }
        let (doc, now) = (self.ed.doc.clone(), self.ai.now.clone());
        cx.spawn(async move |this, cx| {
            let most = ((MADE.0 * 2.) as u32, (MADE.1 * 2.) as u32);
            let draw = move || ids.into_iter().filter_map(|id| Some((id, thumbs::layer(&doc, NodeId(id), most)?))).collect::<Vec<_>>();
            let drawn = cx.background_executor().spawn(async move { thumbs::with_room(draw) }).await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if this.ai.made.chat == now {
                    this.ai.made.images.extend(drawn.into_iter().filter_map(|(id, image)| Some(((run, id), thumbs::upload(image)?))));
                    this.chat_changed(this.at_end(), cx);
                }
            });
        })
        .detach();
    }

    /// The frames a request made or changed. A click goes to one.
    fn made_row(&mut self, run: RunId, made: &[(u64, String)], cx: &mut Context<Self>) -> Option<AnyElement> {
        self.draw_made(run, made, cx);
        let t = Theme::get(cx);
        let tiles: Vec<_> = made
            .iter()
            .filter(|(id, _)| self.ed.doc.get(NodeId(*id)).is_some())
            .map(|(id, name)| {
                let id = *id;
                let image = self.ai.made.images.get(&(run, id)).cloned();
                ui::stop(div().id(("made", id)))
                    .debug_selector(move || format!("made-{id}"))
                    .role(Role::Button)
                    .aria_label(format!("Go to {name}"))
                    .w(px(MADE.0))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .hover(|s| s.text_color(t.text))
                    .child(
                        div()
                            .w_full()
                            .h(px(MADE.1))
                            .mb(px(5.))
                            .p(px(5.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .bg(t.composer)
                            .children(image.map(|i| img(i).size_full().object_fit(gpui::ObjectFit::Contain))),
                    )
                    .child(div().truncate().child(name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_made(NodeId(id), cx)))
            })
            .collect();
        (!tiles.is_empty()).then(|| div().flex().flex_wrap().gap(px(8.)).children(tiles).into_any_element())
    }

    /// Selects a layer and brings it into view, on whatever page it is.
    fn go_to_made(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let mut top = id;
        while let Some(parent) = self.ed.doc.get(top).and_then(|n| n.parent) {
            top = parent;
        }
        if self.ed.doc.get(id).is_none() {
            return;
        }
        self.go_to_layer(top, id, cx);
    }

    fn rule(&self, cx: &App) -> gpui::Div {
        div().ml(px(6.)).pl(px(16.)).border_l_1().border_color(Theme::get(cx).selected)
    }

    fn chat_row(&mut self, i: usize, item: &Item, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let open = self.ai.shown.contains(&i);
        let turn = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            if !this.ai.shown.remove(&i) {
                this.ai.shown.insert(i);
            }
            cx.notify();
        });
        match item {
            Item::User { text, files } => {
                let files = self.sent_files(i, files, cx);
                let bubble = div().max_w(gpui::relative(0.84)).px(px(14.)).py(px(8.)).rounded(px(20.)).bg(t.bubble).text_size(px(14.)).line_height(px(21.));
                let bubble = (!text.is_empty()).then(|| bubble.child(text.clone()));
                div().flex().flex_col().items_end().gap(px(6.)).children(files).children(bubble).into_any_element()
            }
            Item::Text { text } => {
                let group = SharedString::from(format!("said-{i}"));
                let words = text.clone();
                let copy = ui::tool(("copy", i), "copy", false, true, cx).tip("Copy").on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(words.clone()));
                    this.hint("Copied", cx);
                }));
                let copy = div()
                    .absolute()
                    .top(px(-4.))
                    .right(px(-10.))
                    .rounded(px(8.))
                    .bg(t.panel)
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .child(copy);
                div().relative().group(group).child(markdown(&format!("md-{i}"), text, cx)).child(copy).into_any_element()
            }
            Item::Thought { text, secs, state } => {
                let live = state.is_some();
                let icon = ui::icon("thought", 14., t.muted);
                let icon = if live { pulse(format!("thinks-{i}").into(), 1400, 0.45, icon, cx) } else { icon.into_any_element() };
                let words = match secs {
                    _ if live => shimmer(format!("thinking-{i}"), "Thinking", 13., cx),
                    0 => div().child("Thought for a moment").into_any_element(),
                    n => div().child(format!("Thought for {}", time(*n))).into_any_element(),
                };
                let head = div()
                    .id(("thought", i))
                    .role(Role::Button)
                    .aria_expanded(open)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(t.muted)
                    .hover(|s| s.text_color(t.soft))
                    .child(icon)
                    .child(words)
                    .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
                    .on_click(turn);
                let body = open.then(|| self.rule(cx).mt(px(4.)).text_size(px(13.)).line_height(px(21.)).text_color(t.soft).child(text.trim().to_string()));
                div().flex().flex_col().items_start().child(head).children(body).into_any_element()
            }
            Item::Tool { tool, subject, ours, state, .. } => {
                let (live, failed) = (*state == State::Working, matches!(state, State::Failed(_)));
                let icon = ui::icon(if *ours { tool_icon(tool) } else { "component" }, 14., if failed { t.danger } else { t.muted });
                let icon = if live { pulse(format!("tool-{i}").into(), 950, 0.38, icon, cx) } else { icon.into_any_element() };
                let name = if *ours { subject.clone() } else { tool.clone() };
                let name = if live { shimmer(format!("does-{i}"), name, 13., cx) } else { div().min_w_0().truncate().child(name).into_any_element() };
                let more = (!*ours && !subject.is_empty())
                    .then(|| div().flex_1().min_w_0().truncate().font_family("Geist Mono").text_size(px(12.)).text_color(t.soft).child(subject.clone()));
                let row = div()
                    .id(("tool", i))
                    .debug_selector(|| "step".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(t.muted)
                    .child(icon)
                    .child(name)
                    .children(more);
                let State::Failed(why) = state else { return row.into_any_element() };
                if why.is_empty() {
                    return row.into_any_element();
                }
                let why = open.then(|| self.rule(cx).mt(px(3.)).text_size(px(12.5)).line_height(px(19.)).text_color(t.soft).child(why.clone()));
                let row = row
                    .role(Role::Button)
                    .aria_expanded(open)
                    .cursor_pointer()
                    .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
                    .on_click(turn);
                div().child(row).children(why).into_any_element()
            }
            Item::Plan { steps } => {
                let done = steps.iter().filter(|s| s.1 == Progress::Done).count();
                let head = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .line_height(px(21.))
                    .text_color(t.muted)
                    .child(ui::icon("todo", 14., t.muted))
                    .child("To-dos")
                    .child(div().text_color(t.faint).child(format!("{done} of {}", steps.len())));
                let rows = steps.iter().map(|(text, how)| {
                    let sign = match how {
                        Progress::Done => ui::icon("check", 12., t.faint).into_any_element(),
                        Progress::Working => div().size(px(7.)).rounded_full().bg(t.text).into_any_element(),
                        Progress::Waiting => ui::icon("circle", 12., t.faint).into_any_element(),
                    };
                    div()
                        .flex()
                        .gap(px(9.))
                        .text_size(px(13.5))
                        .line_height(px(21.))
                        .text_color(match how {
                            Progress::Done => t.faint,
                            Progress::Working => t.text,
                            Progress::Waiting => t.soft,
                        })
                        .when(*how == Progress::Done, |d| d.line_through())
                        .child(div().w(px(14.)).h(px(21.)).flex().flex_none().items_center().justify_center().child(sign))
                        .child(div().flex_1().min_w_0().child(text.clone()))
                });
                let rows: Vec<_> = rows.collect();
                div().child(head).child(self.rule(cx).mt(px(4.)).flex().flex_col().gap(px(3.)).children(rows)).into_any_element()
            }
            Item::Helper { .. } => self.team_block(&[item], false, cx),
            Item::Problem { text } => div()
                .flex()
                .gap(px(8.))
                .text_size(px(13.5))
                .line_height(px(21.))
                .text_color(t.danger)
                .child(div().h(px(21.)).flex().flex_none().items_center().child(ui::icon("alert", 13., t.danger)))
                .child(div().flex_1().min_w_0().child(text.clone()))
                .into_any_element(),
            Item::End { run, undo, made, .. } => {
                let run = *run;
                let back = match undo {
                    Undo::Can => Some(
                        self.ai_chip("undo-run", false, cx)
                            .id(("undo-run", i))
                            .ml(px(-7.))
                            .help("Takes back what this request changed. Your own changes stay.")
                            .child(ui::icon("st-undo", 14., t.muted))
                            .child("Undo all of this")
                            .on_click(cx.listener(move |this, _, _, cx| this.ai_undo(run, cx)))
                            .into_any_element(),
                    ),
                    Undo::Taken => Some(div().text_size(px(12.5)).text_color(t.faint).child("Undone").into_any_element()),
                    Undo::None => None,
                };
                let made = if *undo == Undo::Taken { None } else { self.made_row(run, made, cx) };
                div().flex().flex_col().items_start().gap(px(8.)).children(made).children(back).into_any_element()
            }
        }
    }

    /// The agents that work on a request, with what each does now. A click follows one.
    fn team_block(&self, team: &[&Item], live: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let run = self.ai.run().filter(|_| live).map(|r| r.id);
        let doing = |member: usize| self.ai.hands.iter().find(|h| Some(h.run) == run && h.member == member).map(|h| h.text.clone()).filter(|x| !x.is_empty());
        let row = |member: usize, text: String, how: &'static str, why: String, cx: &mut Context<Self>| {
            let there = run.filter(|_| how.is_empty() && self.ai.hands.iter().any(|h| h.member == member));
            let on = there.is_some_and(|r| self.ai.follow == Some((r, member)));
            div()
                .id(("helper", member))
                .debug_selector(move || format!("helper-{member}"))
                .h(px(28.))
                .px(px(8.))
                .mx(px(-8.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(8.))
                .text_size(px(13.))
                .when(on, |d| d.bg(t.selected))
                .help(if there.is_some() { format!("{why}. Click to follow {}.", hands::name(member)) } else { why })
                .child(div().size(px(7.)).flex_none().rounded_full().bg(hands::color(member)))
                .child(div().w(px(30.)).flex_none().font_weight(FontWeight::MEDIUM).child(hands::name(member)))
                .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(text))
                .child(div().flex_none().text_size(px(12.)).text_color(t.faint).child(how))
                .when_some(there, |d, run| {
                    d.role(Role::Button)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.ai_follow(run, member, !on, cx)))
                })
        };
        // The first agent leads the others and has no row of its own in the chat.
        let mut rows: Vec<_> = doing(0).into_iter().map(|text| row(0, text, "", "Leads the others".into(), cx)).collect();
        for item in team {
            let Item::Helper { member, task, now, state } = item else { continue };
            let (how, why) = match state {
                State::Working => ("", task.clone()),
                State::Done => ("Done", task.clone()),
                State::Failed(why) => ("Stopped", why.clone()),
            };
            let text =
                if *state == State::Working { doing(*member).unwrap_or_else(|| if now.is_empty() { task.clone() } else { now.clone() }) } else { task.clone() };
            rows.push(row(*member, text, how, why, cx));
        }
        div().flex().flex_col().children(rows).into_any_element()
    }

    pub fn chats_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let line = || div().mx(px(9.)).my(px(5.)).h(px(1.)).bg(t.ring);
        let empty = self.ai.chat().is_none_or(|c| c.is_empty());
        let name = (!empty).then(|| {
            ui::menu_row("rename-chat", "Rename this chat", None, false, true, cx).debug_selector(|| "rename-chat".into()).on_click(cx.listener(
                |this, _, window, cx| {
                    this.menu = None;
                    (this.ai.naming, this.ai.folded) = (true, false);
                    let title = this.ai.chat().map(|c| c.title.clone()).unwrap_or_default();
                    let field = this.draft(Key::AiTitle, "Title", window, cx);
                    field.update(cx, |f, cx| {
                        f.sync(&title, cx);
                        f.edit(window, cx);
                    });
                    cx.notify();
                },
            ))
        });
        let new = ui::menu_row("another-chat", "New chat", None, false, !empty, cx)
            .when(!empty, |d| d.on_click(cx.listener(|this, _, window, cx| this.ai_new(window, cx))));
        let rows: Vec<_> = self
            .ai
            .past
            .clone()
            .into_iter()
            .take(40)
            .enumerate()
            .map(|(i, entry)| {
                let on = entry.id == self.ai.now;
                let (id, gone) = (entry.id.clone(), entry.id);
                let remove = ui::tool(("remove-chat", i), "trash", false, true, cx).tip("Delete this chat").on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ai_forget_chat(&gone, cx);
                }));
                ui::menu_row(("past", i), entry.title, Some(chats::ago(entry.updated)), on, true, cx)
                    .debug_selector(|| format!("past-{i}"))
                    .child(remove)
                    .on_click(cx.listener(move |this, _, _, cx| this.ai_pick(&id, cx)))
            })
            .collect();
        let past = (!rows.is_empty()).then(line);
        div().flex().flex_col().child(new).children(name).children(past).children(rows).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_words_stay_when_the_steps_fold() {
        let text = |t: &str| Item::Text { text: t.into() };
        let ask = Item::User { text: "Draw".into(), files: Vec::new() };
        let step = Item::Thought { text: String::new(), secs: 1, state: None };
        assert_eq!(stays(&[ask.clone(), text("First"), step.clone(), text("Done"), text("More")]), [true, false, false, true, true]);
        assert_eq!(stays(&[ask.clone(), text("Words"), step.clone()]), [true, true, false]);
        assert_eq!(stays(&[ask.clone(), text("Words"), text("More")]), [true; 3]);
        assert_eq!(stays(&[ask, step]), [true, false]);
    }

    #[test]
    fn times_are_short() {
        assert_eq!(["5s", "1m 5s", "2h 1m"].map(String::from), [time(5), time(65), time(7265)]);
    }
}
