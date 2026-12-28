//! The settings of the captions, in the right side while the tool Words is open (6.6). The rest is in All settings.

use std::collections::HashMap;

use gpui::{App, Context, IntoElement, Render, Window, div, prelude::*, px};
use vv_core::model::{Clip, Content, Track};
use vv_core::registry::FONTS;
use vv_core::{Command, Id, Param, ParamMap, Value};

use super::acts::{copy_for, tracks};
use super::make::languages;
use super::style::{make_button, put_style, span, style_name, value};
use super::text::{caption_text, cut_frame};
use crate::state::{AppEvent, app};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Phase, Scroller, h, number, placeholder, property_row, scroll_area, select, toggle, v};
use crate::{prefs, registry};

const PLACES: [&str; 3] = ["High", "Middle", "Low"];
/// What the export does with the captions, and the words for it.
const EXPORTS: [&str; 4] = ["In the picture", "File, .srt", "Both", "Left out"];
/// What the export keeps from last time.
const KEPT: &str = "export.last";

/// The place of a caption by name, and how far from that edge it is, in percent. The middle has no edge: there it is
/// how far under it.
pub fn place_of(y: f64) -> (usize, f64) {
    if y < 1. / 3. {
        (0, y * 100.)
    } else if y < 2. / 3. {
        (1, (y - 0.5) * 100.)
    } else {
        (2, (1. - y) * 100.)
    }
}

pub fn height_of(place: usize, away: f64) -> f64 {
    let y = match place {
        0 => (away / 100.).min(0.33),
        1 => 0.5 + (away / 100.).clamp(-0.16, 0.16),
        _ => 1. - (away / 100.).min(0.33),
    };
    y.clamp(0., 1.)
}

/// How wide a letter is for its size, on the whole.
const LETTER: f64 = 0.5;

/// How many letters fit in a line of the captions, from their width and their size.
pub fn letters(style: &ParamMap, width: u32) -> f64 {
    let (wrap, size) = (value(style, "wrap").num(), value(style, "size").num().max(1.));
    let room = if wrap > 0. { wrap } else { width as f64 * 0.88 };
    (room / (size * LETTER)).round()
}

fn wrap_for(letters: f64, style: &ParamMap) -> f64 {
    let (least, most) = span("wrap");
    (letters * value(style, "size").num() * LETTER).round().clamp(least, most)
}

/// Where a caption is cut so that no part has more letters than this, as frames of the film.
fn breaks(c: &Clip, most: usize, rate: vv_core::Rate) -> Vec<i64> {
    let Content::Caption { words } = &c.content else { return vec![] };
    let all = caption_text(c).chars().count();
    if all <= most || words.len() < 2 {
        return vec![];
    }
    // Parts of the same length read better than a full one with a rest.
    let parts = all.div_ceil(most.max(1));
    let each = (all as f64 / parts as f64).max(1.);
    let (mut out, mut seen) = (vec![], 0usize);
    for (i, w) in words.iter().enumerate().skip(1) {
        seen += words[i - 1].text.chars().count() + 1;
        let next = w.text.chars().count();
        if (seen + next / 2) as f64 > each * (out.len() + 1) as f64
            && let Some(f) = cut_frame(words, rate.frames(w.start), rate).map(|f| c.start + f).filter(|f| *f > c.start && *f < c.end() && out.last() != Some(f))
        {
            out.push(f);
        }
    }
    out
}

/// Cuts the captions that are longer than so many lines of so many letters. The others stay as they are.
pub fn shorten(t: &Track, sequence: Id, letters: f64, lines: f64, rate: vv_core::Rate) -> Vec<Command> {
    let most = (letters * lines).max(6.) as usize;
    // The left part keeps the id, so the last cut comes first.
    let cuts = t.clips.iter().flat_map(|c| breaks(c, most, rate).into_iter().rev().map(|f| (c.id, f)));
    cuts.map(|(id, frame)| Command::Split { sequence, frame, ids: vec![id] }).collect()
}

/// The most lines a caption of this track has now.
fn lines_now(t: &Track, letters: f64) -> f64 {
    let most = t.clips.iter().map(|c| caption_text(c).chars().count()).max().unwrap_or(1);
    (most as f64 / letters.max(1.)).ceil().clamp(1., 4.)
}

pub struct Side {
    /// How many lines the person allowed, for each track, while the program runs.
    most: HashMap<Id, f64>,
    scroller: Scroller,
}

