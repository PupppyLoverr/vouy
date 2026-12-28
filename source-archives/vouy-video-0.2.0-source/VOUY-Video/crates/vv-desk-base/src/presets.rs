//! Effects the user saved with their settings. The effects panel lists them too.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use vv_core::ParamMap;

use crate::prefs;

const NOTE: &str = "effect_presets";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub params: ParamMap,
    /// The effects that follow the first one, where a whole row was saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<(String, ParamMap)>,
}

/// Set anew when a preset was saved or removed. Lists of presets observe it.
pub struct Changed;

impl Global for Changed {}

pub fn all(cx: &App) -> Vec<Preset> {
    prefs::get(cx).note(NOTE).unwrap_or_default()
}

/// Puts a preset in a list. One with the same name and kind is replaced.
fn put(list: &mut Vec<Preset>, new: Preset) {
    match list.iter_mut().find(|p| p.name == new.name && p.kind == new.kind) {
        Some(p) => *p = new,
        None => list.push(new),
    }
    list.sort_by_key(|p| p.name.to_lowercase());
}

pub fn save(new: Preset, cx: &mut App) {
    let mut list = all(cx);
    put(&mut list, new);
    prefs::set(cx, |p| p.remember(NOTE, list));
    cx.set_global(Changed);
}

pub fn remove(name: &str, kind: &str, cx: &mut App) {
    let mut list = all(cx);
    list.retain(|p| p.name != name || p.kind != kind);
    prefs::set(cx, |p| p.remember(NOTE, list));
    cx.set_global(Changed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::{Ease, Param};

    #[test]
    fn presets_keep_keyframes_and_replace_their_namesake() {
        let mut radius = Param::from(4.0);
        radius.set_key(0, 0.0.into(), Some(Ease::EaseOut));
        radius.set_key(12, 40.0.into(), None);
        let made = |v: Param| Preset { name: "Dream".into(), kind: "gaussian_blur".into(), params: ParamMap::from([("radius".to_string(), v)]), more: vec![] };
        let mut list = vec![Preset { name: "zoom".into(), kind: "radial_blur".into(), params: ParamMap::new(), more: vec![] }];
        put(&mut list, made(8.0.into()));
        put(&mut list, made(radius.clone()));
        assert_eq!(list.len(), 2);
        let back: Vec<Preset> = serde_json::from_value(serde_json::to_value(&list).unwrap()).unwrap();
        assert_eq!(back[0].params["radius"], radius);
    }
}
