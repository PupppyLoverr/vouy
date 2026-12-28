//! The right side while the tool Movement is open: the words and the typeface of a title, the chosen keyframe with how
//! the value comes and goes, and what works on the whole setting. All settings stand below, from the frame itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{App, Context, Entity, Focusable, IntoElement, Render, SharedString, Subscription, Window, div, prelude::*, px};
use vv_core::edit::ClipPatch;
use vv_core::model::{Clip, Project, TrackKind};
use vv_core::registry::generator;
use vv_core::{Command, Ease, Id, Param};

use super::fields::{self, At};
use super::keys::{self, KeyId};
use super::work::work;
use super::{ease, follow, layer, lead, toggle_here};
use crate::state::{AppState, app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, InputEvent, Phase, Scroller, Tone, TextInput, Why, button, field, h, icon_button, number, property_row, scroll_area, select, toast, toggle, v};

/// The room of a control around its text, by which the column stands out.
const OUT: f32 = 6.;

/// One text of a title.
#[derive(Clone, Debug, PartialEq)]
struct Words {
    title: Id,
    /// The clip that holds it: a layer, or the title itself when it is only one text.
    layer: Id,
    text: String,
    font: String,
}

fn words_of(p: &Project, c: &Clip) -> Vec<Words> {
    let one = |l: &Clip| Some(Words { title: c.id, layer: l.id, text: l.text()?.into(), font: l.params.get("font").map(|p| p.value.text()).unwrap_or_default() });
    if let Some(w) = one(c) {
        return vec![w];
    }
    let high = |c: &Clip| c.transform.get("position").map_or(0., |q| q.value.point()[1]);
    let mut all: Vec<(f64, Words)> = p.title_of(c).into_iter().flat_map(|q| q.clips()).filter_map(|(_, l)| Some((high(l), one(l)?))).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|w| w.1).collect()
}

/// The keyframe the right side is about: the selected one that leads, or the one under the playhead.
fn keyframe(cx: &App) -> Option<(KeyId, usize, usize)> {
    let w = work(cx);
    let s = app(cx).read(cx);
    let lead = lead(cx);
    let held = s.selection.keys.iter().rev().find(|k| lead.as_ref().is_some_and(|l| k.0 == l.0 && k.1 == l.1)).or(s.selection.keys.last()).cloned();
    let under = || {
        let (id, path) = lead.clone()?;
        let c = w.find(id)?;
        keys::keys_of(c, &path).iter().any(|k| k.t == s.playhead() - c.start).then(|| (id, path, s.playhead() - c.start))
    };
    let k = held.or_else(under)?;
    let list = keys::keys_of(w.find(k.0)?, &k.1);
    let i = list.iter().position(|q| q.t == k.2)?;
    Some((k, i, list.len()))
}

/// The keyframes that Arrives or Leaves changes: that of the stretch before for one, the own for the other.
fn ease_at(c: &Clip, path: &str, i: usize, arrives: bool) -> Option<(i64, Ease)> {
    let list = keys::keys_of(c, path);
    let i = if arrives { i.checked_sub(1)? } else { i };
    (i + 1 < list.len()).then(|| (list[i].t, list[i].ease))
}

/// The fonts that come with the program stand first.
fn own_fonts() -> Vec<String> {
    vv_core::registry::FONTS.iter().map(|f| f.to_string()).collect()
}

/// A text field that follows the film and gives back what is typed.
struct Typed {
    view: Entity<TextInput>,
    /// What the field was given last, or what was typed last.
    shown: Rc<RefCell<String>>,
    changed: Rc<Cell<bool>>,
    _subs: Vec<Subscription>,
}

pub struct Side {
    words: Option<(Words, Typed)>,
    formula: Option<((Id, String), Typed)>,
    /// The text of a title that was chosen when it has several.
    text: Option<Id>,
    /// A formula is being written for a setting that has none yet.
    writes: Option<(Id, String)>,
    /// The keyframes as they were before their length is dragged.
    before: Option<(std::sync::Arc<super::work::Work>, Vec<KeyId>)>,
    fonts: Rc<Vec<Choose>>,
    scroller: Scroller,
}

fn line_of(id: &'static str, label: impl Into<SharedString>, control: impl IntoElement) -> crate::ui::PropertyRow {
    property_row(id, label).value(control)
}

