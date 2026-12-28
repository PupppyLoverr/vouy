//! The effects of a clip, a track or their sound as columns, one for each. They work from left to right.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyElement, App, Context, Global, IntoElement, MouseButton, SharedString, Stateful, Window, div, prelude::*, px};
use vv_core::edit::Target;
use vv_core::model::{Clip, Effect, Project, Sequence};
use vv_core::registry::{self, Def};
use vv_core::{Command, Id, ParamMap};

use super::near::find_clip;
use super::presets::{self, Preset};
use super::rows::{Line, OUT, action, line, note, plain, run_all};
use super::settings::Column;
use super::spot::{Owner, Spot, twin};
use super::{Body, Mode};
use crate::commands;
use crate::forms;
use crate::state::{Dragged, app};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::*;

/// Puts the cursor into the search of the list Effects.
const SEARCH: &str = "effects.search";

/// An effect on its way to another place in the same stack.
#[derive(Clone)]
struct Moved(Id);

/// The effect that is chosen in the tool Effects, for its columns and the right side.
struct Chosen(Target, Id);

impl Global for Chosen {}

/// The chosen effect, while what it belongs to is selected and has it.
pub fn chosen(cx: &App) -> Option<(Target, Id)> {
    let c = cx.try_global::<Chosen>()?;
    let s = app(cx).read(cx);
    let here = match c.0 {
        Target::Clip { id } | Target::ClipAudio { id } => {
            let (picture, sound) = super::parts(s);
            picture.contains(&id) || sound.contains(&id)
        }
        Target::Track { id } => s.selection.track == Some(id),
        Target::Master { .. } => false,
    };
    (here && effects_of(s.sequence(), c.0).iter().any(|e| e.id == c.1)).then_some((c.0, c.1))
}

fn choose(target: Target, id: Id, cx: &mut App) {
    if chosen(cx) != Some((target, id)) {
        cx.set_global(Chosen(target, id));
        app(cx).update(cx, |_, cx| cx.notify());
    }
}

/// Tells the head of the right side which effect is chosen: its name, and where it stands.
pub fn tell(cx: &mut App) {
    let s = app(cx).read(cx);
    // A graph says itself which of its steps is chosen.
    if s.selected_clips().iter().any(|(_, c)| c.graph.is_some()) {
        return;
    }
    let said = chosen(cx).and_then(|(target, id)| {
        let q = app(cx).read(cx).sequence();
        let list = effects_of(q, target);
        let at = list.iter().position(|e| e.id == id)?;
        let on = match target {
            Target::Clip { id } | Target::ClipAudio { id } => find_clip(q, id)?.1.name.clone(),
            Target::Track { id } => q.track(id)?.name.clone(),
            Target::Master { .. } => return None,
        };
        let name = def_of(&list[at].kind, is_sound(target)).map_or_else(|| list[at].kind.clone(), |d| d.name.to_string());
        Some((name.into(), format!("Effect {} of {} on {on}", at + 1, list.len()).into()))
    });
    crate::registry::set_chosen("effects", said, cx);
}

/// Effects that were copied to be put on other clips.
#[derive(Clone, Default)]
pub struct Copied {
    pub sound: bool,
    pub list: Vec<(String, ParamMap)>,
}

impl Global for Copied {}

pub fn copied(cx: &App) -> Option<&Copied> {
    cx.try_global::<Copied>().filter(|c| !c.list.is_empty())
}

/// The list that a target holds.
pub fn effects_of(q: &Sequence, target: Target) -> &[Effect] {
    match target {
        Target::Clip { id } => find_clip(q, id).map_or(&[], |(_, c)| &c.effects),
        Target::ClipAudio { id } => find_clip(q, id).map_or(&[], |(_, c)| &c.audio.effects),
        Target::Track { id } => q.track(id).map_or(&[], |t| &t.channel.effects),
        Target::Master { .. } => &q.master.effects,
    }
}

fn is_sound(target: Target) -> bool {
    !matches!(target, Target::Clip { .. })
}

pub fn def_of(kind: &str, sound: bool) -> Option<&'static Def> {
    if sound { registry::audio_effect(kind) } else { registry::effect(kind) }
}

fn name_of(e: &Effect, sound: bool) -> SharedString {
    def_of(&e.kind, sound).map_or_else(|| e.kind.clone().into(), |d| d.name.into())
}

/// The place of an effect among those of its kind, for finding the same one in other clips.
fn place(list: &[Effect], id: Id) -> Option<(&str, usize)> {
    let e = list.iter().find(|e| e.id == id)?;
    Some((&e.kind, list.iter().filter(|x| x.kind == e.kind).position(|x| x.id == id)?))
}

