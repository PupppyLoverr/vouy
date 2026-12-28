//! The row of one sound track: its group, its name with its effects, its level, M and S, and what is heard of it.

use gpui::{AnyElement, App, Context, Entity, IntoElement, MouseButton, MouseDownEvent, Render, SharedString, Window, div, prelude::*, px};
use vv_core::edit::{Target, TrackPatch};
use vv_core::model::{ChannelStrip, TrackRole};
use vv_core::Id;

use super::menus;
use super::meters::TrackMeter;
use super::sums::group_name;
use crate::draw::wide;
use crate::mixer::automation::{Desk, desk};
use crate::mixer::strip::{animated, patch, slot_name, values};
use crate::state::{Selection, app, transport};
use crate::theme::{R_SEL, Sizes, Theme};
use crate::ui::{Item, Phase, Place, fader_db, fader_place, h, icon, key_focus, menu_button, nth, number, open_menu, outline, presses, slider, tip, tip_delay, v};

/// How wide each part of a row is, from the margin on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub margin: f32,
    pub group: f32,
    pub name: f32,
    pub fader: f32,
    pub number: f32,
    pub square: f32,
    pub meter: f32,
}

impl Columns {
    pub fn of(z: &Sizes) -> Self {
        if z.small {
            Self { margin: 16., group: 60., name: 80., fader: 66., number: 72., square: 20., meter: 44. }
        } else {
            Self { margin: 20., group: 62., name: 116., fader: 90., number: 78., square: 20., meter: 60. }
        }
    }

    /// Everything before the lanes, with the air between the parts.
    pub fn whole(&self) -> f32 {
        self.margin + self.group + self.name + self.fader + self.number + self.square * 2. + self.meter + 4. * 2. + 8. * 2. + 16.
    }
}

/// What a row was drawn from.
#[derive(PartialEq)]
struct Seen {
    name: String,
    muted: bool,
    solo: bool,
    locked: bool,
    chosen: bool,
    effects: Vec<(Id, SharedString, bool)>,
    channel: ChannelStrip,
}

pub struct Row {
    pub track: Id,
    pub role: TrackRole,
    pub first: bool,
    pub last: bool,
    turn: std::rc::Rc<dyn Fn(TrackRole, &mut App)>,
    desk: Entity<Desk>,
    meter: Entity<TrackMeter>,
    seen: Option<Seen>,
    /// The level at the playhead.
    now: f64,
}

impl Row {
    pub fn new(track: Id, role: TrackRole, turn: std::rc::Rc<dyn Fn(TrackRole, &mut App)>, cx: &mut Context<Self>) -> Self {
        let desk = desk(cx);
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&app(cx), |r, _, cx| {
            if r.look(cx) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |r, _, cx| {
            if !r.seen.as_ref().is_some_and(|x| animated(&x.channel)) {
                return;
            }
            let now = r.level(cx);
            if now != r.now {
                r.now = now;
                cx.notify();
            }
        })
        .detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        let meter = gpui::AppContext::new(cx, |cx| TrackMeter::new(track, cx));
        let mut r = Self { track, role, first: false, last: false, turn, desk, meter, seen: None, now: 0. };
        r.look(cx);
        r
    }

    /// Says where in its group the row stands.
    pub fn stand(&mut self, role: TrackRole, first: bool, last: bool, cx: &mut Context<Self>) {
        if (self.role, self.first, self.last) != (role, first, last) {
            (self.role, self.first, self.last) = (role, first, last);
            cx.notify();
        }
    }

    fn level(&self, cx: &App) -> f64 {
        let s = app(cx).read(cx);
        let fps = s.sequence().settings.rate.fps();
        s.sequence().track(self.track).map_or(0., |t| values(&t.channel, transport(cx).read(cx).frame, fps).0)
    }

