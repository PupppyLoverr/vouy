//! The looks as cards that show the frame at the playhead with the look on it, and the stills that were kept. It is the
//! list Looks of the left side, and the choice of LUT files in the tool Colour.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, Pixels, Render, RenderImage, SharedString, Window,
    canvas, div, prelude::*, px,
};
use vv_core::model::Clip;
use vv_core::{Command, Id, Project};
use vv_engine::Session;
use vv_engine::render::Options;

use super::super::colour::{compare, grade, matching, stills};
use super::store::{self, Look, OWN};
use crate::file_dialog::Want;
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::{Dragged, Land, Plan, app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::trial::{self, Reel};
use crate::ui::{
    DragGhost, Item, Phase, Place, Tone, card, command_key, drop_picture, h, icon, icon_button, item, key_cap, list_row, number, open_menu, paint_picture,
    presses, property_row, section, to_image, toast_with, v,
};
use crate::ui::{Look as Style, answer, dialog};
use crate::{commands, files, forms, prefs};

/// How wide the small pictures are rendered.
const WIDTH: f32 = 280.;
const LIST: &str = "looks";
const FOLDED: &str = "looks.folded";
/// The section with the frames that were kept.
const KEPT: &str = "Stills";

/// What the small pictures show: the frame, the clip and everything of it but the look.
type Scene = (i64, u64, usize);

#[derive(Clone, Debug, PartialEq)]
enum Line {
    Head(SharedString, usize),
    /// A look by its place in the full list.
    Look(usize),
    Still(u64),
    Say(SharedString),
    Add,
}

pub struct Gallery {
    /// Only files with colours, as the tool Colour asks for them.
    luts: bool,
    desk: Desk,
    all: Vec<Look>,
    lines: Vec<Line>,
    flow: Flow,
    measures: Option<Measures>,
    /// What the lines were made for: the words, the kept stills and whether there is a clip.
    made: Option<(String, Vec<u64>, bool)>,
    count: usize,
    folded: HashSet<String>,
    on: Option<String>,
    images: HashMap<String, Arc<RenderImage>>,
    /// What the pictures were made of. Those of an older scene stay until new ones are ready.
    scene: Option<Scene>,
    /// The clip they show.
    clip: Option<Arc<Clip>>,
    fresh: HashSet<String>,
    wanted: Vec<String>,
    busy: bool,
    failed: HashSet<String>,
    hovered: Option<String>,
    turn: u64,
    mine: Arc<Vec<Look>>,
}

/// A number that changes when the clip does, but not when its look does.
fn mark(clip: &Clip) -> usize {
    use std::hash::Hasher;
    let run = store::run_of(clip).map(|r| r.range).unwrap_or(0..0);
    let mut h = std::hash::DefaultHasher::new();
    for (_, e) in clip.effects.iter().enumerate().filter(|(i, e)| !run.contains(i) && e.kind != "lut") {
        h.write(&serde_json::to_vec(e).unwrap_or_default());
    }
    h.write(&serde_json::to_vec(&(&clip.content, &clip.transform, clip.src_in, clip.start)).unwrap_or_default());
    h.finish() as usize
}

/// The project with a look on a clip. `None` when that is not possible.
fn with_look(project: &Project, clip: &Clip, look: &Look, session: &Session) -> Option<(Project, Vec<Command>)> {
    let file = if look.is_lut() { Some(store::cube_file(session, look).ok()?) } else { None };
    let list = store::put(clip, look, file.as_deref(), 1.);
    let mut p = project.clone();
    for c in &list {
        vv_core::ops::apply(&mut p, c).ok()?;
    }
    // While the key is shown in black and white, the looks still show the picture.
    for key in clip.effects.iter().filter(|e| e.kind == "qualifier") {
        let off = Command::SetParam { clip: clip.id, path: format!("fx.{}.show_mask", key.id), value: false.into() };
        vv_core::ops::apply(&mut p, &off).ok();
    }
    Some((p, list))
}

/// The heading of a category. The person's own come first.
fn heading(category: &str) -> &str {
    if category == OWN { "Yours" } else { category }
}

/// The lines of the list: a heading for each category with its looks.
fn lines(all: &[Look], words: &str, folded: &HashSet<String>, kept: &[(u64, SharedString)]) -> (Vec<Line>, usize) {
    let words = words.to_lowercase();
    let mut names: Vec<&str> = vec![];
    for l in all {
        if !names.contains(&l.category.as_str()) {
            names.push(&l.category);
        }
    }
    names.sort_by_key(|n| *n != OWN);
    let (mut out, mut count) = (vec![], 0);
    for name in names {
        let some: Vec<Line> = all.iter().enumerate().filter(|(_, l)| l.category == name && l.matches(&words)).map(|(i, _)| Line::Look(i)).collect();
        if some.is_empty() {
            continue;
        }
        count += some.len();
        out.push(Line::Head(heading(name).to_string().into(), some.len()));
        if !folded.contains(heading(name)) {
            out.extend(some);
        }
    }
    let kept: Vec<Line> = kept.iter().filter(|k| k.1.to_lowercase().contains(&words)).map(|k| Line::Still(k.0)).collect();
    if !kept.is_empty() {
        count += kept.len();
        out.push(Line::Head(KEPT.into(), kept.len()));
        if !folded.contains(KEPT) {
            out.extend(kept);
        }
    }
    (out, count)
}

impl Gallery {
    pub fn new(luts: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let desk = Desk::new((!luts).then_some(LIST), if luts { "Search look files" } else { "Search looks" }, window, cx);
        cx.observe(&app(cx), |g: &mut Self, _, cx| {
            g.look_again(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&transport(cx), |g: &mut Self, _, cx| g.look_again(cx)).detach();
        let watched = compare::compare(cx);
        cx.observe(&watched, |_, _, cx| cx.notify()).detach();
        let kept = stills::stills(cx);
        cx.observe(&kept, |_, _, cx| cx.notify()).detach();
        if !store::is_loaded() {
            let dir = store::folder(&app(cx).read(cx).session);
            store::load(&dir);
        }
        let mut g = Self {
            luts,
            desk,
            all: vec![],
            lines: vec![],
            flow: Flow::default(),
            measures: None,
            made: None,
            count: 0,
            folded: prefs::get(cx).note(FOLDED).unwrap_or_default(),
            on: None,
            images: HashMap::new(),
            scene: None,
            clip: None,
            fresh: HashSet::new(),
            wanted: vec![],
            busy: false,
            failed: HashSet::new(),
            hovered: None,
            turn: 0,
            mine: Arc::default(),
        };
        g.reload();
        g.look_again(cx);
        g
    }

    /// Reads the list of looks again.
    fn reload(&mut self) {
        self.mine = store::mine();
        self.all = store::all().into_iter().filter(|l| !self.luts || l.is_lut()).collect();
        self.made = None;
    }

    /// Notices a new frame or another clip. The pictures are made again a moment after things have settled.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(&self.mine, &store::mine()) {
            self.reload();
            cx.notify();
        }
        if transport(cx).read(cx).playing {
            return;
        }
        let s = app(cx);
        let s = s.read(cx);
        let clip = grade::targets(s).into_iter().next();
        let at = s.playhead();
        // The same clip at the same frame needs no second look.
        if self.scene.is_some_and(|x| x.0 == at) && self.clip.as_ref().zip(clip.as_ref()).is_some_and(|(a, b)| Arc::ptr_eq(a, b)) {
            return;
        }
        let scene = clip.as_ref().map(|c| (at, c.id, mark(c)));
        self.clip = clip;
        if scene == self.scene {
            return;
        }
        self.scene = scene;
        self.turn += 1;
        let turn = self.turn;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            this.update(cx, |g, cx| {
                if g.turn == turn {
                    g.fresh.clear();
                    g.failed.clear();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn prepare(&mut self, cx: &mut App) {
        let words = self.desk.words(cx);
        let kept = if self.luts { vec![] } else { stills::names(cx) };
        let want = (words.clone(), kept.iter().map(|k| k.0).collect(), self.clip.is_some());
        if self.made.as_ref() != Some(&want) {
            (self.lines, self.count) = lines(&self.all, &words, &self.folded, &kept);
            if self.lines.is_empty() && !words.is_empty() {
                self.lines.push(Line::Say(format!("Nothing is called \u{201c}{words}\u{201d}.").into()));
            }
            if self.clip.is_none() {
                self.lines.insert(0, Line::Say("Looks need a clip at the playhead.".into()));
            }
            self.lines.push(Line::Add);
            self.made = Some(want);
            self.measures = None;
        }
        let s = *Sizes::get(cx);
        let f = |p: Pixels| f32::from(p);
        let width = self.desk.width.get();
        let columns = shelf::columns(px(width)).max((width / 170.) as usize);
        let gap = 8.;
        let wide = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
        let card = (wide / self.ratio(cx)).round() + 4. + f(s.h_name);
        let measures = Measures { width, columns, gap, under: 6., card, head: f(s.h_row), air: f(s.gap_rows) };
        if self.measures != Some(measures) {
            self.measures = Some(measures);
            let take = |l: &Line| match l {
                Line::Head(..) => Take::Head,
                Line::Look(_) | Line::Still(_) => Take::Card,
                Line::Say(_) => Take::Line(f(s.h_row)),
                Line::Add => Take::Row(f(s.h_row)),
            };
            self.flow = Flow::new(self.lines.iter().map(take), &measures);
        }
    }

    /// The shape of the small pictures: that of the film, but never so tall that a card fills the list.
    fn ratio(&self, cx: &App) -> f32 {
        let s = &app(cx).read(cx).sequence().settings;
        (s.width as f32 / s.height.max(1) as f32).clamp(1., 2.4)
    }

    fn fold(&mut self, name: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.folded.remove(name);
        } else {
            self.folded.insert(name.into());
        }
        self.made = None;
        let all = self.folded.clone();
        prefs::set(cx, move |p| p.remember(FOLDED, all));
        cx.notify();
    }

    /// Makes the pictures that were asked for by the last drawing, some at a time.
    pub fn work(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.wanted.is_empty() {
            return;
        }
        let state = app(cx);
        let s = state.read(cx);
        let Some(clip) = self.clip.clone() else { return };
        let looks: Vec<Look> = self.wanted.iter().take(4).filter_map(|id| self.all.iter().find(|l| l.id == *id).cloned()).collect();
        // A selected clip that is not in the picture now is shown at its middle.
        let at = s.playhead();
        let frame = if (clip.start..clip.end()).contains(&at) { at } else { clip.start + clip.duration / 2 };
        let (session, project, sequence, turn) = (s.session.clone(), s.project.clone(), s.project.active_sequence, self.turn);
        let options = Options { scale: (WIDTH / s.sequence().settings.width as f32).min(1.), draft: true, transparent: false, sdr_preview: true };
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let one =
                        |l: &Look| with_look(&project, &clip, l, &session).and_then(|(p, _)| to_image(&session.render_project(&p, sequence, frame, options)));
                    looks.iter().map(|l| (l.id.clone(), one(l))).collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |g, cx| {
                g.busy = false;
                for (id, image) in made {
                    match image {
                        Some(i) => {
                            if g.turn == turn {
                                g.fresh.insert(id.clone());
                            }
                            if let Some(old) = g.images.insert(id, i) {
                                drop_picture(old, cx);
                            }
                        }
                        None => _ = g.failed.insert(id),
                    }
                }
                // Drawing again asks for what is still missing.
                g.wanted.clear();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply(&mut self, look: &Look, cx: &mut Context<Self>) {
        compare::compare(cx).update(cx, |c, cx| c.preview(None, cx));
        self.hovered = None;
        trial::stop(cx);
        let look = look.clone();
        cx.defer(move |cx| put_on(&look, 1., cx));
    }

    fn hover(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.hovered == id {
            return;
        }
        self.hovered = id.clone();
        if !compare::is_ready() {
            return;
        }
        let Some(id) = id else {
            return compare::compare(cx).update(cx, |c, cx| c.preview(None, cx));
        };
        // Passing over a cell on the way to another one should not start a render.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(90)).await;
            this.update(cx, |g, cx| {
                if g.hovered.as_ref() != Some(&id) || transport(cx).read(cx).playing {
                    return;
                }
                let state = app(cx);
                let s = state.read(cx);
                let Some(look) = g.all.iter().find(|l| l.id == id).cloned() else { return };
                // Files of library LUTs are there once their small picture is, and writing one takes a moment only.
                let file = if look.is_lut() { store::cube_file(&s.session, &look).ok() } else { None };
                let list: Vec<Command> = grade::targets(s).iter().flat_map(|c| store::put(c, &look, file.as_deref(), 1.)).collect();
                compare::compare(cx).update(cx, |c, cx| c.preview(Some((id, list)), cx));
            })
            .ok();
        })
        .detach();
    }

    /// The look or LUT of the shown clip: id, name and strength in percent.
    fn current(&self, cx: &App) -> Option<(String, String, f64)> {
        let s = app(cx);
        let clip = grade::targets(s.read(cx)).into_iter().next()?;
        let run = store::run_of(&clip);
        if let Some(r) = run.as_ref().filter(|_| !self.luts) {
            return Some((r.look.clone(), r.name.clone(), r.strength * 100.));
        }
        let (id, name) = store::lut_of(&clip, run.as_ref())?;
        let mix = grade::find(&clip, run.as_ref(), "lut")?.params.get("mix").map_or(100., |p| p.value.num());
        Some((id, name, mix))
    }

    /// The card of a look. It asks for its picture while it is drawn.
    fn look(&mut self, i: usize, n: usize, on: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let look = self.all[n].clone();
        if !self.fresh.contains(&look.id) && !self.failed.contains(&look.id) {
            self.wanted.push(look.id.clone());
        }
        let image = self.images.get(&look.id).cloned();
        let broken = self.failed.contains(&look.id);
        let held = on == Some(look.id.as_str());
        let playing = trial::at(&key(&look), cx);
        let picture = div()
            .relative()
            .size_full()
            .when(broken, |d| d.flex().items_center().justify_center().child(icon("alert-circle", 16., t.faint)))
            .children(image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, true, R_CLIP, window)).size_full()))
            .children(playing.map(|p| trial::bar(p, cx)));
        let c = card(SharedString::from(look.id.clone()), picture, look.name.clone()).ratio(self.ratio(cx)).chosen(self.on.as_ref() == Some(&look.id));
        // A look that is a file may share its name with one that is not.
        let c = if held { c.fact("on this clip") } else if look.is_lut() && !self.luts { c.fact(".cube") } else { c };
        let (id, menu, label) = (look.id.clone(), look.clone(), SharedString::from(look.name.clone()));
        let carried = Dragged::Other { id: look.id.clone(), on_clip: true, seconds: 0., run: Land(land), name: look.name.clone(), role: None, plan: Some(Plan(planned)) };
        div()
            .id(SharedString::from(format!("box {}", look.id)))
            .size_full()
            .child(c)
            .on_hover(cx.listener(move |g, on: &bool, _, cx| {
                if *on {
                    g.hover(Some(id.clone()), cx);
                } else if g.hovered.as_ref() == Some(&id) {
                    g.hover(None, cx);
                }
            }))
            .on_click(cx.listener(move |g, e: &ClickEvent, window, cx| {
                if !presses(e) {
                    return;
                }
                window.focus(&g.desk.focus, cx);
                g.choose(i, false, window, cx);
                if e.click_count() == 2 {
                    g.add(window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |g, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    g.choose(i, false, window, cx);
                    look_menu(&menu, e.position, window, cx)
                }),
            )
            .on_drag(carried, move |_, at, _, cx| cx.new(|_| DragGhost { label: label.clone(), icon: "color-swatch", count: 1, at }))
            .into_any_element()
    }

    /// A frame that was kept. A press compares with it, two presses match the clip to it.
    fn still(&mut self, i: usize, id: u64, cx: &mut Context<Self>) -> AnyElement {
        let image = stills::image(id, cx);
        let name = stills::name(id, cx).unwrap_or_default();
        let picture = div().size_full().children(image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, true, R_CLIP, window)).size_full()));
        let c = card(("still", id), picture, name).ratio(self.ratio(cx)).chosen(self.on.as_ref() == Some(&still_key(id)));
        let c = if compare::still_on(cx) == Some(id) { c.fact("compared") } else { c };
        div()
            .id(("still box", id))
            .size_full()
            .child(c)
            .on_click(cx.listener(move |g, e: &ClickEvent, window, cx| {
                if !presses(e) {
                    return;
                }
                window.focus(&g.desk.focus, cx);
                g.choose(i, false, window, cx);
                if e.click_count() == 2 { matching::refer_to_still(id, cx) } else { compare::compare(cx).update(cx, |c, cx| c.toggle(compare::With::Still(id), cx)) }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |g, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    g.choose(i, false, window, cx);
                    stills::menu(id, e.position, window, cx)
                }),
            )
            .into_any_element()
    }

    fn line(&mut self, i: usize, on: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        match self.lines[i].clone() {
            Line::Look(n) => self.look(i, n, on, cx),
            Line::Still(id) => self.still(i, id, cx),
            Line::Head(name, count) => {
                let (me, key) = (cx.entity(), name.to_string());
                section(name.clone(), name.clone())
                    .open(!self.folded.contains(name.as_ref()))
                    .fact(count.to_string())
                    .first()
                    .on_toggle(move |open, _, cx| me.update(cx, |g, cx| g.fold(&key, open, cx)))
                    .into_any_element()
            }
            Line::Say(text) => {
                let (t, z) = (Theme::get(cx), Sizes::get(cx));
                z.body.on(h()).h_full().text_color(t.dim).truncate().child(text).into_any_element()
            }
            Line::Add => {
                let luts = self.luts;
                let row = list_row("add", "From a file (.cube)").chosen(self.on.as_deref() == Some(ADD)).on_click(move |_, window, cx| add_files(luts, window, cx));
                match command_key("looks.add", cx) {
                    Some(key) => row.trailing(key_cap(key, cx)).into_any_element(),
                    None => row.into_any_element(),
                }
            }
        }
    }

    /// The look of the clip and how strong it is, under the list.
    fn strength(&self, name: String, strength: f64, cx: &App) -> impl IntoElement + use<> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let luts = self.luts;
        let put = move |v: f64, phase: Phase, _: &mut Window, cx: &mut App| {
            grade::slide("Change the strength of the look", phase, cx, move |c, run, _| {
                if luts {
                    grade::find(c, run, "lut").map(|e| Command::SetParam { clip: c.id, path: format!("fx.{}.mix", e.id), value: v.into() }).into_iter().collect()
                } else {
                    store::set_strength(c, v / 100.)
                }
            })
        };
        let field = number("strength", strength).range(0., 100.).decimals(0).unit("%").default(100.).on_change(put);
        let off = icon_button("clear", "x").tip("Take the look off").on_click(move |_, _, cx| {
            grade::slide("Remove the look", Phase::Done, cx, move |c, run, _| if luts { grade::reset(c, run, &["lut"]) } else { store::clear(c) })
        });
        v().flex_none()
            .mt(s.gap_rows)
            .pt(s.gap_rows)
            .border_t_1()
            .border_color(t.line)
            .child(property_row("strength-row", format!("{name}, strength")).value(h().gap(px(4.)).child(field).child(off)))
    }

    fn chosen(&self) -> Option<&Look> {
        let on = self.on.as_ref()?;
        self.all.iter().find(|l| l.id == *on)
    }
}