/// The same effect in every target, the one of the last target at the end.
fn twins(q: &Sequence, targets: &[Target], id: Id) -> Vec<(Target, Id)> {
    let Some(at) = targets.last().and_then(|t| place(effects_of(q, *t), id)) else { return vec![] };
    targets.iter().filter_map(|t| Some((*t, twin(effects_of(q, *t), |e| e.kind.as_str(), at)?.id))).collect()
}

fn spot_of(target: Target, effect: Id, key: &str) -> Option<Spot> {
    Some(match target {
        Target::Clip { id } => Spot::clip(id, format!("fx.{effect}.{key}")),
        Target::ClipAudio { id } => Spot::clip(id, format!("audiofx.{effect}.{key}")),
        Target::Track { id } => Spot { owner: Owner::Track(id), path: format!("fx.{effect}.{key}").into() },
        Target::Master { .. } => return None,
    })
}

/// Adds an effect to everything, at the end or before another one.
pub fn add(targets: &[Target], kind: &str, params: &ParamMap, index: Option<usize>, cx: &mut App) {
    let sound = targets.first().is_some_and(|t| is_sound(*t));
    let name = def_of(kind, sound).map_or(kind, |d| d.name);
    let list = targets.iter().map(|t| Command::AddEffect { target: *t, kind: kind.into(), params: params.clone(), index }).collect();
    run_all(&format!("Add {}", name.to_lowercase()), list, cx);
}

/// All effects of a kind of target to choose from, the saved ones first.
fn open_choice(place: Place, targets: Rc<[Target]>, window: &mut Window, cx: &mut App) {
    let sound = targets.first().is_some_and(|t| is_sound(*t));
    let saved: Vec<Preset> = presets::all(cx).into_iter().filter(|p| def_of(&p.kind, sound).is_some()).collect();
    let list = if sound { &*registry::AUDIO_EFFECTS } else { &*registry::EFFECTS };
    let mut kinds: Vec<(String, ParamMap)> = saved.iter().map(|p| (p.kind.clone(), p.params.clone())).collect();
    let mut names: Vec<Choose> = saved
        .iter()
        .map(|p| Choose {
            label: p.name.clone().into(),
            group: Some("Saved".into()),
            note: def_of(&p.kind, sound).map(|d| d.name.into()),
            ..Default::default()
        })
        .collect();
    let mut groups: Vec<&str> = vec![];
    for d in list {
        if !groups.contains(&d.category) {
            groups.push(d.category);
        }
    }
    for g in groups {
        for d in list.iter().filter(|d| d.category == g) {
            kinds.push((d.kind.into(), ParamMap::new()));
            names.push(Choose { label: d.name.into(), group: Some(g.into()), ..Default::default() });
        }
    }
    open_picker(place, Rc::new(names), None, px(270.), Rc::new(move |i, _, cx| add(&targets, &kinds[i].0, &kinds[i].1, None, cx)), window, cx);
}

/// The kinds that a film uses most, then those that are often needed: what "Often used here" offers.
fn often(p: &Project, sound: bool, most: usize) -> Vec<&'static Def> {
    const PICTURE: [&str; 5] = ["color", "gaussian_blur", "vignette", "film_grain", "sharpen"];
    const SOUND: [&str; 5] = ["eq", "compressor", "voice", "noise_reduction", "reverb"];
    let all: &'static [Def] = if sound { &registry::AUDIO_EFFECTS } else { &registry::EFFECTS };
    let mut count = vec![0usize; all.len()];
    for (_, c) in p.sequences.iter().flat_map(|s| s.clips()) {
        for e in if sound { &c.audio.effects } else { &c.effects } {
            if let Some(i) = all.iter().position(|d| d.kind == e.kind) {
                count[i] += 1;
            }
        }
    }
    let mut used: Vec<usize> = (0..all.len()).filter(|i| count[*i] > 0).collect();
    used.sort_by_key(|i| (std::cmp::Reverse(count[*i]), *i));
    let mut out: Vec<&'static Def> = vec![];
    for d in used.into_iter().map(|i| &all[i]).chain(if sound { SOUND } else { PICTURE }.into_iter().filter_map(|k| def_of(k, sound))) {
        if !out.iter().any(|o| o.kind == d.kind) {
            out.push(d);
        }
    }
    out.truncate(most);
    out
}

