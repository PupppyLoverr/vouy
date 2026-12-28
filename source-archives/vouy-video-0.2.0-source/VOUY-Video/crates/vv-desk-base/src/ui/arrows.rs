//! The arrow keys on a thing that is dragged in two directions: a wheel, a point of a curve, a line on the picture.

use gpui::{Action, App, KeyBinding, actions};

use super::try_bind;

/// Added to [`super::control_context`] by a control that takes [`Arrow`].
pub const ARROWS: &str = "Arrows";

/// One press: how many steps to the right and up. Shift makes it ten, Ctrl a tenth, as [`super::stride`] says.
#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = arrows, no_json)]
pub struct Arrow {
    pub x: f64,
    pub y: f64,
}

actions!(arrows, [
    /// Backspace sets the thing back.
    ArrowBack,
    /// Delete takes out what is picked.
    ArrowRemove,
    /// Insert puts one more in.
    ArrowAdd,
    /// Enter picks the next one.
    ArrowNext
]);

pub(super) fn bind_keys(cx: &mut App) {
    let on = Some(ARROWS);
    let ways = [("left", -1., 0.), ("right", 1., 0.), ("up", 0., 1.), ("down", 0., -1.)];
    let strides = [("", 1.), ("shift-", 10.), ("ctrl-", 0.1), ("alt-", 0.1)];
    let arrows = strides.iter().flat_map(|(held, by)| ways.iter().map(move |(key, x, y)| (format!("{held}{key}"), Arrow { x: x * by, y: y * by })));
    let mut keys: Vec<KeyBinding> = arrows.filter_map(|(keys, go)| try_bind(&keys, go, on, cx)).collect();
    keys.extend([
        KeyBinding::new("backspace", ArrowBack, on),
        KeyBinding::new("delete", ArrowRemove, on),
        KeyBinding::new("insert", ArrowAdd, on),
        KeyBinding::new("enter", ArrowNext, on),
    ]);
    cx.bind_keys(keys);
}
