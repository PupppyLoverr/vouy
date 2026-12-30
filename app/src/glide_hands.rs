//! Glide's hands: keys and buttons that stay down, drawing, throwing, looking
//! around in a game, and reflexes. Whatever is held goes on while the model
//! thinks, and everything is let go the moment a run ends.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::desktop::{call, place};
use crate::glide_eyes::Frame;

/// Nothing stays down longer than this, whatever the model forgets.
const LONGEST: f64 = 45.0;

/// Fast lock-free flag so idle ticks and `release_all` on the UI thread cost zero locks/IPC.
static ANY_HELD: AtomicBool = AtomicBool::new(false);

/// When the last timed hold ends.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether any key or button is currently held down.
pub fn is_holding() -> bool {
    ANY_HELD.load(Ordering::Acquire)
}

/// Whether something still has to be held for its full time.
pub fn unfinished() -> bool {
    if !ANY_HELD.load(Ordering::Acquire) {
        return false;
    }
    !held().is_empty() && UNTIL.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t > Instant::now())
}

/// What is held, with the turn it belongs to.
static HELD: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());
static TURN: AtomicU64 = AtomicU64::new(1);

fn held() -> MutexGuard<'static, Vec<(String, u64)>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn clamp_secs(secs: Option<f64>, min: f64, max: f64, fallback: f64) -> Duration {
    let raw = secs.filter(|s| s.is_finite()).unwrap_or(fallback);
    Duration::from_secs_f64(raw.clamp(min, max))
}

/// Sends a low-level input action to the native Zig driver, falling back to the
/// persistent Linux/Windows daemon when the native driver returns `Unsupported`.
fn drive_hand(payload: Value, action: &str) -> Result<Value, String> {
    match call(payload.clone(), action) {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        Err(ref e) if e == "Unsupported" => {
            let out = crate::computer::run(action, &payload);
            if out["ok"] == true {
                Ok(out)
            } else {
                Err(out["error"].as_str().unwrap_or("that did not work").to_string())
            }
        }
        other => other,
    }
}

/// `mouse`, `left`, `right mouse` and so on. `None` is a key.
fn button(what: &str) -> Option<&'static str> {
    match what {
        "mouse" | "left mouse" | "leftmouse" | "mouse left" | "left click" | "click" => Some("left"),
        "right mouse" | "rightmouse" | "mouse right" | "right click" => Some("right"),
        "middle mouse" | "mouse middle" => Some("middle"),
        _ => None,
    }
}

fn set(what: &str, down: bool) -> Result<(), String> {
    match button(what) {
        Some(b) => drive_hand(json!({"button": b}), if down { "mouse_down" } else { "mouse_up" }),
        None => drive_hand(json!({"combo": what}), if down { "key_down" } else { "key_up" }),
    }
    .map(|_| ())
}

/// Puts a key or button down. It goes up by itself after `secs`.
pub fn hold(what: &str, secs: Option<f64>) -> Result<(), String> {
    let what = what.trim().to_lowercase();
    if what.is_empty() {
        return Err("BadRequest".into());
    }
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    let already_down = {
        let mut all = held();
        match all.iter_mut().find(|(w, _)| *w == what) {
            // Still down: only the time is new.
            Some(old) => {
                old.1 = turn;
                true
            }
            None => false,
        }
    };
    if !already_down {
        set(&what, true)?;
        let mut all = held();
        if let Some(old) = all.iter_mut().find(|(w, _)| *w == what) {
            old.1 = turn;
        } else {
            all.push((what.clone(), turn));
        }
        ANY_HELD.store(true, Ordering::Release);
    }
    let wait = clamp_secs(secs, 0.02, LONGEST, LONGEST);
    if secs.is_some() {
        let end = Instant::now() + wait;
        let mut until = UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        *until = Some(until.map_or(end, |u| u.max(end)));
    }
    std::thread::spawn(move || {
        let end = Instant::now() + wait;
        // Wake early if released before timeout so threads do not linger for 45s.
        while Instant::now() < end {
            if !ANY_HELD.load(Ordering::Acquire) {
                return;
            }
            let left = end.saturating_duration_since(Instant::now());
            std::thread::sleep(left.min(Duration::from_millis(40)));
        }
        let should_release = {
            let mut all = held();
            if let Some(i) = all.iter().position(|(w, t)| *w == what && *t == turn) {
                all.remove(i);
                ANY_HELD.store(!all.is_empty(), Ordering::Release);
                true
            } else {
                false
            }
        };
        if should_release {
            let _ = set(&what, false);
        }
    });
    Ok(())
}

pub fn release(what: &str) {
    if !ANY_HELD.load(Ordering::Acquire) {
        return;
    }
    let what = what.trim().to_lowercase();
    let removed = {
        let mut all = held();
        if let Some(i) = all.iter().position(|(w, _)| *w == what) {
            all.remove(i);
            ANY_HELD.store(!all.is_empty(), Ordering::Release);
            true
        } else {
            false
        }
    };
    if removed {
        let _ = set(&what, false);
    }
}

