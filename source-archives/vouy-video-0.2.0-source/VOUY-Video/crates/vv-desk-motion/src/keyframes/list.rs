//! The list beside the lanes: the layers, and under each its settings with their values.

use gpui::{App, Context, IntoElement, MouseButton, MouseDownEvent, SharedString, div, prelude::*, px};
use vv_core::Id;
use vv_core::model::Clip;

use super::keys::{self, Line};
use super::view::LINE;
use super::{At, Chosen, Keyframes, add_menu, choose, chosen, clear, fields, layer, lead, toggle_here, whole};
use crate::state::{app, transport};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{Item, Place, h, icon, icon_button, item, open_menu, v};

/// How far the settings stand in under their layer.
const IN: f32 = 26.;

fn keyframes(n: usize) -> String {
    if n == 1 { "1 keyframe".into() } else { format!("{n} keyframes") }
}

/// "title", or while it is folded "shape, 2 keyframes".
fn fact(kind: &str, keys: usize, open: bool) -> SharedString {
    if open || keys == 0 { kind.to_string().into() } else { format!("{kind}, {}", keyframes(keys)).into() }
}

/// What the last line of a list that is cut says: how many rows lie below it.
pub fn left(rows: usize, y: f32, room: f32) -> usize {
    rows.saturating_sub(((y + room) / LINE + 0.01) as usize)
}

impl Keyframes {
    pub(super) fn names(&mut self, lines: &[Line], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let w = super::work::work(cx);
        let (room, on, first) = (self.room(lines.len()), layer(cx), lead(cx));
        let fits = lines.len() as f32 * LINE <= room;
        let from = (self.y / LINE) as usize;
        let to = (((self.y + room) / LINE).ceil() as usize).min(lines.len());
        // Only what is in view is made.
        let shown: Vec<_> = lines.iter().enumerate().take(to).skip(from).map(|(i, l)| {
            let el = match (l, w.find(l.clip())) {
                (Line::Layer { clip, name, kind, keys, open }, Some(c)) => {
                    let held = on == Some(*clip) && (first.is_none() || whole(cx));
                    self.layer_line(c, name, fact(kind, *keys, *open), *open, held, cx).into_any_element()
                }
                (Line::Setting { clip, path, name, .. }, Some(c)) => self.setting_line(c, *clip, path, name, first.as_ref(), cx).into_any_element(),
                _ => div().into_any_element(),
            };
            div().absolute().left_0().right_0().top(px(i as f32 * LINE - self.y)).h(px(LINE)).child(el)
        }).collect();
        let below = left(lines.len(), self.y, room);
        let count = below + if fits || below == 0 { w.more } else { 0 };
        let more = (!fits || w.more > 0).then(|| {
            let says: SharedString = match (below, w.more) {
                (0, 0) => "End of the list".into(),
                (0, n) => format!("{n} more clips are selected").into(),
                _ => format!("{count} more").into(),
            };
            z.body.on(h()).id("more").h(px(LINE)).pl(px(IN + 8.)).rounded(R_BTN).text_color(t.dim).hover(|s| s.bg(t.raise)).child(says).on_click(cx.listener(move |k, _, _, cx| {
                // The next rows, or the first ones again from the end.
                k.y = if below == 0 { 0. } else { k.y + (room - LINE).max(LINE) };
                cx.notify();
            }))
        });
        v().flex_none()
            .w(px(self.names - 8.))
            .h_full()
            .child(div().flex_none().h(px(self.ruler)))
            .child(
                div()
                    .id("names")
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(px(room.min(lines.len() as f32 * LINE)))
                    .overflow_hidden()
                    .children(shown)
                    .on_scroll(cx.listener(|k, e, _, cx| k.wheel(e, true, cx))),
            )
            .children(more)
    }