    fn look(&mut self, cx: &App) -> bool {
        let s = app(cx).read(cx);
        let q = s.sequence();
        let Some(track) = q.track(self.track) else { return false };
        let seen = Seen {
            name: track.name.clone(),
            muted: track.muted,
            solo: track.solo,
            locked: track.locked,
            chosen: s.selection.track == Some(track.id) && s.selection.clips.is_empty(),
            effects: track.channel.effects.iter().map(|e| (e.id, slot_name(e, &q.tracks), e.enabled)).collect(),
            channel: track.channel.clone(),
        };
        self.now = self.level(cx);
        if self.seen.as_ref() == Some(&seen) {
            return false;
        }
        self.seen = Some(seen);
        true
    }
}

/// Selects a track, as a click on its name does.
pub fn choose(track: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.target_audio = Some(track);
        s.set_selection(Selection { track: Some(track), ..Default::default() }, cx);
    });
}

pub fn rename(track: Id, window: &mut Window, cx: &mut App) {
    let name = app(cx).read(cx).sequence().track(track).map(|t| t.name.clone()).unwrap_or_default();
    crate::forms::ask("Rename the track", "Name", &name, "Rename", window, cx, move |name, _, cx| {
        patch(track, "Rename the track", TrackPatch { name: Some(name), ..Default::default() }, cx)
    });
}

/// The effects of a track in the tool Effects.
pub fn open_effects(track: Id, cx: &mut App) {
    choose(track, cx);
    app(cx).update(cx, |s, cx| s.show_tool("effects", cx));
}

/// The name of a group with the mark that folds it.
pub fn group_head(role: TrackRole, open: bool, turn: std::rc::Rc<dyn Fn(TrackRole, &mut App)>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let id = nth("group", role as u64);
    let (focus, by_key) = key_focus(&id, window, cx);
    z.body
        .medium()
        .on(h())
        .id(id)
        .relative()
        .h(px(20.))
        .ml(px(-2.))
        .pr(px(4.))
        .gap(px(2.))
        .rounded(R_SEL)
        .text_color(t.text)
        .hover(|s| s.bg(t.raise))
        .active(|s| s.bg(t.hover))
        .track_focus(&focus)
        .key_context(crate::ui::control_context())
        .role(gpui::Role::Button)
        .aria_label(format!("{} {}", if open { "Fold" } else { "Open" }, group_name(role)))
        .child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., t.faint))
        .child(group_name(role))
        .when(by_key, |d| d.child(outline(R_SEL, window, cx)))
        .tooltip(tip(if open { "Fold the group" } else { "Open the group" }, None))
        .tooltip_show_delay(tip_delay(cx))
        .on_click(move |e, _, cx| {
            if presses(e) {
                turn(role, cx)
            }
        })
}

/// M or S: a square that is white while it is on.
#[allow(clippy::too_many_arguments)]
fn switch(id: &'static str, letter: &'static str, name: &'static str, command: &'static str, on: bool, size: f32, press: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let key = gpui::ElementId::from(id);
    let (focus, by_key) = key_focus(&key, window, cx);
    z.label
        .medium()
        .on(h())
        .id(key)
        .relative()
        .flex_none()
        .size(px(size))
        .justify_center()
        .rounded(R_SEL)
        .border_1()
        .map(|d| if on { d.bg(t.solid).border_color(t.solid).text_color(t.on_solid) } else { d.border_color(t.line2).text_color(t.dim).hover(|s| s.bg(t.raise)).active(|s| s.bg(t.hover)) })
        .track_focus(&focus)
        .key_context(crate::ui::control_context())
        .role(gpui::Role::Switch)
        .aria_label(name)
        .aria_toggled(if on { gpui::Toggled::True } else { gpui::Toggled::False })
        .child(letter)
        .when(by_key, |d| d.child(outline(R_SEL, window, cx)))
        .tooltip(tip(name, Some(command)))
        .tooltip_show_delay(tip_delay(cx))
        .on_click(move |e, _, cx| {
            if presses(e) {
                press(cx)
            }
        })
        .into_any_element()
}

/// How many names stand beside each other in this room, with "3 more" after them when not all do.
pub fn fitting(names: &[f32], room: f32, comma: f32, more: f32) -> usize {
    let all: f32 = names.iter().sum::<f32>() + comma * names.len().saturating_sub(1) as f32;
    if all <= room {
        return names.len();
    }
    let mut used = more;
    names.iter().take_while(|w| {
        used += **w + comma;
        used <= room
    })
    .count()
}

