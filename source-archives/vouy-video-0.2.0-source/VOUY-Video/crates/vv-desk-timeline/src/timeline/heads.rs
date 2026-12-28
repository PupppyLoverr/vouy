//! The head column: the count of tracks in the corner, the names of groups and tracks, and their states. It never
//! scrolls sideways.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, CursorStyle, Div, Entity, FontWeight, IntoElement, MouseButton, MouseDownEvent, Render, Stateful, Window, canvas, div,
    prelude::*, px,
};
use vv_core::edit::TrackPatch;
use vv_core::model::{Track, TrackKind, TrackRole};
use vv_core::{Command, Id};

use super::lanes::Lanes;
use super::menus;
use super::paint::pen::{area, write_back};
use super::shown::silent;
use super::stack::{Lane, Row, Stack};
use crate::state::{Selection, app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Place, Reachable, h, icon, meter_place, nth, tip, to_db};

/// From the edge of the column to a name of a group, and to one of a track.
const NAME: f32 = 13.;
const INNER: f32 = 17.;
/// The least height in which the level stands under the name.
const TWO_LINES: f32 = 34.;
/// The length of a level line, and where its number starts after it.
const LEVEL: f32 = 52.;
const NUMBER: f32 = 60.;
/// The icon of a state and the room it takes.
const STATE: f32 = 16.;
const STATE_ROOM: f32 = 20.;

/// Whether the level lines are drawn. The sound groups show them all or none.
fn level_lines(stack: &Stack) -> bool {
    let sound = |l: &&Lane| matches!(l.row, Row::Folded { role, .. } if role.kind() == TrackKind::Audio);
    stack.lanes.iter().filter(sound).all(|l| l.height >= TWO_LINES)
}

/// One state of a track that can be switched.
struct Switch {
    key: &'static str,
    icon: &'static str,
    /// What a click does.
    says: &'static str,
    on: bool,
    patch: TrackPatch,
}

fn switches(track: &Track) -> Vec<Switch> {
    let lock = Switch {
        key: "lock",
        icon: if track.locked { "lock" } else { "lock-open" },
        says: if track.locked { "Unlock the track" } else { "Lock the track" },
        on: track.locked,
        patch: TrackPatch { locked: Some(!track.locked), ..Default::default() },
    };
    if track.kind != TrackKind::Audio {
        let hide = Switch {
            key: "hide",
            icon: if track.hidden { "eye-off" } else { "eye" },
            says: if track.hidden { "Show the track" } else { "Hide the track" },
            on: track.hidden,
            patch: TrackPatch { hidden: Some(!track.hidden), ..Default::default() },
        };
        return vec![hide, lock];
    }
    let mute = Switch {
        key: "mute",
        icon: if track.muted { "volume-off" } else { "volume" },
        says: if track.muted { "Unmute the track" } else { "Mute the track" },
        on: track.muted,
        patch: TrackPatch { muted: Some(!track.muted), ..Default::default() },
    };
    let solo = Switch {
        key: "solo",
        icon: "headphones",
        says: if track.solo { "Take the track off solo" } else { "Hear only this track" },
        on: track.solo,
        patch: TrackPatch { solo: Some(!track.solo), ..Default::default() },
    };
    vec![mute, solo, lock]
}

pub fn patch(track: Id, label: &str, p: TrackPatch, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![Command::UpdateTrack { id: track, patch: p }], cx));
}

/// Opens or folds one group.
pub fn turn(role: TrackRole, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let mut now = s.frame.groups.clone().unwrap_or_default();
        let key = role.key().to_string();
        match now.iter().position(|k| *k == key) {
            Some(i) => _ = now.remove(i),
            None => now.push(key),
        }
        s.set_groups(now, cx);
    });
}

fn pick(track: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.set_area("timeline", cx);
        let media = s.selection.media.clone();
        s.set_selection(Selection { track: Some(track), clips: s.selection.clips.clone(), media, ..Default::default() }, cx)
    });
}