/// What was offered last, kept until the film changes.
#[derive(Default)]
pub struct Often(Option<(Arc<Project>, bool, Vec<&'static Def>)>);

impl Often {
    fn get(&mut self, p: &Arc<Project>, sound: bool) -> Vec<&'static Def> {
        match &self.0 {
            Some((was, s, list)) if Arc::ptr_eq(was, p) && *s == sound => list.clone(),
            _ => {
                let list = often(p, sound, 5);
                self.0 = Some((p.clone(), sound, list.clone()));
                list
            }
        }
    }
}

/// The line that shows where a dragged effect will go: before this column.
fn goes_here(cx: &App) -> impl Fn(gpui::StyleRefinement) -> gpui::StyleRefinement + Copy + 'static {
    let hand = Theme::get(cx).hand;
    move |s| s.border_l(px(2.)).border_color(hand)
}

impl Body {
    /// A column for each effect of the last target, and one that adds more. Changes go to all targets that have the
    /// same effect.
    pub fn effect_columns_of(&mut self, targets: Vec<Target>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Column> {
        let Some(main) = targets.last().copied() else { return vec![] };
        let p = app(cx).read(cx).project.clone();
        let q = p.active();
        let sound = is_sound(main);
        let list = effects_of(q, main).to_vec();
        let targets: Rc<[Target]> = targets.into();
        let mut out = vec![];
        if self.mode == Mode::Settings {
            out.push(self.effect_names(&list, &targets, sound, cx));
        }
        for (i, e) in list.iter().enumerate() {
            out.push(self.effect(q, e, i, main, &targets, window, cx));
        }
        out.push(self.more_effects(&p, &list, main, &targets, cx));
        out
    }

    /// The settings of the chosen effect for the right side. While none is chosen: the names, each with its switch.
    pub fn effect_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Line> {
        let (picture, sound) = super::parts(app(cx).read(cx));
        let clips = |of: &[Id], sound: bool| -> Vec<Target> { of.iter().map(|id| if sound { Target::ClipAudio { id: *id } } else { Target::Clip { id: *id } }).collect() };
        let track = app(cx).read(cx).selection.track.map(|id| Target::Track { id });
        let q = app(cx).read(cx).sequence().clone();
        if let Some((target, id)) = chosen(cx) {
            let mut targets = match target {
                Target::Clip { .. } => clips(&picture, false),
                Target::ClipAudio { .. } => clips(&sound, true),
                _ => vec![],
            };
            targets.retain(|t| *t != target);
            targets.push(target);
            if let Some(e) = effects_of(&q, target).iter().find(|e| e.id == id) {
                return self.rows_of(&q, e, target, &targets, window, cx);
            }
        }
        let targets = if !picture.is_empty() { clips(&picture, false) } else if !sound.is_empty() { clips(&sound, true) } else { track.into_iter().collect() };
        let Some(main) = targets.last().copied() else { return vec![note("Select a clip to see its effects.", 1, cx)] };
        let targets: Rc<[Target]> = targets.into();
        let list = effects_of(&q, main);
        let mut lines: Vec<Line> = list
            .iter()
            .map(|e| {
                let (id, targets) = (e.id, targets.clone());
                let row = list_row(nth("name", id), name_of(e, is_sound(main))).trailing(switch(id, e.enabled, targets)).on_click(move |_, _, cx| choose(main, id, cx));
                Line::new(super::rows::row_high(cx), div().mx(px(-8.)).pr(px(OUT)).child(row)).weak(!e.enabled)
            })
            .collect();
        if lines.is_empty() {
            lines.push(note("No effects yet. Choose one in the list Effects.", 2, cx));
        }
        lines
    }

    /// The names in All settings, with the way to the tool.
    pub fn effect_names_of(&mut self, targets: Vec<Target>, cx: &mut Context<Self>) -> Option<Column> {
        let main = targets.last().copied()?;
        let q = app(cx).read(cx).sequence().clone();
        let mut column = self.effect_names(effects_of(&q, main), &targets.into(), is_sound(main), cx);
        if matches!(main, Target::Clip { id } if find_clip(&q, id).is_some_and(|(_, c)| c.graph.is_some())) {
            // The graph has taken the place of the row, and the row waits under it.
            column.lines.insert(0, note("A graph works in the place of this row.", 2, cx));
        }
        Some(column)
    }

    /// The names in their order, each with its switch.
    fn effect_names(&self, list: &[Effect], targets: &Rc<[Target]>, sound: bool, cx: &mut Context<Self>) -> Column {
        let mut lines: Vec<Line> = list
            .iter()
            .map(|e| {
                line(nth("listed", e.id), name_of(e, sound), plain(switch(e.id, e.enabled, targets.clone())), cx).weak(!e.enabled)
            })
            .collect();
        if lines.is_empty() {
            lines.push(note("No effects yet.", 1, cx));
        }
        if targets.iter().any(|t| matches!(t, Target::Clip { .. } | Target::ClipAudio { .. })) {
            let z = *Sizes::get(cx);
            let open = list_row("open", "Open Effects").on_click(|_, _, cx| app(cx).update(cx, |s, cx| s.show_tool("effects", cx)));
            let open = match command_key("open.effects", cx) {
                Some(key) => open.fact(key),
                None => open,
            };
            lines.push(Line::new(z.h_row.into(), div().mx(px(-8.)).pr(px(OUT)).child(open)).after_a_gap());
        }
        if list.len() > 1 {
            let on = list.iter().all(|e| e.enabled);
            let targets = targets.clone();
            lines.push(action("all", if on { "Switch all off" } else { "Switch all on" }, None, move |_, cx| switch_all(&targets, !on, cx), cx));
        }
        let id = if sound { "sound effects" } else { "effects" };
        Column::new(id, if sound { "Effects on the sound" } else { "Effects" }, lines)
    }

    /// The last column: more effects, and what can be done with the whole row.
    fn more_effects(&mut self, p: &Arc<Project>, list: &[Effect], main: Target, targets: &Rc<[Target]>, cx: &mut Context<Self>) -> Column {
        let z = *Sizes::get(cx);
        let sound = is_sound(main);
        let open = targets.clone();
        // The list Effects adds to the selected clips. A track and a list that is not in this build have the choice right here.
        let to_clips = matches!(main, Target::Clip { .. }) && commands::why(SEARCH, cx).is_none();
        let add_one = super::rows::in_row(button("add", "Add an effect")).icon("plus").wide().align_start().on_open(move |place, window, cx| {
            if to_clips { commands::run(SEARCH, window, cx) } else { open_choice(Place::Below(place), open.clone(), window, cx) }
        });
        let mut lines = vec![];
        lines.push(Line::new(f32::from(z.h_row), h().h(z.h_row).child(hint("Often used here", cx).text_color(Theme::get(cx).dim))));
        for d in self.often.get(p, sound) {
            let (targets, kind) = (targets.clone(), d.kind);
            lines.push(action(d.kind, d.name, None, move |_, cx| add(&targets, kind, &ParamMap::new(), None, cx), cx));
        }
        let ready = copied(cx).is_some_and(|c| c.sound == sound);
        if ready {
            let targets = targets.clone();
            lines.push(action("paste", "Paste the copied effects", None, move |_, cx| paste_all(&targets, cx), cx).after_a_gap());
        }
        let why: Why = list.is_empty().then(|| "There is no effect yet".into());
        let row = list.to_vec();
        let save = action("save", "Save these as a preset", why, move |window, cx| save_preset(&row, sound, window, cx), cx);
        lines.push(if ready { save } else { save.after_a_gap() });
        if !sound {
            let why = if list.is_empty() { Some("There is no effect yet".into()) } else { commands::why("nodes.make", cx) };
            lines.push(action("graph", "Turn the row into a graph", why, |window, cx| commands::run("nodes.make", window, cx), cx));
        }
        let (count, drop, moved) = (list.len(), targets.clone(), targets.clone());
        let line = goes_here(cx);
        let dress = Rc::new(move |d: Stateful<gpui::Div>| {
            let (moved, drop) = (moved.clone(), drop.clone());
            d.drag_over::<Moved>(move |s, _, _, _| line(s))
                .drag_over::<Dragged>(move |s, d, _, _| if fits(d, sound) { line(s) } else { s })
                .on_drop(move |m: &Moved, _, cx| move_to(&moved, m.0, count, cx))
                .on_drop(move |d: &Dragged, _, cx| drop_on(&drop, d, None, cx))
        });
        Column { head: Some(add_one.into_any_element()), dress: Some(dress), ..Column::new("add", "", lines) }
    }

    #[allow(clippy::too_many_arguments)]
    fn effect(&mut self, q: &Sequence, e: &Effect, index: usize, main: Target, targets: &Rc<[Target]>, window: &mut Window, cx: &mut Context<Self>) -> Column {
        let (sound, id) = (is_sound(main), e.id);
        let lines = self.rows_of(q, e, main, targets, window, cx);
        let is_chosen = chosen(cx) == Some((main, id));
        let menu = self.effect_menu(e, main, targets, cx);
        let head = self.effect_head(e, name_of(e, sound), is_chosen, twins(q, targets, id).len(), main, targets, menu, window, cx);
        let (drop, moved) = (targets.clone(), targets.clone());
        let line = goes_here(cx);
        let dress = Rc::new(move |d: Stateful<gpui::Div>| {
            let (moved, drop) = (moved.clone(), drop.clone());
            // A press anywhere in the column chooses its effect.
            d.capture_any_mouse_down(move |_, _, cx| choose(main, id, cx))
                .drag_over::<Moved>(move |s, _, _, _| line(s))
                .drag_over::<Dragged>(move |s, d, _, _| if fits(d, sound) { line(s) } else { s })
                .on_drop(move |m: &Moved, _, cx| move_to(&moved, m.0, index, cx))
                .on_drop(move |d: &Dragged, _, cx| drop_on(&drop, d, Some(index), cx))
        });
        Column { head: Some(head), dress: Some(dress), ..Column::new("effect", "", lines) }
    }

    /// The settings of an effect. A change goes to the same effect of every target.
    fn rows_of(&mut self, q: &Sequence, e: &Effect, main: Target, targets: &[Target], window: &mut Window, cx: &mut Context<Self>) -> Vec<Line> {
        let twins = twins(q, targets, e.id);
        let mut lines = vec![];
        let def = def_of(&e.kind, is_sound(main));
        match def {
            None => lines.push(note("This version does not know the effect. It is kept as it is.", 2, cx)),
            Some(d) => {
                let known = |key: &str| d.param(key).map(|p| e.params.get(key).map_or_else(|| p.default_value(), |q| q.value.clone()));
                for p in d.params.iter().filter(|p| super::groups::is_used(p.key, &known)) {
                    let spots: Vec<Spot> = twins.iter().filter_map(|(t, id)| spot_of(*t, *id, p.key)).collect();
                    if !spots.is_empty() {
                        lines.push(self.setting(p, spots, window, cx).weak(!e.enabled));
                    }
                }
                if lines.is_empty() {
                    lines.push(note(d.about, 2, cx));
                }
                lines.extend(self.works_inside(q, e, main, cx).map(|l| l.weak(!e.enabled)));
            }
        }
        lines
    }

    /// The masks that an effect keeps to, for a clip that has masks.
    fn works_inside(&self, q: &Sequence, e: &Effect, main: Target, cx: &mut Context<Self>) -> Option<Line> {
        where_it_works(q, e, main)?;
        let Target::Clip { id } = main else { return None };
        let names: Vec<&str> = find_clip(q, id)?.1.masks.iter().filter(|m| e.masks.contains(&m.id)).map(|m| m.name.as_str()).collect();
        let shown = if names.is_empty() { "Whole picture".to_string() } else { names.join(", ") };
        let (e, whole) = (e.clone(), names.is_empty());
        let pick = super::rows::chooser(
            "inside",
            shown,
            whole,
            move |place, window, cx| {
                let q = app(cx).read(cx).sequence().clone();
                open_menu(Place::BelowEnd(place), where_it_works(&q, &e, main).unwrap_or_default(), window, cx);
            },
            cx,
        );
        Some(line("inside", "Works inside", pick, cx))
    }

    /// The grip, the name and the switch of an effect.
    fn effect_head(
        &self,
        e: &Effect,
        name: SharedString,
        chosen: bool,
        shared: usize,
        main: Target,
        targets: &Rc<[Target]>,
        menu: impl Fn(Place, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let (id, on) = (e.id, e.enabled);
        let menu = Rc::new(menu);
        let by_click = menu.clone();
        let ghost = name.clone();
        let all = targets.len();
        let own = gpui::ElementId::from(nth("effect", id));
        let (focus, by_key) = key_focus(&own, window, cx);
        h().h_full()
            .mx(px(-8.))
            .px(px(8.))
            .gap(px(6.))
            .rounded(R_BTN)
            .when(chosen, |d| d.bg(t.raise))
            .child(
                h().id(own)
                    .relative()
                    .track_focus(&focus)
                    .key_context(control_context())
                    .rounded(R_BTN)
                    // Enter chooses it as a press does.
                    .on_click(move |e, _, cx| {
                        if presses(e) {
                            choose(main, id, cx);
                        }
                    })
                    .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(6.))
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                        cx.stop_propagation();
                        by_click(Place::At(e.position), window, cx);
                    })
                    .on_drag(Moved(id), move |_, at, _, cx| cx.new(|_| DragGhost { label: ghost.clone(), icon: "effects", count: 1, at }))
                    .child(icon("grip-vertical", 14., t.dim))
                    .child(z.body.medium().on(div()).flex_1().min_w_0().truncate().text_color(if on { t.text } else { t.dim }).child(name))
                    .when(!e.masks.is_empty(), |d| d.child(div().id("limited").child(icon("mask", 14., t.dim)).tooltip(tip("Works only inside a mask", None))))
                    .when(all > 1, |d| d.child(z.label.number().on(div()).flex_none().text_color(t.dim).child(format!("{shared} of {all}")))),
            )
            .when(chosen, |d| {
                d.child(super::rows::in_row(icon_button("menu", "dots").ghost()).tip("More").on_open(move |place, window, cx| menu(Place::BelowEnd(place), window, cx)))
            })
            .child(switch(id, on, targets.clone()))
            .into_any_element()
    }

    /// Takes the chosen effect out. False when there is none.
    pub fn drop_chosen(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((target, id)) = chosen(cx) else { return false };
        let q = app(cx).read(cx).sequence().clone();
        if !effects_of(&q, target).iter().any(|e| e.id == id) {
            return false;
        }
        // The same effect of the other selected clips goes too.
        let clips = app(cx).read(cx).selected_clips().iter().map(|(_, c)| c.id).collect::<Vec<_>>();
        let mut targets: Vec<Target> = match target {
            Target::Clip { .. } => clips.into_iter().map(|id| Target::Clip { id }).collect(),
            Target::ClipAudio { .. } => clips.into_iter().map(|id| Target::ClipAudio { id }).collect(),
            _ => vec![],
        };
        targets.retain(|t| *t != target);
        targets.push(target);
        remove(&targets, id, cx);
        true
    }

    fn effect_menu(&self, e: &Effect, main: Target, targets: &Rc<[Target]>, cx: &mut Context<Self>) -> impl Fn(Place, &mut Window, &mut App) + 'static + use<> {
        let (e, targets, sound) = (e.clone(), targets.clone(), is_sound(main));
        let q = app(cx).read(cx).sequence().clone();
        move |place, window: &mut Window, cx: &mut App| {
            let id = e.id;
            let one = (e.kind.clone(), e.params.clone());
            let index = effects_of(&q, main).iter().position(|x| x.id == id).unwrap_or(0);
            let count = effects_of(&q, main).len();
            let (reset, twice, up, down, gone) = (targets.clone(), targets.clone(), targets.clone(), targets.clone(), targets.clone());
            let others: Vec<Target> = targets.iter().filter(|t| **t != main && twin_of(&q, **t, &e, main).is_none()).copied().collect();
            let (copy, again, params) = (one.clone(), one.clone(), one);
            let untouched: Why = e.params.is_empty().then(|| "Nothing was changed here".into());
            let mut items: Vec<Item> = vec![
                item("Set back", move |_, cx| reset_effect(&reset, id, cx)).icon("restore").off(untouched).into(),
                item("Duplicate", move |_, cx| add(&twice, &again.0, &again.1, Some(index + 1), cx)).icon("copy-plus").into(),
                item("Copy", move |_, cx| cx.set_global(Copied { sound, list: vec![copy.clone()] })).icon("copy").into(),
            ];
            if targets.len() > 1 {
                let all: Why = (twins(&q, &targets, id).len() == targets.len()).then(|| "All selected clips have it".into());
                items.push(item("Copy to the other selected clips", move |_, cx| add(&others, &params.0, &params.1, None, cx)).icon("layers").off(all).into());
            }
            let kept = e.clone();
            items.push(item("Save as a preset", move |window, cx| save_preset(std::slice::from_ref(&kept), sound, window, cx)).icon("save").into());
            if let Some(list) = where_it_works(&q, &e, main) {
                items.push(submenu("Works inside", Some("mask"), list));
            }
            items.extend([
                Item::Line,
                item("Move to the left", move |_, cx| move_to(&up, id, index.saturating_sub(1), cx)).icon("arrow-left").off((index == 0).then(|| "It is the first one".into())).into(),
                item("Move to the right", move |_, cx| move_to(&down, id, index + 2, cx)).icon("arrow-right").off((index + 1 >= count).then(|| "It is the last one".into())).into(),
                Item::Line,
                item("Delete", move |_, cx| remove(&gone, id, cx)).icon("trash").into(),
            ]);
            open_menu(place, items, window, cx);
        }
    }
}

