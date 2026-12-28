//! The sound under a playhead that is moved by hand while the film stands.
//!
//! One thread keeps the film mixed around the playhead. Every move asks for the place it went to, and the sound output
//! plays a short piece from there once, turned round when the hand goes backwards. While the hand goes on, pieces follow
//! each other and melt together where their waves fit best. A piece always begins at the newest place.

use crate::cache::Sound;
use crate::playback::Shared;
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_audio::{Mixer, SoundSource};
use vv_core::{MediaItem, Project};

/// Seconds that a piece is heard at full level, at least and at most. The next one begins no sooner than after the first.
const FULL: [f64; 2] = [0.05, 0.12];
/// How it comes out of silence. This lies before the place, so that a beat on the place keeps its attack.
const RISE: f64 = 0.004;
/// How it dies away when nothing follows.
const FALL: f64 = 0.05;
/// How long two pieces overlap, and how far the second may slide so that the waves fit.
const JOIN: f64 = 0.012;
const SLIDE: f64 = 0.008;
/// How fast everything stops when the film starts to play.
const HUSH: f64 = 0.005;
/// Moves further apart than this are single steps.
const DRAG: f64 = 0.2;

/// Seconds in a part of the mixed film, how many of them a piece can touch, and the bytes that are kept: a minute at 48 kHz.
const PART: f64 = 0.08;
const TOUCHED: usize = 6;
const KEPT: usize = 24 << 20;
/// Seconds that are mixed on both sides of a hand that rests, and at most in one go behind a hand that goes back.
const AHEAD: f64 = 1.0;
const REACH: f64 = 4.0;
/// The mixer and the mixed film are given back after this.
const REST: Duration = Duration::from_secs(5);
/// How long mixing stands still when the film starts to play.
const HOLD: Duration = Duration::from_secs(1);
/// How long mixing ahead waits for the picture at most, and how often it looks.
const PATIENCE: f64 = 2.0;
const LOOK: Duration = Duration::from_millis(15);

/// A place that a hand moved the playhead to.
#[derive(Clone, Copy)]
struct Move {
    frame: i64,
    back: bool,
    /// Seconds between the moves of a drag, and the frames that each of them goes. 0 for a single step.
    pace: f64,
    stride: f64,
}

/// Lengths in frames of the sound output.
#[derive(Clone, Copy)]
struct Sizes {
    least: usize,
    rise: usize,
    fall: usize,
    join: usize,
    slide: usize,
    hush: usize,
}

impl Sizes {
    fn new(rate: u32) -> Self {
        let n = |s: f64| ((s * rate as f64) as usize).max(1);
        Sizes { least: n(FULL[0]), rise: n(RISE), fall: n(FALL), join: n(JOIN), slide: n(SLIDE), hush: n(HUSH) }
    }

    /// Frames of a piece before its place.
    fn before(&self) -> usize {
        self.join + self.slide
    }
}

type Part = Arc<Vec<[f32; 2]>>;

/// What is mixed of a film.
struct Film {
    project: Arc<Project>,
    rate: f64,
    /// Samples in a picture and in a part.
    frame: f64,
    size: i64,
    /// The part that the film ends in.
    end: i64,
    parts: HashMap<i64, Part>,
}

impl Film {
    fn new(project: Arc<Project>) -> Self {
        let s = project.active();
        let rate = s.settings.sample_rate as f64;
        let frame = rate / s.settings.rate.fps();
        let size = ((rate * PART) as usize).next_multiple_of(512) as i64;
        let end = (s.duration() as f64 * frame) as i64 / size;
        Film { rate, frame, size, end, parts: HashMap::new(), project }
    }

    /// There is nothing to mix before the start.
    fn has(&self, part: i64) -> bool {
        part < 0 || self.parts.contains_key(&part)
    }

