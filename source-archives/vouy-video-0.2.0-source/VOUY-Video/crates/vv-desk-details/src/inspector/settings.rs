//! The tool All settings: every setting of what is selected, in columns with one part each. The first column stays while
//! the others scroll sideways. Nothing scrolls up and down: a part that is longer than the tool is high goes on in the
//! next column.

use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Div, MouseButton, ScrollDelta, ScrollEvent, SharedString, Stateful, Window, div, point, prelude::*, px};
use vv_core::edit::{ClipPatch, MaskPatch, Target, TrackPatch};
use vv_core::model::{Blend, Clip, Content, MaskShape, MediaKind, Project, TrackKind};
use vv_core::registry::{self, Def, ParamDef};
use vv_core::{Command, Id, Param, ParamMap, Value};

use super::groups::{LETTERS, OPTIONAL, is_used, rest};
use super::kinds::{Kind, kind_of};
use super::near::find_clip;
use super::rows::{Line, OUT, action, change, line, note, plain, run_all, turn, with_field};
use super::spot::{Spot, content_def, look};
use super::time::Moment;
use super::{Body, Mode, Subject, clip_of, differ, each, inputs, keep, kept};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::*;

/// How many labels a thing can have.
const LABEL_COUNT: u8 = 8;
/// The content of a column, and the room at each side of it.
pub const WIDE: f32 = 210.;
const SIDE: f32 = 14.;
/// Above the title, the title, and under it.
const TOP: f32 = 8.;
const HEAD: f32 = 26.;
const UNDER: f32 = 8.;
/// Under the last row, so that the bar for scrolling covers nothing.
const END: f32 = 10.;

/// Puts something on the box of a column, such as what happens when an effect is dropped on it.
pub type Dress = Rc<dyn Fn(Stateful<Div>) -> Stateful<Div>>;

/// One part of the settings.
pub struct Column {
    /// The name that [`super::go_to`] knows.
    pub id: &'static str,
    pub name: SharedString,
    /// A count beside the name.
    pub note: Option<SharedString>,
    /// Stands in the place of the name.
    pub head: Option<AnyElement>,
    pub dress: Option<Dress>,
    /// What was changed in it, to be put back together.
    pub changed: Vec<(&'static ParamDef, Vec<Spot>)>,
    pub lines: Vec<Line>,
}

impl Column {
    pub fn new(id: &'static str, name: impl Into<SharedString>, lines: Vec<Line>) -> Self {
        Column { id, name: name.into(), note: None, head: None, dress: None, changed: vec![], lines }
    }
}

/// Which rows stand in which column when a part is higher than the room. `lines` is how high each is and whether it has a
/// gap above it.
pub fn flow(lines: &[(f32, bool)], room: f32, gap: f32) -> Vec<Range<usize>> {
    let mut out = vec![];
    let (mut from, mut high) = (0, 0.);
    for (i, (h, after)) in lines.iter().enumerate() {
        let need = h + if *after && i > from { gap } else { 0. };
        if i > from && high + need > room + 0.5 {
            out.push(from..i);
            (from, high) = (i, *h);
        } else {
            high += need;
        }
    }
    out.push(from..lines.len());
    out
}

/// A plain wheel moves the columns sideways.
fn sideways(e: &ScrollEvent) -> ScrollEvent {
    let mut e = e.clone();
    match &mut e.delta {
        ScrollDelta::Lines(l) if l.x == 0. => *l = point(l.y, 0.),
        ScrollDelta::Pixels(l) if l.x == px(0.) => *l = point(l.y, px(0.)),
        _ => {}
    }
    e
}

impl Body {
    pub(super) fn settings(&mut self, subject: Subject, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let all = match (self.mode, subject) {
            (Mode::Effects, Subject::Clips { picture, sound }) => {
                let mut out = vec![];
                if !picture.is_empty() {
                    out.extend(self.effects_of_clips(&picture, false, window, cx));
                }
                if picture.is_empty() || sound.iter().any(|id| clip_of(&app(cx).read(cx).project, *id).is_some_and(|c| !c.audio.effects.is_empty())) {
                    out.extend(self.effects_of_clips(&sound, true, window, cx));
                }
                out
            }
            (Mode::Effects, Subject::Track(id)) if app(cx).read(cx).sequence().track(id).is_some_and(|t| t.kind == TrackKind::Audio) => {
                self.effect_columns_of(vec![Target::Track { id }], window, cx)
            }
            (Mode::Effects, _) => vec![Column::new("effects", "", vec![note("Select a clip to see its effects.", 1, cx)])],
            (_, Subject::Clips { picture, sound }) => self.columns_of_clips(&picture, &sound, window, cx),
            (_, Subject::Transition(id)) => self.transition(id, window, cx),
            (_, Subject::Gap(track, frame)) => self.gap(track, frame, cx),
            (_, Subject::Marker(id)) => self.marker(id, window, cx),
            (_, Subject::Scene(id)) => self.scene(id, window, cx),
            (_, Subject::Track(id)) => self.track(id, window, cx),
            (_, Subject::Files(ids)) => self.files(ids, window, cx),
            (_, Subject::Film) => self.film(window, cx),
        };
        self.columns(all, cx)
    }