fn twin_of(q: &Sequence, target: Target, e: &Effect, main: Target) -> Option<Id> {
    let at = place(effects_of(q, main), e.id)?;
    Some(twin(effects_of(q, target), |e| e.kind.as_str(), at)?.id)
}

fn reset_effect(targets: &[Target], id: Id, cx: &mut App) {
    let s = app(cx);
    let list = {
        let s = s.read(cx);
        let q = s.sequence();
        let mut out = vec![];
        for (target, effect) in twins(q, targets, id) {
            let Some(e) = effects_of(q, target).iter().find(|e| e.id == effect) else { continue };
            let Some(def) = def_of(&e.kind, is_sound(target)) else { continue };
            // What was measured for the shot stays.
            for p in def.params.iter().filter(|p| e.params.contains_key(p.key) && p.key != "data") {
                if let Some(spot) = spot_of(target, effect, p.key) {
                    out.extend(spot.reset(&s.project, s.playhead(), p));
                }
            }
        }
        out
    };
    run_all("Set the effect back", list, cx);
}

/// The whole picture and the masks of the clip, for a list to choose from. None for a clip without masks.
fn where_it_works(q: &Sequence, e: &Effect, main: Target) -> Option<Vec<Item>> {
    let (Target::Clip { id: clip }, effect) = (main, e.id) else { return None };
    let (_, c) = find_clip(q, clip).filter(|(_, c)| !c.masks.is_empty())?;
    let set = move |label: &str, masks: Vec<Id>, cx: &mut App| run_all(label, vec![Command::SetEffectMasks { effect, masks }], cx);
    let mut list: Vec<Item> = vec![
        item("Whole picture", move |_, cx| set("Use the effect on the whole picture", vec![], cx)).checked(e.masks.is_empty()).into(),
        Item::Line,
    ];
    for m in &c.masks {
        let (id, now, on) = (m.id, e.masks.clone(), e.masks.contains(&m.id));
        let pick = item(m.name.clone(), move |_, cx| {
            let mut masks = now.clone();
            if on { masks.retain(|x| *x != id) } else { masks.push(id) }
            set("Keep the effect inside a mask", masks, cx);
        });
        list.push(pick.checked(on).into());
    }
    Some(list)
}