    /// Where the piece for a move lies.
    fn cut(&self, m: Move, size: Sizes, rate: u32) -> Cut {
        let step = self.rate / rate as f64;
        // The whole picture is heard, and in a slow drag enough to reach the next move.
        let full = (FULL[0].max(self.frame / self.rate).max(m.pace * 1.3).min(FULL[1]) * rate as f64) as usize;
        let len = size.before() + size.slide + full + size.fall;
        let place = m.frame as f64 * self.frame;
        // Turned round, the picture begins at its end and goes on into what came before it.
        let (place, step) = if m.back { (place + self.frame - step, -step) } else { (place, step) };
        let start = place - size.before() as f64 * step;
        let end = start + len as f64 * step;
        let part = |x: f64| (x.floor() as i64).div_euclid(self.size);
        Cut { start, step, full, first: part(start.min(end) - 1.0), last: part(start.max(end) + 2.0) }
    }

    fn voice(&self, c: &Cut) -> Option<Voice> {
        let mut parts: [Option<Part>; TOUCHED] = Default::default();
        for (i, p) in (c.first..=c.last).zip(&mut parts) {
            if !self.has(i) {
                return None;
            }
            *p = self.parts.get(&i).cloned();
        }
        Some(Voice { parts, first: c.first * self.size, size: self.size, start: c.start, step: c.step, at: 0, age: 0, rise: 0, lasts: c.full, fall: 0 })
    }
}

/// A piece of a film: the sample it starts at, the way it goes, and the parts it touches.
struct Cut {
    start: f64,
    step: f64,
    full: usize,
    first: i64,
    last: i64,
}

/// A piece while it is heard.
struct Voice {
    parts: [Option<Part>; TOUCHED],
    /// The sample that the first part starts at, and samples in a part.
    first: i64,
    size: i64,
    start: f64,
    step: f64,
    at: usize,
    age: usize,
    rise: usize,
    /// The age at which it starts to die away.
    lasts: usize,
    fall: usize,
}

/// From 0 to 1 without a corner at either end.
fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

impl Voice {
    /// The sound at a frame of the piece, before it is softened.
    fn read(&self, at: usize) -> [f32; 2] {
        let p = self.start + at as f64 * self.step - self.first as f64;
        let (i, t) = (p.floor() as i64, p.fract() as f32);
        let get = |i: i64| self.parts.get((i / self.size) as usize).and_then(|p| p.as_ref()?.get((i % self.size) as usize)).copied().unwrap_or_default();
        if t == 0.0 { get(i) } else { crate::playback::between([get(i - 1), get(i), get(i + 1), get(i + 2)], t) }
    }

    fn over(&self) -> bool {
        self.age >= self.lasts + self.fall
    }

    fn next(&mut self) -> [f32; 2] {
        let level = if self.age < self.rise {
            smooth((self.age + 1) as f32 / (self.rise + 1) as f32)
        } else if self.age < self.lasts {
            1.0
        } else if !self.over() {
            smooth((self.lasts + self.fall - self.age) as f32 / (self.fall + 1) as f32)
        } else {
            return [0.0; 2];
        };
        let x = self.read(self.at);
        self.at += 1;
        self.age += 1;
        x.map(|x| x * level)
    }
}

/// The piece that goes while the next one comes.
struct Leaving {
    voice: Voice,
    at: usize,
    /// How alike the two are, from 0 to 1.
    fit: f32,
}

/// Stops the mixing of pieces wherever it is, so that a film that starts to play has the computer to itself.
#[derive(Default)]
struct Gate {
    shut: Mutex<Option<Instant>>,
    opens: Condvar,
}

impl Gate {
    fn shut(&self, long: Duration) {
        *self.shut.lock() = Some(Instant::now() + long);
    }

    fn open(&self) {
        if self.shut.lock().take().is_some() {
            self.opens.notify_all();
        }
    }

    fn pass(&self) {
        let mut shut = self.shut.lock();
        while let Some(until) = *shut {
            if self.opens.wait_until(&mut shut, until).timed_out() {
                *shut = None;
            }
        }
    }
}

/// The sound of the clips for the mixer of the pieces.
struct Gated(Sound, Arc<Gate>);

