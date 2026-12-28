//! The settings (6.12): one part at a time, in place of everything between the top bar and the bottom line. Regions add
//! parts with `registry.settings_page(..)`.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, Global, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::model::TrackRole;

use crate::hand::place;
use crate::keys::Keys;
use crate::kit::{chapter, column, line, says};
use crate::level::Level;
use crate::prefs::{self, Prefs};
use crate::state::{AppEvent, Page, app, transport};
use crate::theme::{Appearance, BW_SEL, ClipLook, R_CLIP, SizeChoice, Sizes, Theme};
use crate::ui::{GRID, GridMove, KEYS_BESIDE, LESS_MOTION, Phase, Tone, button, choice, fact_type, h, list_row, nth, number, scroll_area, segmented, toast, toggle, v};
use crate::{commands, registry};

/// The parts of the program itself, in their order after those of the regions.
pub const OWN: [(&str, &str); 6] =
    [("shortcuts", "Keys"), ("look", "Look and size"), ("editing", "Editing"), ("sound", "Sound output"), ("storage", "Storage"), ("about", "About")];

/// Every setting of these parts by name, for "Do or find anything".
pub const NAMES: [(&str, &str); 25] = [
    ("Colours, dark or light", "look"),
    ("Size of the window's parts", "look"),
    ("Colours of clips", "look"),
    ("Pictures on clips", "look"),
    ("Sound on clips", "look"),
    ("Keys beside commands", "look"),
    ("Less motion", "look"),
    ("Sound output", "sound"),
    ("Level of the sound output", "sound"),
    ("Monitor volume", "sound"),
    ("Light copies", "storage"),
    ("Most room for light copies", "storage"),
    ("Unsaved films", "storage"),
    ("Kept parts of exports", "storage"),
    ("Cache", "storage"),
    ("Snapping", "editing"),
    ("Linked selection", "editing"),
    ("Follow the playhead", "editing"),
    ("Length of new stills and titles", "editing"),
    ("Length of new transitions", "editing"),
    ("Large nudge", "editing"),
    ("Sound while the playhead moves", "editing"),
    ("Make light copies of heavy films", "editing"),
    ("Look at new footage", "editing"),
    ("What is new", "about"),
];

/// The list of the parts.
const LIST: f32 = 224.;

/// The settings while they are open.
#[derive(Default)]
struct Desk {
    view: Option<Entity<Settings>>,
    /// What had the keyboard before.
    back: Option<FocusHandle>,
    /// The part that was looked at last.
    page: Option<SharedString>,
}

impl Global for Desk {}

struct Settings {
    focus: FocusHandle,
    page: SharedString,
    keys: Entity<Keys>,
    level: Entity<Level>,
    /// What the folders hold, once it is counted.
    stored: Option<Stored>,
}

/// Bytes in the folders of the program.
#[derive(Clone, Copy, Default)]
struct Stored {
    light: (usize, u64),
    copies: u64,
    parts: (usize, u64),
    cache: u64,
    fetched: u64,
}

/// The parts in the order of the list.
fn pages(cx: &App) -> Vec<(&'static str, &'static str)> {
    const FIRST: [&str; 2] = ["connections", "control"];
    let more = registry::settings_pages(cx);
    let first = FIRST.iter().filter_map(|id| more.iter().find(|p| p.id == *id));
    let rest = more.iter().filter(|p| !FIRST.contains(&p.id));
    let mut out: Vec<_> = first.map(|p| (p.id, p.name)).chain(OWN).collect();
    // "About" stays the last one.
    out.splice(out.len() - 1..out.len() - 1, rest.map(|p| (p.id, p.name)));
    out
}

