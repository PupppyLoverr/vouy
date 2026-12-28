//! The rows of the right side: what is needed most of what is selected, cut from the end when the side is low.

use std::sync::Arc;

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use vv_core::model::{Clip, Content, Project};
use vv_core::{Command, Id, Value, registry};

use super::kinds::{Kind, Row, Room, fits, gap_before, kind_of, rows_of, shared};
use super::near::find_clip;
use super::rows::{Line, OUT, change, room, line, note, row_high, run_all, turn};
use super::spot::{Owner, Spot, content_def, look};
use super::time::{Moment, crossed, one_after_another, seen, trims};
use super::{Body, Subject, each, inputs, take_cursor};
use crate::files;
use crate::state::app;
use crate::theme::Sizes;
use crate::ui::*;

/// Under the field with the words.
const UNDER_TEXT: f32 = 6.;

/// One text of a title. A title made of one text clip is its own layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub title: Id,
    pub layer: Id,
    pub text: String,
}

impl Words {
    pub fn spot(&self, key: &str) -> Spot {
        let path = SharedString::from(format!("content.{key}"));
        if self.title == self.layer { Spot::clip(self.title, path) } else { Spot { owner: Owner::Layer { title: self.title, layer: self.layer }, path } }
    }

    /// The layer as commands name it.
    fn named(&self) -> Option<Id> {
        (self.title != self.layer).then_some(self.layer)
    }

    /// The first words, for a list of texts.
    pub fn short(&self) -> SharedString {
        let first = self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Empty text");
        let cut: String = first.chars().take(24).collect();
        if cut.len() < first.len() { format!("{cut}\u{2026}").into() } else { cut.into() }
    }
}

/// The texts of a title, from the upper one down.
pub fn words_of(p: &Project, clip: &Clip) -> Vec<Words> {
    if let Some(text) = clip.text() {
        return vec![Words { title: clip.id, layer: clip.id, text: text.into() }];
    }
    let Some(inner) = p.title_of(clip) else { return vec![] };
    let high = |c: &Clip| c.transform.get("position").map_or(0., |q| q.value.point()[1]);
    let mut all: Vec<(f64, Words)> = inner.clips().filter_map(|(_, c)| Some((high(c), Words { title: clip.id, layer: c.id, text: c.text()?.into() }))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|w| w.1).collect()
}

/// More rows than this are for All settings.
const MOST: usize = 8;

/// The places of a caption: the name, and how far down the frame it lies.
const PLACES: [(&str, f64); 3] = [("High", 0.14), ("Middle", 0.5), ("Low", 0.86)];

/// What a caption that lies this far down is called.
fn place_name(y: f64) -> usize {
    if y < 1. / 3. { 0 } else if y < 2. / 3. { 1 } else { 2 }
}

impl Body {
    pub(super) fn side(&mut self, subject: Subject, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let z = *Sizes::get(cx);
        let gap = f32::from(z.gap_rows);
        let room = self.room.1 - gap;
        // The pictures at the playhead are arranged from one of them, never from the settings of the film.
        let clips = matches!(subject, Subject::Clips { .. });
        // The rows of clips are counted where they are chosen.
        let most = if clips { usize::MAX } else { MOST };
        let mut lines = match subject {
            Subject::Clips { picture, sound } => self.side_of_clips(&picture, &sound, room, window, cx),
            Subject::Transition(id) => flat(self.transition(id, window, cx)),
            Subject::Gap(track, frame) => flat(self.gap(track, frame, cx)),
            Subject::Marker(id) => flat(self.marker(id, window, cx)),
            Subject::Scene(id) => flat(self.scene(id, window, cx)),
            Subject::Track(id) => self.track_side(id, window, cx),
            Subject::Files(ids) => flat(self.files(ids, window, cx)),
            Subject::Film => self.film_side(cx),
        };
        let mut left = cut(&mut lines, room, gap, most);
        if clips && (self.over.len() > 1 || self.picked_pictures(cx) > 1) {
            let ids = self.to_arrange(cx);
            let cards = self.arrange_cards(&ids, self.room.0, cx);
            if let Some(cards) = cards.filter(|c| c.high + gap <= left) {
                lines.push(cards.after_a_gap());
            } else if let Some(row) = self.arrange_row(ids, cx) {
                // The arrangements stay in reach, also in a low side.
                while left < row.high + gap && lines.len() > 3 {
                    let gone = lines.pop().map_or(0., |l| l.high + if l.gap { gap } else { 0. });
                    left += gone;
                }
                if row.high + gap <= left {
                    lines.push(row.after_a_gap());
                }
            }
        }
        let rows = lines.into_iter().enumerate().map(|(i, l)| div().w_full().when(l.gap && i > 0, |d| d.pt(z.gap_rows)).child(l.el));
        // The controls have room around their text, so the column stands out by it and the text ends at the margin.
        v().pt(z.gap_rows).mr(px(-OUT)).children(rows).into_any_element()
    }