const ADD: &str = "add";

fn still_key(id: u64) -> String {
    format!("still:{id}")
}

fn key(l: &Look) -> String {
    format!("look:{}", l.id)
}

/// A look was let go over a clip.
fn land(id: &str, clip: Option<Id>, _: i64, cx: &mut App) {
    let Some(look) = store::by_id(id) else { return };
    let Some(clip) = clip else { return commands::advise("Drop a look on a clip.", cx) };
    app(cx).update(cx, |s, cx| s.set_clips(vec![clip], cx));
    put_on(&look, 1., cx);
}

fn planned(id: &str, clip: Option<Id>, _: i64, cx: &App) -> Vec<Command> {
    let Some((look, clip)) = store::by_id(id).zip(clip) else { return vec![] };
    let s = app(cx).read(cx);
    let file = if look.is_lut() { store::cube_file(&s.session, &look).ok() } else { None };
    s.sequence().find_clip(clip).map(|(_, c)| store::put(c, &look, file.as_deref(), 1.)).unwrap_or_default()
}

/// Puts a look on the clips that are selected, or on the one at the playhead.
pub fn put_on(look: &Look, strength: f64, cx: &mut App) {
    let look = look.clone();
    if grade::targets(app(cx).read(cx)).is_empty() {
        return commands::advise("Select a clip first, or move the playhead over one.", cx);
    }
    if !look.is_lut() {
        return grade::slide(&format!("Apply {}", look.name), Phase::Done, cx, move |c, _, _| store::put(c, &look, None, strength));
    }
    // The file may have to be written first.
    let l = look.clone();
    grade::work(
        cx,
        move |session| store::cube_file(session, &l),
        move |r, cx| match r {
            Ok(path) => grade::slide(&format!("Apply {}", look.name), Phase::Done, cx, move |c, _, _| store::put(c, &look, Some(&path), strength)),
            Err(e) => commands::complain(e, cx),
        },
    );
}