/// Opens the settings, at a part if one is named.
pub fn open(page: Option<&str>, window: &mut Window, cx: &mut App) {
    let all = pages(cx);
    // Names of 0.1.0.
    let page = page.map(|p| if p == "general" { "look" } else { p });
    let page = page.map(|p| SharedString::from(p.to_owned())).or_else(|| cx.default_global::<Desk>().page.clone());
    let page = page.filter(|p| all.iter().any(|x| x.0 == p.as_ref())).unwrap_or_else(|| all[0].0.into());
    if let Some(view) = cx.default_global::<Desk>().view.clone() {
        return view.update(cx, |s, cx| s.go(page, window, cx));
    }
    let view = cx.new(|cx| Settings::new(page, window, cx));
    let back = window.focused(cx);
    let focus = view.read(cx).focus.clone();
    let d = cx.global_mut::<Desk>();
    (d.view, d.back) = (Some(view), back);
    window.focus(&focus, cx);
    cx.refresh_windows();
}

pub fn view(cx: &App) -> Option<AnyView> {
    cx.try_global::<Desk>()?.view.clone().map(Into::into)
}

pub fn close(window: &mut Window, cx: &mut App) {
    let d = cx.default_global::<Desk>();
    let (Some(_), back) = (d.view.take(), d.back.take()) else { return };
    if let Some(back) = back {
        window.focus(&back, cx);
    }
    cx.refresh_windows();
}

/// Changes between dark and light.
pub fn flip_appearance(_: &mut Window, cx: &mut App) {
    let next = if Theme::get(cx).dark { Appearance::Light } else { Appearance::Dark };
    set_appearance(next, cx);
}

fn set_appearance(a: Appearance, cx: &mut App) {
    prefs::set(cx, |p| p.appearance = a);
    Theme::apply(a, cx);
    cx.refresh_windows();
}

fn switch(id: &'static str, get: fn(&Prefs) -> bool, set: fn(&mut Prefs, bool), cx: &App) -> impl IntoElement {
    toggle(id, get(prefs::get(cx))).on_change(move |on, _, cx| prefs::set(cx, |p| set(p, on)))
}

/// A switch for something that [`Prefs::note`] keeps.
fn noted(id: &'static str, note: &'static str, rest: bool, cx: &App) -> impl IntoElement {
    let on = prefs::get(cx).note::<bool>(note).unwrap_or(rest);
    toggle(id, on).on_change(move |on, _, cx| prefs::set(cx, |p| p.remember(note, on)))
}

fn amount(id: &'static str, value: f64, min: f64, max: f64, decimals: usize, unit: &'static str, set: fn(&mut Prefs, f64)) -> impl IntoElement {
    let field = number(id, value).range(min, max).step(if decimals == 0 { 1. } else { 0.1 }).decimals(decimals).unit(unit).width(px(80.));
    at_edge(field.on_change(move |n, _, _, cx| prefs::set(cx, |p| set(p, n))))
}

/// A number ends at the edge of the page as a switch does. Its field has room of 6 around it.
fn at_edge(field: impl IntoElement) -> impl IntoElement {
    div().mr(px(-6.)).child(field)
}

/// A size in mono, words as words.
fn stored_words(words: String, cx: &App) -> impl IntoElement {
    fact_type(&words, Sizes::get(cx).body).on(div()).text_color(Theme::get(cx).dim).child(words)
}

