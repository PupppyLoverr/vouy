//! film_check: the planner's checks of the timeline, then a look at rendered frames and a listen at the sound cuts.

use crate::args::round;
use crate::{Cx, Out, said};
use serde_json::{Value, json};
use std::sync::Arc;
use vv_ai::planners;
use vv_core::{Clip, Id, Project, Sequence};
use vv_engine::{JobHandle, Session};
use vv_render::watch;

mod pictures;

pub const ABOUT: &str = "Looks for mistakes before export: gaps, flash frames, missing media, loudness, clipped sound, captions that are too fast, damage in the project. Looks at frames around cuts and one a second elsewhere for black frames, wrong or repeated frames, footage that stands still, black bars and words that do not stand out. Listens at cuts for clicks and sound that stops dead. watched says what it looked at.";

pub const ARGS: &[crate::args::Spec] = &[
    ("sequence?", "id", ""),
    ("frames?", "number", "Most to render, default 2400."),
    ("step?", "number", "Seconds between looks away from cuts, default 1."),
    crate::long::ARG,
];

/// Most sound cuts that are heard.
const SOUND_CUTS: usize = 240;

pub fn run(cx: &Cx) -> Out {
    let p = cx.project();
    let id = cx.sequence(&p)?.id;
    let limits = watch::Limits {
        frames: cx.args.int("frames").map_or(watch::Limits::default().frames, |n| n.clamp(40, 100_000) as usize),
        step: cx.args.num("step").filter(|n| n.is_finite()).map_or(watch::Limits::default().step, |n| n.clamp(0.04, 600.0)),
    };
    cx.call.long_running("Checking the film");
    cx.progress(0.01, "Reading the timeline");
    let (film, me) = (p.clone(), Arc::downgrade(&cx.app.session));
    let work = move |job: &JobHandle| {
        let session = me.upgrade().ok_or("The project was closed.")?;
        look(&session, &film, id, limits, &|part, note| job.progress(part, note))
    };
    let key = format!("{id} {} {}", limits.frames, limits.step);
    let job = cx.session().long_job("Check the film", "check", &key, &p, &|old| crate::same_cut(old, &p), work);
    said(cx.collect(job, 0.0)?.result)
}