impl Row {
    /// The names of the effects on one line. A click on one opens Effects on this track.
    fn effects(&self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(seen) = &self.seen else { return div().into_any_element() };
        let track = self.track;
        let list = &seen.effects;
        let long: Vec<f32> = list.iter().map(|e| wide(e.1.clone(), &z.label, window)).collect();
        let comma = wide(", ", &z.label, window);
        let n = fitting(&long, room, comma, wide("8 more", &z.label, window)).max(usize::from(long.len() == 1));
        let left = list.len() - n;
        let names = list.iter().take(n).enumerate().map(|(i, (id, name, on))| {
            let id = *id;
            h().min_w_0()
                .child(
                    div()
                        .id(nth("effect", id))
                        .truncate()
                        .rounded(px(2.))
                        .text_color(if *on { t.dim } else { t.faint })
                        .when(!*on, |d| d.line_through())
                        .hover(|s| s.text_color(t.text))
                        .child(name.clone())
                        .tooltip(tip(if *on { format!("{name}: open Effects") } else { format!("{name} is off. Open Effects") }, None))
                        .tooltip_show_delay(tip_delay(cx))
                        .on_click(move |_, _, cx| open_effects(track, cx))
                        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                            menus::effect(Target::Track { id: track }, id, e.position, window, cx);
                            cx.stop_propagation();
                        }),
                )
                .when(i + 1 < n || left > 0, |d| d.child(div().flex_none().text_color(t.dim).child(",\u{a0}")))
        });
        z.label
            .on(h())
            .w_full()
            .overflow_hidden()
            .children(names)
            .when(left > 0, |d| {
                d.child(
                    div()
                        .id("more-effects")
                        .flex_none()
                        .text_color(t.dim)
                        .hover(|s| s.text_color(t.text))
                        .child(if n == 0 { format!("{left} effects") } else { format!("{left} more") })
                        .on_click(move |e, window, cx| menus::effects(Target::Track { id: track }, e.position(), window, cx)),
                )
            })
            .into_any_element()
    }
}