    fn side_of_clips(&mut self, picture: &[Id], sound: &[Id], room: f32, window: &mut Window, cx: &mut Context<Self>) -> Vec<Line> {
        let project = app(cx).read(cx).project.clone();
        let q = project.active();
        let all = each(q, picture, sound);
        let found: Vec<(Kind, Arc<Clip>)> = all.iter().filter_map(|id| find_clip(q, *id)).map(|(t, c)| (kind_of(&project, t, c), c.clone())).collect();
        let Some((kind, main)) = found.last().cloned() else { return vec![] };
        let z = *Sizes::get(cx);
        let mut out = vec![];
        if let [_] = found.as_slice() {
            out.extend(self.missing(&main, cx));
        }
        let words = if found.len() == 1 && kind == Kind::Title { words_of(&project, &main) } else { vec![] };
        let mut rows = match found.len() {
            1 => rows_of(kind, words.len()),
            _ => shared(&found.iter().map(|f| f.0).collect::<Vec<_>>(), one_after_another(q, &all)),
        };
        if rows.is_empty() {
            return vec![note("These clips share no setting.", 1, cx)];
        }
        let taken: f32 = out.iter().map(|l| l.high).sum();
        let text = if words.len() > 1 { (f32::from(z.h_field) + 4.) * words.len() as f32 } else { f32::from(z.h_area) + 4. } + UNDER_TEXT;
        rows.truncate(fits(&rows, &Room { height: room - taken, row: row_high(cx), gap: z.gap_rows.into(), text }));
        for (i, row) in rows.iter().enumerate() {
            let made = self.face(*row, &project, kind, &all, &main, &words, window, cx);
            out.extend(made.map(|l| if gap_before(&rows, i) { l.after_a_gap() } else { l }));
        }
        out
    }

    /// One row of the right side.
    #[allow(clippy::too_many_arguments)]
    fn face(&mut self, row: Row, p: &Arc<Project>, kind: Kind, all: &[Id], main: &Arc<Clip>, words: &[Words], window: &mut Window, cx: &mut Context<Self>) -> Option<Line> {
        let shape = |me: &mut Self, key: &str, name: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>| {
            let def = registry::TRANSFORM.param(key)?;
            let spots = me.spots_for(key, all, "transform", p);
            Some(match name {
                Some(name) => me.setting_as(name, def, spots, window, cx),
                None => me.setting(def, spots, window, cx),
            })
        };
        let sound = |me: &mut Self, key: &str, window: &mut Window, cx: &mut Context<Self>| {
            let def = registry::STRIP.param(key)?;
            Some(me.setting(def, me.spots_for(key, all, "audio", p), window, cx))
        };
        match row {
            Row::Text if kind == Kind::Caption => Some(self.caption_words(main, window, cx)),
            Row::Text => Some(self.words(words, window, cx)),
            Row::Layer => self.which_words(words, cx),
            Row::In => self.moment(Moment::In, if kind == Kind::Caption { "Start" } else { "In" }, all, cx),
            Row::Out => self.moment(Moment::Out, if kind == Kind::Caption { "End" } else { "Out" }, all, cx),
            Row::Length => self.moment(Moment::Length, "Length", all, cx),
            Row::Size => shape(self, "scale", None, window, cx),
            Row::Position => shape(self, "position", None, window, cx),
            Row::Rotation => shape(self, "rotation", None, window, cx),
            Row::Opacity => shape(self, "opacity", None, window, cx),
            Row::Strength => shape(self, "opacity", Some("Strength"), window, cx),
            Row::Speed => Some(self.speed_row(all, cx)),
            Row::Font | Row::Letters => {
                let key = if row == Row::Font { "font" } else { "size" };
                let spots = self.letters(key, p, all, words);
                let def = registry::generator(if kind == Kind::Caption { "caption" } else { "title" })?.param(key)?;
                (!spots.is_empty()).then(|| self.setting(def, spots, window, cx))
            }
            Row::Place => self.place_row(self.spots_for("place", all, "content", p), cx),
            Row::Lights => self.lights_row(self.spots_for("highlight", all, "content", p), cx),
            Row::Level => sound(self, "volume", window, cx),
            Row::FadeIn => sound(self, "fade_in", window, cx),
            Row::FadeOut => sound(self, "fade_out", window, cx),
            Row::Camera => self.camera_row(p, main, cx),
            Row::SoundFrom => self.sound_from_row(p, main, cx),
            Row::Own(i) => {
                let def = content_def(main)?;
                let known = |k: &str| def.param(k).map(|d| main.params.get(k).map_or_else(|| d.default_value(), |q| q.value.clone()));
                let param = def.params.iter().filter(|d| super::groups::is_used(d.key, &known)).nth(i)?;
                let spots = self.spots_for(param.key, all, "content", p);
                (!spots.is_empty()).then(|| self.setting(param, spots, window, cx))
            }
        }
    }

