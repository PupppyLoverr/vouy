//! What the panels keep open or closed. The settings remember it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{AnyElement, App, Bounds, Global, Pixels, Stateful, Window, canvas, prelude::*, px};

use vouy_design_core::prefs::Prefs;

use super::{Tips, tool};
use crate::theme::MARK;

#[derive(Default)]
struct Folds {
    /// Sections whose rows are folded away.
    shut: BTreeSet<String>,
    /// Sections that also show their rare settings.
    more: BTreeSet<String>,
}

impl Global for Folds {}

/// Takes what is open and closed from the settings.
pub fn recall(prefs: &Prefs, cx: &mut App) {
    cx.set_global(Folds { shut: prefs.folded.iter().cloned().collect(), more: prefs.detailed.iter().cloned().collect() });
}

/// Writes it into the settings before they are saved.
pub fn keep(prefs: &mut Prefs, cx: &App) {
    if let Some(folds) = cx.try_global::<Folds>() {
        prefs.folded = folds.shut.iter().cloned().collect();
        prefs.detailed = folds.more.iter().cloned().collect();
    }
}

fn flip(set: impl Fn(&mut Folds) -> &mut BTreeSet<String>, name: &str, window: &mut Window, cx: &mut App) {
    let set = set(cx.default_global::<Folds>());
    if !set.remove(name) {
        set.insert(name.into());
    }
    window.refresh();
    let mut prefs = Prefs::load();
    keep(&mut prefs, cx);
    // When this fails the panels still work, and the next change of a setting says why.
    let _ = prefs.save();
}

pub fn is_shut(name: &'static str, cx: &App) -> bool {
    cx.try_global::<Folds>().is_some_and(|f| f.shut.contains(name))
}

pub fn flip_shut(name: &'static str, window: &mut Window, cx: &mut App) {
    flip(|f| &mut f.shut, name, window, cx);
}

/// Whether the rare settings of a section were asked for.
pub fn shows_more(name: &'static str, cx: &App) -> bool {
    cx.try_global::<Folds>().is_some_and(|f| f.more.contains(name))
}

pub fn flip_more(name: &'static str, window: &mut Window, cx: &mut App) {
    flip(|f| &mut f.more, name, window, cx);
}

/// The button that shows the rare settings of a section. `used` says that one of them is set, so that they show anyway.
pub fn more(name: &'static str, used: bool, cx: &App) -> Stateful<gpui::Div> {
    let open = shows_more(name, cx);
    let tip = match (used, open) {
        (true, _) => "These settings are in use",
        (_, true) => "Fewer settings",
        _ => "More settings",
    };
    tool(gpui::ElementId::Name(format!("more-{name}").into()), "sliders", open || used, !used, cx)
        .debug_selector(move || format!("more-{name}"))
        .tip(tip)
        .when(!used, |d| d.on_click(move |_, window, cx| flip_more(name, window, cx)))
}

type Lit = Rc<Cell<bool>>;

thread_local! {
    /// The shell of a field that was laid out last, and whether what it holds has the keyboard.
    static SHELL: RefCell<Option<(Bounds<Pixels>, Lit)>> = const { RefCell::new(None) };
}

/// The line around the shell of a field while the field has the keyboard.
pub(super) fn field_ring(round: f32) -> AnyElement {
    let lit: Lit = Rc::default();
    let seen = lit.clone();
    let place = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
        seen.set(false);
        SHELL.replace(Some((bounds, seen)));
    };
    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        if lit.get() {
            window.paint_quad(gpui::outline(bounds, MARK, gpui::BorderStyle::Solid).corner_radii(px(round)).border_widths(px(1.5)));
        }
    };
    canvas(place, paint).absolute().inset(px(-1.)).into_any_element()
}

/// Called by a field that has the keyboard, to light up the shell around it.
pub(super) fn light_shell(field: Bounds<Pixels>) {
    SHELL.with_borrow(|shell| {
        if let Some((bounds, lit)) = shell
            && bounds.contains(&field.center())
        {
            lit.set(true);
        }
    });
}