impl SoundSource for Gated {
    fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]) {
        self.1.pass();
        self.0.read(media, start, rate, out);
    }
}

/// What a hand asks for, what is mixed and what is heard.
#[derive(Default)]
pub(crate) struct Pieces {
    /// Frames a second of the sound output, once it is known.
    rate: Option<u32>,
    /// There is no sound output.
    deaf: bool,
    closing: bool,
    film: Option<Film>,
    /// The newest move, and whether it is still to be heard.
    hand: Option<Move>,
    fresh: bool,
    moved: Option<Instant>,
    now: Option<Voice>,
    old: Option<Leaving>,
    /// Frames until everything is silent.
    hush: Option<usize>,
    gate: Arc<Gate>,
    /// Room to compare two pieces in.
    waves: [Vec<f32>; 2],
}

impl Pieces {
    /// Tells the rate of the sound output, or that there is none.
    pub fn meet(&mut self, rate: Option<u32>) {
        self.rate = rate;
        self.deaf = rate.is_none();
        let size = Sizes::new(rate.unwrap_or(1));
        self.waves = [Vec::with_capacity(size.join), Vec::with_capacity(size.join + size.slide * 2 + 1)];
    }

    pub fn close(&mut self) {
        self.closing = true;
        self.gate.open();
    }

    /// Notes a move by hand. Says whether somebody has to work on it.
    pub fn ask(&mut self, project: &Arc<Project>, from: i64, to: i64) -> bool {
        if self.deaf {
            return false;
        }
        if self.film.as_ref().is_some_and(|f| !Arc::ptr_eq(&f.project, project)) {
            self.film = None;
        }
        let now = Instant::now();
        let since = self.moved.replace(now).map(|t| (now - t).as_secs_f64()).filter(|s| *s < DRAG);
        let far = (to - from).abs() as f64;
        let (pace, stride) = match (since, &self.hand) {
            (Some(s), Some(h)) if h.pace > 0.0 => (h.pace * 0.6 + s * 0.4, h.stride * 0.6 + far * 0.4),
            (Some(s), _) => (s, far),
            (None, _) => (0.0, 0.0),
        };
        self.hand = Some(Move { frame: to, back: to < from, pace, stride });
        self.fresh = true;
        self.gate.open();
        true
    }

    /// Makes room for a film that starts to play.
    pub fn give_way(&mut self) {
        self.hush();
        self.gate.shut(HOLD);
    }

    /// Ends all sound of a moving hand, because the film plays or the playhead went elsewhere.
    pub fn hush(&mut self) {
        self.hand = None;
        self.fresh = false;
        self.moved = None;
        if let (Some(rate), true, None) = (self.rate, self.now.is_some(), self.hush) {
            self.hush = Some(Sizes::new(rate).hush);
        }
    }

    /// Whether the newest move waits to be heard and can be.
    pub fn ready(&self) -> bool {
        self.fresh && self.voice().is_some()
    }

    fn voice(&self) -> Option<Voice> {
        let (film, m, rate) = (self.film.as_ref()?, self.hand?, self.rate?);
        film.voice(&film.cut(m, Sizes::new(rate), rate))
    }

    /// Writes the next frames for the sound output. Fewer, or none, when it is silent from there on.
    pub fn fill(&mut self, out: &mut Vec<[f32; 2]>, frames: usize) {
        out.clear();
        let Some(rate) = self.rate.filter(|_| self.fresh || self.now.is_some()) else { return };
        let size = Sizes::new(rate);
        let mut tried = false;
        while out.len() < frames {
            if self.fresh && !tried && self.hush.is_none() && self.now.as_ref().is_none_or(|v| v.age >= size.least) {
                tried = true;
                if let Some(v) = self.voice() {
                    self.fresh = false;
                    self.begin(v, size, rate);
                }
            }
            let Some(now) = &mut self.now else { return };
            let mut x = now.next();
            let over = now.over();
            if let Some(o) = &mut self.old {
                o.at += 1;
                let w = smooth(o.at as f32 / (size.join + 1) as f32);
                // Sounds that are alike add up as levels, others as powers. Either way the level stays.
                let k = 1.0 / (w * w + (1.0 - w) * (1.0 - w) + 2.0 * o.fit * w * (1.0 - w)).sqrt();
                let y = o.voice.next();
                x = [0, 1].map(|c| (x[c] * w + y[c] * (1.0 - w)) * k);
                if o.at >= size.join {
                    self.old = None;
                }
            }
            if let Some(left) = &mut self.hush {
                *left -= 1;
                let w = smooth(*left as f32 / size.hush as f32);
                x = x.map(|x| x * w);
            }
            out.push(x);
            if over || self.hush == Some(0) {
                (self.now, self.old, self.hush) = (None, None, None);
            }
        }
    }

