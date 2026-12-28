//! The lists Titles and Effects: what can be put in a film, and what can be done to its clips. Titles are cards that show
//! the title itself, effects are rows whose tip shows what they do.

pub mod apply;
#[path = "library.rs"]
pub mod entries;
pub mod previews;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, Global, IntoElement, MouseButton, MouseDownEvent, Pixels, Point, Render, SharedString, Task, WeakEntity, Window,
    canvas, div, prelude::*, px,
};

use vv_core::Command;

use self::entries::{Entry, Group, LATELY, LIKED, Make, Section as Kind, groups};
use self::previews::Previews;
use crate::commands::{self, command};
use crate::footage::{bar, command_named};
use crate::library::place;
use crate::names::length_name;
use crate::registry::{Finds, ListDef, Named, Registry};
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::app;
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::trial::{self, Reel};
use crate::ui::*;
use crate::{cards, presets, prefs, stars};

pub const TITLES: &str = "titles";
pub const EFFECTS: &str = "effects";

pub fn register(r: &mut Registry) {
    r.list(ListDef { id: TITLES, name: "Titles", icon: "typography", key: "list.titles", make: |w, cx| cx.new(|cx| Things::new(true, w, cx)).into() });
    r.list(ListDef { id: EFFECTS, name: "Effects", icon: "effects", key: "list.effects", make: |w, cx| cx.new(|cx| Things::new(false, w, cx)).into() });
    // The field "Do or find anything" finds them by name.
    r.finds(Finds {
        all: |cx| {
            let kind = |s: Kind| match s {
                Kind::Titles => "Title",
                Kind::Effects => "Effect",
                Kind::Transitions => "Transition",
                Kind::Sound => "Sound effect",
                Kind::Moves => "Move",
            };
            entries::entries(&presets::all(cx)).into_iter().map(|e| Named { kind: kind(e.section), words: e.words().to_string().into(), id: e.id.into(), name: e.name.into() }).collect()
        },
        run: |id, _, cx| {
            if let Some(e) = entries::find(id, cx) {
                use_it(&e, false, cx);
            }
        },
    });
    const G: &str = "Effects";
    r.command(command("effects.search", "Search effects", G, "search", |w, cx| with(false, w, cx, |t, w, cx| t.search_from(w, cx))));
    r.command(
        command("effects.again", "Use the last effect again", G, "repeat", |_, cx| {
            if let Some(e) = last(cx) {
                use_it(&e, false, cx);
            }
        })
        .when(|cx| last(cx).is_some()),
    );
    r.command(
        command("effects.layer", "Put the last effect on an adjustment layer", G, "layers", |_, cx| {
            if let Some(e) = last(cx) {
                use_it(&e, true, cx);
            }
        })
        .when(|cx| last(cx).is_some_and(|e| on_layer(&e))),
    );
    r.command(command("effects.show_effects", "Show effects", G, "effects", |w, cx| with(false, w, cx, |t, _, cx| t.show_kind(Kind::Effects, cx))));
    r.command(command("effects.show_transitions", "Show transitions", G, "transition", |w, cx| with(false, w, cx, |t, _, cx| t.show_kind(Kind::Transitions, cx))));
    r.command(command("effects.show_titles", "Show titles", G, "typography", |w, cx| with(true, w, cx, |t, _, cx| t.show_kind(Kind::Titles, cx))));
    r.command(command("effects.show_sound", "Show sound effects", G, "waveform", |w, cx| with(false, w, cx, |t, _, cx| t.show_kind(Kind::Sound, cx))));
    r.command(command("effects.show_motion", "Show moves", G, "keyframes", |w, cx| with(false, w, cx, |t, _, cx| t.show_kind(Kind::Moves, cx))));
    r.command(
        command("titles.gather", "Make each old title one clip", "Edit", "typography", |_, cx| {
            app(cx).update(cx, |s, cx| {
                let list = vv_core::ops::gather_titles(&s.project, s.project.active_sequence);
                if list.is_empty() {
                    return commands::advise("No title of this film lies as several clips.", cx);
                }
                let said = gathered(&list);
                if s.edit_all("Make each old title one clip", list, cx).is_some() {
                    toast_with(Tone::Good, said, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
                }
            })
        })
        .in_film(),
    );
}

/// What is said after old titles were gathered.
fn gathered(list: &[Command]) -> String {
    fn count(list: &[Command]) -> usize {
        let of = |c: &Command| match c {
            Command::Nest { .. } => 1,
            Command::Batch { commands, .. } => count(commands),
            _ => 0,
        };
        list.iter().map(of).sum()
    }
    match count(list) {
        1 => "1 title is one clip now.".into(),
        n => format!("{n} titles are one clip each now."),
    }
}

/// The two lists, once they were opened.
#[derive(Default)]
struct Current {
    titles: Option<WeakEntity<Things>>,
    effects: Option<WeakEntity<Things>>,
}

impl Global for Current {}

fn current(titles: bool, cx: &App) -> Option<Entity<Things>> {
    let c = cx.try_global::<Current>()?;
    if titles { c.titles.as_ref()?.upgrade() } else { c.effects.as_ref()?.upgrade() }
}

/// Opens a list and does something with it. It is made when the side is drawn with it, so this waits for a frame.
pub fn with(titles: bool, window: &mut Window, cx: &mut App, f: fn(&mut Things, &mut Window, &mut Context<Things>)) {
    app(cx).update(cx, |s, cx| s.show_list(if titles { TITLES } else { EFFECTS }, cx));
    window.on_next_frame(move |window, cx| {
        if let Some(t) = current(titles, cx) {
            t.update(cx, |t, cx| f(t, window, cx));
        }
    });
}

/// The effect or move that was used last. Titles and transitions are not repeated.
fn last(cx: &App) -> Option<Entry> {
    stars::recent(cx).iter().filter_map(|id| entries::find(id, cx)).find(|e| matches!(e.make, Make::Effect { .. } | Make::Motion(_)))
}

fn on_layer(e: &Entry) -> bool {
    matches!(e.make, Make::Effect { sound: false, .. })
}

/// Puts an entry into the film and remembers it.
pub fn use_it(e: &Entry, layer: bool, cx: &mut App) {
    trial::stop(cx);
    let done = if layer { apply::on_layer(e, cx) } else { apply::apply(e, cx) };
    if done {
        if let Make::Effect { sound, .. } = e.make {
            crate::asks::inspector::show_effects(sound, cx);
        }
        stars::used(&e.id, cx);
    }
}

/// What Enter does with an entry.
pub fn verb(e: &Entry) -> &'static str {
    match e.make {
        Make::Effect { .. } | Make::Motion(_) => "Use on the clip",
        Make::Letters => "Fill with the clip",
        Make::Transition { .. } => "Add at the cut",
        _ => "Add at the playhead",
    }
}