impl Side {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&app(cx), |_, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Changed { .. } | AppEvent::Opened) {
                cx.notify();
            }
        })
        .detach();
        if let Some(w) = super::current(cx) {
            cx.observe(&w, |_, _, cx| cx.notify()).detach();
        }
        Self { most: HashMap::new(), scroller: Scroller::new() }
    }
}

/// Changes settings of a track of captions, as one step for a whole drag.
fn put(track: Id, label: &str, phase: Phase, cx: &mut App, change: impl FnOnce(&mut ParamMap) -> Vec<Command>) {
    app(cx).update(cx, |s, cx| {
        let Some(mut style) = tracks(s.sequence()).find(|t| t.id == track).map(|t| t.style.clone()) else { return };
        let more = change(&mut style);
        let list = std::iter::once(put_style(track, style)).chain(more).collect();
        s.slide(label, list, phase, cx).ok();
    });
}

fn set(track: Id, label: &'static str, key: &'static str, v: impl Into<Value>, phase: Phase, cx: &mut App) {
    let v = v.into();
    put(track, label, phase, cx, |style| {
        style.insert(key.into(), Param::from(v));
        vec![]
    });
}

fn export_now(cx: &App) -> usize {
    let kept: serde_json::Value = prefs::get(cx).note(KEPT).unwrap_or_default();
    let burn = kept["burn"].as_bool().unwrap_or(true);
    let files = kept["caption_files"].as_array().is_some_and(|f| !f.is_empty());
    match (burn, files) {
        (true, false) => 0,
        (false, true) => 1,
        (true, true) => 2,
        (false, false) => 3,
    }
}