pub struct Heads {
    lanes: Entity<Lanes>,
    levels: Entity<Levels>,
    /// The lanes and the scroll as they were drawn last.
    drawn: (Rc<Stack>, f32),
}

impl Heads {
    pub fn new(lanes: Entity<Lanes>, cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Sizes>(|_, cx| cx.notify()).detach();
        // The lanes tell about every step of the pointer. Here only their places matter.
        cx.observe(&lanes, |s, l, cx| {
            let l = l.read(cx);
            if l.view.y != s.drawn.1 || !Rc::ptr_eq(&l.stack, &s.drawn.0) {
                cx.notify();
            }
        })
        .detach();
        Self { levels: cx.new(|cx| Levels::new(lanes.clone(), cx)), drawn: (Rc::default(), 0.), lanes }
    }

    /// The name of a group. A film with nothing in it has no `count`, and nothing to open.
    fn group(&self, role: TrackRole, open: bool, count: Option<usize>, at: (f32, f32), up: f32, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), Sizes::get(cx));
        let name = z.label.on(div()).flex_none().text_color(t.dim).when(open, |d| d.text_color(t.text).font_weight(FontWeight::MEDIUM)).child(role.name());
        let chevron = h()
            .id("chevron")
            .flex_none()
            .h_full()
            .w(px(NAME))
            .justify_start()
            .child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., t.dim).flex_none().ml(px(-3.)))
            .tooltip(tip(if open { "Fold the group" } else { "Open the group" }, Some(if open { "group.fold" } else { "group.open" })))
            .on_click(move |_, _, cx| turn(role, cx));
        let Some(count) = count else {
            return self.place(nth("group", role as u64), at).pl(px(NAME)).child(h().h_full().child(name)).into_any_element();
        };
        let count = z.label.number().on(div()).flex_none().text_color(t.faint).group_hover("head", move |s| s.text_color(t.dim)).child(count.to_string());
        self.place(nth("group", role as u64), at)
            .group("head")
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                if e.click_count == 2 {
                    turn(role, cx);
                }
            })
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                menus::group(Place::At(e.position), role, window, cx)
            })
            .child(h().h(px(at.1 - up * 2.)).gap(px(0.)).child(chevron).child(name).child(div().w(px(6.))).child(count))
            .into_any_element()
    }

    fn place(&self, id: gpui::ElementId, (y, tall): (f32, f32)) -> Stateful<Div> {
        div().id(id).absolute().left_0().right_0().top(px(y)).h(px(tall))
    }

    fn track(&self, t: &Track, at: (f32, f32), role: TrackRole, two: bool, cx: &App) -> AnyElement {
        let (th, z) = (*Theme::get(cx), Sizes::get(cx));
        let state = app(cx).read(cx);
        let id = t.id;
        let on = state.selection.track == Some(id);
        let off = silent(state.sequence(), t);
        let color = if on {
            th.text
        } else if off {
            th.faint
        } else {
            th.dim
        };
        let name = z.label.on(div()).id("name").flex_1().min_w_0().truncate().text_color(color).child(t.name.clone());
        let state = |s: Switch, near: bool| {
            let Switch { key, icon: name, says, on, patch: p } = s;
            let place = div().id(key).flex_none().w(px(STATE_ROOM)).h_full().flex().items_center().justify_center();
            let place = place.child(icon(name, STATE, if on { th.text } else { th.faint }));
            place.when(near, |d| {
                d.tooltip(tip(says, None))
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(move |_, _, cx| patch(id, says, p.clone(), cx))
            })
        };
        // The states that are on stand at the right end. Under the pointer all of them come, over the end of the name.
        let resting: Vec<_> = switches(t).into_iter().filter(|s| s.on).map(|s| state(s, false)).collect();
        let near: Vec<_> = switches(t).into_iter().map(|s| state(s, true)).collect();
        let near = h().absolute().top_0().bottom_0().right(px(2.)).pl(px(4.)).bg(th.bg).invisible().group_hover("track", |s| s.visible()).children(near);
        let lift = if two { 9. } else if role.kind() == TrackKind::Audio { 3. } else { 0. };
        self.place(nth("track", id), at)
            .group("track")
            .pl(px(INNER))
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                pick(id, cx);
                if e.click_count == 2 {
                    super::name_track(id, window, cx);
                }
            })
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                pick(id, cx);
                menus::track(Place::At(e.position), id, window, cx)
            })
            .child(h().h(px(at.1 - lift * 2.)).pr(px(2.)).child(name).children(resting))
            .child(near)
            .into_any_element()
    }

    /// A lane that stands for tracks without a clip, or for those that are left out.
    fn quiet(&self, id: gpui::ElementId, words: String, at: (f32, f32), cx: &App) -> Stateful<Div> {
        let (t, z) = (*Theme::get(cx), Sizes::get(cx));
        // The lane of empty tracks is lower than its words.
        let tall = at.1.max(16.);
        self.place(id, (at.0 - (tall - at.1) / 2., tall))
            .group("head")
            .pl(px(INNER))
            .child(h().size_full().child(z.label.on(div()).text_color(t.faint).group_hover("head", move |s| s.text_color(t.dim)).child(words)))
    }
}

