//! The film by chapters and scenes (6.11), in place of everything between the top bar and the bottom line.

mod light;
mod still;

use std::sync::Arc;

use gpui::{
    Action, AnyView, App, Context, CursorStyle, Entity, FocusHandle, Global, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render,
    StyleRefinement, WeakEntity, Window, canvas, div, point, prelude::*, px,
};
use vv_core::Id;
use vv_core::model::{Project, Sequence, TrackKind, TrackRole};

use crate::acts::{self, seek};
use crate::ai_state::{self, WorkState};
use crate::cells::chosen;
use crate::map::Hit;
use crate::paint::tile;
use crate::registry::film_column;
use crate::state::{app, transport};
use crate::theme::{O_OFF, R_CLIP, Sizes, Theme};
use crate::typing::{self, What, typing};
use crate::ui::{GRID, GridMove, GridOpen, Item, Phase, Place, PointerAt, Scroller, Track, command_item, field, item, open_menu, outline, pointer_area, scroll_area};
use crate::planned::{self, Plan};
use crate::{card, hand, layout, papers, treatment};
use light::Light;
use still::{Still, room};

const CONTEXT: &str = "WholeFilm";
/// What the bottom line says during a drag.
const MOVING: (&str, &[hand::Take]) = ("Moving a scene, with everything on it.", &[]);
const BORDER: (&str, &[hand::Take]) = ("Moving the border of two scenes.", &[hand::key("Ctrl", "ten times finer")]);
/// How wide a field for a name is at least.
const FIELD: f32 = 180.;
/// A border that is dragged stops at a cut of the picture this near.
const CATCH: f32 = 6.;
/// How near to the upper or lower end a drag scrolls the map.
const EDGE: f32 = 28.;
const MOVE_BORDER: &str = "Move the border of a scene";

#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = whole_film, no_json)]
struct Rename;

#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = whole_film, no_json)]
struct Treatment;

struct Shown(WeakEntity<Page>);

impl Global for Shown {}

/// The keyboard of the map, while there is one.
 pub fn focus(cx: &App) -> Option<FocusHandle> {
    Some(cx.try_global::<Shown>()?.0.upgrade()?.read(cx).focus.clone())
}

 pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.bind_keys(crate::ui::try_bind("f2", Rename, Some(CONTEXT), cx));
    cx.bind_keys(crate::ui::try_bind("t", Treatment, Some(CONTEXT), cx));
    let page = cx.new(Page::new);
    cx.set_global(Shown(page.downgrade()));
    page.into()
}

/// What a drag on the map holds.
enum Held {
    /// A scene, where the pointer has it once it moved, and the border it would go to.
    Scene { cell: usize, scene: Id, at: Option<Point<Pixels>>, to: Option<(i64, Option<Id>)> },
    /// The playhead, and where it stood.
    Time(i64),
    /// The border after a cell: where it stood, how far it was pulled in frames, how far it can go, and the cuts near it.
    Border { left: Option<Id>, right: Option<Id>, from: i64, by: f64, least: i64, most: i64, cuts: Vec<i64>, film: Arc<Sequence>, scale: f64, to: i64 },
}

struct Page {
    focus: FocusHandle,
    still: Entity<Still>,
    scroll: Scroller,
    held: Option<Held>,
    over: Option<Hit>,
    open: bool,
    /// It was opened and not drawn yet: the chosen scene comes into sight.
    fresh: bool,
    /// The scenes that are only written, under the map.
    plan: Plan,
}

