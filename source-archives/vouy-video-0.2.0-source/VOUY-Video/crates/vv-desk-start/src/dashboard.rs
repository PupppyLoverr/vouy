//! The start page (8.2): a new film from footage or from a request, films opened lately, work that was not saved, samples.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, Context, Div, Entity, ExternalPaths, FocusHandle, Focusable, Global, IntoElement, MouseButton, ObjectFit, Pixels, Point, Render, SharedString,
    WeakEntity, Window, div, img, prelude::*, px,
};
use vv_core::control::Asks;
use vv_core::persist::Recovered;
use vv_engine::NewProject;
use vv_engine::library::recipes::Recipe;

use crate::commands::complain;
use crate::state::{AppEvent, Page, app};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{
    Button, Choose, GRID, GridMove, GridOpen, InputEvent, Item, Place, Shown, TextInput, Tone, Why, button, card, drop_place, field, h, icon, item,
    nth, open_menu, outline, presses, scroll_area, select, spacer, toast, v,
};
use crate::{ai_state, asks, commands, files, new_project, prefs, recipes, samples};

/// Cards beside each other.
const ACROSS: usize = 4;
/// Above so many films a field narrows them.
const MANY: usize = 8;

struct Recent {
    path: PathBuf,
    name: SharedString,
    folder: SharedString,
    time: u64,
    poster: Option<Arc<Path>>,
}

pub struct Dashboard {
    /// What the film should be, in words.
    wish: Entity<TextInput>,
    /// Footage that waits for "Start", because a request is written beside it.
    waiting: Vec<PathBuf>,
    over: bool,
    search: Entity<TextInput>,
    recent: Vec<Recent>,
    leftovers: Vec<Recovered>,
    /// The kinds of film, and whether all of them stand there.
    recipes: Vec<Arc<Recipe>>,
    all_recipes: bool,
    /// The cards take the arrow keys: first the recent films, then the recipes, then the samples.
    cards: FocusHandle,
    at: usize,
}

struct Here(WeakEntity<Dashboard>);

impl Global for Here {}

pub use crate::names::ago;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs()
}

/// Why "Start" is off, if it is.
pub fn start_off(files: usize, words: bool, model: bool) -> Option<&'static str> {
    match (files, words) {
        (0, false) => Some("Add footage or write what the film should be"),
        (_, true) if !model => Some("Connect a model first"),
        _ => None,
    }
}

/// "3 files wait for Start."
fn waits(paths: &[PathBuf]) -> String {
    match paths {
        [one] => format!("{} waits for Start.", crate::state::file_name(one)),
        many => format!("{} files wait for Start.", many.len()),
    }
}

impl Focusable for Dashboard {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.wish.read(cx).focus_handle(cx)
    }
}

