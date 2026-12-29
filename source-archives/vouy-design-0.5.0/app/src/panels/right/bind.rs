//! Variables in the inspector: the button and the chip of a field, the list to choose from, and the modes of a layer.

use gpui::{AnyElement, App, ClickEvent, Context, Div, SharedString, Stateful, Window, div, point, prelude::*, px};
use vouy_design_core::doc::{NodeId, NodeKind, VariableKind, VariableValue, stored_property};

use super::{Common, Key, Prop};
use crate::overlays::menus::Menu;
use crate::overlays::picker::{Target, swatch};
use crate::panels::left::variables::{leaf, value_text};
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

/// A property of the selection that can follow a variable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Num(Prop),
    Paint(Target),
    Weight,
    Words,
    Shown,
}

impl Slot {
    /// The names of the property in the document. Some fields stand for two or four of them.
    fn keys(self) -> Vec<String> {
        const CORNERS: [&str; 4] = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"];
        const SIDES: [&str; 4] = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
        let of = |list: &[&str]| list.iter().map(|k| k.to_string()).collect();
        match self {
            Slot::Num(prop) => match prop {
                Prop::W => of(&["width"]),
                Prop::H => of(&["height"]),
                Prop::Opacity => of(&["opacity"]),
                Prop::Radius => of(&CORNERS),
                Prop::Corner(i) => of(CORNERS.get(i as usize..=i as usize).unwrap_or_default()),
                Prop::Gap => of(&["itemSpacing"]),
                Prop::RowGap => of(&["counterAxisSpacing"]),
                Prop::PadX => of(&[SIDES[1], SIDES[3]]),
                Prop::PadY => of(&[SIDES[0], SIDES[2]]),
                Prop::Pad(i) => of(SIDES.get(i as usize..=i as usize).unwrap_or_default()),
                Prop::FontSize => of(&["fontSize"]),
                Prop::LineHeight => of(&["lineHeight"]),
                Prop::LetterSpacing => of(&["letterSpacing"]),
                Prop::StrokeWeight => of(&["strokeWeight"]),
                _ => Vec::new(),
            },
            Slot::Paint(Target::Fill(i)) => vec![format!("fills/{i}")],
            Slot::Paint(Target::Stroke(i)) => vec![format!("strokes/{i}")],
            Slot::Paint(_) => Vec::new(),
            Slot::Weight => of(&["fontWeight"]),
            Slot::Words => of(&["characters"]),
            Slot::Shown => of(&["visible"]),
        }
    }

    fn kind(self) -> VariableKind {
        match self {
            Slot::Paint(_) => VariableKind::Color,
            Slot::Words => VariableKind::String,
            Slot::Shown => VariableKind::Boolean,
            _ => VariableKind::Number,
        }
    }

    /// The name of a new variable for it.
    fn label(self) -> &'static str {
        match self {
            Slot::Num(Prop::W) => "Width",
            Slot::Num(Prop::H) => "Height",
            Slot::Num(Prop::Opacity) => "Opacity",
            Slot::Num(Prop::Radius | Prop::Corner(_)) => "Radius",
            Slot::Num(Prop::Gap | Prop::RowGap) => "Gap",
            Slot::Num(Prop::PadX | Prop::PadY | Prop::Pad(_)) => "Padding",
            Slot::Num(Prop::FontSize) => "Text size",
            Slot::Num(Prop::LineHeight) => "Line height",
            Slot::Num(Prop::LetterSpacing) => "Letter spacing",
            Slot::Num(Prop::StrokeWeight) => "Stroke width",
            Slot::Num(_) => "Number",
            Slot::Paint(_) => "Color",
            Slot::Weight => "Weight",
            Slot::Words => "Text",
            Slot::Shown => "Visible",
        }
    }

    fn id(self) -> String {
        format!("bind-{self:?}")
    }
}

