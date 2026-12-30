//! The lists of components: another component to show, values of properties, and which property a layer follows.

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px, uniform_list};
use vouy_design_core::doc::*;
use vouy_design_core::ops::ComponentProperty;

use super::component::{Part, PartKey, kind_icon};
use crate::overlays::menus::Menu;
use crate::panels::left::assets::{Piece, picture};
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

const ROW: f32 = 34.;
const SHOWN: usize = 9;

#[derive(Clone)]
enum Line {
    Title(String),
    Item { piece: Piece, name: String, folder: String, on: bool },
}

/// Whether a property can decide about a field of a layer.
fn fits(kind: &PropKind, field: OverrideField) -> bool {
    matches!(
        (kind, field),
        (PropKind::Boolean, OverrideField::Visible)
            | (PropKind::Text, OverrideField::Characters)
            | (PropKind::InstanceSwap { .. }, OverrideField::MainComponent)
    )
}

impl Workspace {
    pub fn part_menu(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match part {
            Part::Swap | Part::Suggested(_) => self.component_list(part, window, cx),
            Part::Value(i) => match self.shared_properties().into_iter().nth(i as usize) {
                Some((prop, value)) => match prop.kind {
                    PropKind::Variant { options } => {
                        let now = value.and_then(|v| if let PropValue::Variant(v) = v { Some(v) } else { None });
                        self.option_list(options, now, move |this, value, cx| this.set_value(&prop.name, PropValue::Variant(value), cx), cx)
                    }
                    _ => self.component_list(part, window, cx),
                },
                None => div().into_any_element(),
            },
            Part::Variant(i) => {
                let Some((node, prop)) = self.chosen_component().cloned().zip(self.own_properties().into_iter().nth(i as usize)) else {
                    return div().into_any_element();
                };
                let PropKind::Variant { options } = prop.kind else { return div().into_any_element() };
                let now = parse_variant_name(&node.name).into_iter().find(|(k, _)| *k == prop.name).map(|(_, v)| v);
                let set = move |this: &mut Self, value: String, cx: &mut Context<Self>| {
                    let done = this.ed.set_variant_value(node.id, &prop.name, &value);
                    this.check(done, cx);
                };
                self.option_list(options, now, set, cx)
            }
            Part::Default(_) => self.component_list(part, window, cx),
            Part::Property(i) => self.property_menu(i as usize, cx),
            Part::Add => self.add_property_menu(cx),
            Part::Bind(field) => self.follow_part_menu(field, cx),
        }
    }