/// A choice between a few words, over the width of the control.
fn chosen<T: Copy + PartialEq + 'static>(id: &'static str, all: [(T, &'static str); 3], now: T, set: fn(T, &mut App)) -> impl IntoElement {
    let on = all.iter().position(|a| a.0 == now).unwrap_or(0);
    div().w(px(360.)).child(segmented(id, all.iter().map(|a| choice(a.1)).collect(), on, move |i, _, cx| set(all[i].0, cx)).wide())
}

fn look(cx: &App) -> AnyElement {
    let (t, p) = (*Theme::get(cx), prefs::get(cx));
    let samples = TrackRole::ORDER.into_iter().map(|role| {
        let c = t.clip_paint(Some(role), p.clips);
        h().flex_1()
            .min_w_0()
            .h(px(28.))
            .overflow_hidden()
            .rounded(R_CLIP)
            .bg(c.fill)
            .children(c.edge.map(|e| div().flex_none().w(BW_SEL).h_full().bg(e)))
            .child(Sizes::get(cx).label.on(div()).px(px(6.)).truncate().text_color(c.text).child(role.name()))
    });
    v().gap(px(4.)).child(chapter("Look and size", true, cx))
        .child(line("Colours", "", chosen("appearance", [(Appearance::Dark, "Dark"), (Appearance::Light, "Light"), (Appearance::System, "As the system")], p.appearance, set_appearance), cx))
        .child(line(
            "Size",
            "",
            chosen("size", [(SizeChoice::Compact, "Compact"), (SizeChoice::ByWindow, "By the window"), (SizeChoice::Roomy, "Roomy")], p.size, |a, cx| {
                prefs::set(cx, |p| p.size = a);
                cx.refresh_windows();
            }),
            cx,
        ))
        .child(line(
            "Clips",
            "",
            chosen("clips", [(ClipLook::Tint, "Quiet tint"), (ClipLook::Edge, "Thin edge only"), (ClipLook::Full, "Full colour")], p.clips, |a, cx| {
                prefs::set(cx, |p| p.clips = a);
                cx.refresh_windows();
            }),
            cx,
        ))
        .child(h().w_full().py(px(6.)).gap(px(4.)).children(samples))
        .child(line("Pictures on clips", "", switch("thumbs", |p| p.thumbnails, |p, on| p.thumbnails = on, cx), cx))
        .child(line("Sound on clips", "", switch("waves", |p| p.waveforms, |p, on| p.waveforms = on, cx), cx))
        .child(line("Keys beside commands", "The tips always name them", noted("keys-beside", KEYS_BESIDE, true, cx), cx))
        .child(line("Less motion", "Nothing slides, turns or fades", noted("less-motion", LESS_MOTION, false, cx), cx))
        .into_any_element()
}

fn editing(cx: &App) -> AnyElement {
    let p = prefs::get(cx);
    v().gap(px(4.)).child(chapter("Editing", true, cx))
        .child(line("Snapping", "Hold Ctrl while you drag to turn it off for a moment", switch("snap", |p| p.snapping, |p, on| p.snapping = on, cx), cx))
        .child(line("Linked selection", "Picture and sound of one source together", switch("link", |p| p.linking, |p, on| p.linking = on, cx), cx))
        .child(line("Follow the playhead", "The timeline turns the page during playback", switch("follow", |p| p.follow, |p, on| p.follow = on, cx), cx))
        .child(line("Length of new stills and titles", "", amount("still", p.still_seconds, 0.1, 3600., 1, "s", |p, n| p.still_seconds = n), cx))
        .child(line("Length of new transitions", "", amount("trans", p.transition_seconds, 0.1, 60., 1, "s", |p, n| p.transition_seconds = n), cx))
        .child(line("Large nudge", "How far Shift and an arrow key move a clip", amount("nudge", p.nudge_frames as f64, 1., 1000., 0, "frames", |p, n| p.nudge_frames = n as i64), cx))
        .child(line(
            "Sound while the playhead moves",
            "Drag it or step by a frame to hear the sound under it",
            toggle("scrub", p.scrub_sound).on_change(|on, _, cx| {
                prefs::set(cx, |p| p.scrub_sound = on);
                app(cx).read(cx).session.player().set_scrub_sound(on);
            }),
            cx,
        ))
        .child(line(
            "Make light copies of heavy films",
            "They play smoothly. The finished film uses the original",
            toggle("light", p.auto_light).on_change(|on, _, cx| {
                prefs::set(cx, |p| p.auto_light = on);
                app(cx).read(cx).session.set_auto_light(on);
            }),
            cx,
        ))
        .child(line(
            "Look at new footage",
            "Finds shots, faces, silence and beats, on this computer",
            toggle("analyse", p.auto_analyse).on_change(|on, _, cx| {
                prefs::set(cx, |p| p.auto_analyse = on);
                app(cx).read(cx).session.set_auto_analyse(on);
            }),
            cx,
        ))
        .into_any_element()
}

fn sound(level: &Entity<Level>, cx: &App) -> AnyElement {
    let (output, volume, muted) = {
        let heard = transport(cx).read(cx);
        (heard.output.clone(), f64::from(heard.volume * 100.).min(100.), heard.muted)
    };
    let dim = Theme::get(cx).dim;
    v().gap(px(4.)).child(chapter("Sound output", true, cx))
        .child(line("Plays through", "The standard output of the system", div().max_w(px(320.)).truncate().child(output.unwrap_or_else(|| "No sound output".into())), cx))
        .child(line("Level", "", level.clone(), cx))
        .child(line(
            "Monitor volume",
            "Only what you hear. The film stays as it is",
            h().gap(px(12.)).when(muted, |d| d.child(div().text_color(dim).child("Muted"))).child(
                at_edge(number("volume", volume).range(0., 100.).decimals(0).unit("%").default(100.).width(px(80.)).on_change(|v, _, _, cx| {
                    transport(cx).update(cx, |t, cx| t.set_volume((v / 100.) as f32, cx));
                })),
            ),
            cx,
        ))
        .into_any_element()
}

/// "1.4 GB".
fn size_words(bytes: u64) -> String {
    match bytes as f64 {
        b if b < 1e6 => format!("{:.0} KB", (b / 1e3).ceil()),
        b if b < 1e9 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.1} GB", b / 1e9),
    }
}