/// Space: plays the film with the entry in it.
pub fn try_entry(e: &Entry, values: Vec<(String, String)>, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let aim = apply::Aim::of(s, cx);
    let project = s.project.clone();
    let media = s.selection.media.clone();
    let e = e.clone();
    trial::turn(&key(&e), e.name.clone(), window, cx, move |session| match &e.make {
        Make::Template(id) => {
            let (commands, _) = place::template_commands(session, id, &media, &values, 0, true)?;
            let (film, _) = session.preview(&commands).map_err(|e| e.to_string())?;
            let long = film.active().duration().min(film.active().settings.rate.frames(14.));
            Ok(Reel::of(film, 0, long))
        }
        Make::Title(id) if !values.is_empty() => {
            let commands = place::title_commands(&project, id, aim.at, &values).ok_or("This title could not be made.")?;
            let long = project.active().settings.rate.frames(e.seconds.unwrap_or(4.));
            Reel::film(session, &commands, aim.at, aim.at + long)
        }
        _ => {
            let done = apply::plan(&e, &project, &aim)?;
            Reel::film(session, &done.commands, done.show.0, done.show.1)
        }
    });
}

pub fn key(e: &Entry) -> String {
    format!("entry:{}", e.id)
}

/// The menu of an entry.
pub fn menu(e: &Entry, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let (one, two, three, star) = (e.clone(), e.clone(), e.clone(), e.id.clone());
    let on = stars::all(cx).contains(&e.id);
    let mut items: Vec<Item> = vec![item(verb(e), move |_, cx| use_it(&one, false, cx)).note("Enter").into()];
    if matches!(e.section, Kind::Effects | Kind::Sound) {
        let why = (!on_layer(e)).then(|| "A sound effect needs a clip with sound".into());
        items.push(item("Put on an adjustment layer", move |_, cx| use_it(&two, true, cx)).off(why).into());
    }
    items.push(item("Try it", move |window, cx| try_entry(&three, vec![], window, cx)).note("Space").into());
    if matches!(e.make, Make::Title(_) | Make::Template(_)) {
        let id = e.id.clone();
        items.push(item("Fill in the words first", move |window, cx| crate::library::open_with(&id, window, cx)).into());
    }
    items.push(item(if on { "Remove from favourites" } else { "Add to favourites" }, move |_, cx| stars::turn(&star, cx)).into());
    if let (true, Make::Effect { kind, .. }) = (e.own, &e.make) {
        let (kind, name) = (kind.clone(), e.name.clone());
        items.extend([Item::Line, item("Remove this preset", move |_, cx| presets::remove(&name, &kind, cx)).danger().into()]);
    }
    open_menu(Place::At(at), items, window, cx);
}

