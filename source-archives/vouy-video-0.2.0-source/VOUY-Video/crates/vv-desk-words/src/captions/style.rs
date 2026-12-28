//! The list Captions of the left side: the styles, each shown over the frame at the playhead.


use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, App, ClickEvent, Context, IntoElement, Render, RenderImage, SharedString, Task, Window, canvas, div, prelude::*};
use vv_core::edit::{CaptionLine, TrackPatch};
use vv_core::model::{SequenceSettings, TrackKind};
use vv_core::registry::{self, ParamDef, ParamKind};
use vv_core::{Command, Id, Param, ParamMap, Project, Value, captions};
use vv_engine::render::Options;

use super::acts::tracks;
use super::text::caption_text;
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::{AppEvent, app, transport};
use crate::stills::{Scene, View, stills};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::trial::{self, Reel};
use crate::ui::{button, card, command_key, drop_picture, key_cap, less_motion, list_row, paint_picture, presses, section, to_image};
use crate::{commands, prefs};

const LIST: &str = "captions";
/// What the list says it holds to the search field: too little for one. The one of the tool Words is enough (6.6).
const HOLDS: usize = 0;
const FOLDED: &str = "captions.more";

/// The settings a style decides. Everything it does not name goes back to the default, only the place stays.
type Style = (&'static str, &'static [(&'static str, &'static str)]);

/// How many of the styles stand in the open. The rest are under "More styles".
const FIRST: usize = 5;

const STYLES: [Style; 10] = [
    ("Plain", &[]),
    ("On a band", &[("weight", "600"), ("box_color", "#000000b8"), ("box_padding", "20"), ("box_radius", "12"), ("shadow_blur", "0")]),
    ("Word by word", &[("size", "64"), ("weight", "700"), ("color", "#ffffffb0"), ("highlight", "karaoke"), ("highlight_color", "#ffffff")]),
    ("Large, few words", &[("size", "92"), ("weight", "800"), ("max_words", "3"), ("highlight", "word"), ("highlight_color", "#ffd60a"), ("shadow_blur", "24")]),
    ("With an edge", &[("weight", "700"), ("stroke", "7"), ("stroke_color", "#000000"), ("shadow_blur", "0")]),
    ("Yellow", &[("color", "#ffe14d"), ("weight", "600"), ("stroke", "5"), ("stroke_color", "#000000")]),
    ("The spoken word lit", &[("size", "72"), ("weight", "800"), ("stroke", "8"), ("stroke_color", "#000000"), ("highlight", "word"), ("highlight_color", "#ffd60a")]),
    ("Moving box", &[("size", "68"), ("weight", "800"), ("highlight", "box"), ("highlight_color", "#2f6bff")]),
    (
        "Pop",
        &[
            ("size", "88"),
            ("weight", "900"),
            ("case", "upper"),
            ("font", "Syne"),
            ("stroke", "9"),
            ("stroke_color", "#000000"),
            ("highlight", "pop"),
            ("highlight_color", "#7cff6b"),
            ("max_words", "3"),
        ],
    ),
    ("Underline", &[("size", "60"), ("weight", "600"), ("highlight", "underline"), ("highlight_color", "#ff6b4a")]),
];

fn def(key: &str) -> Option<&'static ParamDef> {
    registry::generator("caption")?.params.iter().find(|p| p.key == key)
}

/// What a setting of a caption track is, or would be when nobody set it.
pub fn value(style: &ParamMap, key: &str) -> Value {
    style.get(key).map(|p| p.at(0., 1.)).or_else(|| def(key).map(|d| d.default_value())).unwrap_or(Value::Num(0.))
}

/// The least and the most a number setting can be.
pub fn span(key: &str) -> (f64, f64) {
    match def(key).map(|d| &d.kind) {
        Some(ParamKind::Number { min, max, .. }) => (*min, *max),
        _ => (0., 1.),
    }
}

/// A style as settings for a track.
pub fn ready(i: usize) -> ParamMap {
    let mut out = captions::style(false);
    for (k, v) in STYLES[i].1 {
        let value = match def(k).map(|d| &d.kind) {
            Some(ParamKind::Number { .. }) => Value::Num(v.parse().unwrap_or_default()),
            _ => Value::from(*v),
        };
        out.insert(k.to_string(), value.into());
    }
    out
}

