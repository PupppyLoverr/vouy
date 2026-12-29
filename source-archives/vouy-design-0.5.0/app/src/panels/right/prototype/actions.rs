//! The interactions of one layer: trigger, actions and where they lead.

use super::*;
use crate::overlays::picker::Target;
use crate::panels::right::Prop;
use crate::ui::Tips;
use crate::ui::row;

pub const TRIGGERS: [(&str, Trigger); 16] = [
    ("On click", Trigger::OnClick),
    ("On drag", Trigger::OnDrag),
    ("While hovering", Trigger::WhileHovering),
    ("While pressing", Trigger::WhilePressing),
    ("Mouse enters", Trigger::MouseEnter { delay_ms: 0 }),
    ("Mouse leaves", Trigger::MouseLeave { delay_ms: 0 }),
    ("Mouse down", Trigger::MouseDown { delay_ms: 0 }),
    ("Mouse up", Trigger::MouseUp { delay_ms: 0 }),
    ("After delay", Trigger::AfterDelay { delay_ms: 800 }),
    ("In view", Trigger::InView),
    ("Scrolled past", Trigger::ScrollPast { at: 100 }),
    ("Pointer past", Trigger::PointerPast { x: 50, y: 0 }),
    ("Long press", Trigger::LongPress { delay_ms: 500 }),
    ("Swipe", Trigger::Swipe { way: Direction::Left }),
    ("Pinch", Trigger::Pinch { apart: true }),
    ("While focused", Trigger::WhileFocused),
];

pub const PLACES: [(&str, OverlayPosition); 8] = [
    ("Center", OverlayPosition::Center),
    ("Top left", OverlayPosition::TopLeft),
    ("Top center", OverlayPosition::TopCenter),
    ("Top right", OverlayPosition::TopRight),
    ("Bottom left", OverlayPosition::BottomLeft),
    ("Bottom center", OverlayPosition::BottomCenter),
    ("Bottom right", OverlayPosition::BottomRight),
    ("Next to the layer", OverlayPosition::Manual),
];

pub fn delay_of(t: &Trigger) -> Option<u32> {
    match t {
        Trigger::MouseEnter { delay_ms }
        | Trigger::MouseLeave { delay_ms }
        | Trigger::MouseDown { delay_ms }
        | Trigger::MouseUp { delay_ms }
        | Trigger::AfterDelay { delay_ms }
        | Trigger::LongPress { delay_ms } => Some(*delay_ms),
        _ => None,
    }
}

pub fn delay_mut(t: &mut Trigger) -> Option<&mut u32> {
    match t {
        Trigger::MouseEnter { delay_ms }
        | Trigger::MouseLeave { delay_ms }
        | Trigger::MouseDown { delay_ms }
        | Trigger::MouseUp { delay_ms }
        | Trigger::AfterDelay { delay_ms }
        | Trigger::LongPress { delay_ms } => Some(delay_ms),
        _ => None,
    }
}

pub fn trigger_name(t: &Trigger) -> String {
    match t {
        Trigger::KeyPress { keys } => format!("Key {}", key_label(keys)),
        Trigger::GamepadPress { .. } => "Game controller".into(),
        Trigger::ValueChange { .. } => "Value changes".into(),
        t => TRIGGERS.iter().find(|(_, x)| std::mem::discriminant(x) == std::mem::discriminant(t)).map_or("Other", |(n, _)| n).into(),
    }
}

/// A stored key such as "Ctrl+arrowleft" the way it is printed on keys.
pub fn key_label(keys: &str) -> String {
    let word = |part: &str| match part {
        "arrowleft" => "Left".into(),
        "arrowright" => "Right".into(),
        "arrowup" => "Up".into(),
        "arrowdown" => "Down".into(),
        "escape" => "Esc".into(),
        part => {
            let mut chars = part.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
        }
    };
    keys.split('+').map(word).collect::<Vec<String>>().join("+")
}

pub fn action_name(a: &Action) -> &'static str {
    match a {
        Action::Navigate { .. } => "Go to",
        Action::Back => "Go back",
        Action::OpenOverlay { .. } => "Open overlay",
        Action::SwapOverlay { .. } => "Swap overlay",
        Action::CloseOverlay => "Close overlay",
        Action::ScrollTo { .. } => "Scroll to",
        Action::OpenUrl { .. } => "Open link",
        Action::ChangeTo { .. } => "Change to",
        Action::SetVariable { .. } => "Set variable",
        Action::SetVariableMode { .. } => "Set variable mode",
        Action::Conditional { .. } => "Condition",
        Action::MediaControl { .. } => "Control a video",
        Action::Animation { .. } => "Play keyframes",
        Action::CheckForm => "Check form",
    }
}