/// Cuts of the picture between two frames.
fn cuts(p: &Project, s: &Sequence, from: i64, to: i64) -> Vec<i64> {
    let tracks = s.visible_tracks().filter(|t| t.kind == TrackKind::Video);
    let mut all: Vec<i64> = tracks
        .flat_map(|t| {
            let first = t.clips.partition_point(|c| c.end() < from);
            t.clips[first..].iter().take_while(move |c| c.start <= to).filter(|c| p.clip_role(t, c) == TrackRole::Picture).flat_map(|c| [c.start, c.end()])
        })
        .filter(|f| from < *f && *f < to)
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The place of a border that was pulled: at a cut that is near, unless Ctrl asks for the frame itself.
fn settle(at: f64, least: i64, most: i64, cuts: &[i64], reach: f64) -> i64 {
    let near = cuts.iter().min_by(|a, b| (**a as f64 - at).abs().total_cmp(&(**b as f64 - at).abs()));
    let to = near.filter(|c| (**c as f64 - at).abs() <= reach).copied().unwrap_or(at.round() as i64);
    to.clamp(least, most.max(least))
}

impl Page {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |p, a, cx| {
            let on = a.read(cx).frame.whole_film;
            p.fresh |= on && !p.open;
            p.open = on;
            if on {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |p, _, cx| {
            if p.open {
                cx.notify();
            }
        })
        .detach();
        let typed = typing(cx);
        cx.observe(&typed, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<papers::Picked>(|p, cx| {
            if let Some(id) = papers::picked(cx) {
                p.reveal_card(id, cx);
            }
            cx.notify();
        })
        .detach();
        let still = cx.new(Still::new);
        cx.observe(&still, |_, _, cx| cx.notify()).detach();
        let open = app(cx).read(cx).frame.whole_film;
        Self { focus: cx.focus_handle(), still, scroll: Scroller::new(), held: None, over: None, open, fresh: open, plan: Plan::default() }
    }

    /// Scrolls just as far as the row of a cell needs.
    fn reveal(&self, cell: usize, cx: &App) {
        let m = &self.still.read(cx).map;
        let Some(l) = m.lines.get(m.line_of(cell)) else { return };
        let room = room(cx);
        let now = -f32::from(self.scroll.handle.offset().y);
        let (top, bottom) = (l.y - room.top, l.y + m.picture + m.foot);
        let to = if top < now { top } else { now.max(bottom - room.height) };
        if to != now {
            self.scroll.handle.set_offset(point(px(0.), px(-to.max(0.))));
        }
    }

    /// Where the map begins its scenes, and how high it is with the room under it. A film without scenes has only the plan.
    fn lay_plan(&mut self, map: &crate::map::Map, cx: &App) {
        let a = app(cx).read(cx);
        let cards = papers::planned(&a.project);
        let room = room(cx);
        let top = if map.lines.is_empty() { room.top } else { map.height() + 12. };
        self.plan = Plan::new(&cards, room.left, room.width, planned::scale(map, a.sequence().settings.rate.fps(), &cards), top);
    }

    fn reveal_card(&self, card: Id, cx: &App) {
        let Some(o) = self.plan.all.iter().find(|o| o.card == card) else { return };
        let height = room(cx).height;
        let now = -f32::from(self.scroll.handle.offset().y);
        let (top, bottom) = (o.y - 34., o.y + 90.);
        let to = if top < now { top } else { now.max(bottom - height) };
        if to != now {
            self.scroll.handle.set_offset(point(px(0.), px(-to.max(0.))));
        }
    }

    /// The cell of the chosen scene: the one under the playhead, or the one before a stretch without a scene.
    fn cell(&self, cx: &App) -> Option<usize> {
        let s = app(cx).read(cx).sequence();
        let scene = &s.scenes[chosen(s, transport(cx).read(cx).frame)?];
        self.still.read(cx).map.cell_of(scene.id)
    }

    fn choose(&mut self, cell: usize, cx: &mut Context<Self>) {
        let Some(c) = self.still.read(cx).map.cells.get(cell).cloned() else { return };
        papers::pick(None, cx);
        seek(c.start, cx);
        self.reveal(cell, cx);
        cx.notify();
    }

    fn step(&mut self, m: &GridMove, cx: &mut Context<Self>) {
        // Shift takes five at once.
        for _ in 0..if m.2 { 5 } else { 1 } {
            // Under the last scene stand the planned ones.
            if let Some(card) = papers::picked(cx) {
                if let Some(next) = self.plan.step(card, m.0, m.1) {
                    papers::pick(Some(next), cx);
                } else if m.0 < 0 || m.1 < 0 {
                    let last = self.still.read(cx).map.cells.iter().rposition(|c| c.scene.is_some());
                    if let Some(last) = last {
                        self.choose(last, cx);
                    }
                }
                continue;
            }
            match self.cell(cx).and_then(|c| self.still.read(cx).map.step(c, m.0, m.1)) {
                Some(to) => self.choose(to, cx),
                None if m.0 > 0 || m.1 > 0 => {
                    let Some(first) = self.plan.all.first() else { return };
                    papers::pick(Some(first.card), cx);
                }
                None => return,
            }
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if papers::picked(cx).is_some() {
            window.defer(cx, card::write);
        } else if let Some(x) = acts::here(cx) {
            acts::open(x.id, window, cx);
        }
    }

    fn rename(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        typing::start(what, self.focus.clone(), window, cx);
    }

    /// The place on the map, in its own coordinates.
    fn spot(p: &PointerAt) -> (f32, f32) {
        ((p.pos.x - p.bounds.left()).into(), (p.pos.y - p.bounds.top()).into())
    }

    /// True on the name under a picture, and not on the sound below it.
    fn on_name(&self, y: f32, cx: &App) -> bool {
        let m = &self.still.read(cx).map;
        y - m.lines[m.line_at(y)].y - m.picture < 23.
    }

    fn point(&mut self, track: Track, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(track, Track::Up(_) | Track::Cancel) {
            hand::set(None, &[], cx);
        }
        match track {
            Track::Down(p) => self.press(&p, window, cx),
            Track::Move(p) => self.drag(&p, window, cx),
            Track::Up(p) => match self.held.take() {
                Some(Held::Scene { scene, to: Some((frame, chapter)), .. }) if p.moved() => acts::move_to(scene, frame, chapter, cx),
                Some(Held::Border { left, right, from, to, film, .. }) => {
                    let commands = if to == from { vec![] } else { acts::border(&film, left, right, to) };
                    let phase = if commands.is_empty() { Phase::Cancel } else { Phase::Done };
                    _ = app(cx).update(cx, |s, cx| s.slide(MOVE_BORDER, commands, phase, cx));
                }
                _ => {}
            },
            Track::Cancel => match self.held.take() {
                Some(Held::Time(frame)) => seek(frame, cx),
                Some(Held::Border { .. }) => _ = app(cx).update(cx, |s, cx| s.slide(MOVE_BORDER, vec![], Phase::Cancel, cx)),
                _ => {}
            },
        }
        cx.notify();
    }

    fn press(&mut self, p: &PointerAt, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let (x, y) = Self::spot(p);
        let m = self.still.read(cx).map.clone();
        let twice = p.clicks == 2;
        if m.hit(x, y) != Hit::Nothing {
            papers::pick(None, cx);
        }
        match m.hit(x, y) {
            Hit::Picture(i) | Hit::Foot(i) if m.cells[i].scene.is_some() && (matches!(m.hit(x, y), Hit::Picture(_)) || self.on_name(y, cx)) => {
                let Some(scene) = m.cells[i].scene else { return };
                let on_picture = matches!(m.hit(x, y), Hit::Picture(_));
                if twice {
                    return if on_picture { acts::open(scene, window, cx) } else { self.rename(What::Scene(scene), window, cx) };
                }
                self.choose(i, cx);
                self.held = Some(Held::Scene { cell: i, scene, at: None, to: None });
            }
            Hit::Picture(_) | Hit::Foot(_) => {
                self.held = Some(Held::Time(transport(cx).read(cx).frame));
                seek(m.frame_in(m.line_at(y), x), cx);
            }
            Hit::Border(i) => {
                let a = app(cx).read(cx);
                let film = a.sequence().clone();
                let (l, r) = (&m.cells[i], &m.cells[i + 1]);
                let (least, most) = (l.start + 1, r.end - 1);
                self.held = Some(Held::Border {
                    left: l.scene,
                    right: r.scene,
                    from: l.end,
                    by: 0.,
                    least,
                    most,
                    cuts: cuts(&a.project, &film, least, most),
                    film,
                    scale: m.scale,
                    to: l.end,
                });
            }
            Hit::Chapter(line) => {
                let Some(id) = m.lines[line].chapter else { return };
                if twice {
                    return self.rename(What::Chapter(id), window, cx);
                }
                self.choose(m.lines[line].cells.start, cx);
            }
            Hit::Nothing => {}
        }
    }

    fn drag(&mut self, p: &PointerAt, window: &mut Window, cx: &mut Context<Self>) {
        if !p.moved() {
            return;
        }
        let (x, y) = Self::spot(p);
        let map = self.still.read(cx).map.clone();
        let says = match &self.held {
            Some(Held::Scene { .. }) => Some(MOVING),
            Some(Held::Border { .. }) => Some(BORDER),
            _ => None,
        };
        if let Some((text, keys)) = says {
            hand::set(Some(hand::Hand::Other(text.into())), keys, cx);
        }
        match &mut self.held {
            Some(Held::Scene { cell, at, to, .. }) => {
                *at = Some(p.pos);
                let own = &map.cells[*cell];
                // Dropped beside itself it stays where it is.
                *to = map.target(x, y).filter(|(f, chapter)| !((*f == own.start || *f == own.end) && *chapter == own.chapter));
                self.creep(window, cx);
            }
            Some(Held::Time(_)) => seek(map.frame_in(map.line_at(y), x), cx),
            Some(Held::Border { left, right, from, by, least, most, cuts, film, scale, to }) => {
                // Ctrl is ten times finer and does not stop at cuts.
                let fine = p.modifiers.secondary(cx);
                *by += f64::from(f32::from(p.step.x)) / *scale * if fine { 0.1 } else { 1. };
                let next = settle(*from as f64 + *by, *least, *most, cuts, if fine { 0. } else { CATCH as f64 / *scale });
                if next != *to {
                    *to = next;
                    let commands = acts::border(film, *left, *right, next);
                    _ = app(cx).update(cx, |s, cx| s.slide(MOVE_BORDER, commands, Phase::Live, cx));
                }
            }
            None => {}
        }
    }

    /// A scene that is held at the upper or lower end of a long map scrolls it.
    fn creep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Held::Scene { at: Some(at), .. }) = &self.held else { return };
        let r = layout::now(cx).between();
        let y = f32::from(at.y) - r.y;
        let by = if y < EDGE { 8. } else if y > r.h - EDGE { -8. } else { return };
        let (now, max) = (f32::from(self.scroll.handle.offset().y), f32::from(self.scroll.handle.max_offset().y));
        let to = (now + by).clamp(-max.max(0.), 0.);
        if to != now {
            self.scroll.handle.set_offset(point(px(0.), px(to)));
            cx.on_next_frame(window, |p, window, cx| {
                p.creep(window, cx);
                cx.notify();
            });
        }
    }

    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let r = layout::now(cx).between();
        let (x, y) = (f32::from(e.position.x) - r.x, f32::from(e.position.y) - r.y - f32::from(self.scroll.handle.offset().y));
        let m = self.still.read(cx).map.clone();
        let me = cx.weak_entity();
        let rename = move |what: What| {
            let me = me.clone();
            item("Rename", move |w, cx| _ = me.update(cx, |p, cx| p.rename(what, w, cx))).keys("F2")
        };
        let items: Vec<Item> = match m.hit(x, y) {
            Hit::Picture(i) | Hit::Foot(i) => {
                seek(m.frame_in(m.line_at(y), x), cx);
                match m.cells[i].scene {
                    Some(id) => {
                        let back = self.focus.clone();
                        vec![
                            item("Show it in the timeline", move |w, cx| acts::open(id, w, cx)).keys("Enter").into(),
                            Item::Line,
                            rename(What::Scene(id)).into(),
                            item("Edit the note", move |w, cx| typing::start(What::Note(id), back.clone(), w, cx)).into(),
                            Item::Line,
                            command_item("scene.cut", cx),
                            command_item("scene.join", cx),
                            command_item("scene.earlier", cx),
                            command_item("scene.later", cx),
                            command_item("chapter.new", cx),
                            Item::Line,
                            item(acts::hand_label(cx), move |w, cx| acts::hand(id, w, cx)).into(),
                            Item::Line,
                            command_item("scene.remove", cx),
                        ]
                    }
                    None => vec![command_item("scene.propose", cx), command_item("scene.new", cx)],
                }
            }
            Hit::Chapter(line) => {
                let Some(id) = m.lines[line].chapter else { return };
                self.choose(m.lines[line].cells.start, cx);
                vec![rename(What::Chapter(id)).into(), item("Remove the chapter, keep its scenes", move |_, cx| acts::remove(What::Chapter(id), cx)).into()]
            }
            _ => return,
        };
        open_menu(Place::At(e.position), items, window, cx);
    }

    fn hover(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.held.is_some() {
            return;
        }
        let r = layout::now(cx).between();
        let (x, y) = (f32::from(e.position.x) - r.x, f32::from(e.position.y) - r.y - f32::from(self.scroll.handle.offset().y));
        let over = Some(self.still.read(cx).map.hit(x, y)).filter(|h| *h != Hit::Nothing);
        if over != self.over {
            self.over = over;
            cx.notify();
        }
    }

    /// The field over a name that is being changed.
    fn typed(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = typing(cx).read(cx);
        let what = t.what()?;
        let input = t.field(what)?;
        let s = Sizes::get(cx);
        let m = &self.still.read(cx).map;
        let (x, y, w) = match what {
            What::Scene(id) => {
                let i = m.cell_of(id)?;
                let (x, w) = m.span(i);
                let w = w.max(FIELD);
                (x.min(m.left + m.width - w), m.lines[m.line_of(i)].y + m.picture + 1., w)
            }
            What::Chapter(id) => {
                let l = m.lines.iter().find(|l| l.chapter == Some(id) && l.first)?;
                (f32::from(s.margin) - 8., l.y - 5., f32::from(s.w_chapter) + 40.)
            }
            What::Note(_) | What::Card(..) => return None,
        };
        Some(div().absolute().left(px(x)).top(px(y)).w(px(w)).occlude().child(field(&input).side()))
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let frame = transport(cx).read(cx).frame;
        let q = app(cx).read(cx).sequence().clone();
        let scene = chosen(&q, frame).map(|i| q.scenes[i].clone());
        let now = (scene.as_ref().map(|x| x.id), scene.as_ref().and_then(|x| x.chapter));
        self.still.update(cx, |s, cx| {
            if s.now != now {
                s.now = now;
                cx.notify();
            }
            s.lay(cx);
        });
        let map = self.still.read(cx).map.clone();
        self.lay_plan(&map, cx);
        let card = papers::picked(cx);
        let chosen = scene.filter(|_| card.is_none()).and_then(|x| map.cell_of(x.id));
        if std::mem::take(&mut self.fresh) {
            if let Some(card) = card {
                self.reveal_card(card, cx);
            } else if let Some(i) = chosen {
                self.reveal(i, cx);
            }
            window.focus(&self.focus, cx);
        } else if !self.focus.is_focused(window) {
            // The arrows choose scenes again as soon as nothing else wants the keyboard.
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| {
                // A sheet that opened just now has the keyboard already, but it was not drawn yet.
                if window.context_stack().len() <= 1 && crate::ui::top_layer(cx).is_none() {
                    window.focus(&focus, cx);
                }
            });
        }

        let view = ai_state::of(&q, cx);
        let held = view.agents.iter().filter(|a| a.holds());
        let works = held.clone().flat_map(|a| a.stretches(&q).into_iter().map(|(from, to)| (from, to, a.state == WorkState::Paused))).collect();
        let now = held.filter_map(|a| a.now.as_ref().map(|n| (n.frame, a.state == WorkState::Paused))).collect();
        let changes = film_column(cx).filter(|c| (c.when)(cx)).map(|c| (c.marks)(cx)).unwrap_or_default();
        let (carried, drop) = match &self.held {
            Some(Held::Scene { cell, at: Some(at), to, .. }) => {
                let drop = to.and_then(|(frame, chapter)| {
                    // At the end of a row the line stands there, and not at the start of the next.
                    let line = map.lines.iter().position(|l| l.chapter == chapter && (l.start..=l.end).contains(&frame))?;
                    Some((line, map.left + ((frame - map.lines[line].start) as f64 * map.scale) as f32))
                });
                (Some((*cell, *at)), drop)
            }
            _ => (None, None),
        };
        let light = Light { frame: map.place(frame), map: map.clone(), chosen, works, now, changes, drop };

        let cursor = match (&self.held, self.over) {
            (Some(Held::Border { .. }), _) | (None, Some(Hit::Border(_))) => CursorStyle::ResizeLeftRight,
            (Some(Held::Scene { .. }), _) if carried.is_some() => CursorStyle::ClosedHand,
            _ => CursorStyle::Arrow,
        };
        let me = cx.weak_entity();
        let pointer = pointer_area("whole-film-pointer", cursor, move |track, window, cx| _ = me.update(cx, |p, cx| p.point(track, window, cx)));
        let below = if self.plan.all.is_empty() { map.height() } else { self.plan.all[0].y - 30. + self.plan.height };
        let high = below.max(room(cx).height - 1.);
        let still = AnyView::from(self.still.clone()).cached(StyleRefinement::default().size_full());
        let content = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(high))
            .child(div().absolute().top_0().left_0().right_0().h(px(high)).child(still))
            .child(canvas(|_, _, _| {}, move |b, _, window, cx| light.paint(b, window, cx)).absolute().inset_0())
            .child(pointer)
            .when(window.is_a11y_active(), |d| d.children(readers(&map, &q, chosen)))
            .children(planned::draw(&self.plan, card, room(cx).left, cx))
            .children(self.typed(cx));
        let by_key = self.focus.is_focused(window) && window.last_input_was_keyboard() && chosen.is_none() && card.is_none();
        div()
            .id("whole-film")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .key_context(format!("{CONTEXT} {} {GRID}{}", hand::place::TOOL, if card.is_some() { format!(" {}", hand::place::PLANNED) } else { String::new() }).as_str())
            .role(gpui::Role::List)
            .aria_label("Chapters and scenes")
            .on_action(cx.listener(|p, m: &GridMove, _, cx| p.step(m, cx)))
            .on_action(cx.listener(|p, _: &GridOpen, window, cx| p.enter(window, cx)))
            .on_action(cx.listener(|p, _: &Rename, window, cx| {
                if let Some(id) = papers::picked(cx) {
                    p.rename(What::Card(id, typing::Part::Name), window, cx);
                } else if let Some(x) = acts::here(cx) {
                    p.rename(What::Scene(x.id), window, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &Treatment, window, cx| {
                window.defer(cx, treatment::open);
            }))
            .on_mouse_move(cx.listener(|p, e, _, cx| p.hover(e, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::menu))
            .child(scroll_area("whole-film-map").track(&self.scroll).on(t.stage).child(content))
            .children(carried.map(|(cell, at)| self.carried(cell, at, cx)))
            .when(by_key, |d| d.child(div().absolute().inset(px(6.)).child(outline(Pixels::ZERO, window, cx))))
    }
}

/// The scenes for a screen reader. They are painted, so it sees nothing of them by itself.
fn readers(map: &crate::map::Map, q: &Sequence, chosen: Option<usize>) -> Vec<impl IntoElement + use<>> {
    let scenes = map.cells.iter().enumerate().filter_map(|(i, c)| Some((i, q.scene(c.scene?)?)));
    scenes
        .map(|(i, x)| {
            let ((left, wide), start) = (map.span(i), x.start);
            let long = crate::names::time_name(q.settings.rate.seconds(x.duration));
            div()
                .id(crate::ui::nth("scene", x.id))
                .absolute()
                .left(px(left))
                .top(px(map.lines[map.line_of(i)].y))
                .w(px(wide))
                .h(px(map.picture))
                .role(gpui::Role::ListItem)
                .aria_label(format!("{}, {long}", x.name))
                .aria_selected(chosen == Some(i))
                .on_a11y_action(gpui::accesskit::Action::Click, move |_, _, cx| crate::acts::seek(start, cx))
        })
        .collect()
}

impl Page {
    /// The scene in the hand: its picture, small and pale, beside the pointer.
    fn carried(&self, cell: usize, at: Point<Pixels>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let r = layout::now(cx).between();
        let still = self.still.clone();
        let (high, wide) = (54., self.still.read(cx).map.span(cell).1.clamp(24., 120.));
        let picture = canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                still.update(cx, |s, cx| {
                    let Some(film) = s.film.clone() else { return };
                    tile(&s.pictures[cell].clone(), b, R_CLIP, &film, &mut s.thumbs, window, cx);
                });
            },
        );
        div().absolute().left(at.x - px(r.x) + px(12.)).top(at.y - px(r.y) + px(10.)).w(px(wide)).h(px(high)).opacity(1. - O_OFF / 2.).child(picture.size_full())
    }
}

/// How long the whole map took to draw, in milliseconds.
 pub fn draw_time(cx: &App) -> Option<f32> {
    let page = cx.try_global::<Shown>()?.0.upgrade()?;
    Some(page.read(cx).still.read(cx).drawn.get()).filter(|ms| *ms > 0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_border_stops_at_a_cut_that_is_near() {
        assert_eq!(settle(103., 1, 500, &[100, 200], 5.), 100);
        assert_eq!(settle(107.4, 1, 500, &[100, 200], 5.), 107);
        assert_eq!(settle(103., 1, 500, &[100, 200], 0.), 103);
        assert_eq!(settle(-40., 1, 500, &[], 5.), 1);
        assert_eq!(settle(900., 1, 500, &[], 5.), 500);
    }
}