impl Side {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        cx.observe(&transport(cx), |_, t, cx| {
            if !t.read(cx).playing {
                cx.notify()
            }
        })
        .detach();
        cx.spawn(async move |me, cx| {
            let mut own: Vec<String> = own_fonts();
            let list = cx.background_executor().spawn(async { vv_engine::render::text::families() }).await;
            own.extend(list.into_iter().filter(|f| !vv_core::registry::FONTS.contains(&f.as_str())));
            _ = me.update(cx, |s, cx| {
                s.fonts = Rc::new(own.into_iter().map(Choose::from).collect());
                cx.notify();
            });
        })
        .detach();
        Self { words: None, formula: None, text: None, writes: None, before: None, fonts: Rc::new(own_fonts().into_iter().map(Choose::from).collect()), scroller: Scroller::new() }
    }

    /// `on` gets what is typed, and says whether it takes it. What it does not take stays in the field.
    fn typed(placeholder: &'static str, text: &str, mono: bool, on: impl Fn(&str, Phase, &mut App) -> bool + 'static, window: &mut Window, cx: &mut Context<Self>) -> Typed {
        let view = cx.new(|cx| {
            let i = TextInput::new(placeholder, cx).with_text(text.to_string());
            let lines = text.lines().count();
            if mono {
                i.mono()
            } else if lines > 1 {
                i.multiline().rows(lines.min(3))
            } else {
                i
            }
        });
        let (on, changed, shown) = (Rc::new(on), Rc::new(Cell::new(false)), Rc::new(RefCell::new(text.to_string())));
        let (told, open, seen) = (on.clone(), changed.clone(), shown.clone());
        let typed = window.subscribe(&view, cx, move |input, e: &InputEvent, _, cx| match e {
            InputEvent::Changed => {
                let text = input.read(cx).text().to_string();
                if *seen.borrow() != text {
                    seen.replace(text.clone());
                    open.set(true);
                    told(&text, Phase::Live, cx);
                }
            }
            InputEvent::Submit(text) if open.take() => open.set(!told(text, Phase::Done, cx)),
            InputEvent::Cancel if open.take() => _ = told("", Phase::Cancel, cx),
            _ => {}
        });
        let (field, open) = (view.clone(), changed.clone());
        let left = window.on_focus_out(&view.focus_handle(cx), cx, move |_, _, cx| {
            if open.take() {
                let text = field.read(cx).text().to_string();
                open.set(!on(&text, Phase::Done, cx));
            }
        });
        Typed { view, shown, changed, _subs: vec![typed, left] }
    }

    /// Takes over a text that was changed elsewhere, but never while somebody types.
    fn keep(t: &Typed, text: &str, cx: &mut Context<Self>) {
        if !t.changed.get() && *t.shown.borrow() != text {
            t.shown.replace(text.into());
            let text = text.to_string();
            t.view.update(cx, |i, cx| i.set_text(text, cx));
        }
    }

    fn title(&mut self, c: &Clip, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = app(cx).read(cx).project.clone();
        let all = words_of(&p, c);
        // The layer that is worked on says which text is meant.
        let on = layer(cx).filter(|id| all.iter().any(|w| w.layer == *id)).or(self.text);
        let w = all.iter().find(|w| Some(w.layer) == on).or(all.first())?.clone();
        if self.words.as_ref().is_none_or(|o| o.0.layer != w.layer || o.0.text.contains('\n') != w.text.contains('\n') && !o.1.changed.get()) {
            let (clip, layer) = (w.title, (w.title != w.layer).then_some(w.layer));
            let set = move |text: &str, phase: Phase, cx: &mut App| {
                let list = if phase == Phase::Cancel { vec![] } else { vec![Command::SetTitleText { clip, text: text.into(), layer }] };
                app(cx).update(cx, |s, cx| _ = s.slide("Change the text", list, phase, cx));
                true
            };
            let t = Self::typed("Type the text", &w.text, false, set, window, cx);
            self.words = Some((w.clone(), t));
        }
        let (_, t) = self.words.as_ref()?;
        Self::keep(t, &w.text, cx);
        let view = t.view.clone();
        let which = (all.len() > 1).then(|| {
            let ids: Vec<Id> = all.iter().map(|w| w.layer).collect();
            let names = all.iter().map(|w| Choose::from(w.text.lines().next().unwrap_or("Empty text").chars().take(24).collect::<String>())).collect();
            let me = cx.entity();
            select("which", names, ids.iter().position(|id| *id == w.layer), move |i, _, cx| {
                me.update(cx, |s, cx| {
                    s.text = Some(ids[i]);
                    cx.notify();
                })
            })
        });
        let font = {
            let (id, list) = (w.layer, self.fonts.clone());
            let now = if w.font.is_empty() { generator("title").and_then(|g| g.param("font")).map(|d| d.default_value().text()).unwrap_or_default() } else { w.font.clone() };
            let at = list.iter().position(|f| f.label == now);
            let names = list.clone();
            select("font", list.to_vec(), at, move |i, _, cx| {
                let c = Command::SetParam { clip: id, path: "content.font".into(), value: names[i].label.as_ref().into() };
                app(cx).update(cx, |s, cx| _ = s.edit_all("Change the font", vec![c], cx));
            })
            .placeholder(now)
        };
        Some(
            v().child(div().w_full().pr(px(OUT)).pb(px(4.)).child(field(&view).side()))
                .children(which.map(|s| line_of("which-text", "Text", s)))
                .child(line_of("typeface", "Font", font)),
        )
    }

    fn formula(&mut self, c: &Clip, path: &str, off: Why, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let one = (c.id, path.to_string());
        let has = keys::stored(c, path).and_then(|p| p.expr.clone());
        if has.is_none() && self.writes.as_ref() != Some(&one) {
            self.formula = None;
            let b = button("write", "None").ghost().off(off).tip("Write a formula for this setting").on_click(cx.listener(move |s, _, _, cx| {
                s.writes = Some(one.clone());
                cx.notify();
            }));
            return line_of("formula", "Formula", b).into_any_element();
        }
        let text = has.clone().unwrap_or_default();
        if self.formula.as_ref().is_none_or(|f| f.0 != one) {
            let (clip, path) = one.clone();
            let set = move |text: &str, phase: Phase, cx: &mut App| {
                let text = text.trim();
                let fits = text.is_empty() || vv_core::expr::check(text).is_ok();
                if phase == Phase::Done && fits {
                    express(clip, &path, Some(text).filter(|t| !t.is_empty()), cx);
                }
                fits
            };
            let f = Self::typed("wiggle(2, 10)", &text, true, set, window, cx);
            if has.is_none() {
                let focus = f.view.focus_handle(cx);
                window.on_next_frame(move |window, cx| window.focus(&focus, cx));
            }
            // What is wrong is said while it is typed.
            cx.observe(&f.view, |_, _, cx| cx.notify()).detach();
            self.formula = Some((one.clone(), f));
        }
        let Some((_, f)) = self.formula.as_ref() else { return div().into_any_element() };
        Self::keep(f, &text, cx);
        let view = f.view.clone();
        let written = view.read(cx).text().trim().to_string();
        let wrong = if written.is_empty() { None } else { vv_core::expr::check(&written).err() };
        let gives = has.filter(|_| wrong.is_none()).and_then(|e| {
            let def = keys::def_of(c, path)?;
            let fps = work(cx).seq.settings.rate.fps();
            let here = (app(cx).read(cx).playhead() - c.start) as f64;
            let p = keys::stored(c, path)?;
            let v = vv_core::expr::apply(&e, &Param { expr: None, ..p.clone() }.at(here, fps), here, fps).ok()?;
            let m = fields::measure(def, fps);
            Some(v.list().iter().map(|n| crate::ui::show_number(n * m.factor, 1)).collect::<Vec<_>>().join(", "))
        });
        let (clip, own) = one;
        let drop = icon_button("drop", "x").tip("Take the formula away").on_click(cx.listener(move |s, _, _, cx| {
            (s.writes, s.formula) = (None, None);
            express(clip, &own, None, cx);
            cx.notify();
        }));
        let gives = gives.map(|g| z.label.number().on(div()).text_color(t.dim).child(format!("= {g}")));
        let mut f = field(&view).side().trailing(h().gap(px(4.)).children(gives).child(drop));
        if let Some(w) = wrong {
            let mut c = w.chars();
            f = f.wrong(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default());
        }
        v().child(z.body.on(h()).h(z.h_row).text_color(t.dim).child("Formula")).child(div().w_full().pr(px(OUT)).child(f)).into_any_element()
    }
}