    /// Lays the parts out from left to right.
    fn columns(&mut self, all: Vec<Column>, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let gap = f32::from(z.gap_rows);
        let room = self.room.1 - TOP - HEAD - UNDER - END;
        let margin = f32::from(z.margin);
        // In All settings the first column stays. The effects are all alike, so there they all scroll.
        let stays = self.mode == Mode::Settings;
        let mut first = None;
        let mut others: Vec<AnyElement> = vec![];
        let mut across = 0.;
        let mut wanted = None;
        // Whether a new part follows on the column that stays.
        let mut parted = false;
        for (n, c) in all.into_iter().enumerate() {
            let measures: Vec<(f32, bool)> = c.lines.iter().map(|l| (l.high, l.gap)).collect();
            let mut lines = c.lines.into_iter();
            let (id, dress) = (c.id, c.dress);
            let mut head = Some(c.head.unwrap_or_else(|| title(c.name, c.note, c.changed, cx)));
            for (k, part) in flow(&measures, room, gap).into_iter().enumerate() {
                let rows: Vec<Line> = lines.by_ref().take(part.len()).collect();
                let rows = rows.into_iter().enumerate().map(|(i, l)| div().w_full().when(l.gap && i > 0, |d| d.pt(z.gap_rows)).child(l.el));
                let edge = n == 0 && k == 0;
                let mut column = v()
                    .id(SharedString::from(format!("column {n} {k}")))
                    .flex_none()
                    .h_full()
                    .w(px(WIDE + SIDE + if edge { margin } else { SIDE }))
                    .pl(px(if edge { margin } else { SIDE }))
                    .pr(px(SIDE))
                    .pt(px(TOP))
                    .child(div().flex_none().h(px(HEAD)).mb(px(UNDER)).children(head.take()))
                    .child(v().mr(px(-OUT)).children(rows));
                if let Some(d) = &dress {
                    column = d(column);
                }
                if edge && stays {
                    first = Some(column.into_any_element());
                    continue;
                }
                // The line beside the column that stays does not scroll.
                parted |= stays && others.is_empty() && k == 0;
                if k == 0 && !edge && !(stays && others.is_empty()) {
                    others.push(div().flex_none().w(px(8.)).into_any_element());
                    across += 8.;
                }
                if k == 0 && self.wanted == Some(id) && wanted.is_none() {
                    wanted = Some(across);
                }
                across += WIDE + SIDE + if edge { margin } else { SIDE };
                others.push(column.into_any_element());
            }
        }
        if self.wanted.take().is_some() {
            // A column that is not there is the first one.
            self.across.handle.set_offset(point(px(-wanted.unwrap_or(0.)), px(0.)));
        }
        let wheel = self.across.clone();
        let scrolls = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h().id("columns")
                    .size_full()
                    .items_start()
                    .overflow_x_scroll()
                    .track_scroll(&self.across.handle)
                    .on_scroll(move |e, window, cx| wheel.on_scroll(&sideways(e), window, cx))
                    .children(others),
            )
            .child(scrollbar("columns-bar", &self.across.handle, true));
        let parted = parted || self.across.handle.offset().x < px(-1.);
        let edge = first.is_some().then(|| div().flex_none().w(px(1.)).h_full().when(parted, |d| d.bg(t.line)));
        div().flex().size_full().overflow_hidden().children(first).children(edge).child(scrolls).into_any_element()
    }