    fn option_list(
        &self,
        options: Vec<String>,
        now: Option<String>,
        set: impl Fn(&mut Self, String, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = options.into_iter().enumerate().map(|(i, option)| {
            let set = set.clone();
            let on = now.as_ref() == Some(&option);
            ui::menu_row(("option", i), option.clone(), None, on, true, cx).debug_selector(move || format!("option-{i}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    set(this, option.clone(), cx);
                    cx.notify();
                },
            ))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    // The list of components

    fn listed_components(&mut self, part: Part, cx: &gpui::App) -> Vec<Line> {
        let wanted = self.fields.get(&Key::Part(PartKey::Find)).map(|(f, _)| f.read(cx).text().trim().to_lowercase()).unwrap_or_default();
        let nodes: Vec<&Node> = self.nodes().collect();
        // What holds the instance cannot be shown by it.
        let parents: Vec<Option<NodeId>> = match part {
            Part::Swap | Part::Value(_) => nodes.iter().map(|n| n.parent).collect(),
            _ => nodes.iter().map(|n| Some(n.id)).collect(),
        };
        let (now, first): (Vec<NodeId>, Vec<NodeId>) = match part {
            Part::Value(i) => match self.shared_properties().into_iter().nth(i as usize) {
                Some((prop, value)) => {
                    let now = value.and_then(|v| if let PropValue::Instance(id) = v { Some(id) } else { None });
                    let preferred = if let PropKind::InstanceSwap { preferred } = prop.kind { preferred } else { Vec::new() };
                    (now.into_iter().collect(), preferred)
                }
                None => (Vec::new(), Vec::new()),
            },
            Part::Default(i) | Part::Suggested(i) => match self.own_properties().into_iter().nth(i as usize) {
                Some(ComponentProperty { kind: PropKind::InstanceSwap { preferred }, default: PropValue::Instance(id), .. }) => {
                    if matches!(part, Part::Suggested(_)) { (preferred, Vec::new()) } else { (vec![id], preferred) }
                }
                _ => (Vec::new(), Vec::new()),
            },
            _ => (nodes.iter().filter_map(|n| instance_component(n)).collect(), Vec::new()),
        };
        let owners = |ids: Vec<NodeId>| ids.into_iter().map(|id| self.owner_of(id)).collect::<Vec<_>>();
        let (now, first) = (owners(now), owners(first));
        let assets = doc_assets(self);
        let doc = &self.ed.doc;
        let nests: Vec<NodeId> = assets.iter().map(|a| a.0).filter(|id| nests_in(doc, &parents, *id)).collect();
        let found = |name: &str, folder: &str| wanted.is_empty() || format!("{folder}/{name}").to_lowercase().contains(&wanted);
        let item = |(id, name, folder, _): &(NodeId, String, String, bool)| Line::Item {
            piece: Piece::Own(*id),
            name: name.clone(),
            folder: folder.clone(),
            on: now.contains(id),
        };
        let usable: Vec<_> = assets.iter().filter(|(id, name, folder, _)| !nests.contains(id) && found(name, folder)).collect();
        let mut out = Vec::new();
        let mut group = |title: &str, items: Vec<Line>| {
            if !items.is_empty() {
                out.push(Line::Title(title.to_string()));
                out.extend(items);
            }
        };
        group("Suggested", usable.iter().filter(|a| first.contains(&a.0)).map(|a| item(a)).collect());
        group("This design", usable.iter().filter(|a| !first.contains(&a.0) && !a.3).map(|a| item(a)).collect());
        if part != Part::Swap {
            group("From libraries", usable.iter().filter(|a| !first.contains(&a.0) && a.3).map(|a| item(a)).collect());
            return out;
        }
        for (_, name, tiles) in self.pieces().1 {
            let items = tiles.into_iter().filter(|t| found(&t.name, &t.folder.join("/")));
            let items = items.map(|t| {
                let copy = match &t.piece {
                    Piece::Library { id, key } => self.ed.doc.library.external.get(&local_key(id, key)).and_then(|e| e.node),
                    Piece::Own(id) => Some(*id),
                    Piece::Block(_) => None,
                };
                Line::Item { on: copy.is_some_and(|c| now.contains(&c)), piece: t.piece, name: t.name, folder: t.folder.join(" / ") }
            });
            let items: Vec<Line> = items.collect();
            if !items.is_empty() {
                out.push(Line::Title(name));
                out.extend(items);
            }
        }
        out
    }

    fn component_list(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.draw_pictures(cx);
        let key = Key::Part(PartKey::Find);
        let new = !self.fields.contains_key(&key);
        let typed = self.fields.get(&key).map(|(f, _)| f.read(cx).text().to_string()).unwrap_or_default();
        let search = self.field(key, &typed, window, cx);
        search.update(cx, |f, cx| {
            f.set_placeholder("Search components");
            if new {
                f.edit(window, cx);
            }
        });
        let lines = self.listed_components(part, cx);
        let count = lines.len();
        let list = uniform_list(
            "components",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|i| Some(this.component_line(part, i, lines.get(i)?.clone(), cx))).collect::<Vec<_>>()
            }),
        )
        .h(px(ROW * count.min(SHOWN) as f32));
        let t = Theme::get(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui::search_box("component-search", search, cx))
            .child(if count > 0 {
                list.into_any_element()
            } else {
                div().h(px(48.)).flex().items_center().justify_center().text_color(t.faint).child("No component found").into_any_element()
            })
            .into_any_element()
    }

