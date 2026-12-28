//! Films that wait for the person: those an agent made or changed while no window was open, and the newer copy of the
//! open film after this program ended before it was saved.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use gpui::{AnyElement, App, Global, IntoElement, Window, div, prelude::*, px};
use vv_core::persist::Recovered;
use vv_tools::FilmOffer;

use super::Control;
use super::talk::many;
use crate::ai_state;
use crate::commands::complain;
use crate::names::length_name;
use crate::since::acts::when;
use crate::state::{AppEvent, Page, app};
use crate::theme::{Sizes, Theme};
use crate::ui::{Look, Tone, answer, button, dialog, h, nth, spacer, toast, toast_with};
use crate::{agents, files};

/// The film that the command line names opens first, and its message is the first to be read.
const FIRST_LOOK: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Offers {
    list: Vec<FilmOffer>,
    /// The offers and the copies that were told once.
    told: HashSet<String>,
    ready: bool,
}

impl Global for Offers {}

pub fn start(cx: &mut App) {
    cx.set_global(Offers::default());
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    agents::app(cx).on_film_offers(move |list| _ = tx.unbounded_send(list));
    cx.spawn(async move |cx| {
        while let Some(list) = rx.next().await {
            cx.update(|cx| {
                cx.global_mut::<Offers>().list = list;
                cx.refresh_windows();
                tell(cx);
            });
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_LOOK).await;
        cx.update(|cx| {
            cx.global_mut::<Offers>().ready = true;
            tell(cx);
        });
    })
    .detach();
    let state = app(cx);
    cx.subscribe(&state, |_, e, cx| {
        if matches!(e, AppEvent::Opened) {
            newer(cx);
            cut_off(cx);
        }
    })
    .detach();
    newer(cx);
    cut_off(cx);
}

/// Says once that the built-in AI was in the middle of its work when the program closed. Nobody holds the film since.
fn cut_off(cx: &mut App) {
    let film = app(cx).read(cx).session.seen().project;
    cx.spawn(async move |cx| {
        // What is asked or told first, such as about a newer copy, is read first.
        loop {
            cx.background_executor().timer(FIRST_LOOK * 3).await;
            if !cx.update(|cx| crate::ui::blocked(cx)) {
                break;
            }
        }
        cx.update(|cx| {
            let a = app(cx).read(cx);
            let (same, path) = (a.session.seen().project == film && a.page == Page::Editor, a.session.path());
            if same && let Some(text) = super::film::waits(cx) {
                let key = format!("film {}", path.unwrap_or_default().display());
                if cx.global_mut::<Offers>().told.insert(key) {
                    toast_with(Tone::Info, text, "Go on", |_, cx| super::film::on(cx), cx);
                }
                return;
            }
            let left = crate::assistant::talk::room(cx).read(cx).shown.cut_off();
            let key = format!("cut off {}", path.unwrap_or_default().display());
            if same && left && super::at_work(cx).is_empty() && cx.global_mut::<Offers>().told.insert(key) {
                let text = format!("{} had not finished when the program closed. You hold the film.", ai_state::built_in_first(cx));
                toast_with(Tone::Info, text, "Open the talk", |_, cx| super::open_talk(cx), cx);
            }
        });
    })
    .detach();
}

/// The sentence of an offer without its question: a button asks it.
fn sentence(o: &FilmOffer) -> &str {
    o.text.strip_suffix(" Open it?").unwrap_or(&o.text)
}

/// "0:42, 12 clips, not proven".
fn facts(o: &FilmOffer) -> String {
    let mut out = vec![length_name(o.seconds), many(o.clips, "clip", "clips")];
    if !o.proven {
        out.push("not proven".into());
    }
    out.join(", ")
}

/// Says once in the editor that films wait. The start page has a row for each.
fn tell(cx: &mut App) {
    if !cx.global::<Offers>().ready || app(cx).read(cx).page != Page::Editor {
        return;
    }
    let offers = cx.global_mut::<Offers>();
    let fresh: Vec<FilmOffer> = offers.list.iter().filter(|o| !offers.told.contains(&o.id)).cloned().collect();
    offers.told.extend(fresh.iter().map(|o| o.id.clone()));
    match fresh.as_slice() {
        [] => {}
        [one] => {
            let id = one.id.clone();
            toast_with(Tone::Info, sentence(one).to_owned(), "Open it", move |window, cx| open(&id, window, cx), cx);
        }
        more => {
            let text = format!("Agents left {} films while the window was closed.", more.len());
            toast_with(Tone::Info, text, "Show them", |window, cx| files::guard(window, cx, |_, cx| app(cx).update(cx, |s, cx| s.set_page(Page::Start, cx))), cx);
        }
    }
}

/// Opens an offered film. What is open now is asked about first, and when that fails the offer stays.
fn open(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    files::guard(window, cx, move |_, cx| {
        let (tools, id) = (agents::app(cx), id.clone());
        let seen = tools.session.seen();
        app(cx).update(cx, |s, cx| {
            let gone = id.clone();
            s.run(
                move |_| tools.open_film_offer(&id, Some(seen)),
                move |s, done, cx| match done {
                    Ok(()) => {
                        cx.global_mut::<Offers>().list.retain(|o| o.id != gone);
                        s.set_page(Page::Editor, cx);
                    }
                    Err(why) => complain(why, cx),
                },
                cx,
            )
        });
    });
}

