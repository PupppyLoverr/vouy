// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Interactions between frames, starting points, scrolling and the device of the prototype.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use vds_doc::{
    Action, Color, Command, Direction, Document, DragRule, Easing, Expression, Field, Flow, History, Node, NodeId, NodeKind, Overflow, PrototypeDevice,
    PrototypeProps, Reaction, Transition, TransitionKind, Trigger, Vec2, enclosing_component, instance_component, variant_set,
};
use vds_engine::edit::Tx;

use super::*;
use crate::editor::{EditError, EditResult, Editor};

pub const MAX_REACTIONS: usize = 32;
/// Actions of one interaction, those inside conditions included.
pub const MAX_ACTIONS: usize = 32;
pub const MAX_DELAY_MS: u32 = 600_000;
pub const MAX_DURATION_MS: u32 = 10_000;
pub const MAX_FLOWS: usize = 500;
pub const MAX_URL: usize = 2048;
const MAX_NAME: usize = 200;
const MAX_NESTING: usize = 4;
const MAX_OFFSET: f32 = 1e6;
const FROM_MAIN: &str = "These interactions come from the main component. Change them there.";

/// The curves an app offers, with their names.
pub const EASINGS: [(&str, Easing); 11] = [
    ("Linear", Easing::Linear),
    ("Ease in", Easing::EaseIn),
    ("Ease out", Easing::EaseOut),
    ("Ease in and out", Easing::EaseInOut),
    ("Ease in back", Easing::EaseInBack),
    ("Ease out back", Easing::EaseOutBack),
    ("Ease in and out back", Easing::EaseInOutBack),
    ("Gentle", Easing::Spring { mass: 1., stiffness: 100., damping: 15. }),
    ("Quick", Easing::Spring { mass: 1., stiffness: 300., damping: 20. }),
    ("Bouncy", Easing::Spring { mass: 1., stiffness: 600., damping: 15. }),
    ("Slow", Easing::Spring { mass: 1., stiffness: 80., damping: 20. }),
];

pub const DEFAULT_TRANSITION: Transition = Transition { kind: TransitionKind::Dissolve, easing: Easing::EaseOut, duration_ms: 300 };

/// Name, size and corner radius of the screens to present on.
pub const DEVICES: [(&str, [f32; 2], f32); 7] = [
    ("iPhone 15", [393., 852.], 48.),
    ("iPhone 15 Pro Max", [430., 932.], 52.),
    ("Android Large", [360., 800.], 32.),
    ("iPad mini", [744., 1133.], 28.),
    ("MacBook Air", [1280., 832.], 12.),
    ("Desktop", [1440., 1024.], 8.),
    ("Presentation", [1920., 1080.], 0.),
];

/// The size the prototype is shown in, if a device is chosen.
pub fn device_size(d: &PrototypeDevice) -> Option<Vec2> {
    let known = || DEVICES.iter().find(|k| d.preset.as_deref() == Some(k.0)).map(|k| Vec2::new(k.1[0], k.1[1]));
    d.size.or_else(known).filter(|s| [s.x, s.y].iter().all(|v| (1. ..=10_000.).contains(v)))
}

/// What a layer does while the frame around it scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollPosition {
    #[default]
    Scrolls,
    Fixed,
    /// Scrolls until it reaches the edge of the frame and stays there.
    Sticky,
}