/// The report. `go_on` hears how far it is and says whether to go on.
fn look(session: &Session, p: &Project, id: Id, limits: watch::Limits, go_on: &(dyn Fn(f64, &str) -> bool + Sync)) -> Result<Value, String> {
    let stopped = || "This call was stopped.".to_string();
    let s = p.sequence(id).ok_or("That sequence does not exist.")?;
    let rate = s.settings.rate;
    go_on(0.02, "Listening to the mix");
    let old = planners::check_film(p, s.id, session.toolbox()).map_err(|e| e.to_string())?;
    if !go_on(0.2, "Watching the film") {
        return Err(stopped());
    }

    let scale = watch::scale(&s.settings);
    let beside = session.beside();
    let render = |f: i64| beside.render(p, s.id, f, vv_render::Options { scale, sdr_preview: true, ..Default::default() });
    let seen = watch::film_with(p, s.id, limits, &|| session.hands(), &render, &|part| go_on(0.2 + part * 0.7, "Watching the film")).ok_or_else(stopped)?;

    go_on(0.88, "Reading the words");
    let render_at = |p: &Project, id: Id, f: i64, scale: f32, transparent: bool| beside.render(p, id, f, vv_render::Options { scale, transparent, sdr_preview: true, ..Default::default() });
    let boxed = pictures::burnt_bars(session, p, s, &seen, &render_at);
    let (faint, read, texts) = pictures::faint_words(session, p, s, &render_at, &|| go_on(0.9, "Reading the words")).ok_or_else(stopped)?;

    go_on(0.92, "Listening at the cuts");
    let all = sound_cuts(s);
    let heard: Vec<i64> = if all.len() <= SOUND_CUTS { all.clone() } else { (0..SOUND_CUTS).map(|i| all[i * all.len() / SOUND_CUTS]).collect() };
    let reach = rate.frames(0.35).max(2);
    let (sample_rate, total) = (s.settings.sample_rate, s.duration());
    let sounds: Vec<(i64, Heard)> = session.spread(heard.len(), &|i| {
        // Past the end of the film there is no sound by nature, and `hear_cut` asks for sound on both sides.
        let (c, from) = (heard[i], (heard[i] - reach).max(0));
        let mix = session.sound_of(p, s.id, [from, (c + reach).min(total)]);
        go_on(0.92, "Listening at the cuts").then(|| (c, hear_cut(&mix, sample_rate, (rate.sample(c, sample_rate) - rate.sample(from, sample_rate)) as usize)))
    });
    let last = session.sound_of(p, s.id, [(total - reach).max(0), total]);
    if sounds.len() < heard.len() || !go_on(0.98, "Listening at the cuts") {
        return Err(stopped());
    }

    let at = |frame: i64| round(rate.seconds(frame));
    // The frames tell more about a gap than the timeline does, so the planner's word for the same place is left out.
    let covered = |frame: i64| seen.faults.iter().any(|f| matches!(f.kind, "black" | "gap" | "flash_frame") && (f.frame - frame).abs() <= 1);
    let mut list: Vec<(i64, Value)> = old
        .iter()
        .filter(|i| !(matches!(i.kind.as_str(), "gap" | "flash_frame") && covered(i.frame)))
        .map(|i| (i.frame, json!({ "time": at(i.frame), "kind": i.kind, "message": i.message, "serious": i.serious })))
        .collect();
    list.extend(seen.faults.iter().map(|f| (f.frame, json!({ "time": at(f.frame), "kind": f.kind, "message": f.message, "serious": f.serious, "frames": f.frames }))));
    list.extend(boxed.into_iter().chain(faint).map(|(f, kind, message, serious)| (f, json!({ "time": at(f), "kind": kind, "message": message, "serious": serious }))));
    for (c, h) in &sounds {
        let (ends, starts) = (sound_edge(s, *c, true), sound_edge(s, *c, false));
        let name = |c: Option<&Clip>| c.map_or("a clip".to_string(), |c| format!("'{}'", c.name));
        let place = watch::place(rate, *c);
        let (kind, message) = match h {
            Heard::Fine => continue,
            Heard::Click => (
                "click",
                match (ends, starts) {
                    (Some(_), Some(_)) => format!("The sound clicks at {place}, where {} ends and {} starts. Put a short fade on both.", name(ends), name(starts)),
                    (Some(_), None) => format!("The sound clicks at {place}, where {} ends in the middle of a wave. Put a short fade out on it.", name(ends)),
                    _ => format!("The sound clicks at {place}, where {} starts in the middle of a wave. Put a short fade in on it.", name(starts)),
                },
            ),
            Heard::Dead { back: Some(t) } => ("sound_drop", format!("The sound drops out for {:.0} ms at {place}, after {}. Close the hole or let room tone run under it.", t * 1000.0, name(ends))),
            Heard::Dead { back: None } => ("sound_drop", format!("The sound stops dead at {place}, where {} ends: full level, then silence. Fade it out or let something run on.", name(ends))),
        };
        list.push((*c, json!({ "time": at(*c), "kind": kind, "message": message, "serious": true })));
    }
    if let Some(level) = hear_end(&last, sample_rate) {
        let message = format!("The film ends at {} while the sound is still at about {level:.0} dB, so it stops dead. Fade the last sound out, or let it ring out.", watch::place(rate, total));
        list.push((total, json!({ "time": at(total), "kind": "sound_drop", "message": message, "serious": false })));
    }
    list.sort_by_key(|(frame, v)| (*frame, v["serious"] != true));

    let mut not = vec![format!(
        "Away from cuts one frame every {} s was looked at: {} of {} frames in all, at {} by {} pixels. A fault of a few frames inside a shot, or one as small as thin text, can pass.",
        round(seen.step),
        seen.frames,
        total,
        seen.size.0,
        seen.size.1
    )];
    if seen.cuts < seen.cuts_in_film {
        not.push(format!("{} of {} cuts were not looked at, to stay within {} frames. Pass a higher frames to look at all.", seen.cuts_in_film - seen.cuts, seen.cuts_in_film, limits.frames));
    }
    if heard.len() < all.len() {
        not.push(format!("{} of {} sound cuts were not heard.", all.len() - heard.len(), all.len()));
    }
    if read < texts {
        not.push(format!("{} of {texts} titles and captions were not judged for how well they stand out.", texts - read));
    }
    if s.nested().next().is_some() {
        not.push("Sound cuts inside nested sequences were not heard.".into());
    }
    let lost = old.iter().filter(|i| i.kind == "missing_media").count();
    if lost > 0 {
        not.push(format!("{} missing. Cards stand in their place, so the pictures and sound of their clips were not checked.", if lost == 1 { "1 file is".to_string() } else { format!("{lost} files are") }));
    }
    Ok(json!({
        "issues": list.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "project_problems": vv_core::query::problems(p),
        "watched": {
            "frames": seen.frames,
            "frames_in_film": total,
            "size": [seen.size.0, seen.size.1],
            "cuts": seen.cuts,
            "cuts_in_film": seen.cuts_in_film,
            "step": round(seen.step),
            "sound_cuts": heard.len(),
            "sound_cuts_in_film": all.len(),
            "not_looked_at": not,
        },
    }))
}