    fn layer_line(&self, c: &Clip, name: &str, fact: SharedString, open: bool, held: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let id = c.id;
        let on = layer(cx) == Some(id);
        let ink = if c.enabled { t.text } else { t.faint };
        let plus = icon_button(SharedString::from(format!("plus-{id}")), "plus").tip("Animate another setting").on_open(move |b, window, cx| add_menu(Some(id), Place::Below(b), window, cx));
        let dots = icon_button(SharedString::from(format!("dots-{id}")), "dots").tip("More for this layer").on_open(move |b, window, cx| {
            hold(id, cx);
            let items = layer_items(id, cx);
            open_menu(Place::BelowEnd(b), items, window, cx);
        });
        z.body
            .on(h())
            .id(SharedString::from(format!("layer-{id}")))
            .group("line")
            .size_full()
            .pl(px(4.))
            .gap(px(4.))
            .rounded(R_BTN)
            .when(held, |d| d.bg(t.raise))
            .when(!held, |d| d.hover(|s| s.bg(t.raise)))
            .child(
                h().id("fold").flex_none().size(px(20.)).justify_center().rounded(R_BTN).hover(|s| s.bg(t.hover)).child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., t.dim)).on_click(
                    cx.listener(move |k, _, _, cx| {
                        cx.stop_propagation();
                        k.open.insert(id, !open);
                        cx.notify();
                    }),
                ),
            )
            .child(z.body.medium().on(div()).min_w_0().truncate().text_color(ink).child(name.to_string()))
            .child(div().flex_1().min_w(px(30.)).truncate().text_color(t.dim).child(fact))
            .when(!c.enabled, |d| d.child(icon("eye-off", 14., t.faint)))
            .child(h().flex_none().when(!on, |d| d.invisible().group_hover("line", |s| s.visible())).child(plus).child(dots))
            .on_click(cx.listener(move |k, _, window, cx| {
                window.focus(&k.focus, cx);
                k.open.insert(id, true);
                cx.defer(move |cx| choose(Chosen { layer: Some(id), ..Default::default() }, cx));
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                hold(id, cx);
                let items = layer_items(id, cx);
                open_menu(Place::At(e.position), items, window, cx);
            })
    }

    fn setting_line(&self, c: &Clip, clip: Id, path: &str, name: &str, first: Option<&(Id, String)>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let w = super::work::work(cx);
        let s = app(cx).read(cx);
        let (at, fps) = (s.playhead(), w.seq.settings.rate.fps());
        let here = at - c.start;
        let list = keys::keys_of(c, path);
        let one = (clip, path.to_string());
        let picked = chosen(cx).settings.contains(&one);
        let on = picked || (first == Some(&one) && !whole(cx));
        let locked = w.seq.find_clip(clip).is_some_and(|(t, _)| t.locked).then(|| SharedString::from("The track is locked"));
        let value = keys::def_of(c, path).map(|def| fields::numbers(clip, path, def, &keys::value_at(c, path, here as f64, fps), At::Playhead, locked.clone(), cx));
        let there = list.iter().any(|k| k.t == here);
        let step = |id: &'static str, sign: &'static str, tip: &'static str, to: Option<i64>| {
            let b = icon_button(id, sign).tip(tip).icon_size(12.);
            let b = match to {
                Some(f) => b.on_click(move |_, _, cx| transport(cx).update(cx, |t, cx| t.scrub(f, cx))),
                None => b.off_because("There is no keyframe on this side"),
            };
            div().w(px(16.)).flex_none().flex().justify_center().overflow_hidden().child(b)
        };
        let near = |on: bool| keys::next_of(list.iter().map(|k| k.t + c.start), at, on);
        let (before, after) = (near(false), near(true));
        let mark = {
            let one = one.clone();
            let b = icon_button("keyframe", if there { "keyframe-filled" } else { "keyframe" }).icon_size(12.);
            let b = b.tip(if there { "Remove the keyframe" } else { "Add a keyframe" }).off(locked);
            div().w(px(18.)).flex_none().flex().justify_center().overflow_hidden().child(b.on_click(move |_, _, cx| toggle_here(Some(one.clone()), cx)))
        };
        let moves = !list.is_empty();
        let marks = h()
            .flex_none()
            .w(px(52.))
            .justify_center()
            .when(!moves, |d| d.invisible().group_hover("line", |s| s.visible()))
            .when(moves, |d| d.child(step("before", "chevron-left", "The keyframe before", before)))
            .child(mark)
            .when(moves, |d| d.child(step("after", "chevron-right", "The next keyframe", after)));
        let (pick, open) = (one.clone(), one.clone());
        z.body
            .on(h())
            .id(SharedString::from(format!("setting-{clip}-{path}")))
            .group("line")
            .size_full()
            .pl(px(IN))
            .rounded(R_BTN)
            .when(on, |d| d.bg(t.raise))
            .when(!on, |d| d.hover(|s| s.bg(t.raise)))
            .child(div().flex_1().min_w(px(40.)).truncate().text_color(if on { t.text } else { t.dim }).child(name.to_string()))
            .child(h().flex_none().max_w(px(200.)).justify_end().children(value))
            .child(marks)
            .on_click(cx.listener(move |k, e: &gpui::ClickEvent, window, cx| {
                window.focus(&k.focus, cx);
                let mut c = chosen(cx);
                let more = e.modifiers().secondary(cx) || e.modifiers().shift;
                if !more {
                    c.settings.clear();
                }
                if c.settings.contains(&pick) {
                    c.settings.retain(|s| *s != pick);
                } else {
                    c.settings.push(pick.clone());
                }
                (c.layer, c.dim) = (Some(clip), None);
                cx.defer(move |cx| choose(c, cx));
            }))
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                let items = setting_items(open.clone(), moves, there, cx);
                open_menu(Place::At(e.position), items, window, cx);
            })
    }
}