/// Tells the galleries and everything else that the list of looks is another one.
fn changed(cx: &mut App) {
    app(cx).update(cx, |_, cx| cx.notify());
}

/// Asks for .cube files and adds them. With `apply` the first one goes on the clip at once.
pub fn add_files(apply: bool, window: &mut Window, cx: &mut App) {
    let want = Want { title: "Add a look from a file".into(), folders: false, many: true, extensions: vec!["cube"] };
    files::pick(want, window, cx, move |paths, _, cx| {
        let read = move |session: &Session| {
            let dir = store::folder(session);
            paths.iter().map(|p| store::add_lut(&dir, p)).collect::<Vec<_>>()
        };
        grade::work(cx, read, move |list, cx| {
            for e in list.iter().filter_map(|r| r.as_ref().err()) {
                commands::complain(e.clone(), cx);
            }
            changed(cx);
            let added = list.iter().flatten().count();
            let first = list.into_iter().flatten().next().and_then(|p| store::by_id(&store::id_of(&p)));
            if let Some(look) = first.as_ref().filter(|_| !apply) {
                let says = if added == 1 { format!("{} is now in your looks.", look.name) } else { format!("{added} looks are now in your looks.") };
                crate::ui::toast(Tone::Good, says, cx);
            }
            if let Some((look, path)) = first.filter(|_| apply).and_then(|l| Some((l.clone(), l.file()?.to_path_buf()))) {
                grade::slide(&format!("Load {}", look.name), Phase::Done, cx, move |c, run, _| {
                    grade::set(c, run, "lut", &[("file", path.to_string_lossy().into_owned().into()), ("look", "".into())], 0)
                });
            }
        });
    });
}

