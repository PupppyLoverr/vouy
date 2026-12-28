//! Films that the program makes from what is there, each by name in the field (section 11 of `docs/design.md`): a first cut
//! of the footage, the best moments of a long recording, and a copy of the film in another shape. Each result is a
//! sequence of its own, so the film stays as it is.

use std::sync::Arc;

use gpui::App;
use parking_lot::Mutex;
use vv_core::{Id, Project};
use vv_engine::ai::{Plan, planners, reframe};
use vv_engine::{JobState, Session};

use crate::commands::{CommandDef, command};
use crate::state::{AppState, app};
use crate::ui::{Tone, toast, toast_with};

const HEADING: &str = "Tools";
const NO_FOOTAGE: &str = "Add footage with a picture first";
/// How often it is planned again when the film changed while it was planned.
const TRIES: usize = 3;
/// How long a moment may be, in seconds.
const MOMENT: [f64; 2] = [15., 60.];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Make {
    FirstCut,
    /// The best moments of a file, or of a sequence.
    Moments(Id),
    Shape(Id, u32, u32),
}

impl Make {
    /// The job at the top of the window, and the step in the history.
    fn title(self) -> &'static str {
        match self {
            Make::FirstCut => "First cut",
            Make::Moments(_) => "Best moments",
            Make::Shape(..) => "Copy in another shape",
        }
    }

    fn footage(self, p: &Project) -> Result<Vec<Id>, String> {
        Ok(match self {
            Make::FirstCut => p.media.iter().map(|m| m.id).collect(),
            Make::Moments(id) if p.media(id).is_some() => vec![id],
            Make::Moments(_) => vec![],
            Make::Shape(s, w, h) => reframe::footage(p, s, w, h).map_err(|e| e.to_string())?,
        })
    }

    fn plan(self, p: &Project, session: &Session, progress: &(dyn Fn(f64, &str) -> bool + Sync)) -> Result<Plan, String> {
        match self {
            Make::FirstCut => planners::rough_cut(p, &planners::Brief::default(), session.toolbox()),
            Make::Moments(id) => planners::highlights(p, id, 3, MOMENT, session.toolbox()),
            Make::Shape(s, w, h) => reframe::plan_using(p, s, w, h, session.toolbox(), progress),
        }
        .map_err(|e| e.to_string())
    }
}

/// The size of the film in a shape, with the short side it has now: 1080 by 1920 for a film of 1920 by 1080.
fn in_shape(width: u32, height: u32, across: u32, down: u32) -> (u32, u32) {
    let short = width.min(height);
    let even = |n: f64| (n / 2.).round() as u32 * 2;
    if across < down { (short, even(short as f64 * down as f64 / across as f64)) } else { (even(short as f64 * across as f64 / down as f64), short) }
}

fn has_shape(cx: &App, across: u32, down: u32) -> bool {
    let s = &app(cx).read(cx).sequence().settings;
    in_shape(s.width, s.height, across, down) == (s.width, s.height)
}

/// The videos that have no light copy yet.
fn heavy(s: &AppState) -> Vec<Id> {
    let list = s.project.media.iter().filter(|m| m.kind == vv_core::model::MediaKind::Video && !s.session.is_offline(m.id));
    list.map(|m| m.id).filter(|id| s.session.light_copy(*id).is_none()).collect()
}

fn has_footage(cx: &App) -> bool {
    app(cx).read(cx).project.media.iter().any(|m| m.info.width > 0)
}

/// What the best moments are looked for in: the chosen file, the file of the selected clip when it is long enough to have
/// more than one, else the open film.
fn recording(s: &AppState) -> Id {
    let file = s.selection.media.first().copied().filter(|_| s.area == "media");
    let clip = || match &s.primary()?.1.content {
        vv_core::Content::Media { media } => s.project.media(*media).filter(|m| m.info.duration >= 2. * MOMENT[1]).map(|m| m.id),
        _ => None,
    };
    file.or_else(clip).unwrap_or(s.project.active_sequence)
}

/// Makes it in the background. The window stays free, and the work can be stopped in the list of jobs.
fn work(session: &Arc<Session>, what: Make) -> Result<Plan, String> {
    let (made, p, me) = (Arc::new(Mutex::new(None)), session.project(), Arc::downgrade(session));
    let slot = made.clone();
    let job = session.long_job(what.title(), "generate", &format!("{what:?}"), &p, &|old| std::ptr::eq(old, &*session.project()), move |job| {
        let session = me.upgrade().ok_or("The film was closed.")?;
        session.study(&what.footage(&session.project())?, None, &|part, note| job.progress(part * 0.7, note)).map_err(|_| "It was stopped.".to_string())?;
        let plan = what.plan(&session.project(), &session, &|part, note| job.progress(0.7 + part * 0.3, note))?;
        *slot.lock() = Some(plan);
        Ok(Default::default())
    });
    let end = session.wait_job(job, &|_| true);
    session.take_long_job(job);
    let plan = made.lock().take();
    match end {
        Some(j) if j.state == JobState::Failed => Err(j.error.unwrap_or_else(|| "It could not be made.".into())),
        _ => plan.ok_or_else(String::new),
    }
}

