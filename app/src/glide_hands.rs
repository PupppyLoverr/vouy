//! Glide's hands: keys and buttons that stay down, drawing, throwing, looking
//! around in a game, and reflexes. Whatever is held goes on while the model
//! thinks, and everything is let go the moment a run ends.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::desktop::{call, place};
use crate::glide_eyes::Frame;

/// Nothing stays down longer than this, whatever the model forgets.
const LONGEST: f64 = 45.0;
const LOST: &str = "another window came to the front, so the button was let go";

/// When the last timed hold ends.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether something still has to be held for its full time.
pub fn unfinished() -> bool {
    !held().is_empty() && UNTIL.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t > Instant::now())
}

/// What is held, with the turn it belongs to.
static HELD: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());
static TURN: AtomicU64 = AtomicU64::new(1);

fn held() -> MutexGuard<'static, Vec<(String, u64)>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets go of what is held when the app is gone, however it ended. Windows
/// keeps a key down after the program that pressed it.
#[cfg(windows)]
mod after {
    use std::io::{BufRead, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{ChildStdin, Command, Stdio};
    use std::sync::Mutex;

    static TELL: Mutex<Option<ChildStdin>> = Mutex::new(None);

    pub fn note(what: &str, down: bool) {
        let mut tell = TELL.lock().unwrap_or_else(|e| e.into_inner());
        if tell.is_none() && down && !cfg!(test) {
            let me = std::env::current_exe().ok();
            *tell = me
                .and_then(|me| Command::new(me).arg("let-go").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().ok())
                .and_then(|mut c| c.stdin.take());
        }
        let line = format!("{}{what}\n", if down { '+' } else { '-' });
        if tell.as_mut().is_some_and(|t| t.write_all(line.as_bytes()).is_err()) {
            *tell = None;
        }
    }

    /// The other side. Its input ends with the app.
    pub fn wait() {
        let mut down: Vec<String> = Vec::new();
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Some(what) = line.get(1..) else { continue };
            down.retain(|d| d != what);
            if line.starts_with('+') {
                down.push(what.into());
            }
        }
        for what in down {
            let _ = match super::button(&what) {
                Some(b) => super::call(super::json!({"button": b}), "let_go"),
                None => super::call(super::json!({"combo": what}), "let_go"),
            };
        }
    }
}
#[cfg(windows)]
pub use after::wait as let_go_after;

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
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
    #[cfg(windows)]
    if down { after::note(what, true); }
    let done = match button(what) {
        Some(b) => call(json!({"button": b}), if down { "mouse_down" } else { "mouse_up" }),
        None => call(json!({"combo": what}), if down { "key_down" } else { "key_up" }),
    }
    .map(|_| ());
    #[cfg(windows)]
    if down != done.is_ok() { after::note(what, false); }
    done
}

/// Puts a key or button down. It goes up by itself after `secs`.
pub fn hold(what: &str, secs: Option<f64>) -> Result<(), String> {
    let what = what.trim().to_lowercase();
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    {
        let mut all = held();
        match all.iter_mut().find(|(w, _)| *w == what) {
            // Still down: only the time is new.
            Some(old) => old.1 = turn,
            None => {
                set(&what, true)?;
                all.push((what.clone(), turn));
            }
        }
    }
    let wait = Duration::from_secs_f64(secs.unwrap_or(LONGEST).clamp(0.02, LONGEST));
    if secs.is_some() {
        let end = Instant::now() + wait;
        let mut until = UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        *until = Some(until.map_or(end, |u| u.max(end)));
    }
    #[cfg(windows)]
    let focus = front();
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            let end = Instant::now() + wait;
            while Instant::now() < end {
                std::thread::sleep((end.saturating_duration_since(Instant::now())).min(Duration::from_millis(40)));
                if front() != focus { break; }
                if !held().iter().any(|(w,t)| *w == what && *t == turn) { return; }
            }
        }
        #[cfg(not(windows))]
        std::thread::sleep(wait);
        let mut all = held();
        if let Some(i) = all.iter().position(|(w, t)| *w == what && *t == turn) {
            all.remove(i);
            let _ = set(&what, false);
        }
    });
    Ok(())
}

pub fn release(what: &str) {
    let what = what.trim().to_lowercase();
    let mut all = held();
    if let Some(i) = all.iter().position(|(w, _)| *w == what) {
        all.remove(i);
        let _ = set(&what, false);
    }
}

pub fn release_all() {
    *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let mut all = held();
    for (what, _) in all.drain(..) {
        let _ = set(&what, false);
    }
}

pub fn holding() -> Vec<String> {
    held().iter().map(|(w, _)| w.clone()).collect()
}

/// Looks around: moves the mouse by this much, smoothly.
pub fn turn(dx: f64, dy: f64, stop: &AtomicBool) -> Result<(), String> {
    let far = dx.hypot(dy);
    let steps = (far / 14.0).clamp(1.0, 60.0).round();
    // Whole pixels, with what is left carried on, so the sum is exact.
    let (mut x, mut y) = (0.0, 0.0);
    for i in 1..=steps as usize {
        if stop.load(Ordering::Acquire) { break; }
        let t = i as f64 / steps;
        let ease = t * t * (3.0 - 2.0 * t);
        let (nx, ny) = ((dx * ease).round(), (dy * ease).round());
        call(json!({"dx": nx - x, "dy": ny - y}), "nudge")?;
        (x, y) = (nx, ny);
        sleep(4);
    }
    Ok(())
}

/// The window that gets the keys and clicks. Elsewhere it isn't known.
fn front() -> usize {
    #[cfg(windows)]
    return unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as usize;
    #[cfg(not(windows))]
    0
}

/// Lets go of the button even when a move in between fails.
struct Pressed(usize);

