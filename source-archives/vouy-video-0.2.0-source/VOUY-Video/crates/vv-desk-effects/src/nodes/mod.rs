//! The graph: the way of a clip's picture through effects, mixes and mattes, drawn from left to right.

pub mod graph;
mod pictures;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, FocusHandle, Focusable, Global, Hsla, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Render, ScrollDelta, ScrollEvent, SharedString, Window, canvas, div, fill, point, prelude::*, px,
};
use vv_core::model::{Clip, Content, Graph, Node, NodeKind, TrackKind};
use vv_core::{Command, Id, ParamMap, registry};

use self::graph::{HIGH, Join, Places, Spot, View, WIDE, find, inputs, title, upstream};
use self::pictures::Pictures;
use crate::commands::{Do, command};
use crate::draw::{area, line, text, wide};
use crate::hand::{self, Hand};
use crate::registry::Registry;
use crate::shows;
use crate::state::{Dragged, app, transport};
use crate::theme::{BW_SEL, R_CLIP, R_SEL, Theme, Type};
use crate::ui::{Choose, Item, Phase, Place, Tone, control_context, item, key_focus, nth, on_control, open_menu, open_picker, outline, paint_picture, presses, toast, toast_with};

pub fn register(r: &mut Registry) {
    let group = "Effects and settings";
    const A_GRAPH: &str = "Select a clip whose effects are a graph first";
    let has = |cx: &App| owner(cx).is_some_and(|c| c.graph.is_some());
    r.command(
        command("nodes.make", "Turn the row into a graph", group, "vector-spline", |_, cx| make(cx)).when(|cx| owner(cx).is_some_and(|c| c.graph.is_none())),
    );
    r.command(command("nodes.remove", "Show it as a row", group, "layers", |_, cx| to_row(cx)).needs_so(|cx| no_row(cx).is_none(), |cx| no_row(cx).unwrap_or_default()));
    r.command(
        command("nodes.arrange", "Tidy the graph", group, "layout-board", |_, cx| {
            cx.set_global(Arranged);
            change("Tidy the graph", cx, |g| graph::arrange(g));
        })
        .needs(has, A_GRAPH),
    );
    r.command(
        command("nodes.add", "Add a step to the graph", group, "plus", |window, cx| {
            app(cx).update(cx, |s, cx| s.show_tool("effects", cx));
            cx.set_global(Adding);
            app(cx).update(cx, |_, cx| cx.notify());
            window.refresh();
        })
        .needs(has, A_GRAPH),
    );
    r.command(
        command("nodes.end", "End the graph at this step", group, "target", |_, cx| {
            if let Some(id) = one_step(cx) {
                change("Change the end of the graph", cx, |g| g.output = id);
            }
        })
        .needs(|cx| one_step(cx).is_some(), "Choose one step of the graph first"),
    );
}

/// The step that is chosen, when it is only one.
fn one_step(cx: &App) -> Option<Id> {
    let c = owner(cx)?;
    let g = c.graph.as_ref()?;
    match shows::steps(c.id, cx)[..] {
        [id] => find(g, id).map(|n| n.id),
        _ => None,
    }
}

/// Why the graph cannot be shown as a row.
fn no_row(cx: &App) -> Option<SharedString> {
    match owner(cx).as_ref().and_then(|c| c.graph.as_ref()) {
        None => Some("Select a clip whose effects are a graph first".into()),
        Some(g) if graph::as_effects(g).is_none() => Some("This graph has a branch, and a row has none".into()),
        _ => None,
    }
}

/// What a step is called: the clip by its own name, everything else by what it does.
pub fn name_of(n: &Node, c: &Clip) -> SharedString {
    if n.kind == NodeKind::Source { c.name.clone().into() } else { title(&n.kind).to_string().into() }
}

/// Where a line goes in, a ring, or comes out, a full dot.
fn port(p: (f32, f32), out: bool, hot: bool, zoom: f32, b: Bounds<Pixels>, t: &Theme, window: &mut Window) {
    let r = (3.5 * zoom.sqrt()).max(3.) + if hot { 1.5 } else { 0. };
    let ink = if hot { t.hand } else { t.dim };
    let dot = Bounds::centered_at(b.origin + point(px(p.0), px(p.1)), gpui::size(px(r * 2.), px(r * 2.)));
    window.paint_quad(fill(dot, if out { ink } else { t.stage }).corner_radii(px(r)).border_widths(px(1.5)).border_color(ink));
}

/// A name that ends in a sign of more where it does not fit.
fn cut_to(name: SharedString, full: f32, room: f32, kind: &Type, window: &Window) -> SharedString {
    if full <= room {
        return name;
    }
    let mut left: String = name.to_string();
    while left.pop().is_some() {
        let short = format!("{}\u{2026}", left.trim_end());
        if wide(short.clone(), kind, window) <= room {
            return short.into();
        }
    }
    "".into()
}

/// The list of steps is wanted, from a key or the field.
struct Adding;

impl Global for Adding {}

/// The graph was put in order a moment ago, so all of it is shown.
struct Arranged;

impl gpui::Global for Arranged {}

/// Steps on the clipboard of this view.
#[derive(Default)]
struct Copied(Vec<Node>);

impl Global for Copied {}

/// The clip whose effects are shown: the topmost selected one that has a picture.
pub fn owner(cx: &App) -> Option<Arc<Clip>> {
    let state = app(cx);
    let s = state.read(cx);
    let has = |c: &Clip| !matches!(c.content, Content::Camera | Content::Null | Content::Caption { .. });
    s.selected_clips().into_iter().rev().find(|(t, c)| t.kind == TrackKind::Video && has(c)).map(|(_, c)| c.clone())
}

/// Changes the graph of the shown clip, as one thing to undo. The work returns whether there is anything to keep.
pub fn change<R>(label: &str, cx: &mut App, work: impl FnOnce(&mut Graph) -> R) -> Option<R> {
    let c = owner(cx)?;
    let mut g = (**c.graph.as_ref()?).clone();
    let r = work(&mut g);
    app(cx).update(cx, |s, cx| s.edit_all(label, vec![Command::SetGraph { clip: c.id, graph: Some(g.into()) }], cx))?;
    Some(r)
}