/// Takes an effect out of every target that has it.
fn remove(targets: &[Target], id: Id, cx: &mut App) {
    let q = app(cx).read(cx).sequence().clone();
    run_all("Delete the effect", twins(&q, targets, id).into_iter().map(|(_, effect)| Command::RemoveEffect { effect }).collect(), cx);
}

/// The switch of an effect.
fn switch(id: Id, on: bool, targets: Rc<[Target]>) -> impl IntoElement {
    toggle(nth("on", id), on).on_change(move |on, _, cx| {
        let q = app(cx).read(cx).sequence().clone();
        let list = twins(&q, &targets, id).into_iter().map(|(_, effect)| Command::EnableEffect { effect, enabled: on }).collect();
        run_all(if on { "Switch the effect on" } else { "Switch the effect off" }, list, cx);
    })
}

/// Saves one effect, or a whole row that then goes on a clip in one go.
fn save_preset(row: &[Effect], sound: bool, window: &mut Window, cx: &mut App) {
    let Some(first) = row.first() else { return };
    let name = name_of(first, sound);
    let mut row = row.iter().map(|e| (e.kind.clone(), e.params.clone()));
    let Some((kind, params)) = row.next() else { return };
    let preset = Preset { name: String::new(), kind, params, more: row.collect() };
    forms::ask("Save as a preset", "Name", &name, "Save", window, cx, move |name, _, cx| {
        toast(Tone::Good, format!("{name} is in the list of effects now."), cx);
        presets::save(Preset { name, ..preset.clone() }, cx);
    });
}

