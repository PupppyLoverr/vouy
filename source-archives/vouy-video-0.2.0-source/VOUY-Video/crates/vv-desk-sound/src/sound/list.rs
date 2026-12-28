//! The list Sound: the music and the sounds of this film, then what makes new ones. A word in the search field looks
//! through the sounds of the library as well. What needs settings opens as a page in the same place.

use std::sync::Arc;

use gpui::{AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, Global, IntoElement, MouseButton, MouseDownEvent, Point, Pixels, Render, SharedString, Window, canvas, div, prelude::*, px};
use vv_core::model::{Content, MediaItem, Project, TrackKind, TrackRole};
use vv_core::{Id, Sequence};
use vv_engine::audio::synth::SoundRecipe;

use super::audition::{Hearing, audition, hearing, read_file};
use super::{effects, mix, music, place, read, record, speech};
use crate::commands;
use crate::names::length_name;
use crate::registry::{ListDef, Registry};
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::{Dragged, app, transport};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::tool::waves;
use crate::waves::WaveStore;
use crate::ui::{DragGhost, Item, Place, Tone, command_item, h, heading, icon_button, item, key_cap, command_key, list_row, nth, open_menu, toast, v};

const SOUND: &str = "sound";

pub fn register(r: &mut Registry) {
    r.list(ListDef { id: SOUND, name: "Sound", icon: "waveform", key: "list.sound", make: |w, cx| cx.new(|cx| Sounds::new(w, cx)).into() });
}

/// What opens in place of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Speech,
    Mix,
    Music,
    Effects,
    Record,
    Read,
}

impl Page {
    const ALL: [Page; 6] = [Page::Speech, Page::Mix, Page::Music, Page::Effects, Page::Record, Page::Read];

    fn name(self) -> &'static str {
        match self {
            Page::Speech => "Pauses and fillers",
            Page::Mix => "Several sounds",
            Page::Music => "Make music",
            Page::Effects => "Make a sound",
            Page::Record => "Record a voice",
            Page::Read => "Read text aloud",
        }
    }
}

/// The page that is open, kept so that commands can turn to one.
struct Open(Entity<Option<Page>>);

impl Global for Open {}

fn page(cx: &mut App) -> Entity<Option<Page>> {
    if let Some(p) = cx.try_global::<Open>() {
        return p.0.clone();
    }
    let p = cx.new(|_| None);
    cx.set_global(Open(p.clone()));
    p
}

pub fn go(to: Page, cx: &mut App) {
    turn(Some(to), cx);
    app(cx).update(cx, |s, cx| s.show_list(SOUND, cx));
}

fn turn(to: Option<Page>, cx: &mut App) {
    let p = page(cx);
    p.update(cx, |p, cx| {
        *p = to;
        cx.notify();
    });
}

/// The files that are heard on the sound tracks of the film, in the order of the film: music, and other sounds.
fn heard(q: &Sequence, p: &Project) -> [Vec<Arc<MediaItem>>; 2] {
    let mut out: [Vec<(i64, Arc<MediaItem>)>; 2] = Default::default();
    let mut seen = std::collections::HashSet::new();
    for t in q.tracks_of(TrackKind::Audio) {
        let i = match t.group() {
            TrackRole::Music => 0,
            TrackRole::Sound => 1,
            _ => continue,
        };
        for c in &t.clips {
            if let Content::Media { media } = c.content
                && seen.insert(media)
                && let Some(m) = p.media(media)
            {
                out[i].push((c.start, m.clone()));
            }
        }
    }
    out.map(|mut l| {
        l.sort_by_key(|x| x.0);
        l.into_iter().map(|x| x.1).collect()
    })
}