impl Dashboard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let wish = cx.new(|cx| TextInput::new("A two-minute film about the harbour, calm, with a voice", cx).multiline().submit_on_enter().rows(5));
        cx.observe(&wish, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&wish, window, |s: &mut Self, _, e: &InputEvent, window, cx| {
            if let InputEvent::Submit(_) = e {
                s.start(window, cx);
            }
        })
        .detach();
        let search = cx.new(|cx| TextInput::new("Search films", cx));
        cx.observe(&search, |s, _, cx| {
            s.at = 0;
            cx.notify();
        })
        .detach();
        cx.subscribe(&app(cx), |s: &mut Self, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Opened | AppEvent::Saved(_)) {
                s.load(cx);
            }
        })
        .detach();
        cx.observe(&app(cx), |s: &mut Self, state, cx| {
            if state.read(cx).page == Page::Start && !s.fresh(cx) {
                s.load(cx);
            }
        })
        .detach();
        cx.set_global(Here(cx.weak_entity()));
        let mut d = Self { wish, waiting: vec![], over: false, search, recent: vec![], leftovers: vec![], recipes: vec![], all_recipes: false, cards: cx.focus_handle().tab_stop(true), at: 0 };
        d.load(cx);
        d
    }

    /// Whether the list still starts with the film that is open.
    fn fresh(&self, cx: &App) -> bool {
        app(cx).read(cx).path.as_ref().is_none_or(|p| self.recent.first().is_some_and(|r| r.path == *p))
    }

    /// Reads the lists from the disk, away from the window.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.read(3, cx);
    }

    /// The picture of a film that was just saved is written a moment later, so the lists are read again a few times.
    fn read(&mut self, again: usize, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        cx.spawn(async move |this, cx| {
            let (recent, leftovers, recipes) = cx
                .background_executor()
                .spawn(async move {
                    let recent = session.recent().into_iter().map(|(path, name, time)| Recent {
                        folder: path.parent().map(|p| p.display().to_string()).unwrap_or_default().into(),
                        poster: session.poster(&path).map(Into::into),
                        name: name.into(),
                        time,
                        path,
                    });
                    (recent.collect::<Vec<_>>(), session.leftovers(), recipes::offered(&session))
                })
                .await;
            let waits = again > 0 && recent.first().is_some_and(|r| r.poster.is_none());
            this.update(cx, |s, cx| {
                s.recent = recent;
                s.leftovers = leftovers;
                s.recipes = recipes;
                cx.notify();
            })
            .ok();
            if waits {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                this.update(cx, |s, cx| s.read(again - 1, cx)).ok();
            }
        })
        .detach();
    }

    fn words(&self, cx: &App) -> String {
        self.wish.read(cx).text().trim().to_string()
    }

    /// Footage came in. Alone it starts the film; beside a request it waits for "Start".
    fn take(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for p in paths {
            if !self.waiting.contains(&p) {
                self.waiting.push(p);
            }
        }
        if self.words(cx).is_empty() {
            self.start(window, cx);
        }
        cx.notify();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.words(cx);
        let model = asks::assistant::connected(cx);
        if let Some(why) = start_off(self.waiting.len(), !words.is_empty(), model) {
            return toast(Tone::Info, format!("{why}."), cx);
        }
        let (files, me, handle) = (std::mem::take(&mut self.waiting), cx.weak_entity(), window.window_handle());
        // The words leave the page only once they arrived.
        let ask = move |cx: &mut App| {
            if words.is_empty() {
                return;
            }
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, cx| {
                        let done = Rc::new(move |cx: &mut App| _ = me.update(cx, |s, cx| s.wish.update(cx, |i, cx| i.clear(cx))));
                        if !asks::control::hand_film(words.clone(), done.clone(), window, cx) && asks::assistant::send(words, false, window, cx) {
                            done(cx);
                        }
                    })
                    .ok();
            });
        };
        begin(files, new_project::plain(), ask, cx);
    }

    fn recover(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        app(cx).update(cx, |s, cx| {
            s.run(
                move |s| s.recover(&file),
                |s, r, cx| match r {
                    Ok(()) => {
                        s.set_page(Page::Editor, cx);
                        toast(Tone::Good, "Your work is back. Save it to keep it.", cx);
                    }
                    Err(e) => complain(e.to_string(), cx),
                },
                cx,
            )
        });
        self.load(cx);
    }

    /// The indices of the recent films that fit the search.
    fn shown(&self, cx: &App) -> Vec<usize> {
        let q = self.search.read(cx).text().trim().to_lowercase();
        let fits = |r: &Recent| q.is_empty() || r.name.to_lowercase().contains(&q) || r.folder.to_lowercase().contains(&q);
        (0..self.recent.len()).filter(|i| fits(&self.recent[*i])).collect()
    }

    /// How many recipes stand there.
    fn kinds(&self) -> usize {
        if self.all_recipes { self.recipes.len() } else { recipes::few(&self.recipes) }
    }

    fn open_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (shown, kinds) = (self.shown(cx), self.kinds());
        match self.at.checked_sub(shown.len()) {
            None => files::open_path(&self.recent[shown[self.at]].path.clone(), window, cx),
            Some(i) if i < kinds => asks::recipes::open(self.recipes[i].id.clone(), window, cx),
            Some(i) => samples::open(i - kinds, cx),
        }
    }

    /// A kind of film: its name and one sentence. There is no picture of it before it is made. The words begin at the
    /// edge of the column, and the surface under the pointer reaches out of it.
    fn kind(&self, i: usize, lit: Shown, window: &Window, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let r = &self.recipes[i];
        let id = r.id.clone();
        v().id(nth("recipe", i as u64))
            .role(gpui::Role::ListItem)
            .aria_label(format!("{}, {}", r.name, r.about))
            .relative()
            .mx(px(-8.))
            .h(px(68.))
            .p(px(8.))
            .gap(px(2.))
            .rounded(R_BTN)
            .hover(|s| s.bg(t.raise))
            .active(|s| s.bg(t.hover))
            .when(lit == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .child(z.body.medium().on(div()).min_w_0().truncate().child(r.name.clone()))
            .child(z.label.on(div()).text_color(t.dim).line_clamp(2).text_ellipsis().child(r.about.clone()))
            .on_click(move |e, window, cx| {
                if presses(e) {
                    asks::recipes::open(id.clone(), window, cx)
                }
            })
            .into_any_element()
    }

    /// The menu of a recent film, at the pointer.
    fn menu(&self, i: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.recent.get(i) else { return };
        let (open, show, gone, me) = (r.path.clone(), r.path.clone(), r.path.clone(), cx.entity());
        let items = vec![
            item("Open", move |window, cx| files::open_path(&open, window, cx)).into(),
            item("Show the file", move |_, cx| cx.reveal_path(&show)).into(),
            Item::Line,
            item("Take from this list", move |_, cx| {
                app(cx).read(cx).session.forget_recent(&gone);
                me.update(cx, |s, cx| s.load(cx));
            })
            .into(),
        ];
        open_menu(Place::At(at), items, window, cx);
    }

    fn left_box(&self, cx: &mut Context<Self>) -> Div {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let place = drop_place("", self.over, cx).flex_col().size_full().gap(px(4.));
        if self.waiting.is_empty() {
            return place
                .child(z.title.on(div()).text_color(t.text).child("Drop footage here"))
                .child(div().child("Video, pictures, sound, or a folder"))
                .child(div().mt(px(12.)).child(act("file.import", cx)));
        }
        place
            .child(z.title.on(div()).text_color(t.text).child(waits(&self.waiting)))
            .child(div().child("Your request goes along with it"))
            .child(h().mt(px(12.)).gap(px(8.)).child(act("file.import", cx)).child(button("empty", "Take out").ghost().on_click(cx.listener(|s, _, _, cx| {
                s.waiting.clear();
                cx.notify();
            }))))
    }

    /// Who asks how often, or the way to a model while there is none.
    fn who_asks(&self, model: bool, cx: &mut Context<Self>) -> Div {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        if !model {
            return h()
                .gap(px(8.))
                .child(z.label.on(div()).text_color(t.dim).child("No model is connected"))
                .child(button("connect", "Connect a model").on_click(|_, window, cx| commands::run("connections.model", window, cx)));
        }
        let now = app(cx).read(cx).session.control_defaults().asks;
        let all = [Asks::EveryStage, Asks::StartAndEnd, Asks::Never];
        let choices = ai_state::Asks::ALL.iter().map(|a| Choose::from(a.words().to_string())).collect();
        h().gap(px(8.)).child(z.label.on(div()).text_color(t.dim).child(format!("{} asks", ai_state::built_in_first(cx)))).child(select(
            "asks",
            choices,
            all.iter().position(|a| *a == now),
            move |i, _, cx| {
                let session = app(cx).read(cx).session.clone();
                let mut d = session.control_defaults();
                d.asks = all[i];
                session.set_control_defaults(d);
                // The page Control of the settings keeps them under this name.
                prefs::set(cx, |p| p.remember("control.defaults", d));
                cx.refresh_windows();
            },
        ))
    }

    /// Unsaved films. `copies` have a row already.
    fn unsaved(&self, copies: &[PathBuf], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let mut newest: Vec<_> = self.leftovers.iter().filter(|r| !copies.contains(&r.file)).collect();
        newest.sort_by_key(|r| std::cmp::Reverse(r.modified));
        let lines = newest.into_iter().enumerate().map(|(i, r)| {
            let time = r.modified.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let (file, gone) = (r.file.clone(), r.file.clone());
            z.body
                .on(h())
                // "Discard" ends at the edge of the column, not its button.
                .mr(px(-12.))
                .gap(px(8.))
                .child(div().min_w_0().truncate().child(format!("{} was not saved.", r.project_name)))
                .child(div().flex_none().text_color(t.dim).child(ago(time, now())))
                .child(spacer())
                .child(button(nth("recover", i as u64), "Open it").on_click(cx.listener(move |s, _, _, cx| s.recover(file.clone(), cx))))
                .child(button(nth("discard", i as u64), "Discard").ghost().on_click(cx.listener(move |s, _, _, cx| {
                    app(cx).read(cx).session.discard(&gone);
                    s.leftovers.retain(|l| l.file != gone);
                    cx.notify();
                })))
                .into_any_element()
        });
        lines.collect()
    }

    /// Cards in columns of the same width, with so much air between the lines.
    fn grid(cards: Vec<AnyElement>, between: f32) -> Div {
        let mut cards = cards.into_iter();
        let mut out = v().gap(px(between));
        loop {
            let line: Vec<_> = cards.by_ref().take(ACROSS).collect();
            if line.is_empty() {
                return out;
            }
            let rest = ACROSS - line.len();
            out = out.child(h().items_start().gap(px(16.)).children(line.into_iter().map(|c| div().flex_1().min_w_0().child(c))).children((0..rest).map(|_| div().flex_1())));
        }
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let model = asks::assistant::connected(cx);
        let shown = self.shown(cx);
        let films = shown.len();
        let kinds = self.kinds();
        let count = films + kinds + samples::ALL.len();
        self.at = self.at.min(count.saturating_sub(1));
        let lit = |i: usize| if self.cards.is_focused(window) && self.at == i { Shown::Focus } else { Shown::Rest };
        let recent: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(n, i)| {
                let (r, i) = (&self.recent[*i], *i);
                let picture = match &r.poster {
                    Some(p) => img(p.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                    None => h().size_full().justify_center().child(icon("movie", 24., t.faint)).into_any_element(),
                };
                let path = r.path.clone();
                div()
                    .on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &gpui::MouseDownEvent, window, cx| s.menu(i, e.position, window, cx)))
                    .child(card(nth("recent", i as u64), picture, r.name.clone()).fact(ago(r.time, now())).shown(lit(n)).on_click(move |_, window, cx| files::open_path(&path, window, cx)))
                    .into_any_element()
            })
            .collect();
        let given: Vec<_> = samples::ALL
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let picture = img(s.poster()).size_full().object_fit(ObjectFit::Cover);
                card(nth("sample", i as u64), picture, s.name).fact(s.note).shown(lit(films + kinds + i)).on_click(move |_, _, cx| samples::open(i, cx)).into_any_element()
            })
            .collect();
        let kind: Vec<_> = (0..kinds).map(|i| self.kind(i, lit(films + i), window, cx)).collect();
        let off: Why = start_off(self.waiting.len(), !self.words(cx).is_empty(), model).map(Into::into);
        let title = |text: &'static str| z.title.on(div()).child(text);
        let boxes = h()
            .items_start()
            .gap(z.gap_start)
            .child(div().flex_1().min_w_0().h(z.h_start_box).child(self.left_box(cx)))
            .child(
                v().flex_1()
                    .min_w_0()
                    .h(z.h_start_box)
                    .gap(px(8.))
                    .child(z.body.medium().on(div()).h(px(20.)).child("Or say what the film should be"))
                    .child(div().flex_1().min_h_0().child(field(&self.wish).high(z.h_start_box - z.h_btn - px(36.))))
                    .child(
                        h().h(z.h_btn).child(self.who_asks(model, cx)).child(spacer()).child(
                            button("start", "Start").primary().key("Enter").off(off).on_click(cx.listener(|s, _, window, cx| s.start(window, cx))),
                        ),
                    ),
            );
        let (mut unsaved, copies) = asks::control::offers(cx);
        unsaved.extend(self.unsaved(&copies, cx));
        let grid = v().w_full()
            .key_context(GRID)
            .track_focus(&self.cards)
            .on_action(cx.listener(move |s, m: &GridMove, _, cx| {
                if let Some(to) = step(&[films, kinds, samples::ALL.len()], s.at, m.0, m.1) {
                    s.at = to;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|s, _: &GridOpen, window, cx| s.open_at(window, cx)))
            .child(div().mt(px(12.)).child(if recent.is_empty() {
                let text = if self.recent.is_empty() { "Your saved films appear here." } else { "No film has this name." };
                z.body.on(div()).text_color(t.dim).child(text).into_any_element()
            } else {
                Self::grid(recent, 16.).into_any_element()
            }))
            .child(
                h().mt(px(28.)).gap(px(8.)).child(title("Kinds of film")).child(spacer()).when(self.recipes.len() > recipes::few(&self.recipes), |d| {
                    // The words end at the edge of the column, not the button.
                    d.child(div().mr(px(-12.)).child(button("all-recipes", if self.all_recipes { "Show fewer".to_string() } else { format!("Show all {}", self.recipes.len()) }).ghost().on_click(cx.listener(|s, _, _, cx| {
                        s.all_recipes = !s.all_recipes;
                        cx.notify();
                    }))))
                }),
            )
            .child(div().mt(px(4.)).child(Self::grid(kind, 8.)))
            .child(div().mt(px(20.)).child(title("Samples")))
            .child(div().mt(px(12.)).child(Self::grid(given, 16.)));
        let block = v()
            .w(z.w_start)
            .max_w_full()
            .text_color(t.text)
            .child(z.display.on(div()).child("New film"))
            .child(div().mt(px(16.)).child(boxes))
            .when(!unsaved.is_empty(), |d| d.child(v().mt(px(20.)).gap(px(4.)).children(unsaved)))
            .child(
                h().mt(px(28.))
                    .gap(px(8.))
                    .child(title("Recent"))
                    .child(spacer())
                    .when(self.recent.len() > MANY, |d| d.child(div().w(px(200.)).child(field(&self.search).side())))
                    .child(act("file.open", cx))
                    .child(act("file.new", cx)),
            )
            .child(grid)
            .child(z.label.on(div()).mt(px(24.)).text_color(t.faint).child(vv_desk_base::NEW));
        div()
            .id("start-page")
            .size_full()
            .on_drag_move::<ExternalPaths>(cx.listener(|s, _, _, cx| {
                if !s.over {
                    s.over = true;
                    cx.notify();
                }
            }))
            .on_drop::<ExternalPaths>(cx.listener(|s, paths: &ExternalPaths, window, cx| {
                s.over = false;
                drop_files(paths.paths().to_vec(), window, cx);
            }))
            .child(scroll_area("start").child(v().w_full().flex_none().min_h_full().items_center().justify_center().px(px(24.)).py(px(24.)).child(block)))
    }
}

