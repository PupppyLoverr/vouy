//! The Layers tab: pages, and the layers of the current page.

use gpui::{AnyElement, ClickEvent, Context, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, Role, Window, div, prelude::*, px, uniform_list};
use vouy_design_core::doc::{BooleanOp, LayoutDirection, Node, NodeId, NodeKind};

use crate::commands::Cmd;
use crate::overlays::menus::Menu;
use crate::panels::left::LeftTab;
use crate::panels::right::Key;
use crate::theme::{MARK, Theme};
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const ROW: f32 = 28.;
/// How far a layer stands in from the one that holds it.
const STEP: f32 = 14.;
/// The name of the list of pages among what is folded.
const PAGES: &str = "Pages";

#[derive(Clone, Copy)]
struct Row {
    id: NodeId,
    depth: usize,
    holds: bool,
    /// Something around it is selected.
    within: bool,
}

/// Where a dragged layer would land: inside `parent`, before the child now at `index`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropAt {
    pub parent: NodeId,
    pub index: usize,
    row: usize,
    into: bool,
    /// The line is under the row instead of above it.
    below: bool,
}

/// Layers that are dragged in the list.
pub struct LayerDrag {
    from: Point<Pixels>,
    moved: bool,
}

impl Workspace {
    fn layer_list(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut stack: Vec<(NodeId, usize, bool)> = self.ed.page_node().children.iter().map(|id| (*id, 0, false)).collect();
        // The topmost layer is painted last and listed first.
        while let Some((id, depth, within)) = stack.pop() {
            let Some(node) = self.ed.doc.get(id) else { continue };
            let holds = !node.children.is_empty();
            rows.push(Row { id, depth, holds, within });
            if holds && self.open_layers.contains(&id) {
                let within = within || self.ed.is_selected(id);
                stack.extend(node.children.iter().map(|c| (*c, depth + 1, within)));
            }
        }
        rows
    }

    /// The layers whose name contains what was typed in the search field, without their place in the tree.
    fn found_layers(&self, wanted: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut stack = self.ed.page_node().children.clone();
        while let Some(id) = stack.pop() {
            let Some(node) = self.ed.doc.get(id) else { continue };
            if layer_title(node).to_lowercase().contains(wanted) {
                rows.push(Row { id, depth: 0, holds: false, within: false });
            }
            stack.extend(&node.children);
        }
        rows
    }

    fn layer_search(&self, cx: &gpui::App) -> String {
        self.fields.get(&Key::LayerSearch).map(|(f, _)| f.read(cx).text().trim().to_lowercase()).unwrap_or_default()
    }

    /// Opens the parents of a layer that was selected on the canvas and scrolls to it.
    pub fn reveal(&mut self) {
        let selection = self.ed.selection().to_vec();
        if selection == self.revealed {
            return;
        }
        for id in &selection {
            let mut at = self.ed.doc.get(*id).and_then(|n| n.parent);
            while let Some(parent) = at.filter(|p| *p != self.ed.page()) {
                self.open_layers.insert(parent);
                at = self.ed.doc.get(parent).and_then(|n| n.parent);
            }
        }
        if let Some(first) = selection.first()
            && let Some(row) = self.layer_list().iter().position(|r| r.id == *first)
        {
            self.layer_scroll.scroll_to_item(row, gpui::ScrollStrategy::Nearest);
        }
        self.revealed = selection;
    }

    pub fn start_rename(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.ed.doc.get(id).map(|n| n.name.clone()) else { return };
        self.left_tab = LeftTab::Layers;
        self.show_panel(true, true, cx);
        if self.ed.doc.pages.contains(&id) && !ui::shows_more(PAGES, cx) {
            ui::flip_more(PAGES, window, cx);
        }
        self.renaming = Some(id);
        let field = self.field(Key::LayerName, &name, window, cx);
        field.update(cx, |f, cx| {
            f.sync(&name, cx);
            f.edit(window, cx);
        });
        cx.notify();
    }