    fn columns_of_clips(&mut self, picture: &[Id], sound: &[Id], window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let p = app(cx).read(cx).project.clone();
        let q = p.active();
        let all = each(q, picture, sound);
        let kinds: Vec<Kind> = all.iter().filter_map(|id| find_clip(q, *id)).map(|(t, c)| kind_of(&p, t, c)).collect();
        let mut out = vec![self.clip(&p, &all, picture, sound, window, cx)];
        let every = |f: fn(&Kind) -> bool| !kinds.is_empty() && kinds.iter().all(f);
        if let Some(main) = picture.last().and_then(|id| clip_of(&p, *id)).cloned() {
            if every(|k| matches!(k, Kind::Title | Kind::Caption)) {
                out.extend(self.letters_of(&p, &main, picture, kinds[0] == Kind::Caption, window, cx));
            } else if let Some(def) = content_def(&main).filter(|_| kinds.last().is_some_and(|k| matches!(k, Kind::Drawn | Kind::Eye))) {
                let known = |k: &str| def.param(k).map(|d| main.params.get(k).map_or_else(|| d.default_value(), |q| q.value.clone()));
                let keys: Vec<&str> = def.params.iter().map(|d| d.key).filter(|k| is_used(k, &known)).collect();
                let (lines, changed) = self.part(def, &keys, picture, "content", &p, window, cx);
                out.push(Column { changed, ..Column::new("content", def.name, lines) });
            }
            if kinds == [Kind::Cameras] {
                let lines = [self.camera_row(&p, &main, cx), self.sound_from_row(&p, &main, cx)].into_iter().flatten().collect();
                out.push(Column::new("cameras", "Cameras", lines));
            }
            if every(|k| *k != Kind::Eye) {
                out.extend(self.picture(&p, &main, picture, window, cx));
            }
        }
        if !sound.is_empty() {
            out.push(self.sound(&p, sound, window, cx));
        }
        if self.over.len() > 1 || self.picked_pictures(cx) > 1 {
            let ids = self.to_arrange(cx);
            out.extend(self.arrange_cards(&ids, WIDE, cx).map(|l| Column::new("arrange", "Arrange the pictures", vec![l])));
        }
        if every(|k| !matches!(k, Kind::Eye | Kind::Holder | Kind::Caption)) && !picture.is_empty() {
            out.extend(self.effects_of_clips(picture, false, window, cx));
        }
        if !sound.is_empty() {
            out.extend(self.effects_of_clips(sound, true, window, cx));
        }
        if is_timed(&p, all.last().and_then(|id| clip_of(&p, *id)).map(|c| &**c)) {
            // NEXT: the curve of the speed goes to Movement (6.3) once that tool draws it.
            out.push(self.ramp_column(&all, cx));
        }
        out
    }

    /// The column that is there for every clip: when it is seen, how fast, its name.
    fn clip(&mut self, p: &Project, all: &[Id], picture: &[Id], sound: &[Id], window: &mut Window, cx: &mut Context<Self>) -> Column {
        let main = all.last().and_then(|id| clip_of(p, *id)).cloned();
        let mut lines: Vec<Line> = [(Moment::In, "In"), (Moment::Out, "Out"), (Moment::Length, "Length")].into_iter().filter_map(|(m, name)| self.moment(m, name, all, cx)).collect();
        let timed = is_timed(p, main.as_deref());
        if timed {
            lines.extend(self.speed_rows(all, !picture.is_empty(), cx));
        }
        let both: Vec<Id> = picture.iter().chain(sound).copied().collect();
        let shown = both.iter().filter_map(|id| clip_of(p, *id)).all(|c| c.enabled);
        let ids = both.clone();
        let row = patch(if picture.is_empty() { "Heard" } else { "Shown" }, (shown, differ(p, &both, |c| c.enabled)), ids, |on| ClipPatch { enabled: Some(on), ..Default::default() }, cx);
        lines.push(row.after_a_gap());
        if let Some(c) = &main {
            if all.len() == 1 {
                let ids = both.clone();
                let kind = inputs::Kind { placeholder: "Name", rows: 1, ..Default::default() };
                let input = self.inputs.get(
                    format!("name {}", c.id),
                    &c.name,
                    kind,
                    move |text, phase, _, cx| {
                        if phase == Phase::Done && !text.trim().is_empty() {
                            let patch = Box::new(ClipPatch { name: Some(text.trim().into()), ..Default::default() });
                            run_all("Rename the clip", vec![Command::UpdateClips { ids: ids.clone(), patch }], cx);
                        }
                    },
                    window,
                    cx,
                );
                lines.push(with_field("name", "Name", &input, cx));
            }
            let ids = both.clone();
            lines.push(label_row(c.label, differ(p, &both, |c| c.label), move |n, cx| {
                let patch = Box::new(ClipPatch { label: Some(n), ..Default::default() });
                run_all("Change the label", vec![Command::UpdateClips { ids: ids.clone(), patch }], cx);
            }, cx));
        }
        if timed {
            lines.extend(self.more_speed(all, !picture.is_empty(), cx));
        }
        if let ([_], Some(c)) = (all, &main) {
            lines.extend(self.missing(c, cx));
        }
        Column { note: (all.len() > 1).then(|| format!("{} clips", all.len()).into()), ..Column::new("clip", "Clip", lines) }
    }

