//! The right side while Cameras is open: how a key cuts, whose sound is heard, and how the cameras stand to each other.

use gpui::{AnyElement, App, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::Command;
use vv_core::model::Clip;

use crate::make::{self, by_all, here, known};
use crate::registry::set_chosen;
use crate::run::{Run, later, put_later};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::tool::{NO_BEATS, has_beats, on_beat, set_on_beat};
use crate::ui::{Choose, Scroller, button, h, number, property_row, scroll_area, select, v};

pub struct Side {
    scroll: Scroller,
}

impl Side {
    pub fn new(cx: &mut Context<Self>) -> Self {
        name(cx);
        cx.observe(&app(cx), |_, _, cx| {
            name(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&crate::state::transport(cx), |_: &mut Self, t, cx| if !t.read(cx).playing { cx.notify() }).detach();
        Self { scroll: Scroller::new() }
    }
}

/// The head names the clip the tool works on, also while a file or nothing is selected.
fn name(cx: &mut App) {
    let rate = app(cx).read(cx).sequence().settings.rate;
    let said = here(cx).map(|r| (r.cameras.name.clone().into(), what(r.cameras.angles.len(), rate.seconds(r.to() - r.from())).into()));
    set_chosen("cameras", said, cx);
}

fn what(cameras: usize, seconds: f64) -> String {
    let long = if seconds < 60. { format!("{seconds:.1} s") } else { format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60) };
    format!("{cameras} cameras, {long}")
}

/// Whether two parts look alike: the same effects with the same values, in the same order.
fn alike(a: &Clip, b: &Clip) -> bool {
    a.effects.len() == b.effects.len() && a.effects.iter().zip(&b.effects).all(|(a, b)| a.kind == b.kind && a.enabled == b.enabled && a.params == b.params)
}

/// The step of a camera with at most one digit after the point.
fn short(frames: f64) -> f64 {
    (frames * 10.).round() / 10.
}

/// Numbers and choices have this room around their words. The column stands out by it, so that all of them end at the margin.
const OUT: f32 = 6.;

impl Side {
    fn rows(&self, run: &Run, cx: &mut Context<Self>) -> Vec<Vec<AnyElement>> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx).read(cx);
        let (project, rate) = (state.project.clone(), state.sequence().settings.rate);
        let frame = state.playhead();
        let fact = |text: SharedString| s.body.on(div()).pr(px(OUT)).truncate().text_color(t.dim).child(text);
        let beats = has_beats(cx);
        let m = run.cameras.clone();
        let id = m.id;
        let heard: Vec<usize> = (0..m.angles.len()).filter(|i| project.media(m.angles[*i].media).is_some_and(|x| x.info.has_audio)).collect();
        let now = m.audio_angle.and_then(|a| heard.iter().position(|h| *h == a));
        let names = heard.iter().map(|i| Choose::from(format!("{} {}", i + 1, m.angles[*i].name))).collect();
        let from = heard.clone();
        let sound = select("sound-from", names, now, move |i, _, cx| {
            let to = from[i];
            app(cx).update(cx, |s, cx| _ = s.edit_all("Change where the sound comes from", vec![Command::UpdateMulticam { id, angles: None, audio_angle: Some(Some(to)) }], cx))
        });
        let mut keys = select("key-cuts", vec![Choose::from("At once"), Choose::from("On the next beat")], Some(usize::from(beats && on_beat(cx))), |i, _, cx| set_on_beat(i == 1, cx));
        if !beats {
            keys = keys.off(Some(NO_BEATS.into()));
        }
        let step = match known(id, cx) {
            Some(k) => by_all(k),
            None => "Not measured",
        };
        let first = vec![
            property_row("keys", "A key cuts").value(keys).into_any_element(),
            property_row("sound", "Sound from").value(sound.placeholder("The first camera").off(heard.is_empty().then(|| "No camera has sound".into()))).into_any_element(),
            property_row("by", "In step by").value(fact(step.into())).into_any_element(),
        ];
        let mut cameras = vec![];
        for (i, a) in m.angles.iter().enumerate() {
            let base = m.clone();
            let mut field = number(("later", i), short(later(&m, i, rate))).step(1.).decimals(1).unit("frames").signed().default(0.).on_change(move |v, phase, _, cx| {
                let angles = put_later(&base, i, v, rate);
                app(cx).update(cx, |s, cx| _ = s.slide("Move a camera", vec![Command::UpdateMulticam { id, angles: Some(angles), audio_angle: None }], phase, cx))
            });
            if i == 0 {
                field = field.off(Some("The others are counted from this camera".into()));
            }
            cameras.push(property_row(("camera", i), format!("{} {}", i + 1, a.name)).value(field).into_any_element());
        }
        let (part, _) = run.near(frame);
        let same = run.parts.iter().all(|c| alike(c, part));
        let others: Vec<_> = run.parts.iter().filter(|c| c.id != part.id).map(|c| c.id).collect();
        let from = part.id;
        let colour = button("same", "Use this part's").off((run.parts.len() < 2).then(|| "The clip has no cut yet".into())).tip("Gives every part the colour and the effects of the one you see").on_click(move |_, _, cx| {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Same colour on all", vec![Command::PasteAttributes { from, to: others.clone(), parts: vec!["effects".into()] }], cx))
        });
        let row = property_row("colour", "Same colour on all");
        let colour = if same && run.parts.len() > 1 { row.value(fact("Yes".into())) } else { row.value(div().pr(px(OUT)).child(colour)) };
        let last = vec![
            colour.into_any_element(),
            property_row("cuts", "Cuts so far").value(s.body.number().on(div()).pr(px(OUT)).text_color(t.text).child((run.parts.len() - 1).to_string())).into_any_element(),
            h().pt(px(8.)).child(button("step", if make::busy(cx) { "Lining up" } else { "Put in step again" }).command("cameras.step")).into_any_element(),
        ];
        vec![first, cameras, last]
    }
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(run) = here(cx) else {
            return div().child(s.body.on(div()).text_color(t.dim).child("Nothing is chosen."));
        };
        let groups = self.rows(&run, cx);
        let mut list = v().w_full().pl(px(8.)).pr(px(8. - OUT)).pb(px(8.));
        for (i, g) in groups.into_iter().enumerate() {
            list = list.when(i > 0, |d| d.child(div().mr(px(OUT)).my(px(if s.small { 4. } else { 6. })).h(px(1.)).bg(t.line))).children(g);
        }
        div().h_full().mx(px(-8.)).child(scroll_area("camera-rows").track(&self.scroll).on(t.stage).child(list))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::tests::film;

    #[test]
    fn parts_with_the_same_effects_look_alike() {
        let (p, _) = film();
        let a = (**p.active().clips().next().unwrap().1).clone();
        let mut b = a.clone();
        assert!(alike(&a, &b));
        let mut list = p.clone();
        let made = vv_core::ops::apply(&mut list, &Command::AddEffect { target: vv_core::edit::Target::Clip { id: a.id }, kind: "color".into(), params: Default::default(), index: None });
        assert!(made.is_ok());
        b.effects = list.active().find_clip(a.id).unwrap().1.effects.clone();
        assert!(!alike(&a, &b));
    }

    #[test]
    fn a_step_reads_as_frames() {
        assert_eq!((what(4, 10.62), what(2, 75.)), ("4 cameras, 10.6 s".into(), "2 cameras, 1:15".into()));
        assert_eq!((short(-0.96), short(3.004)), (-1., 3.));
    }
}