#[derive(Clone)]
enum Line {
    Head(SharedString, usize),
    /// An entry by its place in the full list, and the group it is seen in.
    Thing(usize, SharedString),
    Say(SharedString),
    Do(&'static str),
}

pub struct Things {
    /// The list Titles, or else Effects.
    titles: bool,
    desk: Desk,
    all: Rc<Vec<Entry>>,
    liked: BTreeSet<String>,
    /// As old as the open list, so that nothing moves away under the pointer.
    recent: Vec<String>,
    groups: Vec<Group>,
    folded: BTreeSet<String>,
    lines: Vec<Line>,
    flow: Flow,
    /// What the lines were made for: the words, and a number that goes up with every other change.
    made: Option<(String, u64)>,
    measures: Option<Measures>,
    turn: u64,
    count: usize,
    /// The chosen entry, by its id and the group it is chosen in.
    on: Option<(String, SharedString)>,
    /// The card under the pointer and the step of its moving picture.
    over: Option<(String, usize)>,
    tick: Option<Task<()>>,
}

impl Things {
    fn new(titles: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.weak_entity();
        let c = cx.default_global::<Current>();
        *(if titles { &mut c.titles } else { &mut c.effects }) = Some(me);
        let (list, words) = if titles { (TITLES, "Search titles") } else { (EFFECTS, "Search effects") };
        let desk = Desk::new(Some(list), words, window, cx);
        cx.observe_global::<presets::Changed>(|t: &mut Self, cx| {
            t.all = Rc::new(entries::entries(&presets::all(cx)));
            t.turn += 1;
            cx.notify();
        })
        .detach();
        if titles {
            let s = crate::stills::stills(cx);
            cx.observe(&s, |_, _, cx| cx.notify()).detach();
            let g = cards::ground(cx);
            cx.observe(&g, |_, _, cx| cx.notify()).detach();
        }
        let fold = format!("{list}.folded");
        Self {
            titles,
            desk,
            all: Rc::new(entries::entries(&presets::all(cx))),
            liked: stars::all(cx),
            recent: stars::recent(cx),
            groups: vec![],
            folded: prefs::get(cx).note(&fold).unwrap_or_default(),
            lines: vec![],
            flow: Flow::default(),
            made: None,
            measures: None,
            turn: 0,
            count: 0,
            on: None,
            over: None,
            tick: None,
        }
    }

    fn list(&self) -> &'static str {
        if self.titles { TITLES } else { EFFECTS }
    }

    fn search_from(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.desk.search.update(cx, |i, cx| i.focus_all(window, cx));
        cx.notify();
    }

