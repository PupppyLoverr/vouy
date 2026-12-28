//! A new empty film, and the format of the film that is open.

use gpui::{App, AppContext, Context, IntoElement, Render, Window, div, prelude::*, px};
use vv_core::edit::COMMON_RATES;
use vv_core::model::SequenceSettings;
use vv_core::{Command, Rate};
use vv_engine::NewProject;

use crate::state::{Page, app};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Look, Phase, answer, form, h, number, property_row, select, v};

/// A format people ask for by name.
pub struct Format {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
}

const fn f(name: &'static str, width: u32, height: u32) -> Format {
    Format { name, width, height }
}

pub const FORMATS: [Format; 8] = [
    f("Wide", 1920, 1080),
    f("Wide, 4K", 3840, 2160),
    f("Tall", 1080, 1920),
    f("Square", 1080, 1080),
    f("Portrait", 1080, 1350),
    f("Cinema", 2048, 858),
    f("Film", 1998, 1080),
    f("Film, 4K", 3996, 2160),
];

/// The index of the listed rate closest to `rate`.
pub fn rate_index(rate: Rate) -> usize {
    let far = |r: Rate| (r.fps() - rate.fps()).abs();
    (0..COMMON_RATES.len()).min_by(|a, b| far(COMMON_RATES[*a].1).total_cmp(&far(COMMON_RATES[*b].1))).unwrap_or(0)
}

pub use crate::names::ratio_name;

/// The settings of an empty film. Its first clip can change them.
pub fn plain() -> SequenceSettings {
    SequenceSettings { width: 1920, height: 1080, rate: Rate::new(24, 1), ..Default::default() }
}

/// Makes an empty film and shows it, without a question.
pub fn open(_: &mut Window, cx: &mut App) {
    app(cx).update(cx, |s, cx| s.run(|s| s.create(NewProject { name: crate::files::UNTITLED.into(), settings: plain() }), |s, _, cx| s.set_page(Page::Editor, cx), cx));
}

/// The format of the open sequence: a named one, or any size.
pub struct FilmForm {
    pub settings: SequenceSettings,
}

impl Render for FilmForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let (width, height) = (self.settings.width, self.settings.height);
        let size = |id: &'static str, value: u32| {
            let me = me.clone();
            number(id, value as f64).range(16., 16384.).step(2.).decimals(0).width(px(72.)).on_change(move |n, phase, _, cx| {
                if phase == Phase::Cancel {
                    return;
                }
                me.update(cx, |s, cx| {
                    // Video formats need even sizes.
                    let n = ((n / 2.).round() * 2.).max(16.) as u32;
                    if id == "width" { s.settings.width = n } else { s.settings.height = n }
                    cx.notify();
                })
            })
        };
        let formats = FORMATS.iter().map(|f| Choose { label: f.name.into(), note: Some(format!("{} \u{d7} {}", f.width, f.height).into()), ..Default::default() }).collect();
        let on = FORMATS.iter().position(|f| (f.width, f.height) == (width, height));
        let rates = COMMON_RATES.iter().map(|(n, _)| Choose::from(format!("{n} fps"))).collect();
        let (one, two) = (me.clone(), me.clone());
        v().gap(px(4.))
            .child(property_row("film-format", "Format").value(
                select("format", formats, on, move |i, _, cx| {
                    one.update(cx, |s, cx| {
                        (s.settings.width, s.settings.height) = (FORMATS[i].width, FORMATS[i].height);
                        cx.notify();
                    })
                })
                .placeholder("Own size")
                .wide(),
            ))
            .child(property_row("film-size", "Size").value(
                h().gap(px(6.))
                    .child(size("width", width))
                    .child(z.label.on(div()).text_color(t.dim).child("\u{d7}"))
                    .child(size("height", height))
                    .child(z.label.number().on(div()).text_color(t.dim).child(ratio_name(width, height))),
            ))
            .child(property_row("film-rate", "Frames").value(
                select("rate", rates, Some(rate_index(self.settings.rate)), move |i, _, cx| {
                    two.update(cx, |s, cx| {
                        s.settings.rate = COMMON_RATES[i].1;
                        cx.notify();
                    })
                })
                .wide(),
            ))
    }
}

/// Size and frames a second of the open sequence, in a sheet.
pub fn open_settings(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let (id, settings) = (s.project.active_sequence, s.sequence().settings.clone());
    // With one sequence, that sequence is the film.
    let title = if s.project.sequences.len() > 1 { format!("Settings of {}", s.sequence().name) } else { "Film settings".into() };
    let view = cx.new(|_| FilmForm { settings });
    let read = view.clone();
    let change = move |_: &mut Window, cx: &mut App| {
        let settings = read.read(cx).settings.clone();
        app(cx).update(cx, |s, cx| _ = s.edit(Command::SetSequenceSettings { id, settings }, cx));
    };
    let answers = vec![answer("Cancel", Look::Soft, |_, _| {}), answer("Change", Look::Primary, change)];
    form(title, "Every cut stays at the same time when the frames change.", Some(view.into()), px(400.), answers, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_have_names() {
        assert_eq!(ratio_name(1920, 1080), "16:9");
        assert_eq!(ratio_name(1080, 1920), "9:16");
        assert_eq!(ratio_name(1080, 1350), "4:5");
        assert_eq!(ratio_name(2048, 858), "2.39:1");
        assert_eq!(ratio_name(1998, 1080), "1.85:1");
    }

    #[test]
    fn formats_have_even_sizes_and_an_empty_film_has_a_listed_rate() {
        for f in &FORMATS {
            assert!(f.width % 2 == 0 && f.height % 2 == 0, "{}", f.name);
        }
        let p = plain();
        assert_eq!(COMMON_RATES[rate_index(p.rate)].1, p.rate);
        assert!(FORMATS.iter().any(|f| (f.width, f.height) == (p.width, p.height)));
        assert_eq!(COMMON_RATES[rate_index(Rate::from_fps(23.98))].0, "23.976");
    }

    #[test]
    fn the_four_shapes_are_formats_with_the_same_name() {
        for (name, width, height) in crate::first::SHAPES {
            assert!(FORMATS.iter().any(|f| (f.name, f.width, f.height) == (name, width, height)), "{name}");
        }
    }
}