    fn begin(&mut self, mut v: Voice, size: Sizes, rate: u32) {
        v.fall = size.fall;
        let Some(old) = self.now.take() else {
            v.at = size.before() - size.rise;
            v.rise = size.rise;
            v.lasts += size.rise;
            self.now = Some(v);
            return;
        };
        let mono = |v: &Voice, at: usize| v.read(at).iter().sum::<f32>();
        self.waves.iter_mut().for_each(Vec::clear);
        self.waves[0].extend((0..size.join).map(|i| mono(&old, old.at + i)));
        self.waves[1].extend((0..=size.join + size.slide * 2).map(|i| mono(&v, i)));
        let (slide, fit) = fit(&self.waves[0], &self.waves[1], rate);
        v.at = slide;
        v.lasts += size.join;
        self.now = Some(v);
        self.old = Some(Leaving { voice: old, at: 0, fit });
    }

    /// The part of the film to mix next, and the move it is for. `reach` is how many parts a hand that goes back passes
    /// while the mixer starts anew.
    fn wants(&self, reach: impl Fn(f64) -> i64) -> Option<i64> {
        let (film, m, rate) = (self.film.as_ref()?, self.hand?, self.rate?);
        let c = film.cut(m, Sizes::new(rate), rate);
        if let Some(lack) = (c.first..=c.last).find(|i| !film.has(*i)) {
            if !m.back || m.pace == 0.0 {
                return Some(lack);
            }
            // The mixer only goes forwards. It begins where the hand will be, and comes to meet it.
            let speed = m.stride * film.frame / m.pace / film.size as f64;
            let low = lack - reach(speed);
            return Some((low..lack).rev().take_while(|i| !film.has(*i)).last().unwrap_or(lack));
        }
        let far = (AHEAD * film.rate) as i64 / film.size;
        let right = (c.last + 1..=(c.last + far).min(film.end)).find(|i| !film.has(*i));
        let left = (c.first - far..c.first).find(|i| !film.has(*i));
        if m.back { left.or(right) } else { right.or(left) }
    }

    /// The place whose picture goes before the next part, because no hand is waiting for that part.
    fn yields(&self) -> Option<i64> {
        let (m, since) = (self.hand?, self.moved?.elapsed().as_secs_f64());
        let dragged = m.pace > 0.0 && since < DRAG;
        (!dragged && since < PATIENCE && (!self.fresh || self.ready())).then_some(m.frame)
    }

    /// Takes a mixed part, and lets go of the one that is furthest away when there are many.
    fn bring(&mut self, project: &Arc<Project>, part: i64, sound: Part) -> Option<Part> {
        let film = self.film.as_mut().filter(|f| Arc::ptr_eq(&f.project, project))?;
        film.parts.insert(part, sound);
        let far = if film.parts.len() * film.size as usize * size_of::<[f32; 2]>() > KEPT { film.parts.keys().copied().max_by_key(|i| (i - part).abs()) } else { None };
        film.parts.remove(&far?)
    }
}