    pub fn layers_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.reveal();
        let t = Theme::get(cx);
        let rename = self.renaming.and_then(|id| Some((id, self.ed.doc.get(id)?.name.clone())));
        let rename = rename.map(|(id, name)| (id, self.field(Key::LayerName, &name, window, cx)));

        let pages = self.ed.doc.pages.clone();
        let many = pages.len();
        let page_rows = pages.into_iter().enumerate().map(|(i, page)| {
            let on = page == self.ed.page();
            let name = self.ed.doc.get(page).map(|n| n.name.clone()).unwrap_or_default();
            let row = ui::list_row(("page", i), on, cx).role(Role::ListItem).aria_label(name.clone()).aria_selected(on);
            match &rename {
                Some((id, field)) if *id == page => row.child(ui::icon("page", 13., t.soft)).child(field.clone()).into_any_element(),
                _ => row
                    .child(ui::icon("page", 13., if on { t.text } else { t.muted }))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        if e.click_count() == 2 {
                            this.start_rename(page, window, cx);
                        } else {
                            this.go_to_page(page, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.menu = Some((Menu::Page(page), e.position));
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            }
        });
        let page_rows: Vec<_> = page_rows.collect();
        let pages = self.page_line(cx);
        let open = ui::shows_more(PAGES, cx);

        let wanted = self.layer_search(cx);
        let typed = self.fields.get(&Key::LayerSearch).map(|(f, _)| f.read(cx).text().to_string()).unwrap_or_default();
        let search = self.field(Key::LayerSearch, &typed, window, cx);
        search.update(cx, |f, _| f.set_placeholder("Search layers"));
        let rows = if wanted.is_empty() { self.layer_list() } else { self.found_layers(&wanted) };
        self.layer_rows = rows.iter().map(|r| r.id).collect();
        let count = rows.len();
        let list = uniform_list(
            "layers",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|i| Some(this.layer_row(i, *rows.get(i)?, rename.as_ref().map(|(id, f)| (*id, f.clone())), cx))).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.layer_scroll)
        .flex_1()
        .min_h_0();

        let add = ui::tool("add-page", "plus", false, true, cx).tip("Add a page").on_click(cx.listener(|this, _, _, cx| this.add_page(cx)));
        let list = if count > 0 {
            list.into_any_element()
        } else if wanted.is_empty() {
            ui::empty_state("layers", "Nothing on this page", "What you draw shows here.", cx)
        } else {
            ui::empty_state("search", "Nothing found", "No layer on this page has this name.", cx)
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(pages.child(add))
            .when(open, |d| {
                let list = div().id("pages").debug_selector(|| "pages".into()).flex().flex_col().flex_none().gap(px(1.)).max_h(px(ROW * 5.5));
                d.child(list.when(many > 5, |d| d.overflow_y_scroll()).children(page_rows))
            })
            .child(div().py(px(6.)).child(ui::search_box("layer-search", search, cx)))
            .child(
                div()
                    .id("layer-tree")
                    .debug_selector(|| "layer-tree".into())
                    .role(Role::Tree)
                    .aria_label("Layers")
                    .flex_1()
                    .min_h_0()
                    .pb(px(6.))
                    .flex()
                    .flex_col()
                    .rounded(px(8.))
                    .when(count > 0, |d| d.track_focus(&self.tree).focus_visible(|s| s.shadow(vec![ui::ring()])))
                    .on_any_mouse_down(|_, window, _| window.prevent_default())
                    .on_key_down(cx.listener(Self::tree_key))
                    .child(list),
            )
            .into_any_element()
    }

    /// The open page. A click unfolds the list of all of them.
    fn page_line(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = Theme::get(cx);
        let (page, open) = (self.ed.page(), ui::shows_more(PAGES, cx));
        let count = self.ed.doc.pages.len();
        let name = if open { "Pages".to_string() } else { self.ed.page_node().name.clone() };
        let line = ui::list_row("page-line", false, cx)
            .role(Role::Button)
            .aria_label(format!("Pages, now {}", self.ed.page_node().name))
            .aria_expanded(open)
            .debug_selector(|| "page-line".into())
            .flex_1()
            .w_auto()
            .min_w_0()
            .pl(px(4.))
            .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
            .child(div().min_w_0().truncate().font_weight(gpui::FontWeight::MEDIUM).text_color(if open { t.muted } else { t.text }).child(name))
            .when(count > 1 && !open, |d| {
                let at = self.ed.doc.pages.iter().position(|p| *p == page).unwrap_or(0) + 1;
                d.child(div().flex_none().text_size(px(11.5)).text_color(t.faint).child(format!("{at} of {count}")))
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() == 2 {
                    this.start_rename(page, window, cx);
                } else {
                    ui::flip_more(PAGES, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.menu = Some((Menu::Page(page), e.position));
                    cx.notify();
                }),
            );
        div().h(px(ROW)).flex().flex_none().items_center().gap(px(2.)).child(line)
    }

    /// Up and Down go through the layers, Left and Right close and open them.
    fn tree_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &e.keystroke.modifiers;
        if !self.tree.is_focused(window) || self.layer_rows.is_empty() || keys.alt || keys.control || keys.platform {
            return;
        }
        let last = self.layer_rows.len() - 1;
        let now = self.ed.selection().last().and_then(|id| self.layer_rows.iter().position(|r| r == id));
        let to = match (e.keystroke.key.as_str(), now) {
            ("home", _) | ("down", None) => 0,
            ("end", _) | ("up", None) => last,
            ("down", Some(at)) => (at + 1).min(last),
            ("up", Some(at)) => at.saturating_sub(1),
            ("left", Some(at)) => {
                self.open_layers.remove(&self.layer_rows[at]);
                at
            }
            ("right", Some(at)) => {
                self.open_layers.insert(self.layer_rows[at]);
                at
            }
            ("enter", _) => {
                cx.stop_propagation();
                return window.focus(&self.focus, cx);
            }
            ("delete" | "backspace", Some(_)) => {
                cx.stop_propagation();
                return self.run(Cmd::Delete, window, cx);
            }
            _ => return,
        };
        cx.stop_propagation();
        let id = self.layer_rows[to];
        if keys.shift && !self.ed.is_selected(id) {
            self.ed.toggle_selected(id);
        } else if !keys.shift {
            self.ed.select([id]);
        }
        self.revealed = self.ed.selection().to_vec();
        self.layer_scroll.scroll_to_item(to, gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    /// A new page takes the background of the one before.
    fn add_page(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.views.insert(self.ed.page(), self.view);
        let color = self.page_color();
        let made = self.ed.one_step(|ed| {
            let page = ed.add_page(None)?;
            ed.set_page_background(page, color)
        });
        self.check(made, cx);
        self.page_changed();
    }

    fn layer_row(&mut self, i: usize, r: Row, rename: Option<(NodeId, gpui::Entity<crate::ui::field::Field>)>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let id = r.id;
        let Some(node) = self.ed.doc.get(id) else { return div().h(px(ROW)).into_any_element() };
        let on = self.ed.is_selected(id);
        let shown = self.ed.is_shown(id);
        let locked = self.ed.is_locked(id);
        let special = crate::canvas::is_component(node);
        let ink = if special {
            t.component
        } else if on {
            t.text
        } else {
            t.muted
        };
        let (own_hidden, own_locked) = (!node.visible, node.locked);
        let open = self.open_layers.contains(&id);
        let pointed = self.hover == Some(id);
        let small = |name: &'static str, icon: &'static str| {
            div()
                .id((name, i))
                .size(px(20.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(ui::icon(icon, 12., t.muted))
        };
        let label = match rename {
            Some((renamed, field)) if renamed == id => div().flex_1().min_w_0().child(field).into_any_element(),
            _ => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(if special {
                    t.component
                } else if on {
                    t.text
                } else {
                    t.soft
                })
                .child(layer_title(node))
                .into_any_element(),
        };
        let lit = self.hover == Some(id) && !on;
        let drop = self.drop_at.filter(|d| d.row == i);
        let at_end = drop.is_some_and(|d| d.below);
        ui::picked_row(("layer", i), on, r.within, cx)
            .tab_stop(false)
            .role(Role::TreeItem)
            .aria_label(layer_title(node))
            .aria_selected(on)
            .aria_level(r.depth + 1)
            .when(r.holds, |d| d.aria_expanded(open))
            .debug_selector(|| format!("layer-{i}"))
            .relative()
            .gap(px(6.))
            .pl(px(2. + r.depth.min(12) as f32 * STEP))
            .when(lit, |d| d.bg(t.hover))
            .when(drop.is_some_and(|d| d.into), |d| d.border_1().border_color(MARK))
            .when(!shown, |d| d.opacity(0.45))
            .children((1..=r.depth.min(12)).map(|level| div().absolute().top_0().bottom_0().left(px(level as f32 * STEP - 5.)).w(px(1.)).bg(t.ring)))
            .child(div().id(("open", i)).w(px(14.)).h(px(20.)).flex().flex_none().items_center().justify_center().when(r.holds, |d| {
                d.role(Role::Button)
                    .aria_label(format!("{} {}", if open { "Close" } else { "Open" }, layer_title(node)))
                    .aria_expanded(open)
                    .debug_selector(|| format!("open-{i}"))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !this.open_layers.remove(&id) {
                            this.open_layers.insert(id);
                        }
                        // The keys of the canvas go on working after a click.
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
            }))
            .child(ui::icon(layer_icon(node), 13., ink))
            .child(label)
            .children(
                self.hand_on(id).map(|color| div().debug_selector(move || format!("hand-{i}")).size(px(7.)).mr(px(4.)).flex_none().rounded_full().bg(color)),
            )
            .children((pointed || locked).then(|| {
                small("lock", if own_locked { "lock" } else { "unlock" }).tip(if own_locked { "Unlock" } else { "Lock" }).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let done = this.ed.set_locked(&[id], !own_locked);
                        this.check(done, cx);
                    },
                ))
            }))
            .children((pointed || own_hidden).then(|| {
                small("eye", if own_hidden { "eye-off" } else { "eye" }).tip(if own_hidden { "Show" } else { "Hide" }).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let done = this.ed.set_visible(&[id], own_hidden);
                        this.check(done, cx);
                    },
                ))
            }))
            .children(drop.filter(|d| !d.into).map(|_| {
                div()
                    .absolute()
                    .when(at_end, |d| d.bottom(px(-1.)))
                    .when(!at_end, |d| d.top(px(-1.)))
                    .left(px(18. + r.depth.min(12) as f32 * STEP))
                    .right(px(6.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(MARK)
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.layer_down(i, id, e, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.settle(cx);
                    if !this.ed.is_selected(id) {
                        this.ed.select([id]);
                        this.revealed = vec![id];
                    }
                    window.focus(&this.focus, cx);
                    let p = this.middle();
                    this.menu = Some((Menu::Canvas(p), e.position));
                    cx.notify();
                }),
            )
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.hover = Some(id);
                } else if this.hover == Some(id) {
                    this.hover = None;
                }
                this.hover_changed(cx);
            }))
            .into_any_element()
    }

    fn layer_down(&mut self, i: usize, id: NodeId, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming == Some(id) {
            return;
        }
        self.settle(cx);
        window.focus(&self.focus, cx);
        if e.click_count == 2 {
            self.start_rename(id, window, cx);
            return;
        }
        if e.modifiers.shift {
            let anchor = self.ed.selection().first().and_then(|a| self.layer_rows.iter().position(|r| r == a)).unwrap_or(i);
            let range = self.layer_rows[anchor.min(i)..=anchor.max(i)].to_vec();
            let mut ids = self.ed.selection().first().copied().into_iter().collect::<Vec<_>>();
            ids.extend(range);
            self.ed.select(ids);
        } else if ui::secondary(&e.modifiers) {
            self.ed.toggle_selected(id);
        } else if !self.ed.is_selected(id) {
            self.ed.select([id]);
        }
        self.revealed = self.ed.selection().to_vec();
        self.layer_drag = Some(LayerDrag { from: e.position, moved: false });
        self.pressed_layer = (!e.modifiers.shift && !ui::secondary(&e.modifiers)).then_some(id);
        cx.notify();
    }

    pub fn layer_move(&mut self, at: Point<Pixels>, pressed: Option<MouseButton>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.layer_drag else { return };
        if pressed != Some(MouseButton::Left) {
            self.layer_drop(cx);
            return;
        }
        drag.moved |= f32::from(at.y - drag.from.y).abs() > 4.;
        if drag.moved {
            // The found layers do not show where they are in the tree, so nothing can be put between them.
            let target = if self.layer_search(cx).is_empty() { self.drop_target(at) } else { None };
            if target != self.drop_at {
                self.drop_at = target;
                cx.notify();
            }
        }
    }

    fn drop_target(&self, at: Point<Pixels>) -> Option<DropAt> {
        let state = self.layer_scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        if !bounds.contains(&at) {
            return None;
        }
        let y = f32::from(at.y - bounds.top() - state.base_handle.offset().y);
        let row = ((y / ROW).max(0.) as usize).min(self.layer_rows.len().checked_sub(1)?);
        let part = (y - row as f32 * ROW) / ROW;
        let id = self.layer_rows[row];
        let node = self.ed.doc.get(id)?;
        let parent = node.parent?;
        let index = self.ed.doc.get(parent)?.children.iter().position(|c| *c == id)?;
        let holds = node.kind.is_container() && !matches!(node.kind, NodeKind::Instance { .. });
        Some(if holds && (0.25..0.8).contains(&part) {
            DropAt { parent: id, index: node.children.len(), row, into: true, below: false }
        } else if part < 0.5 {
            DropAt { parent, index: index + 1, row, into: false, below: false }
        } else {
            DropAt { parent, index, row, into: false, below: true }
        })
    }

    pub fn layer_drop(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.layer_drag.take() else { return };
        let drop = self.drop_at.take();
        let pressed = self.pressed_layer.take();
        cx.notify();
        if drag.moved {
            if let Some(drop) = drop {
                let ids = self.ed.top_selection();
                let done = self.ed.move_to(&ids, drop.parent, drop.index);
                if self.check(done, cx).is_some() && drop.into {
                    self.open_layers.insert(drop.parent);
                }
            }
        } else if let Some(id) = pressed.filter(|id| self.ed.is_selected(*id) && self.ed.selection().len() > 1) {
            self.ed.select([id]);
            self.revealed = vec![id];
        }
    }
}

