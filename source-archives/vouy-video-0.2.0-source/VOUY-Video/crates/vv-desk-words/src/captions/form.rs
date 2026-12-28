//! Writing down the speech: the language, the model and the button that starts it. It stands in the tool Words while
//! there are no words, and when the person asks for it.

use gpui::{AnyElement, App, Context, IntoElement, SharedString, Window, div, prelude::*, px};
use vv_core::model::Content;
use vv_core::{Id, Project};

use super::make::{FIND_IT, Making, Stage, Then, languages, sure};
use super::page::{From, Words};
use crate::files;
use crate::names::length_name;
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, button, busy_line, choice, h, icon_button, nth, scroll_area, segmented, select, v};

/// The frame of the film where this second of a file is heard first.
pub fn frame_of(p: &Project, media: Id, seconds: f64) -> Option<i64> {
    let s = p.active();
    let rate = s.settings.rate;
    let mut best: Option<i64> = None;
    for c in s.tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(c.content, Content::Media { media: m } if m == media)) {
        let map = c.time_map(rate);
        let (a, z) = (map.at(0.), map.at(c.duration as f64));
        // A cut in the middle of the stretch begins after its start, so the nearest frame of the clip will do.
        if z <= a || seconds >= z {
            continue;
        }
        let (mut low, mut high) = (0, c.duration);
        while low < high {
            let mid = (low + high) / 2;
            if map.at(mid as f64) < seconds - 1e-6 { low = mid + 1 } else { high = mid }
        }
        best = Some(best.map_or(c.start + low, |b| b.min(c.start + low)));
    }
    best
}

/// What the main button says. A download is named with its size, because pressing it is the yes to it. `only_finds` when
/// no model is there yet and the language decides which one it will be.
fn start_words(offer: Option<(&str, f64)>, only_finds: bool) -> String {
    match offer {
        Some((name, mb)) => format!("Download {name} ({mb:.0} MB) and start"),
        None if only_finds => "Find the language".into(),
        None => "Make captions".into(),
    }
}

/// "148 MB", or "148 to 564 MB" while the language decides which model it will be.
fn sizes(all: &[f64]) -> String {
    let (least, most) = all.iter().fold((f64::MAX, 0f64), |(a, b), mb| (a.min(*mb), b.max(*mb)));
    if least.round() == most.round() { format!("{most:.0} MB") } else { format!("{least:.0} to {most:.0} MB") }
}

/// The languages that were heard, each with its places. A press on a place goes there.
fn tongues(m: &Making, cx: &App) -> Option<impl IntoElement + use<>> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let p = app(cx).read(cx).project.clone();
    let rows: Vec<_> = m
        .heard
        .iter()
        .flat_map(|f| f.tongues.iter().map(move |g| (f, g)))
        .enumerate()
        .map(|(i, (f, g))| {
            let several = m.heard.len() > 1;
            let name = if several { format!("{} in {}", sure(g), f.name) } else { sure(g) };
            let places = g.parts.iter().take(4).enumerate().filter_map(|(k, part)| {
                let to = frame_of(&p, f.media, part[0])?;
                let text = format!("{} to {}", length_name(part[0].floor()), length_name(part[1].floor()));
                Some(button(nth("place", (i * 8 + k) as u64), text).ghost().tip("Go there").on_click(move |_, _, cx| transport(cx).update(cx, |t, cx| t.seek(to, cx))))
            });
            h().flex_wrap()
                .gap(px(4.))
                .child(z.body.on(div()).flex_none().pr(px(6.)).text_color(t.text).child(name))
                .children(places)
                .when(m.left.iter().any(|l| l.contains(g.name)), |d| d.child(z.body.on(div()).text_color(t.dim).child("not written down")))
        })
        .collect();
    (!rows.is_empty()).then(|| v().gap(px(2.)).children(rows))
}