    /// Rows for these settings, those that stand untouched and are seldom needed drawn weaker, and what was changed.
    #[allow(clippy::too_many_arguments)]
    pub fn part(&mut self, def: &'static Def, keys: &[&str], clips: &[Id], group: &str, p: &Project, window: &mut Window, cx: &mut Context<Self>) -> (Vec<Line>, Vec<(&'static ParamDef, Vec<Spot>)>) {
        let at = app(cx).read(cx).playhead();
        let (mut lines, mut changed) = (vec![], vec![]);
        for d in keys.iter().filter_map(|k| def.param(k)) {
            let spots = self.spots_for(d.key, clips, group, p);
            if spots.is_empty() {
                continue;
            }
            let touched = look(&spots, d, p, at).changed;
            if touched {
                changed.push((d, spots.clone()));
            }
            lines.push(self.setting(d, spots, window, cx).weak(!touched && OPTIONAL.contains(&d.key)));
        }
        (lines, changed)
    }

    /// Where the picture lies in the frame, and how it moves.
    fn picture(&mut self, p: &Project, main: &Clip, clips: &[Id], window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let def = &*registry::TRANSFORM;
        let list: Vec<&Clip> = clips.iter().filter_map(|id| clip_of(p, *id)).map(|c| &**c).collect();
        if list.iter().all(|c| matches!(c.content, Content::Adjustment)) {
            let Some(d) = def.param("opacity") else { return vec![] };
            let strength = self.setting_as("Strength", d, self.spots_for("opacity", clips, "transform", p), window, cx);
            return vec![Column::new("picture", "Look", vec![strength, self.blend(clips, p, cx)])];
        }
        // Drawn clips always have the size of the film.
        let fits = list.iter().any(|c| matches!(c.content, Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. }));
        let mut keys = vec!["position", "scale", "rotation", "opacity"];
        if fits {
            keys.push("fit");
        }
        let (mut lines, mut changed) = self.part(def, &keys, clips, "transform", p, window, cx);
        lines.push(self.blend(clips, p, cx));
        lines.extend(self.crop(clips, p, cx).map(Line::after_a_gap));
        let (corners, more) = self.part(def, &["corner_radius"], clips, "transform", p, window, cx);
        lines.extend(corners);
        changed.extend(more);
        let deep = main.three_d;
        lines.push(patch("Depth", (deep, differ(p, clips, |c| c.three_d)), clips.to_vec(), |on| ClipPatch { three_d: Some(on), ..Default::default() }, cx).weak(!deep));
        lines.extend(self.parent(p, main, clips, cx));
        if let [_] = clips {
            lines.extend(self.matte(p, main, cx));
        }
        let keyframes: usize = main.transform.values().map(|q| q.keys.len()).sum();
        let note = match keyframes {
            0 => None,
            1 => Some("1 keyframe".into()),
            n => Some(SharedString::from(format!("{n} keyframes"))),
        };
        let first = Column { note, changed, ..Column::new("picture", "Picture", lines) };
        let mut keys = vec!["anchor", "skew", "flip_x", "flip_y"];
        if deep {
            keys.extend(["z", "rotation_x", "rotation_y"]);
        }
        let (mut lines, changed) = self.part(def, &keys, clips, "transform", p, window, cx);
        lines.push(patch("Blur of movement", (main.motion_blur, differ(p, clips, |c| c.motion_blur)), clips.to_vec(), |on| ClipPatch { motion_blur: Some(on), ..Default::default() }, cx).after_a_gap());
        let (path, more) = self.part(def, &["spatial_curve", "auto_orient"], clips, "transform", p, window, cx);
        lines.extend(path);
        let changed = changed.into_iter().chain(more).collect();
        vec![first, Column { changed, ..Column::new("shape", "Shape and movement", lines) }]
    }

    fn blend(&self, clips: &[Id], p: &Project, cx: &mut Context<Self>) -> Line {
        let have: Vec<Blend> = clips.iter().filter_map(|id| Some(clip_of(p, *id)?.blend)).collect();
        let on = have.last().and_then(|b| Blend::ALL.iter().position(|x| x == b));
        let mixed = have.windows(2).any(|w| w[0] != w[1]);
        let ids = clips.to_vec();
        let pick = select("blend", Blend::ALL.iter().map(|b| Choose::from(b.label())).collect(), on, move |i, _, cx| {
            let patch = Box::new(ClipPatch { blend: Some(Blend::ALL[i]), ..Default::default() });
            run_all("Change how it mixes", vec![Command::UpdateClips { ids: ids.clone(), patch }], cx);
        });
        line("blend", "Mixes as", pick.mixed(mixed), cx)
    }

    /// What is cut off at the four sides, in one row.
    fn crop(&self, clips: &[Id], p: &Project, cx: &mut Context<Self>) -> Option<Line> {
        const SIDES: [(&str, &str); 4] = [("crop_left", "Left"), ("crop_top", "Top"), ("crop_right", "Right"), ("crop_bottom", "Bottom")];
        let at = app(cx).read(cx).playhead();
        let mut sides = vec![];
        let mut touched = false;
        for (i, (key, name)) in SIDES.into_iter().enumerate() {
            let def = registry::TRANSFORM.param(key)?;
            let spots = self.spots_for(key, clips, "transform", p);
            if spots.is_empty() {
                continue;
            }
            let seen = look(&spots, def, p, at);
            touched |= seen.changed;
            let one = number(key, seen.value.num()).range(0., 100.).step(0.5).decimals(1).default(0.).mixed(seen.is_mixed());
            let one = if i == 3 { one.unit("%") } else { one };
            let one = one.on_change(move |v, phase, _, cx| change("Change the crop", &spots, |_| Value::Num(v), phase, cx));
            sides.push(div().id(name).child(one).tooltip(tip(name, None)).into_any_element());
        }
        (!sides.is_empty()).then(|| line("crop", "Crop", super::rows::together(sides, cx), cx).weak(!touched))
    }

    /// The clip that this one goes along with.
    fn parent(&self, p: &Project, main: &Clip, clips: &[Id], cx: &mut Context<Self>) -> Option<Line> {
        let list = beside(p, main, |_| true);
        // A clip cannot follow one that follows it.
        let list: Vec<_> = list.into_iter().filter(|(id, ..)| !clips.contains(id) && !follows(p, *id, main.id)).collect();
        if list.is_empty() && main.parent.is_none() {
            return None;
        }
        let on = main.parent.map_or(Some(0), |now| list.iter().position(|l| l.0 == now).map(|i| i + 1));
        let ids: Vec<Id> = std::iter::once(0).chain(list.iter().map(|l| l.0)).collect();
        let mine = clips.to_vec();
        let names = std::iter::once(Choose::from("None")).chain(list.into_iter().map(|l| l.1)).collect();
        let pick = select("parent", names, on, move |i, _, cx| {
            let patch = Box::new(ClipPatch { parent: Some(ids[i]), ..Default::default() });
            run_all("Change the parent", vec![Command::UpdateClips { ids: mine.clone(), patch }], cx);
        });
        Some(line("parent", "Parent", pick.mixed(differ(p, clips, |c| c.parent)), cx).weak(main.parent.is_none()))
    }

    /// The clip whose shape cuts this one out.
    fn matte(&self, p: &Project, main: &Clip, cx: &mut Context<Self>) -> Option<Line> {
        let held = main.masks.iter().find_map(|m| match m.shape {
            MaskShape::Matte { clip, luma } => Some((m.id, clip, luma)),
            _ => None,
        });
        let list = beside(p, main, |c| !matches!(c.content, Content::Adjustment | Content::Camera | Content::Null));
        if list.is_empty() && held.is_none() {
            return None;
        }
        let on = held.map_or(Some(0), |h| list.iter().position(|l| l.0 == h.1).map(|i| i + 1));
        let ids: Vec<Id> = list.iter().map(|l| l.0).collect();
        let clip = main.id;
        let names = std::iter::once(Choose::from("None")).chain(list.into_iter().map(|l| l.1)).collect();
        let pick = select("matte", names, on, move |i, _, cx| {
            let shape = |luma| MaskShape::Matte { clip: ids[i - 1], luma };
            let command = match (held, i) {
                (None, 0) => return,
                (Some((id, ..)), 0) => Command::RemoveMask { id },
                (Some((id, _, luma)), _) => Command::UpdateMask { id, patch: MaskPatch { shape: Some(shape(luma)), ..Default::default() } },
                (None, _) => Command::AddMask { clip, shape: shape(false), params: ParamMap::new(), patch: MaskPatch::default() },
            };
            run_all("Change the matte", vec![command], cx);
        });
        Some(line("matte", "Matte", pick, cx).weak(held.is_none()))
    }

    /// The words of a title or a caption and everything about their letters.
    fn letters_of(&mut self, p: &Project, main: &Clip, clips: &[Id], caption: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let one = clips.len() == 1;
        let words = if one && !caption { super::side::words_of(p, main) } else { vec![] };
        let mut first = vec![];
        if one && caption {
            first.push(self.caption_words(main, window, cx));
        } else if one {
            first.push(self.words(&words, window, cx));
            if words.len() > 1 {
                first.extend(self.which_words(&words, cx));
            }
        }
        let holder = self.chosen_words(&words).and_then(|w| w.spot("text").holder(p).map(|h| h.0.clone())).unwrap_or_else(|| main.clone());
        let Some(def) = content_def(&holder).or_else(|| registry::generator("title")) else { return vec![Column::new("text", "Text", first)] };
        let known = |k: &str| def.param(k).map(|d| holder.params.get(k).map_or_else(|| d.default_value(), |q| q.value.clone()));
        let at = app(cx).read(cx).playhead();
        let mut out = vec![];
        let groups = LETTERS.iter().map(|g| (g.id, g.name, g.keys.to_vec())).chain([("more", "More", rest(def))]);
        for (id, name, keys) in groups {
            let (mut lines, mut changed) = (std::mem::take(&mut first), vec![]);
            for d in keys.iter().filter_map(|k| def.param(k)).filter(|d| d.key != "text" && is_used(d.key, &known)) {
                let spots = self.letters(d.key, p, clips, &words);
                if spots.is_empty() {
                    continue;
                }
                let touched = look(&spots, d, p, at).changed;
                if touched {
                    changed.push((d, spots.clone()));
                }
                match d.key {
                    "place" => lines.extend(self.place_row(spots.clone(), cx)),
                    "highlight" => lines.extend(self.lights_row(spots.clone(), cx)),
                    _ => {}
                }
                let line = match d.key {
                    "place" => self.how_low(spots, cx),
                    "highlight" => self.setting_as("How they light up", d, spots, window, cx),
                    _ => self.setting(d, spots, window, cx),
                };
                lines.push(line.weak(!touched && OPTIONAL.contains(&d.key)));
            }
            if !lines.is_empty() {
                let name = if id == "text" && caption { "Caption" } else { name };
                out.push(Column { changed, ..Column::new(id, name, lines) });
            }
        }
        if let (true, true, Some(first)) = (one, caption, out.first_mut()) {
            first.lines.extend(self.look_for_all(p, main, cx));
        }
        out
    }

    /// How far down the frame a caption lies.
    fn how_low(&self, spots: Vec<Spot>, cx: &mut Context<Self>) -> Line {
        let s = app(cx).read(cx);
        let now = registry::generator("caption").and_then(|d| d.param("place")).map(|d| look(&spots, d, &s.project, s.playhead()));
        let y = now.as_ref().map_or(0.86, |n| n.value.point()[1]);
        let field = number("low", y * 100.).range(0., 100.).step(0.5).decimals(0).unit("%").default(86.).mixed(now.is_some_and(|n| n.is_mixed()));
        line("low", "Down the frame", field.on_change(move |v, phase, _, cx| change("Change the place", &spots, |old| Value::from([old.point()[0], v / 100.]), phase, cx)), cx)
    }

    /// Gives all captions of the track the look of this one.
    fn look_for_all(&self, p: &Project, main: &Clip, cx: &mut Context<Self>) -> Vec<Line> {
        let Some((track, _)) = find_clip(p.active(), main.id) else { return vec![] };
        let (id, clip) = (track.id, main.id);
        let own = main.params.keys().any(|k| k != "text");
        let why: Why = if track.clips.len() < 2 { Some("There is only one caption".into()) } else { (!own).then(|| "This caption looks like all others".into()) };
        let use_it = action(
            "for-all",
            "Use this look for all captions",
            why,
            move |_, cx| {
                let list = same_look(&app(cx).read(cx).project, clip);
                run_all("Change the look of all captions", list, cx);
            },
            cx,
        );
        let all = action("all", "Change all captions", None, move |_, cx| pick_track(id, cx), cx);
        vec![use_it.after_a_gap(), all]
    }

    /// The sound of the clips.
    fn sound(&mut self, p: &Project, clips: &[Id], window: &mut Window, cx: &mut Context<Self>) -> Column {
        let keys: Vec<&str> = registry::STRIP.params.iter().map(|d| d.key).collect();
        let (mut lines, changed) = self.part(&registry::STRIP, &keys, clips, "audio", p, window, cx);
        lines.push(self.pitch(p, clips, cx));
        if let Some((track, _)) = clips.last().and_then(|id| find_clip(p.active(), *id)) {
            let id = track.id;
            let to = action("track", format!("Settings of {}", track.name), None, move |_, cx| pick_track(id, cx), cx);
            lines.push(to.after_a_gap());
        }
        Column { changed, ..Column::new("sound", "Sound", lines) }
    }

    /// The pitch in half tones. It is an effect, which is added with the first change.
    fn pitch(&self, p: &Project, clips: &[Id], cx: &mut Context<Self>) -> Line {
        let list: Vec<&Clip> = clips.iter().filter_map(|id| clip_of(p, *id)).map(|c| &**c).collect();
        let of = |c: &Clip| c.audio.effects.iter().find(|e| e.kind == "pitch").map_or(0., |e| e.params.get("semitones").map_or(0., |q| q.value.num()));
        let now = list.last().map_or(0., |c| of(c));
        let mixed = list.iter().any(|c| of(c) != now);
        let has: Vec<(Id, Option<Id>)> = list.iter().map(|c| (c.id, c.audio.effects.iter().find(|e| e.kind == "pitch").map(|e| e.id))).collect();
        let field = number("pitch", now).range(-24., 24.).step(1.).decimals(1).unit("half tones").default(0.).mixed(mixed).on_change(move |v, phase, _, cx| {
            let set = |(id, fx): &(Id, Option<Id>)| match fx {
                Some(fx) => Command::SetParam { clip: *id, path: format!("audiofx.{fx}.semitones"), value: v.into() },
                None => Command::AddEffect { target: Target::ClipAudio { id: *id }, kind: "pitch".into(), params: ParamMap::from([("semitones".to_string(), Value::Num(v).into())]), index: None },
            };
            let list = if phase == Phase::Cancel { vec![] } else { has.iter().map(set).collect() };
            app(cx).update(cx, |s, cx| _ = s.slide("Change the pitch", list, phase, cx));
        });
        line("pitch", "Pitch", field, cx).weak(now == 0. && !mixed)
    }

    /// The effects of clips: their columns in the tool Effects, and only their names in All settings.
    fn effects_of_clips(&mut self, clips: &[Id], sound: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let targets: Vec<Target> = clips.iter().map(|id| if sound { Target::ClipAudio { id: *id } } else { Target::Clip { id: *id } }).collect();
        if self.mode == Mode::Settings {
            return self.effect_names_of(targets, cx).into_iter().collect();
        }
        self.effect_columns_of(targets, window, cx)
    }
}