/// Frames inside the film where a clip that is heard starts or ends.
fn sound_cuts(s: &Sequence) -> Vec<i64> {
    let end = s.duration();
    let mut v: Vec<i64> = s.audible_tracks().flat_map(|t| t.clips.iter().filter(|c| c.enabled).flat_map(|c| [c.start, c.end()])).filter(|f| *f > 0 && *f < end).collect();
    v.sort();
    v.dedup();
    v
}

fn sound_edge(s: &Sequence, frame: i64, ends: bool) -> Option<&Clip> {
    s.audible_tracks().find_map(|t| t.clips.iter().find(|c| c.enabled && if ends { c.end() == frame } else { c.start == frame })).map(|c| &**c)
}

/// What a cut sounds like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Fine,
    /// A jump in the wave that the sound around it does not explain.
    Click,
    /// Full level, then digital silence. `back` is when sound returns, in seconds, if it does soon.
    Dead { back: Option<f64> },
}

/// Judges stereo sound around a cut that lies at sample `at`.
pub fn hear_cut(stereo: &[f32], rate: u32, at: usize) -> Heard {
    let n = stereo.len() / 2;
    let ms = |t: f64| (t * rate as f64 / 1000.0) as usize;
    if at < ms(60.0) || at + ms(100.0) > n {
        return Heard::Fine;
    }
    let rms = |a: usize, b: usize| {
        let part = &stereo[a.min(n) * 2..b.min(n) * 2];
        (part.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / part.len().max(1) as f64).sqrt()
    };
    const SILENT: f64 = 0.0003;
    // A fade of a frame or more has taken the level down before the cut. Without one the sound is still as loud as it was.
    let (before, last) = (rms(at.saturating_sub(ms(150.0)), at - ms(50.0)), rms(at - ms(30.0), at - ms(5.0)));
    if before > 0.01 && last > 0.6 * before && rms(at + ms(20.0), at + ms(80.0)) < SILENT {
        let step = ms(10.0);
        let back = (at + ms(80.0)..n.saturating_sub(step)).step_by(step).find(|i| rms(*i, i + step) > 0.002);
        return Heard::Dead { back: back.map(|i| (i - at) as f64 / rate as f64) };
    }
    let jump = |i: usize| (stereo[i * 2] - stereo[i * 2 - 2]).abs().max((stereo[i * 2 + 1] - stereo[i * 2 - 1]).abs());
    let (mut top, mut where_) = (0.0f32, at);
    for i in at - ms(3.0)..at + ms(15.0) {
        if jump(i) > top {
            (top, where_) = (jump(i), i);
        }
    }
    let near = (where_.saturating_sub(300).max(1)..(where_ + 300).min(n)).filter(|i| i.abs_diff(where_) > 8).map(jump).fold(0.0, f32::max);
    if top > 0.05 && top > 4.0 * near.max(1e-4) { Heard::Click } else { Heard::Fine }
}