fn express(clip: Id, path: &str, text: Option<&str>, cx: &mut App) {
    let had = fields::find(clip, cx, |c, _, _| keys::stored(c, path).and_then(|p| p.expr.clone())).flatten();
    if had.as_deref() == text {
        return;
    }
    let c = Command::SetExpression { clip, path: path.into(), expression: text.map(Into::into) };
    app(cx).update(cx, |s, cx| _ = s.edit_all(if text.is_some() { "Change the formula" } else { "Take the formula away" }, vec![c], cx));
}

/// The ease of the stretch before or after the keyframe, chosen by name. Every selected keyframe gets it.
fn set_side(arrives: bool, name: &'static str, cx: &mut App) {
    let w = work(cx);
    let Some((k, ..)) = keyframe(cx) else { return };
    let mut all = app(cx).read(cx).selection.keys.clone();
    if !all.contains(&k) {
        all = vec![k];
    }
    let mut list: Vec<Command> = vec![];
    for (id, path, t) in all {
        let Some(c) = w.find(id) else { continue };
        let Some(i) = keys::keys_of(c, &path).iter().position(|q| q.t == t) else { continue };
        if let Some((frame, e)) = ease_at(c, &path, i, arrives) {
            list.push(Command::SetEase { clip: id, path, frame: Some(frame), ease: ease::with_side(e, arrives, name) });
        }
    }
    app(cx).update(cx, |s, cx: &mut Context<AppState>| _ = s.edit_all(if arrives { "Change how it arrives" } else { "Change how it leaves" }, list, cx));
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The rows scroll on their own when the side is low, and the controls stand out by the room around their text.
        let list = div().px(px(8.)).child(self.rows(window, cx));
        div().h_full().mx(px(-8.)).child(scroll_area("movement").track(&self.scroller).on(Theme::get(cx).stage).child(list))
    }
}