/// Makes a layer the one that is worked on. The commands of its menu then mean it.
fn hold(id: Id, cx: &mut App) {
    if layer(cx) != Some(id) {
        choose(Chosen { layer: Some(id), ..Default::default() }, cx);
    }
}

fn layer_items(id: Id, cx: &App) -> Vec<Item> {
    let add = item("Animate another setting", move |window, cx| add_menu(Some(id), Place::Upper, window, cx)).icon("plus");
    let mut out = vec![add.into(), Item::Line];
    out.extend(crate::layers::menu_of(id, cx));
    out
}

fn setting_items(one: (Id, String), moves: bool, there: bool, cx: &App) -> Vec<Item> {
    let still = || (!moves).then(|| SharedString::from("It has no keyframes"));
    let (a, b, c, d) = (one.clone(), one.clone(), one.clone(), one);
    let def = super::work::work(cx).find(d.0).and_then(|k| keys::def_of(k, &d.1));
    let mut out: Vec<Item> = vec![
        item(if there { "Remove the keyframe" } else { "Add a keyframe" }, move |_, cx| toggle_here(Some(a.clone()), cx)).icon("keyframe").into(),
        item("Select its keyframes", move |_, cx| {
            let all = keys::keys_in(&super::work::work(cx).seq, b.0, Some(&b.1));
            super::select(all, cx)
        })
        .icon("select-all")
        .off(still())
        .into(),
        item("Remove its keyframes", move |_, cx| clear(c.0, &c.1, cx)).icon("eraser").off(still()).into(),
    ];
    if let Some(def) = def {
        out.push(Item::Line);
        out.push(item("Set back", move |_, cx| fields::reset(d.0, &d.1, def, cx)).into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_layer_says_how_many_keyframes_it_has() {
        assert_eq!(fact("shape", 2, false), "shape, 2 keyframes");
        assert_eq!((fact("shape", 2, true), fact("text", 0, false)), ("shape".into(), "text".into()));
        assert_eq!(fact("text", 1, false), "text, 1 keyframe");
    }

    #[test]
    fn a_list_that_is_cut_counts_the_rows_below() {
        assert_eq!(left(10, 0., 7. * LINE), 3);
        assert_eq!(left(10, 3. * LINE, 7. * LINE), 0);
        assert_eq!(left(4, 0., 9. * LINE), 0);
        assert_eq!(left(10, 0., 6.5 * LINE), 4, "a row that is half in view counts as below");
    }
}