/// Whether something that is dragged is an effect for this row.
fn fits(what: &Dragged, sound: bool) -> bool {
    matches!(what, Dragged::Effect { kind, .. } if def_of(kind, sound).is_some())
}

/// Puts an effect before the one that has this place now.
fn move_to(targets: &[Target], id: Id, before: usize, cx: &mut App) {
    let q = app(cx).read(cx).sequence().clone();
    let list = twins(&q, targets, id)
        .into_iter()
        .filter_map(|(t, effect)| {
            let now = effects_of(&q, t).iter().position(|e| e.id == effect)?;
            let index = moved_index(now, before);
            (index != now).then_some(Command::MoveEffect { effect, index })
        })
        .collect();
    run_all("Move the effect", list, cx);
}

/// Taking an effect out moves those behind it one place back.
fn moved_index(now: usize, before: usize) -> usize {
    if before > now { before - 1 } else { before }
}

fn drop_on(targets: &[Target], what: &Dragged, index: Option<usize>, cx: &mut App) {
    let sound = targets.first().is_some_and(|t| is_sound(*t));
    match what {
        Dragged::Effect { kind, params } if def_of(kind, sound).is_some() => add(targets, kind, params, index, cx),
        Dragged::Effect { kind, .. } => {
            let name = def_of(kind, !sound).map_or(kind.as_str(), |d| d.name);
            toast(Tone::Info, format!("{name} works on {}.", if sound { "pictures" } else { "sound" }), cx);
        }
        _ => {}
    }
}

