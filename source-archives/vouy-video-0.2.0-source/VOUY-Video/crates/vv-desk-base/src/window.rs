//! What every part may ask of the window: show one of its views, the picture on the whole screen, the history, the
//! end. And two small things regions use to stand in the one frame: several old views side by side, and the mark.

use gpui::{AnyView, App, AppContext, Bounds, Context, IntoElement, Render, SharedString, Window, canvas, div, point, prelude::*, px};

use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Item, item};
use crate::{popovers, registry};

const QUALITIES: [(&str, f32); 4] = [("Automatic", 0.), ("Full", 1.), ("Half", 0.5), ("Quarter", 0.25)];

/// The preview quality menu, also used by the monitor.
pub fn quality_items(cx: &App) -> Vec<Item> {
    let now = transport(cx).read(cx).quality;
    QUALITIES
        .iter()
        .map(|(name, q)| item(*name, move |_, cx| transport(cx).update(cx, |t, cx| t.set_quality(*q, cx))).checked((now - q).abs() < 0.01).into())
        .collect()
}

/// Where a view of 0.1.0 stands in the one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A list of the left side.
    List(&'static str),
    /// A tool in the place of the timeline.
    Tool(&'static str),
    /// The right side.
    Right,
    /// A page of the settings.
    Settings(&'static str),
    /// Always there: the picture, the timeline.
    Fixed,
}

/// Every view of 0.1.0, by the id its region registered it with, and where the one frame shows it. A view that
/// stands in two places is listed with the first one; `show_panel` knows the other.
pub const PLACES: [(&str, Place); 18] = [
    ("captions", Place::List("captions")),
    ("colour", Place::Tool("colour")),
    ("connections", Place::Settings("connections")),
    ("effects", Place::List("effects")),
    ("export", Place::Tool("export")),
    ("inspector", Place::Right),
    ("keyframes", Place::Tool("movement")),
    ("layers", Place::Tool("movement")),
    ("library", Place::List("titles")),
    ("looks", Place::List("looks")),
    ("media", Place::List("footage")),
    ("meters", Place::Tool("sound")),
    ("mixer", Place::Tool("sound")),
    ("monitor", Place::Fixed),
    ("queue", Place::Tool("export")),
    ("scopes", Place::Tool("colour")),
    ("sound", Place::List("sound")),
    ("timeline", Place::Fixed),
];

/// Where a view of 0.1.0 is now.
pub fn place_of(id: &str) -> Option<Place> {
    PLACES.iter().find(|p| p.0 == id).map(|p| p.1)
}

/// Brings a view of 0.1.0 into sight, wherever the one frame holds it.
pub fn show_panel(id: &str, cx: &mut App) {
    let Some(place) = place_of(id) else { return };
    let state = app(cx);
    let now = state.read(cx).frame.clone();
    let tool = now.tool.as_deref();
    match place {
        // The library and the captions also stand in a tool. While that is open they are in sight already.
        Place::List(_) if (id == "library" && tool == Some("library")) || (id == "captions" && tool == Some("words")) => {}
        Place::List(list) => state.update(cx, |s, cx| s.show_list(list, cx)),
        Place::Tool(tool) => state.update(cx, |s, cx| s.show_tool(tool, cx)),
        Place::Right => state.update(cx, |s, cx| s.show_side(false, cx)),
        Place::Settings(page) => {
            if let Some(window) = cx.active_window() {
                cx.defer(move |cx| _ = window.update(cx, |_, window, cx| crate::asks::settings::open(Some(page), window, cx)));
            }
        }
        Place::Fixed => {}
    }
    let id = SharedString::from(id.to_string());
    state.update(cx, |s, cx| s.set_area(id, cx));
}

// NEXT: goes with the command "Reset the panels of this workspace" in `commands.rs`. There is nothing to reset.
pub fn reset_layout(cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.maximised = None;
        s.set_timeline_height(None, cx);
    });
}

/// Shows only the picture, on the whole screen, or goes back.
pub fn toggle_cinema(window: &mut Window, cx: &mut App) {
    let on = app(cx).update(cx, |s, cx| {
        s.cinema = !s.cinema;
        cx.notify();
        s.cinema
    });
    if window.is_fullscreen() != on {
        window.toggle_fullscreen();
    }
}

pub fn open_history(window: &mut Window, cx: &mut App) {
    let size = window.viewport_size();
    let at = Bounds::new(point(size.width - px(420.), px(6.)), gpui::size(px(120.), px(28.)));
    popovers::open_history(at, window, cx);
}

pub fn quit(cx: &mut App) {
    crate::agents::stop(cx);
    crate::prefs::save(cx);
    cx.quit();
}

/// Views of 0.1.0 side by side, each with the share of the width it gets. A view that has no bar of its own gets
/// its name above it.
struct Beside(Vec<(&'static str, f32)>);

impl Render for Beside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let parts: Vec<_> = self.0.iter().filter_map(|(id, share)| Some((registry::def(id, cx)?, *share, registry::view(id, window, cx)?))).collect();
        div().size_full().flex().gap(px(1.)).bg(t.line).children(parts.into_iter().map(|(def, share, view)| {
            let mut part = div().h_full().min_w_0().flex().flex_col().bg(t.bg);
            part.style().flex_grow = Some(share);
            part.style().flex_shrink = Some(1.);
            part.style().flex_basis = Some(px(0.).into());
            part.when(!def.bare, |d| d.child(s.label.on(div()).flex_none().px(px(12.)).pt(px(6.)).text_color(t.dim).child(def.name)))
                .child(div().flex_1().min_h_0().child(view))
        }))
    }
}

/// Makes one view of several of 0.1.0, for a tool that holds more than one. Until each tool has its own view.
pub fn beside(parts: &[(&'static str, f32)], cx: &mut App) -> AnyView {
    let parts = parts.to_vec();
    cx.new(|_| Beside(parts)).into()
}

/// A view of 0.1.0 by its id, for the list or the tool of the frame that it fills until that has its own.
pub fn old(id: &'static str, window: &mut Window, cx: &mut App) -> AnyView {
    registry::view(id, window, cx).unwrap_or_else(|| beside(&[], cx))
}

/// The head of a tool that works on what is selected: its name.
pub fn on_selection(cx: &App) -> registry::ToolHead {
    let (kind, name, _) = app(cx).read(cx).selected();
    registry::ToolHead { on: if kind == registry::Selected::Nothing { Default::default() } else { name.into() }, facts: Default::default() }
}

/// The sign of V-O-U-Y, 17 by 15.
pub fn mark(t: &Theme) -> impl IntoElement {
    let on = t.text;
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let at = |x: f32, y: f32| point(b.left() + b.size.width * x, b.top() + b.size.height * y);
            let mut p = gpui::PathBuilder::fill();
            p.move_to(at(0.0, 0.0));
            p.line_to(at(0.36, 0.0));
            p.line_to(at(0.5, 0.6));
            p.line_to(at(0.64, 0.0));
            p.line_to(at(1.0, 0.0));
            p.line_to(at(0.64, 1.0));
            p.line_to(at(0.36, 1.0));
            p.close();
            if let Ok(p) = p.build() {
                window.paint_path(p, on);
            }
        },
    )
    .flex_none()
    .w(px(17.))
    .h(px(15.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_old_view_has_a_place() {
        for id in crate::layout::PLACED {
            assert!(place_of(id).is_some(), "{id} has no place in the frame");
        }
        // A view that is gone keeps its place, so that a command that asks for it still leads there.
        assert_eq!(place_of("media"), Some(Place::List("footage")));
        assert_eq!(place_of("nowhere"), None);
    }
}