impl Side {
    /// Gives the chosen keyframes another length from the first to the last. The first one stays.
    fn stretch(&mut self, long: i64, phase: Phase, cx: &mut Context<Self>) {
        let (base, sel) = self.before.take().unwrap_or_else(|| (work(cx), app(cx).read(cx).selection.keys.clone()));
        let Some((a, b)) = keys::reach(&base.seq, &sel) else { return };
        let (list, now) = if phase == Phase::Cancel { (vec![], sel.clone()) } else { keys::stretched(&base.seq, &sel, a, b, a + long) };
        if phase == Phase::Live {
            self.before = Some((base, sel));
        }
        app(cx).update(cx, |s, cx| _ = s.slide("Stretch keyframes", list, phase, cx));
        super::select(now, cx);
    }

    fn rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let w = work(cx);
        let column = v().pt(z.gap_rows).mr(px(-OUT));
        let Some(own) = layer(cx).and_then(|id| w.find(id)).cloned() else { return column };
        // The words belong to the whole title, whichever of its layers is worked on.
        let above = w.outer(own.id).cloned();
        let title = above.as_ref().and_then(|c| self.title(c, window, cx)).map(IntoElement::into_any_element);
        let has_title = title.is_some();
        let track = w.seq.find_clip(own.id).map(|f| f.0.clone());
        let locked: Why = track.filter(|t| t.locked).map(|_| "The track is locked".into());
        let gap = || div().h(z.gap_rows);
        let first = lead(cx);
        let mut out = column.children(title).when(has_title, |d| d.child(gap()));
        let found = keyframe(cx);
        let one = found.as_ref().map(|(k, ..)| (k.0, k.1.clone())).or(first);
        let Some((c, path)) = one.and_then(|(id, p)| Some((w.find(id)?.clone(), p))) else {
            let words = z.body.on(div()).py(px(4.)).text_color(t.dim).child("Nothing moves yet. Choose a setting in the list and add its first keyframe.");
            return out.child(words).child(gap()).children(blur(&own, locked, cx));
        };
        let Some(def) = keys::def_of(&c, &path) else { return out };
        let several = app(cx).read(cx).selection.keys.len();
        if let Some((k, i, n)) = &found {
            let at = c.start + k.2;
            let says = if several > 1 { format!("{several} keyframes") } else { format!("Keyframe {} of {n}", i + 1) };
            let time = w.seq.settings.rate.timecode(at);
            let go = button("time", time).ghost().tip("Go to this keyframe").on_click(move |_, _, cx| transport(cx).update(cx, |t, cx| t.scrub(at, cx)));
            out = out.child(z.body.medium().on(h()).h(z.h_row).justify_between().child(div().text_color(t.text).child(says)).child(go));
            let value = &keys::keys_of(&c, &path)[*i].v;
            out = out.child(line_of("value", keys::name_of(&c, &path), fields::numbers(c.id, &path, def, value, At::Key(k.2), locked.clone(), cx)));
            if let Some((a, b)) = keys::reach(&w.seq, &app(cx).read(cx).selection.keys) {
                let (me, rate) = (cx.entity(), w.seq.settings.rate);
                let long = number("stretch", rate.seconds(b - a)).range(rate.seconds(1), 36_000.).step(0.1).decimals(2).unit("s").off(locked.clone()).on_change(move |v, phase, _, cx| {
                    me.update(cx, |s, cx| s.stretch(rate.frames(v), phase, cx))
                });
                out = out.child(line_of("stretch-row", "First to last", long));
            }
            for arrives in [true, false] {
                let label = if arrives { "Arrives" } else { "Leaves" };
                let e = ease_at(&c, &path, *i, arrives);
                let why: Why = match (&locked, &e) {
                    (Some(w), _) => Some(w.clone()),
                    (_, None) => Some(if arrives { "Nothing comes before the first keyframe".into() } else { "Nothing follows the last keyframe".into() }),
                    _ => None,
                };
                let (names, on) = ease::sides(e.map_or(Ease::Linear, |e| e.1), arrives);
                let own = if e.is_some() && on.is_none() { "Own curve" } else { "" };
                let pick = select(if arrives { "arrives" } else { "leaves" }, names, on.filter(|_| e.is_some()), move |i, _, cx| set_side(arrives, ease::side_names(arrives)[i], cx));
                out = out.child(line_of(if arrives { "arrives-row" } else { "leaves-row" }, label, pick.placeholder(own).off(why)));
            }
        } else {
            let one = (c.id, path.clone());
            let add = button("add", "Add a keyframe").ghost().icon("keyframe").off(locked.clone()).command("keys.toggle").on_click(move |_, _, cx| toggle_here(Some(one.clone()), cx));
            // The rows are those of a keyframe, so nothing below moves when the playhead reaches one.
            out = out.child(z.body.medium().on(h()).h(z.h_row).justify_between().child(div().text_color(t.text).child(keys::name_of(&c, &path))).child(add));
            out = out.child(line_of("value", "At the playhead", fields::numbers(c.id, &path, def, &fields::now(c.id, &path, cx), At::Playhead, locked.clone(), cx)));
            for (id, own, label) in [("arrives-row", "arrives", "Arrives"), ("leaves-row", "leaves", "Leaves")] {
                let why: Why = Some(locked.clone().unwrap_or_else(|| "No keyframe is at the playhead".into()));
                out = out.child(line_of(id, label, select(own, vec![], None, |_, _, _| {}).placeholder("").off(why)));
            }
        }
        out = out.child(gap()).children(blur(&own, locked.clone(), cx));
        let on = follow::follows(c.id, &path, cx);
        let why = locked.clone().or_else(|| follow::why_not(def).map(Into::into));
        let (id, p) = (c.id, path.clone());
        let sound = toggle("sound", on).off(why).on_change(move |on, _, cx| {
            if on && fields::find(id, cx, |c, _, _| keys::keys_of(c, &p).len()).unwrap_or(0) > 0 {
                toast(Tone::Info, "The keyframes of this setting are made new from the sound.", cx);
            }
            follow::set(id, p.clone(), on, cx)
        });
        out.child(line_of("sound-row", "Follows the sound", div().pr(px(OUT)).child(sound))).child(self.formula(&c, &path, locked, window, cx))
    }
}