/// Saves the grade of the shown clip as a look, under a name the user types.
pub fn save_grade(window: &mut Window, cx: &mut App) {
    let s = app(cx);
    let Some(clip) = grade::targets(s.read(cx)).into_iter().next() else {
        return commands::advise("Select a clip first, or move the playhead over one.", cx);
    };
    let stack = grade::copy(&clip);
    if stack.is_empty() {
        return commands::advise("This clip has no colour settings to save yet.", cx);
    }
    forms::ask("Save as a look", "Name", "My look", "Save", window, cx, move |name, _, cx| {
        let dir = store::folder(&app(cx).read(cx).session);
        match store::save(&dir, &name, &stack) {
            Ok(_) => {
                changed(cx);
                crate::ui::toast(Tone::Good, format!("{} is now in your looks.", name.trim()), cx);
            }
            Err(e) => commands::complain(e, cx),
        }
    });
}

/// How many clips of the project use this LUT file.
fn users(look: &Look, cx: &App) -> usize {
    let Some(file) = look.file().filter(|_| look.is_lut()) else { return 0 };
    let uses = |c: &Clip| c.effects.iter().any(|e| e.kind == "lut" && e.params.get("file").is_some_and(|p| std::path::Path::new(&p.value.text()) == file));
    app(cx).read(cx).project.sequences.iter().flat_map(|s| s.clips()).filter(|(_, c)| uses(c)).count()
}