    /// Where a setting of the letters is: in the text that was chosen, or in every text of several clips.
    pub fn letters(&self, key: &str, p: &Project, all: &[Id], words: &[Words]) -> Vec<Spot> {
        if !words.is_empty() {
            return self.chosen_words(words).map(|w| w.spot(key)).into_iter().collect();
        }
        let mut out = self.spots_for(key, all, "content", p);
        out.extend(all.iter().filter_map(|id| super::clip_of(p, *id)).filter(|c| p.title_of(c).is_some()).flat_map(|c| words_of(p, c)).map(|w| w.spot(key)));
        out
    }

    /// The text that the rows of the letters are about.
    pub fn chosen_words<'a>(&self, words: &'a [Words]) -> Option<&'a Words> {
        words.iter().find(|w| Some(w.layer) == self.layer).or(words.first())
    }

    /// The fields for the words of a title. One text has room for a few lines, several have a line each.
    pub fn words(&mut self, words: &[Words], window: &mut Window, cx: &mut Context<Self>) -> Line {
        let z = *Sizes::get(cx);
        let one = words.len() < 2;
        let mut fields = v().w_full().pr(px(OUT)).gap(px(4.));
        for w in words {
            let kind = inputs::Kind { placeholder: "Type the text", rows: if one { 3 } else { 1 }, live: true, ..Default::default() };
            let (clip, layer) = (w.title, w.named());
            let input = self.inputs.get(
                format!("words {} {}", w.title, w.layer),
                &w.text,
                kind,
                move |text, phase, _, cx| {
                    let command = Command::SetTitleText { clip, text: text.into(), layer };
                    app(cx).update(cx, |s, cx| s.slide("Change the text", if phase == Phase::Cancel { vec![] } else { vec![command] }, phase, cx).ok());
                },
                window,
                cx,
            );
            if words.first() == Some(w) {
                take_cursor(&[clip], &input, window, cx);
            }
            if gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window) {
                self.layer = Some(w.layer);
            }
            fields = fields.child(field(&input).side());
        }
        let high = if one { f32::from(z.h_area) } else { (f32::from(z.h_field) + 4.) * words.len() as f32 - 4. } + 4. + UNDER_TEXT;
        room(high, 0., fields)
    }

    /// Which text of a title the next rows change.
    pub fn which_words(&mut self, words: &[Words], cx: &mut Context<Self>) -> Option<Line> {
        let on = self.chosen_words(words)?.layer;
        let ids: Vec<Id> = words.iter().map(|w| w.layer).collect();
        let me = cx.entity();
        let names = words.iter().map(|w| Choose::from(w.short())).collect();
        let pick = select("layer", names, ids.iter().position(|id| *id == on), move |i, _, cx| {
            me.update(cx, |b, cx| {
                b.layer = Some(ids[i]);
                cx.notify();
            })
        });
        Some(line("layer", "Text", pick, cx))
    }

    pub fn caption_words(&mut self, c: &Clip, window: &mut Window, cx: &mut Context<Self>) -> Line {
        let z = *Sizes::get(cx);
        let clip = c.id;
        let text = c.params.get("text").map(|p| p.value.text()).unwrap_or_default();
        let kind = inputs::Kind { placeholder: "Type the caption", rows: 3, live: true, ..Default::default() };
        let input = self.inputs.get(
            format!("caption {clip}"),
            &text,
            kind,
            move |text, phase, _, cx| {
                let command = Command::SetCaptionText { clip, text: text.into() };
                app(cx).update(cx, |s, cx| s.slide("Change the caption", if phase == Phase::Cancel { vec![] } else { vec![command] }, phase, cx).ok());
            },
            window,
            cx,
        );
        take_cursor(&[clip], &input, window, cx);
        let high = f32::from(z.h_area) + 4. + UNDER_TEXT;
        room(high, OUT, field(&input).side())
    }

    /// In, Out or Length.
    pub fn moment(&self, m: Moment, name: &'static str, all: &[Id], cx: &mut Context<Self>) -> Option<Line> {
        let s = app(cx);
        let s = s.read(cx);
        let q = s.sequence();
        let (now, mixed) = seen(q, all, m)?;
        let locked = all.iter().filter_map(|id| find_clip(q, *id)).all(|(t, _)| t.locked);
        let ids = all.to_vec();
        let number = number(name, now as f64)
            .timecode(q.settings.rate)
            .range(if m == Moment::Length { 1. } else { 0. }, 1e9)
            .mixed(mixed)
            .off(locked.then(|| "The track is locked".into()))
            .on_change(move |v, phase, _, cx| {
                app(cx).update(cx, |s, cx| {
                    let typed = phase == Phase::Done && crate::trimming::now(cx).is_none();
                    if let Some(why) = crossed(s.sequence(), &ids, m, v.round() as i64).filter(|_| typed) {
                        _ = s.slide(m.label(), vec![], Phase::Cancel, cx);
                        return toast(Tone::Info, why, cx);
                    }
                    let list = if phase == Phase::Cancel { vec![] } else { trims(s.sequence(), &ids, m, v.round() as i64) };
                    if s.slide(m.label(), list, phase, cx).is_ok() && typed && seen(s.sequence(), &ids, m).is_some_and(|(now, _)| now != v.round() as i64) {
                        toast(Tone::Info, "The clip stops there, at its neighbour or at the end of its footage.", cx);
                    }
                });
            });
        Some(line(name, name, number, cx))
    }

    /// Low, middle or high.
    pub fn place_row(&mut self, spots: Vec<Spot>, cx: &mut Context<Self>) -> Option<Line> {
        let def = registry::generator("caption")?.param("place")?;
        let s = app(cx).read(cx);
        let now = look(&spots, def, &s.project, s.playhead());
        spots.first()?;
        let pick = select("place", PLACES.iter().map(|p| Choose::from(p.0)).collect(), Some(place_name(now.value.point()[1])), move |i, _, cx| {
            change("Change the place", &spots, |old| Value::from([old.point()[0], PLACES[i].1]), Phase::Done, cx)
        });
        Some(line("place", "Place", pick.mixed(now.is_mixed()), cx))
    }

    pub fn lights_row(&mut self, spots: Vec<Spot>, cx: &mut Context<Self>) -> Option<Line> {
        let def = registry::generator("caption")?.param("highlight")?;
        let s = app(cx).read(cx);
        let now = look(&spots, def, &s.project, s.playhead());
        let (on, mixed) = (now.value.text() != "none", now.is_mixed());
        spots.first()?;
        let switch = toggle("lights", on).on_change(move |on, _, cx| change("Light up the words", &spots, |_| Value::from(if on { "word" } else { "none" }), Phase::Done, cx));
        Some(line("lights", "Words light up as spoken", turn(switch, mixed, cx), cx))
    }

    pub fn camera_row(&mut self, p: &Project, c: &Clip, cx: &mut Context<Self>) -> Option<Line> {
        let Content::Multicam { multicam, angle } = &c.content else { return None };
        let m = p.multicam(*multicam)?;
        let (clip, frame) = (c.id, c.start);
        let pick = select("camera", m.angles.iter().map(|a| Choose::from(a.name.clone())).collect(), Some(*angle), move |angle, _, cx| {
            run_all("Change the camera", vec![Command::SwitchAngle { clip, frame, angle }], cx)
        });
        Some(line("camera", "Camera", pick, cx))
    }

    pub fn sound_from_row(&mut self, p: &Project, c: &Clip, cx: &mut Context<Self>) -> Option<Line> {
        let Content::Multicam { multicam, .. } = &c.content else { return None };
        let m = p.multicam(*multicam)?;
        let id = m.id;
        let pick = select("sound-from", m.angles.iter().map(|a| Choose::from(a.name.clone())).collect(), m.audio_angle, move |i, _, cx| {
            run_all("Change where the sound comes from", vec![Command::UpdateMulticam { id, angles: None, audio_angle: Some(Some(i)) }], cx)
        });
        Some(line("sound-from", "Sound from", pick.placeholder("The camera you see"), cx))
    }

    /// The file of a clip is gone: the row that finds it again.
    pub fn missing(&self, c: &Clip, cx: &mut Context<Self>) -> Option<Line> {
        let Content::Media { media } = c.content else { return None };
        self.missing_file(media, cx)
    }

    pub fn missing_file(&self, media: Id, cx: &mut Context<Self>) -> Option<Line> {
        let s = app(cx);
        if !s.read(cx).session.is_offline(media) {
            return None;
        }
        let find = super::rows::in_row(button("find", "Find it")).tip("Find the file again").on_click(move |_, window, cx| files::relink(media, window, cx));
        Some(line("missing", "The file is missing", h().pr(px(OUT)).child(find), cx))
    }
}