fn make(cx: &mut App) {
    let Some(c) = owner(cx).filter(|c| c.graph.is_none()) else { return };
    let (g, lost) = graph::from_effects(&c);
    let done = app(cx).update(cx, |s, cx| {
        let done = s.edit_all("Turn the row into a graph", vec![Command::SetGraph { clip: c.id, graph: Some(g.into()) }], cx);
        s.show_tool("effects", cx);
        done
    });
    if done.is_some() && !lost.is_empty() {
        toast(Tone::Info, format!("{}. The row keeps it as it was.", lost.join(", ")), cx);
    }
}

fn to_row(cx: &mut App) {
    let Some(c) = owner(cx) else { return };
    let next = app(cx).read(cx).project.next_id;
    if let Some(all) = graph::back_to_row(&c, next) {
        let done = app(cx).update(cx, |s, cx| s.edit_all("Show the graph as a row", all, cx));
        let loose = c.graph.as_ref().map(|g| graph::loose(g)).unwrap_or_default();
        if done.is_some() && !loose.is_empty() {
            let went = if loose.len() == 1 { "was not in the film, so it is not in the row" } else { "were not in the film, so they are not in the row" };
            toast(Tone::Info, format!("{} {went}. Undo brings the graph back.", loose.join(", ")), cx);
        }
    }
}

/// Goes back to the row as it was before the graph was made. It is one step, so Undo brings the graph back.
fn throw_away(_: &mut Window, cx: &mut App) {
    if let Some(c) = owner(cx).filter(|c| c.graph.is_some()) {
        app(cx).update(cx, |s, cx| _ = s.edit_all("Take the graph out", vec![Command::SetGraph { clip: c.id, graph: None }], cx));
    }
}

