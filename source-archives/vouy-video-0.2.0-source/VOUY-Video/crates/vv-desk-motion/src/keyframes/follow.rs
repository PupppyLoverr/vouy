//! A setting that follows the sound under its clip: how loud it is becomes ordinary keyframes.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use gpui::App;
use vv_core::registry::{ParamDef, ParamKind};
use vv_core::{Command, Id, Key, Value};
use vv_engine::JobState;
use vv_tools::follow::{self, Band, Follow};

use super::keys::{def_of, keys_of, name_of, value_at};
use super::work::work;
use crate::prefs;
use crate::state::app;
use crate::ui::{Tone, toast};

/// What the settings that follow are remembered under.
const NOTE: &str = "keys.follows";

/// The keyframes that a setting had before it followed, by the print of those that took their place.
#[derive(Default)]
struct Before(Vec<(u64, Vec<Key>)>);

impl gpui::Global for Before {}

/// The edits that end following: the keyframes from before come back, or a still value stands there.
fn stop(clip: Id, path: String, still: Value, before: Option<Vec<Key>>) -> Vec<Command> {
    let mut out = vec![Command::SetParam { clip, path: path.clone(), value: still }];
    out.extend(before.into_iter().flatten().map(|k| Command::SetKey { clip, path: path.clone(), frame: k.t, value: k.v, ease: Some(k.ease) }));
    out
}

/// The keyframes of a setting as one number. When somebody changes one of them, the setting does not follow any more.
fn print(path: &str, list: &[Key]) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    for k in list {
        k.t.hash(&mut h);
        k.v.list().iter().for_each(|v| v.to_bits().hash(&mut h));
    }
    h.finish()
}

pub fn follows(clip: Id, path: &str, cx: &App) -> bool {
    let w = work(cx);
    let Some(list) = w.find(clip).map(|c| keys_of(c, path)).filter(|l| !l.is_empty()) else { return false };
    prefs::get(cx).note::<Vec<u64>>(NOTE).is_some_and(|all| all.contains(&print(path, list)))
}

/// Why a setting cannot follow the sound.
pub fn why_not(def: &ParamDef) -> Option<&'static str> {
    (!matches!(def.kind, ParamKind::Number { .. } | ParamKind::Point { .. })).then_some("Only a number can follow the sound")
}

/// What a setting is when it is quiet and when it is loudest, seen from what it is now.
pub fn ends(def: &ParamDef, now: &Value) -> (Value, Value) {
    match &def.kind {
        ParamKind::Point { min, max, .. } => {
            let p = now.point();
            let loud = if def.key == "scale" { p.map(|v| v * 1.15) } else { [p[0], p[1] - (max - min).min(400.) * 0.1] };
            (now.clone(), loud.map(|v| v.clamp(*min, *max)).into())
        }
        ParamKind::Number { min, max, .. } => {
            let (v, by) = (now.num(), (max - min).min(100.) * 0.3);
            // A setting that is at its top already, such as a full opacity, goes down when it is quiet.
            if v + by > *max { (Value::Num((v - 2. * by).max(*min)), now.clone()) } else { (now.clone(), Value::Num(v + by)) }
        }
        _ => (now.clone(), now.clone()),
    }
}

/// The keyframes of a clip as those of a layer in it, which begins `by` frames later.
fn moved(list: Vec<Command>, layer: Id, own: &str, by: i64, long: i64) -> Vec<Command> {
    list.into_iter()
        .filter_map(|c| match c {
            Command::SetKey { frame, value, ease, .. } if (0..=long).contains(&(frame - by)) => Some(Command::SetKey { clip: layer, path: own.into(), frame: frame - by, value, ease }),
            Command::ClearKeys { .. } => Some(Command::ClearKeys { clip: layer, path: own.into() }),
            Command::SetParam { value, .. } => Some(Command::SetParam { clip: layer, path: own.into(), value }),
            _ => None,
        })
        .collect()
}

/// The keyframes a list of commands leaves behind.
fn left(list: &[Command]) -> Vec<Key> {
    let mut out: Vec<Key> = list
        .iter()
        .filter_map(|c| if let Command::SetKey { frame, value, ease, .. } = c { Some(Key { t: *frame, v: value.clone(), ease: ease.unwrap_or_default() }) } else { None })
        .collect();
    out.sort_by_key(|k| k.t);
    out
}