    fn prepare(&mut self, cx: &mut App) {
        let words = self.desk.words(cx);
        let liked = stars::all(cx);
        if liked != self.liked {
            self.liked = liked;
            self.turn += 1;
        }
        if self.made.as_ref().is_none_or(|m| *m != (words.clone(), self.turn)) {
            self.groups = groups(&self.all, self.titles, &words, &self.liked, &self.recent);
            let mut lines = vec![];
            for g in &self.groups {
                let name = SharedString::from(g.name.clone());
                lines.push(Line::Head(name.clone(), g.items.len()));
                if !self.folded.contains(&g.name) {
                    lines.extend(g.items.iter().map(|i| Line::Thing(*i, name.clone())));
                }
            }
            // A favourite is one thing, though it is listed in two places.
            self.count = self.groups.iter().filter(|g| g.name != LIKED && g.name != LATELY).map(|g| g.items.len()).sum();
            if self.groups.is_empty() {
                lines.push(Line::Say(format!("Nothing is called \u{201c}{words}\u{201d}.").into()));
            }
            if self.titles {
                lines.push(Line::Do("open.library"));
            }
            self.lines = lines;
            self.made = Some((words, self.turn));
            self.measures = None;
        }
        let s = *Sizes::get(cx);
        let f = |p: Pixels| f32::from(p);
        let width = self.desk.width.get();
        let columns = shelf::columns(px(width));
        let (gap, shape) = (8., cards::shape(&app(cx).read(cx).project));
        let wide = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
        let card = (wide * shape.1 as f32 / shape.0 as f32).round() + 4. + f(s.h_name);
        let measures = Measures { width, columns, gap, under: 6., card, head: f(s.h_row), air: f(s.gap_rows) };
        if self.measures != Some(measures) {
            self.measures = Some(measures);
            let titles = self.titles;
            let take = |l: &Line| match l {
                Line::Head(..) => Take::Head,
                Line::Thing(..) if titles => Take::Card,
                Line::Thing(..) | Line::Do(_) => Take::Row(f(s.h_row)),
                Line::Say(_) => Take::Line(f(s.h_row)),
            };
            self.flow = Flow::new(self.lines.iter().map(take), &measures);
        }
    }

    fn fold(&mut self, name: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.folded.remove(name);
        } else {
            self.folded.insert(name.into());
        }
        self.turn += 1;
        let (all, note) = (self.folded.clone(), format!("{}.folded", self.list()));
        prefs::set(cx, move |p| p.remember(&note, all));
        cx.notify();
    }

    /// The label lines, to go straight to one.
    fn sections(&self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        let items = self.groups.iter().map(|g| {
            let (me, name) = (me.clone(), g.name.clone());
            item(g.name.clone(), move |_, cx| _ = me.update(cx, |t, cx| t.go_to(&name, cx))).note(g.items.len().to_string()).into()
        });
        open_menu(place, items.collect(), window, cx);
    }

    /// Brings a section to the top, opened.
    fn go_to(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.folded.contains(name) {
            self.fold(name, true, cx);
        }
        self.prepare(cx);
        if let Some(i) = self.lines.iter().position(|l| matches!(l, Line::Head(n, _) if n.as_ref() == name)) {
            let y = self.flow.spots[i].y;
            self.desk.scroller.handle.set_offset(gpui::point(px(0.), px(-y)));
        }
        cx.notify();
    }

    fn show_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.desk.search.update(cx, |i, cx| i.clear(cx));
        self.prepare(cx);
        let first = self.groups.iter().find(|g| g.name != LIKED && g.name != LATELY && g.items.iter().any(|i| self.all[*i].section == kind));
        if let Some(name) = first.map(|g| g.name.clone()) {
            self.go_to(&name, cx);
        }
    }

    fn entry(&self, i: usize) -> Option<&Entry> {
        let Some(Line::Thing(n, _)) = self.lines.get(i) else { return None };
        self.all.get(*n)
    }

    /// The pointer came to a card or left it. While it rests there the card moves.
    fn rest(&mut self, on: bool, e: &Entry, cx: &mut Context<Self>) {
        if !on {
            if self.over.as_ref().is_some_and(|o| o.0 == e.id) {
                (self.over, self.tick) = (None, None);
                cards::left(e, cards::shape(&app(cx).read(cx).project), cx);
                cx.notify();
            }
            return;
        }
        if less_motion(cx) {
            return;
        }
        self.over = Some((e.id.clone(), 0));
        self.tick = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            loop {
                let more = me.update(cx, |t, cx| {
                    let Some(o) = &mut t.over else { return false };
                    o.1 += 1;
                    cx.notify();
                    true
                });
                if !more.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(Duration::from_millis(110)).await;
            }
        }));
    }

    fn thing(&mut self, i: usize, n: usize, group: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let e = self.all[n].clone();
        let chosen = self.on.as_ref().is_some_and(|o| o.0 == e.id && o.1 == *group);
        let liked = self.liked.contains(&e.id);
        let playing = trial::at(&key(&e), cx);
        let id = SharedString::from(format!("{group} {}", e.id));
        let el = if self.titles {
            let step = self.over.as_ref().filter(|o| o.0 == e.id).map(|o| o.1);
            let shape = cards::shape(&app(cx).read(cx).project);
            let picture = cards::picture(&e, &[], shape, step, cx).children(playing.map(|p| bar(p, cx)));
            let c = card(id.clone(), picture, e.name.clone()).ratio(shape.0 as f32 / shape.1 as f32).chosen(chosen);
            match e.seconds {
                Some(s) => c.fact(length_name(s)).into_any_element(),
                None => c.into_any_element(),
            }
        } else {
            let star = e.id.clone();
            let button = icon_button("star", if liked { "star-filled" } else { "star" })
                .small()
                .icon_size(14.)
                .color(if liked { t.dim } else { t.faint })
                .tip(if liked { "Remove from favourites" } else { "Add to favourites" })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    stars::turn(&star, cx)
                });
            let button = div().flex_none().mr(px(-4.)).when(!liked, |d| d.invisible().group_hover("list-row", |s| s.visible())).child(button);
            list_row(id.clone(), e.name.clone()).chosen(chosen).trailing(button).into_any_element()
        };
        let (over, right, label, sign) = (e.clone(), e.clone(), SharedString::from(e.name.clone()), e.section.icon());
        let tip = (!self.titles).then(|| e.clone());
        div()
            .id(SharedString::from(format!("box {id}")))
            .relative()
            .size_full()
            .child(el)
            .when(!self.titles, |d| d.children(playing.map(|p| bar(p, cx).left(px(8.)))))
            .on_hover(cx.listener(move |t, on: &bool, _, cx| {
                if t.titles {
                    t.rest(*on, &over, cx);
                }
            }))
            .on_click(cx.listener(move |t, ev: &gpui::ClickEvent, window, cx| {
                if !presses(ev) {
                    return;
                }
                window.focus(&t.desk.focus, cx);
                t.choose(i, false, window, cx);
                if ev.click_count() == 2 {
                    t.add(window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |t, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    t.choose(i, false, window, cx);
                    menu(&right, ev.position, window, cx);
                }),
            )
            .when_some(tip, |d, e| d.tooltip(move |_, cx| cx.new(|cx| Sight::new(e.clone(), cx)).into()).tooltip_show_delay(tip_delay(cx)))
            .on_drag(apply::dragged(&e, cx), move |_, at, _, cx| cx.new(|_| DragGhost { label: label.clone(), icon: sign, count: 1, at }))
            .into_any_element()
    }

    fn line(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.lines[i].clone() {
            Line::Thing(n, group) => self.thing(i, n, &group, cx),
            Line::Head(name, count) => {
                let (me, key) = (cx.entity(), name.to_string());
                section(name.clone(), name.clone())
                    .open(!self.folded.contains(name.as_ref()))
                    .fact(count.to_string())
                    .first()
                    .on_toggle(move |open, _, cx| me.update(cx, |t, cx| t.fold(&key, open, cx)))
                    .into_any_element()
            }
            Line::Say(text) => {
                let (t, z) = (Theme::get(cx), Sizes::get(cx));
                z.body.on(h()).h_full().text_color(t.dim).truncate().child(text).into_any_element()
            }
            Line::Do(id) => command_named(id, "The whole library", self.on.as_ref().is_some_and(|o| o.0 == id), cx),
        }
    }
}