/// The button of a command: its name and its key.
fn act(id: &'static str, cx: &App) -> Button {
    button(id, commands::name(id, cx)).command(id).with_key()
}

/// The next card for an arrow key. Each group of cards begins a line of its own.
fn step(groups: &[usize], at: usize, dx: isize, dy: isize) -> Option<usize> {
    let mut lines: Vec<(usize, usize)> = vec![];
    let mut first = 0;
    for n in groups {
        lines.extend((0..*n).step_by(ACROSS).map(|i| (first + i, (n - i).min(ACROSS))));
        first += n;
    }
    if dx != 0 {
        return at.checked_add_signed(dx).filter(|i| *i < first);
    }
    let line = lines.iter().position(|(from, n)| (*from..from + n).contains(&at))?;
    let (from, n) = *lines.get(line.checked_add_signed(dy)?)?;
    Some(from + (at - lines[line].0).min(n - 1))
}

/// Makes a film of the files and shows it. `then` runs when everything is in.
pub(crate) fn begin(paths: Vec<PathBuf>, settings: vv_core::model::SequenceSettings, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.run(
            move |s| s.create(NewProject { name: files::UNTITLED.into(), settings }),
            move |s, _, cx| {
                s.set_page(Page::Editor, cx);
                if paths.is_empty() {
                    return then(cx);
                }
                s.import(paths, None, move |_, _, cx| then(cx), cx);
            },
            cx,
        );
    });
}