/// What a folder holds, without following links.
fn weigh(folder: &Path) -> u64 {
    let Ok(all) = std::fs::read_dir(folder) else { return 0 };
    all.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => weigh(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn count(folders: &vv_engine::Folders, session: &vv_engine::Session) -> Stored {
    let light = session.light_space();
    let copies = weigh(&folders.data.join("autosave"));
    let parts = session.parts_space();
    Stored { light, copies, parts, cache: weigh(&folders.cache).saturating_sub(light.1 + parts.1), fetched: weigh(&folders.data).saturating_sub(copies) }
}

/// "41 parts, 1.2 GB".
fn parts_words((n, bytes): (usize, u64)) -> String {
    match n {
        0 => "None yet".into(),
        1 => format!("1 part, {}", size_words(bytes)),
        _ => format!("{n} parts, {}", size_words(bytes)),
    }
}

/// "12 copies, 3.4 GB".
fn light_words((n, bytes): (usize, u64)) -> String {
    match n {
        0 => "None yet".into(),
        1 => format!("1 copy, {}", size_words(bytes)),
        _ => format!("{n} copies, {}", size_words(bytes)),
    }
}

fn storage(stored: Option<Stored>, cx: &mut Context<Settings>) -> AnyElement {
    let session = app(cx).read(cx).session.clone();
    let folders = session.folders().clone();
    let open = session.exports().iter().any(|j| !j.state.is_over() && j.held != Some(vv_engine::Held::New));
    let parts = stored.map(|s| s.parts);
    let why = if open {
        Some("An export is not finished and needs its parts".into())
    } else {
        parts.is_none_or(|p| p.0 == 0).then(|| "Nothing is kept".into())
    };
    let clear = button("clear-parts", "Clear").tip("The next export makes every part again").off(why).on_click(cx.listener(move |_, _, _, cx| {
        let session = session.clone();
        let gone = cx.background_executor().spawn(async move { session.clear_parts() });
        cx.spawn(async move |me, cx| {
            let stayed = gone.await;
            me.update(cx, |s, cx| {
                match stayed {
                    Ok(0) => {}
                    Ok(n) => toast(Tone::Bad, format!("{n} parts could not be removed."), cx),
                    Err(e) => toast(Tone::Warn, e, cx),
                }
                s.count(cx);
            })
            .ok();
        })
        .detach();
    }));
    let kept = h().gap(px(12.)).child(stored_words(parts.map_or("Counting".into(), parts_words), cx)).child(clear);
    let cx: &App = cx;
    let show = |id: &'static str, path: PathBuf| button(id, "Show").on_click(move |_, _, cx| cx.reveal_path(&path));
    let place = |words: Option<String>, id, path| {
        let words = words.unwrap_or_else(|| "Counting".into());
        h().gap(px(12.)).child(stored_words(words, cx)).child(show(id, path))
    };
    let size = |f: fn(&Stored) -> u64| stored.as_ref().map(|s| size_words(f(s)));
    let most = prefs::get(cx).note::<f64>(prefs::LIGHT_ROOM).unwrap_or(vv_engine::LIGHT_LIMIT as f64 / GB);
    v().gap(px(4.)).child(chapter("Storage", true, cx))
        .child(line("Light copies", "Small copies of heavy films, for editing", place(stored.map(|s| light_words(s.light)), "show-light", folders.cache.join("proxies")), cx))
        .child(line(
            "Most room for light copies",
            "The oldest go first and are made again when needed",
            at_edge(number("light-limit", most).range(1., 2000.).step(1.).decimals(0).unit("GB").width(px(80.)).default(vv_engine::LIGHT_LIMIT as f64 / GB).on_change(|n, phase, _, cx| {
                prefs::set(cx, |p| p.remember(prefs::LIGHT_ROOM, n));
                // Old copies go at once, so a value on the way does nothing yet.
                if phase != Phase::Live {
                    let session = app(cx).read(cx).session.clone();
                    cx.background_executor().spawn(async move { session.set_light_limit((n * GB) as u64) }).detach();
                }
            })),
            cx,
        ))
        .child(line("Kept parts of exports", "So that an export makes only what changed", kept, cx))
        .child(line("Cache", "Small pictures and sound waves. Can be deleted while the app is closed", place(size(|s| s.cache), "show-cache", folders.cache.clone()), cx))
        .child(line("Unsaved films", "A film that was not saved is kept here every few moments", place(size(|s| s.copies), "show-copies", folders.data.join("autosave")), cx))
        .child(line("Models and library files", "What was fetched to work without a connection", place(size(|s| s.fetched), "show-data", folders.data.clone()), cx))
        .into_any_element()
}

const GB: f64 = (1u64 << 30) as f64;

pub use crate::NEW;

fn about(cx: &App) -> AnyElement {
    let t = *Theme::get(cx);
    v().gap(px(12.))
        .child(h().gap(px(12.)).child(crate::window::mark(&t)).child(
            v().child(Sizes::get(cx).title.on(div()).child("V-O-U-Y VIDEO")).child(says(concat!("Version ", env!("CARGO_PKG_VERSION")), cx)),
        ))
        .child(says(NEW, cx).text_color(t.text))
        .child(says(
            "A free and open video editor. It works without an internet connection, and your files stay on your computer. It is licensed under the GNU Affero General Public License, version 3 or later.",
            cx,
        ))
        .child(says("Made with GPUI (Apache 2.0), FFmpeg (LGPL 2.1), the typefaces Geist and Geist Mono (SIL Open Font License) and Tabler Icons (MIT).", cx))
        .child(says("The sample film \"One day\": photographs from Budgie Backgrounds (CC0), a synthetic voice (Kokoro, Apache 2.0) and music made by this program. Its list of sources is saved beside its files.", cx))
        .into_any_element()
}

impl Settings {
    fn new(page: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = app(cx);
        // The settings go when the person goes somewhere else: to another film, a tool or the whole film.
        let stands = |cx: &App| {
            let s = app(cx).read(cx);
            (s.page, s.frame.tool.clone(), s.frame.whole_film)
        };
        let was = stands(cx);
        cx.observe_in(&state, window, move |_, _, window, cx| {
            if stands(cx) != was {
                window.defer(cx, close);
            }
        })
        .detach();
        cx.subscribe_in(&state, window, |_, _, e: &AppEvent, window, cx| {
            if matches!(e, AppEvent::Opened) {
                window.defer(cx, close);
            }
        })
        .detach();
        cx.default_global::<Desk>().page = Some(page.clone());
        let mut s = Self { focus: cx.focus_handle(), page, keys: cx.new(|cx| Keys::new(window, cx)), level: cx.new(Level::new), stored: None };
        s.count(cx);
        s
    }

    /// Counts what the folders hold.
    fn count(&mut self, cx: &mut Context<Self>) {
        let session = app(cx).read(cx).session.clone();
        let count = cx.background_executor().spawn(async move { count(session.folders(), &session) });
        cx.spawn(async move |me, cx| {
            let found = count.await;
            me.update(cx, |s, cx| {
                s.stored = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn go(&mut self, page: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        cx.default_global::<Desk>().page = Some(page.clone());
        self.page = page;
        cx.notify();
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let all = pages(cx);
        let now = all.iter().position(|p| p.0 == self.page.as_ref()).unwrap_or(0);
        self.go(all[now.saturating_add_signed(by).min(all.len() - 1)].0.into(), window, cx);
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (s, by_key) = (*Sizes::get(cx), self.focus.is_focused(window) && window.last_input_was_keyboard());
        let film = app(cx).read(cx).page == Page::Editor;
        let rows = pages(cx).into_iter().enumerate().map(|(i, (id, name))| {
            let on = self.page.as_ref() == id;
            list_row(nth("part", i as u64), name).chosen(on).cursor(on && by_key).on_click(cx.listener(move |s, _, window, cx| {
                window.focus(&s.focus, cx);
                s.go(id.into(), window, cx);
            }))
        });
        let back = if film { "Back to the timeline" } else { "Back to the start page" };
        v().flex_none()
            .w(px(LIST))
            .h_full()
            .child(
                button("back", back)
                    .ghost()
                    .align_start()
                    .icon("chevron-left")
                    .command("workspace.edit")
                    .with_key()
                    .on_click(|_, window, cx| commands::run("workspace.edit", window, cx)),
            )
            .child(s.title.on(div()).px(px(8.)).pt(px(20.)).pb(px(12.)).child("Settings"))
            .child(
                v().id("parts")
                    .role(gpui::Role::List)
                    .aria_label("Parts of the settings")
                    .key_context(GRID)
                    .track_focus(&self.focus.clone().tab_index(0).tab_stop(true))
                    .on_action(cx.listener(|s, m: &GridMove, window, cx| s.step(m.0 + m.1, window, cx)))
                    .children(rows),
            )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let id = self.page.clone();
        let own = match id.as_ref() {
            "look" => Some(look(cx)),
            "editing" => Some(editing(cx)),
            "sound" => Some(sound(&self.level, cx)),
            "storage" => Some(storage(self.stored, cx)),
            "about" => Some(about(cx)),
            _ => None,
        };
        let page = |el: AnyElement| column().pb(px(40.)).child(el);
        let body = match (own, id.as_ref()) {
            (Some(el), _) => scroll_area(SharedString::from(format!("settings-{id}"))).child(page(el)).into_any_element(),
            (None, "shortcuts") => column().h_full().child(self.keys.clone()).into_any_element(),
            (None, id) => match registry::settings_pages(cx).into_iter().find(|p| p.id == id) {
                Some(p) => {
                    let view = window.use_keyed_state(SharedString::from(format!("page-{id}")), cx, move |window, cx| (p.make)(window, cx));
                    view.read(cx).clone().into_any_element()
                }
                None => div().into_any_element(),
            },
        };
        h().id("settings")
            .role(gpui::Role::Group)
            .aria_label("Settings")
            .key_context(place::SETTINGS)
            .size_full()
            .items_start()
            .pt(s.margin)
            .gap(px(40.))
            .pl(s.margin - px(8.))
            .bg(t.bg)
            .child(self.list(window, cx))
            .child(div().flex_1().min_w_0().h_full().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_light_copies_take_reads_as_words() {
        assert_eq!(light_words((0, 0)), "None yet");
        assert_eq!(light_words((1, 40_000_000)), "1 copy, 40 MB");
        assert_eq!(light_words((12, 3_400_000_000)), "12 copies, 3.4 GB");
    }

    #[test]
    fn what_kept_parts_take_reads_as_words() {
        assert_eq!((parts_words((0, 0)), parts_words((41, 1_200_000_000))), ("None yet".into(), "41 parts, 1.2 GB".into()));
    }

    #[test]
    fn every_name_for_search_leads_to_a_part() {
        for (name, part) in NAMES {
            assert!(OWN.iter().any(|o| o.0 == part), "{name} leads to {part}");
        }
    }

    #[test]
    fn the_parts_stand_in_the_order_of_the_design() {
        assert_eq!(OWN.map(|o| o.1), ["Keys", "Look and size", "Editing", "Sound output", "Storage", "About"]);
    }
}