/// "30 tracks".
fn tracks(n: usize) -> String {
    if n == 1 { "1 track".into() } else { format!("{n} tracks") }
}

impl Render for Heads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let l = self.lanes.read(cx);
        let (stack, view, film) = (l.stack.clone(), l.view, l.film.clone());
        self.drawn = (stack.clone(), view.y);
        let two = level_lines(&stack);
        let empty = film.is_empty();
        let mut rows = vec![];
        for l in &stack.lanes {
            let at = (l.top - view.y, l.height);
            if at.0 >= view.height || at.0 + at.1 <= 0. {
                continue;
            }
            match l.row {
                Row::Folded { role, .. } => {
                    let up = if two && role.kind() == TrackKind::Audio { 9. } else { 0. };
                    rows.push(self.group(role, false, film.group(role).map(|g| g.tracks.len()).filter(|_| !empty), at, if empty { 0. } else { up }, cx));
                }
                Row::Track { role, track, .. } => {
                    if let Some(tr) = film.track(track) {
                        rows.push(self.track(tr, at, role, role.kind() == TrackKind::Audio && l.height >= TWO_LINES, cx));
                    }
                }
                Row::Empty { role, track, count } => {
                    let row = self.quiet(nth("empty", track), format!("{count} empty"), at, cx);
                    let own: Vec<Id> = film.group(role).map_or(vec![], |g| {
                        g.tracks.iter().map(|t| t.0).skip_while(|id| *id != track).filter(|id| film.track(*id).is_some_and(|t| t.clips.is_empty())).take(count).collect()
                    });
                    let menu = own.clone();
                    rows.push(
                        row.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            window.prevent_default();
                            pick(track, cx);
                        })
                        .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                            window.prevent_default();
                            menus::tracks(Place::At(e.position), &menu, window, cx)
                        })
                        .into_any_element(),
                    );
                }
                Row::More { role, count } => {
                    let lanes = self.lanes.clone();
                    let words = if count == 1 { "1 more track".into() } else { format!("{count} more tracks") };
                    rows.push(
                        self.quiet(nth("more", role as u64), words, at, cx)
                            .tooltip(tip("Show all tracks of the group", None))
                            .on_click(move |_, _, cx| lanes.update(cx, |l, cx| l.show_every(role, cx)))
                            .into_any_element(),
                    );
                }
                Row::Head { .. } => {}
            }
        }
        // The heads of open groups lie over their tracks while these pass.
        for (role, y, tall) in stack.heads(view.y) {
            if y < view.height && y + tall > 0. {
                let count = film.group(role).map(|g| g.tracks.len());
                rows.push(div().absolute().left_0().right_0().top(px(y)).h(px(tall)).bg(t.bg).into_any_element());
                rows.push(self.group(role, true, count, (y, tall), 0., cx));
            }
        }
        let lanes = self.lanes.clone();
        let corner = h()
            .id("corner")
            .flex_none()
            .h(z.h_ruler)
            .w_full()
            .text_color(t.dim)
            .hover(move |s| s.text_color(t.text))
            .when(!empty, |d| d.child(z.label.on(div()).child(tracks(film.sequence.tracks.len()))))
            .tooltip(tip("Groups, tracks and switches", None))
            .reachable(&t)
            .on_mouse_down(MouseButton::Right, |e: &MouseDownEvent, window, cx| menus::timeline(Place::At(e.position), window, cx))
            .on_click(|e, window, cx| menus::timeline(Place::At(e.position()), window, cx));
        div().size_full().flex().flex_col().child(corner).child(
            div()
                .id("heads")
                .flex_1()
                .min_h_0()
                .relative()
                .overflow_hidden()
                .cursor(CursorStyle::Arrow)
                .on_scroll(move |e, window, cx| lanes.update(cx, |l, cx| l.wheel(e, window, cx)))
                .on_mouse_down(MouseButton::Right, |e: &MouseDownEvent, window, cx| {
                    if !window.default_prevented() {
                        menus::timeline(Place::At(e.position), window, cx);
                    }
                })
                .children(rows)
                .child(div().absolute().inset_0().child(self.levels.clone())),
        )
    }
}

