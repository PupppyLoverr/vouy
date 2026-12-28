//! The library: everything that can be put in a film and is not its own footage. It stands in the place of the timeline,
//! in columns by kind (6.10).

pub mod ears;
pub mod place;
pub mod scenes;
mod side;
pub mod things;

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, ClipboardItem, Context, Entity, ExternalPaths, Global, Hsla, IntoElement, MouseButton, MouseDownEvent, Pixels, Point,
    Render, ScrollHandle, SharedString, Task, WeakEntity, Window, canvas, div, fill, point, prelude::*, px, size,
};
use vv_core::Id;
use vv_core::model::Project;
use vv_engine::library;
use vv_engine::library::recipes::Origin;

pub use self::place::coming_sound;
use self::ears::{Heard, ears};
use self::things::{Part, Thing, Want, columns, count_line, file_kind, in_film, made};
use crate::commands::{command, advise, complain};
use crate::effects::entries::Make;
use crate::effects::{apply, menu as made_menu, try_entry, use_it};
use crate::footage::bar;
use crate::names::length_name;
use crate::registry::{self, Registry, ToolDef};
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::{Dragged, Land, app};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::*;
use crate::{cards, stars, trial};

const TOOL: &str = "library";
/// The words of the head, after "All".
const WORDS: [Part; 5] = [Part::Music, Part::Sounds, Part::Titles, Part::Templates, Part::Recipes];
/// Between two columns, with a thin line in the middle.
const APART: f32 = 36.;
/// A column is never narrower than this. In a narrow window they are scrolled sideways.
const LEAST: f32 = 232.;

pub fn register(r: &mut Registry) {
    r.tool(ToolDef {
        id: TOOL,
        name: "Library",
        key: "open.library",
        list: None,
        head: |_| Default::default(),
        make: |window, cx| cx.new(|cx| Library::new(window, cx)).into(),
        side: Some(|window, cx| cx.new(|cx| side::Side::new(window, cx)).into()),
    });
    r.tool_head(TOOL, dress);
    let editor = |cx: &App| app(cx).read(cx).page == crate::state::Page::Editor;
    r.command(
        command("library.show", "Search the library", "Library", "package", |w, cx| {
            with(w, cx, |l, window, cx| {
                l.want.only = None;
                l.changed(cx);
                l.desk.search.update(cx, |i, cx| i.focus_all(window, cx))
            })
        })
        .when(editor),
    );
    r.command(command("library.sounds", "Show sounds", "Library", "waveform", |w, cx| with(w, cx, |l, _, cx| l.show(Some(Part::Sounds), cx))).when(editor));
    r.command(command("library.music", "Show music", "Library", "music", |w, cx| with(w, cx, |l, _, cx| l.show(Some(Part::Music), cx))).when(editor));
    r.command(command("library.titles", "Show titles", "Library", "typography", |w, cx| with(w, cx, |l, _, cx| l.show(Some(Part::Titles), cx))).when(editor));
    r.command(command("library.templates", "Show templates", "Library", "template", |w, cx| with(w, cx, |l, _, cx| l.show(Some(Part::Templates), cx))).when(editor));
    r.command(command("library.recipes", "Show recipes", "Library", "book", |w, cx| with(w, cx, |l, _, cx| l.show(Some(Part::Recipes), cx))).when(editor));
    r.command(command("library.credits", "Copy the credits of this film", "Library", "clipboard", |_, cx| copy_credits(cx)).when(editor));
}

struct Current(WeakEntity<Library>);
impl Global for Current {}

fn current(cx: &App) -> Option<Entity<Library>> {
    cx.try_global::<Current>()?.0.upgrade()
}

/// Opens the library and does something with it. It is made when it is drawn first, so this waits for a frame.
fn with(window: &mut Window, cx: &mut App, run: impl FnOnce(&mut Library, &mut Window, &mut Context<Library>) + 'static) {
    app(cx).update(cx, |s, cx| s.show_tool(TOOL, cx));
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            if let Some(l) = current(cx) {
                l.update(cx, |l, cx| run(l, window, cx));
            }
        })
    });
}

/// Opens the library at a thing, with the cursor in its first text.
pub fn open_with(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    with(window, cx, move |l, window, cx| {
        l.desk.search.update(cx, |i, cx| i.clear(cx));
        l.want = Want::default();
        l.prepare(cx);
        l.choose_key(&id, window, cx);
        l.fill_in = true;
        app(cx).update(cx, |s, cx| {
            if !s.frame.right {
                s.turn_side(false, cx);
            }
        });
        cx.notify();
    });
}

fn copy_credits(cx: &mut App) {
    let s = app(cx).read(cx);
    let text = place::credits(&s.project, &s.session.folders().library().display().to_string());
    if text.is_empty() {
        return toast(Tone::Info, "Nothing in this film needs a credit.", cx);
    }
    let n = text.lines().count();
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    toast(Tone::Good, if n == 1 { "One credit was copied.".to_string() } else { format!("{n} credits were copied.") }, cx);
}

