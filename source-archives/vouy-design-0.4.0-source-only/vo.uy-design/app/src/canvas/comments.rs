//! Comments on the canvas: the pins, the open thread and the field for a new one.

use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{AnyElement, Context, FontWeight, MouseButton, MouseDownEvent, Window, div, prelude::*, px};
use vouy_design_core::doc::{Comment, CommentThread, NodeId, Vec2};

use crate::commands::Tool;
use crate::panels::right::Key;
use crate::theme::{MARK, Theme};
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

const PIN: f32 = 26.;
const WIDE: f32 = 290.;
const MOST: usize = 9;

#[derive(Default)]
pub struct Talk {
    pub hidden: bool,
    /// Resolved threads are in the list and on the canvas too.
    pub all: bool,
    pub open: Option<String>,
    /// Where the next comment goes, and the layer it stays on.
    pub draft: Option<(Option<NodeId>, Vec2)>,
    /// The comment that is being changed.
    pub editing: Option<String>,
}

/// How long ago a time of the document was, in a few words.
pub fn ago(time: &str, now: u64) -> String {
    let number = |a: usize, b: usize| time.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let parts = (number(0, 4), number(5, 7), number(8, 10), number(11, 13), number(14, 16), number(17, 19));
    let (Some(y), Some(m), Some(d), Some(h), Some(min), Some(s)) = parts else { return String::new() };
    if !(1..=12).contains(&m) {
        return String::new();
    }
    let march = (m + 9) % 12;
    let year = if m <= 2 { y - 1 } else { y };
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (march * 153 + 2) / 5 + d - 1 - 719_468;
    let past = now as i64 - (days * 86_400 + h * 3600 + min * 60 + s);
    match past {
        ..60 => "Just now".into(),
        60..3600 => format!("{} min ago", past / 60),
        3600..86_400 => format!("{} h ago", past / 3600),
        86_400..172_800 => "Yesterday".into(),
        172_800..604_800 => format!("{} days ago", past / 86_400),
        _ => {
            let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            format!("{d} {} {y}", names[m as usize - 1])
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Who wrote a comment. Files can hold comments without a name.
pub fn writer(c: &Comment) -> String {
    if c.author.is_empty() { "Someone".into() } else { c.author.clone() }
}

impl Workspace {
    fn author(&self) -> String {
        if self.prefs.author.is_empty() { "You".into() } else { self.prefs.author.clone() }
    }

    pub fn author_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.prefs.author != text {
            self.prefs.author = text.chars().take(100).collect();
            self.save_prefs(cx);
        }
    }

    /// The outermost layer at a point, which a comment there stays on.
    fn ground(&mut self, p: Vec2) -> Option<NodeId> {
        let page = self.ed.page();
        let mut id = self.hit(p, true)?;
        while let Some(up) = self.ed.doc.get(id)?.parent.filter(|up| *up != page) {
            id = up;
        }
        Some(id)
    }

    pub fn start_comment(&mut self, p: Vec2, cx: &mut Context<Self>) {
        self.settle(cx);
        self.close_talk(cx);
        self.talk.draft = Some((self.ground(p), p));
        self.talk.hidden = false;
        self.tool = Tool::Select;
        self.write_next(cx);
    }

    pub fn open_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        self.close_talk(cx);
        self.talk.open = Some(id.into());
        self.talk.hidden = false;
        self.write_next(cx);
    }

    /// Gives the field of the open thread the keyboard. The pins know no window, so it is looked up.
    fn write_next(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let this = cx.weak_entity();
        let handle = self.window;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.edit_field(Key::Reply, "", window, cx));
            });
        });
    }

    /// Closes the open thread or the new comment. Returns whether there was one.
    pub fn close_talk(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.talk.open.take().is_some() | self.talk.draft.take().is_some();
        self.talk.editing = None;
        self.fields.remove(&Key::Reply);
        self.fields.remove(&Key::EditComment);
        if was {
            cx.notify();
        }
        was
    }

    /// Before a press on the canvas. Whether it is swallowed because something typed would get lost.
    pub fn keeps_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let moving = self.space || self.tool == Tool::Hand;
        if moving || (self.talk.open.is_none() && self.talk.draft.is_none()) {
            return false;
        }
        if !self.draft_text(Key::Reply, cx).trim().is_empty() {
            return true;
        }
        self.close_talk(cx);
        false
    }

    pub fn send_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.draft_text(Key::Reply, cx);
        if text.trim().is_empty() {
            return;
        }
        let author = self.author();
        let done = match (self.talk.draft, self.talk.open.clone()) {
            (Some((on, at)), _) => self.ed.add_comment(on, at, &author, &text).map(Some),
            (None, Some(id)) => self.ed.reply_comment(&id, &author, &text).map(|_| None),
            _ => return,
        };
        if let Some(made) = self.check(done, cx) {
            self.talk.draft = None;
            self.talk.open = made.or(self.talk.open.take());
            self.edit_field(Key::Reply, "", window, cx);
        }
    }

    pub fn save_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(thread), Some(id)) = (self.talk.open.clone(), self.talk.editing.clone()) else { return };
        let text = self.draft_text(Key::EditComment, cx);
        let done = self.ed.edit_comment(&thread, &id, &text);
        if self.check(done, cx).is_some() {
            self.talk.editing = None;
            self.edit_field(Key::Reply, "", window, cx);
        }
    }

    pub fn pins_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.home || self.preview || self.talk.hidden {
            return None;
        }
        let t = Theme::get(cx);
        let size = self.area_size();
        // A drawing tool goes on under the pins.
        let live = matches!(self.tool, Tool::Select | Tool::Comment) && !self.space && self.gesture.is_none();
        let page = self.ed.page();
        let shown = |t: &&CommentThread| !t.resolved || self.talk.all || self.talk.open.as_ref() == Some(&t.id);
        let mut pins: Vec<AnyElement> = Vec::new();
        for thread in self.ed.threads(page).into_iter().filter(shown) {
            let at = self.view.to_screen(self.ed.thread_position(thread));
            if at.x < -PIN || at.y < -PIN || at.x > size.x + PIN || at.y > size.y + PIN {
                continue;
            }
            let open = self.talk.open.as_ref() == Some(&thread.id);
            let count = thread.messages.len();
            let label = if count > MOST { format!("{MOST}+") } else { count.to_string() };
            let (id, name) = (thread.id.clone(), thread.id.clone());
            let first = thread.messages.first().map(|m| format!("{}: {}", writer(m), short(&m.text, 80))).unwrap_or_default();
            let mark = if thread.resolved { ui::icon("check", 13., t.muted).into_any_element() } else { div().child(label).into_any_element() };
            let pin = pin(thread.resolved, open, &t)
                .id(gpui::SharedString::from(format!("pin-{name}")))
                .debug_selector(move || format!("pin-{name}"))
                .absolute()
                .left(px(at.x))
                .top(px(at.y - PIN))
                .child(mark)
                .when(live, |d| {
                    d.occlude().cursor_pointer().tip(first).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.pin_down(id.clone(), e, cx);
                        }),
                    )
                });
            pins.push(pin.into_any_element());
        }
        if let Some((_, at)) = self.talk.draft {
            let at = self.view.to_screen(at);
            pins.push(pin(false, true, &t).absolute().left(px(at.x)).top(px(at.y - PIN)).child(ui::icon("plus", 12., gpui::white())).into_any_element());
        }
        (!pins.is_empty()).then(|| div().absolute().inset_0().overflow_hidden().children(pins).into_any_element())
    }

    fn pin_down(&mut self, id: String, e: &MouseDownEvent, cx: &mut Context<Self>) {
        self.settle(cx);
        self.menu = None;
        self.picker = None;
        let Some(thread) = self.ed.doc.comments.iter().find(|t| t.id == id) else { return };
        let start = self.ed.thread_position(thread);
        self.pull(e.position, move |this, pull, step, cx| match step {
            Step::Move | Step::Drop if pull.moved => {
                let (from, to) = (this.to_page(pull.from), this.to_page(pull.at));
                let at = Vec2::new(start.x + to.x - from.x, start.y + to.y - from.y);
                let on = this.ground(at);
                let done = this.ed.preview_thread(&id, on, at);
                this.check(done, cx);
                if step == Step::Drop {
                    this.ed.commit_live();
                }
            }
            Step::Drop if this.talk.open.as_ref() == Some(&id) => {
                this.close_talk(cx);
            }
            Step::Drop => this.open_thread(&id, cx),
            _ => {}
        });
    }

    /// The open thread, or the field for a new comment, next to its pin.
    pub fn talk_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.home || self.preview || self.talk.hidden {
            return None;
        }
        let page = self.ed.page();
        let thread = self.talk.open.as_ref().and_then(|id| self.ed.threads(page).into_iter().find(|t| t.id == *id)).cloned();
        if self.talk.open.is_some() && thread.is_none() {
            // Undone, or on another page.
            self.talk.open = None;
        }
        let place = match (&thread, self.talk.draft) {
            (Some(t), _) => self.ed.thread_position(t),
            (None, Some((_, at))) => at,
            _ => return None,
        };
        let t = Theme::get(cx);
        let (at, size, free) = (self.view.to_screen(place), self.area_size(), self.free());
        let right = at.x + PIN + 8.;
        let left = if right + WIDE <= (free.x + free.w).max(free.x + WIDE) { right } else { at.x - WIDE - 8. };
        let left = left.clamp(8., (size.x - WIDE - 8.).max(8.));
        let tall = (size.y - 24.).min(420.);

        let resolved = thread.as_ref().is_some_and(|t| t.resolved);
        let hint = match &thread {
            None => "Write a comment",
            Some(_) if resolved => "Answer to open it again",
            Some(_) => "Reply",
        };
        let field = self.draft(Key::Reply, hint, window, cx);
        let ready = !self.draft_text(Key::Reply, cx).trim().is_empty();
        let send = ui::stop(div().id("send"))
            .debug_selector(|| "comment-send".into())
            .size(px(22.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if ready { t.accent } else { t.selected })
            .child(ui::icon("send", 12., if ready { t.on_accent } else { t.faint }))
            .tip("Send")
            .when(ready, |d| d.cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.send_comment(window, cx))));
        let write = ui::field_box("reply", cx).flex_none().h(px(32.)).rounded(px(10.)).pr(px(5.)).child(div().flex_1().min_w_0().child(field)).child(send);

        let head = thread.as_ref().map(|thread| {
            let (a, b) = (thread.id.clone(), thread.id.clone());
            let text = if resolved { "Resolved".to_string() } else { "Comment".to_string() };
            div()
                .flex()
                .flex_none()
                .items_center()
                .pl(px(5.))
                .child(div().flex_1().text_size(px(12.5)).text_color(t.faint).child(text))
                .child(
                    ui::tool("resolve", if resolved { "retry" } else { "check-circle" }, false, true, cx)
                        .debug_selector(|| "comment-resolve".into())
                        .tip(if resolved { "Open again" } else { "Resolve" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let done = this.ed.resolve_thread(&a, !resolved);
                            if this.check(done, cx).is_some() && !resolved && !this.talk.all {
                                this.close_talk(cx);
                                this.say("Resolved. The list of comments still has it.", false, cx);
                            }
                        })),
                )
                .child(ui::tool("delete-thread", "trash", false, true, cx).debug_selector(|| "comment-delete".into()).tip("Delete").on_click(cx.listener(
                    move |this, _, _, cx| {
                        let done = this.ed.delete_thread(&b);
                        this.check(done, cx);
                        this.close_talk(cx);
                    },
                )))
                .child(ui::tool("close-thread", "close", false, true, cx).debug_selector(|| "comment-close".into()).tip("Close").on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_talk(cx);
                        window.focus(&this.focus, cx);
                    },
                )))
        });
        let messages = thread.map(|thread| {
            let rows: Vec<_> = thread.messages.iter().enumerate().map(|(i, m)| self.message(i, &thread.id, m, window, cx)).collect();
            div().id("messages").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(2.)).children(rows)
        });
        let body = ui::float(&t)
            .id("talk")
            .debug_selector(|| "talk".into())
            .w(px(WIDE))
            .max_h(px(tall))
            .p(px(7.))
            .flex()
            .flex_col()
            .gap(px(5.))
            .rounded(px(14.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(head)
            .children(messages)
            .child(write);
        let corner = gpui::point(self.area.origin.x + px(left), self.area.origin.y + px(at.y - PIN));
        Some(gpui::anchored().position(corner).snap_to_window_with_margin(px(8.)).child(body).into_any_element())
    }

    fn message(&mut self, i: usize, thread: &str, m: &Comment, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let editing = self.talk.editing.as_ref() == Some(&m.id);
        let text = if editing {
            let field = self.draft(Key::EditComment, "Comment", window, cx);
            div().flex().pt(px(3.)).child(ui::field_box("edit-comment", cx).child(div().flex_1().min_w_0().child(field))).into_any_element()
        } else {
            div().text_size(px(12.5)).text_color(t.text).child(m.text.clone()).into_any_element()
        };
        let time = format!("{}{}", ago(&m.created, now()), if m.edited.is_some() { ", edited" } else { "" });
        let small = |id: &'static str, icon: &'static str, tip: &'static str| {
            ui::stop(div().id((id, i)))
                .debug_selector(move || format!("{id}-{i}"))
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(t.selected))
                .tip(tip)
                .child(ui::icon(icon, 12., t.muted))
        };
        let (change, old) = (m.id.clone(), m.text.clone());
        let (home, gone) = (thread.to_string(), m.id.clone());
        let tools = (!editing).then(|| {
            div()
                .absolute()
                .right(px(4.))
                .top(px(4.))
                .flex()
                .rounded(px(6.))
                .bg(t.menu)
                .opacity(0.)
                .group_hover("message", |s| s.opacity(1.))
                .child(small("message-edit", "pencil", "Edit").on_click(cx.listener(move |this, _, window, cx| {
                    this.talk.editing = Some(change.clone());
                    this.edit_field(Key::EditComment, &old, window, cx);
                })))
                // Without its first comment a thread is gone, which is what the button above does.
                .when(i > 0, |d| {
                    d.child(small("message-delete", "trash", "Delete").on_click(cx.listener(move |this, _, _, cx| {
                        let done = this.ed.delete_comment(&home, &gone);
                        this.check(done, cx);
                    })))
                })
        });
        div()
            .id(("message", i))
            .group("message")
            .relative()
            .px(px(6.))
            .py(px(5.))
            .rounded(px(8.))
            .hover(|s| s.bg(t.hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(t.soft).child(writer(m)))
                    .child(div().flex_none().text_color(t.faint).child(time)),
            )
            .child(text)
            .children(tools)
            .into_any_element()
    }
}