/// How loud the sound groups and the tracks of the open ones are: while the film plays what is heard, with its number,
/// and at rest what the files hold where the film stands. A view of its own, since it changes with every picture.
struct Levels {
    lanes: Entity<Lanes>,
    /// What is shown while the film plays. It rises at once and falls slowly.
    shown: HashMap<Key, f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Group(TrackRole),
    Track(Id),
}

/// "−7.6".
fn number(db: f32) -> String {
    format!("{}{:.1}", if db < -0.049 { "\u{2212}" } else { "" }, db.abs())
}

impl Levels {
    fn new(lanes: Entity<Lanes>, cx: &mut Context<Self>) -> Self {
        crate::state::on_playhead(cx, |_, cx| cx.notify());
        cx.observe(&lanes, |_, _, cx| cx.notify()).detach();
        Self { lanes, shown: HashMap::new() }
    }

    fn level(&mut self, key: Key, cx: &mut Context<Self>) -> f32 {
        let (frame, playing) = { let t = transport(cx).read(cx); (t.frame, t.playing) };
        if !playing {
            self.shown.remove(&key);
            return self.lanes.update(cx, |l, cx| match key {
                Key::Group(role) => l.level(role, frame, cx),
                Key::Track(id) => l.track_level(id, frame, cx),
            });
        }
        let levels = app(cx).read(cx).session.player().levels();
        let of = |id: Id| levels.tracks.get(&id).map_or(0., |l| l[0].max(l[1]));
        let now = match key {
            Key::Track(id) => of(id),
            Key::Group(role) => {
                let film = self.lanes.read(cx).film.clone();
                film.group(role).map_or(0., |g| g.tracks.iter().map(|t| of(t.0).powi(2)).sum::<f32>().sqrt())
            }
        };
        let was = self.shown.get(&key).copied().unwrap_or(0.);
        let next = now.max(was * 0.86);
        self.shown.insert(key, next);
        next
    }
}