fn pick_track(id: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| s.set_selection(crate::state::Selection { track: Some(id), ..Default::default() }, cx));
}

/// Moves the look of a caption into the look of its track. Captions that differ in the same settings follow.
fn same_look(p: &Project, clip: Id) -> Vec<Command> {
    let Some((track, main)) = find_clip(p.active(), clip) else { return vec![] };
    let own: Vec<_> = main.params.iter().filter(|(k, _)| *k != "text").collect();
    if own.is_empty() {
        return vec![];
    }
    let mut style = track.style.clone();
    style.extend(own.iter().map(|(k, q)| ((*k).clone(), Param::from(q.value.clone()))));
    let mut out = vec![Command::UpdateTrack { id: track.id, patch: TrackPatch { style: Some(style), ..Default::default() } }];
    for c in track.clips.iter().filter(|c| c.id != clip) {
        let differs = own.iter().filter(|(k, q)| c.params.get(*k).is_some_and(|o| o.value != q.value));
        out.extend(differs.map(|(k, q)| Command::SetParam { clip: c.id, path: format!("content.{k}"), value: q.value.clone() }));
    }
    out
}

/// The title of a part. A right click puts everything in it back.
fn title(name: SharedString, count: Option<SharedString>, changed: Vec<(&'static ParamDef, Vec<Spot>)>, cx: &App) -> AnyElement {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    let label = format!("Set back everything in {name}");
    let menu = move |e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
        let (changed, label) = (changed.clone(), label.clone());
        let why: Why = changed.is_empty().then(|| "Nothing was changed here".into());
        let back = item(label.clone(), move |_, cx| {
            let s = app(cx);
            let list = {
                let s = s.read(cx);
                changed.iter().flat_map(|(d, spots)| spots.iter().flat_map(|x| x.reset(&s.project, s.playhead(), d))).collect()
            };
            run_all(&label, list, cx);
        });
        open_menu(Place::At(e.position), vec![back.icon("restore").off(why).into()], window, cx);
    };
    h().id("title")
        .size_full()
        .gap(px(8.))
        .on_mouse_down(MouseButton::Right, menu)
        .child(z.body.medium().on(div()).flex_1().min_w_0().truncate().text_color(t.text).child(name))
        .children(count.map(|c| fact_type(&c, z.label).on(div()).flex_none().text_color(t.dim).child(c)))
        .into_any_element()
}