impl Workspace {
    /// The variable that all selected layers follow here.
    pub fn bound(&self, slot: Slot) -> Option<String> {
        let keys = slot.keys();
        if keys.is_empty() || self.ed.doc.variables.is_empty() {
            return None;
        }
        let of = |n: &vouy_design_core::doc::Node| {
            let first = n.variables.bindings.get(&keys[0])?;
            keys[1..].iter().all(|k| n.variables.bindings.get(k) == Some(first)).then(|| first.clone())
        };
        self.common(|n| Some(of(n))).one().flatten().filter(|id| self.ed.doc.variables.contains_key(id))
    }

    fn can_bind(&self, slot: Slot) -> bool {
        let keys = slot.keys();
        if keys.is_empty() || self.text.is_some() {
            return false;
        }
        let ids = self.ed.editable_selection();
        ids.first().is_some_and(|id| {
            let have = self.ed.bindable(*id);
            keys.iter().all(|k| have.contains(k))
        })
    }

    /// Puts the small variable button at the end of a field. It shows while the pointer is over the field.
    pub fn with_bind_button(&self, field: Stateful<Div>, slot: Slot, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.can_bind(slot) {
            return field;
        }
        // The opacity of a color stands at the end of the same field.
        let right = if matches!(slot, Slot::Paint(_)) { 52. } else { 2. };
        field.relative().group("bind").child(div().absolute().right(px(right)).top(px(3.)).child(self.bind_button(slot, true, cx)))
    }

    fn bind_button(&self, slot: Slot, hides: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = Theme::get(cx);
        let id = slot.id();
        let open = self.menu.is_some_and(|(m, _)| m == Menu::Bind(slot));
        ui::stop(div().id(SharedString::from(id.clone())))
            .debug_selector(move || id)
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .bg(t.panel)
            .when(hides && !open, |d| d.opacity(0.).group_hover("bind", |s| s.opacity(1.)))
            .tip("Use a variable")
            .child(div().size_full().rounded(px(6.)).flex().items_center().justify_center().hover(|s| s.bg(t.hover)).child(ui::icon("variable", 13., t.soft)))
            .on_click(cx.listener(move |this, e, window, cx| {
                cx.stop_propagation();
                this.open_bind(slot, e, window, cx);
            }))
    }

    /// A control that is no field, with the variable button over it, or the chip in its place.
    pub fn bindable(&self, slot: Slot, control: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        if let Some(id) = self.bound(slot) {
            return self.chip(slot, &id, None, slot.label(), cx);
        }
        if !self.can_bind(slot) {
            return control;
        }
        let button = div().absolute().right(px(20.)).top(px(4.)).child(self.bind_button(slot, true, cx));
        div().flex_1().min_w_0().flex().relative().group("bind").child(control).child(button).into_any_element()
    }

    /// A line for a property that has no field of its own. It shows once there is a variable that fits.
    pub fn bind_row(&self, slot: Slot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let bound = self.bound(slot);
        if bound.is_none() && !(self.can_bind(slot) && self.ed.doc.variables.values().any(|v| v.kind == slot.kind())) {
            return None;
        }
        let label = if slot == Slot::Words { "Words" } else { "Visible" };
        let control = match bound {
            Some(id) => div().w(gpui::relative(0.6)).flex().child(self.chip(slot, &id, None, label, cx)).into_any_element(),
            None => self.bind_button(slot, false, cx).into_any_element(),
        };
        Some(div().h(px(ui::LINE)).flex().items_center().child(div().flex_1().text_color(t.muted).child(label)).child(control).into_any_element())
    }

