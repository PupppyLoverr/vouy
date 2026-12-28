//! The favourites, the person's own files, and what was used last. They are kept with the settings, for every film.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui::App;
use serde::{Deserialize, Serialize};

use crate::prefs;

/// Things of the library: titles, templates, music, sounds, own files.
const LIBRARY: &str = "library.favourites";
const OWN: &str = "library.own";
/// Effects, transitions, moves and drawn things.
const EFFECTS: &str = "effects";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    stars: BTreeSet<String>,
    /// The ones used last, the newest first.
    recent: Vec<String>,
}

fn kept(cx: &App) -> Kept {
    prefs::get(cx).note(EFFECTS).unwrap_or_default()
}

pub fn all(cx: &App) -> BTreeSet<String> {
    let mut all: BTreeSet<String> = prefs::get(cx).note(LIBRARY).unwrap_or_default();
    all.extend(kept(cx).stars);
    all
}

/// Makes a thing a favourite, or takes it back.
pub fn turn(id: &str, cx: &mut App) {
    let on = !all(cx).contains(id);
    let mut k = kept(cx);
    let mut library: BTreeSet<String> = prefs::get(cx).note(LIBRARY).unwrap_or_default();
    k.stars.remove(id);
    library.remove(id);
    if on {
        if vv_engine::library::asset(id).is_some() || id.starts_with('/') { library.insert(id.into()) } else { k.stars.insert(id.into()) };
    }
    prefs::set(cx, move |p| {
        p.remember(EFFECTS, k);
        p.remember(LIBRARY, library);
    });
}

pub fn recent(cx: &App) -> Vec<String> {
    kept(cx).recent
}

pub fn used(id: &str, cx: &mut App) {
    let mut k = kept(cx);
    k.recent.retain(|x| x != id);
    k.recent.insert(0, id.into());
    k.recent.truncate(24);
    prefs::set(cx, move |p| p.remember(EFFECTS, k));
}

pub fn own(cx: &App) -> Vec<PathBuf> {
    prefs::get(cx).note(OWN).unwrap_or_default()
}

pub fn set_own(own: Vec<PathBuf>, cx: &mut App) {
    prefs::set(cx, move |p| p.remember(OWN, own));
}