/// A switch that is a property of the clip and not a setting of the registry.
/// A switch of the clip itself: whether it is on, and whether the selected clips differ.
pub fn patch(name: &'static str, (on, mixed): (bool, bool), ids: Vec<Id>, make: fn(bool) -> ClipPatch, cx: &App) -> Line {
    let switch = toggle(name, on).on_change(move |on, _, cx| {
        let label = format!("{name}: {}", if on { "on" } else { "off" });
        run_all(&label, vec![Command::UpdateClips { ids: ids.clone(), patch: Box::new(make(on)) }], cx);
    });
    line(name, name, turn(switch, mixed, cx), cx)
}

/// The label of a clip, a file or a marker: a number in the film file, without a colour (section 14 of the design).
pub fn label_row(now: u8, mixed: bool, set: impl Fn(u8, &mut App) + 'static, cx: &App) -> Line {
    let names = std::iter::once("None".to_string()).chain((1..=LABEL_COUNT).map(|n| format!("Label {n}")));
    line("label", "Label", select("label", names.map(Choose::from).collect(), Some(usize::from(now)), move |i, _, cx| set(i as u8, cx)).mixed(mixed), cx)
}

/// Clips of other tracks that are seen at the same time, for a list to choose from. The upper tracks come first.
fn beside(p: &Project, main: &Clip, takes: fn(&Clip) -> bool) -> Vec<(Id, Choose)> {
    let q = p.active();
    let mut out = vec![];
    for t in q.tracks_of(TrackKind::Video).rev() {
        let from = t.clips.partition_point(|c| c.end() <= main.start);
        for c in t.clips[from..].iter().take_while(|c| c.start < main.end()).filter(|c| c.id != main.id && takes(c)) {
            let name = if c.name.trim().is_empty() { "Without a name".into() } else { SharedString::from(c.name.clone()) };
            out.push((c.id, Choose { label: name, note: Some(t.name.clone().into()), ..Default::default() }));
        }
    }
    out.truncate(200);
    out
}

