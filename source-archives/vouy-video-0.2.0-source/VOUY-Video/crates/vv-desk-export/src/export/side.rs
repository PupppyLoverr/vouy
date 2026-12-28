//! The right side while Export is open: the facts of the film.

use gpui::{AnyElement, App, Context, IntoElement, Render, Window, div, prelude::*};
use vv_core::model::{ColorMode, Sequence};

use crate::registry::set_chosen;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{fact_type, property_row, v};

pub struct Side;

impl Side {
    pub fn new(cx: &mut Context<Self>) -> Self {
        name(cx);
        cx.observe(&app(cx), |_, _, cx| {
            name(cx);
            cx.notify();
        })
        .detach();
        Side
    }
}

/// These are the facts of the film, also while a clip is selected.
fn name(cx: &mut App) {
    let film = app(cx).read(cx).project.name.clone();
    set_chosen("export", Some((film.into(), "Film settings".into())), cx);
}

fn facts(q: &Sequence) -> Vec<(&'static str, String)> {
    let set = &q.settings;
    let groups = q.groups().iter().filter(|g| !g.1.is_empty()).count();
    let tracks = match (q.tracks.len(), groups) {
        (n, g) if g > 1 => format!("{n} in {g} groups"),
        (n, _) => n.to_string(),
    };
    let colour = match set.color {
        ColorMode::Rec709 => "Rec. 709",
        ColorMode::Hdr10 => "HDR10",
        ColorMode::Hlg => "HLG",
    };
    let mut all = vec![
        ("Length", set.rate.timecode(q.duration())),
        ("Picture", format!("{} \u{d7} {}", set.width, set.height)),
        ("Frames", crate::names::fps_name(set.rate)),
        ("Colour", colour.into()),
        ("Tracks", tracks),
    ];
    if !q.scenes.is_empty() {
        all.push(("Scenes", q.scenes.len().to_string()));
    }
    all
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let q = app(cx).read(cx).sequence().clone();
        let rows: Vec<AnyElement> = facts(&q)
            .into_iter()
            .map(|(name, fact)| property_row(name, name).value(fact_type(&fact, s.body).on(div()).text_color(t.text).child(fact)).into_any_element())
            .collect();
        v().w_full().children(rows)
    }
}