fn start(what: Make, tries: usize, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let session = s.session.clone();
        s.run(
            move |_| work(&session, what),
            move |s, plan, cx| {
                let plan = match plan {
                    Ok(p) => p,
                    // It was stopped by the person.
                    Err(why) if why.is_empty() => return,
                    Err(why) => return toast(Tone::Warn, why, cx),
                };
                let (before, back) = (s.project.clone(), s.project.active_sequence);
                if before.next_id != plan.base_next_id && tries > 1 {
                    return cx.defer(move |cx| start(what, tries - 1, cx));
                }
                let note = plan.warnings.first().cloned();
                if let Err(e) = s.session.apply_plan("user", &plan, None) {
                    return toast(Tone::Warn, e.to_string(), cx);
                }
                let new: Vec<(Id, String)> = s.session.project().sequences.iter().filter(|q| !q.title && before.sequence(q.id).is_none()).map(|q| (q.id, q.name.clone())).collect();
                let Some((first, name)) = new.first().cloned() else {
                    return toast(Tone::Info, note.unwrap_or(plan.summary), cx);
                };
                s.open_sequence(first, cx);
                s.set_selection(Default::default(), cx);
                s.leave_tool(cx);
                if let Some(window) = cx.windows().first().copied() {
                    cx.defer(move |cx| _ = window.update(cx, |_, window, cx| crate::asks::settings::close(window, cx)));
                }
                let said = match new.len() {
                    1 => format!("\u{201c}{name}\u{201d} is a new sequence. The other one is as it was."),
                    n => format!("{n} sequences were made. Choose between them at the top, beside the name of the film."),
                };
                toast_with(Tone::Good, note.map_or(said.clone(), |n| format!("{said} {n}")), "Go back", move |_, cx| app(cx).update(cx, |s, cx| s.open_sequence(back, cx)), cx);
            },
            cx,
        );
    });
}

fn shape(across: u32, down: u32, cx: &mut App) {
    let s = app(cx).read(cx);
    let (id, set) = (s.project.active_sequence, &s.sequence().settings);
    let (w, h) = in_shape(set.width, set.height, across, down);
    start(Make::Shape(id, w, h), TRIES, cx);
}

pub fn commands() -> Vec<CommandDef> {
    const NO_CLIP: &str = "The film has no clip yet";
    vec![
        command("make.first_cut", "Make a first cut of the footage", HEADING, "movie", |_, cx| start(Make::FirstCut, TRIES, cx)).needs(has_footage, NO_FOOTAGE),
        command("make.moments", "Find the best moments", HEADING, "star", |_, cx| {
            let what = Make::Moments(recording(app(cx).read(cx)));
            start(what, TRIES, cx)
        })
        .needs(has_footage, NO_FOOTAGE),
        command("make.tall", "Make a tall copy for phones", HEADING, "crop-portrait", |_, cx| shape(9, 16, cx))
            .needs_so(|cx| app(cx).read(cx).has_clips() && !has_shape(cx, 9, 16), |cx| if app(cx).read(cx).has_clips() { "The film is tall already".into() } else { NO_CLIP.into() }),
        command("make.square", "Make a square copy", HEADING, "crop-square", |_, cx| shape(1, 1, cx))
            .needs_so(|cx| app(cx).read(cx).has_clips() && !has_shape(cx, 1, 1), |cx| if app(cx).read(cx).has_clips() { "The film is square already".into() } else { NO_CLIP.into() }),
        command("make.wide", "Make a wide copy", HEADING, "crop-landscape", |_, cx| shape(16, 9, cx))
            .needs_so(|cx| app(cx).read(cx).has_clips() && !has_shape(cx, 16, 9), |cx| if app(cx).read(cx).has_clips() { "The film is wide already".into() } else { NO_CLIP.into() }),
        command("make.light", "Make light copies", HEADING, "copy", |_, cx| {
            let s = app(cx).read(cx);
            heavy(s).into_iter().for_each(|id| _ = s.session.make_proxy(id));
        })
        .needs(|cx| !heavy(app(cx).read(cx)).is_empty(), "No video is left without a light copy"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_keeps_the_short_side() {
        assert_eq!(in_shape(1920, 1080, 9, 16), (1080, 1920));
        assert_eq!(in_shape(3840, 2160, 9, 16), (2160, 3840));
        assert_eq!(in_shape(1920, 1080, 1, 1), (1080, 1080));
        assert_eq!(in_shape(1080, 1920, 16, 9), (1920, 1080));
        assert_eq!(in_shape(1920, 1080, 16, 9), (1920, 1080), "the same shape is no copy");
    }
}