/// Where `new` goes on best from `old`, and how alike the two are there.
fn fit(old: &[f32], new: &[f32], rate: u32) -> (usize, f32) {
    let alike = |at: usize, step: usize| {
        let (mut both, mut a, mut b) = (0.0f32, 1e-6f32, 1e-6f32);
        for (x, y) in old.iter().step_by(step).zip(new[at..].iter().step_by(step)) {
            both += x * y;
            a += x * x;
            b += y * y;
        }
        both / (a * b).sqrt()
    };
    let slide = (new.len() - old.len()) / 2;
    let better = |a: (usize, f32), b: (usize, f32)| if b.1 > a.1 + 1e-4 { b } else { a };
    let coarse = (rate as usize / 12000).max(1);
    let (at, _) = (0..=slide * 2).step_by(coarse).map(|i| (i, alike(i, coarse))).fold((slide, alike(slide, coarse)), better);
    let near = at.saturating_sub(coarse)..=(at + coarse).min(slide * 2);
    let (at, fit) = near.map(|i| (i, alike(i, 1))).fold((at, alike(at, 1)), better);
    (at, fit.clamp(0.0, 1.0))
}

/// The mixer, and what it costs to use it.
struct Desk {
    mixer: Mixer,
    /// The part it would go on with, and the film it is for.
    next: Option<i64>,
    project: Arc<Project>,
    /// Seconds to start somewhere else, and to mix one part more.
    start: f64,
    each: f64,
}

impl Desk {
    fn mix(&mut self, part: i64, size: i64) -> Part {
        // Mixing on over a short distance is quicker than a new start, because effects have to settle after one.
        let on = self.next.filter(|n| *n <= part && (part - n) as f64 * self.each <= self.start.min(REACH));
        let mut sound = vec![[0.0f32; 2]; size as usize];
        for i in on.unwrap_or(part)..=part {
            let began = Instant::now();
            self.mixer.render(&self.project, self.project.active_sequence, i * size, sound.as_flattened_mut());
            let took = began.elapsed().as_secs_f64();
            if self.next == Some(i) {
                self.each = self.each * 0.8 + took * 0.2;
            } else {
                self.start = self.start * 0.5 + (took - self.each).max(0.0) * 0.5;
            }
            self.next = Some(i + 1);
        }
        Arc::new(sound)
    }
}