/// A text layer without a name of its own shows its words.
pub fn layer_title(node: &Node) -> String {
    let words = match &node.kind {
        NodeKind::Text(t) if node.name == "Text" => t.content.split_whitespace().take(12).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    };
    if words.is_empty() { node.name.replace('\n', " ") } else { words }
}

pub fn layer_icon(node: &Node) -> &'static str {
    match &node.kind {
        _ if node.is_mask => "mask",
        NodeKind::Page { .. } => "page",
        NodeKind::Component(_) | NodeKind::ComponentSet(_) => "component",
        NodeKind::Instance { .. } => "instance",
        NodeKind::Group => "group",
        NodeKind::Section => "sides",
        NodeKind::Rectangle if node.fills.iter().any(|f| matches!(f.kind, vouy_design_core::doc::PaintKind::Image { .. })) => "image",
        NodeKind::Rectangle => "st-box",
        NodeKind::Ellipse(_) => "st-ellipse",
        NodeKind::Line => "line",
        NodeKind::Connector(_) => "arrow-elbow",
        NodeKind::Polygon { .. } => "polygon",
        NodeKind::Star { .. } => "star",
        NodeKind::Vector { .. } => "vector",
        NodeKind::Text(_) => "st-text",
        NodeKind::BooleanOp(op) => match op {
            BooleanOp::Union => "union",
            BooleanOp::Subtract => "subtract",
            BooleanOp::Intersect => "intersect",
            BooleanOp::Exclude => "exclude",
        },
        kind => match kind.frame_props().and_then(|f| f.auto_layout) {
            Some(layout) if layout.direction == LayoutDirection::Horizontal => "layout-x",
            Some(_) => "layout-y",
            None => "frame",
        },
    }
}
