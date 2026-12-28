//! Main components, their variants and properties, and what an instance does with them.

use gpui::{AnyElement, ClickEvent, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::EditResult;
use vouy_design_core::doc::*;
use vouy_design_core::ops::{ComponentProperty, InstanceProperty, is_web_link};

use crate::commands::Cmd;
use crate::overlays::menus::Menu;
use crate::panels::left::layers::{layer_icon, layer_title};
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, LINE, Tips, section};
use crate::workspace::Workspace;

/// The text fields of components. Numbers are places in the list of properties of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKey {
    /// A text property of the selected instances.
    Text(u16),
    /// The value of a variant in a variant property.
    Variant(u16),
    /// The name of a property.
    Name(u16),
    /// The default of a text property.
    Default(u16),
    /// One value of a variant property.
    Option(u16, u16),
    Description,
    Link,
    /// The search field of the component list.
    Find,
}

/// The lists that components need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Another component for the selected instances.
    Swap,
    /// The value of a property of the selected instances.
    Value(u16),
    /// The value of the selected variant in a variant property.
    Variant(u16),
    /// The default of a property.
    Default(u16),
    /// The components a swap property suggests.
    Suggested(u16),
    /// What can be done with a property.
    Property(u16),
    Add,
    /// The property that decides about a field of a layer: whether it shows, its text, its component.
    Bind(OverrideField),
}

impl Part {
    pub fn width(self) -> f32 {
        match self {
            Part::Swap | Part::Suggested(_) => 260.,
            Part::Value(_) | Part::Default(_) => 240.,
            Part::Bind(_) | Part::Add => 230.,
            Part::Variant(_) | Part::Property(_) => 180.,
        }
    }
}

/// A line break has no place in a field of one line, so it is shown as a sign.
const BREAK: &str = "↵";

fn in_one_line(text: &str) -> String {
    text.replace('\n', BREAK)
}

fn in_lines(text: &str) -> String {
    text.replace(BREAK, "\n")
}

/// The value that means yes, when a variant property is a switch in all but name.
fn on_value(options: &[String]) -> Option<(usize, usize)> {
    let [a, b] = options else { return None };
    let (x, y) = (a.to_lowercase(), b.to_lowercase());
    let pairs = [("true", "false"), ("on", "off"), ("yes", "no")];
    pairs.iter().find_map(|(yes, no)| match (x.as_str(), y.as_str()) {
        (a, b) if (a, b) == (*yes, *no) => Some((0, 1)),
        (a, b) if (a, b) == (*no, *yes) => Some((1, 0)),
        _ => None,
    })
}

pub fn kind_icon(kind: &PropKind) -> &'static str {
    match kind {
        PropKind::Boolean => "eye",
        PropKind::Text => "st-text",
        PropKind::Variant { .. } => "variants",
        PropKind::InstanceSwap { .. } => "swap",
    }
}

fn labelled(label: impl Into<SharedString>, control: AnyElement, cx: &gpui::App) -> gpui::Div {
    let t = Theme::get(cx);
    let label: SharedString = label.into();
    div()
        .min_h(px(LINE))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().id(SharedString::from(format!("label-{label}"))).w(px(84.)).flex_none().truncate().text_color(t.muted).tip(label.clone()).child(label))
        .child(div().flex_1().min_w_0().flex().items_center().child(control))
}

impl Workspace {
    /// The set of a component, or the component itself.
    pub fn owner_of(&self, component: NodeId) -> NodeId {
        variant_set(&self.ed.doc, component).unwrap_or(component)
    }