impl Pressed {
    fn at(x: f64, y: f64) -> Result<Self, String> {
        call(json!({"x": x, "y": y}), "move")?;
        sleep(16);
        #[cfg(windows)]
        after::note("mouse", true);
        call(json!({"x": x, "y": y}), "mouse_down")?;
        sleep(24);
        // Pressing brings a window to the front, so this comes after it.
        Ok(Self(front()))
    }

    /// Another window came to the front, and the rest would land in it.
    fn lost(&self) -> bool {
        front() != self.0
    }
}

impl Drop for Pressed {
    fn drop(&mut self) {
        let _ = set("mouse", false);
    }
}

/// One stroke through all the points, as a hand draws it. Points are pixels.
pub fn draw(points: &[(f64, f64)], stop: &AtomicBool, mut seen: impl FnMut(f64, f64)) -> Result<(), String> {
    let Some(first) = points.first() else { return Err("BadRequest".into()) };
    let down = Pressed::at(first.0, first.1)?;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / 7.0).ceil().clamp(1.0, 200.0) as usize;
        for i in 1..=steps {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if down.lost() {
                return Err(LOST.into());
            }
            let t = i as f64 / steps as f64;
            call(json!({"x": a.0 + (b.0 - a.0) * t, "y": a.1 + (b.1 - a.1) * t}), "move")?;
            sleep(3);
        }
        seen(b.0, b.1);
    }
    sleep(16);
    Ok(())
}

/// Grabs at `a` and lets go at `b` while still moving, so it flies.
pub fn throw(a: (f64, f64), b: (f64, f64), stop: &AtomicBool) -> Result<(), String> {
    let down = Pressed::at(a.0, a.1)?;
    sleep(40);
    for i in 1..=12 {
        if stop.load(Ordering::Acquire) { break; }
        if down.lost() { return Err(LOST.into()); }
        // Faster and faster.
        let t = (i as f64 / 12.0).powi(2);
        call(json!({"x": a.0 + (b.0 - a.0) * t, "y": a.1 + (b.1 - a.1) * t}), "move")?;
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
    let end = Instant::now() + Duration::from_secs_f64(w.secs.clamp(0.2, 120.0));
    let (mut hits, mut seen, mut quickest) = (0usize, 0usize, u128::MAX);
    // Where and when it pressed last, so one target is pressed once.
    let mut last: Option<(f64, f64, Instant)> = None;
    let mut looked = false;
    while Instant::now() < end && !stop.load(Ordering::Acquire) {
        let fresh = frame.renew(60);
        if !fresh && !frame.ready() {
            if looked {
                return Err(if cfg!(target_os = "macos") { "the live view of the screen is off. Allow Screen Recording for Vouy" } else { "there is no live view of the screen now" }.into());
            }
            looked = true;
            sleep(400);
            continue;
        }
        if stop.load(Ordering::Acquire) { break; }
        let began = Instant::now();
        let spots = frame.find(w.rgb, 26, w.area);
        let (mx, my) = ((w.area[0] + w.area[2] / 2.0) * frame.w as f64, (w.area[1] + w.area[3] / 2.0) * frame.h as f64);
        // The one it pressed is gone, so the next one there is a new one.
        if fresh && last.is_some_and(|(x, y, _)| !spots.iter().any(|s| (s.x - x).hypot(s.y - y) <= (s.w.max(s.h) as f64 / 2.0).max(6.0))) && w.act == Reflex::Click {
            last = None;
        }
        let spot = match w.act {
            // The nearest to the middle is the one being aimed at.
            Reflex::Aim | Reflex::Hit => spots.iter().take(12).min_by(|a, b| (a.x - mx).hypot(a.y - my).total_cmp(&(b.x - mx).hypot(b.y - my))),
            _ => spots.iter().find(|s| last.is_none_or(|(x, y, at)| (s.x - x).hypot(s.y - y) > (s.w.max(s.h) as f64 / 2.0).max(6.0) || at.elapsed() > Duration::from_millis(450))),
        };
        let Some(s) = spot else { continue };
        if stop.load(Ordering::Acquire) { break; }
        #[cfg(windows)]
        if !crate::windows_eyes::current(frame.number) { continue; }
        seen += 1;
        match w.act {
            Reflex::Click => {
                call(json!({"x": left + s.x, "y": top + s.y, "ms": 6}), "click")?;
                last = Some((s.x, s.y, Instant::now()));
                hits += 1;
                quickest = quickest.min(began.elapsed().as_millis());
            }
            Reflex::Follow => {
                call(json!({"x": left + s.x, "y": top + s.y}), "move")?;
            }
            Reflex::Aim | Reflex::Hit => {
                let (dx, dy) = (s.x - mx, s.y - my);
                let on = dx.abs() < (s.w as f64 / 2.0).max(5.0) && dy.abs() < (s.h as f64 / 2.0).max(5.0);
                if !on || dx.hypot(dy) > 14.0 {
                    call(json!({"dx": (dx * 0.45).round(), "dy": (dy * 0.45).round()}), "nudge")?;
                }
                if on && w.act == Reflex::Hit && last.is_none_or(|(_, _, at)| at.elapsed() > Duration::from_millis(260)) {
                    set("mouse", true)?;
                    sleep(45);
                    set("mouse", false)?;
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
    #[test]
    fn cancelled_turn_sends_no_input() {
        let stop = std::sync::atomic::AtomicBool::new(true);
        assert!(super::turn(90., 120., &stop).is_ok());
    }

    #[test]
    fn buttons_and_keys_are_told_apart() {
        assert_eq!(super::button("right mouse"), Some("right"));
        assert_eq!(super::button("mouse"), Some("left"));
        assert_eq!(super::button("w"), None);
    }
}
