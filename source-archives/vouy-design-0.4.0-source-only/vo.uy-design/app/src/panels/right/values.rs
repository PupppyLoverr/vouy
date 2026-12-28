//! Reading, changing and showing the values of the selected layers.

use super::relative::Typed;
use gpui::{AnyElement, Context, MouseButton, MouseDownEvent, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::edit_each;
use vouy_design_core::engine::edit::Edit;
use vouy_design_core::ops::{Placement, place_in};

use super::bind::Slot;
use super::*;
use crate::overlays::menus::Menu;
use crate::overlays::picker::Target;
use crate::theme::Theme;
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

/// Reads a hex colour, and whether it names the opacity too, as `#F008` and `#FF000080` do.
fn hex(text: &str) -> Option<(Color, bool)> {
    Some((Color::from_hex(text)?, matches!(text.trim_start_matches('#').len(), 4 | 8)))
}

impl Workspace {
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.ed.top_selection().into_iter().filter_map(|id| self.ed.doc.get(id))
    }

    pub fn common<T: PartialEq>(&self, f: impl Fn(&Node) -> Option<T>) -> Common<T> {
        let mut found = Common::None;
        for node in self.nodes() {
            match (f(node), &found) {
                (None, Common::None) => {}
                (Some(v), Common::None) => found = Common::One(v),
                (Some(v), Common::One(old)) if v == *old => {}
                _ => return Common::Mixed,
            }
        }
        found
    }

    /// The style at the caret, or of the selected layers.
    pub fn style<T: PartialEq>(&self, f: impl Fn(&TextStyle) -> T) -> Common<T> {
        match self.text.as_ref().and_then(|t| t.current_style(&self.ed)) {
            Some(style) => Common::One(f(&style)),
            None => self.layer_style(f),
        }
    }

    pub fn layer_style<T: PartialEq>(&self, f: impl Fn(&TextStyle) -> T) -> Common<T> {
        self.common(|n| match &n.kind {
            NodeKind::Text(t) => Some(f(&t.style)),
            _ => None,
        })
    }

    pub fn read(&self, prop: Prop) -> Common<f32> {
        let place = |f: fn(&Placement) -> Option<f32>| self.common(|n| self.ed.position_of(n.id).ok().and_then(|p| f(&p)));
        match prop {
            Prop::X => place(|p| p.x),
            Prop::Y => place(|p| p.y),
            Prop::W => place(|p| p.w),
            Prop::H => place(|p| p.h),
            Prop::Rotation => place(|p| p.rotation),
            Prop::Proto(num) => self.read_proto(num),
            Prop::Motion(num) => self.read_motion(num),
            Prop::PaintOpacity(target @ Target::Veil(_)) => self.color_of(target).map_or(Common::None, |c| Common::One(c.a * 100.)),
            Prop::FontSize | Prop::LineHeight | Prop::LetterSpacing if self.text.is_some() => match self.style(|s| prop.read_style(s)) {
                Common::One(Some(v)) => Common::One(v),
                _ => Common::None,
            },
            // Sides or corners that differ have no single number.
            Prop::PadX | Prop::PadY | Prop::Radius => match self.common(|n| prop.read(n)) {
                Common::None => Common::Mixed,
                one => one,
            },
            _ => self.common(|n| prop.read(n)),
        }
    }

    pub fn write(&mut self, prop: Prop, value: impl Fn(Option<f32>) -> f32) {
        match prop {
            Prop::Proto(num) => return self.write_proto(num, value),
            Prop::Motion(num) => return self.write_motion(num, value),
            Prop::PaintOpacity(Target::Veil(spot)) => {
                self.ed.cancel_live();
                let Some(color) = self.color_of(Target::Veil(spot)) else { return };
                return self.live_veil(spot, color.with_alpha((value(Some(color.a * 100.)) / 100.).clamp(0., 1.)));
            }
            _ => {}
        }
        if matches!(prop, Prop::FontSize | Prop::LineHeight | Prop::LetterSpacing)
            && let Some(text) = &mut self.text
        {
            text.style(&mut self.ed, |s| {
                let old = prop.read_style(s);
                prop.write_style(s, value(old));
            });
            return;
        }
        let ids = self.ed.editable_selection();
        if prop.placement(0.).is_some() {
            let old: Vec<Option<f32>> = {
                self.ed.cancel_live();
                let now = |this: &mut Self, id: &NodeId| this.ed.position_of(*id).ok().and_then(|p| [p.x, p.y, p.w, p.h, p.rotation][place_index(prop)]);
                self.seeing(|this| ids.iter().map(|id| now(this, id)).collect())
            };
            self.ed.preview(|doc, ed| {
                for (id, old) in ids.iter().zip(old) {
                    if let Some(p) = prop.placement(value(old)) {
                        place_in(doc, ed, *id, &p);
                    }
                }
            });
            return;
        }
        self.live(&ids, |n| {
            let old = prop.read(n);
            prop.write(n, value(old));
        });
    }

    pub fn live(&mut self, ids: &[NodeId], mut f: impl FnMut(&mut Node)) {
        self.ed.preview(|doc: &mut Document, ed: &mut Edit| edit_each(doc, ed, ids, &mut f));
    }

    /// Changes the selected layers as one undo step.
    pub fn change(&mut self, cx: &mut Context<Self>, f: impl FnMut(&mut Node)) {
        self.end_text(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.edit_nodes(&ids, f);
        self.check(done, cx);
    }

    /// Changes the style of the selected characters, or of whole text layers.
    pub fn change_style(&mut self, cx: &mut Context<Self>, f: impl Fn(&mut TextStyle)) {
        if let Some(text) = &mut self.text {
            text.style(&mut self.ed, &f);
            cx.notify();
            return;
        }
        self.change(cx, |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                f(&mut t.style);
                t.runs.iter_mut().for_each(|r| f(&mut r.style));
            }
        });
    }

    // Fields

    pub fn field_changed(&mut self, key: Key, text: &str, cx: &mut Context<Self>) {
        match key {
            Key::Num(prop) | Key::Bar(prop) if text.ends_with('=') => self.bind_from_field(key, prop, cx),
            Key::Num(prop) | Key::Bar(prop) => {
                // Values that are only half typed must not flicker on the canvas.
                if let Some(v) = Typed::read(text, prop).filter(|v| *v != Typed::Is(0.) || !matches!(prop, Prop::W | Prop::H | Prop::FontSize)) {
                    if self.text.is_some() && !matches!(prop, Prop::FontSize | Prop::LineHeight | Prop::LetterSpacing) {
                        return;
                    }
                    // An open text changes at once and not as a preview, so a change could add up.
                    if self.text.is_some() && !matches!(v, Typed::Is(_)) {
                        return;
                    }
                    if self.edited != Some(key) {
                        self.style_before = self.read(prop).one();
                    }
                    self.write(prop, |old| v.of(old));
                    self.edited = Some(key);
                }
            }
            Key::Hex(target) => {
                if let Some((c, alpha)) = hex(text).filter(|_| matches!(text.trim_start_matches('#').len(), 6 | 8)) {
                    self.set_color(target, c, alpha, true, cx);
                    self.edited = Some(key);
                }
            }
            Key::PickerHex => {
                if let Some((c, alpha)) = hex(text).filter(|_| matches!(text.trim_start_matches('#').len(), 6 | 8)) {
                    self.pick_hex(c, alpha, cx);
                    self.edited = Some(key);
                }
            }
            Key::Palette => self.look_up(text),
            _ => {}
        }
    }

    /// Takes back what the field did. An open text keeps everything else that was typed.
    pub fn field_cancelled(&mut self, key: Key) {
        let live = self.edited.take() == Some(key);
        if self.text.is_none() {
            self.ed.cancel_live();
        } else if let Some(prop) = key.prop()
            && live
        {
            let before = self.style_before.unwrap_or(0.);
            self.write(prop, |_| before);
        }
    }

    pub fn field_done(&mut self, key: Key, text: &str, cx: &mut Context<Self>) {
        match key {
            Key::Num(prop) | Key::Bar(prop) => {
                let live = self.edited.take() == Some(key);
                if text.is_empty() && prop.may_be_empty() && self.read(prop).any() {
                    self.write(prop, |_| 0.);
                } else if let Some(v) = Typed::read(text, prop) {
                    if live || !matches!(v, Typed::Is(_)) || (self.read(prop) != Common::One(v.of(None)) && shown(self.read(prop), prop) != text) {
                        self.end_text_unless_style(prop, cx);
                        self.write(prop, |old| v.of(old));
                    }
                } else if live {
                    // What was typed before it stopped being a number must not stay.
                    self.edited = Some(key);
                    self.field_cancelled(key);
                }
                self.commit_field();
            }
            Key::Hex(target) => {
                let live = self.edited.take() == Some(key);
                match hex(text) {
                    Some((c, alpha)) if live || self.color_of(target).is_some_and(|old| old.to_hex() != c.to_hex() || alpha) => {
                        self.set_color(target, c, alpha, true, cx);
                    }
                    None if live => self.ed.cancel_live(),
                    _ => {}
                }
                self.commit_field();
            }
            Key::PickerHex => {
                let live = self.edited.take() == Some(key);
                match hex(text) {
                    Some((c, alpha)) if self.picked_hex().is_some_and(|old| old != c.to_hex() || alpha) => self.pick_hex(c, alpha, cx),
                    None if live => {
                        self.ed.cancel_live();
                        self.reread_pick();
                    }
                    _ => {}
                }
                self.commit_field();
            }
            Key::PickerAlpha => {
                if let Some(v) = parse(text)
                    && self.picked_hex().is_some()
                {
                    self.pick_alpha(v / 100., cx);
                }
                self.commit_field();
            }
            Key::Exact(what) => {
                self.exact_done(what, text, cx);
                self.commit_field();
            }
            Key::ArrowLabel => self.label_arrow(text, cx),
            Key::Part(part) => self.part_done(part, text, cx),
            Key::Proto(field) => self.proto_typed(field, text, cx),
            Key::Site(field) => self.site_typed(field, text, cx),
            Key::ExportSize(_) | Key::ExportSuffix(_) => self.preset_typed(key, text, cx),
            Key::DocName => {
                if std::mem::take(&mut self.naming) && !text.is_empty() && text != self.ed.doc.name {
                    self.rename_document(text, cx);
                }
            }
            Key::VarValue => self.value_typed(text, cx),
            Key::VarName => self.name_typed(text, cx),
            Key::StyleName => {
                if let Some(style) = self.naming_style.take() {
                    self.menu = None;
                    if !text.is_empty() {
                        let done = self.ed.rename_style(&style, text);
                        self.check(done, cx);
                    }
                }
            }
            Key::Author => self.author_typed(text, cx),
            Key::LayerName => {
                if let Some(id) = self.renaming.take()
                    && self.ed.doc.get(id).is_some_and(|n| n.name != text)
                {
                    let done = self.ed.rename(id, text);
                    self.check(done, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Text sessions keep their preview until they end, so only other previews are committed here.
    pub fn commit_field(&mut self) {
        if self.text.is_none() {
            self.ed.commit_live();
        }
    }

    pub fn end_text_unless_style(&mut self, prop: Prop, cx: &mut Context<Self>) {
        if !matches!(prop, Prop::FontSize | Prop::LineHeight | Prop::LetterSpacing) {
            self.end_text(cx);
        }
    }

    pub fn field_step(&mut self, key: Key, text: &str, by: f32, cx: &mut Context<Self>) {
        if let Key::Exact(what) = key {
            self.exact_step(what, text, by, cx);
            return;
        }
        let Some(prop) = key.prop() else { return };
        self.end_text_unless_style(prop, cx);
        self.commit_field();
        self.edited = None;
        let typed = parse(text);
        self.write(prop, |old| typed.or(old).unwrap_or(0.) + by);
        self.commit_field();
        let now = shown(self.read(prop), prop);
        if let Some((field, _)) = self.fields.get(&key) {
            field.clone().update(cx, |f, cx| f.sync(&now, cx));
        }
    }

    /// A number with its label. Dragging on the label changes the value.
    pub fn num(&mut self, prop: Prop, icon: &'static str, tip: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.number_field(Key::Num(prop), prop, icon, tip, window, cx)
    }

    pub fn number_field(&mut self, key: Key, prop: Prop, icon: &'static str, tip: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(chip) = self.bound_number(key, prop, icon, tip, cx) {
            return chip;
        }
        let value = shown(self.read(prop), prop);
        let field = self.field(key, &value, window, cx);
        field.update(cx, |f, _| f.set_name(tip));
        if prop.may_be_empty() {
            field.update(cx, |f, _| f.set_placeholder("Auto"));
        }
        let t = Theme::get(cx);
        let mark = if icon.chars().count() <= 2 {
            div().text_size(px(11.5)).text_color(t.faint).child(icon).into_any_element()
        } else {
            ui::icon(icon, 13., t.faint).into_any_element()
        };
        let label = div()
            .id("label")
            .debug_selector(|| format!("label-{key:?}"))
            .h_full()
            .w(px(22.))
            .ml(px(-6.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .child(mark)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.scrub(prop, e.position, cx);
                }),
            );
        ui::field_box(SharedString::from(format!("{key:?}")), cx)
            .gap(px(2.))
            .tip(tip)
            .when(!icon.is_empty(), |d| d.child(label))
            .child(div().flex_1().min_w_0().child(field))
            .when(!prop.unit().is_empty(), |d| d.child(div().flex_none().text_size(px(11.5)).text_color(t.faint).child(prop.unit())))
            .map(|d| self.with_bind_button(d, Slot::Num(prop), cx))
            .into_any_element()
    }

    /// Changes a number while the pointer moves sideways: by ones, by tens with Shift, by tenths with Alt.
    pub fn scrub(&mut self, prop: Prop, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.end_text_unless_style(prop, cx);
        self.commit_field();
        let before = self.read(prop).one();
        // The style of open text has no original to start from, so it always works from this value.
        let typing = self.text.is_some();
        self.pull(at, move |this, pull, step, cx| {
            let by = (pull.travel * 10.).round() / 10.;
            match step {
                Step::Move => {
                    this.write(prop, |old| {
                        let value = if typing { before } else { old }.unwrap_or(0.) + by;
                        if pull.fine { (value * 10.).round() / 10. } else { value.round() }
                    });
                    cx.notify();
                }
                Step::Cancel if typing => this.write(prop, |_| before.unwrap_or(0.)),
                _ => {}
            }
        });
    }

    /// A slider for a number of the selected layers.
    pub fn num_slider(&self, prop: Prop, range: std::ops::RangeInclusive<f32>, step: f32, cx: &mut Context<Self>) -> AnyElement {
        ui::slider(
            SharedString::from(format!("slide-{prop:?}")),
            self.read(prop).one(),
            range,
            step,
            move |this, v, cx| {
                this.write(prop, |_| v);
                cx.notify();
            },
            cx,
        )
        .into_any_element()
    }

    /// A button that shows the current value and opens the list of the others.
    pub fn choose(&self, choice: Choice, value: impl Into<SharedString>, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        ui::select(SharedString::from(format!("{choice:?}")), value, tip, cx)
            .debug_selector(|| format!("choose-{choice:?}"))
            .on_click(cx.listener(move |this, e, _, cx| {
                if choice == Choice::Font
                    && let Some((field, _)) = this.fields.get(&Key::Search)
                {
                    field.clone().update(cx, |f, cx| f.sync("", cx));
                }
                this.open_menu(Menu::Choose(choice), e, cx);
            }))
            .into_any_element()
    }

    /// One icon out of a few, such as the text alignment.
    pub fn icons<T: Copy + PartialEq + 'static>(
        &self,
        name: &'static str,
        value: Common<T>,
        list: &[(T, &'static str, &'static str)],
        set: impl Fn(&mut Self, T, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::get(cx);
        let at = list.iter().position(|(v, ..)| value == Common::One(*v));
        let knob = ui::knob(SharedString::from(format!("{name}-knob")), at, list.len(), px(6.), t.selected);
        let items = list.iter().enumerate().map(|(i, (v, icon, tip))| {
            let on = value == Common::One(*v);
            let v = *v;
            ui::segment((name, i), false, cx)
                .relative()
                .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
                .debug_selector(|| format!("{name}-{i}"))
                .tip(*tip)
                .child(ui::icon(icon, 13., if on { t.text } else { t.muted }))
                .on_click(cx.listener(move |this, _, _, cx| set(this, v, cx)))
        });
        let items: Vec<_> = items.collect();
        ui::segments(cx).children(knob).children(items).into_any_element()
    }
}