/// The head of the tool: the search field, the words, the two switches.
fn dress(head: ToolHead, _: &mut Window, cx: &mut App) -> ToolHead {
    let Some(l) = current(cx) else { return head };
    let (search, want) = (l.read(cx).desk.search.clone(), l.read(cx).want.clone());
    let on = want.only.and_then(|p| WORDS.iter().position(|w| *w == p)).map_or(0, |i| i + 1);
    let words = std::iter::once("All").chain(WORDS.iter().map(|p| p.name())).map(choice).collect();
    let (a, b, c, d) = (l.clone(), l.clone(), l.clone(), l);
    let wide = crate::layout::now(cx).timeline.w;
    let head = head.choices(
        h().gap(px(12.))
            .child(div().w(px(if wide < 1300. { 200. } else { 300. })).key_context("Picker").on_action(move |_: &PickDown, window, cx| a.update(cx, |l, cx| l.down(window, cx))).child(search_field(&search)))
            .child(segmented("parts", words, on, move |i, _, cx| b.update(cx, |l, cx| l.show((i > 0).then(|| WORDS[i - 1]), cx))))
            .child(
                h().gap(px(2.))
                    .child(button("liked", "Favourites").ghost().active(want.liked).on_click(move |_, _, cx| {
                        c.update(cx, |l, cx| {
                            l.want.liked = !l.want.liked;
                            l.changed(cx)
                        })
                    }))
                    .child(button("mine", "Mine").ghost().active(want.mine).tip("Files that you keep here for every film").on_click(move |_, _, cx| {
                        d.update(cx, |l, cx| {
                            l.want.mine = !l.want.mine;
                            l.changed(cx)
                        })
                    })),
            ),
    );
    if want.mine { head.fact(button("add-files", "Add files").on_click(|_, window, cx| if let Some(l) = current(cx) { l.update(cx, |l, cx| l.add_files(window, cx)) })) } else { head }
}

struct Column {
    part: Part,
    things: Vec<Thing>,
    head: SharedString,
    flow: Flow,
    measures: Option<Measures>,
    scroller: Scroller,
    width: Rc<Cell<f32>>,
}

pub struct Library {
    desk: Desk,
    want: Want,
    own: Vec<PathBuf>,
    liked: BTreeSet<String>,
    columns: Vec<Column>,
    /// What the columns were made for.
    made: Option<Want>,
    /// What is in the film, and the film it was read from.
    used: (Option<Arc<Project>>, HashSet<String>),
    /// The column of the chosen thing, and its key.
    in_column: usize,
    on: Option<String>,
    /// The words and colours that were typed for titles, by the id of the title.
    values: HashMap<String, Vec<(String, String)>>,
    /// Templates that open as a film of their own.
    alone: bool,
    /// The right side puts the cursor in the first text, once.
    fill_in: bool,
    over: Option<(String, usize)>,
    tick: Option<Task<()>>,
    sideways: ScrollHandle,
}