/// Turns following on or off. It listens on another thread and says so in the bottom line while it does.
pub fn set(clip: Id, path: String, on: bool, cx: &mut App) {
    let w = work(cx);
    let Some(c) = w.find(clip) else { return };
    let Some(def) = def_of(c, &path) else { return };
    let state = app(cx);
    let s = state.read(cx);
    let now = value_at(c, &path, (s.playhead() - c.start) as f64, w.seq.settings.rate.fps());
    if !on {
        let print = print(&path, keys_of(c, &path));
        let first = keys_of(c, &path).iter().map(|k| &k.v).min_by(|a, b| a.list().iter().sum::<f64>().total_cmp(&b.list().iter().sum::<f64>())).cloned().unwrap_or(now);
        prefs::set(cx, |p| {
            let mut all: Vec<u64> = p.note(NOTE).unwrap_or_default();
            all.retain(|x| *x != print);
            p.remember(NOTE, all);
        });
        let kept = &mut cx.default_global::<Before>().0;
        let before = kept.iter().position(|b| b.0 == print).map(|i| kept.remove(i).1);
        let list = stop(clip, path, first, before);
        return state.update(cx, |s, cx| _ = s.edit_all("Stop following the sound", list, cx));
    }
    let (session, project) = (s.session.clone(), s.project.clone());
    // A layer hears what its title hears.
    let Some(outer) = w.outer(clip).cloned() else { return };
    let (quiet, loud) = ends(def, &now);
    let f = Follow { clip: outer.id, path: path.clone(), quiet, loud, band: Band::All, track: None, release: 0.25 };
    let (by, long) = (c.start - outer.start, c.duration);
    let had = keys_of(c, &path).to_vec();
    let name = name_of(c, &path);
    let made: Arc<Mutex<Vec<Command>>> = Arc::default();
    let (out, tools) = (made.clone(), session.clone());
    let job = session.run_job(&format!("{name} follows the sound"), "follow", move |_| {
        let list = follow::commands(tools.toolbox(), &project, &f)?;
        *out.lock().map_err(|_| "The work ended unexpectedly.")? = list;
        Ok(Default::default())
    });
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { session.wait_job(job, &|_| true) }).await;
        cx.update(|cx| match done {
            Some(j) if j.state == JobState::Done => {
                let list = moved(made.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default(), clip, &path, by, long);
                let print = print(&path, &left(&list));
                if app(cx).update(cx, |s, cx| s.edit_all("Follow the sound", list, cx)).is_some() {
                    if !had.is_empty() {
                        cx.default_global::<Before>().0.push((print, had));
                    }
                    prefs::set(cx, |p| {
                        let mut all: Vec<u64> = p.note(NOTE).unwrap_or_default();
                        all.push(print);
                        let old = all.len().saturating_sub(200);
                        all.drain(..old);
                        p.remember(NOTE, all);
                    });
                }
            }
            Some(j) if j.state == JobState::Failed => toast(Tone::Info, j.error.unwrap_or_else(|| "The sound cannot be heard here.".into()), cx),
            _ => {}
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::registry::TRANSFORM;

    #[test]
    fn the_setting_follows_until_a_keyframe_is_changed() {
        let k = |t, v: f64| Key { t, v: v.into(), ease: Default::default() };
        let list = [k(0, 1.), k(5, 3.)];
        assert_eq!(print("a", &list), print("a", &list.clone()));
        assert_ne!(print("a", &list), print("a", &[k(0, 1.), k(5, 3.5)]));
        assert_ne!(print("a", &list), print("a", &[k(0, 1.), k(6, 3.)]));
        assert_ne!(print("a", &list), print("b", &list));
    }

    #[test]
    fn the_keyframes_from_before_come_back() {
        let list = stop(3, "a".into(), 1.0.into(), Some(vec![Key { t: 4, v: 2.0.into(), ease: Default::default() }]));
        assert!(matches!(&list[..], [Command::SetParam { .. }, Command::SetKey { clip: 3, frame: 4, .. }]));
        assert_eq!(stop(3, "a".into(), 1.0.into(), None).len(), 1);
    }

    #[test]
    fn loud_moments_stand_out_from_what_is_set() {
        let of = |key: &str, v: Value| ends(TRANSFORM.param(key).unwrap(), &v);
        assert_eq!(of("scale", [100., 100.].into()).0, Value::from([100., 100.]));
        assert!(of("scale", [100., 100.].into()).1.point()[0] > 110.);
        let (quiet, loud) = of("opacity", 100.0.into());
        assert_eq!((quiet.num(), loud.num()), (40., 100.), "a full opacity can only go down");
    }

    #[test]
    fn a_layer_takes_the_sound_of_its_own_time() {
        let key = |frame| Command::SetKey { clip: 1, path: "x".into(), frame, value: 1.0.into(), ease: None };
        let list = moved(vec![Command::ClearKeys { clip: 1, path: "x".into() }, key(5), key(10), key(40)], 7, "y", 10, 20);
        assert_eq!(list.len(), 2);
        assert!(matches!(&list[1], Command::SetKey { clip: 7, path, frame: 0, .. } if path == "y"));
    }
}