pub fn release_all() {
    if !ANY_HELD.swap(false, Ordering::AcqRel) {
        return;
    }
    *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let to_release: Vec<String> = {
        let mut all = held();
        all.drain(..).map(|(w, _)| w).collect()
    };
    // Perform IPC outside the HELD mutex so the UI thread never deadlocks or stalls behind a lock.
    for what in to_release {
        let _ = set(&what, false);
    }
}

pub fn holding() -> Vec<String> {
    if !ANY_HELD.load(Ordering::Acquire) {
        return Vec::new();
    }
    held().iter().map(|(w, _)| w.clone()).collect()
}

/// Looks around: moves the mouse by this much, smoothly.
pub fn turn(dx: f64, dy: f64) -> Result<(), String> {
    if !dx.is_finite() || !dy.is_finite() {
        return Err("BadRequest".into());
    }
    let (dx, dy) = (dx.clamp(-4000.0, 4000.0), dy.clamp(-2000.0, 2000.0));
    let far = dx.hypot(dy);
    if far < 0.5 {
        return Ok(());
    }
    let steps = (far / 14.0).clamp(1.0, 60.0).round();
    // Whole pixels, with what is left carried on, so the sum is exact.
    let (mut x, mut y) = (0.0, 0.0);
    for i in 1..=steps as usize {
        let t = i as f64 / steps;
        let ease = t * t * (3.0 - 2.0 * t);
        let (nx, ny) = ((dx * ease).round(), (dy * ease).round());
        if (nx - x).abs() >= 1.0 || (ny - y).abs() >= 1.0 {
            drive_hand(json!({"dx": nx - x, "dy": ny - y}), "nudge")?;
            (x, y) = (nx, ny);
        }
        sleep(4);
    }
    Ok(())
}

/// Lets go of the button even when a move in between fails.
struct Pressed;

impl Pressed {
    fn at(x: f64, y: f64) -> Result<Self, String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("BadRequest".into());
        }
        drive_hand(json!({"x": x, "y": y}), "move")?;
        sleep(16);
        drive_hand(json!({"x": x, "y": y, "button": "left"}), "mouse_down")?;
        sleep(24);
        Ok(Self)
    }
}

impl Drop for Pressed {
    fn drop(&mut self) {
        let _ = drive_hand(json!({"button": "left"}), "mouse_up");
    }
}

/// One stroke through all the points, as a hand draws it. Points are pixels.
pub fn draw(points: &[(f64, f64)], stop: &AtomicBool, mut seen: impl FnMut(f64, f64)) -> Result<(), String> {
    let Some(&first) = points.first() else { return Err("BadRequest".into()) };
    if points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return Err("BadRequest".into());
    }
    let _down = Pressed::at(first.0, first.1)?;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / 7.0).ceil().clamp(1.0, 200.0) as usize;
        for i in 1..=steps {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            let t = i as f64 / steps as f64;
            drive_hand(json!({"x": a.0 + (b.0 - a.0) * t, "y": a.1 + (b.1 - a.1) * t}), "move")?;
            sleep(3);
        }
        seen(b.0, b.1);
    }
    sleep(16);
    Ok(())
}