pub fn form(w: &mut Words, cx: &mut Context<Words>) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let making = w.making.clone();
    let m = making.read(cx);
    if m.busy() {
        let what = match m.stage {
            Stage::Listen(_) if m.count.1 > 1 => format!("{}, {} of {}", m.note, m.count.0 + 1, m.count.1),
            _ => m.note.clone(),
        };
        let line = busy_line(what, Some(m.whole()), cx);
        let stop = making.clone();
        return v()
            .size_full()
            .pt(px(24.))
            .gap(px(10.))
            .max_w(px(560.))
            .child(line)
            .child(
                h().gap(px(12.))
                    .child(button("stop", "Stop").on_click(move |_, _, cx| stop.update(cx, |m, cx| m.cancel(cx))))
                    .child(z.body.on(div()).text_color(t.dim).child("You can go on editing.")),
            )
            .into_any_element();
    }
    let left = w.unheard;
    let words = !w.heard.is_empty();
    let offer = m.needs(&app(cx).read(cx).session).filter(|_| left > 0);
    let later = if offer.is_none() && left > 0 { m.needs_later(&app(cx).read(cx).session) } else { vec![] };
    let codes = languages();
    let on = if m.language.is_empty() { Some(0) } else { codes.iter().position(|l| l.0 == m.language).map(|i| i + 1) };
    let choices: Vec<Choose> = std::iter::once(Choose::from(FIND_IT)).chain(codes.iter().map(|l| Choose::from(l.1))).collect();
    let (a, b, c, d) = (making.clone(), making.clone(), making.clone(), making.clone());
    let yes = offer.is_some();
    let nothing = (left == 0 && !words).then(|| SharedString::from("No clip with sound is in the film"));
    let done = (left == 0).then(|| SharedString::from(if words { "The speech is written down already" } else { "No clip with sound is in the film" }));
    let row = |name: &'static str, el: AnyElement| h().h(z.h_row).gap(px(12.)).child(z.body.on(div()).w(px(84.)).flex_none().text_color(t.dim).child(name)).child(el);
    let note = match (&offer, left) {
        _ if nothing.is_some() => "There is no speech to listen to. Put a clip with sound on the timeline.".to_string(),
        (_, 0) => "The speech is written down already.".into(),
        (Some(_), _) => "The speech model is downloaded once. It works on this computer, and no sound leaves it.".into(),
        (None, _) if !later.is_empty() => format!(
            "The language is found first. You are asked before a speech model is downloaded, {}.",
            sizes(&later)
        ),
        (None, _) => "This is done on this computer. No sound leaves it.".into(),
    };
    let social = w.social;
    let asking = w.asking && !w.text.lines.is_empty();
    let heard = tongues(m, cx);
    let said: Vec<String> = m.error.iter().chain(&m.left).cloned().collect();
    // The buttons stay in view when the rows need more room than the tool has.
    let act = h()
        .flex_none()
        .pt(px(6.))
        .pb(px(12.))
        .gap(px(8.))
        .flex_wrap()
        .child(
            button("make", start_words(offer.as_ref().map(|o| (o.name, o.megabytes)), !later.is_empty()))
                .primary()
                .off(nothing)
                .on_click(move |_, _, cx| c.update(cx, |m, cx| m.start(Then::Captions { social }, yes, cx))),
        )
        .child(
            button("only", "Only write it down")
                .tip("The words can be cut and searched, and no captions are made")
                .off(done.or_else(|| (yes || !later.is_empty()).then(|| SharedString::from("The model has to be downloaded first"))))
                .on_click(move |_, _, cx| d.update(cx, |m, cx| m.start(Then::Nothing, false, cx))),
        )
        .child(button("import", "Add from a file").ghost().on_click(|_, window, cx| files::import_captions(window, cx)))
        .when(asking, |r| {
            r.child(button("not", "Cancel").ghost().on_click(cx.listener(|w, _, _, cx| {
                w.asking = false;
                cx.notify();
            })))
        });
    let rows = scroll_area("make")
        .child(
            v().pt(px(16.))
                .pb(px(12.))
                .gap(px(6.))
                .max_w(px(640.))
                .child(z.title.on(div()).text_color(t.text).child("Make captions from the speech"))
                .child(z.body.on(div()).pb(px(6.)).text_color(t.dim).child(
                    "Once the speech is written down, press a word to go there, and select words to cut them from the film.",
                ))
                .child(row(
                    "Language",
                    select("language", choices, on, move |i, _, cx| a.update(cx, |m, cx| m.set_language(if i == 0 { "" } else { codes[i - 1].0 }, cx))).into_any_element(),
                ))
                .children(heard.map(|l| h().items_start().gap(px(12.)).child(z.body.on(div()).w(px(84.)).flex_none().text_color(t.dim).child("Heard")).child(l)))
                .child(row(
                    "Care",
                    segmented("care", vec![choice("Quick"), choice("Fewer mistakes")], m.better as usize, move |i, _, cx| b.update(cx, |m, cx| m.set_better(i == 1, cx)))
                        .into_any_element(),
                ))
                .child(row(
                    "Lines",
                    segmented(
                        "lines",
                        vec![choice("Whole lines"), choice("A few large words")],
                        social as usize,
                        cx.processor(|w: &mut Words, i: usize, _, cx| {
                            w.social = i == 1;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ))
                .children(said.into_iter().map(|s| z.body.on(div()).text_color(t.text).child(s)))
                .child(z.body.on(div()).text_color(t.dim).child(note))
        );
    v().size_full().child(div().flex_1().min_h_0().child(rows)).child(act).into_any_element()
}

/// A line above the words: the work that goes on, what was left out of the text, and clips nobody listened to.
pub fn left_out(w: &Words, cx: &mut Context<Words>) -> Option<AnyElement> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let m = w.making.read(cx);
    let line = |text: String| h().flex_none().pb(px(8.)).gap(px(10.)).child(z.body.on(div()).min_w_0().text_color(t.dim).child(text));
    if m.busy() {
        let stop = w.making.clone();
        return Some(
            h().flex_none()
                .pb(px(8.))
                .gap(px(10.))
                .child(div().w(px(420.)).child(busy_line(m.note.clone(), Some(m.whole()), cx)))
                .child(button("stop-writing", "Stop").ghost().on_click(move |_, _, cx| stop.update(cx, |m, cx| m.cancel(cx))))
                .into_any_element(),
        );
    }
    if let Some(n) = m.left.first() {
        let (a, b) = (w.making.clone(), n.clone());
        return Some(
            line(n.clone())
                .child(button("how", "Languages").ghost().on_click(cx.listener(|w, _, _, cx| w.ask(cx))))
                .child(icon_button("close", "x").tip("Close").on_click(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    a.update(cx, |m, cx| {
                        m.left.retain(|l| *l != b);
                        cx.notify();
                    })
                }))
                .into_any_element(),
        );
    }
    if w.from == From::Heard && w.unheard > 0 {
        let n = w.unheard;
        let text = if n == 1 { "One file of the film has not been listened to.".to_string() } else { format!("{n} files of the film have not been listened to.") };
        return Some(line(text).child(button("listen", "Listen").ghost().on_click(cx.listener(|w, _, _, cx| w.ask(cx)))).into_any_element());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_says_what_it_is_and_how_large() {
        assert_eq!(start_words(Some(("Whisper Turbo", 564.)), false), "Download Whisper Turbo (564 MB) and start");
        assert_eq!(start_words(None, false), "Make captions");
        assert_eq!(start_words(None, true), "Find the language", "no promise to listen before a model is there");
        assert_eq!((sizes(&[148., 564.]), sizes(&[148., 148.])), ("148 to 564 MB".into(), "148 MB".into()));
    }
}