    fn component_line(&self, part: Part, i: usize, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        match line {
            Line::Title(name) => div()
                .h(px(ROW))
                .px(px(8.))
                .pt(px(12.))
                .truncate()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.faint)
                .child(name)
                .into_any_element(),
            Line::Item { piece, name, folder, on } => ui::reachable(ui::list_row(("component", i), false, cx), cx)
                .debug_selector(move || format!("component-{i}"))
                .h(px(ROW))
                .pr(px(8.))
                .child(picture(self.picture_of(&piece), (34., 24.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().truncate().text_color(t.text).child(name))
                        .child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(t.faint).child(folder)),
                )
                .when(on, |d| d.child(ui::icon("check", 13., t.soft)))
                .on_click(cx.listener(move |this, _, window, cx| this.component_picked(part, &piece, window, cx)))
                .into_any_element(),
        }
    }

    /// Enter in the search field takes the first component of the list.
    pub fn pick_first_component(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((Menu::Choose(Choice::Part(part)), _)) = self.menu else { return };
        let first = self.listed_components(part, cx).into_iter().find_map(|l| if let Line::Item { piece, .. } = l { Some(piece) } else { None });
        if let Some(piece) = first {
            self.component_picked(part, &piece, window, cx);
        }
    }

    /// The component itself, or the variant of a set that new instances start with.
    fn single(&self, id: NodeId) -> NodeId {
        let doc = &self.ed.doc;
        let Some(node) = doc.get(id).filter(|n| matches!(n.kind, NodeKind::ComponentSet(_))) else { return id };
        let start = |d: &ComponentPropDef| if let PropValue::Variant(v) = &d.default { Some((d.name.clone(), v.clone())) } else { None };
        let start: Vec<_> = node.component.props.iter().filter_map(start).collect();
        nearest_variant(doc, id, &start, &[]).unwrap_or(id)
    }

    fn component_picked(&mut self, part: Part, piece: &Piece, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        // Several can be suggested, so that list stays open.
        if !matches!(part, Part::Suggested(_)) {
            self.menu = None;
            window.focus(&self.focus, cx);
        }
        let ids = self.ed.top_selection();
        let library = self.library_of(piece);
        let done = match (part, piece) {
            (Part::Swap, Piece::Own(id)) => self.ed.one_step(|ed| ids.iter().try_for_each(|i| ed.swap_instance(*i, *id))),
            (Part::Swap, Piece::Library { key, .. }) => {
                let Some(library) = library else { return };
                self.ed.one_step(|ed| ids.iter().try_for_each(|i| ed.swap_to_library_component(*i, &library, key)))
            }
            (Part::Value(i), Piece::Own(id)) => {
                let Some((prop, _)) = self.shared_properties().into_iter().nth(i as usize) else { return };
                self.ed.set_instance_property(&ids, &prop.name, PropValue::Instance(*id))
            }
            (Part::Default(i), Piece::Own(id)) => {
                let Some((owner, prop)) = ids.first().zip(self.own_properties().into_iter().nth(i as usize)) else { return };
                let to = self.single(*id);
                self.ed.set_property_default(*owner, &prop.name, PropValue::Instance(to))
            }
            (Part::Suggested(i), Piece::Own(id)) => {
                let Some((owner, prop)) = ids.first().zip(self.own_properties().into_iter().nth(i as usize)) else { return };
                let PropKind::InstanceSwap { mut preferred } = prop.kind else { return };
                let before = preferred.len();
                preferred.retain(|p| self.owner_of(*p) != *id);
                if preferred.len() == before {
                    preferred.push(*id);
                }
                self.ed.set_preferred_components(*owner, &prop.name, &preferred)
            }
            _ => return,
        };
        self.check(done, cx);
    }

    // Properties

    fn free_name(&self, base: &str) -> String {
        let taken: Vec<String> = self.own_properties().into_iter().map(|p| p.name).collect();
        let more = (2..).map(|i| format!("{base} {i}"));
        std::iter::once(base.to_string()).chain(more).find(|n| !taken.contains(n)).unwrap_or_default()
    }

    fn add_property_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(node) = self.chosen_component().cloned() else { return div().into_any_element() };
        let in_set = matches!(self.ed.doc.get(self.owner_of(node.id)).map(|n| &n.kind), Some(NodeKind::ComponentSet(_)));
        let other = doc_assets(self).into_iter().map(|a| a.0).find(|id| !nests_in(&self.ed.doc, &[Some(node.id)], *id)).map(|id| self.single(id));
        type Made = Option<(PropKind, PropValue)>;
        let kinds: [(&'static str, &'static str, bool, Made); 4] = [
            ("variant", "Variant", in_set, None),
            ("shown", "Show or hide a layer", true, Some((PropKind::Boolean, PropValue::Bool(true)))),
            ("text", "Text", true, Some((PropKind::Text, PropValue::Text("Text".into())))),
            ("swap", "Swap a component", other.is_some(), other.map(|id| (PropKind::InstanceSwap { preferred: Vec::new() }, PropValue::Instance(id)))),
        ];
        let rows = kinds.into_iter().map(|(name, label, on, made)| {
            let icon = made.as_ref().map_or(kind_icon(&PropKind::Variant { options: Vec::new() }), |(kind, _)| kind_icon(kind));
            let icon = if name == "swap" { "swap" } else { icon };
            let id = node.id;
            self.menu_line(name, icon, label, on, cx).when(on, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let (name, done) = match made.clone() {
                        None => {
                            let name = this.free_name("Property");
                            let done = this.ed.add_variant_property(id, &name, "Default");
                            (name, done)
                        }
                        Some((kind, default)) => {
                            let base = match kind {
                                PropKind::Boolean => "Show layer",
                                PropKind::Text => "Text",
                                _ => "Component",
                            };
                            let name = this.free_name(base);
                            let done = this.ed.add_component_property(id, &name, kind, default);
                            (name, done)
                        }
                    };
                    if this.check(done, cx).is_some() {
                        this.show_property(&name, window, cx);
                    }
                }))
            })
        });
        let rows: Vec<_> = rows.collect();
        let t = Theme::get(cx);
        let hint = "Combine components or add a variant first to tell variants apart.";
        div()
            .flex()
            .flex_col()
            .children(rows)
            .when(!in_set, |d| d.child(div().px(px(9.)).py(px(6.)).text_size(px(11.5)).text_color(t.faint).child(hint)))
            .into_any_element()
    }

    fn menu_line(&self, name: &'static str, icon: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = Theme::get(cx);
        ui::stop(div().id(name))
            .debug_selector(move || format!("add-{name}"))
            .h(px(28.))
            .px(px(9.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .text_size(px(12.5))
            .text_color(t.soft)
            .when(on, |d| d.cursor_pointer().hover(|s| s.bg(t.hover).text_color(t.text)))
            .when(!on, |d| d.opacity(0.4))
            .child(ui::icon(icon, 14., t.muted))
            .child(label)
    }

    fn property_menu(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let list = self.own_properties();
        let (Some(id), Some(prop)) = (self.chosen_component().map(|n| n.id), list.get(i)) else { return div().into_any_element() };
        let last = i + 1 == list.len();
        let row = |name: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            ui::menu_row(name, label, None, false, on, cx).debug_selector(move || name.into())
        };
        let mut body = div().flex().flex_col();
        for (name, label, on, to) in [("property-up", "Move up", i > 0, i.saturating_sub(1)), ("property-down", "Move down", !last, i + 1)] {
            let prop = prop.name.clone();
            body = body.child(row(name, label, on, cx).when(on, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let done = this.ed.move_component_property(id, &prop, to);
                    this.check(done, cx);
                }))
            }));
        }
        let prop = prop.name.clone();
        body.child(row("property-delete", "Delete", true, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.settle(cx);
            let done = this.ed.delete_component_property(id, &prop);
            this.check(done, cx);
        })))
        .into_any_element()
    }

    fn follow_part_menu(&mut self, field: OverrideField, cx: &mut Context<Self>) -> AnyElement {
        let Some(node) = self.nodes().next().cloned() else { return div().into_any_element() };
        let Some(component) = enclosing_component(&self.ed.doc, node.id) else { return div().into_any_element() };
        let now = node.component.bindings.get(&field).cloned();
        let list = self.ed.component_properties(component).unwrap_or_default();
        let id = node.id;
        let rows = list.into_iter().filter(|p| fits(&p.kind, field)).enumerate().map(|(i, prop)| {
            let name = prop.name;
            ui::menu_row(("bind", i), name.clone(), None, now.as_ref() == Some(&name), true, cx).debug_selector(move || format!("bind-{i}")).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let done = this.ed.bind_property(id, field, Some(&name));
                    this.check(done, cx);
                }),
            )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .children((!rows.is_empty()).then(|| ui::menu_title("Follow a property", cx)))
            .children(rows)
            .child(self.menu_line("new-property", "plus", "New property from this layer", true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.settle(cx);
                let made = this.ed.create_property_from_layer(id, field, None);
                if let Some(name) = this.check(made, cx) {
                    this.say(format!("Added the property {name}. Every instance has it now."), false, cx);
                }
            })))
            .when(now.is_some(), |d| {
                d.child(self.menu_line("no-property", "unlink", "Stop following", true, cx).on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let done = this.ed.bind_property(id, field, None);
                    this.check(done, cx);
                })))
            })
            .into_any_element()
    }
}

/// The components and sets of the document: id, name, folder, and whether they are copies from a library.
fn doc_assets(this: &mut Workspace) -> Vec<(NodeId, String, String, bool)> {
    this.assets().iter().map(|a| (a.id, a.name.clone(), a.folder.join(" / "), a.page.is_none())).collect()
}

/// Whether every variant of a component would hold itself in one of these places.
fn nests_in(doc: &Document, places: &[Option<NodeId>], id: NodeId) -> bool {
    places.iter().any(|p| components_of(doc, id).iter().all(|c| would_nest_in_itself(doc, *c, *p)))
}