impl Editor {
    /// The interactions and scrolling of a layer. A layer in an instance without
    /// its own has those of the main component.
    pub fn prototype(&self, id: NodeId) -> EditResult<Cow<'_, PrototypeProps>> {
        layer(&self.doc, id)?;
        Ok(prototype_of(&self.doc, id))
    }

    /// Whether what [`Editor::prototype`] gives comes from the main component.
    pub fn inherits_prototype(&self, id: NodeId) -> bool {
        self.doc.get(id).is_some_and(|n| n.prototype.is_empty() && inherited(&self.doc, n).is_some())
    }

    /// Adds an interaction and returns its place in the list.
    pub fn add_reaction(&mut self, id: NodeId, reaction: Reaction) -> EditResult<usize> {
        let (at, _) = self.transact(|doc, tx| {
            let reaction = checked(doc, id, reaction)?;
            edit_props(doc, tx, id, |p| {
                if p.reactions.len() >= MAX_REACTIONS {
                    return Err(EditError::invalid(format!("A layer can have at most {MAX_REACTIONS} interactions.")));
                }
                p.reactions.push(reaction);
                Ok(p.reactions.len() - 1)
            })
        })?;
        Ok(at)
    }

    pub fn set_reaction(&mut self, id: NodeId, index: usize, reaction: Reaction) -> EditResult {
        self.transact(|doc, tx| {
            let reaction = checked(doc, id, reaction)?;
            edit_props(doc, tx, id, |p| {
                *p.reactions.get_mut(index).ok_or_else(no_reaction)? = reaction;
                Ok(())
            })
        })?;
        Ok(())
    }

    /// Shows a changed interaction without an undo step, for a value that is being
    /// dragged. [`Editor::commit_live`] keeps it, [`Editor::cancel_live`] drops it.
    pub fn preview_reaction(&mut self, id: NodeId, index: usize, reaction: Reaction) -> EditResult {
        let reaction = checked(&self.doc, id, reaction)?;
        if index >= prototype_of(&self.doc, id).reactions.len() {
            return Err(no_reaction());
        }
        self.preview(|doc, ed| {
            let mut p = prototype_of(doc, id).into_owned();
            if let Some(r) = p.reactions.get_mut(index) {
                *r = reaction;
            }
            if let Some(n) = ed.node(doc, id) {
                n.prototype = p.into();
            }
        });
        Ok(())
    }

    pub fn remove_reaction(&mut self, id: NodeId, index: usize) -> EditResult {
        self.transact(|doc, tx| {
            edit_props(doc, tx, id, |p| {
                if index >= p.reactions.len() {
                    return Err(no_reaction());
                }
                p.reactions.remove(index);
                Ok(())
            })
        })?;
        Ok(())
    }

    /// Links a layer to a frame, or a variant to another one of its set. A layer
    /// that already goes somewhere on a click goes to the new frame instead.
    /// Returns the place of the interaction.
    pub fn connect(&mut self, id: NodeId, to: NodeId) -> EditResult<usize> {
        layer(&self.doc, id)?;
        let variant = same_set(&self.doc, id, to);
        let (action, transition) = match variant {
            true => (Action::ChangeTo { dest: to }, Some(Transition { kind: TransitionKind::SmartAnimate, ..DEFAULT_TRANSITION })),
            false => (Action::Navigate { dest: screen_of(&self.doc, to).unwrap_or(to), preserve_scroll: false }, Some(DEFAULT_TRANSITION)),
        };
        let p = prototype_of(&self.doc, id);
        let old = p.reactions.iter().position(|r| {
            r.trigger == Trigger::OnClick && matches!((r.actions.as_slice(), variant), ([Action::Navigate { .. }], false) | ([Action::ChangeTo { .. }], true))
        });
        match old {
            Some(at) => {
                let r = Reaction { actions: vec![action], ..p.reactions[at].clone() };
                self.set_reaction(id, at, r).map(|()| at)
            }
            None => self.add_reaction(id, Reaction { trigger: Trigger::OnClick, actions: vec![action], transition }),
        }
    }

    /// Drops interactions and scrolling. Layers in an instance follow the main component again.
    pub fn clear_prototype(&mut self, ids: &[NodeId]) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if let Some(n) = tx.ed.node(doc, *id) {
                    n.prototype = PrototypeProps { videos: std::mem::take(&mut n.prototype.videos), ..Default::default() }.into();
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// In which directions frames scroll when they hold more than they show.
    pub fn set_overflow(&mut self, ids: &[NodeId], overflow: Overflow) -> EditResult {
        self.transact(|doc, tx| {
            for id in ids {
                if layer(doc, *id)?.kind.frame_props().is_none() {
                    return Err(EditError::invalid("Only frames can scroll."));
                }
                edit_props(doc, tx, *id, |p| {
                    p.overflow = overflow;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn scroll_position(&self, id: NodeId) -> ScrollPosition {
        let Some(parent) = self.doc.get(id).and_then(|n| n.parent) else { return ScrollPosition::Scrolls };
        let p = prototype_of(&self.doc, parent);
        match (p.fixed_children.contains(&id), p.sticky_children.contains(&id)) {
            (true, _) => ScrollPosition::Fixed,
            (_, true) => ScrollPosition::Sticky,
            _ => ScrollPosition::Scrolls,
        }
    }

    /// What layers directly inside a frame do while it scrolls.
    pub fn set_scroll_position(&mut self, ids: &[NodeId], position: ScrollPosition) -> EditResult {
        self.transact(|doc, tx| {
            for id in ids {
                let parent = parent_of(doc, *id)?;
                if get(doc, parent)?.kind.frame_props().is_none() {
                    return Err(EditError::invalid("Only layers directly inside a frame can stay in place."));
                }
                edit_props(doc, tx, parent, |p| {
                    p.fixed_children.retain(|c| c != id);
                    p.sticky_children.retain(|c| c != id);
                    match position {
                        ScrollPosition::Scrolls => {}
                        ScrollPosition::Fixed => p.fixed_children.push(*id),
                        ScrollPosition::Sticky => p.sticky_children.push(*id),
                    }
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Lets layers be dragged in a prototype, or no longer.
    pub fn set_drag(&mut self, ids: &[NodeId], rule: Option<DragRule>) -> EditResult {
        if let Some(r) = &rule {
            let fine = |v: &Vec2| v.x.is_finite() && v.y.is_finite();
            if r.snaps.len() > 200 || ![r.min, r.max].iter().chain(&r.snaps).all(fine) {
                return Err(EditError::invalid("Use real numbers, and at most 200 snap points."));
            }
            if r.min.x > r.max.x || r.min.y > r.max.y {
                return Err(EditError::invalid("The lower limit is above the upper one."));
            }
        }
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if screen_of(doc, *id) == Some(*id) {
                    return Err(EditError::invalid("Drag a layer inside a frame."));
                }
                edit_props(doc, tx, *id, |p| {
                    p.drag = rule.clone();
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// The drag limits while a number is changed, without an undo step.
    pub fn preview_drag(&mut self, id: NodeId, rule: DragRule) -> EditResult {
        layer(&self.doc, id)?;
        self.preview(|doc, ed| {
            let mut p = prototype_of(doc, id).into_owned();
            p.drag = Some(rule);
            if let Some(n) = ed.node(doc, id) {
                n.prototype = p.into();
            }
        });
        Ok(())
    }

    /// Makes a layer with text a form field of a prototype, or no longer.
    pub fn set_field(&mut self, id: NodeId, field: Option<Field>) -> EditResult {
        self.transact(|doc, tx| {
            layer(doc, id)?;
            if let Some(f) = &field {
                let mut text = false;
                doc.walk(id, |n, _| text |= matches!(n.kind, NodeKind::Text(_)));
                if !text {
                    return Err(EditError::invalid("A field needs a text layer for what is typed."));
                }
                if let Some(e) = f.error
                    && (e == id || doc.is_ancestor(e, id) || screen_of(doc, e) != screen_of(doc, id))
                {
                    return Err(EditError::invalid("The error message is another layer of the same frame."));
                }
                if f.min_length > 500 {
                    return Err(EditError::invalid("A field takes at most 500 characters."));
                }
            }
            edit_props(doc, tx, id, |p| {
                p.field = field.clone();
                Ok(())
            })
        })?;
        Ok(())
    }

    /// Makes the timeline of a frame follow its scroll position.
    pub fn set_scroll_linked(&mut self, ids: &[NodeId], linked: bool) -> EditResult {
        self.transact(|doc, tx| {
            for id in ids {
                if layer(doc, *id)?.kind.frame_props().is_none() || screen_of(doc, *id) != Some(*id) {
                    return Err(EditError::invalid("Choose a whole frame."));
                }
                edit_props(doc, tx, *id, |p| {
                    p.scroll_linked = linked;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// The starting points on a page, in their order.
    pub fn flows(&self, page: NodeId) -> Vec<&Flow> {
        self.doc.flows.iter().filter(|f| f.page == page).collect()
    }

    /// Makes a frame a starting point. Without a name it gets "Flow 1" and so on.
    pub fn add_flow(&mut self, start: NodeId, name: Option<&str>) -> EditResult {
        self.edit_flows(|doc, flows| {
            if screen_of(doc, start) != Some(start) {
                return Err(EditError::invalid("A flow starts at a frame that is not inside another frame."));
            }
            if flows.iter().any(|f| f.start == start) {
                return Err(EditError::invalid("This frame is a starting point already."));
            }
            if flows.len() >= MAX_FLOWS {
                return Err(EditError::invalid(format!("A document can have at most {MAX_FLOWS} flows.")));
            }
            let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
                Some(name) => flow_name(name),
                None => (1..).map(|i| format!("Flow {i}")).find(|n| flows.iter().all(|f| f.name != *n)).unwrap_or_default(),
            };
            let page = doc.page_of(start).ok_or(EditError::NoLayer(start.0))?;
            flows.push(Flow { name, page, start, description: String::new() });
            Ok(())
        })
    }

    pub fn rename_flow(&mut self, start: NodeId, name: &str) -> EditResult {
        self.edit_flows(|_, flows| {
            let at = flow_at(flows, start)?;
            if name.trim().is_empty() {
                return Err(EditError::invalid("A flow needs a name."));
            }
            flows[at].name = flow_name(name);
            Ok(())
        })
    }

    pub fn remove_flow(&mut self, start: NodeId) -> EditResult {
        self.edit_flows(|_, flows| {
            let at = flow_at(flows, start)?;
            flows.remove(at);
            Ok(())
        })
    }

    /// Moves a flow so that it ends up at `index` among those of its page.
    pub fn move_flow(&mut self, start: NodeId, index: usize) -> EditResult {
        self.edit_flows(|_, flows| {
            let flow = flows.remove(flow_at(flows, start)?);
            let mates: Vec<usize> = (0..flows.len()).filter(|i| flows[*i].page == flow.page).collect();
            let at = mates.get(index).copied().or_else(|| mates.last().map(|i| i + 1)).unwrap_or(flows.len());
            flows.insert(at, flow);
            Ok(())
        })
    }

    fn edit_flows(&mut self, f: impl FnOnce(&Document, &mut Vec<Flow>) -> EditResult) -> EditResult {
        self.transact(|doc, tx| {
            let mut flows = doc.flows.clone();
            f(doc, &mut flows)?;
            if flows != doc.flows {
                tx.cmd(doc, Command::SetFlows { flows })?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// The screen the prototype is shown on. Without a size it takes that of the frame.
    pub fn set_prototype_device(&mut self, device: PrototypeDevice) -> EditResult {
        check_device(&device)?;
        if device != self.doc.prototype_device {
            self.exec(Command::SetPrototypeDevice { device })?;
        }
        Ok(())
    }

    /// Shows another screen without an undo step, for a value that is being dragged.
    /// [`Editor::commit_live`] keeps it, [`Editor::cancel_live`] drops it.
    pub fn preview_prototype_device(&mut self, device: PrototypeDevice) -> EditResult {
        check_device(&device)?;
        self.preview(|doc, ed| *ed.device(doc) = device);
        Ok(())
    }
}

fn check_device(device: &PrototypeDevice) -> EditResult {
    if device.size.is_some() && device_size(&PrototypeDevice { preset: None, ..device.clone() }).is_none() {
        return Err(EditError::invalid("The screen must be from 1 to 10000 on each side."));
    }
    if device.background.is_some_and(|c| !sound_color(&c)) || device.preset.as_ref().is_some_and(|p| p.len() > MAX_NAME) {
        return Err(EditError::invalid("This device is not valid."));
    }
    Ok(())
}

fn no_reaction() -> EditError {
    EditError::invalid("This interaction does not exist.")
}

fn flow_name(name: &str) -> String {
    name.trim().chars().take(MAX_NAME).collect()
}

fn flow_at(flows: &[Flow], start: NodeId) -> EditResult<usize> {
    flows.iter().position(|f| f.start == start).ok_or_else(|| EditError::invalid("This frame is not a starting point."))
}

/// Changes the interactions of one layer. A layer that follows its main component starts from a copy.
fn edit_props<T>(doc: &mut Document, tx: &mut Tx, id: NodeId, f: impl FnOnce(&mut PrototypeProps) -> EditResult<T>) -> EditResult<T> {
    let n = layer(doc, id)?;
    let before = prototype_of(doc, id).into_owned();
    let mut p = before.clone();
    let out = f(&mut p)?;
    if p.is_empty() && !before.is_empty() && inherited(doc, n).is_some() {
        return Err(EditError::invalid(FROM_MAIN));
    }
    if p != before
        && let Some(n) = tx.ed.node(doc, id)
    {
        n.prototype = p.into();
    }
    Ok(out)
}

/// The frame that shows `id` as a whole: the outermost one around it, not counting sections and groups.
pub fn screen_of(doc: &Document, id: NodeId) -> Option<NodeId> {
    let n = doc.get(id)?;
    let mut found = None;
    for n in std::iter::once(n).chain(ancestors(doc, id)) {
        if !matches!(n.kind, NodeKind::Page { .. } | NodeKind::Section | NodeKind::BoardSection(_) | NodeKind::Group) {
            found = Some(n);
        }
    }
    found.filter(|n| n.kind.frame_props().is_some() && !matches!(n.kind, NodeKind::ComponentSet(_))).map(|n| n.id)
}

/// The frames of a page that a prototype can show, back to front.
pub fn screens(doc: &Document, page: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut open: Vec<NodeId> = doc.get(page).map(|p| p.children.iter().rev().copied().collect()).unwrap_or_default();
    while let Some(id) = open.pop() {
        match doc.get(id).map(|n| (&n.kind, &n.children)) {
            Some((NodeKind::Section | NodeKind::BoardSection(_) | NodeKind::Group, kids)) => open.extend(kids.iter().rev()),
            Some((NodeKind::Frame(_) | NodeKind::Component(_) | NodeKind::Instance { .. }, _)) => out.push(id),
            _ => {}
        }
    }
    out
}

/// The visible frames to step through, back to front. Main components only count on a page that has nothing else.
pub fn shown_screens(doc: &Document, page: NodeId) -> Vec<NodeId> {
    let mut all = screens(doc, page);
    all.retain(|id| doc.get(*id).is_some_and(|n| n.visible && n.size.x > 0. && n.size.y > 0.));
    let main = |id: &NodeId| doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Component(_)));
    if !all.iter().all(main) {
        all.retain(|id| !main(id));
    }
    all
}

/// The interactions and scrolling that count for a layer: its own, or those of
/// the layer it mirrors, with links into the main component pointed at the copy.
pub fn prototype_of(doc: &Document, id: NodeId) -> Cow<'_, PrototypeProps> {
    let Some(n) = doc.get(id) else { return Cow::Owned(PrototypeProps::default()) };
    if !n.prototype.is_empty() {
        return Cow::Borrowed(&n.prototype);
    }
    let Some(from) = inherited(doc, n) else { return Cow::Borrowed(&n.prototype) };
    let mut p = from.prototype.clone();
    let copy = |c: NodeId| n.children.iter().copied().find(|k| doc.get(*k).is_some_and(|k| k.component.source == Some(c)));
    p.fixed_children = std::mem::take(&mut p.fixed_children).into_iter().filter_map(copy).collect();
    p.sticky_children = std::mem::take(&mut p.sticky_children).into_iter().filter_map(copy).collect();
    if let Some(field) = &mut p.field {
        // The message of a copy is its own copy of that layer.
        let around = std::iter::once(n).chain(ancestors(doc, id)).find(|n| instance_component(n).is_some());
        let mut found = None;
        if let (Some(root), Some(error)) = (around, field.error) {
            doc.walk(root.id, |k, _| {
                if k.component.source == Some(error) {
                    found = Some(k.id);
                }
            });
        }
        field.error = found.or(field.error);
    }
    let main = enclosing_component(doc, from.id);
    let inside = |c: NodeId| main.is_some() && c != main.unwrap_or(c) && enclosing_component(doc, c) == main;
    let mut wanted = HashMap::new();
    for r in &p.reactions {
        each_action(&r.actions, &mut |a| {
            if let Action::ScrollTo { dest, .. } = a
                && inside(*dest)
            {
                wanted.insert(*dest, *dest);
            }
        });
    }
    if !wanted.is_empty() {
        let root = std::iter::once(n).chain(ancestors(doc, id)).find(|n| main.is_some() && instance_component(n) == main);
        if let Some(root) = root {
            doc.walk(root.id, |n, _| {
                if let Some(to) = n.component.source.and_then(|s| wanted.get_mut(&s)) {
                    *to = n.id;
                }
            });
        }
        map_targets(&mut p, &|id| wanted.get(&id).copied().unwrap_or(id));
    }
    Cow::Owned(p.into_inner())
}

/// The layer whose interactions `n` follows while it has none.
fn inherited<'a>(doc: &'a Document, n: &Node) -> Option<&'a Node> {
    let mut at = n.component.source;
    for _ in 0..MAX_DEPTH {
        let Some(s) = at.and_then(|s| doc.get(s)).filter(|s| !is_component(s)) else { break };
        if !s.prototype.is_empty() {
            return Some(s);
        }
        at = s.component.source;
    }
    instance_component(n).and_then(|c| doc.get(c)).filter(|c| !c.prototype.is_empty())
}

/// Calls `f` with every action, those inside conditions included.
pub fn each_action(actions: &[Action], f: &mut dyn FnMut(&Action)) {
    for a in actions {
        f(a);
        if let Action::Conditional { branches, otherwise } = a {
            branches.iter().for_each(|(_, b)| each_action(b, f));
            each_action(otherwise, f);
        }
    }
}

/// The layer an action leads to.
pub fn target_of(a: &Action) -> Option<NodeId> {
    match a {
        Action::Navigate { dest, .. }
        | Action::OpenOverlay { dest, .. }
        | Action::SwapOverlay { dest }
        | Action::ScrollTo { dest, .. }
        | Action::ChangeTo { dest }
        | Action::MediaControl { dest, .. } => Some(*dest),
        Action::Animation { dest, .. } => *dest,
        _ => None,
    }
}

/// Points every link at another layer.
pub(crate) fn map_targets(p: &mut PrototypeProps, to: &dyn Fn(NodeId) -> NodeId) {
    fn visit(actions: &mut [Action], to: &dyn Fn(NodeId) -> NodeId) {
        for a in actions {
            match a {
                Action::Navigate { dest, .. }
                | Action::OpenOverlay { dest, .. }
                | Action::SwapOverlay { dest }
                | Action::ScrollTo { dest, .. }
                | Action::ChangeTo { dest }
                | Action::MediaControl { dest, .. } => *dest = to(*dest),
                Action::Animation { dest: Some(dest), .. } => *dest = to(*dest),
                Action::Conditional { branches, otherwise } => {
                    branches.iter_mut().for_each(|(_, b)| visit(b, to));
                    visit(otherwise, to);
                }
                _ => {}
            }
        }
    }
    p.reactions.iter_mut().for_each(|r| visit(&mut r.actions, to));
    p.fixed_children.iter_mut().chain(&mut p.sticky_children).for_each(|c| *c = to(*c));
    if let Some(error) = p.field.as_mut().and_then(|f| f.error.as_mut()) {
        *error = to(*error);
    }
}

/// Drops the actions that `keep` refuses, and interactions and conditions this leaves empty.
pub(crate) fn retain_actions(p: &mut PrototypeProps, keep: &dyn Fn(&Action) -> bool) {
    fn visit(actions: &mut Vec<Action>, keep: &dyn Fn(&Action) -> bool) {
        actions.retain_mut(|a| {
            if !keep(a) {
                return false;
            }
            let Action::Conditional { branches, otherwise } = a else { return true };
            branches.iter_mut().for_each(|(_, b)| visit(b, keep));
            visit(otherwise, keep);
            !otherwise.is_empty() || branches.iter().any(|(_, b)| !b.is_empty())
        });
    }
    p.reactions.retain_mut(|r| {
        let had = !r.actions.is_empty();
        visit(&mut r.actions, keep);
        !had || !r.actions.is_empty()
    });
}

/// Whether everything an action names is in the document.
fn holds(doc: &Document, a: &Action) -> bool {
    let known = |e: &Expression| !e.within_limits() || e.variables().iter().all(|v| doc.variables.contains_key(v));
    match a {
        Action::ChangeTo { dest } => doc.get(*dest).is_some_and(is_component),
        Action::SetVariable { variable, value } => doc.variables.contains_key(variable) && known(value),
        Action::SetVariableMode { collection, mode } => doc.variable_collections.get(collection).is_some_and(|c| c.modes.iter().any(|m| m.id == *mode)),
        Action::Conditional { branches, .. } => branches.iter().all(|(e, _)| known(e)),
        a => target_of(a).is_none_or(|d| doc.get(d).is_some_and(|n| !matches!(n.kind, NodeKind::Page { .. }))),
    }
}

/// What links must become now that layers they name are gone.
struct Mended {
    props: Vec<(NodeId, PrototypeProps)>,
    flows: Option<Vec<Flow>>,
}

fn mended(doc: &Document) -> Mended {
    let mut props = Vec::new();
    for n in doc.nodes.values().filter(|n| !n.prototype.is_empty()) {
        let p = &n.prototype;
        let mut fine = p.fixed_children.iter().chain(&p.sticky_children).all(|c| n.children.contains(c));
        for r in &p.reactions {
            each_action(&r.actions, &mut |a| fine &= holds(doc, a));
        }
        let lost = |p: &PrototypeProps| p.field.as_ref().and_then(|f| f.error).is_some_and(|e| doc.get(e).is_none());
        if !fine || lost(p) {
            let mut p = p.clone();
            if lost(&p)
                && let Some(f) = &mut p.field
            {
                f.error = None;
            }
            retain_actions(&mut p, &|a| holds(doc, a));
            p.fixed_children.retain(|c| n.children.contains(c));
            p.sticky_children.retain(|c| n.children.contains(c));
            props.push((n.id, p.into_inner()));
        }
    }
    let mut seen = HashSet::new();
    let flows: Vec<Flow> = doc
        .flows
        .iter()
        .filter(|f| screen_of(doc, f.start) == Some(f.start) && seen.insert(f.start))
        .filter_map(|f| Some(Flow { page: doc.page_of(f.start)?, ..f.clone() }))
        .collect();
    Mended { props, flows: (flows != doc.flows).then_some(flows) }
}

/// Takes away links to layers that no longer exist, as part of the last undo step.
pub(crate) fn mend_links(doc: &mut Document, hist: &mut History) {
    let m = mended(doc);
    if m.props.is_empty() && m.flows.is_none() {
        return;
    }
    let mut tx = Tx::new();
    for (id, p) in m.props {
        if let Some(n) = tx.ed.node(doc, id) {
            n.prototype = p.into();
        }
    }
    if let Some(flows) = m.flows {
        let _ = tx.cmd(doc, Command::SetFlows { flows });
    }
    if tx.commit(doc, hist).unwrap_or(false) {
        hist.join_last();
    }
}

/// The same for a document that was just read.
pub(crate) fn mend_document(doc: &mut Document) {
    let m = mended(doc);
    for (id, p) in m.props {
        if let Some(n) = doc.get_mut(id) {
            n.prototype = p.into();
        }
    }
    if let Some(flows) = m.flows {
        doc.flows = flows;
    }
}

/// Whether interactions from a file or the clipboard can be used at all. The error has no full stop.
pub(crate) fn check_limits(p: &PrototypeProps) -> Result<(), String> {
    if let Some(d) = &p.drag {
        let fine = |v: &vds_doc::Vec2| v.x.is_finite() && v.y.is_finite();
        if d.snaps.len() > 200 || ![d.min, d.max].iter().chain(&d.snaps).all(fine) {
            return Err("has a drag rule that cannot be used".into());
        }
    }
    if p.reactions.len() > 1000 {
        return Err("has too many interactions".into());
    }
    for r in &p.reactions {
        let mut count = 0;
        each_action(&r.actions, &mut |_| count += 1);
        if count > 1000 || nesting(&r.actions) > 32 {
            return Err("has an interaction with too many actions".into());
        }
    }
    Ok(())
}

fn nesting(actions: &[Action]) -> usize {
    let inner = |a: &Action| match a {
        Action::Conditional { branches, otherwise } => 1 + branches.iter().map(|(_, b)| nesting(b)).chain([nesting(otherwise)]).max().unwrap_or(0),
        _ => 0,
    };
    actions.iter().map(inner).max().unwrap_or(0)
}

/// Whether `to` is another variant of the component set that `id` belongs to, itself or through an instance.
fn same_set(doc: &Document, id: NodeId, to: NodeId) -> bool {
    let main = std::iter::successors(doc.get(id), |n| n.parent.and_then(|p| doc.get(p))).find_map(|n| match n.kind {
        NodeKind::Component(_) => Some(n.id),
        _ => instance_component(n),
    });
    main != Some(to) && doc.get(to).is_some_and(is_component) && variant_set(doc, to).is_some_and(|set| main.and_then(|m| variant_set(doc, m)) == Some(set))
}

/// A link to a web page as it may be opened: http or https, without anything that could hide where it leads.
pub fn web_address(url: &str) -> Option<&str> {
    let url = url.trim();
    let split = url.split_once("://").filter(|(scheme, _)| ["http", "https"].iter().any(|s| scheme.eq_ignore_ascii_case(s)));
    let host = split?.1.split(['/', '?', '#']).next()?;
    let plain = url.len() <= MAX_URL && !url.chars().any(|c| c.is_control() || c.is_whitespace() || "\"<>\\`".contains(c));
    (plain && !host.is_empty() && !host.contains('@') && !host.starts_with(':')).then_some(url)
}

/// A key with its modifiers in one spelling, such as "Ctrl+Shift+k". Command counts as Ctrl.
pub fn key_name(keys: &str) -> Option<String> {
    let (mut ctrl, mut alt, mut shift, mut key) = (false, false, false, None);
    for part in keys.split('+').map(str::trim) {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" | "meta" | "super" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "" => return None,
            k if key.is_none() && k.chars().count() <= 20 && !k.contains(char::is_whitespace) => {
                key = Some(match k {
                    "esc" => "escape".to_string(),
                    "return" => "enter".into(),
                    "left" | "right" | "up" | "down" => format!("arrow{k}"),
                    k => k.into(),
                })
            }
            _ => return None,
        }
    }
    let mods = [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Shift+")];
    key.map(|k| mods.iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &k)
}

fn sound_color(c: &Color) -> bool {
    [c.r, c.g, c.b, c.a].iter().all(|v| (0. ..=1.).contains(v))
}

/// The interaction as it is stored, or why it cannot be used on this layer.
fn checked(doc: &Document, id: NodeId, mut r: Reaction) -> EditResult<Reaction> {
    layer(doc, id)?;
    if screen_of(doc, id).is_none() && enclosing_component(doc, id).is_none() {
        return Err(EditError::invalid("Put the layer into a frame first. Interactions work inside frames."));
    }
    match &mut r.trigger {
        Trigger::KeyPress { keys } => *keys = key_name(keys).ok_or_else(|| EditError::invalid("Choose a key, with or without Ctrl, Alt and Shift."))?,
        Trigger::GamepadPress { .. } => return Err(EditError::invalid("Game controllers are not supported.")),
        Trigger::MouseEnter { delay_ms }
        | Trigger::MouseLeave { delay_ms }
        | Trigger::MouseDown { delay_ms }
        | Trigger::MouseUp { delay_ms }
        | Trigger::AfterDelay { delay_ms }
        | Trigger::LongPress { delay_ms }
            if *delay_ms > MAX_DELAY_MS =>
        {
            return Err(EditError::invalid(format!("A delay can be at most {} seconds.", MAX_DELAY_MS / 1000)));
        }
        Trigger::PointerPast { x, y } if *x > 100 || *y > 100 => return Err(EditError::invalid("A pointer position goes from 0 to 100 percent.")),
        Trigger::ValueChange { variable } if !doc.variables.contains_key(variable) => return Err(EditError::invalid("Choose a variable to watch.")),
        _ => {}
    }
    let mut count = 0;
    each_action(&r.actions, &mut |_| count += 1);
    if count == 0 {
        return Err(EditError::invalid("An interaction needs an action."));
    }
    if count > MAX_ACTIONS || nesting(&r.actions) > MAX_NESTING {
        return Err(EditError::invalid("This interaction has too many actions."));
    }
    check_actions(doc, id, &mut r.actions)?;
    if let Some(t) = &r.transition {
        check_transition(t)?;
    }
    Ok(r)
}

pub(crate) fn check_transition(t: &Transition) -> EditResult {
    if t.duration_ms > MAX_DURATION_MS {
        return Err(EditError::invalid(format!("An animation can take at most {} seconds.", MAX_DURATION_MS / 1000)));
    }
    let fine = match t.easing {
        Easing::Bezier([x1, y1, x2, y2]) => [x1, x2].iter().all(|x| (0. ..=1.).contains(x)) && [y1, y2].iter().all(|y| (-10. ..=10.).contains(y)),
        Easing::Spring { mass, stiffness, damping } => {
            (0.01..=100.).contains(&mass) && (0.01..=10_000.).contains(&stiffness) && (0. ..=1000.).contains(&damping)
        }
        _ => true,
    };
    if fine { Ok(()) } else { Err(EditError::invalid("This curve is not valid.")) }
}

fn check_actions(doc: &Document, id: NodeId, actions: &mut [Action]) -> EditResult {
    let own = screen_of(doc, id);
    let frame = |dest: NodeId, what: &str| {
        layer(doc, dest)?;
        if screen_of(doc, dest) != Some(dest) {
            return Err(EditError::invalid(format!("{what} a frame that is not inside another frame.")));
        }
        if own == Some(dest) {
            return Err(EditError::invalid("A frame cannot lead to itself."));
        }
        Ok(())
    };
    let small = |v: &Vec2| v.x.abs() <= MAX_OFFSET && v.y.abs() <= MAX_OFFSET;
    let far = || EditError::invalid("That offset is too large.");
    for a in actions {
        match a {
            Action::Navigate { dest, .. } => frame(*dest, "Choose")?,
            Action::SwapOverlay { dest } => frame(*dest, "An overlay must be")?,
            Action::OpenOverlay { dest, offset, background, .. } => {
                frame(*dest, "An overlay must be")?;
                if !small(offset) {
                    return Err(far());
                }
                if background.is_some_and(|c| !sound_color(&c)) {
                    return Err(EditError::invalid("The colour behind the overlay is not valid."));
                }
            }
            Action::ScrollTo { dest, offset } => {
                layer(doc, *dest)?;
                if screen_of(doc, *dest) == Some(*dest) || (screen_of(doc, *dest).is_none() && enclosing_component(doc, *dest).is_none()) {
                    return Err(EditError::invalid("Choose a layer inside a frame to scroll to."));
                }
                if !small(offset) {
                    return Err(far());
                }
            }
            Action::OpenUrl { url, .. } => {
                *url = web_address(url).ok_or_else(|| EditError::invalid("The link must start with http:// or https:// and lead to a web page."))?.into();
            }
            Action::ChangeTo { dest } => {
                layer(doc, *dest)?;
                if !same_set(doc, id, *dest) {
                    return Err(EditError::invalid("Choose another variant of the same component."));
                }
            }
            Action::SetVariable { variable, value } => {
                let v = doc.variables.get(variable).ok_or_else(|| EditError::invalid("This variable does not exist."))?;
                let ty = value.type_of(&|id| doc.variables.get(id).map(|v| v.kind)).map_err(EditError::invalid)?;
                if ty != v.kind.into() {
                    return Err(EditError::invalid(format!("\"{}\" cannot hold a {}.", v.name, ty.name())));
                }
            }
            Action::SetVariableMode { .. } if !holds(doc, a) => return Err(EditError::invalid("This mode does not exist.")),
            Action::Conditional { branches, otherwise } => {
                for (test, then) in branches {
                    let ty = test.type_of(&|id| doc.variables.get(id).map(|v| v.kind)).map_err(EditError::invalid)?;
                    if ty != vds_doc::ExprType::Boolean {
                        return Err(EditError::invalid("A condition must be true or false."));
                    }
                    check_actions(doc, id, then)?;
                }
                check_actions(doc, id, otherwise)?;
            }
            Action::MediaControl { .. } | Action::Animation { .. } => return Err(EditError::invalid("Video and keyframes are not supported.")),
            Action::CloseOverlay | Action::Back | Action::CheckForm | Action::SetVariableMode { .. } => {}
        }
    }
    Ok(())
}

pub fn direction_of(kind: TransitionKind) -> Option<Direction> {
    match kind {
        TransitionKind::Dissolve | TransitionKind::SmartAnimate => None,
        TransitionKind::MoveIn(d) | TransitionKind::MoveOut(d) | TransitionKind::Push(d) | TransitionKind::SlideIn(d) | TransitionKind::SlideOut(d) => Some(d),
    }
}

/// The transition with another direction. Those without one stay as they are.
pub fn with_direction(kind: TransitionKind, d: Direction) -> TransitionKind {
    match kind {
        TransitionKind::Dissolve | TransitionKind::SmartAnimate => kind,
        TransitionKind::MoveIn(_) => TransitionKind::MoveIn(d),
        TransitionKind::MoveOut(_) => TransitionKind::MoveOut(d),
        TransitionKind::Push(_) => TransitionKind::Push(d),
        TransitionKind::SlideIn(_) => TransitionKind::SlideIn(d),
        TransitionKind::SlideOut(_) => TransitionKind::SlideOut(d),
    }
}

/// What each layer of an instance does, for when it no longer follows the main component.
/// The layers come in the order of [`subtree`].
pub(super) fn mirrored(doc: &Document, id: NodeId) -> Vec<(NodeId, PrototypeProps)> {
    let mut out = Vec::new();
    doc.walk(id, |n, _| out.push((n.id, prototype_of(doc, n.id).into_owned())));
    out
}

pub(super) fn take_over(doc: &mut Document, tx: &mut Tx, links: Vec<(NodeId, PrototypeProps)>) {
    for (id, p) in links {
        if doc.get(id).is_some_and(|n| *n.prototype != p && *prototype_of(doc, id) != p)
            && let Some(n) = tx.ed.node(doc, id)
        {
            n.prototype = p.into();
        }
    }
}

pub(super) fn reset(doc: &mut Document, tx: &mut Tx, id: NodeId) {
    for n in subtree(doc, id).iter().filter(|n| !n.prototype.is_empty()) {
        if let Some(n) = tx.ed.node(doc, n.id) {
            n.prototype = Default::default();
        }
    }
}

/// Drops links of pasted layers that would mean something else here. `same` tells that they come from this document.
pub(super) fn drop_foreign(doc: &Document, trees: &mut [Vec<Node>], same: bool) {
    let inside: HashSet<NodeId> = trees.iter().flatten().map(|n| n.id).collect();
    let keep = |a: &Action| match a {
        Action::SetVariable { .. } | Action::SetVariableMode { .. } | Action::Conditional { .. } => same && holds(doc, a),
        a => target_of(a).is_none_or(|id| inside.contains(&id) || (same && holds(doc, a))),
    };
    for n in trees.iter_mut().flatten().filter(|n| !n.prototype.is_empty()) {
        retain_actions(&mut n.prototype, &keep);
        if !same
            && let Some(f) = &mut n.prototype.field
            && f.error.is_some_and(|e| !inside.contains(&e))
        {
            f.error = None;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::ops::arrange::Placement;
    use vds_doc::{ExprValue, OverlayPosition, Rect, Variable, VariableCollection, VariableKind, VariableMode, VariableValue};

    pub fn go(dest: NodeId) -> Reaction {
        Reaction { trigger: Trigger::OnClick, actions: vec![Action::Navigate { dest, preserve_scroll: false }], transition: None }
    }

    pub fn on(trigger: Trigger, action: Action) -> Reaction {
        Reaction { trigger, actions: vec![action], transition: None }
    }

    /// Two frames next to each other and a rectangle in the first.
    pub fn two(e: &mut Editor) -> (NodeId, NodeId, NodeId) {
        let page = e.page();
        let a = frame(e, page, 0., 0., 100., 100.);
        let b = frame(e, page, 200., 0., 100., 100.);
        let r = rect(e, a, 10., 10., 20., 20.);
        (a, b, r)
    }

    /// Two variants, an instance of the first in a frame.
    pub fn variants(e: &mut Editor) -> (NodeId, NodeId, NodeId, NodeId) {
        let page = e.page();
        let set = e.insert(Node { size: Vec2::new(300., 100.), ..Node::new(NodeId(0), NodeKind::ComponentSet(Default::default())) }, page, None).unwrap();
        let mut one = |x| {
            let f = frame(e, page, x, 300., 40., 40.);
            let dot = rect(e, f, 5., 5., 10., 10.);
            e.rename(dot, "Dot").unwrap();
            e.create_component(f).unwrap();
            e.move_to(&[f], set, 0).unwrap();
            f
        };
        let (a, b) = (one(0.), one(100.));
        let screen = frame(e, page, 0., 600., 200., 200.);
        let i = e.create_instance(a, screen, Vec2::new(20., 620.)).unwrap();
        (a, b, screen, i)
    }

    pub fn number(doc: &mut Document, id: &str, value: f32) {
        let mode = VariableMode { id: "m".into(), name: "Mode 1".into() };
        doc.variable_collections.insert(
            "c".into(),
            VariableCollection { id: "c".into(), name: "All".into(), modes: vec![mode], default_mode: "m".into(), variables: vec![id.into()], key: None },
        );
        doc.variables.insert(
            id.into(),
            Variable {
                id: id.into(),
                name: id.into(),
                collection: "c".into(),
                kind: VariableKind::Number,
                values: [("m".to_string(), VariableValue::Number(value))].into(),
                description: String::new(),
                scopes: Vec::new(),
                hidden_from_publishing: false,
                key: None,
            },
        );
    }

    #[test]
    fn interactions_are_added_changed_and_removed() {
        let mut e = editor();
        let (a, b, r) = two(&mut e);
        assert_eq!(one_step(&mut e, |e| e.add_reaction(r, go(b)).unwrap()), 0);
        let slow = Reaction { transition: Some(DEFAULT_TRANSITION), ..go(b) };
        one_step(&mut e, |e| e.set_reaction(r, 0, slow.clone()).unwrap());
        assert_eq!(e.prototype(r).unwrap().reactions, [slow]);
        assert_eq!(refused(&mut e, |e| e.remove_reaction(r, 1)), "This interaction does not exist.");
        assert_eq!(refused(&mut e, |e| e.set_reaction(r, 1, go(b))), "This interaction does not exist.");
        one_step(&mut e, |e| e.remove_reaction(r, 0).unwrap());
        assert!(e.node(r).unwrap().prototype.is_empty());
        for _ in 0..MAX_REACTIONS {
            e.add_reaction(a, go(b)).unwrap();
        }
        refused(&mut e, |e| e.add_reaction(a, go(b)));
        one_step(&mut e, |e| e.clear_prototype(&[a]).unwrap());
        assert!(e.node(a).unwrap().prototype.is_empty());
    }

    #[test]
    fn a_dragged_value_is_one_step() {
        let mut e = editor();
        let (_, b, r) = two(&mut e);
        e.add_reaction(r, Reaction { transition: Some(DEFAULT_TRANSITION), ..go(b) }).unwrap();
        let of = |ms| Reaction { transition: Some(Transition { duration_ms: ms, ..DEFAULT_TRANSITION }), ..go(b) };
        one_step(&mut e, |e| {
            for ms in [310, 400, 500] {
                e.preview_reaction(r, 0, of(ms)).unwrap();
            }
            assert!(e.is_live());
            assert!(e.commit_live());
        });
        assert_eq!(e.node(r).unwrap().prototype.reactions, [of(500)]);
        assert!(e.preview_reaction(r, 0, of(MAX_DURATION_MS + 1)).is_err());
        assert!(e.preview_reaction(r, 3, of(1)).is_err());
    }

    #[test]
    fn interactions_that_make_no_sense_are_refused() {
        let mut e = editor();
        let (a, b, r) = two(&mut e);
        let page = e.page();
        let loose = rect(&mut e, page, 0., 500., 10., 10.);
        number(&mut e.doc, "n", 1.);
        let act = |a| on(Trigger::OnClick, a);
        let nav = |dest| act(Action::Navigate { dest, preserve_scroll: false });
        let link = |url: &str| act(Action::OpenUrl { url: url.into(), new_tab: true });
        let overlay = |x, background| {
            act(Action::OpenOverlay { dest: b, position: OverlayPosition::Manual, offset: Vec2::new(x, 0.), close_on_click_outside: true, background })
        };
        let with = |kind, easing, duration_ms| Reaction { transition: Some(Transition { kind, easing, duration_ms }), ..go(b) };
        let ease = |e| with(TransitionKind::Dissolve, e, 100);
        let set = |v: &str, value| act(Action::SetVariable { variable: v.into(), value });
        let mut deep = act(Action::Back);
        for _ in 0..5 {
            deep = act(Action::Conditional { branches: Vec::new(), otherwise: deep.actions });
        }
        let wide = Color { r: 2., g: 0., b: 0., a: 1. };
        for bad in [
            nav(a),
            nav(r),
            nav(page),
            nav(NodeId(999)),
            act(Action::ScrollTo { dest: b, offset: Vec2::ZERO }),
            act(Action::ScrollTo { dest: r, offset: Vec2::new(f32::NAN, 0.) }),
            act(Action::ChangeTo { dest: b }),
            overlay(f32::INFINITY, None),
            overlay(0., Some(wide)),
            link("javascript:alert(1)"),
            link("file:///etc/passwd"),
            link("https://"),
            link("https://user@evil.test"),
            link("https://a b"),
            link("http://a\u{0}"),
            ease(Easing::Bezier([-0.1, 0., 1., 1.])),
            ease(Easing::Bezier([0., f32::NAN, 1., 1.])),
            ease(Easing::Spring { mass: 0., stiffness: 1., damping: 1. }),
            with(TransitionKind::Dissolve, Easing::Linear, MAX_DURATION_MS + 1),
            on(Trigger::AfterDelay { delay_ms: MAX_DELAY_MS + 1 }, Action::Back),
            on(Trigger::KeyPress { keys: "Ctrl+".into() }, Action::Back),
            on(Trigger::GamepadPress { buttons: "A".into(), device: vds_doc::GamepadDevice::Xbox }, Action::Back),
            set("gone", Expression::number(1.)),
            set("n", Expression::text("x")),
            act(Action::SetVariableMode { collection: "c".into(), mode: "gone".into() }),
            act(Action::Conditional { branches: vec![(Expression::number(1.), vec![Action::Back])], otherwise: Vec::new() }),
            Reaction { actions: Vec::new(), ..go(b) },
            Reaction { actions: vec![Action::Back; MAX_ACTIONS + 1], ..go(b) },
            deep,
        ] {
            let what = format!("{bad:?}");
            let err = refused(&mut e, |e| e.add_reaction(r, bad));
            assert!(!err.is_empty(), "{what}");
        }
        assert!(refused(&mut e, |e| e.add_reaction(loose, go(b))).starts_with("Put the layer into a frame"));
        for good in [
            link(" https://example.com/a?b=c#d "),
            set("n", Expression::Variable("n".into())),
            act(Action::SetVariableMode { collection: "c".into(), mode: "m".into() }),
            act(Action::Conditional {
                branches: vec![(Expression::Literal(ExprValue::Boolean(true)), vec![Action::Back])],
                otherwise: vec![Action::CloseOverlay],
            }),
            overlay(5., Some(Color::BLACK)),
        ] {
            e.add_reaction(r, good).unwrap();
        }
        assert_eq!(e.node(r).unwrap().prototype.reactions[0], link("https://example.com/a?b=c#d"));
    }

    #[test]
    fn keys_have_one_spelling() {
        for (from, to) in [("shift+CMD+K", "Ctrl+Shift+k"), ("Esc", "escape"), (" left ", "arrowleft"), ("Alt + Return", "Alt+enter")] {
            assert_eq!(key_name(from).as_deref(), Some(to));
        }
        for bad in ["", "ctrl", "a+b", "a b"] {
            assert_eq!(key_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn links_leave_with_their_target_and_come_back() {
        let mut e = editor();
        let (a, b, r) = two(&mut e);
        e.add_reaction(r, go(b)).unwrap();
        e.add_reaction(r, Reaction { actions: vec![go(b).actions[0].clone(), Action::Back], ..go(b) }).unwrap();
        e.add_flow(b, None).unwrap();
        e.set_scroll_position(&[r], ScrollPosition::Sticky).unwrap();
        one_step(&mut e, |e| e.delete(&[b]).unwrap());
        assert_eq!(e.node(r).unwrap().prototype.reactions, [Reaction { actions: vec![Action::Back], ..go(b) }]);
        assert!(e.doc.flows.is_empty());
        one_step(&mut e, |e| e.delete(&[r]).unwrap());
        assert!(e.node(a).unwrap().prototype.is_empty());
        e.undo().unwrap();
        e.undo().unwrap();
        assert_eq!((e.node(r).unwrap().prototype.reactions.len(), e.doc.flows.len()), (2, 1));
        assert_eq!(e.scroll_position(r), ScrollPosition::Sticky);
    }

    #[test]
    fn a_page_takes_its_flows_and_the_links_to_it_along() {
        let mut e = editor();
        let first = e.page();
        let (_, b, r) = two(&mut e);
        let second = e.add_page(None).unwrap();
        let far = frame(&mut e, second, 0., 0., 50., 50.);
        e.add_reaction(r, go(far)).unwrap();
        e.add_flow(far, Some("Far")).unwrap();
        one_step(&mut e, |e| e.move_to(&[b], second, 0).unwrap());
        one_step(&mut e, |e| e.remove_page(second).unwrap());
        assert!(e.node(r).unwrap().prototype.is_empty() && e.doc.flows.is_empty());
        e.set_page(first).unwrap();
    }

    #[test]
    fn flows() {
        let mut e = editor();
        let (a, b, r) = two(&mut e);
        let page = e.page();
        let c = frame(&mut e, page, 0., 300., 50., 50.);
        one_step(&mut e, |e| e.add_flow(a, None).unwrap());
        e.add_flow(b, Some(" Shop ")).unwrap();
        e.add_flow(c, None).unwrap();
        let names = |e: &Editor| e.flows(page).iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&e), ["Flow 1", "Shop", "Flow 2"]);
        assert_eq!(refused(&mut e, |e| e.add_flow(a, None)), "This frame is a starting point already.");
        refused(&mut e, |e| e.add_flow(r, None));
        one_step(&mut e, |e| e.move_flow(c, 0).unwrap());
        assert_eq!(names(&e), ["Flow 2", "Flow 1", "Shop"]);
        e.move_flow(c, 9).unwrap();
        assert_eq!(names(&e), ["Flow 1", "Shop", "Flow 2"]);
        one_step(&mut e, |e| e.rename_flow(b, "Buy").unwrap());
        refused(&mut e, |e| e.rename_flow(b, "  "));
        refused(&mut e, |e| e.rename_flow(r, "x"));
        one_step(&mut e, |e| e.remove_flow(a).unwrap());
        assert_eq!(names(&e), ["Buy", "Flow 2"]);
        // A frame that moves into another one is no longer a place to start from.
        e.move_to(&[c], a, 0).unwrap();
        assert_eq!(names(&e), ["Buy"]);
        // On another page the flow goes along.
        let second = e.add_page(None).unwrap();
        one_step(&mut e, |e| e.move_to(&[b], second, 0).unwrap());
        assert_eq!((e.flows(page).len(), e.flows(second).len()), (0, 1));
    }

    #[test]
    fn scrolling_and_the_device() {
        let mut e = editor();
        let (a, _, r) = two(&mut e);
        let page = e.page();
        one_step(&mut e, |e| e.set_overflow(&[a], Overflow::Vertical).unwrap());
        assert_eq!(refused(&mut e, |e| e.set_overflow(&[a, r], Overflow::Both)), "Only frames can scroll.");
        one_step(&mut e, |e| e.set_scroll_position(&[r], ScrollPosition::Fixed).unwrap());
        assert_eq!(e.scroll_position(r), ScrollPosition::Fixed);
        one_step(&mut e, |e| e.move_to(&[r], page, 0).unwrap());
        assert_eq!(e.scroll_position(r), ScrollPosition::Scrolls);
        refused(&mut e, |e| e.set_scroll_position(&[r], ScrollPosition::Fixed));
        let phone = PrototypeDevice { preset: Some("iPhone 15".into()), size: None, background: Some(Color::BLACK) };
        one_step(&mut e, |e| e.set_prototype_device(phone.clone()).unwrap());
        assert_eq!(device_size(&e.doc.prototype_device), Some(Vec2::new(393., 852.)));
        for size in [Vec2::new(0., 10.), Vec2::new(f32::NAN, 10.), Vec2::new(10., 1e9)] {
            refused(&mut e, |e| e.set_prototype_device(PrototypeDevice { size: Some(size), ..Default::default() }));
        }
        let wide = |w| PrototypeDevice { size: Some(Vec2::new(w, 800.)), ..Default::default() };
        one_step(&mut e, |e| {
            e.preview_prototype_device(wide(500.)).unwrap();
            e.preview_prototype_device(wide(600.)).unwrap();
            assert!(e.preview_prototype_device(wide(0.)).is_err());
            assert!(e.commit_live());
        });
        assert_eq!(e.doc.prototype_device, wide(600.));
        e.preview_prototype_device(wide(900.)).unwrap();
        e.cancel_live();
        assert_eq!(e.doc.prototype_device, wide(600.));
    }

    #[test]
    fn copies_lead_where_the_original_does() {
        let mut e = editor();
        let (a, b, r) = two(&mut e);
        e.add_reaction(r, go(b)).unwrap();
        e.add_reaction(a, on(Trigger::OnClick, Action::ScrollTo { dest: r, offset: Vec2::ZERO })).unwrap();
        e.set_scroll_position(&[r], ScrollPosition::Fixed).unwrap();
        let copy = e.duplicate(&[a], Vec2::new(0., 200.)).unwrap()[0];
        let inner = children(&e, copy)[0];
        assert_eq!(e.node(inner).unwrap().prototype.reactions, [go(b)]);
        assert_eq!(target_of(&e.node(copy).unwrap().prototype.reactions[0].actions[0]), Some(inner));
        assert_eq!(e.scroll_position(inner), ScrollPosition::Fixed);
        // Copied together, they lead to each other.
        let both = e.duplicate(&[a, b], Vec2::new(0., 400.)).unwrap();
        let inner = children(&e, both[0])[0];
        assert_eq!(e.node(inner).unwrap().prototype.reactions, [go(both[1])]);

        let clip = e.copy(&[a]).unwrap();
        let page = e.page();
        let pasted = one_step(&mut e, |e| e.paste(&clip, Some(page), Some(Vec2::new(0., 900.))).unwrap()[0]);
        let inner = children(&e, pasted)[0];
        assert_eq!(e.node(inner).unwrap().prototype.reactions, [go(b)]);
        // The same numbers mean other layers in another document.
        let mut other = editor();
        let page = other.page();
        for i in 0..6 {
            frame(&mut other, page, i as f32 * 100., 0., 50., 50.);
        }
        let pasted = other.paste(&clip, Some(page), None).unwrap()[0];
        let inner = children(&other, pasted)[0];
        assert!(other.node(inner).unwrap().prototype.is_empty());
        assert_eq!(target_of(&other.node(pasted).unwrap().prototype.reactions[0].actions[0]), Some(inner));
    }

    #[test]
    fn instances_do_what_their_component_does() {
        let mut e = editor();
        let page = e.page();
        let main = frame(&mut e, page, 0., 0., 100., 40.);
        let r = rect(&mut e, main, 0., 0., 10., 10.);
        let s = rect(&mut e, main, 20., 0., 10., 10.);
        let to = frame(&mut e, page, 300., 0., 100., 100.);
        let screen = frame(&mut e, page, 600., 0., 100., 100.);
        e.create_component(main).unwrap();
        e.add_reaction(r, go(to)).unwrap();
        e.add_reaction(main, on(Trigger::OnClick, Action::ScrollTo { dest: s, offset: Vec2::ZERO })).unwrap();
        e.set_scroll_position(&[s], ScrollPosition::Fixed).unwrap();
        let i = e.create_instance(main, screen, Vec2::ZERO).unwrap();
        let [ir, is] = children(&e, i)[..] else { panic!() };
        assert!(e.node(ir).unwrap().prototype.is_empty() && e.inherits_prototype(ir));
        assert_eq!(e.prototype(ir).unwrap().reactions, [go(to)]);
        assert_eq!(target_of(&e.prototype(i).unwrap().reactions[0].actions[0]), Some(is));
        assert_eq!(e.scroll_position(is), ScrollPosition::Fixed);
        // A change in the main component is seen in the copy.
        e.add_reaction(r, on(Trigger::WhileHovering, Action::Back)).unwrap();
        assert_eq!(e.prototype(ir).unwrap().reactions.len(), 2);
        // One of its own starts from what it had.
        one_step(&mut e, |e| e.add_reaction(ir, on(Trigger::WhilePressing, Action::Back)).unwrap());
        assert_eq!((e.prototype(ir).unwrap().reactions.len(), e.prototype(r).unwrap().reactions.len()), (3, 2));
        e.edit_nodes(&[r], |n| n.opacity = 0.5).unwrap();
        assert_eq!(e.prototype(ir).unwrap().reactions.len(), 3);
        one_step(&mut e, |e| e.reset_instance(&[i]).unwrap());
        let ir = children(&e, i)[0];
        assert!(e.inherits_prototype(ir));
        e.remove_reaction(ir, 0).unwrap();
        refused(&mut e, |e| e.remove_reaction(ir, 0));
        // Detached, it keeps what it did.
        one_step(&mut e, |e| e.detach(&[i]).unwrap());
        let [ir, is] = children(&e, i)[..] else { panic!() };
        assert_eq!(e.node(ir).unwrap().prototype.reactions.len(), 1);
        assert_eq!(target_of(&e.node(i).unwrap().prototype.reactions[0].actions[0]), Some(is));
    }

    #[test]
    fn a_link_is_made_by_connecting() {
        let mut e = editor();
        let (_, b, r) = two(&mut e);
        let page = e.page();
        let c = frame(&mut e, page, 0., 300., 50., 50.);
        let inner = rect(&mut e, c, 0., 0., 5., 5.);
        assert_eq!(one_step(&mut e, |e| e.connect(r, b).unwrap()), 0);
        assert_eq!(e.prototype(r).unwrap().reactions, [Reaction { transition: Some(DEFAULT_TRANSITION), ..go(b) }]);
        assert_eq!(one_step(&mut e, |e| e.connect(r, inner).unwrap()), 0);
        assert_eq!(e.prototype(r).unwrap().reactions, [Reaction { transition: Some(DEFAULT_TRANSITION), ..go(c) }]);
        let (x, y, _, i) = variants(&mut e);
        e.connect(i, y).unwrap();
        assert_eq!(e.prototype(i).unwrap().reactions[0].actions, [Action::ChangeTo { dest: y }]);
        e.connect(x, y).unwrap();
        e.connect(x, b).unwrap();
        assert_eq!(e.prototype(x).unwrap().reactions.len(), 2);
    }

    #[test]
    fn sections_and_groups_do_not_make_a_screen() {
        let mut e = editor();
        let page = e.page();
        let section = e.insert(Node { size: Vec2::new(500., 500.), ..Node::new(NodeId(0), NodeKind::Section) }, page, None).unwrap();
        let f = e.insert(Node::frame(NodeId(0), Rect::new(0., 0., 50., 50.)), section, None).unwrap();
        let inner = frame(&mut e, f, 0., 0., 10., 10.);
        assert_eq!((screen_of(&e.doc, inner), screen_of(&e.doc, f), screen_of(&e.doc, section)), (Some(f), Some(f), None));
        assert_eq!(screens(&e.doc, page), [f]);
        let bar = frame(&mut e, page, 600., 0., 50., 10.);
        e.create_component(bar).unwrap();
        assert_eq!((screens(&e.doc, page).len(), shown_screens(&e.doc, page)), (2, vec![f]));
        e.set_visible(&[f], false).unwrap();
        assert_eq!(shown_screens(&e.doc, page).len(), 1);
        e.set_visible(&[f], true).unwrap();
        e.place(&[f], Placement { x: Some(5.), ..Default::default() }).unwrap();
        e.add_flow(f, None).unwrap();
    }
}