/// Whether something moves on the screen, so that a transition has a meaning.
pub fn moves(actions: &[Action]) -> bool {
    let mut any = false;
    each_action(actions, &mut |a| {
        any |= !matches!(a, Action::OpenUrl { .. } | Action::Conditional { .. } | Action::MediaControl { .. } | Action::Animation { .. } | Action::CheckForm);
    });
    any
}

impl Workspace {
    /// What an interaction does, in a few words.
    pub fn link_summary(&self, r: &Reaction) -> String {
        let Some(first) = r.actions.first() else { return "Nothing".into() };
        let mut text = match first {
            Action::OpenUrl { url, .. } => url.split_once("://").map_or(url.as_str(), |u| u.1).to_string(),
            Action::SetVariable { variable, .. } => format!("Set {}", self.ed.doc.variables.get(variable).map_or("a variable", |v| &v.name)),
            Action::SetVariableMode { collection, mode } => self.mode_name(collection, mode),
            Action::Conditional { branches, .. } => match branches.first() {
                Some((test, _)) => format!("If {}", self.written(test)),
                None => action_name(first).into(),
            },
            a => target_of(a).map_or_else(|| action_name(a).into(), |id| self.name_of_layer(id)),
        };
        if r.actions.len() > 1 {
            text.push_str(&format!(" and {} more", r.actions.len() - 1));
        }
        text
    }

    pub fn mode_name(&self, collection: &str, mode: &str) -> String {
        let Some(c) = self.ed.doc.variable_collections.get(collection) else { return "Missing mode".into() };
        let name = c.modes.iter().find(|m| m.id == mode).map_or("Missing mode", |m| &m.name);
        format!("{}: {name}", c.name)
    }

    /// The frames a layer can lead to.
    pub fn frames_for(&self, id: NodeId) -> Vec<NodeId> {
        let own = screen_of(&self.ed.doc, id);
        let shown = |f: &NodeId| self.ed.doc.get(*f).is_some_and(|n| n.visible);
        screens(&self.ed.doc, self.ed.page()).into_iter().filter(|f| Some(*f) != own && shown(f)).collect()
    }

    /// The other variants of the component a layer belongs to, itself or as a copy.
    pub fn variants_for(&self, id: NodeId) -> Vec<NodeId> {
        let doc = &self.ed.doc;
        let main = std::iter::successors(doc.get(id), |n| n.parent.and_then(|p| doc.get(p))).find_map(|n| match n.kind {
            NodeKind::Component(_) => Some(n.id),
            _ => instance_component(n),
        });
        let set = main.and_then(|m| variant_set(doc, m)).and_then(|s| doc.get(s));
        set.map(|s| s.children.iter().copied().filter(|c| Some(*c) != main).collect()).unwrap_or_default()
    }

    /// The layers in the same frame that one can scroll to, the frontmost first.
    pub fn places_for(&self, id: NodeId) -> Vec<NodeId> {
        const MOST: usize = 200;
        let doc = &self.ed.doc;
        let mut open = screen_of(doc, id).and_then(|s| doc.get(s)).map(|s| s.children.clone()).unwrap_or_default();
        let mut out = Vec::new();
        while let Some(at) = open.pop().filter(|_| out.len() < MOST) {
            if at != id {
                out.push(at);
            }
            open.extend(doc.get(at).map(|n| n.children.clone()).unwrap_or_default());
        }
        out
    }