/// Removes an own look. A LUT that clips still use is asked about first, since they would lose it.
fn remove(look: &Look, window: &mut Window, cx: &mut App) {
    let l = look.clone();
    let go = move |_: &mut Window, cx: &mut App| {
        let dir = store::folder(&app(cx).read(cx).session);
        let back = dir.clone();
        match store::remove(&dir, &l) {
            Ok(kept) => {
                changed(cx);
                let undo = move |_: &mut Window, cx: &mut App| match store::put_back(&back, &kept) {
                    Ok(()) => changed(cx),
                    Err(e) => commands::complain(e, cx),
                };
                toast_with(Tone::Info, format!("{} was removed.", l.name), "Undo", undo, cx);
            }
            Err(e) => commands::complain(e, cx),
        }
    };
    match users(look, cx) {
        0 => go(window, cx),
        n => {
            let note = if n == 1 {
                "A clip of this film uses it and would lose its colours.".to_string()
            } else {
                format!("{n} clips of this film use it and would lose their colours.")
            };
            dialog(format!("Remove {}?", look.name), note, vec![answer("Keep", Style::Ghost, |_, _| {}), answer("Remove", Style::Danger, go)], window, cx);
        }
    }
}

fn look_menu(look: &Look, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut items: Vec<Item> = vec![];
    let (a, b) = (look.clone(), look.clone());
    items.push(item("Put it on the clip", move |_, cx| put_on(&a, 1., cx)).note("Enter").into());
    items.push(item("Put it on at half strength", move |_, cx| put_on(&b, 0.5, cx)).into());
    if look.is_own() {
        items.push(Item::Line);
        let l = look.clone();
        items.push(
            item("Rename", move |window, cx| {
                let l = l.clone();
                forms::ask("Rename the look", "Name", &l.name.clone(), "Rename", window, cx, move |name, _, cx| {
                    let dir = store::folder(&app(cx).read(cx).session);
                    match store::rename(&dir, &l, &name) {
                        Ok(_) => changed(cx),
                        Err(e) => commands::complain(e, cx),
                    }
                });
            })
            .into(),
        );
        let l = look.clone();
        items.push(item("Remove", move |window, cx| remove(&l, window, cx)).danger().into());
    }
    open_menu(Place::At(at), items, window, cx);
}