/// Files for a new film, dropped on the page or chosen on it. A film among them opens.
pub fn drop_files(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if let Some(p) = paths.iter().find(|p| p.extension().is_some_and(|e| e == vv_core::persist::EXTENSION)) {
        return files::open_path(p, window, cx);
    }
    let page = cx.try_global::<Here>().and_then(|h| h.0.upgrade()).filter(|_| app(cx).read(cx).page == Page::Start);
    // This can come from a listener of the page itself.
    window.defer(cx, move |window, cx| match page {
        Some(page) => page.update(cx, |s, cx| s.take(paths, window, cx)),
        None => begin(paths, new_project::plain(), |_| {}, cx),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_speech() {
        assert_eq!(ago(1000, 1010), "Just now");
        assert_eq!(ago(1000, 1000 + 61), "1 minute ago");
        assert_eq!(ago(0, 7200), "2 hours ago");
        assert_eq!(ago(0, 100_000), "Yesterday");
        assert_eq!(ago(0, 86_400 * 12), "12 days ago");
        assert_eq!(ago(5, 0), "Just now");
    }

    #[test]
    fn start_is_off_until_there_is_footage_or_a_request() {
        assert!(start_off(0, false, true).is_some());
        assert!(start_off(3, false, false).is_none(), "footage needs no model");
        assert!(start_off(0, true, true).is_none());
        assert!(start_off(2, true, false).is_some_and(|w| w.starts_with("Connect a model")), "a request is never lost without a word");
    }

    #[test]
    fn arrows_go_from_one_group_of_cards_to_the_next() {
        // Five films, eight recipes, four samples.
        let go = |at, dx, dy| step(&[5, 8, 4], at, dx, dy);
        assert_eq!((go(4, 1, 0), go(5, -1, 0), go(0, -1, 0), go(16, 1, 0)), (Some(5), Some(4), None, None));
        assert_eq!((go(2, 0, 1), go(4, 0, 1), go(7, 0, -1)), (Some(4), Some(5), Some(4)), "a short line is not passed over");
        assert_eq!((go(6, 0, 1), go(10, 0, 1), go(14, 0, 1)), (Some(10), Some(14), None));
        assert_eq!(step(&[0, 8, 4], 0, 0, -1), None);
    }

    #[test]
    fn footage_beside_a_request_says_that_it_waits() {
        assert_eq!(waits(&["/a/boats.mp4".into()]), "boats.mp4 waits for Start.");
        assert_eq!(waits(&["/a/1.mp4".into(), "/a/2.mp4".into()]), "2 files wait for Start.");
    }
}