/// Columns as one list of rows, with room between them.
fn flat(columns: Vec<super::settings::Column>) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for c in columns {
        for (i, l) in c.lines.into_iter().enumerate() {
            out.push(if i == 0 && !out.is_empty() { l.after_a_gap() } else { l });
        }
    }
    out
}

/// Takes away what does not fit and tells the room that is left.
fn cut(lines: &mut Vec<Line>, room: f32, gap: f32, most: usize) -> f32 {
    let mut left = room;
    let mut n = 0;
    for (i, l) in lines.iter().enumerate().take(most) {
        let need = l.high + if l.gap && i > 0 { gap } else { 0. };
        if need > left + 0.5 && i > 0 {
            break;
        }
        left -= need;
        n += 1;
    }
    lines.truncate(n);
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement, TitleLayer};
    use vv_core::{Editor, TrackKind};

    fn text(words: &str, y: f64) -> NewClip {
        let mut c = NewClip::new(Content::Generator { kind: "title".into() }, 0);
        c.duration = Some(48);
        c.params.insert("text".into(), Value::from(words).into());
        c.transform.insert("position".into(), Value::from([0., y]).into());
        c
    }

    #[test]
    fn the_texts_of_a_title_stand_as_they_are_read() {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let layers = vec![TitleLayer { track: 0, clip: text("Harbour master", 80.) }, TitleLayer { track: 1, clip: text("Ingrid Moe\nin Bergen", -20.) }];
        let id = e.apply(Command::AddTitle { track, start: 24, name: String::new(), layers, placement: Placement::Overwrite }).unwrap().created[0];
        let p = e.project();
        let clip = super::super::clip_of(p, id).unwrap();
        let all = words_of(p, clip);
        assert_eq!(all.iter().map(|w| w.short().to_string()).collect::<Vec<_>>(), ["Ingrid Moe", "Harbour master"]);
        assert!(all.iter().all(|w| w.title == id && w.named().is_some()));
        // The words change through the command of titles, the letters through the id of the layer.
        let (upper, lower) = (all[0].clone(), all[1].clone());
        e.apply(Command::SetTitleText { clip: id, text: "Ingrid Moe".into(), layer: upper.named() }).unwrap();
        e.apply(lower.spot("size").set(e.project(), 30, Value::Num(40.))).unwrap();
        let p = e.project();
        let now = words_of(p, super::super::clip_of(p, id).unwrap());
        assert_eq!((now[0].text.as_str(), now[1].text.as_str()), ("Ingrid Moe", "Harbour master"));
        let def = registry::generator("title").unwrap().param("size").unwrap();
        assert_eq!(look(&[lower.spot("size")], def, p, 30).value.num(), 40.);
        assert_ne!(look(&[upper.spot("size")], def, p, 30).value.num(), 40.);
    }

    #[test]
    fn a_long_text_is_named_by_its_beginning() {
        let w = |t: &str| Words { title: 1, layer: 1, text: t.into() }.short().to_string();
        assert_eq!(w("  \n Night boats"), "Night boats");
        assert_eq!(w("The harbour before the first ferry"), "The harbour before the f\u{2026}");
        assert_eq!(w(""), "Empty text");
    }

    #[test]
    fn a_caption_lies_low_in_the_middle_or_high() {
        assert_eq!([0.05, 0.14, 0.5, 0.86, 1.].map(|y| PLACES[place_name(y)].0), ["High", "High", "Middle", "Low", "Low"]);
        for (i, p) in PLACES.iter().enumerate() {
            assert_eq!(place_name(p.1), i);
        }
    }

    #[test]
    fn rows_are_cut_from_the_end_and_the_first_stays() {
        let make = || [28., 28., 28., 74.].map(|h| Line::new(h, div())).into_iter().enumerate().map(|(i, l)| if i == 2 { l.after_a_gap() } else { l }).collect::<Vec<_>>();
        let mut l = make();
        assert_eq!((cut(&mut l, 100., 10., usize::MAX), l.len()), (6., 3));
        let mut l = make();
        assert_eq!((cut(&mut l, 93., 10., usize::MAX), l.len()), (37., 2), "the gap counts");
        let mut l = make();
        cut(&mut l, 5., 10., usize::MAX);
        assert_eq!(l.len(), 1);
    }
}