/// A row of the start page for each offer, and the copies of unsaved work they name, which need no second row.
pub fn rows(cx: &mut App) -> (Vec<AnyElement>, Vec<PathBuf>) {
    let Some(offers) = cx.try_global::<Offers>().map(|o| o.list.clone()) else { return Default::default() };
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let row = |(i, o): (usize, &FilmOffer)| {
        let (go, no) = (o.id.clone(), o.id.clone());
        z.body
            .on(h())
            .gap(px(8.))
            .child(div().min_w_0().truncate().child(sentence(o).to_owned()))
            .child(div().flex_none().text_color(t.dim).child(facts(o)))
            .child(spacer())
            .child(button(nth("offer-open", i as u64), "Open it").on_click(move |_, window, cx| open(&go, window, cx)))
            .child(button(nth("offer-leave", i as u64), "Not now").ghost().tip("Takes it off this page. The film stays where it is").on_click(move |_, _, cx| {
                agents::app(cx).dismiss_film_offer(&no);
                cx.global_mut::<Offers>().list.retain(|o| o.id != no);
                cx.refresh_windows();
            }))
            .into_any_element()
    };
    (offers.iter().enumerate().map(row).collect(), offers.iter().filter_map(|o| o.copy.clone()).collect())
}

/// The copy of unsaved work that belongs to this file and is newer than it.
fn newest(copies: Vec<Recovered>, file: &std::path::Path, saved: SystemTime) -> Option<Recovered> {
    copies.into_iter().filter(|c| c.original.as_deref() == Some(file) && c.modified > saved).max_by_key(|c| c.modified)
}

/// A film was opened. When this program ended before its last changes were saved, a copy with them is there.
fn newer(cx: &mut App) {
    let session = app(cx).read(cx).session.clone();
    let Some(file) = session.path() else { return };
    // What is open is a copy itself, just taken back. Older ones wait on the start page.
    if session.is_dirty() {
        return;
    }
    let from = session.seen();
    cx.spawn(async move |cx| {
        let look = session.clone();
        let found = cx
            .background_executor()
            .spawn(async move {
                let saved = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
                newest(look.leftovers(), &file, saved)
            })
            .await;
        let Some(copy) = found else { return };
        cx.update(|cx| {
            let first = cx.global_mut::<Offers>().told.insert(copy.file.display().to_string());
            if first && session.seen().project == from.project {
                offer(copy, cx);
            }
        });
    })
    .detach();
}

fn offer(copy: Recovered, cx: &mut App) {
    let window = cx.global::<Control>().window;
    let at = copy.modified.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let text = format!("The program ended before the last changes were saved. A copy with them is from {}. The saved film stays as it is until you save.", when(at));
    let yes = answer("Open the newer copy", Look::Primary, move |_, cx| {
        let (file, seen) = (copy.file.clone(), agents::app(cx).session.seen());
        app(cx).update(cx, |s, cx| {
            s.run(
                move |s| s.recover_at(&file, Some(seen)),
                |s, done, cx| match done {
                    Ok(()) => {
                        s.set_page(Page::Editor, cx);
                        toast(Tone::Good, "Your work is back. Save it to keep it.", cx);
                    }
                    Err(e) => complain(e.to_string(), cx),
                },
                cx,
            )
        });
    });
    // The other answer throws nothing away: the copy stays on the start page.
    let no = answer("Keep the saved film", Look::Soft, |_, _| {});
    window.update(cx, |_, window, cx| dialog("There is a newer copy of this film", text, vec![no, yes], window, cx)).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(text: &str, proven: bool) -> FilmOffer {
        FilmOffer {
            id: "a".into(),
            who: "Pen".into(),
            proven,
            colour: 0,
            film: "Harbour".into(),
            path: None,
            unsaved: true,
            copy: None,
            made: true,
            open_here: false,
            time: 0,
            seconds: 42.,
            clips: 1,
            media: 1,
            text: text.into(),
        }
    }

    #[test]
    fn the_button_asks_and_not_the_sentence() {
        let o = offered("Pen made 'Harbour' while the window was closed. Open it?", false);
        assert_eq!((sentence(&o), facts(&o).as_str()), ("Pen made 'Harbour' while the window was closed.", "0:42, 1 clip, not proven"));
        assert_eq!(facts(&offered("", true)), "0:42, 1 clip");
    }

    #[test]
    fn only_a_newer_copy_of_this_file_is_offered() {
        let at = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
        let copy = |file: &str, of: Option<&str>, s: u64| Recovered { file: file.into(), project_name: "Harbour".into(), original: of.map(Into::into), modified: at(s) };
        let all = || vec![copy("1", Some("/a.vvproj"), 50), copy("2", Some("/a.vvproj"), 70), copy("3", Some("/b.vvproj"), 90), copy("4", None, 95)];
        assert_eq!(newest(all(), "/a.vvproj".as_ref(), at(60)).map(|c| c.file), Some("2".into()));
        assert!(newest(all(), "/a.vvproj".as_ref(), at(70)).is_none(), "the saved film is as new");
    }
}