/// Whether `clip` hangs on `on`, itself or through others.
fn follows(p: &Project, clip: Id, on: Id) -> bool {
    let mut now = clip;
    for _ in 0..64 {
        match clip_of(p, now).and_then(|c| c.parent) {
            Some(up) if up == on => return true,
            Some(up) => now = up,
            None => return false,
        }
    }
    true
}

/// Whether a clip has footage that can run faster or slower.
pub fn is_timed(p: &Project, c: Option<&Clip>) -> bool {
    c.is_some_and(|c| match &c.content {
        Content::Media { media } => p.media(*media).is_none_or(|m| m.kind != MediaKind::Image),
        Content::Sequence { .. } => p.title_of(c).is_none(),
        Content::Multicam { .. } => true,
        _ => false,
    })
}

/// "Later clips move along" is about the speed of every clip, so it is kept and not a part of the film.
pub fn moves_along(cx: &App) -> Line {
    let on = kept(cx).ripple;
    line("ripple", "Later clips move along", plain(toggle("ripple", on).on_change(move |on, _, cx| keep(cx, |k| k.ripple = on))), cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_part_goes_on_in_the_next_column() {
        let rows = |n: usize| vec![(28., false); n];
        assert_eq!(flow(&rows(8), 240., 10.), [0..8]);
        assert_eq!(flow(&rows(20), 240., 10.), [0..8, 8..16, 16..20]);
        assert_eq!(flow(&[], 240., 10.), [0..0], "an empty part still has its title");
        // The gap above a group counts, but not at the top of a column.
        let mut some = rows(10);
        some[8].1 = true;
        assert_eq!(flow(&some, 9. * 28., 10.), [0..8, 8..10]);
        // A row that is higher than the room stands alone.
        assert_eq!(flow(&[(28., false), (300., false), (28., false)], 240., 10.), [0..1, 1..2, 2..3]);
    }

    #[test]
    fn every_row_stands_in_one_column_and_in_order() {
        for room in [90., 171., 240., 611.] {
            let lines: Vec<(f32, bool)> = (0..37).map(|i| ([28., 28., 46., 132.][i % 4], i % 5 == 0)).collect();
            let parts = flow(&lines, room, 6.);
            assert_eq!(parts.iter().cloned().flatten().collect::<Vec<_>>(), (0..37).collect::<Vec<_>>());
            for p in parts.iter().filter(|p| p.len() > 1) {
                let high: f32 = lines[p.clone()].iter().enumerate().map(|(i, l)| l.0 + if l.1 && i > 0 { 6. } else { 0. }).sum();
                assert!(high <= room + 0.5, "{high} in {room}");
            }
        }
    }
}