/// A sound has nothing to blur.
fn blur(c: &Clip, off: Why, cx: &App) -> Option<impl IntoElement + use<>> {
    let id = c.id;
    if work(cx).seq.find_clip(id).is_some_and(|(t, _)| t.kind == TrackKind::Audio) {
        return None;
    }
    let t = toggle("blur", c.motion_blur).off(off).on_change(move |on, _, cx| {
        let c = Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { motion_blur: Some(on), ..Default::default() }) };
        app(cx).update(cx, |s, cx| _ = s.edit_all("Turn blur of movement on or off", vec![c], cx));
    });
    Some(line_of("blur-row", "Blur of movement", div().pr(px(OUT)).child(t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_is_the_stretch_before_and_leaves_the_one_after() {
        let (e, a, _) = crate::keyframes::keys::tests::sample();
        let c = e.project().active().find_clip(a).unwrap().1.clone();
        let path = "transform.position";
        let list = keys::keys_of(&c, path);
        let last = list.len() - 1;
        assert_eq!(ease_at(&c, path, 0, true), None, "nothing comes before the first");
        assert_eq!(ease_at(&c, path, last, false), None, "nothing follows the last");
        assert_eq!(ease_at(&c, path, last, true), Some((list[last - 1].t, list[last - 1].ease)));
        assert_eq!(ease_at(&c, path, 0, false), Some((list[0].t, list[0].ease)));
    }

    #[test]
    fn a_title_gives_the_words_of_its_layers() {
        let (mut e, clip, ids) = crate::keyframes::work::tests::title();
        e.apply(Command::SetParam { clip: ids[0], path: "content.text".into(), value: "Wing".into() }).unwrap();
        let c = e.project().active().find_clip(clip).unwrap().1.clone();
        let all = words_of(e.project(), &c);
        assert_eq!(all.iter().map(|w| (w.title, w.layer)).collect::<Vec<_>>(), [(clip, ids[0])], "a shape has no words");
    }
}