#[derive(Clone)]
enum Row {
    Head(&'static str),
    File(Arc<MediaItem>),
    /// A sound of the library that a word found.
    Made(&'static SoundRecipe),
    Say(SharedString),
    /// A line between the sounds and what makes new ones.
    Rule,
    Do(&'static str, &'static str),
}

/// What the list shows for a word.
fn rows(film: &[Vec<Arc<MediaItem>>; 2], words: &str) -> Vec<Row> {
    let all: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let fits = |m: &Arc<MediaItem>| {
        let name = m.name.to_lowercase();
        all.iter().all(|w| name.contains(w.as_str()))
    };
    let mut out = vec![];
    for (name, list) in ["Music in this film", "Sounds"].into_iter().zip(film) {
        let list: Vec<Row> = list.iter().filter(|m| fits(m)).map(|m| Row::File(m.clone())).collect();
        if !list.is_empty() {
            out.push(Row::Head(name));
            out.extend(list);
        }
    }
    if words.is_empty() {
        if out.is_empty() {
            out.push(Row::Say("The film has no music and no sounds yet.".into()));
        }
    } else {
        let found = effects::search(words, None);
        if !found.is_empty() {
            out.push(Row::Head("In the library"));
            out.extend(found.into_iter().map(Row::Made));
        }
        if out.is_empty() {
            out.push(Row::Say(format!("Nothing is called \u{201c}{words}\u{201d}.").into()));
        }
    }
    out.push(Row::Rule);
    out.push(Row::Do("sound.record", "Record a voice"));
    out.push(Row::Do("sound.read", "Read text aloud"));
    out.push(Row::Do("sound.music", "Make music"));
    out.push(Row::Do("sound.effects", "Make a sound"));
    out.push(Row::Do("library.sounds", "The whole library"));
    out
}

pub struct Sounds {
    desk: Desk,
    page: Entity<Option<Page>>,
    /// Made when they are opened first, and kept with what was typed there.
    pages: [Option<AnyView>; 6],
    film: [Vec<Arc<MediaItem>>; 2],
    rows: Vec<Row>,
    flow: Flow,
    /// The words, the sequence and the width the rows were made for.
    made: Option<(String, Arc<Sequence>, f32, bool)>,
    waves: WaveStore,
    at: Option<usize>,
    /// Where the keys go while a page is open.
    place: FocusHandle,
    shown: Option<Page>,
}

impl Sounds {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = page(cx);
        cx.observe(&page, |_, _, cx| cx.notify()).detach();
        let state = app(cx);
        cx.observe(&state, |l: &mut Self, s, cx| {
            if l.made.as_ref().is_none_or(|m| !Arc::ptr_eq(&m.1, s.read(cx).sequence())) {
                cx.notify();
            }
        })
        .detach();
        let a = audition(cx);
        cx.observe(&a, |_, _, cx| cx.notify()).detach();
        Self {
            desk: Desk::new(Some(SOUND), "Search sound", window, cx),
            page,
            pages: Default::default(),
            film: Default::default(),
            rows: vec![],
            flow: Flow::default(),
            made: None,
            waves: WaveStore::default(),
            at: None,
            place: cx.focus_handle(),
            shown: None,
        }
    }

    fn prepare(&mut self, cx: &mut App) {
        let words = self.desk.words(cx);
        let z = *Sizes::get(cx);
        let state = app(cx);
        let s = state.read(cx);
        let key = (words, s.sequence().clone(), self.desk.width.get(), z.small);
        if self.made.as_ref().is_some_and(|m| m.0 == key.0 && Arc::ptr_eq(&m.1, &key.1) && (m.2, m.3) == (key.2, key.3)) {
            return;
        }
        let film = heard(s.sequence(), &s.project);
        if self.made.as_ref().is_some_and(|m| m.0 != key.0) {
            self.at = None;
        }
        self.film = film;
        self.rows = rows(&self.film, &key.0);
        self.at = self.at.filter(|i| *i < self.rows.len());
        let f = |p: Pixels| f32::from(p);
        let m = Measures { width: key.2, columns: 1, gap: 0., under: 0., card: 0., head: f(z.h_row), air: f(z.gap_rows) };
        let wide = f(z.h_row) + if z.small { 2. } else { 4. };
        self.flow = Flow::new(
            self.rows.iter().map(|r| match r {
                Row::Head(_) => Take::Head,
                Row::File(_) | Row::Made(_) => Take::Row(wide),
                Row::Say(_) => Take::Line(f(z.h_row)),
                Row::Rule => Take::Line(17.),
                Row::Do(..) => Take::Row(f(z.h_row)),
            }),
            &m,
        );
        self.made = Some(key);
    }

    fn hear(&mut self, i: usize, cx: &mut Context<Self>) {
        let a = audition(cx);
        match self.rows.get(i) {
            Some(Row::File(m)) => {
                let path = m.path.clone();
                a.update(cx, |a, cx| a.toggle(m.path.clone(), 0., move || read_file(std::path::Path::new(&path)), cx));
            }
            Some(Row::Made(r)) => effects::hear(r, r.seconds, 0., cx),
            _ => {}
        }
    }

    fn put(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(i).cloned() {
            Some(Row::File(m)) => {
                let at = transport(cx).read(cx).frame;
                let role = if heard_as_music(&self.film, m.id) { TrackRole::Music } else { TrackRole::Sound };
                app(cx).update(cx, |s, cx| _ = place::add_sound(s, "Add a sound", m.as_ref().clone(), role, at, 0., 0., cx));
            }
            Some(Row::Made(r)) => effects::put(r, r.seconds, -6., true, cx),
            Some(Row::Do(command, _)) => commands::run(command, window, cx),
            _ => {}
        }
    }

    fn menu(&mut self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.at = Some(i);
        let Some(row) = self.rows.get(i).cloned() else { return };
        let (add, hear) = (cx.entity(), cx.entity());
        let mut items: Vec<Item> = vec![
            item("Add at the playhead", move |window, cx| add.update(cx, |l, cx| l.put(i, window, cx))).note("Enter").into(),
            item("Hear it", move |_, cx| hear.update(cx, |l, cx| l.hear(i, cx))).note("Space").into(),
        ];
        if let Row::File(m) = &row {
            let media = m.id;
            items.push(item("Select its clips", move |_, cx| select_clips(media, cx)).into());
            items.push(Item::Line);
            items.extend(["sound.beats", "sound.cut_to_beat", "sound.line_up", "sound.match"].map(|c| command_item(c, cx)));
        }
        open_menu(Place::At(at), items, window, cx);
        cx.notify();
    }

    fn line(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let chosen = self.at == Some(i);
        let me = cx.entity();
        let (name, long, key, color) = match &self.rows[i] {
            Row::Head(name) => return heading(*name, cx).into_any_element(),
            Row::Say(text) => return z.body.on(h()).h_full().text_color(t.dim).child(text.clone()).into_any_element(),
            Row::Rule => return div().pt(px(8.)).child(div().h(px(1.)).bg(t.line)).into_any_element(),
            Row::Do(id, name) => {
                let id = *id;
                let row = list_row(id, *name).chosen(chosen).off(commands::why(id, cx)).on_click(move |_, window, cx| {
                    me.update(cx, |l, _| l.at = Some(i));
                    commands::run(id, window, cx);
                });
                return match command_key(id, cx) {
                    Some(k) => row.trailing(key_cap(k, cx)).into_any_element(),
                    None => row.into_any_element(),
                };
            }
            Row::File(m) => {
                let music = heard_as_music(&self.film, m.id);
                let role = if music { TrackRole::Music } else { TrackRole::Sound };
                (SharedString::from(plain_name(&m.name)), m.info.duration, m.path.clone(), t.wave_of(role))
            }
            Row::Made(r) => (r.name.into(), r.seconds, effects::key_of(r, r.seconds), t.wave_of(TrackRole::Sound)),
        };
        let heard = hearing(&key, cx);
        let media = if let Row::File(m) = &self.rows[i] { Some(m.id) } else { None };
        let carried = if let Row::Made(r) = &self.rows[i] { Some(effects::dragged(r)) } else { media.map(|id| Dragged::Media(vec![id])) };
        let steps = media.and_then(|id| {
            let s = app(cx).read(cx);
            self.waves.steps(&s.session, &s.project, id).cloned()
        });
        let part = if let Hearing::Yes(p) = heard { Some(p) } else { None };
        let tall = if z.small { 18. } else { 20. };
        let picture = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                if let Some(s) = &steps {
                    waves::small(s, b, color, window);
                }
                if let Some(p) = part {
                    window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(b.left() + b.size.width * p, b.top()), gpui::size(px(1.), b.size.height)), t.text));
                }
            },
        )
        .flex_none()
        .w(px(56.))
        .h(px(tall));
        let (menu, hear) = (me.clone(), me.clone());
        let busy = heard != Hearing::No;
        let ty = if chosen { z.body.medium() } else { z.body };
        let row = ty
            .on(h())
            .id(nth("sound", i as u64))
            .size_full()
            .px(px(8.))
            .gap(px(10.))
            .rounded(R_BTN)
            .text_color(t.text)
            .when(chosen, |d| d.bg(t.raise))
            .hover(move |s| s.bg(if chosen { t.hover } else { t.raise }))
            .active(|s| s.bg(t.hover))
            .child(picture)
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .when(busy || chosen, |d| {
                d.child(icon_button(nth("hear", i as u64), if busy { "stop" } else { "play" }).ghost().tip(if busy { "Stop" } else { "Hear it" }).on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    hear.update(cx, |l, cx| l.hear(i, cx))
                }))
            })
            .child(z.label.number().on(div()).flex_none().text_color(if chosen { t.dim } else { t.faint }).child(if long < 1. { super::length(long) } else { length_name(long) }))
            .on_click(move |e, window, cx| {
                me.update(cx, |l, cx| {
                    l.desk.focus.focus(window, cx);
                    l.at = Some(i);
                    if e.click_count() == 2 {
                        l.put(i, window, cx);
                    }
                    cx.notify();
                })
            });
        div()
            .id(nth("sound-of", i as u64))
            .size_full()
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                menu.update(cx, |l, cx| l.menu(i, e.position, window, cx));
                cx.stop_propagation();
            })
            .when_some(carried, |d, what| {
                d.on_drag(what, move |_, at, _, cx| {
                    let label = name.clone();
                    cx.new(|_| DragGhost { label, icon: "waveform", count: 1, at })
                })
            })
            .child(row)
            .into_any_element()
    }
}