    /// The component or set in the selection that can be edited here.
    pub fn chosen_component(&self) -> Option<&Node> {
        let [id] = self.ed.top_selection()[..] else { return None };
        self.ed.doc.get(id).filter(|n| matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)))
    }

    /// The properties of the selected component.
    pub fn own_properties(&self) -> Vec<ComponentProperty> {
        self.chosen_component().and_then(|n| self.ed.component_properties(n.id).ok()).unwrap_or_default()
    }

    /// The properties the selected instances have in common, with `None` where their values differ.
    pub fn shared_properties(&self) -> Vec<(InstanceProperty, Option<PropValue>)> {
        let ids = self.ed.top_selection();
        let Some((first, rest)) = ids.split_first() else { return Vec::new() };
        let owner = |id: &NodeId| self.ed.doc.get(*id).and_then(instance_component).map(|c| self.owner_of(c));
        if owner(first).is_none() || rest.iter().any(|id| owner(id) != owner(first)) {
            return Vec::new();
        }
        let others: Vec<Vec<InstanceProperty>> = rest.iter().map(|id| self.ed.instance_properties(*id).unwrap_or_default()).collect();
        let list = self.ed.instance_properties(*first).unwrap_or_default();
        list.into_iter()
            .map(|mut p| {
                let same: Vec<&InstanceProperty> = others.iter().filter_map(|o| o.iter().find(|q| q.name == p.name)).collect();
                let value = same.iter().all(|q| q.value == p.value).then(|| p.value.clone());
                p.changed |= same.iter().any(|q| q.changed);
                (p, value)
            })
            .collect()
    }

    pub fn can_be_variant(&self, id: NodeId) -> bool {
        self.ed.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Component(_))) && variant_set(&self.ed.doc, id).is_none()
    }

    /// Whether an instance has changes that its main component can take.
    pub fn can_push(&self, id: NodeId) -> bool {
        let here = self.ed.main_component(id).is_ok_and(|m| m.library.is_none());
        here && !self.in_an_instance(id) && self.ed.instance_changes(id).is_ok_and(|c| c.iter().any(|c| c.field.is_some()))
    }

    pub fn go_to_main(&mut self, cx: &mut Context<Self>) {
        let [id] = self.ed.top_selection()[..] else { return };
        let main = self.ed.main_component(id);
        let Some(main) = self.check(main, cx) else { return };
        match main.page {
            Some(page) => self.go_to_layer(page, main.id, cx),
            None => self.hint("This component comes from a library. Open the library file to change it.", cx),
        }
    }

    pub fn component_name(&self, id: NodeId) -> String {
        let name = |id: NodeId| self.ed.doc.get(id).map(|n| n.name.clone());
        match variant_set(&self.ed.doc, id) {
            Some(set) => name(set).unwrap_or_default(),
            None => name(id).unwrap_or_else(|| "Missing component".into()),
        }
    }

    pub fn component_sections(&mut self, nodes: &[Node], window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if nodes.iter().all(|n| matches!(n.kind, NodeKind::Instance { .. })) {
            out.push(self.instance_section(nodes, window, cx));
        } else if self.can(Cmd::CombineVariants) {
            let t = Theme::get(cx);
            let text = "Put them in one set. Instances then switch between them.";
            let rows = vec![
                div().text_size(px(12.5)).text_color(t.faint).child(text).into_any_element(),
                self.part_act("combine", "Combine as variants", "variants", Cmd::CombineVariants, cx),
            ];
            out.push(section("Components", None, rows, cx));
        }
        let [node] = nodes else { return out };
        if matches!(node.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_)) {
            out.push(self.main_section(node, window, cx));
            out.push(self.about_section(node, window, cx));
        }
        out.extend(self.bind_section(node, cx));
        out
    }

    /// A button with an icon that runs a command. Its tooltip has the full name.
    fn part_act(&self, name: &'static str, label: &'static str, icon: &'static str, cmd: Cmd, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let on = self.can(cmd);
        ui::stop(div().id(name))
            .debug_selector(move || name.into())
            .flex_1()
            .min_w_0()
            .h(px(LINE))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(8.))
            .bg(t.field)
            .text_color(t.text)
            .child(ui::icon(icon, 13., t.muted))
            .child(div().truncate().child(label))
            .cmd_tip(cmd)
            .when(!on, |d| d.opacity(0.4))
            .when(on, |d| d.cursor_pointer().hover(|s| s.bg(t.selected)).on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
            .into_any_element()
    }

    /// A button that shows a value and opens one of the lists here.
    fn pick_part(&self, part: Part, value: impl Into<SharedString>, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        ui::select(SharedString::from(format!("{part:?}")), value, tip, cx)
            .debug_selector(move || format!("part-{part:?}"))
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| this.open_part(part, e, cx)))
            .into_any_element()
    }

    pub fn open_part(&mut self, part: Part, e: &ClickEvent, cx: &mut Context<Self>) {
        self.finish_field(cx);
        // The search of the last list is over.
        self.fields.remove(&Key::Part(PartKey::Find));
        self.open_menu(Menu::Choose(Choice::Part(part)), e, cx);
    }

    fn part_field(&mut self, key: PartKey, value: &str, empty: &'static str, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let field = self.field(Key::Part(key), &in_one_line(value), window, cx);
        field.update(cx, |f, _| f.set_placeholder(empty));
        ui::field_box(SharedString::from(format!("{key:?}")), cx).debug_selector(move || format!("field-{key:?}")).child(div().flex_1().min_w_0().child(field))
    }

    // An instance

    fn instance_section(&mut self, nodes: &[Node], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let mains: Vec<Option<NodeId>> = nodes.iter().map(instance_component).collect();
        let live = |id: &Option<NodeId>| id.filter(|id| self.ed.doc.get(*id).is_some()).map(|id| self.owner_of(id));
        let main = live(&mains[0]);
        let same = mains.iter().all(|m| live(m) == main);
        let name = match main {
            _ if !same => "Mixed".into(),
            Some(id) => self.component_name(id),
            None => "Missing component".to_string(),
        };
        let go = ui::tool("go-main", "component", false, self.can(Cmd::MainComponent), cx)
            .debug_selector(|| "go-main".into())
            .cmd_tip(Cmd::MainComponent)
            .when(self.can(Cmd::MainComponent), |d| d.on_click(cx.listener(|this, _, window, cx| this.run(Cmd::MainComponent, window, cx))));
        let swap = self.pick_part(Part::Swap, name, "Use another component here", cx);
        let mut rows = vec![div().flex().items_center().gap(px(4.)).child(swap).child(go).into_any_element()];
        let from = (nodes.len() == 1).then(|| self.ed.library_line(nodes[0].id)).flatten();
        if let Some(line) = &from {
            rows.push(div().text_size(px(12.5)).text_color(t.faint).child(line.clone()).into_any_element());
        }
        if main.is_none() {
            let text = "The main component was deleted. The instance keeps how it looked.";
            rows.push(div().text_size(px(12.5)).text_color(t.faint).child(text).into_any_element());
        }
        let about = main.filter(|_| same).and_then(|id| self.ed.doc.get(id)).map(|n| (n.component.description.clone(), n.component.link.clone()));
        if let Some((text, link)) = about.filter(|(text, link)| !text.is_empty() || !link.is_empty()) {
            let link = Some(link).filter(|l| is_web_link(l));
            rows.push(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(t.muted).child(if text.is_empty() { "Documentation".into() } else { text }))
                    .children(link.map(|link| self.link_button(link, cx)))
                    .into_any_element(),
            );
        }
        for (i, (prop, value)) in self.shared_properties().into_iter().enumerate() {
            rows.push(self.property_value_row(i as u16, prop, value, window, cx));
        }
        if let [node] = nodes {
            rows.extend(self.change_rows(node.id, cx));
        }
        let mut last = vec![self.part_act("detach", "Detach", "unlink", Cmd::Detach, cx)];
        if main.is_some() {
            last.insert(0, self.part_act("reset-all", "Reset all", "retry", Cmd::ResetInstance, cx));
        }
        rows.push(ui::row(last));
        if self.can(Cmd::PushChanges) {
            rows.push(self.part_act("push", "Push to main component", "component", Cmd::PushChanges, cx));
        }
        section(if nodes.len() > 1 { "Instances" } else { "Instance" }, None, rows, cx)
    }

    fn link_button(&self, link: String, cx: &mut Context<Self>) -> AnyElement {
        ui::tool("open-link", "external", false, true, cx)
            .debug_selector(|| "open-link".into())
            .tip(format!("Open {link}"))
            .on_click(move |_, _, cx| cx.open_url(&link))
            .into_any_element()
    }

    /// One property of the selected instances with the control that fits it.
    fn property_value_row(&mut self, i: u16, prop: InstanceProperty, value: Option<PropValue>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mixed = || "Mixed".to_string();
        let name = prop.name.clone();
        let control = match (&prop.kind, &value) {
            (PropKind::Boolean, value) => {
                let on = match value {
                    Some(PropValue::Bool(on)) => Some(*on),
                    _ => None,
                };
                self.value_switch(i, on, PropValue::Bool(on != Some(true)), name.clone(), cx)
            }
            (PropKind::Variant { options }, value) => {
                let now = match value {
                    Some(PropValue::Variant(v)) => Some(v.clone()),
                    _ => None,
                };
                match on_value(options) {
                    Some((yes, no)) => {
                        let on = now.map(|now| now == options[yes]);
                        self.value_switch(i, on, PropValue::Variant(options[if on == Some(true) { no } else { yes }].clone()), name.clone(), cx)
                    }
                    None => self.pick_part(Part::Value(i), now.unwrap_or_else(mixed), "Choose a variant", cx),
                }
            }
            (PropKind::Text, value) => {
                let (text, empty) = match value {
                    Some(PropValue::Text(text)) => (text.clone(), "Empty"),
                    _ => (String::new(), "Mixed"),
                };
                self.part_field(PartKey::Text(i), &text, empty, window, cx).into_any_element()
            }
            (PropKind::InstanceSwap { .. }, value) => {
                let shown = match value {
                    Some(PropValue::Instance(id)) => self.component_name(*id),
                    _ => mixed(),
                };
                self.pick_part(Part::Value(i), shown, "Choose a component", cx)
            }
        };
        let reset = prop.changed.then(|| {
            let name = name.clone();
            ui::tool(("reset-value", i as usize), "retry", false, true, cx)
                .debug_selector(move || format!("reset-value-{i}"))
                .tip("Back to the default")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settle(cx);
                    let ids = this.ed.top_selection();
                    let done = this.ed.reset_instance_property(&ids, &name);
                    this.check(done, cx);
                }))
        });
        labelled(prop.name, control, cx).children(reset).into_any_element()
    }

    fn value_switch(&self, i: u16, on: Option<bool>, next: PropValue, name: String, cx: &mut Context<Self>) -> AnyElement {
        let switch = ui::toggle(("value-switch", i as usize), on, cx).aria_label(name.clone()).debug_selector(move || format!("value-switch-{i}")).on_click(
            cx.listener(move |this, _, _, cx| {
                this.set_value(&name, next.clone(), cx);
            }),
        );
        div().flex_1().flex().justify_end().child(switch).into_any_element()
    }

    pub fn set_value(&mut self, name: &str, value: PropValue, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.ed.top_selection();
        let done = self.ed.set_instance_property(&ids, name, value);
        self.check(done, cx);
    }

    /// The changes of an instance, each with a button that takes it back.
    fn change_rows(&mut self, id: NodeId, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let changes = self.ed.instance_changes(id).unwrap_or_default();
        if changes.is_empty() {
            return Vec::new();
        }
        let t = Theme::get(cx);
        let open = !self.changes_folded;
        let head = ui::stop(div().id("changes"))
            .role(gpui::Role::Button)
            .aria_label(format!("Changes of this instance: {}", changes.len()))
            .aria_expanded(open)
            .debug_selector(|| "changes".into())
            .h(px(LINE))
            .flex()
            .items_center()
            .gap(px(7.))
            .cursor_pointer()
            .text_color(t.muted)
            .hover(|s| s.text_color(t.text))
            .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
            .child(div().flex_1().child(if changes.len() == 1 { "1 change".to_string() } else { format!("{} changes", changes.len()) }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.changes_folded = !this.changes_folded;
                cx.notify();
            }));
        let mut rows = vec![head.into_any_element()];
        if !open {
            return rows;
        }
        const MOST: usize = 40;
        let more = changes.len().saturating_sub(MOST);
        let list = changes.into_iter().take(MOST).enumerate().map(|(i, change)| {
            let layer = change.layer;
            let icon = self.ed.doc.get(layer).map(layer_icon).unwrap_or("layers");
            let (field, property) = (change.field, change.property.clone());
            let can = field.is_some() || property.is_some();
            let text = ui::stop(div().id(("change", i)))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.))
                .cursor_pointer()
                .child(ui::icon(icon, 13., t.faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py(px(3.))
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(12.5)).text_color(t.soft).child(in_one_line(&change.text)))
                        .child(div().truncate().text_size(px(11.5)).text_color(t.faint).child(change.layer_name.clone())),
                )
                .help("Select the layer")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settle(cx);
                    this.ed.select([layer]);
                    cx.notify();
                }));
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(16.))
                .child(text)
                .when(can, |d| {
                    d.child(
                        ui::tool(("change-reset", i), "retry", false, true, cx)
                            .debug_selector(move || format!("change-reset-{i}"))
                            .tip("Take back this change")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settle(cx);
                                let done: EditResult = match (field, &property) {
                                    (Some(field), _) => this.ed.reset_changes(&[layer], field),
                                    (None, Some(name)) => this.ed.reset_instance_property(&[layer], name),
                                    _ => Ok(()),
                                };
                                this.check(done, cx);
                            })),
                    )
                })
                .into_any_element()
        });
        rows.extend(list.collect::<Vec<_>>());
        if more > 0 {
            rows.push(div().pl(px(16.)).text_size(px(12.5)).text_color(t.faint).child(format!("and {more} more")).into_any_element());
        }
        rows
    }

    // A main component

    fn main_section(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let set = matches!(node.kind, NodeKind::ComponentSet(_));
        let parent = variant_set(&self.ed.doc, node.id);
        let add = ui::tool("add-property", "plus", false, true, cx)
            .debug_selector(|| "add-property".into())
            .tip("Add a property")
            .on_click(cx.listener(|this, e, _, cx| this.open_part(Part::Add, e, cx)));
        let head = add.into_any_element();
        let mut rows = Vec::new();
        let list = self.own_properties();
        if let Some(parent) = parent {
            let values = parse_variant_name(&node.name);
            let name = self.component_name(parent);
            rows.push(
                ui::list_row("variant-of", false, cx)
                    .debug_selector(|| "variant-of".into())
                    .px(px(0.))
                    .child(ui::icon("variants", 13., t.muted))
                    .child(div().flex_1().min_w_0().truncate().child(format!("Variant of {name}")))
                    .help("Select the set")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        this.ed.select([parent]);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            for (i, prop) in list.iter().enumerate().filter(|(_, p)| matches!(p.kind, PropKind::Variant { .. })) {
                let i = i as u16;
                let value = values.iter().find(|(k, _)| *k == prop.name).map(|(_, v)| v.clone()).unwrap_or_default();
                let list = ui::tool(("variant-list", i as usize), "chevron-down", false, true, cx)
                    .size(px(20.))
                    .mr(px(-4.))
                    .debug_selector(move || format!("part-Variant({i})"))
                    .tip("Values of the set")
                    .on_click(cx.listener(move |this, e, _, cx| this.open_part(Part::Variant(i), e, cx)));
                let field = self.part_field(PartKey::Variant(i), &value, "Value", window, cx).tip("Type a new value or choose one").child(list);
                rows.push(labelled(prop.name.clone(), field.into_any_element(), cx).into_any_element());
            }
        }
        for (i, prop) in list.iter().enumerate() {
            rows.push(self.property_row(node.id, i as u16, prop, window, cx));
        }
        if list.is_empty() {
            let text = "Properties let instances differ: a text, a layer that shows, a component to swap.";
            rows.push(div().pb(px(2.)).text_size(px(12.5)).text_color(t.faint).child(text).into_any_element());
        }
        rows.push(ui::row(vec![
            self.part_act("place-instance", "Instance", "plus", Cmd::Instance, cx),
            self.part_act("add-variant", "Variant", "plus", Cmd::AddVariant, cx),
        ]));
        section(
            if set {
                "Component set"
            } else if parent.is_some() {
                "Variant"
            } else {
                "Component"
            },
            Some(head),
            rows,
            cx,
        )
    }

    /// A property of the component. A click opens its name, default and layers.
    fn property_row(&mut self, owner: NodeId, i: u16, prop: &ComponentProperty, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let at = i as usize;
        let open = self.open_property.as_deref() == Some(prop.name.as_str());
        let summary = match (&prop.kind, &prop.default) {
            (PropKind::Variant { options }, _) => options.join(", "),
            (_, PropValue::Bool(on)) => if *on { "Shown" } else { "Hidden" }.into(),
            (_, PropValue::Text(text)) => in_one_line(text),
            (_, PropValue::Instance(id)) => self.component_name(*id),
            (_, PropValue::Variant(v)) => v.clone(),
        };
        let name = prop.name.clone();
        let more = ui::tool(("property-more", at), "more", false, true, cx)
            .debug_selector(move || format!("property-more-{i}"))
            .tip("Move or delete")
            .on_click(cx.listener(move |this, e, _, cx| {
                cx.stop_propagation();
                this.open_part(Part::Property(i), e, cx);
            }));
        let head = ui::list_row(("property", at), false, cx)
            .debug_selector(move || format!("property-{i}"))
            .pl(px(0.))
            .pr(px(0.))
            .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
            .child(ui::icon(kind_icon(&prop.kind), 13., t.muted))
            .child(div().max_w(px(110.)).flex_none().truncate().text_color(t.text).child(name.clone()))
            .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(if open { String::new() } else { summary }))
            .child(more)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.finish_field(cx);
                this.open_property = (!open).then(|| name.clone());
                cx.notify();
            }));
        if !open {
            return head.into_any_element();
        }
        let mut rows = vec![labelled("Name", self.part_field(PartKey::Name(i), &prop.name, "Name", window, cx).into_any_element(), cx).into_any_element()];
        match (&prop.kind, &prop.default) {
            (PropKind::Variant { options }, default) => {
                for (k, option) in options.iter().enumerate() {
                    rows.push(self.option_row(owner, i, k as u16, &prop.name, option, *default == PropValue::Variant(option.clone()), window, cx));
                }
            }
            (PropKind::Text, PropValue::Text(text)) => {
                let field = self.part_field(PartKey::Default(i), text, "Empty", window, cx);
                rows.push(labelled("Default", field.into_any_element(), cx).into_any_element());
            }
            (PropKind::InstanceSwap { preferred }, PropValue::Instance(id)) => {
                let shown = self.component_name(*id);
                rows.push(labelled("Default", self.pick_part(Part::Default(i), shown, "What new instances show", cx), cx).into_any_element());
                let some = match preferred.as_slice() {
                    [] => "None".to_string(),
                    [one] => self.component_name(*one),
                    many => format!("{} components", many.len()),
                };
                let tip = "Components that stand first in the list";
                rows.push(labelled("Suggested", self.pick_part(Part::Suggested(i), some, tip, cx), cx).into_any_element());
            }
            (_, default) => {
                let (on, name) = (*default == PropValue::Bool(true), prop.name.clone());
                let switch = ui::toggle(("property-default", at), on, cx)
                    .aria_label("Default")
                    .debug_selector(move || format!("property-default-{i}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        let done = this.ed.set_property_default(owner, &name, PropValue::Bool(!on));
                        this.check(done, cx);
                    }));
                rows.push(labelled("Shown", div().flex_1().flex().justify_end().child(switch).into_any_element(), cx).into_any_element());
            }
        }
        if !matches!(prop.kind, PropKind::Variant { .. }) {
            rows.extend(prop.layers.iter().take(12).enumerate().filter_map(|(k, (id, _))| {
                let (node, id) = (self.ed.doc.get(*id)?, *id);
                Some(
                    ui::list_row(("property-layer", at * 100 + k), false, cx)
                        .debug_selector(move || format!("property-layer-{i}-{k}"))
                        .pl(px(0.))
                        .child(ui::icon(layer_icon(node), 13., t.faint))
                        .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(layer_title(node)))
                        .help("Select the layer")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settle(cx);
                            this.ed.select([id]);
                            cx.notify();
                        }))
                        .into_any_element(),
                )
            }));
            if prop.layers.is_empty() {
                let text = match prop.kind {
                    PropKind::Boolean => "No layer follows it yet. Select a layer of the component and choose this under Shown.",
                    PropKind::Text => "No layer follows it yet. Select a text of the component and choose this under Text.",
                    _ => "No layer follows it yet. Select an instance in the component and choose this under Swap.",
                };
                rows.push(div().text_size(px(12.5)).text_color(t.faint).child(text).into_any_element());
            }
        }
        div().flex().flex_col().child(head).child(div().pl(px(16.)).pt(px(4.)).pb(px(8.)).flex().flex_col().gap(px(6.)).children(rows)).into_any_element()
    }

    /// One value of a variant property: its name, whether new instances start with it, and its place.
    #[allow(clippy::too_many_arguments)]
    fn option_row(&mut self, owner: NodeId, i: u16, k: u16, prop: &str, option: &str, first: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.part_field(PartKey::Option(i, k), option, "Value", window, cx);
        let at = i as usize * 1000 + k as usize;
        let (name, value) = (prop.to_string(), option.to_string());
        let (name2, value2) = (name.clone(), value.clone());
        let start = ui::tool(("option-default", at), "check", first, true, cx)
            .debug_selector(move || format!("option-default-{i}-{k}"))
            .tip(if first { "New instances start with this" } else { "Let new instances start with this" })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                let done = this.ed.set_property_default(owner, &name, PropValue::Variant(value.clone()));
                this.check(done, cx);
            }));
        let up =
            ui::tool(("option-up", at), "arrow-up", false, k > 0, cx).debug_selector(move || format!("option-up-{i}-{k}")).tip("Move up").when(k > 0, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.settle(cx);
                    let done = this.ed.move_variant_value(owner, &name2, &value2, k as usize - 1);
                    this.check(done, cx);
                }))
            });
        div().flex().items_center().gap(px(2.)).child(field).child(start).child(up).into_any_element()
    }

    /// What the component is for, and where to read more.
    fn about_section(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let owner = self.owner_of(node.id);
        let (text, link) = self.ed.doc.get(owner).map(|n| (n.component.description.clone(), n.component.link.clone())).unwrap_or_default();
        let field = self.part_field(PartKey::Description, &text, "What it is for", window, cx);
        let mut address = vec![self.part_field(PartKey::Link, &link, "https://", window, cx).into_any_element()];
        address.extend(is_web_link(&link).then(|| self.link_button(link, cx)));
        let address = div().flex_1().min_w_0().flex().items_center().gap(px(4.)).children(address);
        let rows =
            vec![labelled("Description", field.into_any_element(), cx).into_any_element(), labelled("Link", address.into_any_element(), cx).into_any_element()];
        section("Documentation", None, rows, cx)
    }

    /// The fields of a layer that a property of its component can decide about.
    pub fn bind_fields(&self, node: &Node) -> Vec<(OverrideField, &'static str)> {
        let Some(component) = enclosing_component(&self.ed.doc, node.id).filter(|c| *c != node.id) else { return Vec::new() };
        if is_library_node(&self.ed.doc, component) || self.in_an_instance(node.id) {
            return Vec::new();
        }
        let mut out = vec![(OverrideField::Visible, "Shown")];
        match node.kind {
            NodeKind::Text(_) => out.push((OverrideField::Characters, "Text")),
            NodeKind::Instance { .. } => out.push((OverrideField::MainComponent, "Swap")),
            _ => {}
        }
        out
    }

    fn in_an_instance(&self, id: NodeId) -> bool {
        let up = |id: NodeId| self.ed.doc.get(id).and_then(|n| n.parent);
        std::iter::successors(up(id), |id| up(*id)).any(|id| self.ed.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Instance { .. })))
    }

    fn bind_section(&mut self, node: &Node, cx: &mut Context<Self>) -> Option<AnyElement> {
        let fields = self.bind_fields(node);
        if fields.is_empty() {
            return None;
        }
        let rows = fields.into_iter().map(|(field, label)| {
            let bound = node.component.bindings.get(&field).cloned();
            let tip = "Let a property of the component decide";
            labelled(label, self.pick_part(Part::Bind(field), bound.unwrap_or_else(|| "No property".into()), tip, cx), cx).into_any_element()
        });
        let rows = rows.collect();
        Some(section("Component properties", None, rows, cx))
    }

    // Fields

    pub fn part_done(&mut self, key: PartKey, text: &str, cx: &mut Context<Self>) {
        let chosen = self.chosen_component().map(|n| n.id);
        let own = |this: &Self, i: u16| Some((chosen?, this.own_properties().into_iter().nth(i as usize)?));
        let done: EditResult = match key {
            PartKey::Text(i) => {
                let Some((prop, value)) = self.shared_properties().into_iter().nth(i as usize) else { return };
                let next = PropValue::Text(in_lines(text));
                if value.as_ref() == Some(&next) {
                    return;
                }
                let ids = self.ed.top_selection();
                self.ed.set_instance_property(&ids, &prop.name, next)
            }
            PartKey::Variant(i) => {
                let Some((id, prop)) = own(self, i) else { return };
                self.ed.set_variant_value(id, &prop.name, text)
            }
            PartKey::Name(i) => {
                let Some((id, prop)) = own(self, i).filter(|(_, p)| p.name != text) else { return };
                let done = self.ed.rename_component_property(id, &prop.name, text);
                if done.is_ok() {
                    self.open_property = Some(text.to_string());
                }
                done
            }
            PartKey::Default(i) => {
                let Some((id, prop)) = own(self, i) else { return };
                self.ed.set_property_default(id, &prop.name, PropValue::Text(in_lines(text)))
            }
            PartKey::Option(i, k) => {
                let Some((id, prop)) = own(self, i) else { return };
                let PropKind::Variant { options } = &prop.kind else { return };
                let Some(old) = options.get(k as usize).filter(|o| *o != text) else { return };
                self.ed.rename_variant_value(id, &prop.name, old, text)
            }
            PartKey::Description | PartKey::Link => {
                let Some(owner) = chosen.map(|id| self.owner_of(id)) else { return };
                let Some(now) = self.ed.doc.get(owner).map(|n| (n.component.description.clone(), n.component.link.clone())) else { return };
                let text = in_lines(text);
                let (about, link) = if key == PartKey::Link { (now.0, text) } else { (text, now.1) };
                self.ed.set_component_info(owner, &about, &link)
            }
            PartKey::Find => return,
        };
        self.check(done, cx);
    }

    /// Opens a property that was just made, with its name ready to be typed over.
    pub fn show_property(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_property = Some(name.to_string());
        let Some(i) = self.own_properties().iter().position(|p| p.name == name) else { return };
        let field = self.field(Key::Part(PartKey::Name(i as u16)), name, window, cx);
        field.update(cx, |f, cx| {
            f.sync(name, cx);
            f.edit(window, cx);
        });
        cx.notify();
    }
}