    /// The most likely action for a new interaction: the next frame, the next variant, else back.
    pub fn first_action(&self, id: NodeId) -> Action {
        let own = screen_of(&self.ed.doc, id).and_then(|s| self.ed.bounds(s));
        let mut frames = self.frames_for(id);
        if let Some(own) = own {
            // The frame to the right of this one is usually the next one.
            let far = |f: &NodeId| self.ed.bounds(*f).map_or(f32::MAX, |b| (b.x - own.x).abs() + (b.y - own.y).abs() * 2. + if b.x < own.x { 1e6 } else { 0. });
            frames.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        match (self.variants_for(id).first(), frames.first()) {
            (Some(dest), _) => Action::ChangeTo { dest: *dest },
            (None, Some(dest)) => Action::Navigate { dest: *dest, preserve_scroll: false },
            _ => Action::Back,
        }
    }

    pub fn add_link(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.settle(cx);
        let action = self.first_action(id);
        let transition = match action {
            Action::ChangeTo { .. } => Some(Transition { kind: TransitionKind::SmartAnimate, ..DEFAULT_TRANSITION }),
            _ => Some(DEFAULT_TRANSITION),
        };
        let done = self.ed.add_reaction(id, Reaction { trigger: Trigger::OnClick, actions: vec![action], transition });
        if let Some(at) = self.check(done, cx) {
            self.proto.open = Some((id, Some(at)));
        }
    }

    pub fn remove_link(&mut self, id: NodeId, at: usize, cx: &mut Context<Self>) {
        self.settle(cx);
        let done = self.ed.remove_reaction(id, at);
        self.check(done, cx);
        self.proto.arrow = None;
        self.proto.open = match self.proto.open {
            Some((of, Some(open))) if of == id && open != at => Some((id, Some(open - usize::from(open > at)))),
            _ => Some((id, None)),
        };
    }

    pub fn link_section(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let doc = &self.ed.doc;
        if screen_of(doc, id).is_none() && enclosing_component(doc, id).is_none() {
            return section("Interactions", None, vec![note("Put this layer into a frame first. Interactions work inside frames.", cx)], cx);
        }
        let reactions = self.ed.prototype(id).map(|p| p.reactions.clone()).unwrap_or_default();
        let add = ui::tool("link-add", "plus", false, true, cx)
            .debug_selector(|| "link-add".into())
            .tip("Add an interaction")
            .on_click(cx.listener(move |this, _, _, cx| this.add_link(id, cx)))
            .into_any_element();
        let mut rows = Vec::new();
        if reactions.is_empty() {
            rows.push(note("Drag from a round handle of the layer to another frame, or add one here.", cx));
        } else if self.ed.inherits_prototype(id) {
            rows.push(note("These come from the main component. After a change this copy has its own.", cx));
        }
        let open = self.open_at(id);
        for (i, r) in reactions.iter().enumerate() {
            let row = self.link_row(id, i, r, open == Some(i), cx);
            rows.push(row);
            if open == Some(i) {
                rows.push(self.link_body(id, r, window, cx));
            }
        }
        let own = self.ed.doc.get(id).is_some_and(|n| !n.prototype.is_empty() && (n.component.source.is_some() || instance_component(n).is_some()));
        if own {
            rows.push(row(vec![
                ui::button("link-follow", "Follow the main component", false, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        let done = this.ed.clear_prototype(&[id]);
                        this.check(done, cx);
                    }))
                    .into_any_element(),
            ]));
        }
        section("Interactions", Some(add), rows, cx)
    }

    fn link_row(&self, id: NodeId, i: usize, r: &Reaction, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        ui::list_row(("link", i), open, cx)
            .debug_selector(|| format!("link-{i}"))
            .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 10., t.faint))
            .child(div().flex_none().text_color(t.muted).child(trigger_name(&r.trigger)))
            .child(div().flex_1().min_w_0().truncate().child(self.link_summary(r)))
            .child(ui::tool(("link-remove", i), "minus", false, true, cx).tip("Remove this interaction").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove_link(id, i, cx);
            })))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                this.proto.open = Some((id, (!open).then_some(i)));
                cx.notify();
            }))
            .into_any_element()
    }

    fn link_body(&mut self, id: NodeId, r: &Reaction, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let trigger = match &r.trigger {
            Trigger::KeyPress { .. } => "Key".into(),
            t => trigger_name(t),
        };
        let mut first = vec![self.choose_proto(Pick::Trigger, trigger, "What starts it", cx)];
        match &r.trigger {
            Trigger::Swipe { way } => {
                let name = match way {
                    Direction::Left => "Left",
                    Direction::Right => "Right",
                    Direction::Top => "Up",
                    Direction::Bottom => "Down",
                };
                first.push(self.choose_proto(Pick::Way, name, "Which way the finger goes", cx));
            }
            Trigger::Pinch { apart } => {
                let name = if *apart { "Fingers apart" } else { "Fingers together" };
                first.push(self.choose_proto(Pick::Way, name, "How the fingers move", cx));
            }
            Trigger::ValueChange { variable } => {
                let name = self.ed.doc.variables.get(variable).map_or("Missing variable".into(), |v| v.name.clone());
                first.push(self.choose_proto(Pick::Watch, name, "The variable to watch", cx));
            }
            Trigger::ScrollPast { .. } => first.push(self.small_num(Num::At, "How far the frame is scrolled, in pixels", 84., window, cx)),
            Trigger::PointerPast { .. } => {
                first.push(self.small_num(Num::Past(false), "Percent of the width the pointer has passed", 56., window, cx));
                first.push(self.small_num(Num::Past(true), "Percent of the height the pointer has passed", 56., window, cx));
            }
            _ => {}
        }
        if delay_of(&r.trigger).is_some() {
            first.push(self.small_num(Num::Delay, "Wait before it starts, in milliseconds", 84., window, cx));
        } else if let Trigger::KeyPress { keys } = &r.trigger {
            first.push(self.key_button(keys, cx));
        }
        let mut rows = vec![row(first)];
        rows.extend(self.action_rows(id, &r.actions, None, window, cx));
        if moves(&r.actions) {
            rows.extend(self.motion_rows(r, window, cx));
        }
        div().pb(px(6.)).flex().flex_col().gap(px(6.)).children(rows).into_any_element()
    }

    /// Shows the key and listens for another one after a click.
    fn key_button(&self, keys: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let on = self.proto.listening.is_some();
        ui::field_box("key-press", cx)
            .debug_selector(|| "key-press".into())
            .justify_center()
            .cursor_pointer()
            .when(on, |d| d.border_color(t.text))
            .tip("Click, then press the key")
            .child(if on { "Press a key".into() } else { key_label(keys) })
            .on_click(cx.listener(|this, _, window, cx| this.listen(window, cx)))
            .into_any_element()
    }

    /// Takes the next key as that of the open interaction.
    pub fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (weak, here) = (cx.weak_entity(), window.window_handle());
        self.settle(cx);
        self.proto.listening = Some(cx.intercept_keystrokes(move |e, window, cx| {
            if window.window_handle() != here {
                return;
            }
            let Some(keys) = crate::canvas::present::key_of(&e.keystroke) else { return };
            cx.stop_propagation();
            let _ = weak.update(cx, |this, cx| {
                // The subscription ends after this call, not in the middle of it.
                let old = this.proto.listening.take();
                cx.defer(|_| drop(old));
                if this.open_link().is_some_and(|(_, _, r)| matches!(r.trigger, Trigger::KeyPress { .. })) {
                    this.change_link(cx, |r| r.trigger = Trigger::KeyPress { keys });
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn action_rows(&mut self, id: NodeId, actions: &[Action], list: List, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Theme::get(cx);
        let mut out = Vec::new();
        for (at, a) in actions.iter().enumerate() {
            let spot = Spot { list, at: at as u8 };
            let mut head = vec![self.choose_proto(Pick::Action(spot), action_name(a), "What it does", cx)];
            // The last action goes with the whole interaction.
            if list.is_some() || actions.len() > 1 {
                head.push(
                    ui::tool(SharedString::from(format!("act-remove-{spot:?}")), "minus", false, true, cx)
                        .tip("Remove this action")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_link(cx, |r| {
                                if let Some(list) = list_mut(r, spot.list).filter(|l| l.len() > spot.at as usize) {
                                    list.remove(spot.at as usize);
                                }
                            });
                        }))
                        .into_any_element(),
                );
            }
            out.push(row(head));
            out.extend(self.action_body(id, a, spot, window, cx));
        }
        let add = ui::stop(div().id(SharedString::from(format!("add-action-{list:?}"))))
            .debug_selector(|| format!("add-action-{list:?}"))
            .h(px(24.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(t.muted)
            .hover(|s| s.bg(t.hover).text_color(t.text))
            .child(ui::icon("plus", 11., t.muted))
            .child(if actions.is_empty() { "Add an action" } else { "Add another action" })
            .on_click(cx.listener(move |this, e, _, cx| {
                this.settle(cx);
                this.open_menu(crate::overlays::menus::Menu::Choose(Choice::Proto(Pick::AddAction(list))), e, cx);
            }));
        out.push(add.into_any_element());
        out
    }

    fn action_body(&mut self, id: NodeId, a: &Action, spot: Spot, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(dest) = target_of(a) {
            let help = if matches!(a, Action::ScrollTo { .. }) { "The layer to scroll to" } else { "Where it leads" };
            out.push(row(vec![self.choose_proto(Pick::Target(spot), self.name_of_layer(dest), help, cx)]));
        }
        match a {
            Action::Navigate { preserve_scroll, .. } => {
                out.push(self.flag("Keep the scroll position", *preserve_scroll, spot, cx, |a| {
                    if let Action::Navigate { preserve_scroll, .. } = a {
                        *preserve_scroll = !*preserve_scroll;
                    }
                }));
            }
            Action::OpenOverlay { position, close_on_click_outside, background, .. } => {
                let name = PLACES.iter().find(|p| p.1 == *position).map_or("", |p| p.0);
                out.push(row(vec![self.choose_proto(Pick::Place(spot), name, "Where the overlay shows", cx)]));
                if *position == OverlayPosition::Manual {
                    out.push(row(vec![
                        self.num(Prop::Proto(Num::X(spot)), "X", "Offset to the right of the layer", window, cx),
                        self.num(Prop::Proto(Num::Y(spot)), "Y", "Offset below the top of the layer", window, cx),
                    ]));
                }
                out.push(self.flag("Close with a click outside", *close_on_click_outside, spot, cx, |a| {
                    if let Action::OpenOverlay { close_on_click_outside, .. } = a {
                        *close_on_click_outside = !*close_on_click_outside;
                    }
                }));
                out.push(self.flag("Color behind it", background.is_some(), spot, cx, |a| {
                    if let Action::OpenOverlay { background, .. } = a {
                        *background = if background.is_some() { None } else { Some(Color::BLACK.with_alpha(0.4)) };
                    }
                }));
                if background.is_some() {
                    out.push(row(vec![self.color_row(Target::Veil(spot), window, cx)]));
                }
            }
            Action::ScrollTo { .. } => out.push(row(vec![
                self.num(Prop::Proto(Num::X(spot)), "X", "Offset from the layer, to the right", window, cx),
                self.num(Prop::Proto(Num::Y(spot)), "Y", "Offset from the layer, downwards", window, cx),
            ])),
            Action::OpenUrl { url, .. } => {
                out.push(row(vec![self.text_box(Text::Url(spot), url, "https://", "Address of a web page", window, cx)]));
            }
            Action::SetVariable { variable, value } => {
                let name = self.ed.doc.variables.get(variable).map_or("Missing variable".into(), |v| v.name.clone());
                let shown = self.written(value);
                out.push(row(vec![
                    self.choose_proto(Pick::Variable(spot), name, "The variable to change", cx),
                    self.text_box(Text::Value(spot), &shown, "Value", "A value or a sum such as {Count} + 1", window, cx),
                ]));
            }
            Action::SetVariableMode { collection, mode } => {
                out.push(row(vec![self.choose_proto(Pick::Mode(spot), self.mode_name(collection, mode), "The mode to switch to", cx)]));
            }
            Action::Conditional { branches, otherwise } => {
                let inside = |rows: Vec<AnyElement>| div().pl(px(12.)).flex().flex_col().gap(px(6.)).children(rows).into_any_element();
                // A condition inside another one can come from a Figma file. It is kept, but only shown.
                if spot.list.is_some() {
                    out.push(note(format!("{} branches. Nested conditions cannot be changed here.", branches.len()), cx));
                    return out;
                }
                for (i, (test, then)) in branches.iter().enumerate() {
                    let shown = self.written(test);
                    out.push(note(if i == 0 { "If" } else { "Else if" }, cx));
                    out.push(row(vec![self.text_box(
                        Text::Test(spot.at, i as u8),
                        &shown,
                        "Condition",
                        "True or false, such as {Count} >= 3 or {Done}",
                        window,
                        cx,
                    )]));
                    let rows = self.action_rows(id, then, Some((spot.at, i as u8)), window, cx);
                    out.push(inside(rows));
                }
                out.push(note("Else", cx));
                let rows = self.action_rows(id, otherwise, Some((spot.at, branches.len() as u8)), window, cx);
                out.push(inside(rows));
            }
            Action::MediaControl { .. } | Action::Animation { .. } => out.push(note("This cannot be played here.", cx)),
            _ => {}
        }
        out
    }

    /// A switch of one action.
    fn flag(&self, label: &'static str, on: bool, spot: Spot, cx: &mut Context<Self>, flip: impl Fn(&mut Action) + Copy + 'static) -> AnyElement {
        let id = SharedString::from(format!("{label}-{spot:?}"));
        let t = Theme::get(cx);
        div()
            .h(px(ui::LINE))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(label))
            .child(ui::toggle(id, on, cx).aria_label(label).debug_selector(|| format!("flag-{label}")).on_click(cx.listener(move |this, _, _, cx| {
                this.change_link(cx, |r| {
                    if let Some(a) = action_mut(r, spot) {
                        flip(a);
                    }
                });
            })))
            .into_any_element()
    }

    pub fn small_num(&mut self, num: Num, tip: &'static str, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div().w(px(width)).flex().flex_none().child(self.num(Prop::Proto(num), "", tip, window, cx)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_shown_the_way_they_are_printed() {
        assert_eq!(key_label(&key_name("ctrl+shift+left").unwrap()), "Ctrl+Shift+Left");
        assert_eq!(key_label("k"), "K");
        assert_eq!(trigger_name(&Trigger::KeyPress { keys: "escape".into() }), "Key Esc");
        assert_eq!(trigger_name(&Trigger::MouseEnter { delay_ms: 40 }), "Mouse enters");
    }
}