pub fn paste_all(targets: &[Target], cx: &mut App) {
    let Some(c) = copied(cx).cloned() else { return };
    let list = targets
        .iter()
        .flat_map(|t| c.list.iter().map(|(kind, params)| Command::AddEffect { target: *t, kind: kind.clone(), params: params.clone(), index: None }))
        .collect();
    run_all("Paste the effects", list, cx);
}

pub fn switch_all(targets: &[Target], on: bool, cx: &mut App) {
    let q = app(cx).read(cx).sequence().clone();
    let list =
        targets.iter().flat_map(|t| effects_of(&q, *t)).filter(|e| e.enabled != on).map(|e| Command::EnableEffect { effect: e.id, enabled: on }).collect();
    run_all(if on { "Switch the effects on" } else { "Switch the effects off" }, list, cx);
}

pub fn remove_all(targets: &[Target], cx: &mut App) {
    let q = app(cx).read(cx).sequence().clone();
    let list = targets.iter().flat_map(|t| effects_of(&q, *t)).map(|e| Command::RemoveEffect { effect: e.id }).collect();
    run_all("Delete the effects", list, cx);
}

/// The effects of the selected clips, picture and sound.
pub fn targets_of(clips: &[&Clip]) -> Vec<Target> {
    clips
        .iter()
        .flat_map(|c| [(!c.effects.is_empty()).then_some(Target::Clip { id: c.id }), (!c.audio.effects.is_empty()).then_some(Target::ClipAudio { id: c.id })])
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::{NewClip, Placement};
    use vv_core::{Content, Editor, Project, TrackKind};

    #[test]
    fn effects_are_found_again_in_other_clips() {
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let mut clip = |start: i64, kinds: &[&str]| {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, start);
            c.duration = Some(10);
            let id = e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0];
            for k in kinds {
                e.apply(Command::AddEffect { target: Target::Clip { id }, kind: (*k).into(), params: ParamMap::new(), index: None }).unwrap();
            }
            Target::Clip { id }
        };
        let a = clip(0, &["gaussian_blur", "invert", "gaussian_blur"]);
        let b = clip(10, &["invert", "gaussian_blur"]);
        let q = e.project().active().clone();
        let (la, lb) = (effects_of(&q, a), effects_of(&q, b));
        assert_eq!(twins(&q, &[b, a], la[0].id), [(b, lb[1].id), (a, la[0].id)], "the first blur of each");
        assert_eq!(twins(&q, &[b, a], la[2].id), [(a, la[2].id)], "the other clip has no second blur");
        assert_eq!(spot_of(a, 7, "radius").unwrap().path, "fx.7.radius");
    }

    #[test]
    fn a_drop_goes_before_the_effect_under_it() {
        // Order is a b c.
        assert_eq!(moved_index(0, 2), 1, "a before c");
        assert_eq!(moved_index(2, 0), 0, "c before a");
        assert_eq!(moved_index(1, 1), 1);
        assert_eq!(moved_index(0, 3), 2, "a to the end");
    }

    #[test]
    fn what_the_film_uses_most_is_offered_first() {
        let mut e = Editor::new(Project::new("Test"));
        assert_eq!(often(e.project(), false, 5).iter().map(|d| d.kind).collect::<Vec<_>>(), ["color", "gaussian_blur", "vignette", "film_grain", "sharpen"]);
        assert_eq!(often(e.project(), true, 5).len(), 5);
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        for (at, kinds) in [(0, &["glow", "vignette"][..]), (10, &["glow"])] {
            let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, at);
            c.duration = Some(10);
            let id = e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0];
            for k in kinds {
                e.apply(Command::AddEffect { target: Target::Clip { id }, kind: (*k).into(), params: ParamMap::new(), index: None }).unwrap();
            }
        }
        assert_eq!(often(e.project(), false, 4).iter().map(|d| d.kind).collect::<Vec<_>>(), ["glow", "vignette", "color", "gaussian_blur"]);
    }
}