/// "rain.wav" as "rain".
fn plain_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((a, b)) if !a.is_empty() && b.len() <= 4 && b.chars().all(|c| c.is_ascii_alphanumeric()) => a.into(),
        _ => name.into(),
    }
}

fn heard_as_music(film: &[Vec<Arc<MediaItem>>; 2], media: Id) -> bool {
    film[0].iter().any(|m| m.id == media)
}

/// Selects every clip of a file and goes to the first of them.
fn select_clips(media: Id, cx: &mut App) {
    let state = app(cx);
    let of: Vec<(i64, Id)> = state.read(cx).sequence().clips().filter(|(t, c)| t.kind == TrackKind::Audio && matches!(c.content, Content::Media { media: m } if m == media)).map(|(_, c)| (c.start, c.id)).collect();
    let Some(first) = of.iter().map(|c| c.0).min() else { return toast(Tone::Info, "No clip uses it.", cx) };
    state.update(cx, |s, cx| s.set_clips(of.iter().map(|c| c.1).collect(), cx));
    transport(cx).update(cx, |t, cx| t.seek(first, cx));
}

impl Shelf for Sounds {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        matches!(self.rows.get(i), Some(Row::File(_) | Row::Made(_) | Row::Do(..)))
    }

    fn name(&self, i: usize) -> String {
        match self.rows.get(i) {
            Some(Row::File(m)) => m.name.clone(),
            Some(Row::Made(r)) => r.name.into(),
            Some(Row::Do(_, name)) => (*name).into(),
            _ => String::new(),
        }
    }

    fn at(&self, _: &App) -> Option<usize> {
        self.at
    }

    fn choose(&mut self, i: usize, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.at = Some(i);
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.at {
            self.put(i, window, cx);
        }
    }

    fn try_it(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.at {
            self.hear(i, cx);
        }
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for Sounds {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = *self.page.read(cx);
        if page != self.shown {
            // Tab walks through the page that was opened, and the arrows through the list after it.
            let to = if page.is_some() { self.place.clone() } else { self.desk.focus.clone() };
            window.defer(cx, move |window, cx| to.focus(window, cx));
            self.shown = page;
        }
        if let Some(on) = page {
            return self.open(on, cx);
        }
        self.desk.drawn(window, cx);
        self.prepare(cx);
        shelf::say_count(SOUND, self.film.iter().map(Vec::len).sum(), cx);
        let scroller = self.desk.scroller.clone();
        let made: Vec<(usize, AnyElement)> = shelf::seen(&self.flow, &scroller, window).map(|i| (i, self.line(i, cx))).collect();
        let body = shelf::shelf("sound-list", &self.flow, &scroller, &self.desk.width.clone(), made, cx);
        // The search reaches the library too, so there is always enough to look for.
        shelf::frame(self, shelf::FEW + 1, body, window, cx).into_any_element()
    }
}