/// Keeps the film mixed around a playhead that is moved by hand.
pub(crate) fn run(s: &Shared, _: usize) {
    let mut desk: Option<Desk> = None;
    loop {
        let (part, project, size, gate) = {
            let mut p = s.pieces.lock();
            loop {
                if p.closing {
                    return;
                }
                if p.film.is_none() && p.hand.is_some() && p.rate.is_some() {
                    let Some(core) = s.core.upgrade() else { return };
                    p.film = Some(Film::new(core.project()));
                }
                let start = desk.as_ref().map_or(0.0, |d| d.start);
                let part = p.wants(|speed| ((speed * start * 2.0).max(0.3 / PART)).min(REACH / PART) as i64);
                if part.is_some() && p.yields().is_some_and(|frame| !s.shows(frame)) {
                    s.moved.wait_for(&mut p, LOOK);
                    continue;
                }
                if let (Some(part), Some(f)) = (part, &p.film) {
                    break (part, f.project.clone(), f.size, p.gate.clone());
                }
                if desk.is_none() {
                    s.moved.wait(&mut p);
                } else if s.moved.wait_for(&mut p, REST).timed_out() && !p.fresh {
                    p.hand = None;
                    let film = p.film.take();
                    drop(p);
                    drop((film, desk.take()));
                    p = s.pieces.lock();
                }
            }
        };
        let Some(core) = s.core.upgrade() else { return };
        let d = desk.get_or_insert_with(|| Desk {
            mixer: Mixer::new(Arc::new(Gated(Sound(core.cache.clone()), gate))),
            next: None,
            project: project.clone(),
            start: 0.0,
            each: 1e-3,
        });
        drop(core);
        if !Arc::ptr_eq(&d.project, &project) {
            d.mixer.seek();
            (d.next, d.project) = (None, project.clone());
        }
        let sound = d.mix(part, size);
        let far = s.pieces.lock().bring(&project, part, sound);
        drop(far);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces() -> (Pieces, Arc<Project>) {
        let mut p = Pieces::default();
        p.meet(Some(48000));
        let project = Arc::new(Project::new("t"));
        p.film = Some(Film::new(project.clone()));
        (p, project)
    }

    #[test]
    fn nothing_is_mixed_without_an_output() {
        let (mut p, project) = pieces();
        p.meet(None);
        assert!(!p.ask(&project, 0, 100) && !p.fresh && p.wants(|_| 1).is_none());
    }

    #[test]
    fn the_mixer_meets_a_hand_that_goes_back() {
        let (mut p, project) = pieces();
        let size = p.film.as_ref().unwrap().size;
        let quiet = || Arc::new(vec![[0.0; 2]; size as usize]);
        p.ask(&project, 0, 3000);
        let first = p.wants(|_| 9).unwrap();
        for i in first..first + 4 {
            assert!(!p.ready() || i > first + 1, "all parts of a piece are needed");
            p.bring(&project, i, quiet());
        }
        assert!(p.ready());
        // A drag back starts further back and mixes up to what is there.
        p.ask(&project, 3000, 2990);
        p.hand.as_mut().unwrap().pace = 0.016;
        let from = p.wants(|_| 9).unwrap();
        assert!(from < first - 9, "{from} {first}");
        let mut order = vec![];
        while !p.ready() {
            let i = p.wants(|_| 9).unwrap();
            order.push(i);
            p.bring(&project, i, quiet());
        }
        assert!(order.windows(2).all(|w| w[1] == w[0] + 1), "{order:?}");
    }

    #[test]
    fn mixing_ahead_waits_for_the_picture_but_a_hand_does_not() {
        let (mut p, project) = pieces();
        let size = p.film.as_ref().unwrap().size;
        p.ask(&project, 0, 100);
        assert_eq!(p.yields(), None, "the piece itself comes first");
        while !p.ready() {
            let i = p.wants(|_| 1).unwrap();
            p.bring(&project, i, Arc::new(vec![[0.0; 2]; size as usize]));
        }
        assert_eq!(p.yields(), Some(100));
        p.hand.as_mut().unwrap().pace = 0.02;
        assert_eq!(p.yields(), None, "a drag needs what lies ahead");
    }

    #[test]
    fn mixing_stands_still_while_the_film_starts() {
        let (mut p, project) = pieces();
        let gate = p.gate.clone();
        let passes = |long: Duration| {
            let (gate, (tx, rx)) = (gate.clone(), std::sync::mpsc::channel());
            std::thread::spawn(move || {
                gate.pass();
                tx.send(()).ok();
            });
            (rx.recv_timeout(long).is_ok(), rx)
        };
        assert!(passes(HOLD).0);
        p.give_way();
        let (at_once, rx) = passes(Duration::from_millis(50));
        assert!(!at_once);
        // A hand that moves again is not kept waiting.
        p.ask(&project, 0, 100);
        assert!(rx.recv_timeout(HOLD / 2).is_ok());
        gate.shut(Duration::from_millis(20));
        assert!(passes(HOLD).0, "it opens by itself");
        p.give_way();
        p.close();
        assert!(passes(HOLD / 2).0);
    }

    #[test]
    fn a_wave_goes_on_where_it_was() {
        let wave = |from: usize, n: usize| (from..from + n).map(|i| (i as f32 * 0.05).sin()).collect::<Vec<_>>();
        let (at, alike) = fit(&wave(1000, 576), &wave(700, 576 + 768), 48000);
        assert!(alike > 0.999);
        let off = (700.0 + at as f32 - 1000.0) * 0.05 / std::f32::consts::TAU;
        assert!((off - off.round()).abs() < 0.01, "{off} waves apart");
        assert_eq!(fit(&[0.0; 576], &wave(0, 576 + 768), 48000), (384, 0.0), "after silence nothing slides");
    }
}
