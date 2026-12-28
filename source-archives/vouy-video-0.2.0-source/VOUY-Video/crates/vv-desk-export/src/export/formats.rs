//! The first column: what kind of file it becomes.

use gpui::{AnyElement, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};
use vv_core::model::Sequence;

use super::plan::{self, Format, GROUPS, OWN, SHORT, display, facts, presets_of, short};
use super::{Export, OWN_PRESETS};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{Item, Place, button, control_context, h, icon, item, key_focus, open_menu, outline, presses, tip, v};
use crate::{forms, prefs};

impl Export {
    /// One format with the mark of a choice. Shift or Ctrl adds it to the ones that are chosen.
    fn format_row(&self, f: Option<Format>, name: String, fact: String, about: SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let on = match &f {
            Some(f) => !self.other && self.formats.iter().any(|x| x.id == f.id),
            None => self.other,
        };
        let id: gpui::ElementId = SharedString::from(format!("format {}", f.as_ref().map_or("other", |f| &f.id))).into();
        let (focus, by_key) = key_focus(&id, window, cx);
        let own = f.clone().filter(|f| f.id.starts_with("own:"));
        let me = cx.entity();
        s.body
            .on(h())
            .id(id)
            .relative()
            .w_full()
            .h(s.h_row)
            .px(px(8.))
            .gap(px(8.))
            .rounded(R_BTN)
            .when(on, |d| d.bg(t.raise))
            .hover(|s| s.bg(if on { t.hover } else { t.raise }))
            .key_context(control_context())
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |e, ev: &ClickEvent, _, cx| {
                if !presses(ev) {
                    return;
                }
                match &f {
                    Some(f) => e.take(f.clone(), ev.modifiers().secondary(cx) || ev.modifiers().shift, cx),
                    None => e.change(cx, |e| (e.other, e.more) = (true, false)),
                }
            }))
            .when(!about.is_empty(), |d| d.tooltip(tip(about, None)))
            .when_some(own, |d, f| {
                d.on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    let (a, b, f, id) = (me.clone(), me.clone(), f.clone(), f.id.clone());
                    let items: Vec<Item> = vec![
                        item("Rename", move |window, cx| {
                            let (a, f) = (a.clone(), f.clone());
                            forms::ask("Rename your format", "Name", &f.name.clone(), "Rename", window, cx, move |name, _, cx| {
                                let mut all = Self::own(cx);
                                if let Some(x) = all.iter_mut().find(|x| x.id == f.id) {
                                    (x.id, x.name) = (format!("own:{name}"), name.clone());
                                }
                                prefs::set(cx, |p| p.remember(OWN_PRESETS, all));
                                a.update(cx, |e, cx| {
                                    e.change(cx, |e| {
                                        for x in e.formats.iter_mut().filter(|x| x.id == f.id) {
                                            (x.id, x.name) = (format!("own:{name}"), name.clone());
                                        }
                                    })
                                });
                            })
                        })
                        .icon("pencil")
                        .into(),
                        Item::Line,
                        item("Delete", move |_, cx| b.update(cx, |e, cx| e.remove_preset(&id, cx))).icon("trash").danger().into(),
                    ];
                    open_menu(Place::At(e.position), items, window, cx);
                })
            })
            .child(icon(if on { "circle-dot" } else { "circle" }, 16., if on { t.text } else { t.dim }))
            .child(div().flex_1().min_w_0().truncate().text_color(if on { t.text } else { t.dim }).child(name))
            .child(crate::ui::fact_type(&fact, s.label).on(div()).flex_none().text_color(t.faint).child(fact))
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
            .into_any_element()
    }

    pub(super) fn formats_part(&self, q: &Sequence, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let set = &q.settings;
        let mut rows: Vec<AnyElement> = vec![];
        for (id, _, _, fact) in SHORT {
            if let Some(f) = short(id, set) {
                let name = f.name.clone();
                let about = SharedString::from(facts(&f, set));
                rows.push(self.format_row(Some(f), name, fact.into(), about, window, cx));
            }
        }
        // What was chosen among all formats stays in sight here.
        for f in self.formats.iter().filter(|f| short(&f.id, set).is_none()) {
            rows.push(self.format_row(Some(f.clone()), display(f), plan::codec_name(&f.settings), facts(f, set).into(), window, cx));
        }
        rows.push(self.format_row(None, "For another editor".into(), "XML, EDL".into(), "Writes the timeline and not the film".into(), window, cx));
        v().children(rows).into_any_element()
    }

    /// Every format by what it is for, and the ones the person saved.
    pub(super) fn all_formats(&self, q: &Sequence, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let own = Self::own(cx);
        let title = |name: &'static str, first: bool| s.label.on(div()).px(px(8.)).pb(px(2.)).when(!first, |d| d.pt(s.gap_rows)).text_color(t.dim).child(name);
        let mut rows: Vec<AnyElement> = vec![title("Your own", true).into_any_element()];
        if own.is_empty() {
            rows.push(s.label.on(div()).px(px(8.)).text_color(t.faint).child("None yet. Change the file on the right and keep it here.").into_any_element());
        }
        for f in own {
            let about = facts(&f, &q.settings).into();
            rows.push(self.format_row(Some(f.clone()), f.name.clone(), plan::codec_name(&f.settings), about, window, cx));
        }
        rows.push(
            h().px(px(2.))
                .child(button("keep", "Keep this format").ghost().icon("plus").off(self.other.then(|| "A timeline is not a format to keep".into())).on_click(cx.listener(|e, _, window, cx| e.save_preset(window, cx))))
                .into_any_element(),
        );
        for group in 0..OWN {
            rows.push(title(GROUPS[group].0, false).into_any_element());
            for p in presets_of(group) {
                let f = Format::from(p);
                let fact = plan::codec_name(&f.settings);
                rows.push(self.format_row(Some(f.clone()), display(&f), fact, p.about.into(), window, cx));
            }
        }
        v().children(rows).into_any_element()
    }
}
