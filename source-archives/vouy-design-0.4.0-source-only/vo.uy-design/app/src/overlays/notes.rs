//! What was changed or left out when a Figma file was opened.

use gpui::{AnyElement, ClipboardItem, Context, div, prelude::*, px};

use crate::overlays::dialogs::Dialog;
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

#[derive(Clone, Debug, PartialEq)]
pub struct Notes {
    /// The name of the file.
    pub file: String,
    pub notes: Vec<String>,
    pub fonts: Vec<String>,
    /// Layers were added to this design, which is not a new one.
    pub pasted: bool,
}

impl Notes {
    fn text(&self) -> String {
        let mut out = format!("{}\n", self.file);
        for (title, list) in [("Changed or left out", &self.notes), ("Fonts that are not installed", &self.fonts)] {
            if !list.is_empty() {
                out += &format!("\n{title}\n");
                list.iter().for_each(|line| out += &format!("- {line}\n"));
            }
        }
        out
    }
}

impl Workspace {
    pub fn notes_dialog(&self, notes: &Notes, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let part = |title: &'static str, lines: &[String]| {
            let line = |text: &String| {
                div()
                    .flex()
                    .gap(px(9.))
                    .child(div().mt(px(8.)).size(px(4.)).flex_none().rounded_full().bg(t.faint))
                    .child(div().flex_1().min_w_0().child(text.clone()))
            };
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .text_size(px(12.5))
                .text_color(t.soft)
                .child(div().text_color(t.muted).text_size(px(12.5)).child(title))
                .children(lines.iter().map(line).collect::<Vec<_>>())
        };
        let copied = notes.text();
        let room = (self.area.size.height - px(230.)).max(px(140.)).min(px(420.));
        let (title, about) = if notes.pasted {
            ("Pasted from Figma", format!("{} were added to this design. Nothing was sent anywhere.", notes.file))
        } else {
            ("Opened from Figma", format!("{} is a new design now. The Figma file itself is not changed, and nothing was sent anywhere.", notes.file))
        };
        self.sheet(460., title, cx)
            .child(div().text_size(px(12.5)).text_color(t.muted).child(about))
            .child(
                div()
                    .id("notes")
                    .debug_selector(|| "notes".into())
                    .max_h(room)
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .when(!notes.notes.is_empty(), |d| d.child(part("Changed or left out", &notes.notes)))
                    .when(!notes.fonts.is_empty(), |d| {
                        let hint = "Another font is drawn in their place. Install them and start the app again to see the texts as they were.";
                        d.child(part("Fonts that are not installed", &notes.fonts).child(div().text_color(t.faint).text_size(px(12.5)).child(hint)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui::button("notes-copy", "Copy the list", false, cx).debug_selector(|| "notes-copy".into()).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                            this.say("Copied the list.", false, cx);
                        },
                    )))
                    .child(
                        ui::button("notes-ok", "OK", true, cx)
                            .debug_selector(|| "notes-ok".into())
                            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                    ),
            )
            .into_any_element()
    }

    pub fn show_notes(&mut self, cx: &mut Context<Self>) {
        if let Some(notes) = self.file.notes.clone() {
            self.dialog = Some(Dialog::Notes(notes));
            cx.notify();
        }
    }
}
