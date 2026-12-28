//! The first minute: what stands in the picture while the film is empty (8.1).

use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px};
use vv_core::Command;

use crate::edits::format_name;
use crate::state::{AppState, app};
use crate::theme::{R_POP, Sizes, Theme};
use crate::ui::{button, choice, segmented, v};

/// The shapes to choose from in an empty film: name, width, height.
pub const SHAPES: [(&str, u32, u32); 4] = [("Wide", 1920, 1080), ("Tall", 1080, 1920), ("Square", 1080, 1080), ("Cinema", 2048, 858)];

/// The shape a size belongs to, at any resolution.
pub fn shape_of(width: u32, height: u32) -> Option<usize> {
    let ratio = |w: u32, h: u32| w as f64 / h.max(1) as f64;
    SHAPES.iter().position(|(_, w, h)| (ratio(*w, *h) - ratio(width, height)).abs() < 0.01)
}

/// The two lines in the picture: the format, and what happens to it.
pub fn lines(s: &AppState) -> (String, &'static str) {
    let f = &s.sequence().settings;
    let chosen = s.first_format != (f.width, f.height, f.rate);
    (format_name(f.width, f.height, f.rate), if chosen { "The film keeps this shape." } else { "Your first clip can change this." })
}

/// What the button says once there is footage and still no clip.
pub fn put_all(files: usize) -> Option<String> {
    match files {
        0 => None,
        1 => Some("Put it in the film".into()),
        2 => Some("Put both in the film".into()),
        n => Some(format!("Put all {n} in the film")),
    }
}

pub struct First;

impl First {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Self
    }
}

impl Render for First {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let s = app(cx).read(cx);
        let ((format, note), f) = (lines(s), &s.sequence().settings);
        // A shape that is none of the four, from the settings of the film, marks none of them.
        let on = shape_of(f.width, f.height).unwrap_or(SHAPES.len());
        let put = put_all(s.project.media.len());
        v().flex_none()
            .items_center()
            // The picture is black in the light look too. There the words stand on a card, or the focus ring would not show.
            .when(!t.dark, |d| d.px(px(32.)).py(px(24.)).rounded(R_POP).bg(t.bg))
            .text_color(t.text)
            .child(z.display.on(div()).whitespace_nowrap().child(format))
            .child(z.body.on(div()).mt(px(4.)).text_color(t.dim).child(note))
            .child(div().mt(px(20.)).child(segmented("shape", SHAPES.iter().map(|s| choice(s.0)).collect(), on, |i, _, cx| {
                app(cx).update(cx, |s, cx| {
                    let mut settings = s.sequence().settings.clone();
                    (settings.width, settings.height) = (SHAPES[i].1, SHAPES[i].2);
                    s.edit(Command::SetSequenceSettings { id: s.project.active_sequence, settings }, cx);
                })
            })))
            .children(put.map(|label| {
                div().mt(px(16.)).child(button("put-all", label).primary().key("Enter").on_click(|_, _, cx| app(cx).update(cx, |s, cx| s.place_first(cx))))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_is_known_at_any_size() {
        let name = |w, h| shape_of(w, h).map(|i| SHAPES[i].0);
        assert_eq!(name(3840, 2160), Some("Wide"));
        assert_eq!(name(720, 1280), Some("Tall"));
        assert_eq!(name(2048, 858), Some("Cinema"));
        assert_eq!(name(1080, 1350), None);
    }

    /// 8.1: one invitation to add footage on the whole screen, and no word "script" anywhere on it.
    #[test]
    fn an_empty_film_invites_once_and_never_says_script() {
        let read = |p: &str| {
            let text = std::fs::read_to_string(format!("{}/../{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            // What is written in quotes, without comments and tests.
            let code = text.split("#[cfg(test)]").next().unwrap().to_string();
            let code: String = code.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            code.split('"').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>()
        };
        let here = read("vv-desk-start/src/first.rs");
        assert!(!here.is_empty());
        for w in &here {
            let w = w.to_lowercase();
            assert!(!w.contains("script") && !w.contains("drop") && !w.contains("footage") && !w.contains("add "), "{w}");
        }
        assert_eq!(put_all(0), None, "nothing to put in an empty film");
        let list = read("vv-desk-lists/src/footage/mod.rs");
        assert_eq!(list.iter().filter(|w| *w == "Drop footage here").count(), 1);
        for f in ["vv-desk-lists/src/footage/mod.rs", "vv-desk-bottom/src/field.rs", "vv-desk-bottom/src/words.rs", "vv-desk-picture/src/monitor.rs", "vv-desk-details/src/inspector/film.rs"] {
            if !std::path::Path::new(&format!("{}/../{f}", env!("CARGO_MANIFEST_DIR"))).exists() {
                continue;
            }
            let words = read(f);
            assert!(words.iter().all(|w| !w.to_lowercase().contains("script") || w.contains("transcript")), "{f}");
            if !f.contains("footage") {
                assert!(words.iter().all(|w| !w.contains("Drop footage")), "{f}");
            }
        }
    }
}
