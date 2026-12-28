//! Makes the rows of a list one stop for Tab. The arrows go through them.

use eframe::egui;
use egui::{Context, EventFilter, Id, Key, Modifiers, Sense};

#[derive(Clone, Default)]
struct Walk {
    rows: Vec<Id>,
    /// The row that Tab comes to.
    stop: Option<Id>,
    /// The row of the place that is open.
    here: Option<Id>,
}

fn open() -> Id {
    Id::unique("the list that is walked")
}

fn saved(name: &str) -> Id {
    Id::unique(("walk", name))
}

/// Everything drawn in `add` with `sense` is one list.
pub fn walk<R>(ctx: &Context, name: &str, add: impl FnOnce() -> R) -> R {
    let before = ctx.data(|d| d.get_temp::<Walk>(saved(name))).unwrap_or_default();
    let focused = ctx.memory(|m| m.focused());
    let at = focused.and_then(|id| before.rows.iter().position(|row| *row == id));
    let mut stop = before.stop.filter(|stop| before.rows.contains(stop)).or(before.here);
    if let Some(at) = at {
        let filter = EventFilter { vertical_arrows: true, ..Default::default() };
        ctx.memory_mut(|m| m.set_focus_lock_filter(before.rows[at], filter));
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let last = before.rows.len() - 1;
        let to = if pressed(Key::ArrowDown) {
            (at + 1).min(last)
        } else if pressed(Key::ArrowUp) {
            at.saturating_sub(1)
        } else if pressed(Key::Home) {
            0
        } else if pressed(Key::End) {
            last
        } else {
            at
        };
        stop = Some(before.rows[to]);
        if to != at {
            super::back::bring(ctx, before.rows[to]);
        }
    } else if before.here != before.stop && focused.is_none() {
        stop = before.here.or(stop);
    }
    let first = stop.or(before.rows.first().copied());
    let now = Walk { rows: Vec::new(), stop: first, here: None };
    ctx.data_mut(|d| d.insert_temp(open(), Some(now)));
    let inner = add();
    let done = ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Option<Walk>>(open())));
    ctx.data_mut(|d| d.insert_temp(saved(name), done.unwrap_or_default()));
    inner
}

/// How a row takes part. Outside of a list it is a stop of its own.
pub fn sense(ctx: &Context, id: Id, here: bool) -> Sense {
    ctx.data_mut(|d| {
        let Some(walk) = d.get_temp_mut_or_default::<Option<Walk>>(open()) else { return Sense::click() };
        walk.rows.push(id);
        if here {
            walk.here = Some(id);
        }
        if walk.stop.is_none_or(|stop| stop == id) { Sense::click() } else { Sense::CLICK }
    })
}