    /// The name of the variable in place of the value. A click changes it, the button at the end lets go of it.
    fn chip(&self, slot: Slot, id: &str, mark: Option<AnyElement>, tip: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let v = self.ed.doc.variables.get(id);
        let name = v.map(|v| v.name.clone()).unwrap_or_default();
        let node = self.ed.top_selection().first().copied().unwrap_or(self.ed.page());
        let value = self.ed.doc.resolve_variable(node, id).map(|v| value_text(&v)).unwrap_or_default();
        let tip = format!("{}: {name}, {value}", tip.trim_end_matches('.'));
        let select = format!("chip-{slot:?}");
        let end = format!("unbind-{slot:?}");
        ui::field_box(SharedString::from(select.clone()), cx)
            .debug_selector(move || select)
            .relative()
            .group("bind")
            .px(px(5.))
            .gap(px(5.))
            .cursor_pointer()
            .tip(tip)
            .children(mark)
            .child(
                div().flex_1().min_w_0().flex().child(
                    div()
                        .min_w_0()
                        .h(px(18.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .bg(t.selected)
                        .child(div().min_w_0().truncate().text_size(px(12.5)).text_color(t.text).child(leaf(&name).to_string())),
                ),
            )
            .child(
                ui::stop(div().id(SharedString::from(end.clone())))
                    .debug_selector(move || end)
                    .absolute()
                    .right(px(2.))
                    .top(px(3.))
                    .size(px(20.))
                    .rounded(px(6.))
                    .bg(t.panel)
                    .opacity(0.)
                    .group_hover("bind", |s| s.opacity(1.))
                    .tip("Stop using the variable. The value stays.")
                    .child(
                        div()
                            .size_full()
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(t.hover))
                            .child(ui::icon("unlink", 12., t.soft)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.unbind_slot(slot, cx);
                    })),
            )
            .on_click(cx.listener(move |this, e, window, cx| this.open_bind(slot, e, window, cx)))
            .into_any_element()
    }

    /// The chip in place of a number field.
    pub fn bound_number(&self, key: Key, prop: Prop, icon: &'static str, tip: &'static str, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The bar above the selection has no room for a name.
        if matches!(key, Key::Bar(_)) {
            return None;
        }
        let slot = Slot::Num(prop);
        let id = self.bound(slot)?;
        let t = Theme::get(cx);
        let mark = match icon.chars().count() {
            0 => None,
            1 | 2 => Some(div().w(px(12.)).flex_none().text_size(px(11.5)).text_color(t.faint).child(icon).into_any_element()),
            _ => Some(ui::icon(icon, 13., t.faint).into_any_element()),
        };
        Some(self.chip(slot, &id, mark, tip, cx))
    }

    pub fn bound_paint(&self, target: Target, cx: &mut Context<Self>) -> Option<AnyElement> {
        let slot = Slot::Paint(target);
        let id = self.bound(slot)?;
        let mark = swatch(self.paint_of(target).as_ref(), 17., cx).into_any_element();
        Some(self.chip(slot, &id, Some(mark), "Color", cx))
    }