/// Grabs at `a` and lets go at `b` while still moving, so it flies.
pub fn throw(a: (f64, f64), b: (f64, f64)) -> Result<(), String> {
    if !a.0.is_finite() || !a.1.is_finite() || !b.0.is_finite() || !b.1.is_finite() {
        return Err("BadRequest".into());
    }
    let _down = Pressed::at(a.0, a.1)?;
    sleep(40);
    for i in 1..=12 {
        // Faster and faster.
        let t = (i as f64 / 12.0).powi(2);
        drive_hand(json!({"x": a.0 + (b.0 - a.0) * t, "y": a.1 + (b.1 - a.1) * t}), "move")?;
        sleep(8);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reflex {
    /// Click it where it is.
    Click,
    /// Keep the mouse on it.
    Follow,
    /// Turn the camera until it is in the middle.
    Aim,
    /// The same, and press when it is.
    Hit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub rgb: [u8; 3],
    pub act: Reflex,
    pub secs: f64,
    /// x, y, w, h from 0 to 1.
    pub area: [f64; 4],
}

/// Sees and acts on every new frame until the time is up. No model is asked.
pub fn watch(w: &Watch, stop: &AtomicBool) -> Result<String, String> {
    let (left, top) = place(0.0, 0.0);
    let mut frame = Frame::default();
    let end = Instant::now() + clamp_secs(Some(w.secs), 0.2, 120.0, 10.0);
    let (mut hits, mut seen, mut quickest) = (0usize, 0usize, u128::MAX);
    // Where and when it pressed last, so one target is pressed once.
    let mut last: Option<(f64, f64, Instant)> = None;
    let mut looked = false;
    while Instant::now() < end && !stop.load(Ordering::Acquire) {
        let fresh = frame.renew(60);
        if !fresh && !frame.ready() {
            if looked {
                return Err(if cfg!(target_os = "macos") {
                    "the live view of the screen is off. Allow Screen Recording for Vouy".into()
                } else {
                    "the live view of the screen is unavailable. Check screenshot permissions or tools".into()
                });
            }
            looked = true;
            for _ in 0..8 {
                if stop.load(Ordering::Acquire) || Instant::now() >= end {
                    break;
                }
                sleep(50);
            }
            continue;
        }
        #[cfg(not(target_os = "macos"))]
        if !fresh {
            // Inside the capture throttle window on Linux/Windows: sleep instead of busy-spinning on the identical frame.
            sleep(30);
            continue;
        }
        if frame.w == 0 || frame.h == 0 {
            sleep(30);
            continue;
        }
        let began = Instant::now();
        let spots = frame.find(w.rgb, 26, w.area);
        let (mx, my) = ((w.area[0] + w.area[2] / 2.0) * frame.w as f64, (w.area[1] + w.area[3] / 2.0) * frame.h as f64);
        let spot = match w.act {
            // The nearest to the middle is the one being aimed at.
            Reflex::Aim | Reflex::Hit => spots.iter().take(12).min_by(|a, b| (a.x - mx).hypot(a.y - my).total_cmp(&(b.x - mx).hypot(b.y - my))),
            _ => spots.iter().find(|s| last.is_none_or(|(x, y, at)| (s.x - x).hypot(s.y - y) > (s.w.max(s.h) as f64 / 2.0).max(6.0) || at.elapsed() > Duration::from_millis(450))),
        };
        let Some(s) = spot else { continue };
        seen += 1;
        match w.act {
            Reflex::Click => {
                drive_hand(json!({"x": left + s.x, "y": top + s.y, "ms": 6}), "click")?;
                last = Some((s.x, s.y, Instant::now()));
                hits += 1;
                quickest = quickest.min(began.elapsed().as_millis());
            }
            Reflex::Follow => {
                drive_hand(json!({"x": left + s.x, "y": top + s.y}), "move")?;
            }
            Reflex::Aim | Reflex::Hit => {
                let (dx, dy) = (s.x - mx, s.y - my);
                let on = dx.abs() < (s.w as f64 / 2.0).max(5.0) && dy.abs() < (s.h as f64 / 2.0).max(5.0);
                if !on || dx.hypot(dy) > 14.0 {
                    drive_hand(json!({"dx": (dx * 0.45).round(), "dy": (dy * 0.45).round()}), "nudge")?;
                }
                if on && w.act == Reflex::Hit && last.is_none_or(|(_, _, at)| at.elapsed() > Duration::from_millis(260)) {
                    drive_hand(json!({"button": "left"}), "mouse_down")?;
                    sleep(45);
                    drive_hand(json!({"button": "left"}), "mouse_up")?;
                    last = Some((s.x, s.y, Instant::now()));
                    hits += 1;
                    quickest = quickest.min(began.elapsed().as_millis());
                } else if on && w.act == Reflex::Aim {
                    return Ok("it is in the middle now".into());
                }
            }
        }
    }
    Ok(match (seen, hits) {
        (0, _) => "that color was not on the screen".into(),
        (_, 0) => "it was there, and the mouse stayed with it".into(),
        _ => format!("pressed {hits} times, each within {quickest} ms or a little more"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_and_keys_are_told_apart() {
        assert_eq!(button("right mouse"), Some("right"));
        assert_eq!(button("mouse"), Some("left"));
        assert_eq!(button("w"), None);
    }

    #[test]
    fn nan_and_bad_inputs_never_panic() {
        assert_eq!(clamp_secs(Some(f64::NAN), 0.02, LONGEST, LONGEST), Duration::from_secs_f64(LONGEST));
        assert_eq!(clamp_secs(Some(f64::INFINITY), 0.02, LONGEST, LONGEST), Duration::from_secs_f64(LONGEST));
        assert_eq!(clamp_secs(Some(-5.0), 0.02, LONGEST, LONGEST), Duration::from_secs_f64(0.02));
        assert!(hold("   ", Some(1.0)).is_err());
        assert!(turn(f64::NAN, 0.0).is_err());
        assert!(turn(0.0, f64::INFINITY).is_err());
        assert!(throw((f64::NAN, 0.0), (10.0, 10.0)).is_err());
        let stop = AtomicBool::new(false);
        assert!(draw(&[(f64::NAN, 1.0)], &stop, |_, _| {}).is_err());
    }

    #[test]
    fn idle_release_and_holding_are_fast_noops() {
        release_all();
        assert!(!is_holding());
        assert!(!unfinished());
        assert!(holding().is_empty());
    }
}