impl Library {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.weak_entity();
        cx.set_global(Current(me));
        let desk = Desk::new(None, "Search the library", window, cx);
        shelf::search_of(TOOL, &desk.search, cx);
        let s = crate::stills::stills(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        let e = ears(cx);
        cx.observe(&e, |l: &mut Self, e, cx| {
            let name = e.read(cx).on().and_then(|k| l.columns.iter().flat_map(|c| &c.things).find(|t| t.key() == *k)).map(|t| t.name().into());
            trial::label(name, |cx| ears(cx).update(cx, |e, cx| e.stop(cx)), cx);
            cx.notify()
        })
        .detach();
        let g = cards::ground(cx);
        cx.observe(&g, |_, _, cx| cx.notify()).detach();
        cx.observe(&app(cx), |l: &mut Self, s, cx| {
            // The library was left: what is heard ends.
            if s.read(cx).frame.tool.as_deref() != Some(TOOL) {
                ears(cx).update(cx, |e, cx| if e.on().is_some() { e.stop(cx) });
            } else if l.used.0.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &s.read(cx).project)) {
                cx.notify();
            }
        })
        .detach();
        Self {
            desk,
            want: Want::default(),
            own: stars::own(cx),
            liked: stars::all(cx),
            columns: vec![],
            made: None,
            used: (None, HashSet::new()),
            in_column: 0,
            on: None,
            values: HashMap::new(),
            alone: false,
            fill_in: false,
            over: None,
            tick: None,
            sideways: ScrollHandle::new(),
        }
    }

    fn show(&mut self, part: Option<Part>, cx: &mut Context<Self>) {
        self.want.only = part;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.made = None;
        cx.notify();
        // The words in the head are drawn by the frame.
        app(cx).update(cx, |_, cx| cx.notify());
    }

    /// Makes the columns when something was asked for, and places everything when the room changed.
    fn prepare(&mut self, cx: &mut App) {
        self.want.words = self.desk.words(cx);
        let liked = stars::all(cx);
        let state = app(cx).read(cx);
        let film = state.project.clone();
        let mut again = self.made.as_ref() != Some(&self.want) || liked != self.liked;
        if self.used.0.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &film)) {
            let used = in_film(&film, &state.session.folders().library().display().to_string());
            again |= used != self.used.1;
            self.used = (Some(film.clone()), used);
        }
        if again {
            self.liked = liked;
            let mut old: HashMap<Part, Scroller> = self.columns.drain(..).map(|c| (c.part, c.scroller)).collect();
            if self.made.as_ref() != Some(&self.want) {
                old.clear();
            }
            let recipes = crate::tool_call::recipes(&app(cx).read(cx).session);
            self.columns = columns(&self.want, &self.own, &recipes, &self.liked)
                .into_iter()
                .map(|(part, things)| {
                    let head = count_line(&things, &self.used.1).into();
                    Column { part, head, things, flow: Flow::default(), measures: None, scroller: old.remove(&part).unwrap_or_default(), width: Rc::default() }
                })
                .collect();
            self.made = Some(self.want.clone());
            let on = self.on.take();
            self.in_column = 0;
            if let Some(key) = on {
                self.find(&key);
            }
        }
        let s = *Sizes::get(cx);
        let shape = cards::shape(&film);
        let ratio = shape.0 as f32 / shape.1 as f32;
        let widths = widths(&self.columns.iter().map(|c| c.part).collect::<Vec<_>>(), self.room());
        for (c, width) in self.columns.iter_mut().zip(widths) {
            c.width.set(width);
            let rows = c.part.rows();
            let (gap, least) = if rows { (APART, 380.) } else { (8., if width > 700. { 180. } else { 128. }) };
            let columns = (((width + gap) / (least + gap)).floor() as usize).max(1);
            let wide = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
            let line = f32::from(s.h_name);
            // One name of two lines makes the whole column so, for a straight edge under the pictures.
            let long = c.things.iter().any(|t| t.name().chars().count() as f32 * 7. > wide - 44.);
            let card = if rows { f32::from(s.h_row) + 6. } else { (wide / ratio).round() + 4. + if long { 2. * line } else { line } };
            let m = Measures { width, columns, gap, under: if rows { 0. } else { 6. }, card, head: 0., air: 0. };
            if c.measures != Some(m) {
                c.flow = Flow::new(c.things.iter().map(|_| Take::Card), &m);
                c.measures = Some(m);
            }
        }
    }

    fn room(&self) -> f32 {
        match self.desk.width.get() {
            w if w > 0. => w,
            _ => 1200.,
        }
    }

    fn find(&mut self, key: &str) -> bool {
        let Some(c) = self.columns.iter().position(|c| c.things.iter().any(|t| t.key() == key)) else { return false };
        (self.in_column, self.on) = (c, Some(key.into()));
        true
    }

    fn choose_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.find(key)
            && let Some(i) = self.at(cx)
        {
            self.show_at(i, window, cx);
        }
    }

    fn chosen(&self) -> Option<&Thing> {
        let key = self.on.as_ref()?;
        self.columns.get(self.in_column)?.things.iter().find(|t| t.key() == *key)
    }

    fn values_of(&self, id: &str) -> Vec<(String, String)> {
        self.values.get(id).cloned().unwrap_or_default()
    }

    fn set_values(&mut self, id: &str, values: Vec<(String, String)>, cx: &mut Context<Self>) {
        let film = app(cx).read(cx).project.clone();
        if let Some(e) = made(id) {
            cards::forget(&e, cards::shape(&film), cx);
        }
        self.values.insert(id.into(), values);
        cx.notify();
    }

    /// Down from the search field, into the first column.
    fn down(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.columns.is_empty() {
            return;
        }
        self.in_column = 0;
        window.focus(&self.desk.focus.clone(), cx);
        self.show_at(0, window, cx);
    }

    /// Chooses a thing and brings it into sight.
    fn show_at(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(i, false, window, cx);
        let Some(c) = self.columns.get(self.in_column) else { return };
        let Some(spot) = c.flow.clear(i) else { return };
        let (view, now) = (f32::from(c.scroller.handle.bounds().size.height), c.scroller.handle.offset());
        if view > 0. {
            c.scroller.handle.set_offset(point(now.x, px(shelf::offset_for(spot, view, now.y.into()))));
        }
        let left: f32 = self.columns[..self.in_column].iter().map(|c| c.width.get() + APART).sum();
        let (room, at) = (self.room(), -f32::from(self.sideways.offset().x));
        let to = if left < at { left } else { at.max(left + c.width.get() - room) };
        self.sideways.set_offset(point(px(-to), px(0.)));
    }

    /// Adds a thing at the playhead.
    fn put(&mut self, thing: &Thing, cx: &mut Context<Self>) {
        let at = app(cx).read(cx).playhead();
        ears(cx).update(cx, |e, cx| e.stop(cx));
        trial::stop(cx);
        match thing {
            Thing::Sound(a) => place::add_sound(&a.id, at, cx),
            Thing::Made(e) => {
                let values = self.values_of(&e.id);
                match &e.make {
                    Make::Template(id) => {
                        place::add_template(id, at, values, self.alone, cx);
                        stars::used(&e.id, cx);
                    }
                    Make::Title(id) if !values.is_empty() => {
                        place::add_title(id, at, &values, cx);
                        stars::used(&e.id, cx);
                    }
                    _ => use_it(e, false, cx),
                }
            }
            Thing::Recipe(r) => {
                let id = r.id.clone();
                let Some(w) = cx.active_window() else { return };
                cx.defer(move |cx| _ = w.update(cx, |_, window, cx| crate::asks::recipes::open(id, window, cx)));
            }
            Thing::File(p) if p.is_file() => place::add_file(p, at, cx),
            Thing::File(p) => complain(format!("{} is not there any more.", p.display()), cx),
        }
    }

    /// Plays a sound from a part of its length.
    fn listen(&self, key: &str, from: f32, cx: &mut Context<Self>) {
        trial::stop(cx);
        ears(cx).update(cx, |e, cx| e.play(key, from, cx));
    }

    fn add_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        crate::files::pick(crate::file_dialog::Want::media("Add files to the library"), window, cx, move |paths, _, cx| {
            me.update(cx, |l, cx| l.take_files(paths, cx));
        });
    }

    fn take_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for p in paths {
            if p.is_file() && !self.own.contains(&p) {
                self.own.insert(0, p);
            }
        }
        self.keep_own(cx);
    }

    fn drop_own(&mut self, p: &PathBuf, cx: &mut Context<Self>) {
        self.own.retain(|x| x != p);
        self.on = None;
        self.keep_own(cx);
    }

    fn keep_own(&mut self, cx: &mut Context<Self>) {
        stars::set_own(self.own.clone(), cx);
        self.changed(cx);
    }

    fn menu(&mut self, thing: &Thing, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Thing::Made(e) = thing {
            let e = e.clone();
            return window.defer(cx, move |window, cx| made_menu(&e, at, window, cx));
        }
        let me = cx.entity();
        let key = thing.key();
        let (a, b, x, y, liked) = (me.clone(), me.clone(), thing.clone(), key.clone(), self.liked.contains(&key));
        let heard = thing.part().heard();
        let mut items: Vec<Item> = vec![item(if thing.part() == Part::Recipes { "Make a film" } else { "Add at the playhead" }, move |_, cx| a.update(cx, |l, cx| l.put(&x, cx))).note("Enter").into()];
        if heard {
            items.push(item("Listen", move |_, cx| b.update(cx, |l, cx| l.listen(&y, 0., cx))).note("Space").into());
        }
        items.push(item(if liked { "Remove from favourites" } else { "Add to favourites" }, move |_, cx| stars::turn(&key, cx)).into());
        if let Thing::Recipe(r) = thing
            && let Origin::Own(p) = &r.origin
        {
            let p = p.clone();
            items.push(item("Show in folder", move |_, cx| cx.reveal_path(&p)).into());
        }
        if let Thing::File(p) = thing {
            let (show, p) = (p.clone(), p.clone());
            let why = (!show.is_file()).then(|| "The file is not there any more".into());
            items.push(item("Show in folder", move |_, cx| cx.reveal_path(&show)).off(why).into());
            items.push(Item::Line);
            items.push(item("Remove from the library", move |_, cx| me.update(cx, |l, cx| l.drop_own(&p, cx))).into());
        }
        open_menu(Place::At(at), items, window, cx);
    }

    /// The pointer came to a card or left it. While it rests there the card moves.
    fn rest(&mut self, on: bool, key: &str, cx: &mut Context<Self>) {
        if !on {
            if self.over.as_ref().is_some_and(|o| o.0 == key) {
                (self.over, self.tick) = (None, None);
                if let Some(e) = made(key) {
                    cards::left(&e, cards::shape(&app(cx).read(cx).project), cx);
                }
                cx.notify();
            }
            return;
        }
        if less_motion(cx) {
            return;
        }
        self.over = Some((key.into(), 0));
        self.tick = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            loop {
                let more = me.update(cx, |l, cx| {
                    let Some(o) = &mut l.over else { return false };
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

    fn star(&self, key: &str, under: Hsla, cx: &App) -> impl IntoElement + use<> {
        let t = *Theme::get(cx);
        let (on, key) = (self.liked.contains(key), key.to_string());
        div().flex_none().rounded(R_BTN).when(!on, |d| d.invisible().group_hover("list-row", move |s| s.visible().bg(under))).child(
            icon_button("star", if on { "star-filled" } else { "star" })
                .small()
                .icon_size(14.)
                .color(if on { t.dim } else { t.faint })
                .tip(if on { "Remove from favourites" } else { "Add to favourites" })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    stars::turn(&key, cx)
                }),
        )
    }

    /// The wave of a sound. A press in it plays from there.
    fn wave(&self, thing: &Thing, heard: Option<Arc<Heard>>, at: Option<f32>, wide: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let hit = if let Thing::Sound(a) = thing { a.seconds.filter(|s| *s > 0.).map(|s| (a.hit / s) as f32).filter(|h| *h > 0.02) } else { None };
        let room: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (place, key) = (room.clone(), thing.key());
        div()
            .id("wave")
            .relative()
            .flex_none()
            .w(px(wide))
            .h(px(20.))
            // Music is read a while after its row is seen. A press here plays it all the same, and the sign says so.
            .when(heard.is_none(), |d| d.child(h().absolute().inset_0().justify_center().child(icon("player-play", 14., t.faint))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |l, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&l.desk.focus, cx);
                    l.find(&key);
                    let b = place.get();
                    l.listen(&key, (f32::from(e.position.x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 0.99), cx);
                }),
            )
            .child(
                canvas(
                    move |b, _, _| room.set(b),
                    move |b, _, window, _| {
                        // Nothing stands for a wave that is not known. A flat line would say that the sound is silent.
                        let Some(x) = &heard else { return };
                        paint_wave(&x.wave, b, at, &t, window);
                        // Its loud moment, which lands on the playhead.
                        if let (Some(h), None) = (hit, at) {
                            window.paint_quad(fill(Bounds::new(point(b.left() + b.size.width * h, b.top()), size(px(1.), b.size.height)), t.dim));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// A sound or a file of the person: its wave, its name, a few words, its length.
    fn sound(&mut self, c: usize, i: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let thing = self.columns[c].things[i].clone();
        let wide = self.columns[c].flow.spots[i].w;
        let key = thing.key();
        let heard = thing.part().heard();
        let known = if heard { ears(cx).update(cx, |e, cx| e.heard(&key, cx)) } else { None };
        let (at, busy) = (ears(cx).read(cx).playing(&key), heard && ears(cx).read(cx).busy(&key));
        let chosen = self.on.as_ref() == Some(&key);
        let gone = matches!(&thing, Thing::File(p) if !p.is_file());
        let seconds = match &thing {
            Thing::Sound(a) if a.seconds.is_some() => a.seconds,
            _ => known.as_ref().map(|x| x.seconds),
        };
        // The first of these that has the room to be read in full.
        let words = match &thing {
            _ if gone => vec!["Not there any more".to_string(), "Gone".into()],
            // Music is written on this machine when it is first wanted, which takes a moment.
            _ if busy && library::music_spec(&key).is_some() => vec!["Composing".into()],
            Thing::Sound(a) => match known.as_ref().and_then(|x| x.bpm).or_else(|| library::music_spec(&key).and_then(|m| m.bpm)) {
                Some(b) => vec![format!("{}, {b:.0} a minute", a.category), a.category.clone()],
                // "Whoosh, fast" says that it is a whoosh.
                None if a.name.to_lowercase().starts_with(a.category.to_lowercase().trim_end_matches("es").trim_end_matches('s')) => vec![],
                None => vec![a.category.clone()],
            },
            _ => vec![thing.words()],
        };
        let long = seconds.map(|x| if x < 10. { format!("{x:.1} s") } else { length_name(x) });
        // A recipe has no mark: they are all of one kind.
        let marked = !matches!(thing, Thing::Recipe(_));
        let across = if heard { if wide < 300. { 58. } else { 86. } } else { f32::from(s.icon_sm) };
        let taken = if marked { across + 12. } else { 0. } + long.as_ref().map_or(0., |l| 12. + crate::draw::wide(l.clone(), &s.label.number(), window));
        let on = self.liked.contains(&key);
        let room = wide - taken - crate::draw::wide(thing.name(), &s.body, window) - if on { 44. } else { 10. };
        let words = words.into_iter().find(|w| crate::draw::wide(w.clone(), &s.body, window) <= room);
        let mark = if heard {
            self.wave(&thing, known.clone(), at, across, cx)
        } else {
            let sign = match &thing {
                Thing::File(p) if file_kind(p) == "Picture" => "photo",
                _ => "movie",
            };
            icon(sign, f32::from(s.icon_sm), if chosen { t.text } else { t.dim }).into_any_element()
        };
        let used = self.used.1.contains(&key);
        let el = s
            .body
            .on(h())
            .id("row")
            .group("list-row")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-8.))
            .right(px(-8.))
            .px(px(8.))
            .gap(px(12.))
            .rounded(R_BTN)
            .text_color(t.text)
            .when(chosen, |d| d.bg(t.raise))
            .hover(|s| s.bg(if chosen { t.hover } else { t.raise }))
            // A dot for what is in the film.
            .when(used, |d| d.child(div().absolute().left(px(1.)).top(px(0.)).bottom(px(0.)).flex().items_center().child(div().size(px(4.)).rounded_full().bg(t.dim))))
            .children(marked.then_some(mark))
            .child(
                h().flex_1()
                    .min_w_0()
                    .gap(px(10.))
                    .relative()
                    .child(div().flex_initial().min_w_0().truncate().child(thing.name()))
                    .children(words.map(|w| div().flex_none().text_color(t.dim).child(w)))
                    .child({
                        let star = div().child(self.star(&key, if chosen { t.hover } else { t.raise }, cx));
                        // It takes no room until it is needed.
                        if on { star.flex_none().ml_auto().mr(px(-6.)) } else { star.absolute().right(px(-6.)) }
                    }),
            )
            .children(long.map(|l| s.label.number().on(div()).flex_none().text_color(t.dim).child(l)));
        self.touch(el, c, i, &thing, known.as_deref(), cx)
    }

    fn card(&mut self, c: usize, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let thing = self.columns[c].things[i].clone();
        let Thing::Made(e) = &thing else { return div().into_any_element() };
        let shape = cards::shape(&app(cx).read(cx).project);
        let step = self.over.as_ref().filter(|o| o.0 == e.id).map(|o| o.1);
        let values = self.values_of(&e.id);
        let playing = trial::at(&crate::effects::key(e), cx);
        let picture = cards::picture(e, &values, shape, step, cx).children(playing.map(|p| bar(p, cx)));
        let el = card("card", picture, e.name.clone()).ratio(shape.0 as f32 / shape.1 as f32).two_lines().chosen(self.on.as_ref() == Some(&e.id));
        let el = match e.seconds {
            Some(s) => el.fact(length_name(s)),
            None => el,
        };
        let key = e.id.clone();
        let el = div().id("box").relative().size_full().child(el).on_hover(cx.listener(move |l, on: &bool, _, cx| l.rest(*on, &key, cx)));
        self.touch(el, c, i, &thing, None, cx)
    }

    /// What every thing answers to: a click, two of them, the right button, a drag.
    fn touch(&self, el: gpui::Stateful<gpui::Div>, c: usize, i: usize, thing: &Thing, known: Option<&Heard>, cx: &mut Context<Self>) -> AnyElement {
        let (add, right) = (thing.clone(), thing.clone());
        let label = SharedString::from(thing.name());
        let sign = match thing.part() {
            Part::Music | Part::Sounds => "waveform",
            Part::Titles => "typography",
            Part::Templates => "template",
            Part::Recipes => "book",
            Part::Own => "photo-video",
        };
        let el = el.on_click(cx.listener(move |l, ev: &ClickEvent, window, cx| {
            if !presses(ev) {
                return;
            }
            window.focus(&l.desk.focus, cx);
            l.in_column = c;
            l.choose(i, false, window, cx);
            if ev.click_count() == 2 {
                l.put(&add, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |l, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                l.in_column = c;
                l.choose(i, false, window, cx);
                l.menu(&right, ev.position, window, cx);
            }),
        );
        // A recipe makes a film of its own and has no place in this one.
        if thing.part() == Part::Recipes {
            return el.into_any_element();
        }
        el.on_drag(dragged(thing, known, cx), move |_, at, _, cx| cx.new(|_| DragGhost { label: label.clone(), icon: sign, count: 1, at }))
        .into_any_element()
    }
}

/// What is carried while a thing is dragged. It lands with the words that were typed for it.
fn dragged(thing: &Thing, known: Option<&Heard>, cx: &App) -> Dragged {
    let Thing::Made(e) = thing else {
        let key = thing.key();
        let role = place::role_of(&key);
        let seconds = match thing {
            Thing::Sound(a) => a.seconds,
            _ => known.map(|x| x.seconds),
        };
        let role = (thing.part() != Part::Own).then_some(role);
        return Dragged::Other { id: key, on_clip: false, seconds: seconds.unwrap_or(4.), run: Land(land), name: thing.name(), role, plan: None };
    };
    match apply::dragged(e, cx) {
        Dragged::Other { id, on_clip, seconds, name, role, plan, .. } => Dragged::Other { id, on_clip, seconds, run: Land(land), name, role, plan },
        other => other,
    }
}

fn land(key: &str, _: Option<Id>, at: i64, cx: &mut App) {
    let (values, alone) = current(cx).map(|l| (l.read(cx).values_of(key), l.read(cx).alone)).unwrap_or_default();
    match library::asset(key).map(|a| a.kind) {
        Some(library::Kind::Template) => place::add_template(key, at, values, alone, cx),
        Some(library::Kind::Title) => place::add_title(key, at, &values, cx),
        Some(_) => place::add_sound(key, at, cx),
        None => place::add_file(std::path::Path::new(key), at, cx),
    }
}

/// How wide each column is. Cards want a little more than rows.
fn widths(parts: &[Part], room: f32) -> Vec<f32> {
    let share = |p: &Part| if p.rows() { 1. } else { 1.2 };
    let all: f32 = parts.iter().map(share).sum();
    let free = room - APART * parts.len().saturating_sub(1) as f32;
    parts.iter().map(|p| (free * share(p) / all).floor().max(LEAST)).collect()
}

/// The wave, light where it was heard already.
fn paint_wave(wave: &[[f32; 2]], b: Bounds<Pixels>, at: Option<f32>, t: &Theme, window: &mut Window) {
    let (width, tall) = (f32::from(b.size.width), f32::from(b.size.height));
    let n = (width / 3.).floor().max(1.) as usize;
    for i in 0..n {
        let from = i * wave.len() / n;
        let to = ((i + 1) * wave.len() / n).max(from + 1).min(wave.len());
        let v = wave[from.min(to)..to].iter().fold(0f32, |m, v| m.max(-v[0]).max(v[1]));
        let high = (v.sqrt() * tall).max(1.);
        let ink = if at.is_some_and(|a| i as f32 / n as f32 <= a) { t.hand } else { t.wave[0] };
        window.paint_quad(fill(Bounds::new(point(b.left() + px(i as f32 * 3.), b.top() + px((tall - high) / 2.)), size(px(2.), px(high))), ink));
    }
}

impl Shelf for Library {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        static NONE: Flow = Flow { spots: vec![], tall: 0. };
        self.columns.get(self.in_column).map_or(&NONE, |c| &c.flow)
    }

    fn stands(&self, _: usize) -> bool {
        true
    }

    fn name(&self, i: usize) -> String {
        self.columns.get(self.in_column).and_then(|c| c.things.get(i)).map(Thing::name).unwrap_or_default()
    }

    fn at(&self, _: &App) -> Option<usize> {
        let key = self.on.as_ref()?;
        self.columns.get(self.in_column)?.things.iter().position(|t| t.key() == *key)
    }

    fn choose(&mut self, i: usize, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.columns.get(self.in_column).and_then(|c| c.things.get(i)) else { return };
        let (key, heard) = (t.key(), t.part().heard());
        let entry = if let Thing::Made(e) = t { crate::effects::key(e) } else { String::new() };
        let moved = self.on.as_ref() != Some(&key);
        self.on = Some(key.clone());
        trial::moved_to(&entry, cx);
        if moved && ears(cx).read(cx).on().is_some() {
            // Whoever goes through sounds with one playing hears each of them.
            if heard { self.listen(&key, 0., cx) } else { ears(cx).update(cx, |e, cx| e.stop(cx)) }
        }
        cx.notify();
    }

    fn add(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = self.chosen().cloned() {
            self.put(&t, cx);
        }
    }

    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.chosen().cloned() {
            Some(Thing::Made(e)) => {
                let values = self.values_of(&e.id);
                window.defer(cx, move |window, cx| try_entry(&e, values, window, cx));
            }
            Some(t) if t.part().heard() => {
                let key = t.key();
                if ears(cx).read(cx).on() == Some(&key) { ears(cx).update(cx, |e, cx| e.stop(cx)) } else { self.listen(&key, 0., cx) }
            }
            Some(Thing::Recipe(_)) => advise("Make a film to see it", cx),
            Some(_) => advise("Add it to the film to see it", cx),
            None => {}
        }
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        self.changed(cx);
    }

    fn aside(&mut self, dx: isize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(to) = self.in_column.checked_add_signed(dx).filter(|c| *c < self.columns.len()) else { return true };
        // The thing beside the chosen one, as it stands on the screen.
        let y = self.at(cx).and_then(|i| self.flow().spots.get(i).copied()).map_or(0., |s| s.y) + f32::from(self.columns[self.in_column].scroller.handle.offset().y);
        self.in_column = to;
        let c = &self.columns[to];
        let y = y - f32::from(c.scroller.handle.offset().y);
        let near = |s: &shelf::Spot| ((s.y - y).abs() * 100. + if dx > 0 { s.x } else { -s.x / 100. }) as i64;
        if let Some(i) = (0..c.flow.spots.len()).min_by_key(|i| near(&c.flow.spots[*i])) {
            self.show_at(i, window, cx);
        }
        true
    }

    fn scroller(&mut self) -> Scroller {
        self.columns.get(self.in_column).map(|c| c.scroller.clone()).unwrap_or_default()
    }

    fn takes(&mut self, command: &'static str, _: &mut Window, cx: &mut Context<Self>) -> bool {
        match (command, self.chosen().cloned()) {
            ("edit.delete", Some(Thing::File(p))) => {
                self.drop_own(&p, cx);
                true
            }
            _ => false,
        }
    }
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        self.prepare(cx);
        cards::ground(cx).update(cx, |g, cx| g.want(cx));
        let said = self.chosen().map(|t| (t.name().into(), side::line(t).into()));
        let said = said.or_else(|| Some(("Library".into(), "Nothing is chosen".into())));
        if registry::chosen(TOOL, cx) != said {
            cx.defer(move |cx| {
                registry::set_chosen(TOOL, said, cx);
                app(cx).update(cx, |_, cx| cx.notify());
            });
        }
        let width = self.desk.width.clone();
        let sizer = canvas(
            move |b, window, _| {
                let now = f32::from(b.size.width);
                if (width.replace(now) - now).abs() > 0.5 {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        );
        let mut parts: Vec<AnyElement> = vec![];
        for c in 0..self.columns.len() {
            let rows = self.columns[c].part.rows();
            let seen = shelf::seen(&self.columns[c].flow, &self.columns[c].scroller, window);
            let made: Vec<(usize, AnyElement)> = seen.map(|i| (i, div().relative().size_full().child(if rows { self.sound(c, i, window, cx) } else { self.card(c, i, cx) }).into_any_element())).collect();
            let col = &self.columns[c];
            let id = col.part.name();
            let made = made.into_iter().map(|(i, el)| (i, div().id(gpui::ElementId::from((id, i))).size_full().child(el).into_any_element())).collect();
            let list = shelf::shelf_on(t.bg, id, &col.flow, &col.scroller, &col.width, made);
            if c > 0 {
                parts.push(div().flex_none().w(px(1.)).mx(px((APART - 1.) / 2.)).h_full().bg(t.line).into_any_element());
            }
            parts.push(
                v().flex_none()
                    .w(px(col.width.get()))
                    .h_full()
                    .child(
                        s.label
                            .on(h())
                            .flex_none()
                            .h(s.h_row)
                            .text_color(t.dim)
                            .child(div().flex_1().child(id))
                            .child(s.label.number().on(div()).text_color(t.dim).child(col.head.clone())),
                    )
                    .child(div().flex_1().min_h_0().child(list))
                    .into_any_element(),
            );
        }
        let body: AnyElement = if self.columns.is_empty() {
            let me = cx.entity();
            let words = self.want.words.clone();
            if !words.is_empty() {
                placeholder(format!("Nothing is called \u{201c}{words}\u{201d}."), None, cx).into_any_element()
            } else if self.want.mine && self.own.is_empty() {
                let add = button("add", "Add files").on_click(move |_, window, cx| me.update(cx, |l, cx| l.add_files(window, cx)));
                placeholder("Keep logos, openings and sounds here, and use them in every film.", Some(add.into_any_element()), cx).into_any_element()
            } else if self.want.liked {
                placeholder("Press the star of a thing to find it here.", None, cx).into_any_element()
            } else {
                placeholder("Nothing of this kind is here.", None, cx).into_any_element()
            }
        } else {
            h().id("columns").size_full().px(px(8.)).items_stretch().overflow_x_scroll().track_scroll(&self.sideways).children(parts).into_any_element()
        };
        shelf::keyed(self, cx)
            .size_full()
            // A row that is chosen reaches a little out of its column.
            .px(s.margin - px(8.))
            .pt(px(4.))
            .on_drop(cx.listener(|l, p: &ExternalPaths, _, cx| {
                let new: Vec<PathBuf> = p.paths().iter().filter(|p| !l.own.contains(p)).cloned().collect();
                if !new.is_empty() {
                    l.want = Want { mine: true, ..Default::default() };
                    l.take_files(new, cx);
                }
            }))
            .child(div().relative().size_full().child(sizer.absolute().top_0().bottom_0().left(px(8.)).right(px(8.))).child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fill_the_room_and_never_get_too_narrow() {
        let four = [Part::Music, Part::Sounds, Part::Titles, Part::Templates];
        let w = widths(&four, 1640.);
        assert!((w.iter().sum::<f32>() + 3. * APART - 1640.).abs() < 4., "{w:?}");
        assert!(w[2] > w[0]);
        assert!(widths(&four, 600.).iter().all(|w| *w == LEAST));
        assert_eq!(widths(&[Part::Titles], 1640.), [1640.]);
    }
}