impl Shelf for Gallery {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        matches!(self.lines.get(i), Some(Line::Look(_) | Line::Still(_) | Line::Add))
    }

    fn name(&self, i: usize) -> String {
        if let Some(Line::Look(n)) = self.lines.get(i) { self.all[*n].name.clone() } else { String::new() }
    }

    fn at(&self, _: &App) -> Option<usize> {
        let on = self.on.as_deref()?;
        self.lines.iter().position(|l| match l {
            Line::Look(n) => self.all[*n].id == on,
            Line::Still(id) => still_key(*id) == on,
            Line::Add => on == ADD,
            _ => false,
        })
    }

    fn choose(&mut self, i: usize, _: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.on = match self.lines.get(i) {
            Some(Line::Look(n)) => Some(self.all[*n].id.clone()),
            Some(Line::Still(id)) => Some(still_key(*id)),
            Some(Line::Add) => Some(ADD.into()),
            _ => return,
        };
        let chosen = self.chosen().cloned();
        trial::moved_to(&chosen.as_ref().map(key).unwrap_or_default(), cx);
        // Going through the list with the keys shows each look on the picture, as the pointer does.
        if window.last_input_was_keyboard() {
            self.hover(chosen.map(|l| l.id), cx);
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.at(cx) else { return };
        match self.lines[i] {
            Line::Look(n) => {
                let look = self.all[n].clone();
                self.apply(&look, cx);
            }
            Line::Still(id) => matching::refer_to_still(id, cx),
            Line::Add => add_files(self.luts, window, cx),
            _ => {}
        }
    }

    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(look) = self.chosen().cloned() else { return };
        compare::compare(cx).update(cx, |c, cx| c.preview(None, cx));
        let s = app(cx).read(cx);
        let clips = grade::targets(s);
        let Some(clip) = clips.first().cloned() else { return commands::advise("Select a clip first, or move the playhead over one.", cx) };
        let (at, rate) = (s.playhead(), s.sequence().settings.rate);
        // From the playhead, or from the start of a clip that is elsewhere.
        let from = if (clip.start..clip.end() - 1).contains(&at) { at } else { clip.start };
        let to = clip.end().min(from + rate.frames(10.));
        trial::turn(&key(&look), look.name.clone(), window, cx, move |session| {
            let file = if look.is_lut() { Some(store::cube_file(session, &look)?) } else { None };
            let commands: Vec<Command> = clips.iter().flat_map(|c| store::put(c, &look, file.as_deref(), 1.)).collect();
            Reel::film(session, &commands, from, to)
        });
    }

    fn beside_search(&mut self, _: &mut Context<Self>) -> Option<AnyElement> {
        (!self.luts).then(|| icon_button("keep", "camera").command("colour.still").into_any_element())
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        self.on = None;
        cx.notify();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desk.drawn(window, cx);
        self.prepare(cx);
        if !self.luts {
            shelf::say_count(LIST, self.count, cx);
        }
        let current = self.current(cx);
        let on = current.as_ref().map(|c| c.0.clone());
        self.wanted.clear();
        // The cards ask for their pictures while they are drawn; the work starts after that.
        let start = cx.weak_entity();
        window.on_next_frame(move |_, cx| _ = start.update(cx, |g, cx| g.work(cx)));
        let made: Vec<(usize, AnyElement)> = shelf::seen(&self.flow, &self.desk.scroller, window).map(|i| (i, self.line(i, on.as_deref(), cx))).collect();
        let body = shelf::shelf(if self.luts { "luts" } else { LIST }, &self.flow, &self.desk.scroller, &self.desk.width, made, cx);
        // The tool shows its files beside the list Looks, and one search is enough (6.0).
        let holds = if self.luts { 0 } else { self.all.len() };
        shelf::frame(self, holds, body, window, cx).children(current.map(|(_, name, strength)| self.strength(name, strength, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_counts_what_it_shows_and_folds_by_category() {
        let all = store::all();
        let none = HashSet::new();
        let kept = [(7, SharedString::from("Pier"))];
        let (l, n) = lines(&all, "", &none, &kept);
        assert_eq!(n, all.len() + 1);
        assert_eq!(l.iter().filter(|l| matches!(l, Line::Look(_) | Line::Still(_))).count(), n);
        let Line::Head(first, some) = &l[0] else { panic!("a list begins with a heading") };
        let (folded, same) = lines(&all, "", &HashSet::from([first.to_string()]), &kept);
        assert_eq!((folded.len(), same), (l.len() - some, n), "a folded section still counts");
        let (found, few) = lines(&all, &all[3].name, &none, &kept);
        assert!(few >= 1 && few < n && found.contains(&Line::Look(3)));
        assert_eq!(lines(&all, "pier", &none, &kept).0.last(), Some(&Line::Still(7)));
    }
}