/// The level in dB at which the sound of a film ends, when it has not faded out by then.
pub fn hear_end(stereo: &[f32], rate: u32) -> Option<f64> {
    let n = stereo.len() / 2;
    let ms = |t: f64| (t * rate as f64 / 1000.0) as usize;
    if n < ms(200.0) {
        return None;
    }
    let rms = |a: usize, b: usize| (stereo[a * 2..b * 2].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / ((b - a) * 2) as f64).sqrt();
    let (before, last) = (rms(n - ms(150.0), n - ms(50.0)), rms(n - ms(30.0), n - ms(3.0)));
    (last > 0.01 && last > 0.6 * before).then(|| 20.0 * last.log10())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;

    /// One second of a 220 Hz tone with a little 3 kHz, shaped by `gain`.
    fn tone(gain: impl Fn(usize) -> f32) -> Vec<f32> {
        (0..RATE as usize)
            .flat_map(|i| {
                let t = i as f32 / RATE as f32;
                let v = gain(i) * (0.4 * (t * 220.0 * std::f32::consts::TAU).sin() + 0.02 * (t * 3000.0 * std::f32::consts::TAU).sin());
                [v, v]
            })
            .collect()
    }

    #[test]
    fn a_cut_in_the_middle_of_a_wave_is_heard() {
        // 24000 samples in, the tone is near its top.
        let at = 24055;
        assert!(tone(|_| 1.0)[at * 2].abs() > 0.3);
        assert_eq!(hear_cut(&tone(|i| if i < at { 1.0 } else { 0.0 }), RATE, at), Heard::Dead { back: None });
        let hole = hear_cut(&tone(|i| if i < at || i > at + 6000 { 1.0 } else { 0.0 }), RATE, at);
        assert!(matches!(hole, Heard::Dead { back: Some(t) } if (t - 0.125).abs() < 0.011), "{hole:?}");
        // A second sound goes on under the cut, so there is no silence, only the click.
        let under: Vec<f32> = tone(|i| if i < at { 1.0 } else { 0.0 }).iter().zip(tone(|_| 0.05)).map(|(a, b)| a + b).collect();
        assert_eq!(hear_cut(&under, RATE, at), Heard::Click);
        assert_eq!(hear_cut(&tone(|i| if i < at { 0.0 } else { 1.0 }), RATE, at), Heard::Click);
    }

    #[test]
    fn fades_and_steady_sound_are_fine() {
        let at = 24055;
        assert_eq!(hear_cut(&tone(|_| 1.0), RATE, at), Heard::Fine);
        // A fade out of 50 ms and one of two frames of film. A fade of 5 ms is as good as none.
        let fade = |ms: f32| move |i: usize| ((at as f32 - i as f32) / (ms * 48.0)).clamp(0.0, 1.0);
        assert_eq!(hear_cut(&tone(fade(50.0)), RATE, at), Heard::Fine);
        assert_eq!(hear_cut(&tone(fade(83.0)), RATE, at), Heard::Fine);
        assert_eq!(hear_cut(&tone(fade(5.0)), RATE, at), Heard::Dead { back: None });
        assert_eq!(hear_cut(&tone(|i| ((i as f32 - at as f32) / 2400.0).clamp(0.0, 1.0)), RATE, at), Heard::Fine);
        // The end of a film: sound that runs into it, and sound that fades or has gone before.
        let level = hear_end(&tone(|_| 1.0), RATE).unwrap();
        assert!((level + 11.0).abs() < 1.0, "{level}");
        assert_eq!(hear_end(&tone(|i| ((48000.0 - i as f32) / 4800.0).clamp(0.0, 1.0)), RATE), None);
        assert_eq!(hear_end(&tone(|i| if i < 40000 { 1.0 } else { 0.0 }), RATE), None);
        // Silence on both sides, and a window too short to judge.
        assert_eq!(hear_cut(&tone(|_| 0.0), RATE, at), Heard::Fine);
        assert_eq!(hear_cut(&tone(|i| if i < 100 { 1.0 } else { 0.0 }), RATE, 100), Heard::Fine);
    }
}