/// Everything that can be added, with its group.
fn kinds() -> Vec<(NodeKind, Choose)> {
    let one = |k: NodeKind, group: &'static str| {
        let c = Choose { label: title(&k).to_string().into(), group: Some(group.into()), ..Default::default() };
        (k, c)
    };
    let mut out: Vec<_> = [NodeKind::Merge, NodeKind::Matte, NodeKind::Source, NodeKind::Backdrop].map(|k| one(k, "Combine and start")).into();
    for (list, make) in [(&*registry::EFFECTS, NodeKind::Effect as fn(String) -> NodeKind), (&*registry::GENERATORS, NodeKind::Generator)] {
        let mut groups: Vec<&'static str> = vec![];
        list.iter().for_each(|d| {
            if !groups.contains(&d.category) {
                groups.push(d.category)
            }
        });
        for g in groups {
            out.extend(list.iter().filter(|d| d.category == g).map(|d| one(make(d.kind.into()), g)));
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Doing {
    Pan {
        from: View,
    },
    /// Steps on the way, with the graph as it was.
    Move {
        base: Arc<Graph>,
    },
    Box {
        with: Vec<Id>,
    },
    /// A connection that starts at an output.
    Pull {
        from: Id,
    },
    /// A connection that ends at an input and looks for a source.
    Reach {
        to: Id,
        port: usize,
    },
    /// The end of a connection taken off its input.
    Take {
        from: Id,
        to: Id,
        port: usize,
    },
}

struct Drag {
    doing: Doing,
    start: Point<Pixels>,
    at: Point<Pixels>,
    moved: bool,
}

pub struct Nodes {
    focus: FocusHandle,
    clip: Option<Id>,
    selected: Vec<Id>,
    view: View,
    /// Nobody has moved the view yet, so it follows the graph.
    fitted: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Drag>,
    over: Option<Spot>,
    pointer: Point<Pixels>,
    pictures: Pictures,
}

impl Focusable for Nodes {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Nodes {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |n, _, cx| {
            n.follow_clip(cx);
            cx.notify();
        })
        .detach();
        // While the film plays nothing here moves.
        cx.observe(&transport(cx), |n, t, cx| {
            if !t.read(cx).playing {
                n.look(cx);
                cx.notify();
            }
        })
        .detach();
        // The settings at the right and the picture follow the chosen steps.
        cx.observe_self(|n, cx| {
            if let Some(clip) = n.clip {
                shows::choose(clip, n.selected.clone(), cx);
            }
        })
        .detach();
        let mut n = Self {
            focus: cx.focus_handle(),
            clip: None,
            selected: vec![],
            view: View { x: 0., y: 0., zoom: 1., spread: 1. },
            fitted: true,
            bounds: Default::default(),
            drag: None,
            over: None,
            pointer: Default::default(),
            pictures: Pictures::default(),
        };
        n.follow_clip(cx);
        n
    }

    /// The clip and its graph.
    fn held(&self, cx: &App) -> Option<(Arc<Clip>, Arc<Graph>)> {
        let c = owner(cx)?;
        let g = c.graph.clone()?;
        Some((c, g))
    }

    fn follow_clip(&mut self, cx: &mut Context<Self>) {
        let now = owner(cx);
        if now.as_ref().map(|c| c.id) != self.clip {
            self.clip = now.as_ref().map(|c| c.id);
            self.selected = self.clip.map(|c| shows::steps(c, cx)).unwrap_or_default();
            self.fitted = true;
            self.drag = None;
            self.pictures.clear(cx);
        }
        if cx.has_global::<Arranged>() {
            cx.remove_global::<Arranged>();
            self.fitted = true;
        }
        // A step can be chosen in the list at the right as well.
        if self.drag.is_none()
            && let Some(clip) = self.clip
        {
            self.selected = shows::steps(clip, cx);
        }
        if let Some(g) = now.and_then(|c| c.graph.clone()) {
            self.selected.retain(|id| find(&g, *id).is_some());
            if self.fitted && self.drag.is_none() {
                self.fit(&g);
            }
        }
        self.look(cx);
    }

    fn fit(&mut self, g: &Graph) {
        let b = self.bounds.get().size;
        if b.width > px(40.) && b.height > px(40.) {
            self.view = View::fit(g, b.width.into(), b.height.into());
        }
        self.fitted = true;
    }

    /// Chooses steps that are new and makes sure that the first of them can be seen.
    fn pick_new(&mut self, ids: Vec<Id>, cx: &mut Context<Self>) {
        let size = self.bounds.get().size;
        let first = self.held(cx).and_then(|(_, g)| ids.first().and_then(|id| find(&g, *id)).map(|n| n.position));
        if let Some(p) = first.filter(|_| !self.fitted) {
            self.view.reveal(p, size.width.into(), size.height.into());
        }
        self.select(ids, cx);
        cx.notify();
    }

    /// Chooses steps here and for the settings at the right at once, before the film tells everybody that it has changed.
    fn select(&mut self, ids: Vec<Id>, cx: &mut Context<Self>) {
        self.selected = ids.clone();
        if let Some(clip) = self.clip {
            shows::choose(clip, ids, cx);
        }
    }

    fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        ((p.x - b.left()).into(), (p.y - b.top()).into())
    }

    fn hit(&self, p: Point<Pixels>, cx: &App) -> Option<Spot> {
        let (_, g) = self.held(cx)?;
        let (x, y) = self.local(p);
        Places { g: &g, view: self.view }.hit(x, y)
    }

    fn put(&self, clip: Id, label: &str, g: Graph, phase: Phase, cx: &mut Context<Self>) {
        app(cx).update(cx, |s, cx| _ = s.slide(label, vec![Command::SetGraph { clip, graph: Some(g.into()) }], phase, cx));
    }

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The list of steps takes the focus, which the press would give back to this view.
        window.prevent_default();
        window.focus(&self.focus, cx);
        let Some((_, g)) = self.held(cx) else { return };
        let spot = self.hit(e.position, cx);
        let more = e.modifiers.shift || e.modifiers.secondary(cx);
        if e.button == MouseButton::Left && e.click_count == 2 {
            match spot {
                None => return self.choose(e.position, None, window, cx),
                Some(Spot::Wire(to, port)) => return self.choose(e.position, Some(Join::Between(to, port)), window, cx),
                _ => {}
            }
        }
        let doing = if e.button == MouseButton::Middle || e.modifiers.alt && spot.is_none() {
            Doing::Pan { from: self.view }
        } else {
            match spot {
                None => {
                    if !more {
                        self.selected.clear();
                    }
                    Doing::Box { with: self.selected.clone() }
                }
                Some(Spot::Node(id)) => {
                    if more {
                        match self.selected.iter().position(|s| *s == id) {
                            Some(i) => _ = self.selected.remove(i),
                            None => self.selected.push(id),
                        }
                    } else if !self.selected.contains(&id) {
                        self.selected = vec![id];
                    }
                    Doing::Move { base: g }
                }
                Some(Spot::Out(from)) => Doing::Pull { from },
                Some(Spot::In(to, port)) => match find(&g, to).and_then(|n| n.inputs.get(port).copied().flatten()) {
                    Some(from) => Doing::Take { from, to, port },
                    None => Doing::Reach { to, port },
                },
                Some(Spot::Wire(to, port)) => {
                    // The cross in the middle of a connection, or Alt anywhere on it.
                    if e.modifiers.alt || self.on_cross(&g, to, port, e.position) {
                        change("Cut the line", cx, |g| graph::cut(g, to, port));
                        self.over = None;
                    }
                    return cx.notify();
                }
                Some(Spot::Film) => Doing::Take { from: g.output, to: 0, port: 0 },
            }
        };
        self.drag = Some(Drag { doing, start: e.position, at: e.position, moved: false });
        cx.notify();
    }

    fn on_cross(&self, g: &Graph, to: Id, port: usize, p: Point<Pixels>) -> bool {
        let (x, y) = self.local(p);
        Places { g, view: self.view }.wire(to, port).is_some_and(|c| {
            let m = graph::along(&c, 0.5);
            (m.0 - x).hypot(m.1 - y) < 11.
        })
    }

    fn follow(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(mut d) = self.drag.take() else { return };
        d.at = e.position;
        let (dx, dy): (f32, f32) = ((d.at.x - d.start.x).into(), (d.at.y - d.start.y).into());
        d.moved |= dx.hypot(dy) > 3.;
        if d.moved {
            self.go(&mut d, Phase::Live, cx);
        }
        self.over = self.hit(e.position, cx);
        self.pointer = e.position;
        self.drag = Some(d);
        self.say(cx);
        cx.notify();
    }

    fn go(&mut self, d: &mut Drag, phase: Phase, cx: &mut Context<Self>) {
        let (dx, dy): (f32, f32) = ((d.at.x - d.start.x).into(), (d.at.y - d.start.y).into());
        match &d.doing {
            Doing::Pan { from } => {
                self.view = View { x: from.x + dx, y: from.y + dy, ..*from };
                self.fitted = false;
            }
            Doing::Box { with } => {
                let Some((_, g)) = self.held(cx) else { return };
                let mut now = with.clone();
                now.extend(Places { g: &g, view: self.view }.inside(self.local(d.start), self.local(d.at)).into_iter().filter(|id| !with.contains(id)));
                self.selected = now;
            }
            Doing::Move { base } => {
                let Some(clip) = self.clip else { return };
                let mut g = (**base).clone();
                let by = [dx / self.view.zoom / self.view.spread, dy / self.view.zoom / graph::TALL];
                // Steps lock on to a light grid, so that lines stay straight.
                let lock = |v: f32| (v / 10.).round() * 10.;
                for n in g.nodes.iter_mut().filter(|n| self.selected.contains(&n.id)) {
                    n.position = [lock(n.position[0] + by[0]), lock(n.position[1] + by[1])];
                }
                self.fitted = false;
                self.put(clip, if self.selected.len() > 1 { "Move steps" } else { "Move a step" }, g, phase, cx);
            }
            _ => {}
        }
    }

    fn release(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.drag.take() else { return };
        self.say(cx);
        d.at = e.position;
        let spot = self.hit(e.position, cx);
        match d.doing.clone() {
            Doing::Move { .. } if d.moved => self.go(&mut d, Phase::Done, cx),
            Doing::Move { .. } => {
                // A click on one of several picks only that one.
                if let Some(Spot::Node(id)) = spot
                    && !e.modifiers.shift
                    && !e.modifiers.secondary(cx)
                {
                    self.select(vec![id], cx);
                }
            }
            Doing::Pull { from } if d.moved => match spot {
                Some(Spot::Film) => _ = change("Change the end of the graph", cx, |g| g.output = from),
                Some(spot) => match self.target(spot, from, cx) {
                    Some((to, port)) => self.join(from, to, port, cx),
                    None if matches!(spot, Spot::Node(id) if id != from) => toast(Tone::Info, "This step takes no picture.", cx),
                    None => {}
                },
                None => self.choose(e.position, Some(Join::From(from)), window, cx),
            },
            Doing::Reach { to, port } if d.moved => match spot {
                Some(Spot::Node(from) | Spot::Out(from)) if from != to => self.join(from, to, port, cx),
                None => self.choose(e.position, Some(Join::Into(to, port)), window, cx),
                _ => {}
            },
            Doing::Take { from, to, port } if d.moved => match spot {
                Some(spot) if spot == Spot::In(to, port) => {}
                Some(Spot::Film) => _ = change("Change the end of the graph", cx, |g| g.output = from),
                Some(spot) => {
                    if to == 0 {
                        // Dropped on a step, the end of the graph moves there.
                        if let Spot::Node(id) | Spot::Out(id) = spot {
                            change("Change the end of the graph", cx, |g| g.output = id);
                        }
                    } else if let Some((t, p)) = self.target(spot, from, cx).filter(|x| *x != (to, port)) {
                        let r = change("Move the line", cx, |g| {
                            let was = g.clone();
                            graph::cut(g, to, port);
                            let r = graph::connect(g, from, t, p);
                            if r.is_err() {
                                *g = was;
                            }
                            r
                        });
                        if let Some(Err(e)) = r {
                            toast(Tone::Warn, e, cx);
                        }
                    }
                }
                // The film always shows something.
                None if to == 0 => {}
                None => _ = change("Cut the line", cx, |g| graph::cut(g, to, port)),
            },
            _ => {}
        }
        self.over = self.hit(e.position, cx);
        cx.notify();
    }

    /// The input that a connection from `from` lands on: the one under the pointer, or the first free one of a node.
    fn target(&self, spot: Spot, from: Id, cx: &App) -> Option<(Id, usize)> {
        let (_, g) = self.held(cx)?;
        match spot {
            Spot::In(to, port) => Some((to, port)),
            Spot::Node(to) if to != from => {
                let n = find(&g, to)?;
                let count = inputs(&n.kind).len();
                (count > 0).then(|| (to, (0..count).find(|p| n.inputs.get(*p).copied().flatten().is_none()).unwrap_or(0)))
            }
            _ => None,
        }
    }

    fn join(&mut self, from: Id, to: Id, port: usize, cx: &mut Context<Self>) {
        let Some((_, g)) = self.held(cx) else { return };
        let mut g = (*g).clone();
        match graph::connect(&mut g, from, to, port) {
            Ok(()) => _ = change("Join two steps", cx, |now| *now = g),
            Err(e) => toast(Tone::Warn, e, cx),
        }
    }

    fn give_up(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.drag.take() else { return false };
        self.say(cx);
        match d.doing {
            Doing::Move { .. } if d.moved => app(cx).update(cx, |s, cx| _ = s.slide("", vec![], Phase::Cancel, cx)),
            Doing::Pan { from } => self.view = from,
            _ => {}
        }
        cx.notify();
        true
    }

    /// Opens the list of steps at a place of the window. Without `join` a new step goes after the chosen one, or stands alone.
    fn choose(&mut self, at: Point<Pixels>, join: Option<Join>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, g)) = self.held(cx) else { return };
        let all = kinds();
        // Only what has an input can follow a step.
        let all: Vec<_> = match join {
            Some(Join::From(_) | Join::Between(..)) => all.into_iter().filter(|k| !inputs(&k.0).is_empty()).collect(),
            _ => all,
        };
        let names = Rc::new(all.iter().map(|k| k.1.clone()).collect::<Vec<_>>());
        let (x, y) = self.local(at);
        let place = self.view.back(x, y);
        let after = if let [id] = self.selected[..] { find(&g, id).map(|n| (n.id, n.position)) } else { None };
        let me = cx.entity();
        let pick = Rc::new(move |i: usize, _: &mut Window, cx: &mut App| {
            let kind = all[i].0.clone();
            me.update(cx, |n, cx| {
                let (join, middle) = match (join, after) {
                    (Some(j), _) => (j, place),
                    (None, Some((id, p))) if !inputs(&kind).is_empty() => {
                        (Join::After(id), [p[0] + graph::STEP[0], p[1]])
                    }
                    _ => (Join::Free, place),
                };
                // A step that was put somewhere stays there.
                n.fitted &= matches!(join, Join::After(_));
                let label = format!("Add {}", title(&kind).to_lowercase());
                let corner = if matches!(join, Join::After(_)) { middle } else { [middle[0] - WIDE / 2. / n.view.spread, middle[1] - HIGH / 2. / graph::TALL] };
                let new = change(&label, cx, |g| {
                    let id = graph::add(g, kind, corner, join);
                    if matches!(join, Join::After(_) | Join::Between(..)) {
                        graph::make_room(g, id);
                    }
                    id
                });
                if let Some(id) = new {
                    n.pick_new(vec![id], cx);
                }
            });
        });
        open_picker(Place::At(at), names, None, px(268.), pick, window, cx);
    }

    fn drop_selected(&mut self, cx: &mut Context<Self>) {
        let ids = std::mem::take(&mut self.selected);
        if ids.is_empty() {
            return;
        }
        let Some((_, g)) = self.held(cx) else { return };
        if ids.len() >= g.nodes.len() {
            self.select(ids, cx);
            return toast_with(Tone::Info, "One step has to stay.", "Take the graph out", throw_away, cx);
        }
        change(if ids.len() > 1 { "Delete steps" } else { "Delete a step" }, cx, |g| graph::remove(g, &ids));
    }

    fn act(&mut self, a: &Do, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, g)) = self.held(cx) else { return cx.propagate() };
        let b = self.bounds.get();
        let (w, h) = (f32::from(b.size.width) / 2., f32::from(b.size.height) / 2.);
        match a.0 {
            "edit.delete" | "edit.ripple_delete" => self.drop_selected(cx),
            "edit.copy" | "edit.cut" if !self.selected.is_empty() => {
                cx.set_global(Copied(graph::copy(&g, &self.selected)));
                if a.0 == "edit.cut" {
                    self.drop_selected(cx);
                }
            }
            "edit.paste" if cx.try_global::<Copied>().is_some_and(|c| !c.0.is_empty()) => {
                let nodes = cx.global::<Copied>().0.clone();
                let new = change("Paste steps", cx, |g| graph::paste(g, &nodes, [30., 40.]));
                self.pick_new(new.unwrap_or_default(), cx);
            }
            "edit.duplicate" if !self.selected.is_empty() => {
                let nodes = graph::copy(&g, &self.selected);
                let new = change("Duplicate steps", cx, |g| graph::paste(g, &nodes, [0., graph::STEP[1]]));
                self.pick_new(new.unwrap_or_default(), cx);
            }
            "edit.select_all" => self.selected = g.nodes.iter().map(|n| n.id).collect(),
            "edit.select_none" => {
                if !self.give_up(cx) {
                    self.selected.clear();
                }
            }
            "timeline.zoom_in" => self.zoom(1.25, w, h),
            "timeline.zoom_out" => self.zoom(0.8, w, h),
            "timeline.fit" => self.fit(&g),
            "clip.nudge_left" | "clip.nudge_right" | "clip.track_up" | "clip.track_down" if !self.selected.is_empty() => {
                let by = match a.0 {
                    "clip.nudge_left" => [-10., 0.],
                    "clip.nudge_right" => [10., 0.],
                    "clip.track_up" => [0., -10.],
                    _ => [0., 10.],
                };
                let ids = self.selected.clone();
                change("Move steps", cx, |g| {
                    g.nodes.iter_mut().filter(|n| ids.contains(&n.id)).for_each(|n| n.position = [n.position[0] + by[0], n.position[1] + by[1]])
                });
            }
            _ => {
                _ = window;
                return cx.propagate();
            }
        }
        cx.notify();
    }

    fn zoom(&mut self, by: f32, x: f32, y: f32) {
        self.view.zoom_at(by, x, y);
        self.fitted = false;
    }

    /// The wheel of a mouse zooms, two fingers move the view. Ctrl always zooms.
    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(48.));
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        let (x, y) = self.local(e.position);
        if matches!(e.delta, ScrollDelta::Lines(_)) && !e.modifiers.shift || e.modifiers.secondary(cx) || e.modifiers.alt {
            self.zoom(1.0035_f32.powf(dx + dy), x, y);
        } else {
            let (dx, dy) = if e.modifiers.shift { (dx + dy, 0.) } else { (dx, dy) };
            (self.view.x, self.view.y, self.fitted) = (self.view.x + dx, self.view.y + dy, false);
        }
        self.over = self.hit(e.position, cx);
        cx.notify();
    }

    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        window.focus(&self.focus, cx);
        let Some((_, g)) = self.held(cx) else { return };
        let me = cx.entity();
        let at = e.position;
        let run = move |f: fn(&mut Nodes, &mut Context<Nodes>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| {
                me.update(cx, |n, cx| {
                    f(n, cx);
                    cx.notify();
                })
            }
        };
        let send = |label: &'static str, id: &'static str, icon: &'static str| {
            let me = cx.entity();
            item(label, move |window: &mut Window, cx: &mut App| me.update(cx, |n, cx| n.act(&Do(id), window, cx))).icon(icon)
        };
        let add = {
            let me = cx.entity();
            item("Add a step", move |window: &mut Window, cx: &mut App| me.update(cx, |n, cx| n.choose(at, None, window, cx))).icon("plus")
        };
        let items: Vec<Item> = match self.hit(e.position, cx) {
            Some(Spot::Node(id) | Spot::Out(id) | Spot::In(id, _)) => {
                if !self.selected.contains(&id) {
                    self.selected = vec![id];
                }
                let result = g.output == id;
                vec![
                    add.into(),
                    item("End the graph at this step", move |_, cx| _ = change("Change the end of the graph", cx, |g| g.output = id))
                        .icon("target")
                        .checked(result)
                        .off(result.then(|| "The graph ends here".into()))
                        .into(),
                    Item::Line,
                    send("Copy", "edit.copy", "copy").into(),
                    send("Duplicate", "edit.duplicate", "copy-plus").into(),
                    item("Cut all its lines", move |_, cx| {
                        _ = change("Cut lines", cx, |g| {
                            for n in &mut g.nodes {
                                let own = n.id == id;
                                n.inputs.iter_mut().filter(|i| own || **i == Some(id)).for_each(|i| *i = None);
                            }
                        })
                    })
                    .icon("unlink")
                    .into(),
                    Item::Line,
                    send("Delete", "edit.delete", "trash").into(),
                ]
            }
            Some(Spot::Wire(to, port)) => vec![
                {
                    let me = cx.entity();
                    item("Add a step here", move |window: &mut Window, cx: &mut App| {
                        me.update(cx, |n, cx| n.choose(at, Some(Join::Between(to, port)), window, cx))
                    })
                    .icon("plus")
                    .into()
                },
                item("Cut the line", move |_, cx| _ = change("Cut the line", cx, |g| graph::cut(g, to, port))).icon("unlink").into(),
            ],
            _ => {
                let ready = cx.try_global::<Copied>().is_some_and(|c| !c.0.is_empty());
                vec![
                    add.into(),
                    send("Paste", "edit.paste", "clipboard").off((!ready).then(|| "Copy a step first".into())).into(),
                    Item::Line,
                    crate::ui::command_item("nodes.arrange", cx),
                    item(
                        "Show everything",
                        run(|n, cx| {
                            if let Some((_, g)) = n.held(cx) {
                                n.fit(&g)
                            }
                        }),
                    )
                    .icon("arrows-maximize")
                    .into(),
                    Item::Line,
                    crate::ui::command_item("nodes.remove", cx),
                    item("Take the graph out", throw_away).icon("trash").danger().into(),
                ]
            }
        };
        open_menu(Place::At(at), items, window, cx);
        cx.notify();
    }

    fn cursor(&self) -> CursorStyle {
        match (&self.drag, self.over) {
            (Some(Drag { doing: Doing::Pan { .. }, .. }), _) => CursorStyle::ClosedHand,
            (Some(_), _) => CursorStyle::Arrow,
            (None, Some(Spot::Out(_) | Spot::In(..))) => CursorStyle::Crosshair,
            (None, Some(Spot::Node(_) | Spot::Wire(..) | Spot::Film)) => CursorStyle::PointingHand,
            _ => CursorStyle::Arrow,
        }
    }

    fn paint(&mut self, b: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let t = *Theme::get(cx);
        let Some((c, g)) = self.held(cx) else { return };
        let z = self.view.zoom;
        let at = |p: (f32, f32)| b.origin + point(px(p.0), px(p.1));
        let places = Places { g: &g, view: self.view };
        let used = upstream(&g, g.output);
        let curve = |c: &[(f32, f32); 4], color: Hsla, wide: f32, window: &mut Window| {
            let mut p = PathBuilder::stroke(px(wide));
            p.move_to(at(c[0]));
            p.cubic_bezier_to(at(c[3]), at(c[1]), at(c[2]));
            if let Ok(p) = p.build() {
                window.paint_path(p, color);
            }
        };
        // A line that carries a matte is dashed.
        let dashes = |c: &[(f32, f32); 4], color: Hsla, wide: f32, window: &mut Window| {
            let long: f32 = (0..32).map(|k| (graph::along(c, k as f32 / 32.), graph::along(c, (k + 1) as f32 / 32.))).map(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1)).sum();
            let count = (long / 8.).ceil().clamp(1., 400.) as usize;
            for k in 0..count {
                let from = k as f32 / count as f32;
                line(&[at(graph::along(c, from)), at(graph::along(c, from + 0.5 / count as f32))], wide, color, window);
            }
        };
        let taken = self.drag.as_ref().filter(|d| d.moved).and_then(|d| if let Doing::Take { to, port, .. } = d.doing { Some((to, port)) } else { None });
        let quiet = self.drag.is_none();
        let mut crossed = None;
        for n in &g.nodes {
            for port in 0..n.inputs.len() {
                let Some(c) = places.wire(n.id, port).filter(|_| taken != Some((n.id, port))) else { continue };
                let hot = quiet && self.over == Some(Spot::Wire(n.id, port));
                let lit = n.inputs[port].is_some_and(|i| self.selected.contains(&i)) || self.selected.contains(&n.id);
                let ink = match (hot || lit, used.contains(&n.id)) {
                    (true, _) => t.text,
                    (_, true) => t.dim,
                    _ => t.line2,
                };
                let thick = if hot { 2. } else { 1.5 };
                if graph::is_matte(&g, n.id, port) {
                    dashes(&c, ink, thick, window);
                    if z > 0.5 {
                        let w = wide("matte", &Type::LABEL, window);
                        text("matte", at((c[3].0 - w - 10., c[3].1 - 20.)), 16., 12., false, t.dim, window, cx);
                    }
                } else {
                    curve(&c, ink, thick, window);
                }
                if hot && !cx.has_active_drag() {
                    crossed = Some(graph::along(&c, 0.5));
                }
            }
        }
        let film = places.film();
        if let (Some((x, y, _, h)), Some(end)) = (film, find(&g, g.output))
            && taken != Some((0, 0))
        {
            curve(&places.curve(places.output(end), (x, y + h / 2.)), t.dim, 1.5, window);
        }
        for n in &g.nodes {
            self.paint_step(n, &c, &places, used.contains(&n.id), b, &t, window, cx);
        }
        if let Some(r) = film {
            let aimed = self.over == Some(Spot::Film) && (!quiet || cx.has_active_drag());
            self.paint_box(r, self.pictures.get(g.output), "To the film".into(), "", aimed, true, b, &t, window, cx);
            port((r.0, r.1 + r.3 / 2.), false, aimed, z, b, &t, window);
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved) {
            let here = self.local(d.at);
            let into = |to: Id, p: usize| if to == 0 { film.map(|r| (r.0, r.1 + r.3 / 2.)) } else { find(&g, to).map(|n| places.input(n, p)) };
            let ends = match d.doing {
                Doing::Pull { from } | Doing::Take { from, .. } => find(&g, from).map(|n| {
                    let aim = self.over.and_then(|s| if s == Spot::Film { Some((0, 0)) } else { self.target(s, from, cx) });
                    (places.output(n), aim.and_then(|(to, p)| into(to, p)).unwrap_or(here))
                }),
                Doing::Reach { to, port } => find(&g, to).map(|n| {
                    let from = match self.over {
                        Some(Spot::Node(id) | Spot::Out(id)) if id != to => find(&g, id).map(|n| places.output(n)),
                        _ => None,
                    };
                    (from.unwrap_or(here), places.input(n, port))
                }),
                _ => None,
            };
            if let Some((a, c)) = ends {
                curve(&places.curve(a, c), t.hand, 2., window);
            }
            if matches!(d.doing, Doing::Box { .. }) {
                let a = self.local(d.start);
                let r = area(a.0.min(here.0), a.1.min(here.1), (a.0 - here.0).abs(), (a.1 - here.1).abs()) + b.origin;
                window.paint_quad(fill(r, t.hand.opacity(0.1)).corner_radii(R_CLIP).border_widths(px(1.)).border_color(t.hand));
            }
        }
        if let Some(m) = crossed {
            let r = Bounds::centered_at(at(m), gpui::size(px(18.), px(18.)));
            window.paint_quad(fill(r, t.solid).corner_radii(px(9.)));
            for s in [-1., 1.] {
                line(&[at((m.0 - 3.5, m.1 - 3.5 * s)), at((m.0 + 3.5, m.1 + 3.5 * s))], 1.5, t.on_solid, window);
            }
        }
    }

    /// The picture of a step with its name and what it is under it.
    #[allow(clippy::too_many_arguments)]
    fn paint_box(
        &self,
        (x, y, w, h): (f32, f32, f32, f32),
        picture: Option<&Arc<gpui::RenderImage>>,
        name: SharedString,
        sort: &'static str,
        chosen: bool,
        used: bool,
        b: Bounds<Pixels>,
        t: &Theme,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let size = b.size;
        if x > size.width.into() || y > size.height.into() || x + w < 0. || y + h + graph::FOOT < 0. {
            return false;
        }
        let screen = area(x, y, w, h) + b.origin;
        if chosen {
            let ring = BW_SEL + px(1.);
            window.paint_quad(fill(screen.dilate(ring), t.stage).corner_radii(R_CLIP + ring).border_widths(BW_SEL).border_color(t.hand));
        }
        window.paint_quad(fill(screen, t.lane).corner_radii(R_CLIP));
        if let Some(p) = picture {
            // A matte and what was cut out lie on black.
            window.paint_quad(fill(screen, t.black).corner_radii(R_CLIP));
            paint_picture(p, screen, true, R_CLIP, window);
        }
        if !used {
            window.paint_quad(fill(screen, t.stage.opacity(0.55)).corner_radii(R_CLIP));
        }
        if self.view.zoom < 0.49 {
            return true;
        }
        let foot = y + h + 5.;
        let sort_wide = if sort.is_empty() { 0. } else { wide(sort, &Type::LABEL, window) };
        let kind = if chosen { Type::LABEL.medium() } else { Type::LABEL };
        let full = wide(name.clone(), &kind, window);
        // The name is worth more than the word beside it.
        let beside = sort_wide > 0. && full.min(60.) + 8. + sort_wide <= w;
        let room = if beside { w - sort_wide - 8. } else { w };
        let name = cut_to(name, full, room, &kind, window);
        let ink = if chosen || used { t.text } else { t.dim };
        text(name, b.origin + point(px(x), px(foot)), 16., 12., false, ink, window, cx);
        if beside {
            text(sort, b.origin + point(px(x + w - sort_wide), px(foot)), 16., 12., false, t.dim, window, cx);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_step(&self, n: &Node, c: &Clip, places: &Places, used: bool, b: Bounds<Pixels>, t: &Theme, window: &mut Window, cx: &mut App) {
        let hot = cx.has_active_drag() && matches!(self.over, Some(Spot::Node(id) | Spot::Out(id)) if id == n.id);
        let chosen = self.selected.contains(&n.id) || hot;
        // A step that nothing is joined to has no picture yet.
        let empty = !inputs(&n.kind).is_empty() && n.inputs.iter().all(Option::is_none);
        let picture = self.pictures.get(n.id).filter(|_| !empty);
        if !self.paint_box(places.node(n), picture, name_of(n, c), graph::sort(n), chosen, used, b, t, window, cx) {
            return;
        }
        let z = self.view.zoom;
        let pulled = self.drag.as_ref().and_then(|d| if let Doing::Pull { from } | Doing::Take { from, .. } = d.doing { Some(from) } else { None });
        let aim = self.over.filter(|_| pulled.is_some()).and_then(|s| self.target(s, pulled?, cx));
        let names = inputs(&n.kind);
        for (i, name) in names.iter().enumerate() {
            let p = places.input(n, i);
            let hot = aim == Some((n.id, i)) || self.over == Some(Spot::In(n.id, i));
            port(p, false, hot, z, b, t, window);
            // Names help only where there is a choice.
            if names.len() > 1 && hot {
                let w = wide(*name, &Type::LABEL, window) + 16.;
                window.paint_quad(fill(area(p.0 - w - 10., p.1 - 12., w, 24.) + b.origin, t.pop).corner_radii(R_SEL).border_widths(px(1.)).border_color(t.edge));
                text(*name, b.origin + point(px(p.0 - w - 2.), px(p.1 - 12.)), 24., 12., false, t.text, window, cx);
            }
        }
        port(places.output(n), true, self.over == Some(Spot::Out(n.id)), z, b, t, window);
    }

    fn stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity();
        let measured = self.bounds.clone();
        div()
            .id("canvas")
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .cursor(self.cursor())
            .on_mouse_down(MouseButton::Left, cx.listener(|n, e, window, cx| n.press(e, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|n, e, window, cx| n.press(e, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|n, e, window, cx| n.menu(e, window, cx)))
            .on_mouse_move(cx.listener(|n, e: &MouseMoveEvent, _, cx| {
                n.pointer = e.position;
                if n.drag.is_none() {
                    let over = n.hit(e.position, cx);
                    if over != n.over {
                        n.over = over;
                        cx.notify();
                    }
                }
            }))
            .on_hover(cx.listener(|n, on: &bool, _, cx| {
                if !on && n.drag.is_none() && n.over.take().is_some() {
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|n, e, _, cx| n.wheel(e, cx)))
            .child(
                canvas(
                    {
                        let me = me.clone();
                        move |b, _, cx| {
                            if measured.replace(b).size != b.size {
                                me.update(cx, |n, cx| {
                                    if n.fitted
                                        && n.drag.is_none()
                                        && let Some((_, g)) = n.held(cx)
                                    {
                                        n.fit(&g);
                                    }
                                });
                            }
                        }
                    },
                    move |b, _, window, cx| {
                        me.update(cx, |n, cx| n.paint(b, window, cx));
                        let on = me.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture && on.read(cx).drag.is_some() {
                                on.update(cx, |n, cx| n.follow(e, cx));
                            }
                        });
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture && me.read(cx).drag.is_some() {
                                me.update(cx, |n, cx| n.release(e, window, cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(self.stops(window, cx))
            .on_drag_move::<Dragged>(cx.listener(|n, e: &gpui::DragMoveEvent<Dragged>, _, cx| {
                let over = if e.bounds.contains(&e.event.position) { n.hit(e.event.position, cx) } else { None };
                if over != n.over {
                    n.over = over;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|n, d: &Dragged, window, cx| n.take(d, window.mouse_position(), cx)))
            .into_any_element()
    }

    /// Tab goes from step to step, and Enter chooses one.
    fn stops(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((_, g)) = self.held(cx) else { return vec![] };
        let places = Places { g: &g, view: self.view };
        let mut order: Vec<&Node> = g.nodes.iter().collect();
        order.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1])));
        let me = cx.entity();
        order
            .into_iter()
            .map(|n| {
                let (x, y, w, high) = places.node(n);
                let own = gpui::ElementId::from(nth("step", n.id));
                let (focus, by_key) = key_focus(&own, window, cx);
                let (me, id) = (me.clone(), n.id);
                div()
                    .id(own)
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(high))
                    .track_focus(&focus)
                    .key_context(control_context())
                    .on_click(move |e, _, cx| {
                        if matches!(e, gpui::ClickEvent::Keyboard(_)) && presses(e) {
                            me.update(cx, |n, cx| {
                                n.selected = vec![id];
                                cx.notify();
                            })
                        }
                    })
                    .when(by_key, |d| d.child(outline(R_SEL, window, cx)))
                    .into_any_element()
            })
            .collect()
    }

    /// Something from a list was dropped: on a line it goes into it, on a step it follows it, elsewhere it stands alone.
    fn take(&mut self, d: &Dragged, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (kind, params) = match d {
            Dragged::Effect { kind, params } if registry::effect(kind).is_some() => (NodeKind::Effect(kind.clone()), params.clone()),
            Dragged::Generator { kind, params } => (NodeKind::Generator(kind.clone()), params.clone()),
            _ => return toast(Tone::Info, "Only an effect on the picture can be a step.", cx),
        };
        let spot = self.hit(at, cx);
        let (x, y) = self.local(at);
        let p = self.view.back(x, y);
        let corner = [p[0] - WIDE / 2. / self.view.spread, p[1] - HIGH / 2. / graph::TALL];
        let after = |id: Id, g: &Graph| find(g, id).map(|n| ([n.position[0] + graph::STEP[0], n.position[1]], Join::After(id)));
        let takes = !inputs(&kind).is_empty();
        let new = change(&format!("Add {}", title(&kind).to_lowercase()), cx, |g| {
            let (at, join) = match spot {
                Some(Spot::Node(id) | Spot::Out(id)) if takes => after(id, g),
                Some(Spot::Film) if takes => after(g.output, g),
                Some(Spot::Wire(to, port)) if takes => Some((corner, Join::Between(to, port))),
                Some(Spot::In(to, port)) => Some(([corner[0] - graph::STEP[0], corner[1]], Join::Into(to, port))),
                _ => None,
            }
            .unwrap_or((corner, Join::Free));
            let id = graph::add(g, kind, at, join);
            if let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) {
                n.params.extend::<ParamMap>(params);
            }
            graph::make_room(g, id);
            id
        });
        self.over = None;
        self.pick_new(new.into_iter().collect(), cx);
    }

    /// What is in hand, for the bottom line.
    fn say(&self, cx: &mut App) {
        let words = self.drag.as_ref().filter(|d| d.moved).and_then(|d| match d.doing {
            Doing::Move { .. } => Some("Moving a step."),
            Doing::Pull { .. } | Doing::Reach { .. } | Doing::Take { .. } => Some("Joining two steps."),
            _ => None,
        });
        let now = hand::now(cx);
        match words {
            Some(w) if !matches!(now, Some(Hand::Other(n)) if n.as_ref() == w) => hand::set(Some(Hand::Other(w.into())), &[], cx),
            None if matches!(now, Some(Hand::Other(n)) if n.as_ref() == "Moving a step." || n.as_ref() == "Joining two steps.") => hand::set(None, &[], cx),
            _ => {}
        }
    }
}

impl Render for Nodes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if cx.has_global::<Adding>() {
            cx.remove_global::<Adding>();
            let me = cx.entity();
            // The end of the graph is what a new step follows when none is chosen.
            window.defer(cx, move |window, cx| {
                me.update(cx, |n, cx| {
                    let Some((_, g)) = n.held(cx) else { return };
                    if n.selected.len() != 1 {
                        n.selected = vec![g.output];
                    }
                    let b = n.bounds.get();
                    n.choose(b.origin + point(b.size.width / 2. - px(134.), px(8.)), None, window, cx);
                })
            });
        }
        div()
            .size_full()
            .flex()
            .track_focus(&self.focus)
            .key_context(hand::place::TOOL)
            .on_action(cx.listener(Self::act))
            // Esc first lets go of the steps, and only then of the clip.
            .on_key_down(cx.listener(|n, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && !n.selected.is_empty() && n.drag.is_none() && !on_control(window) {
                    n.select(vec![], cx);
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .child(self.stage(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_added_once() {
        let all = kinds();
        assert!(all.len() > 60);
        let names: std::collections::HashSet<String> = all.iter().map(|k| format!("{:?}", k.0)).collect();
        assert_eq!(names.len(), all.len());
        assert!(all.iter().all(|k| k.1.group.is_some() && !k.1.label.is_empty()));
    }
}
