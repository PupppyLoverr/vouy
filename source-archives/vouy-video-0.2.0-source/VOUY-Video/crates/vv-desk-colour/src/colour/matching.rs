//! Matching clips to a reference picture.

use std::sync::Arc;

use gpui::{App, AppContext, Entity, Global, RenderImage, SharedString};
use vv_core::model::Clip;
use vv_core::{Id, Value};
use vv_engine::Session;
use vv_engine::frame::Frame;
use vv_engine::render::Options;
use vv_engine::render::effects::match_data;

use super::{grade, near, stills};
use crate::commands;
use crate::state::app;
use crate::ui::{drop_picture, to_image};

#[derive(Clone)]
pub struct Reference {
    pub name: SharedString,
    frame: Arc<Frame>,
    pub image: Option<Arc<RenderImage>>,
}

/// The reference, and whether a match is being worked out.
pub struct Matcher {
    pub reference: Option<Reference>,
    pub busy: bool,
}

struct Shared(Entity<Matcher>);

impl Global for Shared {}

pub fn matcher(cx: &mut App) -> Entity<Matcher> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Matcher { reference: None, busy: false }
    });
    cx.set_global(Shared(e.clone()));
    e
}

pub fn has_reference(cx: &App) -> bool {
    cx.try_global::<Shared>().is_some_and(|s| s.0.read(cx).reference.is_some())
}

fn refer(name: SharedString, frame: Frame, cx: &mut App) {
    let image = to_image(&frame);
    matcher(cx).update(cx, |m, cx| {
        if let Some(old) = m.reference.replace(Reference { name, frame: Arc::new(frame), image }).and_then(|r| r.image) {
            drop_picture(old, cx);
        }
        cx.notify();
    });
}

fn take(name: SharedString, read: impl FnOnce(&Session) -> Result<Frame, String> + Send + 'static, cx: &mut App) {
    grade::work(cx, read, move |r, cx| match r {
        Ok(frame) => refer(name, frame, cx),
        Err(e) => commands::complain(e, cx),
    });
    super::open_part(super::Part::Match, cx);
}

/// Renders the film at a frame, large enough to compare colours.
fn picture(width: u32) -> Options {
    Options { scale: (640. / width as f32).min(1.), draft: false, transparent: false, sdr_preview: false }
}

/// Makes the picture at the playhead the one to match.
pub fn refer_to_frame(cx: &mut App) {
    let s = app(cx);
    let s = s.read(cx);
    let set = &s.sequence().settings;
    let (sequence, frame, options) = (s.project.active_sequence, s.playhead(), picture(set.width));
    let (film, clip) = (s.project.clone(), grade::under(s));
    let read = move |session: &Session| Ok(session.render_project(&near::alone(&film, clip.as_deref()), sequence, frame, options));
    take(set.rate.timecode(frame).into(), read, cx);
}

/// Matches the shown clips to another one, as it looks in the middle.
pub fn match_to(clip: &Clip, cx: &mut App) {
    let s = app(cx);
    let s = s.read(cx);
    let (sequence, frame, options) = (s.project.active_sequence, near::middle(clip), picture(s.sequence().settings.width));
    let (film, clip) = (s.project.clone(), clip.clone());
    let name: SharedString = crate::names::clip_name(&film, &clip).into();
    let read = move |session: &Session| session.render_project(&near::alone(&film, Some(&clip)), sequence, frame, options);
    grade::work(cx, read, move |frame, cx| {
        refer(name, frame, cx);
        run(cx);
    });
}

/// Matches to the clip that stands before or after the shown one.
pub fn match_to_next(after: bool, cx: &mut App) {
    if let Some(clip) = near::beside(app(cx).read(cx), after) {
        match_to(&clip, cx);
    }
}

pub fn refer_to_still(id: u64, cx: &mut App) {
    let name = stills::name(id, cx).unwrap_or_default();
    take(
        name,
        move |session: &Session| {
            vv_engine::media_io::read_image(&stills::file(session, id), Some((640, 640)), Default::default())
                .map_err(|e| format!("The kept frame could not be opened: {e}"))
        },
        cx,
    );
}

/// Moves the colours of the shown clips to those of the reference.
pub fn run(cx: &mut App) {
    let me = matcher(cx);
    let Some(reference) = me.read(cx).reference.as_ref().map(|r| r.frame.clone()) else {
        return refer_to_frame(cx);
    };
    let state = app(cx);
    let s = state.read(cx);
    let (clips, head, project, sequence) = (grade::targets(s), s.playhead(), s.project.clone(), s.project.active_sequence);
    let scale = (480. / s.sequence().settings.width as f32).min(1.);
    let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    if clips.is_empty() || me.read(cx).busy {
        return;
    }
    me.update(cx, |m, cx| {
        m.busy = true;
        cx.notify();
    });
    state.update(cx, |s, cx| {
        s.run(
            move |session| {
                let one = |c: &Arc<vv_core::Clip>| {
                    let at = if (c.start..c.start + c.duration).contains(&head) { head } else { c.start + c.duration / 2 };
                    let project = grade::input_of(&project, c.id, "match", true);
                    let f = session.render_project(&project, sequence, at, Options { scale, draft: false, transparent: true, sdr_preview: false });
                    match_data(&f, &reference)
                };
                clips.iter().map(one).collect::<Vec<_>>()
            },
            move |s, list, cx| {
                let n = list.len();
                let commands = list
                    .into_iter()
                    .zip(ids)
                    .filter_map(|(data, id)| {
                        let (_, c) = s.sequence().find_clip(id)?;
                        let run = super::store::run_of(c);
                        Some(grade::set(c, run.as_ref(), "match", &[("data", Value::Text(data)), ("mix", Value::Num(100.))], 0))
                    })
                    .flatten()
                    .collect();
                s.edit_all(if n == 1 { "Match the clip" } else { "Match the clips" }, commands, cx);
                me.update(cx, |m, cx| {
                    m.busy = false;
                    cx.notify();
                });
            },
            cx,
        )
    });
}