/// The style that a track has, whatever its place, its size and its font are.
pub fn which(style: &ParamMap) -> Option<usize> {
    let bare = |m: &ParamMap| {
        let mut m = m.clone();
        // What one sets beside a style does not make it another one.
        m.retain(|k, _| !matches!(k.as_str(), "place" | "wrap" | "size" | "font" | "shadow_blur" | "shadow_color" | "weight"));
        m.retain(|k, p| def(k).is_none_or(|d| p.at(0., 1.) != d.default_value()));
        m
    };
    let now = bare(style);
    (0..STYLES.len()).find(|i| bare(&ready(*i)) == now)
}

/// The name of the style as it stands in a sentence, or "own style".
pub fn style_name(style: &ParamMap) -> String {
    which(style).map_or("own style".into(), |i| STYLES[i].0.to_lowercase())
}

/// A style on a track, with the place and the width the captions had.
fn dressed(i: usize, now: &ParamMap) -> ParamMap {
    let mut style = ready(i);
    for k in ["place", "wrap"] {
        if let Some(p) = now.get(k) {
            style.insert(k.into(), p.clone());
        }
    }
    style
}

pub fn put_style(track: Id, style: ParamMap) -> Command {
    Command::UpdateTrack { id: track, patch: TrackPatch { style: Some(style), ..Default::default() } }
}

/// A few words of the caption at the playhead.
fn sample(p: &Project, at: i64) -> String {
    let c = tracks(p.active()).filter(|t| !t.hidden).find_map(|t| t.clip_at(at));
    let text = c.map(|c| caption_text(c)).unwrap_or_default();
    let words: Vec<&str> = text.split_whitespace().rev().take(3).collect();
    if words.is_empty() { "Words you say".into() } else { words.into_iter().rev().collect::<Vec<_>>().join(" ") }
}

/// Width and height of the pictures in points of the film they are made in.
const SHAPE: (u32, u32) = (960, 160);
const RATIO: f32 = SHAPE.0 as f32 / SHAPE.1 as f32;
/// The steps of a card that moves, and the frames between two of them.
const STEPS: usize = 12;
const SAMPLE: i64 = 60;

/// One caption in this style and nothing else, some way into being said.
fn scene(mut style: ParamMap, text: &str, step: Option<usize>) -> Option<Scene> {
    style.insert("place".into(), Param::from(Value::from([0.5, 0.5])));
    style.remove("wrap");
    let size = value(&style, "size").num();
    // A film this small would make the letters of every style as large as each other's.
    style.insert("size".into(), Param::from((size * 1.35).min(116.)));
    let mut p = Project::with_settings("Style", SequenceSettings { width: SHAPE.0, height: SHAPE.1, ..Default::default() });
    let s = p.active_sequence;
    let line = CaptionLine { start: 0, duration: SAMPLE, text: text.into(), words: vec![] };
    vv_core::ops::apply(&mut p, &Command::SetCaptions { sequence: s, track: None, name: None, lines: vec![line], style }).ok()?;
    let frame = step.map_or(SAMPLE / 2, |k| k as i64 * SAMPLE / STEPS as i64);
    Some(Scene { project: p, sequence: s, frame, scale: 0.5, view: View::Clear })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Open,
    Make,
    More,
    Style(usize),
}

fn lines(captions: bool, folded: bool) -> Vec<Line> {
    let mut out = vec![Line::Open];
    if !captions {
        out.push(Line::Make);
    }
    out.extend((0..FIRST).map(Line::Style));
    out.push(Line::More);
    if !folded {
        out.extend((FIRST..STYLES.len()).map(Line::Style));
    }
    out
}

pub struct Styles {
    desk: Desk,
    lines: Vec<Line>,
    flow: Flow,
    measures: Option<Measures>,
    folded: bool,
    on: Option<Line>,
    /// The card under the pointer, and how many steps it has moved.
    over: Option<(usize, usize)>,
    turn: Option<Task<()>>,
    ground: Option<Arc<RenderImage>>,
    /// The words on the cards: some of those that are said at the playhead.
    sample: Arc<str>,
    ground_of: Option<(Arc<Project>, i64)>,
    wait: Option<Task<()>>,
}