impl Render for Levels {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let l = self.lanes.read(cx);
        let (stack, view) = (l.stack.clone(), l.view);
        let two = level_lines(&stack);
        let empty = l.film.is_empty();
        let playing = transport(cx).read(cx).playing;
        let sound = |r: TrackRole| r.kind() == TrackKind::Audio && !empty;
        // Key, place, whether a line is drawn, and whether a number.
        let mut out: Vec<(Key, (f32, f32), bool, bool)> = vec![];
        let covered = stack.heads(view.y).filter(|h| h.1 == 0.).map(|h| h.2).fold(0., f32::max);
        for l in stack.lanes.iter().filter(|l| sound(l.row.role())) {
            let at = (l.top - view.y, l.height);
            if at.0 >= view.height || at.0 + at.1 <= covered {
                continue;
            }
            match l.row {
                Row::Folded { role, .. } => out.push((Key::Group(role), at, two, true)),
                Row::Track { track, .. } => out.push((Key::Track(track), at, true, l.height >= TWO_LINES)),
                _ => {}
            }
        }
        out.extend(stack.heads(view.y).filter(|h| sound(h.0) && h.1 < view.height && h.1 + h.2 > 0.).map(|h| (Key::Group(h.0), (h.1, h.2), false, true)));
        let marks: Vec<_> = out.into_iter().map(|(key, at, line, num)| (matches!(key, Key::Track(_)), self.level(key, cx), at, line, num)).collect();
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let (left, top): (f32, f32) = (b.left().into(), b.top().into());
                let ty = z.label.number();
                for (track, level, (y, tall), line, num) in marks {
                    let db = to_db(level);
                    let x = left + if track { INNER } else { NAME };
                    let mid = top + y + tall / 2.;
                    let twice = tall >= TWO_LINES && line;
                    if line {
                        let thick = f32::from(z.h_level);
                        let at = if twice { mid + 9. - thick / 2. } else { top + y + tall - thick - 2. };
                        // Silence is a thin line, so that it does not look like a level.
                        if db > -60. {
                            window.paint_quad(gpui::fill(area(x, at.round(), LEVEL, thick), t.raise).corner_radii(px(thick / 2.)));
                        } else {
                            window.paint_quad(gpui::fill(area(x, (at + thick / 2.).floor(), LEVEL, 1.), t.line));
                        }
                        let full = LEVEL * meter_place(db).clamp(0., 1.);
                        if full >= 1. {
                            window.paint_quad(gpui::fill(area(x, at.round(), full, thick), t.wave[0]).corner_radii(px(thick / 2.)));
                        }
                    }
                    if num && playing && db > -60. {
                        let y = if twice { mid + 9. - 8. } else { mid - 8. };
                        // The numbers of all groups end at one line.
                        let right = if twice { x + NUMBER + 36. } else { f32::from(b.right()) - 8. };
                        write_back(number(db), ty, t.faint, right, y, 16., window, cx);
                    }
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::geometry::tests::{film, sample};

    #[test]
    fn a_level_reads_like_every_number_of_the_window() {
        assert_eq!([-7.62, 0., -0.01, -19.3, 1.2].map(number), ["\u{2212}7.6", "0.0", "0.0", "\u{2212}19.3", "1.2"]);
        assert_eq!([0, 1, 30].map(tracks), ["0 tracks", "1 track", "30 tracks"]);
    }

    #[test]
    fn the_sound_groups_have_level_lines_together_or_not_at_all() {
        let (_, mut st) = film(sample(), &[]);
        assert!(level_lines(&st), "both lanes are large");
        let last = st.lanes.last_mut().unwrap();
        assert_eq!(last.row.role().kind(), TrackKind::Audio);
        last.height = 26.;
        assert!(!level_lines(&st), "one is too low, so none has a line");
    }

    #[test]
    fn a_track_offers_the_other_side_of_each_state() {
        let s = sample();
        let mut track = (*s.tracks[2]).clone();
        assert_eq!(switches(&track).iter().map(|s| (s.key, s.on)).collect::<Vec<_>>(), [("mute", false), ("solo", false), ("lock", false)]);
        (track.muted, track.locked) = (true, true);
        let all = switches(&track);
        assert_eq!((all[0].says, all[0].patch.muted, all[2].patch.locked), ("Unmute the track", Some(false), Some(false)));
        assert_eq!(switches(&s.tracks[0]).iter().map(|s| s.key).collect::<Vec<_>>(), ["hide", "lock"]);
    }
}