impl Shelf for Things {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        matches!(self.lines.get(i), Some(Line::Thing(..) | Line::Do(_)))
    }

    fn name(&self, i: usize) -> String {
        self.entry(i).map(|e| e.name.clone()).unwrap_or_default()
    }

    fn at(&self, _: &App) -> Option<usize> {
        let on = self.on.as_ref()?;
        self.lines.iter().position(|l| match l {
            Line::Thing(n, g) => *g == on.1 && self.all[*n].id == on.0,
            Line::Do(id) => *id == on.0,
            _ => false,
        })
    }

    fn choose(&mut self, i: usize, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.on = match self.lines.get(i) {
            Some(Line::Thing(n, group)) => Some((self.all[*n].id.clone(), group.clone())),
            Some(Line::Do(id)) => Some((id.to_string(), "".into())),
            _ => return,
        };
        let key = self.entry(i).map(key).unwrap_or_default();
        trial::moved_to(&key, cx);
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.at(cx) else { return };
        if let Some(Line::Do(id)) = self.lines.get(i) {
            return commands::run(id, window, cx);
        }
        if let Some(e) = self.entry(i).cloned() {
            cx.defer(move |cx| use_it(&e, false, cx));
        }
    }

    fn enter_does(&self, cx: &App) -> Option<&'static str> {
        let i = self.at(cx)?;
        Some(match self.entry(i).map(|e| &e.make) {
            None => "do it",
            Some(Make::Effect { .. } | Make::Motion(_)) => "use on the clip",
            Some(Make::Letters) => "fill with the clip",
            Some(Make::Transition { .. }) => "add at the cut",
            Some(_) => "add at the playhead",
        })
    }

    fn space_does(&self, cx: &App) -> Option<&'static str> {
        self.entry(self.at(cx)?).map(|_| "try it")
    }

    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.at(cx).and_then(|i| self.entry(i)).cloned() {
            window.defer(cx, move |window, cx| try_entry(&e, vec![], window, cx));
        }
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        self.on = None;
        cx.notify();
    }

    fn beside_search(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let me = cx.entity();
        let go = icon_button("sections", "list").tip("Go to a section").off(self.groups.is_empty().then(|| "Nothing is listed".into()));
        Some(go.on_open(move |b, window, cx| me.update(cx, |t, cx| t.sections(Place::BelowEnd(b), window, cx))).into_any_element())
    }
}