fn set_export(i: usize, cx: &mut App) {
    let mut kept: serde_json::Value = prefs::get(cx).note(KEPT).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    kept["burn"] = (i == 0 || i == 2).into();
    let files = kept["caption_files"].as_array().filter(|f| !f.is_empty()).cloned();
    kept["caption_files"] = if i == 1 || i == 2 { files.unwrap_or_else(|| vec!["srt".into()]).into() } else { serde_json::json!([]) };
    prefs::set(cx, |p| p.remember(KEPT, kept));
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let z = *Sizes::get(cx);
        let s = app(cx).read(cx);
        let q = s.sequence().clone();
        let track = super::track_now(cx).and_then(|id| tracks(&q).find(|t| t.id == id).cloned());
        let said = track.as_ref().map_or(Some(("Captions".into(), "None yet".into())), |t| {
            let n = t.clips.len();
            let lines = if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
            Some(("Captions".into(), format!("{}, {lines}, {}", t.name, style_name(&t.style)).into()))
        });
        if registry::chosen("words", cx) != said {
            cx.defer(move |cx| registry::set_chosen("words", said, cx));
        }
        let Some(t) = track else {
            return div().child(placeholder("The film has no captions yet.", Some(make_button().into_any_element()), cx)).into_any_element();
        };
        let (id, rate, sequence) = (t.id, q.settings.rate, q.id);
        let style = t.style.clone();
        let font = value(&style, "font").text();
        let size = value(&style, "size").num();
        let (low, high) = span("size");
        let place = value(&style, "place").point();
        let (at, away) = place_of(place[1]);
        let fit = letters(&style, q.settings.width);
        let most = self.most.get(&id).copied().unwrap_or_else(|| lines_now(&t, fit));
        let lit = value(&style, "highlight").text() != "none";
        let me = cx.entity();

        let fonts = select("font", FONTS.iter().map(|f| Choose::from(*f)).collect(), FONTS.iter().position(|f| *f == font), move |i, _, cx| {
            set(id, "Change the font", "font", FONTS[i], Phase::Done, cx)
        });
        let places = select("place", PLACES.iter().map(|p| Choose::from(*p)).collect(), Some(at), move |i, _, cx| {
            let y = height_of(i, if i == 1 { 0. } else { 14. });
            set(id, "Change the place", "place", [place[0], y], Phase::Done, cx)
        });
        let edge = number("away", away).range(if at == 1 { -16. } else { 0. }, if at == 1 { 16. } else { 33. }).decimals(0).unit("%").on_change(move |n, p, _, cx| {
            set(id, "Change the place", "place", [place[0], height_of(at, n)], p, cx)
        });
        let (a, b) = (me.clone(), t.clone());
        let lines = number("lines", most).range(1., 4.).decimals(0).on_change(move |n, p, _, cx| {
            let list = shorten(&b, sequence, fit, n, rate);
            a.update(cx, |s, _| _ = s.most.insert(id, n));
            app(cx).update(cx, |s, cx| {
                // Nothing to cut is nothing to undo.
                if !list.is_empty() || p != Phase::Done {
                    s.slide("Change the lines at most", list, p, cx).ok();
                } else {
                    s.end_slide(cx);
                }
            });
        });
        let c = t.clone();
        let width = number("letters", fit).range(8., 90.).decimals(0).on_change(move |n, p, _, cx| {
            put(id, "Change the letters in a line", p, cx, |style| {
                style.insert("wrap".into(), Param::from(wrap_for(n, style)));
                shorten(&c, sequence, n, most, rate)
            });
        });
        let others: Vec<Choose> = languages().iter().filter(|l| !tracks(&q).any(|t| t.name == l.1)).map(|l| Choose::from(l.1)).collect();
        let names: Vec<_> = others.iter().map(|c| c.label.clone()).collect();
        let another = select("another", others, None, move |i, _, cx| {
            if let Some(new) = copy_for(id, &names[i], cx) {
                super::show_track(new, cx);
            }
        });
        let rows = [
            property_row("font", "Font").value(fonts),
            property_row("size", "Size").value(number("size", size).range(low.max(12.), high.min(300.)).decimals(0).unit("px").on_change(move |n, p, _, cx| set(id, "Change the size", "size", n, p, cx))),
            property_row("place", "Place").value(h().gap(px(4.)).child(places).child(edge)),
            property_row("lines", "Lines at most").value(lines),
            property_row("letters", "Letters in a line").value(width),
            property_row("lit", "Words light up as spoken").value(div().pr(px(6.)).child(toggle("lit", lit).on_change(move |on, _, cx| {
                set(id, "Light up the words", "highlight", if on { "word" } else { "none" }, Phase::Done, cx)
            }))),
            property_row("export", "In the export").value(select("export", EXPORTS.iter().map(|e| Choose::from(*e)).collect(), Some(export_now(cx)), |i, window, cx| {
                set_export(i, cx);
                window.refresh();
            })),
            property_row("another", "Another language").value(another.placeholder("Add")),
        ];
        // Numbers and choices have room of 6 around their words, so the column stands out by it.
        let list = v().pl(px(8.)).pr(px(2.)).pt(z.gap_rows).children(rows);
        div().h_full().mx(px(-8.)).child(scroll_area("caption-rows").track(&self.scroller).on(Theme::get(cx).stage).child(list)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::CaptionLine;
    use vv_core::{Project, captions};

    #[test]
    fn a_place_is_a_name_and_a_distance() {
        assert_eq!(place_of(0.86).0, 2);
        assert!((place_of(0.86).1 - 14.).abs() < 1e-9);
        for y in [0.05, 0.3, 0.45, 0.5, 0.6, 0.7, 0.88, 1.] {
            let (i, away) = place_of(y);
            assert!((height_of(i, away) - y).abs() < 1e-9, "{y}");
        }
    }

    #[test]
    fn only_captions_that_are_too_long_are_cut() {
        let mut p = Project::new("Film");
        let s = p.active_sequence;
        let text = "all of this was made in a small room above the harbour while it rained outside";
        let line = |start, text: &str| CaptionLine { start, duration: 100, text: text.into(), words: vec![] };
        let c = Command::SetCaptions { sequence: s, track: None, name: None, lines: vec![line(0, text), line(100, "and then")], style: captions::style(false) };
        vv_core::ops::apply(&mut p, &c).unwrap();
        let t = tracks(p.active()).next().unwrap().clone();
        assert!(shorten(&t, s, 42., 2., p.active().settings.rate).is_empty(), "it fits in two lines");
        for c in shorten(&t, s, 28., 1., p.active().settings.rate) {
            vv_core::ops::apply(&mut p, &c).unwrap();
        }
        let now: Vec<String> = tracks(p.active()).next().unwrap().clips.iter().map(|c| caption_text(c)).collect();
        assert_eq!(now.join(" "), format!("{text} and then"), "no word is lost");
        assert!(now.len() >= 4 && now.iter().all(|c| c.chars().count() <= 34), "{now:?}");
    }

    #[test]
    fn letters_in_a_line_and_width_are_the_same_thing() {
        let mut style = captions::style(false);
        style.insert("wrap".into(), Param::from(wrap_for(36., &style)));
        assert_eq!(letters(&style, 1920), 36.);
    }
}