impl Sounds {
    fn open(&mut self, on: Page, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let i = Page::ALL.iter().position(|p| *p == on).unwrap_or(0);
        let view = self.pages[i]
            .get_or_insert_with(|| match on {
                Page::Speech => cx.new(speech::Speech::new).into(),
                Page::Mix => cx.new(mix::Mix::new).into(),
                Page::Music => cx.new(music::MusicPage::new).into(),
                Page::Effects => cx.new(effects::Effects::new).into(),
                Page::Record => cx.new(record::Record::new).into(),
                Page::Read => cx.new(read::Read::new).into(),
            })
            .clone();
        v().id("sound-page")
            .size_full()
            .track_focus(&self.place)
            .on_key_down(|e, _, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    turn(None, cx);
                }
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| app(cx).update(cx, |s, cx| s.set_area(SOUND, cx)))
            .child(
                h().flex_none()
                    .h(z.h_btn)
                    .mb(px(8.))
                    .ml(px(-6.))
                    .gap(px(4.))
                    .child(icon_button("back", "chevron-left").ghost().tip("Back to the sounds").on_click(|_, _, cx| turn(None, cx)))
                    .child(z.body.medium().on(div()).text_color(t.text).child(on.name())),
            )
            .child(div().flex_1().min_h_0().child(view))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Head(n) => format!("[{n}]"),
                Row::File(m) => m.name.clone(),
                Row::Made(r) => r.name.into(),
                Row::Say(t) => t.to_string(),
                Row::Rule => "-".into(),
                Row::Do(_, n) => (*n).into(),
            })
            .collect()
    }

    fn file(name: &str) -> Arc<MediaItem> {
        let info = vv_core::model::MediaInfo::default();
        Arc::new(serde_json::from_value(serde_json::json!({ "id": 1, "name": name, "path": name, "kind": "audio", "info": info })).unwrap())
    }

    #[test]
    fn the_list_holds_the_film_and_what_makes_new_sound() {
        let film = [vec![file("Calm piano")], vec![file("rain.wav"), file("door.wav")]];
        let all = names(&rows(&film, ""));
        assert_eq!(all[..5], ["[Music in this film]", "Calm piano", "[Sounds]", "rain.wav", "door.wav"]);
        for act in ["Record a voice", "Read text aloud", "Make music", "The whole library"] {
            assert!(all.iter().any(|n| n == act), "{act}");
        }
    }

    #[test]
    fn a_word_looks_in_the_film_and_in_the_library() {
        let film = [vec![file("Calm piano")], vec![file("whoosh mine.wav")]];
        let all = names(&rows(&film, "whoosh"));
        assert_eq!(all[..3], ["[Sounds]", "whoosh mine.wav", "[In the library]"]);
        assert!(!all.contains(&"Calm piano".to_string()));
        assert!(names(&rows(&film, "no such thing"))[0].starts_with("Nothing is called"));
        assert_eq!(names(&rows(&Default::default(), ""))[0], "The film has no music and no sounds yet.");
    }

    #[test]
    fn a_name_loses_its_ending_and_nothing_else() {
        assert_eq!(plain_name("rain.wav"), "rain");
        assert_eq!(plain_name("Mr. Jones speaks"), "Mr. Jones speaks");
        assert_eq!(plain_name("take 2"), "take 2");
    }
}