impl Render for Things {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.desk.drawn(window, cx) {
            self.recent = stars::recent(cx);
            self.turn += 1;
        }
        self.prepare(cx);
        shelf::say_count(self.list(), self.count, cx);
        if self.titles {
            cards::ground(cx).update(cx, |g, cx| g.want(cx));
        }
        let holds = self.all.iter().filter(|e| (e.section == Kind::Titles) == self.titles).count();
        let made: Vec<(usize, AnyElement)> = shelf::seen(&self.flow, &self.desk.scroller, window).map(|i| (i, self.line(i, cx))).collect();
        let body = shelf::shelf(self.list(), &self.flow, &self.desk.scroller, &self.desk.width, made, cx);
        shelf::frame(self, holds, body, window, cx)
    }
}

/// The moving pictures of effects, for the tips.
struct Shared(Entity<Previews>);
impl Global for Shared {}

fn previews_of(cx: &mut App) -> Entity<Previews> {
    if let Some(p) = cx.try_global::<Shared>() {
        return p.0.clone();
    }
    let p = cx.new(|_| Previews::default());
    cx.set_global(Shared(p.clone()));
    p
}

/// The tip of an effect: what it does to a picture, moving, and what it is in one line.
pub struct Sight {
    e: Entry,
    since: Instant,
    _beat: Task<()>,
}

impl Sight {
    pub fn new(e: Entry, cx: &mut Context<Self>) -> Self {
        let beat = cx.spawn(async move |me, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs_f32(1. / previews::SPEED)).await;
                if me.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        Self { e, since: Instant::now(), _beat: beat }
    }
}

impl Render for Sight {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let pictured = !matches!(self.e.make, Make::Effect { sound: true, .. });
        let still = less_motion(cx);
        let image = pictured.then(|| {
            previews_of(cx).update(cx, |p, cx| {
                p.want((!still).then_some(&self.e), &[&self.e]);
                p.next(|p: &mut Previews| p, cx);
                if still { p.still(&self.e.id) } else { p.at(&self.e.id, self.since.elapsed().as_secs_f32()) }
            })
        });
        let about = (!self.e.about.is_empty()).then(|| SharedString::from(self.e.about.clone()));
        let picture = image.map(|p| {
            div().w(px(240.)).h(px(135.)).mt(px(8.)).rounded(R_CLIP).overflow_hidden().bg(t.black).children(
                p.map(|p| canvas(|_, _, _| {}, move |b: Bounds<Pixels>, _, window, _| paint_picture(&p, b, true, R_CLIP, window)).size_full()),
            )
        });
        div().pt(px(6.)).pl(px(2.)).child(tip_box(self.e.name.clone(), None, about, cx).max_w(px(256.)).children(picture.map(|p| p.mb(px(8.)))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_counts_the_titles_that_became_one_clip() {
        let title = |ids: &[vv_core::Id]| Command::Nest { ids: ids.to_vec(), name: String::new(), title: true };
        let gather = |commands| [Command::Batch { label: "Gather".into(), commands }];
        assert_eq!(gathered(&gather(vec![title(&[1, 2]), title(&[3, 4, 5]), Command::RemoveTrack { id: 9 }])), "2 titles are one clip each now.");
        assert_eq!(gathered(&gather(vec![title(&[1, 2])])), "1 title is one clip now.");
    }
}