pub fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > most { line.chars().take(most).chain(['…']).collect() } else { line }
}

/// A round mark whose lower left corner points at the place.
fn pin(resolved: bool, open: bool, t: &Theme) -> gpui::Div {
    div()
        .size(px(PIN))
        .flex()
        .items_center()
        .justify_center()
        .rounded_tl(px(PIN / 2.))
        .rounded_tr(px(PIN / 2.))
        .rounded_br(px(PIN / 2.))
        .rounded_bl(px(3.))
        .border_2()
        .border_color(if open { t.text } else { gpui::white() })
        .bg(if resolved { t.menu } else { MARK })
        .shadow_md()
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if resolved { t.muted } else { gpui::white() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_in_words() {
        // 2026-03-01 12:00:00 UTC.
        let now = 1_772_366_400;
        for (time, told) in [
            ("2026-03-01T11:59:30Z", "Just now"),
            ("2026-03-01T12:00:30Z", "Just now"),
            ("2026-03-01T11:15:00Z", "45 min ago"),
            ("2026-03-01T03:00:00Z", "9 h ago"),
            ("2026-02-28T11:00:00Z", "Yesterday"),
            ("2026-02-25T11:00:00Z", "4 days ago"),
            ("2024-02-29T11:00:00Z", "29 Feb 2024"),
            ("2024-99-29T11:00:00Z", ""),
            ("some day", ""),
        ] {
            assert_eq!(ago(time, now), told, "{time}");
        }
    }
}
