//! The style of text.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;

use crate::panels::right::bind::Slot;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, Tips, pair, row, section};
use crate::workspace::Workspace;

impl Workspace {
    pub fn text_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let family = match self.style(|s| s.font_family.clone()) {
            Common::One(f) => f,
            _ => "Mixed".into(),
        };
        let weight = name_of(&WEIGHTS, self.style(|s| s.font_weight));
        let italic = self.style(|s| s.italic) == Common::One(true);
        let line = self.style(|s| s.decoration);
        let case = self.style(|s| s.case);
        let align = self.layer_style(|s| s.align_h);
        let sides = self.layer_style(|s| s.align_v);
        let resize = self.common(|n| match &n.kind {
            NodeKind::Text(t) => Some(t.auto_resize),
            _ => None,
        });
        let mark = |id: &'static str, letter: &'static str, on: bool, tip: String| ui::word(id, letter, on, cx).px(px(0.)).w(px(27.)).justify_center().tip(tip);
        let under = line == Common::One(TextDecoration::Underline);
        let strike = line == Common::One(TextDecoration::Strikethrough);
        let marks = div()
            .flex()
            .flex_1()
            .justify_between()
            .child(
                ui::tool("italic", "italic", italic, true, cx)
                    .tip(mark_tip("Italic", "I"))
                    .on_click(cx.listener(move |this, _, _, cx| this.change_style(cx, |s| s.italic = !italic))),
            )
            .child(mark("underline", "U", under, mark_tip("Underline", "U")).underline().on_click(cx.listener(move |this, _, _, cx| {
                this.change_style(cx, |s| s.decoration = if under { TextDecoration::None } else { TextDecoration::Underline })
            })))
            .child(mark("strike", "S", strike, "Strikethrough".into()).line_through().on_click(cx.listener(move |this, _, _, cx| {
                this.change_style(cx, |s| s.decoration = if strike { TextDecoration::None } else { TextDecoration::Strikethrough })
            })));
        let mut rows = vec![
            row(vec![self.choose(Choice::Font, family, "Font", cx)]),
            pair(
                self.bindable(Slot::Weight, self.choose(Choice::Weight, weight, "Weight", cx), cx),
                self.num(Prop::FontSize, "st-text", "Text size", window, cx),
                None,
            ),
            pair(
                self.num(Prop::LineHeight, "line-height", "Line height. Empty follows the font.", window, cx),
                self.num(Prop::LetterSpacing, "letter-spacing", "Letter spacing", window, cx),
                None,
            ),
            pair(
                self.icons(
                    "align-h",
                    align,
                    &[
                        (TextAlignH::Left, "text-left", "Align left"),
                        (TextAlignH::Center, "text-center", "Align center"),
                        (TextAlignH::Right, "text-right", "Align right"),
                        (TextAlignH::Justified, "text-justify", "Justify"),
                    ],
                    |this, v, cx| this.change_paragraph(cx, move |s| s.align_h = v),
                    cx,
                ),
                self.icons(
                    "align-v",
                    sides,
                    &[
                        (TextAlignV::Top, "text-top", "Align to the top"),
                        (TextAlignV::Center, "text-middle", "Align to the middle"),
                        (TextAlignV::Bottom, "text-bottom", "Align to the bottom"),
                    ],
                    |this, v, cx| this.change_paragraph(cx, move |s| s.align_v = v),
                    cx,
                ),
                None,
            ),
            pair(
                self.icons(
                    "resize",
                    resize,
                    &[
                        (TextAutoResize::WidthAndHeight, "pad-x", "As wide as the text"),
                        (TextAutoResize::Height, "pad-y", "As tall as the text"),
                        (TextAutoResize::None, "st-box", "Fixed size"),
                    ],
                    |this, v, cx| {
                        this.change(cx, |n| {
                            if let NodeKind::Text(t) = &mut n.kind {
                                t.auto_resize = v;
                            }
                        })
                    },
                    cx,
                ),
                marks.into_any_element(),
                None,
            ),
        ];
        let used = case != Common::One(TextCase::default()) || self.type_is_special();
        rows.extend(self.bind_row(Slot::Words, cx));
        let head = div().flex().gap(px(1.)).child(ui::more("Text", used, cx)).child(self.style_button(StyleProperty::Text, cx));
        if used || ui::shows_more("Text", cx) {
            rows.push(row(vec![self.choose(Choice::Case, name_of(&CASES, case), "Letter case", cx)]));
            rows.extend(self.type_rows(window, cx));
        }
        section("Text", Some(head.into_any_element()), rows, cx)
    }

    /// Alignment belongs to the whole layer, so it also applies while only some characters are selected.
    pub fn change_paragraph(&mut self, cx: &mut Context<Self>, f: impl Fn(&mut TextStyle)) {
        self.change(cx, |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                f(&mut t.style);
                t.runs.iter_mut().for_each(|r| f(&mut r.style));
            }
        });
    }

    pub fn font_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _t = Theme::get(cx);
        let typed = self.fields.get(&Key::Search).map(|(f, _)| f.read(cx).text().to_lowercase()).unwrap_or_default();
        let search = self.field(Key::Search, &typed, window, cx);
        search.update(cx, |f, _| f.set_placeholder("Search fonts"));
        let current = self.style(|s| s.font_family.clone());
        let names = self.fonts.get_or_insert_with(vouy_design_core::render::available_families);
        let mut found: Vec<String> = names.iter().filter(|n| typed.is_empty() || n.to_lowercase().contains(&typed)).cloned().collect();
        found.truncate(200);
        let rows = found.into_iter().enumerate().map(|(i, name)| {
            let family = name.clone();
            ui::menu_row(("font", i), name.clone(), None, current == Common::One(name), true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let family = family.clone();
                this.change_style(cx, |s| s.font_family = family.clone());
            }))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui::search_box("font-search", search, cx))
            .child(div().id("fonts").max_h(px(340.)).overflow_y_scroll().flex().flex_col().children(rows))
            .into_any_element()
    }

    /// Ctrl+B, Ctrl+I and Ctrl+U while text is edited.
    pub fn toggle_mark(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            "b" => {
                let on = self.style(|s| s.font_weight >= 600) == Common::One(true);
                self.change_style(cx, |s| s.font_weight = if on { 400 } else { 700 });
            }
            "i" => {
                let on = self.style(|s| s.italic) == Common::One(true);
                self.change_style(cx, |s| s.italic = !on);
            }
            _ => {
                let on = self.style(|s| s.decoration) == Common::One(TextDecoration::Underline);
                self.change_style(cx, |s| s.decoration = if on { TextDecoration::None } else { TextDecoration::Underline });
            }
        }
    }
}

fn mark_tip(name: &str, key: &str) -> String {
    format!("{name}  {}{key}", if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" })
}