impl Render for Row {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let c = Columns::of(&z);
        let Some(seen) = &self.seen else { return div().id("row") };
        let track = self.track;
        let target = Target::Track { id: track };
        let quiet = seen.muted;
        let locked: Option<SharedString> = seen.locked.then(|| "The track is locked".into());
        let (level, write) = (self.now, self.desk.read(cx).write);
        let slide = |to_db: fn(f64) -> f64| {
            let (desk, target) = (self.desk.clone(), target.clone());
            move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| desk.update(cx, |d, cx| d.slide(&target, "volume", to_db(v), phase, cx))
        };
        let group = if self.first { Some(group_head(self.role, true, self.turn.clone(), window, cx).into_any_element()) } else { None };
        let two = !z.small && !seen.effects.is_empty();
        let effects = two.then(|| self.effects(c.name - 8., window, cx));
        let (muted, solo) = (seen.muted, seen.solo);
        let m = switch("mute", "M", "Mute the track", "mixer.mute", muted, c.square, move |cx| patch(track, "Mute track", TrackPatch { muted: Some(!muted), ..Default::default() }, cx), window, cx);
        let s = switch("solo", "S", "Hear only this track", "mixer.solo", solo, c.square, move |cx| patch(track, "Solo track", TrackPatch { solo: Some(!solo), ..Default::default() }, cx), window, cx);
        let name: SharedString = seen.name.clone().into();
        h().id("row")
            .group("row")
            .size_full()
            .pl(px(c.margin))
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| menus::track(track, e.position, window, cx))
            // A thin line ties the tracks of a group together.
            .child(div().relative().flex_none().w(px(c.group)).h_full().map(|d| match group {
                Some(head) => d.child(div().absolute().top(px(if two { 0. } else if z.small { 3. } else { 7. })).left_0().child(head)),
                None => d.child(div().absolute().left(px(4.)).top(px(-4.)).bottom(px(if self.last { 8. } else { -4. })).w(px(1.)).bg(t.line2)),
            }))
            .child(
                v().flex_none().w(px(c.name)).pr(px(8.)).justify_center().h_full().child(
                    z.body
                        .on(div())
                        .id("name")
                        .truncate()
                        .text_color(if quiet { t.dim } else { t.text })
                        .when(seen.chosen, |d| d.font_weight(gpui::FontWeight::MEDIUM).underline())
                        .child(name.clone())
                        .tooltip(tip(format!("{name}. Click twice to rename"), None))
                        .tooltip_show_delay(tip_delay(cx))
                        .on_click(move |e, window, cx| {
                            choose(track, cx);
                            if e.click_count() == 2 {
                                rename(track, window, cx);
                            }
                        }),
                )
                .children(effects),
            )
            .child(
                h().flex_none().w(px(c.fader)).child(
                    // The low end of a fader has less room than the loud one, as on a desk.
                    slider("fader", fader_place(level), 0., 1.)
                        .default(fader_place(0.))
                        .off(locked.clone())
                        .on_change(slide(|p| {
                            let db = fader_db(p);
                            if db.abs() < 0.25 { 0. } else { (db * 10.).round() / 10. }
                        })),
                ),
            )
            .child(
                h().flex_none().w(px(c.number)).justify_end().child(
                    number("level", (level * 10.).round() / 10.)
                        .range(-96., 24.)
                        .step(0.5)
                        .decimals(1)
                        .unit("dB")
                        .default(0.)
                        .width(px(c.number))
                        .off(locked)
                        .on_change(slide(|db| db)),
                ),
            )
            .child(h().flex_none().gap(px(4.)).ml(px(8.)).child(m).child(s))
            .child(div().flex_none().ml(px(8.)).w(px(c.meter)).h_full().child(self.meter.clone()))
            .when(write, |d| d.child(div().absolute().right(px(6.)).top(px(2.)).child(crate::ui::peak_dot(cx))))
    }
}

/// The row of a folded group.
pub fn folded(role: TrackRole, tracks: &[Id], turn: std::rc::Rc<dyn Fn(TrackRole, &mut App)>, window: &mut Window, cx: &mut App) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let c = Columns::of(&z);
    let n = tracks.len();
    h().size_full()
        .pl(px(c.margin))
        .child(div().flex_none().w(px(c.group)).child(group_head(role, false, turn, window, cx)))
        .child(z.label.on(div()).text_color(t.dim).child(if n == 1 { "1 track".to_string() } else { format!("{n} tracks") }))
        .into_any_element()
}

/// The button at the end of the pictures row: what is done to all tracks together.
pub fn all_tracks(cx: &App) -> impl IntoElement + use<> {
    let write = crate::mixer::automation::writes(cx);
    menu_button("all-tracks").tip("Tracks").active(write).on_open(|at, window, cx| {
        let items: Vec<Item> = vec![
            crate::ui::command_item("timeline.add_audio", cx),
            Item::Line,
            crate::ui::command_item("mixer.clear_solo", cx),
            crate::ui::command_item("mixer.write", cx),
            crate::ui::command_item("mixer.reset_peaks", cx),
            crate::ui::command_item("mixer.measure", cx),
        ];
        open_menu(Place::Below(at), items, window, cx);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_effects_stand_whole_or_are_counted() {
        assert_eq!(fitting(&[20., 40.], 100., 6., 40.), 2);
        assert_eq!(fitting(&[20., 40., 30., 30.], 100., 6., 40.), 1);
        assert_eq!(fitting(&[90., 40.], 100., 6., 40.), 0);
        assert_eq!(fitting(&[], 100., 6., 40.), 0);
    }

    #[test]
    fn a_row_leaves_room_for_the_lanes_in_a_small_window() {
        assert!(Columns::of(&Sizes::SMALL).whole() <= 420.);
        assert!(Columns::of(&Sizes::NORMAL).whole() <= 520.);
    }
}