    /// The button in the color picker.
    pub fn picker_variable(&self, target: Target, cx: &mut Context<Self>) -> Option<AnyElement> {
        let button = |cx: &App| ui::tool("picker-variable", "variable", false, true, cx).size(px(28.)).debug_selector(|| "picker-variable".into());
        if target == Target::Variable {
            let cell = self.vars.cell.clone()?;
            let open = cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.close_picker(cx);
                this.open_follow(cell.clone(), e, window, cx);
            });
            return Some(button(cx).tip("Follow another variable").on_click(open).into_any_element());
        }
        let slot = Slot::Paint(target);
        self.can_bind(slot).then(|| {
            let open = cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.close_picker(cx);
                this.open_bind(slot, e, window, cx);
            });
            button(cx).tip("Use a variable").on_click(open).into_any_element()
        })
    }

    fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.ed.commit_live();
        self.picker = None;
    }

    pub fn open_bind(&mut self, slot: Slot, e: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.commit_field();
        self.open_menu(Menu::Bind(slot), e, cx);
        self.start_list(window, cx);
    }

    /// "=" typed in a number field asks for a variable.
    pub fn bind_from_field(&mut self, key: Key, prop: Prop, cx: &mut Context<Self>) {
        let slot = Slot::Num(prop);
        if !self.can_bind(slot) {
            return;
        }
        let at = self.fields.get(&key).and_then(|(f, _)| f.read(cx).place()).map(|b| point(b.left() - px(20.), b.bottom() + px(8.)));
        let Some(at) = at else { return };
        self.edited = None;
        self.ed.cancel_live();
        let (this, handle) = (cx.weak_entity(), self.window);
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = Some((Menu::Bind(slot), at));
                    this.start_list(window, cx);
                });
            });
        });
    }

    pub fn bind_slot(&mut self, slot: Slot, id: &str, cx: &mut Context<Self>) {
        self.end_text(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.one_step(|ed| slot.keys().iter().try_for_each(|key| ed.bind(&ids, key, id)));
        self.check(done, cx);
    }

    pub fn unbind_slot(&mut self, slot: Slot, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.one_step(|ed| slot.keys().iter().try_for_each(|key| ed.unbind(&ids, key)));
        self.check(done, cx);
    }

    /// What the property of the first layer holds, as the value of a variable.
    fn slot_value(&self, slot: Slot) -> Option<VariableValue> {
        let id = *self.ed.editable_selection().first()?;
        match stored_property(self.ed.doc.get(id)?, slot.keys().first()?)? {
            VariableValue::Number(v) if slot == Slot::Num(Prop::Opacity) => Some(VariableValue::Number((v * 100.).round())),
            value => Some(value),
        }
    }

    pub fn bind_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((Menu::Bind(slot), _)) = self.menu else { return div().into_any_element() };
        let ids = self.ed.editable_selection();
        let (Some(first), Some(key)) = (ids.first(), slot.keys().first().cloned()) else { return div().into_any_element() };
        let fits: Vec<_> = self.ed.variables_for(*first, &key).into_iter().cloned().collect();
        let now = self.bound(slot);
        let none = match slot.kind() {
            VariableKind::Color => "No color variables yet",
            VariableKind::Number => "No number variables yet",
            VariableKind::String => "No text variables yet",
            VariableKind::Boolean => "No switches yet",
        };
        let list = self.variable_list(fits, now.clone(), none, window, cx);
        let typed = self.draft_text(Key::BindSearch, cx).trim().to_string();
        let make = (now.is_none() && self.slot_value(slot).is_some()).then(|| {
            let label = if typed.is_empty() { "New variable from this value".to_string() } else { format!("New variable \"{typed}\"") };
            ui::menu_row("bind-new", label, None, false, true, cx)
                .debug_selector(|| "bind-new".into())
                .on_click(cx.listener(|this, _, _, cx| this.make_from_field(cx)))
        });
        let end = now.map(|_| {
            ui::menu_row("bind-end", "Stop using the variable", None, false, true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.unbind_slot(slot, cx);
            }))
        });
        let t = Theme::get(cx);
        let line = (make.is_some() || end.is_some()).then(|| div().h(px(1.)).flex_none().mx(px(9.)).my(px(4.)).bg(t.hover));
        div().flex().flex_col().child(list).children(line).children(make).children(end).into_any_element()
    }

    /// Makes a variable of what the field shows and binds the field to it, as one step.
    pub fn make_from_field(&mut self, cx: &mut Context<Self>) {
        let Some((Menu::Bind(slot), _)) = self.menu else { return };
        let Some(value) = self.slot_value(slot) else { return };
        let typed = self.draft_text(Key::BindSearch, cx).trim().to_string();
        self.menu = None;
        self.settle(cx);
        let ids = self.ed.editable_selection();
        let home = self.open_collection().map(|c| c.id.clone());
        let name = if typed.is_empty() { slot.label().to_string() } else { typed };
        let made = self.ed.one_step(|ed| {
            let home = match home {
                Some(id) => id,
                None => ed.add_variable_collection("Variables")?,
            };
            let id = ed.add_variable(&home, &name, slot.kind(), Some(value))?;
            slot.keys().iter().try_for_each(|key| ed.bind(&ids, key, &id))?;
            Ok(id)
        });
        if let Some(id) = self.check(made, cx) {
            let name = self.ed.doc.variables.get(&id).map(|v| v.name.clone()).unwrap_or(name);
            self.say(format!("Made the variable {name}."), false, cx);
        }
    }

    // Modes

    fn mode_layers(&self) -> Vec<NodeId> {
        if self.ed.top_selection().is_empty() { vec![self.ed.page()] } else { self.ed.editable_selection() }
    }

    fn in_instance(&self, id: NodeId) -> bool {
        let mut at = self.ed.doc.get(id).and_then(|n| n.parent);
        while let Some(n) = at.and_then(|id| self.ed.doc.get(id)) {
            if matches!(n.kind, NodeKind::Instance { .. }) {
                return true;
            }
            at = n.parent;
        }
        false
    }

    /// Which mode the page or the selected layers show, for each collection that has more than one.
    pub fn mode_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let ids = self.mode_layers();
        let many: Vec<(usize, String, String)> = {
            let all = self.ed.variable_collections();
            all.iter().enumerate().filter(|(_, c)| c.modes.len() > 1).map(|(i, c)| (i, c.id.clone(), c.name.clone())).collect()
        };
        if many.is_empty() || ids.is_empty() || ids.iter().any(|id| self.in_instance(*id)) {
            return None;
        }
        let rows = many.into_iter().map(|(i, id, name)| {
            let (own, shown) = self.modes_of(&ids, &id);
            let text = match (own, shown) {
                (Common::One(Some(_)), Common::One(mode)) => mode,
                (Common::One(None), Common::One(mode)) => format!("Auto ({mode})"),
                _ => "Mixed".into(),
            };
            let button = ui::select(("layer-mode", i), text, "The mode this shows, with everything in it", cx)
                .debug_selector(|| format!("layer-mode-{i}"))
                .on_click(cx.listener(move |this, e, _, cx| this.open_menu(Menu::Mode(i as u16), e, cx)));
            row(vec![div().w(gpui::relative(0.38)).flex_none().truncate().text_color(t.muted).child(name).into_any_element(), button.into_any_element()])
        });
        let rows = rows.collect();
        Some(section("Variable modes", None, rows, cx))
    }

    /// The mode chosen on the layers themselves, and the name of the one they show.
    fn modes_of(&self, ids: &[NodeId], collection: &str) -> (Common<Option<String>>, Common<String>) {
        fn all_same<T: PartialEq>(mut values: impl Iterator<Item = T>) -> Common<T> {
            let Some(first) = values.next() else { return Common::None };
            if values.all(|v| v == first) { Common::One(first) } else { Common::Mixed }
        }
        let own = all_same(ids.iter().map(|id| self.ed.doc.get(*id).and_then(|n| n.variables.modes.get(collection).cloned())));
        let name = |id: &NodeId| {
            let mode = self.ed.variable_mode(*id, collection)?;
            self.ed.doc.variable_collections.get(collection)?.modes.iter().find(|m| m.id == mode).map(|m| m.name.clone())
        };
        (own, all_same(ids.iter().map(|id| name(id).unwrap_or_default())))
    }

    pub fn mode_menu(&mut self, at: u16, cx: &mut Context<Self>) -> AnyElement {
        let Some(coll) = self.ed.variable_collections().get(at as usize).map(|c| (*c).clone()) else { return div().into_any_element() };
        let ids = self.mode_layers();
        let own = self.modes_of(&ids, &coll.id).0;
        let auto = if ids == [self.ed.page()] { "Auto, the default mode" } else { "Auto, as around it" };
        let modes = std::iter::once((None, auto.to_string())).chain(coll.modes.iter().map(|m| (Some(m.id.clone()), m.name.clone())));
        let rows = modes.enumerate().map(|(i, (mode, name))| {
            let id = coll.id.clone();
            ui::menu_row(("layer-mode-choice", i), name, None, own == Common::One(mode.clone()), true, cx)
                .debug_selector(|| format!("mode-choice-{i}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let ids = this.mode_layers();
                    let done = this.ed.set_variable_mode(&ids, &id, mode.as_deref());
                    this.check(done, cx);
                }))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }
}
