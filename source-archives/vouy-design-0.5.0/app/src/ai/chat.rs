//! The chat above the bar. Its rows look and move like those of Vouy (`app/src/view_chat.rs`).

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, ElementId, Entity, FontWeight, Role, SharedString, StyleRefinement, WeakEntity, Window, div, prelude::*,
    px,
};
use vouy_design_agents::Progress;
use vouy_design_agents::chats::{self, Item, State, Undo};

use super::markdown::markdown;
use super::{count, hands};
use crate::overlays::menus::Menu;
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// How many items at the end of a chat are drawn at first, and how many more on demand.
pub const DEPTH: usize = 60;
const HEAD: f32 = 40.;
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
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min {} s", secs / 60, secs % 60),
        _ => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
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
    pub fn shows_chat(&self) -> bool {
        self.ai.open && !self.ai.folded && self.ai.chat().is_some_and(|c| !c.is_empty())
    }

    pub(super) fn chat_height(&self) -> f32 {
        ((self.island().h - self.timeline_height()) * 0.42).clamp(140., 312.)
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

    pub(super) fn chat_card(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let view = match &self.ai.view {
            Some(view) => view.clone(),
            None => {
                let ws = cx.entity();
                let view = cx.new(|cx| ChatView::new(&ws, cx));
                self.ai.view.insert(view).clone()
            }
        };
        let place = StyleRefinement::default().w_full().h(px(self.chat_height() - HEAD));
        let title = if self.ai.naming {
            let field = self.draft(Key::AiTitle, "Title", window, cx);
            div().flex_1().min_w_0().px(px(8.)).child(field).into_any_element()
        } else {
            div().flex_1().min_w_0().flex().child(self.title_button(cx)).into_any_element()
        };
        let new = ui::tool("new-chat", "plus", false, true, cx)
            .debug_selector(|| "new-chat".into())
            .tip("New chat")
            .on_click(cx.listener(|this, _, window, cx| this.ai_new(window, cx)));
        let fold = ui::tool("fold-chat", "chevron-down", false, true, cx).debug_selector(|| "fold-chat".into()).tip("Hide chat").on_click(cx.listener(
            |this, _, _, cx| {
                this.ai.folded = true;
                cx.notify();
            },
        ));
        let card = div()
            .debug_selector(|| "chat".into())
            .w(px(width))
            .h(px(self.chat_height()))
            .rounded(px(18.))
            .bg(t.panel)
            .border_1()
            .border_color(t.ring)
            .shadow(t.shadow())
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(div().h(px(HEAD)).flex_none().px(px(8.)).pt(px(4.)).flex().items_center().gap(px(2.)).child(title).child(new).child(fold))
            .child(view.cached(place));
        ui::appear("chat-in", card, 10., cx)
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

    /// The chat, folded to one line above the bar.
    pub(super) fn chat_strip(&self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let empty = self.ai.chat().is_none_or(|c| c.is_empty());
        if empty && self.ai.past.is_empty() {
            return None;
        }
        let show = ui::tool("show-chat", "chevron-up", false, !empty, cx).debug_selector(|| "show-chat".into()).tip("Show chat").on_click(cx.listener(
            |this, _, _, cx| {
                this.ai.folded = false;
                this.ai.scroll.scroll_to_bottom();
                cx.notify();
            },
        ));
        let strip = ui::card(&t)
            .debug_selector(|| "chat-strip".into())
            .w(px(width.min(360.)))
            .h(px(36.))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(8.))
            .occlude()
            .child(div().flex_1().min_w_0().flex().child(self.title_button(cx)))
            .children(self.busy_words().map(|w| shimmer("strip-busy", w, 12., cx)))
            .children((!empty).then_some(show));
        Some(ui::appear("strip-in", strip, 8., cx))
    }

    fn chat_rows(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(chat) = self.ai.chat() else { return div().into_any_element() };
        let from = chat.items.len().saturating_sub(self.ai.depth);
        // A request and its answer stay together at the top.
        let items = chat.items[from..].to_vec();
        let mut rows: Vec<AnyElement> = Vec::new();
        if from > 0 {
            let more = ui::button("earlier", "Show earlier", false, cx).on_click(cx.listener(|this, _, _, cx| {
                this.ai.depth += DEPTH;
                cx.notify();
            }));
            rows.push(div().flex().justify_center().child(more).into_any_element());
        }
        let mut last: Option<Sort> = None;
        let mut i = 0;
        while i < items.len() {
            let now = sort(&items[i]);
            let gap = match (last, now) {
                (None, _) => 0.,
                (_, Sort::User) => 20.,
                (Some(Sort::User), _) => 14.,
                (Some(Sort::Tool), Sort::Tool) => 3.,
                (_, Sort::Tool) => 8.,
                _ => 12.,
            };
            let row = if now == Sort::Helper {
                let team: Vec<&Item> = items[i..].iter().take_while(|x| sort(x) == Sort::Helper).collect();
                i += team.len();
                self.team_block(&team, cx)
            } else {
                i += 1;
                self.chat_row(from + i - 1, &items[i - 1], cx)
            };
            rows.push(div().mt(px(gap)).child(row).into_any_element());
            last = Some(now);
        }
        if let Some(words) = self.busy_words() {
            rows.push(div().debug_selector(|| "working".into()).mt(px(14.)).child(working(words, cx)).into_any_element());
        }
        let t = Theme::get(cx);
        let next: Vec<String> = self.ai.run().map(|r| r.next.iter().map(|n| n.0.clone()).collect()).unwrap_or_default();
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
        div()
            .size_full()
            .relative()
            .child(ui::scrolls(div().id("chat-log"), &scroll).size_full().px(px(20.)).pt(px(6.)).pb(px(18.)).children(rows))
            .child(ui::scroll_bar(&scroll, cx))
            .into_any_element()
    }

    fn rule(&self, cx: &App) -> gpui::Div {
        div().ml(px(6.)).pl(px(16.)).border_l_1().border_color(Theme::get(cx).selected)
    }

    fn chat_row(&self, i: usize, item: &Item, cx: &mut Context<Self>) -> AnyElement {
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
                let files = (!files.is_empty()).then(|| div().mb(px(4.)).text_size(px(12.)).text_color(t.muted).child(files.join(", ")));
                let bubble = div().max_w(px(400.)).px(px(14.)).py(px(8.)).rounded(px(20.)).bg(t.bubble).text_size(px(14.)).line_height(px(21.));
                div().flex().justify_end().child(bubble.children(files).child(text.clone())).into_any_element()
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
            Item::Helper { .. } => self.team_block(&[item], cx),
            Item::Problem { text } => div()
                .flex()
                .gap(px(8.))
                .text_size(px(13.5))
                .line_height(px(21.))
                .text_color(t.danger)
                .child(div().h(px(21.)).flex().flex_none().items_center().child(ui::icon("alert", 13., t.danger)))
                .child(div().flex_1().min_w_0().child(text.clone()))
                .into_any_element(),
            Item::End { run, secs, stopped, undo } => {
                let run = *run;
                let text = if *stopped { format!("Stopped after {}", time(*secs)) } else { format!("Worked for {}", time(*secs)) };
                let back = match undo {
                    Undo::Can => Some(
                        ui::button(("undo-run", i), "Undo", false, cx)
                            .debug_selector(|| "undo-run".into())
                            .help("Takes back what this request changed. Your own changes stay.")
                            .on_click(cx.listener(move |this, _, _, cx| this.ai_undo(run, cx)))
                            .into_any_element(),
                    ),
                    Undo::Taken => Some(div().child("Undone").into_any_element()),
                    Undo::None => None,
                };
                div().flex().items_center().gap(px(10.)).text_size(px(12.5)).text_color(t.faint).child(text).children(back).into_any_element()
            }
        }
    }

    /// The agents that help, with what each does now.
    fn team_block(&self, team: &[&Item], cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows: Vec<_> = team
            .iter()
            .filter_map(|item| {
                let Item::Helper { member, task, now, state } = item else { return None };
                let doing = if *state == State::Working && !now.is_empty() { now } else { task };
                let how = match state {
                    State::Working => "",
                    State::Done => "Done",
                    State::Failed(_) => "Stopped",
                };
                let why = if let State::Failed(why) = state { why.clone() } else { task.clone() };
                Some(
                    div()
                        .id(("helper", *member))
                        .help(why)
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .text_size(px(13.5))
                        .line_height(px(22.))
                        .child(div().size(px(7.)).flex_none().rounded_full().bg(hands::color(*member)))
                        .child(div().w(px(36.)).flex_none().font_weight(FontWeight::MEDIUM).child(hands::name(*member)))
                        .child(div().flex_1().min_w_0().truncate().text_color(t.soft).child(doing.clone()))
                        .child(div().flex_none().text_size(px(12.)).text_color(t.faint).child(how)),
                )
            })
            .collect();
        let head = div().text_size(px(13.)).line_height(px(21.)).text_color(t.muted).child(count(rows.len(), "more agent"));
        div().child(head).child(self.rule(cx).mt(px(3.)).children(rows)).into_any_element()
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
    #[test]
    fn times_are_short() {
        assert_eq!(["5 s", "1 min 5 s", "2 h 1 min"].map(String::from), [super::time(5), super::time(65), super::time(7265)]);
    }
}