impl Styles {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let desk = Desk::new(Some(LIST), "Search captions", window, cx);
        cx.subscribe(&app(cx), |_, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Changed { .. } | AppEvent::Opened) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |s: &mut Self, _, cx| s.look(cx)).detach();
        let s = stills(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        Self {
            desk,
            lines: vec![],
            flow: Flow::default(),
            measures: None,
            folded: prefs::get(cx).note(FOLDED).unwrap_or(true),
            on: None,
            over: None,
            turn: None,
            ground: None,
            sample: "Words you say".into(),
            ground_of: None,
            wait: None,
        }
    }

    /// The track the styles go on, with its style.
    fn track(&self, cx: &App) -> Option<(Id, ParamMap)> {
        let id = super::track_now(cx)?;
        tracks(app(cx).read(cx).sequence()).find(|t| t.id == id).map(|t| (id, t.style.clone()))
    }

    /// Asks for the frame at the playhead once it has rested there. Never while the film plays or the list is closed.
    fn look(&mut self, cx: &mut Context<Self>) {
        let t = transport(cx).read(cx);
        let (playing, at) = (t.playing, t.frame);
        let s = app(cx).read(cx);
        if !(s.frame.left && s.frame.list == LIST) || playing || self.wait.is_some() {
            return;
        }
        let project = s.project.clone();
        if self.ground_of.as_ref().is_some_and(|o| o.1 == at && Arc::ptr_eq(&o.0, &project)) {
            return;
        }
        let rest = Duration::from_millis(if self.ground_of.is_none() { 1 } else { 400 });
        self.wait = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(rest).await;
            let now = me.update(cx, |_, cx| {
                let s = app(cx).read(cx);
                (s.session.clone(), s.project.clone(), transport(cx).read(cx).frame)
            });
            let Ok((session, project, at)) = now else { return };
            let film = project.clone();
            let image = cx.background_executor().spawn(async move {
                // The captions that are there would stand behind those of the card.
                let mut p = (*film).clone();
                let id = p.active_sequence;
                let q = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == id)?);
                q.tracks.retain(|t| t.kind != TrackKind::Caption);
                if film.active().duration() == 0 {
                    return None;
                }
                let scale = (320. / q.settings.width.max(1) as f32).min(1.);
                to_image(&session.render_project(&p, id, at, Options { scale, draft: true, ..Default::default() }))
            });
            let image = image.await;
            me.update(cx, |s, cx| {
                s.wait = None;
                s.sample = sample(&project, at).into();
                s.ground_of = Some((project, at));
                if let Some(old) = std::mem::replace(&mut s.ground, image) {
                    drop_picture(old, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn prepare(&mut self, captions: bool, cx: &App) {
        let new = lines(captions, self.folded);
        let s = Sizes::get(cx);
        let f = |p: gpui::Pixels| f32::from(p);
        let width = self.desk.width.get();
        let columns = if width >= 420. { 2 } else { 1 };
        let wide = ((width - 8. * (columns - 1) as f32) / columns as f32).floor();
        let card = (wide / RATIO).round() + 4. + f(s.h_name);
        let m = Measures { width, columns, gap: 8., under: 12., card, head: f(s.h_row), air: f(s.gap_rows) };
        if self.measures == Some(m) && self.lines == new {
            return;
        }
        let row = f(s.h_row);
        let take = |l: &Line| match l {
            // Some air before the first card.
            Line::Open | Line::Make => Take::Row(row + 8.),
            Line::More => Take::Head,
            Line::Style(_) => Take::Card,
        };
        self.flow = Flow::new(new.iter().map(take), &m);
        (self.lines, self.measures) = (new, Some(m));
    }

    fn hover(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        if !on {
            if self.over.is_some_and(|o| o.0 == i) {
                (self.over, self.turn) = (None, None);
                let text = self.sample.clone();
                stills(cx).update(cx, |s, _| s.forget(&format!("{}#", key(i, &text))));
                cx.notify();
            }
            return;
        }
        if less_motion(cx) {
            return;
        }
        self.over = Some((i, 0));
        self.turn = Some(cx.spawn(async move |me, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                let go = me.update(cx, |s, cx| {
                    if let Some(o) = &mut s.over {
                        o.1 += 1;
                    }
                    cx.notify();
                });
                if go.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    fn put(&mut self, i: usize, cx: &mut Context<Self>) {
        trial::stop(cx);
        let Some((track, now)) = self.track(cx) else { return commands::advise("Make captions first.", cx) };
        app(cx).update(cx, |s, cx| _ = s.edit_all("Change the style of the captions", vec![put_style(track, dressed(i, &now))], cx));
    }

    fn card(&mut self, n: usize, i: usize, now: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let all = stills(cx);
        let text = self.sample.clone();
        let still = all.update(cx, |s, cx| s.get(&key(i, &self.sample), {
                let text = text.clone();
                move |_| scene(ready(i), &text, None)
            }, cx));
        let step = self.over.filter(|o| o.0 == i && still.is_some()).map(|o| o.1);
        let moving = step.and_then(|n| {
            let frames: Vec<_> = (0..STEPS).filter_map(|k| all.update(cx, |s, cx| s.get(&format!("{}#{k}", key(i, &self.sample)), {
                    let text = text.clone();
                    move |_| scene(ready(i), &text, Some(k))
                }, cx))).collect();
            (frames.len() == STEPS).then(|| frames[n % STEPS].clone())
        });
        let (ground, shown) = (self.ground.clone(), moving.or(still));
        let playing = trial::at(&key(i, &self.sample), cx);
        let picture = div()
            .relative()
            .size_full()
            .bg(t.blk)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window: &mut Window, _| {
                        if let Some(g) = &ground {
                            paint_picture(g, b, true, R_CLIP, window);
                            window.paint_quad(gpui::fill(b, gpui::black().opacity(0.35)).corner_radii(R_CLIP));
                        }
                        if let Some(p) = &shown {
                            paint_picture(p, b, true, R_CLIP, window);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(playing.map(|p| trial::bar(p, cx)));
        let line = Line::Style(i);
        let c = card(("style", i), picture, STYLES[i].0).ratio(RATIO).chosen(self.on.map_or(now == Some(i), |on| on == line));
        let c = if now == Some(i) && self.on.is_some_and(|on| on != line) { c.fact("in the film") } else { c };
        div()
            .id(("style box", i))
            .size_full()
            .child(c)
            .on_hover(cx.listener(move |s, on: &bool, _, cx| s.hover(i, *on, cx)))
            .on_click(cx.listener(move |s, e: &ClickEvent, window, cx| {
                if presses(e) {
                    window.focus(&s.desk.focus, cx);
                    s.choose(n, false, window, cx);
                    s.put(i, cx);
                }
            }))
            .into_any_element()
    }

    fn line(&mut self, n: usize, now: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let row = |id: &'static str, name: &'static str, on: bool, cx: &App| {
            let r = list_row(id, name).chosen(on).on_click(move |_, window, cx| commands::run(id, window, cx));
            match command_key(id, cx) {
                Some(key) => r.trailing(key_cap(key, cx)).into_any_element(),
                None => r.into_any_element(),
            }
        };
        match self.lines[n] {
            Line::Open => row("open.words", "Open Words", self.on == Some(Line::Open), cx),
            Line::Make => row("captions.make", "Make captions from speech", self.on == Some(Line::Make), cx),
            Line::Style(i) => self.card(n, i, now, cx),
            Line::More => {
                let me = cx.entity();
                section("more", "More styles")
                    .open(!self.folded)
                    .fact((STYLES.len() - FIRST).to_string())
                    .first()
                    .on_toggle(move |open, _, cx| {
                        me.update(cx, |s, cx| {
                            s.folded = !open;
                            prefs::set(cx, |p| p.remember(FOLDED, !open));
                            cx.notify();
                        })
                    })
                    .into_any_element()
            }
        }
    }
}

fn key(i: usize, text: &str) -> String {
    format!("caption style {i} {text}")
}

impl Shelf for Styles {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        self.lines.get(i).is_some_and(|l| *l != Line::More)
    }

    fn name(&self, i: usize) -> String {
        match self.lines.get(i) {
            Some(Line::Style(i)) => STYLES[*i].0.into(),
            Some(Line::Open) => "Open Words".into(),
            _ => String::new(),
        }
    }

    fn at(&self, cx: &App) -> Option<usize> {
        let on = self.on.or_else(|| self.track(cx).and_then(|t| which(&t.1)).map(Line::Style))?;
        self.lines.iter().position(|l| *l == on)
    }

    fn choose(&mut self, i: usize, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.on = self.lines.get(i).copied();
        if let Some(Line::Style(i)) = self.on {
            trial::moved_to(&key(i, &self.sample), cx);
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.at(cx).map(|i| self.lines[i]) {
            Some(Line::Style(i)) => self.put(i, cx),
            Some(Line::Open) => commands::run("open.words", window, cx),
            Some(Line::Make) => commands::run("captions.make", window, cx),
            _ => {}
        }
    }

    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Line::Style(i)) = self.at(cx).map(|i| self.lines[i]) else { return };
        let Some((track, now)) = self.track(cx) else { return commands::advise("Make captions first.", cx) };
        let s = app(cx).read(cx);
        let (at, rate) = (s.playhead(), s.sequence().settings.rate);
        // From the caption at the playhead, or from the next one.
        let clips = tracks(s.sequence()).find(|t| t.id == track).map(|t| t.clips.clone()).unwrap_or_default();
        let Some(from) = clips.iter().find(|c| c.end() > at).or(clips.last()).map(|c| c.start) else { return };
        let to = (from + rate.frames(8.)).min(s.sequence().duration());
        trial::turn(&key(i, &self.sample), SharedString::from(STYLES[i].0), window, cx, move |session| {
            let list = [put_style(track, dressed(i, &now)), Command::UpdateTrack { id: track, patch: TrackPatch { hidden: Some(false), ..Default::default() } }];
            Reel::film(session, &list, from, to)
        });
    }

    fn searched(&mut self, _: &mut Context<Self>) {}
}

impl Render for Styles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desk.drawn(window, cx);
        self.look(cx);
        let track = self.track(cx);
        self.prepare(track.is_some(), cx);
        shelf::say_count(LIST, STYLES.len(), cx);
        let now = track.and_then(|t| which(&t.1));
        let made: Vec<(usize, AnyElement)> = shelf::seen(&self.flow, &self.desk.scroller, window).map(|i| (i, self.line(i, now, cx))).collect();
        let body = shelf::shelf(LIST, &self.flow, &self.desk.scroller, &self.desk.width, made, cx);
        shelf::frame(self, HOLDS, body, window, cx)
    }
}

/// What the right side and the tool say when there are no captions.
pub fn make_button() -> impl IntoElement {
    button("make-captions", "Make captions").command("captions.make")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_is_one_the_film_can_hold() {
        for (i, (name, list)) in STYLES.iter().enumerate() {
            assert!(list.iter().all(|(k, _)| def(k).is_some()), "{name} names a setting that captions do not have");
            assert_eq!(which(&ready(i)), Some(i), "{name}");
            let s = scene(ready(i), "Words you say", None).unwrap_or_else(|| panic!("{name} cannot be drawn"));
            assert!(s.project.active().tracks.iter().any(|t| t.kind == TrackKind::Caption));
        }
    }

    #[test]
    fn a_style_leaves_the_captions_where_they_are() {
        let mut now = ready(0);
        now.insert("place".into(), Param::from(Value::from([0.5, 0.2])));
        now.insert("wrap".into(), Param::from(700.));
        let new = dressed(4, &now);
        assert_eq!((value(&new, "place").point()[1], value(&new, "wrap").num()), (0.2, 700.));
        assert_eq!(which(&new), Some(4));
        assert_eq!(style_name(&new), "with an edge");
    }

    #[test]
    fn the_screen_of_words_has_one_search_field() {
        // The list beside the tool has none, and only the head of the tool draws one.
        assert!(!shelf::has_search(HOLDS, false));
        let sources = [include_str!("mod.rs"), include_str!("page.rs"), include_str!("form.rs"), include_str!("clean.rs"), include_str!("side.rs")];
        assert_eq!(sources.iter().map(|s| s.matches("search_field(").count()).sum::<usize>(), 1);
    }

    #[test]
    fn the_first_styles_stand_in_the_open() {
        let l = lines(true, true);
        assert_eq!(l[0], Line::Open);
        assert_eq!(l.iter().filter(|l| matches!(l, Line::Style(_))).count(), FIRST);
        assert!(lines(false, false).contains(&Line::Make) && lines(false, false).contains(&Line::Style(STYLES.len() - 1)));
    }
}
