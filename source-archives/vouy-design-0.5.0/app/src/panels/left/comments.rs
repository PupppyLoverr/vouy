//! The Comments tab: every thread of the document, and the name that goes under new ones.

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use vouy_design_core::doc::Rect;

use crate::canvas::comments::{ago, now, short, writer};
use crate::commands::{Cmd, Tool};
use crate::panels::right::Key;
use crate::theme::{MARK, Theme};
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

impl Workspace {
    pub fn comments_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let page = self.ed.page();
        let name = self.prefs.author.clone();
        let author = self.field(Key::Author, &name, window, cx);
        author.update(cx, |f, _| f.set_placeholder("Your name"));
        // The page in view comes first.
        let mut pages = self.ed.doc.pages.clone();
        pages.sort_by_key(|p| *p != page);
        let threads: Vec<_> = pages.iter().flat_map(|p| self.ed.threads(*p).into_iter().rev().map(move |t| (*p, t.clone()))).collect();
        let open = threads.iter().filter(|(_, t)| !t.resolved).count();
        let kinds = [(false, format!("Open {open}")), (true, format!("All {}", threads.len()))].map(|(all, label)| {
            ui::segment(("comments", all as usize), self.talk.all == all, cx)
                .debug_selector(|| format!("comments-{}", if all { "all" } else { "open" }))
                .aria_label(label.clone())
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.talk.all = all;
                    cx.notify();
                }))
        });
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(ui::segments(cx).children(kinds))
            .child(
                ui::tool("comments-show", if self.talk.hidden { "eye-off" } else { "eye" }, false, true, cx)
                    .ml(px(4.))
                    .debug_selector(|| "comments-show".into())
                    .cmd_tip(Cmd::Comments)
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Comments, window, cx))),
            )
            .child(
                ui::tool("comments-add", "plus", self.tool == Tool::Comment, true, cx)
                    .debug_selector(|| "comments-add".into())
                    .cmd_tip(Cmd::Pick(Tool::Comment))
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Pick(Tool::Comment), window, cx))),
            );
        let rows = threads.into_iter().filter(|(_, t)| self.talk.all || !t.resolved).enumerate().filter_map(|(i, (home, thread))| {
            let first = thread.messages.first()?;
            let on = self.talk.open.as_ref() == Some(&thread.id);
            let answers = match thread.messages.len() - 1 {
                0 => None,
                1 => Some("1 answer".to_string()),
                n => Some(format!("{n} answers")),
            };
            let elsewhere = (home != page).then(|| self.ed.doc.get(home).map(|p| p.name.clone())).flatten();
            let under = [answers, elsewhere, thread.resolved.then(|| "Resolved".into())].into_iter().flatten().collect::<Vec<_>>().join(", ");
            let id = thread.id.clone();
            Some(
                ui::stop(div().id(("thread", i)))
                    .debug_selector(|| format!("thread-{i}"))
                    .flex_none()
                    .px(px(8.))
                    .py(px(7.))
                    .flex()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.selected))
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .child(div().mt(px(5.)).size(px(7.)).flex_none().rounded_full().bg(if thread.resolved { t.faint } else { MARK }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(t.soft).child(writer(first)))
                                    .child(div().flex_none().text_size(px(11.5)).text_color(t.faint).child(ago(&first.created, now()))),
                            )
                            .child(div().line_clamp(3).text_color(if thread.resolved { t.muted } else { t.text }).child(short(&first.text, 240)))
                            .when(!under.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(t.faint).child(under))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_thread(&id, cx))),
            )
        });
        let rows: Vec<_> = rows.collect();
        let body = if rows.is_empty() {
            let (title, text) = if open == 0 && !self.talk.all && !self.ed.doc.comments.is_empty() {
                ("All done", "Every comment is resolved. They are still under All.")
            } else {
                ("No comments yet", "Press C and click on the canvas to leave a note. Notes are kept in the file.")
            };
            ui::empty_state("comment", title, text, cx)
        } else {
            div().id("threads").size_full().overflow_y_scroll().flex().flex_col().gap(px(2.)).children(rows).into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(tools)
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div()
                    .pb(px(8.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_none().pl(px(4.)).text_color(t.muted).child("Write as"))
                    .child(ui::field_box("author", cx).tip("The name under your comments").child(div().flex_1().min_w_0().child(author))),
            )
            .into_any_element()
    }

    pub fn go_to_thread(&mut self, id: &str, cx: &mut Context<Self>) {
        self.settle(cx);
        let home = self.ed.doc.pages.iter().copied().find(|p| self.ed.threads(*p).iter().any(|t| t.id == id));
        let Some(home) = home else { return };
        self.go_to_page(home, cx);
        if let Some(at) = self.ed.doc.comments.iter().find(|t| t.id == id).map(|t| self.ed.thread_position(t)) {
            // Room for the thread beside its pin.
            self.bring_into_view(Some(Rect::new(at.x - 40., at.y - 60., 380., 240.)), cx);
        }
        self.open_thread(id, cx);
    }
}
