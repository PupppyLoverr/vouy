//! Settings, Glide. The page is there while the Glide beta is on.

use gpui::{Anchor, AnyElement, Context, IntoElement, SharedString, anchored, deferred, div, prelude::*, px};

use crate::app::VouyApp;
use crate::config::{self, GlideSight};
use crate::i18n::tr;
use crate::theme::Theme;
use crate::ui::{button, chip, menu_item, toggle};

impl VouyApp {
    pub(crate) fn page_glide(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![self.heading("Glide", "Choose how Glide listens, sees and works on your computer.", cx)];

        let model = self.glide_model_picker(cx);
        let thinking = self.glide.thinking_mode;
        out.push(self.group(
            "Model",
            vec![
                self.row(tr("Model"), Some(tr("Automatic picks a quick one, and a stronger one when it is stuck.")), model, cx).into_any_element(),
                self.row(
                    tr("Thinking"),
                    Some(tr("Slower, but better at hard tasks.")),
                    toggle("glide-thinking", thinking, cx).on_click(cx.listener(move |app, _, _, cx| app.set_glide_thinking(!thinking, cx))).into_any_element(),
                    cx,
                )
                .into_any_element(),
            ],
            cx,
        ));

        let voice = config::glide_voice();
        out.push(self.group(
            "Voice",
            vec![
                self.row(
                    tr("Listen when Glide opens"),
                    Some(tr("When off, type or turn on the microphone in the panel.")),
                    toggle("glide-voice", voice, cx).on_click(cx.listener(move |app, _, _, cx| app.set_glide_voice(!voice, cx))).into_any_element(),
                    cx,
                )
                .into_any_element(),
            ],
            cx,
        ));

        let control = config::computer_use_enabled();
        out.push(self.group(
            "Screen",
            vec![
                self.row(
                    tr("Computer use"),
                    Some(tr("Lets Glide and your chats see and use open apps.")),
                    toggle("glide-computer", control, cx).on_click(cx.listener(move |app, _, _, cx| app.set_computer_use(!control, cx))).into_any_element(),
                    cx,
                )
                .into_any_element(),
                div()
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        self.row(
                            tr("Pictures of the screen"),
                            Some(tr("Without pictures, Glide works from the names of buttons and fields. Games and drawings need pictures.")),
                            div().into_any_element(),
                            cx,
                        )
                        .w_full(),
                    )
                    // Below the text, because the choices are long in some languages.
                    .child(self.glide_sight_choices(cx))
                    .into_any_element(),
            ],
            cx,
        ));

        // The chat is read from disk only once Glide opens.
        let empty = self.glide.turns.is_empty() && crate::db::pref("glide_chat").is_none_or(|c| c["turns"].as_array().is_none_or(|t| t.is_empty()));
        let clear = if empty {
            div().into_any_element()
        } else {
            button("glide-new-chat", tr("New chat"), false, cx).on_click(cx.listener(|app, _, _, cx| app.new_glide_chat(cx))).into_any_element()
        };
        let about = tr(if empty { "The chat with Glide is empty now." } else { "Clears the chat with Glide and stops what it is doing." });
        out.push(self.group("Chat", vec![self.row(tr("Start over"), Some(about), clear, cx).into_any_element()], cx));
        out
    }

    fn glide_sight_choices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let now = config::glide_sight();
        div().flex().flex_none().p(px(3.)).gap(px(2.)).rounded(px(10.)).bg(t.hover).children(config::GLIDE_SIGHT.map(|(key, label, value)| {
            let on = now == value;
            div()
                .id(SharedString::from(format!("glide-sight-{key}")))
                .h(px(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { t.text } else { t.muted })
                .when(on, |d| d.bg(t.selected))
                .hover(|s| s.text_color(t.text))
                .child(tr(label))
                .on_click(cx.listener(move |app, _, _, cx| {
                    config::set_glide_sight(key);
                    // A task that already watches would go on with the old choice.
                    if app.glide.busy && value != GlideSight::Open {
                        app.stop_glide_run(cx);
                    }
                    cx.notify();
                }))
        }))
    }

    fn glide_model_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let open = self.menu.as_deref() == Some("glide-model");
        let saved = config::glide_model();
        let models = self.glide_model_choices();
        let current = match &saved {
            Some(id) => crate::brand::model_name(id),
            None => tr("Automatic"),
        };
        let menu = open.then(|| {
            let mut items = vec![menu_item("glide-model-auto", tr("Automatic"), saved.is_none(), cx).on_click(cx.listener(|app, _, _, cx| app.use_glide_model(None, cx))).into_any_element()];
            for (i, (id, name)) in models.into_iter().enumerate() {
                let on = saved.as_ref() == Some(&id);
                items.push(menu_item(("glide-model", i), name, on, cx).on_click(cx.listener(move |app, _, _, cx| app.use_glide_model(Some(id.clone()), cx))).into_any_element());
            }
            let list = div()
                .id("menu-glide-model")
                .min_w(px(220.))
                .max_h(px(360.))
                .overflow_y_scroll()
                .p(px(5.))
                .rounded(px(16.))
                .bg(t.menu)
                .occlude()
                .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                    app.menu = None;
                    cx.notify();
                }))
                .children(items);
            deferred(anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(div().pt(px(6.)).child(list))).priority(1)
        });
        div()
            .relative()
            .child(chip("chip-glide-model", current, open, cx).on_click(cx.listener(move |app, _, _, cx| {
                app.menu = (!open).then(|| "glide-model".into());
                cx.notify();
            })))
            .children(menu)
            .into_any_element()
    }
}
