//! Plays a sequence with sound as the clock. Frames that come too late are dropped, never the sound.

use crate::cache::Sound;
use crate::same::same_at;
use crate::scrub::{self, Pieces};
use crate::session::{Core, Event};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use vv_audio::output::Guard;
use vv_audio::{Levels, Mixer};
use vv_core::{Id, Project};
use vv_frame::Frame;
use vv_render::Options;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerState {
    pub sequence: Id,
    pub frame: i64,
    pub playing: bool,
    /// 1 is normal. Negative plays backwards.
    pub speed: f64,
    pub looping: bool,
    /// Preview size as a part of full size: 1, 0.5, 0.25. 0 picks one that keeps up.
    pub quality: f32,
    pub volume: f32,
    /// Frames shown late or not at all since play began.
    pub dropped: u64,
    /// The size really used now, as a part of full size.
    pub scale: f32,
    /// Name of the sound output, or None when there is none and a timer keeps the pace.
    pub output: Option<String>,
    /// Whether [`Player::scrub`] is heard.
    pub scrub_sound: bool,
}

struct Still {
    /// The state of the film it was drawn from, or a later one that looks the same there.
    film: Arc<Project>,
    frame: i64,
    revision: u64,
    scale: f32,
    fine: bool,
}

struct Control {
    /// Where the clock began, or where it stands when paused. Sequence frames.
    start: f64,
    playing: bool,
    speed: f64,
    looping: bool,
    quality: f32,
    volume: f32,
    view: (u32, u32),
    dropped: u64,
    /// Changes when the clock is set anew.
    turn: u64,
    /// Changes when the picture may look different though the film is the same.
    revision: u64,
    changed: Instant,
    closing: bool,
    /// Automatic quality step: 0 is full, 1 half, 2 a quarter.
    step: u32,
    late: u32,
    easy: Option<Instant>,
    claimed: Option<i64>,
    buffer: BTreeMap<i64, Arc<Frame>>,
    /// What the standing picture shows.
    still: Option<Still>,
    output: Option<String>,
    scrub_sound: bool,
    /// Somebody moved the playhead by hand, so the sound output is needed before anything plays.
    wanted: bool,
    /// The sample rate of an [`Ear`] in the place of the sound output.
    ear: Option<u32>,
}

impl Control {
    fn rests_on(&self, frame: i64) -> bool {
        !self.playing && self.start as i64 == frame
    }
}

/// Mixed sound on its way to the speakers.
#[derive(Default)]
struct Ring {
    turn: u64,
    data: VecDeque<[f32; 2]>,
    rate: u32,
    /// Samples taken by the output since the clock was set.
    played: i64,
    at: Option<Instant>,
    delay: f64,
    volume: f32,
    mixed: i64,
    levels: VecDeque<(i64, Levels)>,
    level: Levels,
}

pub(crate) struct Shared {
    pub core: Weak<Core>,
    control: Mutex<Control>,
    wake: Condvar,
    ring: Mutex<Ring>,
    /// Never locked for long, because the sound output waits for it. `control` is locked before it, never after.
    pub pieces: Mutex<Pieces>,
    pub moved: Condvar,
    picture: Mutex<Option<(i64, Arc<Frame>)>>,
}

/// Owned by a [`crate::Session`]. All calls return at once.
pub struct Player {
    shared: Arc<Shared>,
}

const RENDERERS: usize = 2;
const AHEAD: usize = 6;
const STEPS: [f32; 4] = [1.0, 0.66, 0.5, 0.33];

impl Player {
    pub(crate) fn start(core: &Arc<Core>) -> Player {
        let shared = Arc::new(Shared {
            core: Arc::downgrade(core),
            control: Mutex::new(Control {
                start: 0.0,
                playing: false,
                speed: 1.0,
                looping: false,
                quality: 0.0,
                volume: 1.0,
                view: (960, 540),
                dropped: 0,
                turn: 0,
                revision: 0,
                changed: Instant::now(),
                closing: false,
                step: 0,
                late: 0,
                easy: None,
                claimed: None,
                buffer: BTreeMap::new(),
                still: None,
                output: None,
                scrub_sound: true,
                wanted: false,
                ear: None,
            }),
            wake: Condvar::new(),
            ring: Mutex::new(Ring { volume: 1.0, ..Default::default() }),
            pieces: Mutex::default(),
            moved: Condvar::new(),
            picture: Mutex::new(None),
        });
        let run = |name: String, f: fn(&Shared, usize), i: usize| {
            let s = shared.clone();
            std::thread::Builder::new().name(name).spawn(move || f(&s, i)).expect("starting a playback thread");
        };
        for i in 0..RENDERERS {
            run(format!("preview-{i}"), draw, i);
        }
        run("present".into(), present, 0);
        run("sound".into(), sound, 0);
        run("scrub".into(), scrub::run, 0);
        Player { shared }
    }

    pub(crate) fn close(&self) {
        self.shared.control.lock().closing = true;
        self.shared.pieces.lock().close();
        self.shared.moved.notify_all();
        self.shared.wake.notify_all();
    }

    /// The film was edited. The standing picture is drawn again when the edit can be seen in it.
    pub(crate) fn edited(&self) {
        // Locked, so that the thread that draws is not just about to sleep.
        drop(self.shared.control.lock());
        self.shared.wake.notify_all();
    }

    /// What pictures are made of changed besides the film, such as a file or a cut-out. The standing picture is drawn again.
    pub(crate) fn refresh(&self) {
        let mut c = self.shared.control.lock();
        c.revision += 1;
        c.changed = Instant::now();
        drop(c);
        self.shared.wake.notify_all();
    }

    pub fn state(&self) -> PlayerState {
        let c = self.shared.control.lock();
        let (sequence, size, last) = self.shared.sequence().map_or((0, (1920, 1080), 0), |(_, id, size, end)| (id, size, end));
        PlayerState {
            sequence,
            frame: (self.shared.position(&c).floor() as i64).clamp(0, last.max(c.start as i64)),
            playing: c.playing,
            speed: c.speed,
            looping: c.looping,
            quality: c.quality,
            volume: c.volume,
            dropped: c.dropped,
            scale: scale_of(&c, size),
            output: c.output.clone(),
            scrub_sound: c.scrub_sound,
        }
    }

    pub fn play(&self) {
        self.set(|c, s| {
            if c.playing {
                return;
            }
            s.pieces.lock().give_way();
            if let Some((from, to)) = s.span(c.looping)
                && to > from
            {
                if c.speed >= 0.0 && c.start as i64 >= to - 1 {
                    c.start = from as f64;
                } else if c.speed < 0.0 && c.start as i64 <= from {
                    c.start = (to - 1) as f64;
                }
                c.playing = true;
                c.dropped = 0;
                c.late = 0;
            }
        });
        self.shared.tell();
    }

    pub fn pause(&self) {
        self.set(|c, _| c.playing = false);
        self.shared.tell();
    }

    pub fn toggle(&self) {
        if self.shared.control.lock().playing { self.pause() } else { self.play() }
    }

    /// Moves the playhead without a sound, for agents and for the program itself.
    pub fn seek(&self, frame: i64) {
        self.set(|c, s| {
            c.start = frame.max(0) as f64;
            s.pieces.lock().hush();
        });
    }

    /// Moves the playhead for a hand that drags it or steps by frames. While the film stands, the sound of the new place
    /// is heard once.
    pub fn scrub(&self, frame: i64) {
        let to = frame.max(0);
        // A hand that rests on a frame still moves by pixels.
        if self.shared.control.lock().rests_on(to) {
            return;
        }
        let project = self.shared.core.upgrade().map(|c| c.project());
        let mut wake = false;
        self.set(|c, s| {
            let from = c.start as i64;
            c.start = to as f64;
            if c.playing || from == to || !c.scrub_sound || c.volume == 0.0 {
                return;
            }
            c.wanted = true;
            wake = project.is_some_and(|p| s.pieces.lock().ask(&p, from, to));
        });
        if wake {
            self.shared.moved.notify_one();
        }
    }

    /// Turns the sound of [`Player::scrub`] on or off. It is on at first.
    pub fn set_scrub_sound(&self, on: bool) {
        let mut c = self.shared.control.lock();
        c.scrub_sound = on;
        if !on {
            self.shared.pieces.lock().hush();
        }
    }

    pub fn set_speed(&self, speed: f64) {
        self.set(|c, _| c.speed = if speed == 0.0 { 1.0 } else { speed.clamp(-32.0, 32.0) });
    }

    pub fn set_looping(&self, on: bool) {
        self.shared.control.lock().looping = on;
    }

    pub fn set_quality(&self, quality: f32) {
        let mut c = self.shared.control.lock();
        c.quality = quality.clamp(0.0, 1.0);
        c.step = 0;
        drop(c);
        self.shared.wake.notify_all();
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared.control.lock().volume = volume.clamp(0.0, 2.0);
        self.shared.ring.lock().volume = volume.clamp(0.0, 2.0);
    }

    /// Size of the preview on screen in pixels. Pictures are never drawn larger than this.
    pub fn set_view(&self, width: u32, height: u32) {
        let mut c = self.shared.control.lock();
        if c.view != (width, height) {
            c.view = (width.max(16), height.max(16));
            drop(c);
            self.shared.wake.notify_all();
        }
    }

    /// The newest finished picture and its frame number. The pointer changes when the picture does.
    pub fn picture(&self) -> Option<(i64, Arc<Frame>)> {
        self.shared.picture.lock().clone()
    }

    pub fn levels(&self) -> Levels {
        if !self.shared.control.lock().playing {
            return Levels::default();
        }
        let mut r = self.shared.ring.lock();
        while r.levels.front().is_some_and(|l| l.0 <= r.played) {
            r.level = r.levels.pop_front().unwrap().1;
        }
        r.level.clone()
    }

    /// Changes the clock. The position is kept unless `f` sets another one.
    fn set(&self, f: impl FnOnce(&mut Control, &Shared)) {
        let mut c = self.shared.control.lock();
        c.start = self.shared.position(&c).max(0.0);
        if !c.playing {
            c.start = c.start.floor();
        }
        f(&mut c, &self.shared);
        if !c.playing {
            c.start = c.start.floor();
        }
        c.turn += 1;
        c.changed = Instant::now();
        c.claimed = None;
        c.buffer.clear();
        drop(c);
        self.shared.wake.notify_all();
    }
}

impl Shared {
    /// The project, the active sequence, its size and its length.
    fn sequence(&self) -> Option<(Arc<Project>, Id, (u32, u32), i64)> {
        let p = self.core.upgrade()?.project();
        let s = p.active();
        let r = (s.id, (s.settings.width, s.settings.height), s.duration());
        Some((p, r.0, r.1, r.2))
    }

    /// First frame and the frame after the last. Marks count when looping.
    fn span(&self, marks: bool) -> Option<(i64, i64)> {
        let (p, id, _, end) = self.sequence()?;
        let s = p.sequence(id)?;
        let from = s.mark_in.filter(|_| marks).unwrap_or(0).clamp(0, end);
        let to = s.mark_out.filter(|_| marks).unwrap_or(end).clamp(from, end);
        Some(if to > from { (from, to) } else { (0, end) })
    }

    fn position(&self, c: &Control) -> f64 {
        if !c.playing {
            return c.start;
        }
        let r = self.ring.lock();
        if r.turn != c.turn || r.rate == 0 {
            return c.start;
        }
        let Some(at) = r.at else { return c.start };
        // Outputs take sound in blocks, so fill in the time since the last one.
        let since = at.elapsed().as_secs_f64().min(0.1);
        let seconds = (r.played as f64 / r.rate as f64 - r.delay + since).max(0.0);
        let fps = self.core.upgrade().map_or(30.0, |c| c.project().active().settings.rate.fps());
        c.start + seconds * c.speed * fps
    }

    fn tell(&self) {
        let playing = self.control.lock().playing;
        if let Some(c) = self.core.upgrade() {
            c.bus.send(&Event::Playing { playing });
        }
    }

    fn show(&self, frame: i64, picture: Arc<Frame>) {
        *self.picture.lock() = Some((frame, picture));
        if let Some(c) = self.core.upgrade() {
            c.bus.send(&Event::Picture { frame });
        }
    }

    pub fn shows(&self, frame: i64) -> bool {
        self.picture.lock().as_ref().is_some_and(|(f, _)| *f == frame)
    }
}

fn scale_of(c: &Control, size: (u32, u32)) -> f32 {
    if c.quality > 0.0 {
        return c.quality;
    }
    let fit = (c.view.0 as f32 / size.0.max(1) as f32).min(c.view.1 as f32 / size.1.max(1) as f32).clamp(0.05, 1.0);
    if c.playing { fit * STEPS[c.step as usize] } else { fit }
}

/// Draws frames ahead of time while playing. While paused the first thread draws the standing picture, quick first, then fine.
fn draw(s: &Shared, index: usize) {
    let mut c = s.control.lock();
    loop {
        if c.closing {
            return;
        }
        let Some((project, sequence, size, end)) = s.sequence() else { return };
        if !c.playing {
            let frame = c.start as i64;
            let scale = scale_of(&c, size);
            let revision = c.revision;
            let there = c.still.as_mut().filter(|x| index == 0 && (x.frame, x.revision, x.scale) == (frame, revision, scale));
            let stands = there.map(|x| {
                let same = Arc::ptr_eq(&x.film, &project) || same_at(&x.film, &project, frame);
                if same {
                    x.film = project.clone();
                }
                same
            });
            if stands == Some(false) {
                c.changed = Instant::now();
            }
            let stands = stands == Some(true);
            let idle = c.changed.elapsed();
            let fine = match &c.still {
                _ if index > 0 => None,
                Some(x) if stands && x.fine => None,
                Some(_) if stands => {
                    if idle < Duration::from_millis(140) {
                        s.wake.wait_for(&mut c, Duration::from_millis(140) - idle);
                        continue;
                    }
                    Some(true)
                }
                _ => Some(false),
            };
            let Some(fine) = fine else {
                s.wake.wait(&mut c);
                continue;
            };
            drop(c);
            let options = Options { scale, draft: !fine, transparent: false, sdr_preview: true };
            let picture = s.core.upgrade().map(|core| Arc::new(core.preview.render(&project, sequence, frame, options)));
            c = s.control.lock();
            c.still = Some(Still { film: project, frame, revision, scale, fine });
            if let Some(p) = picture.filter(|_| !c.playing) {
                drop(c);
                s.show(frame, p);
                c = s.control.lock();
            }
            continue;
        }
        let fps = project.sequence(sequence).map_or(30.0, |q| q.settings.rate.fps());
        let stride = (c.speed.abs().round() as i64).max(1);
        let forward = c.speed >= 0.0;
        let now = s.position(&c).floor() as i64;
        let sign = if forward { 1 } else { -1 };
        let mut next = c.claimed.map_or(now, |n| n + stride * sign);
        let behind = (now - next) * sign;
        if behind > 0 {
            // Jump past what cannot be shown in time any more.
            next = now + stride * sign;
            c.late += 1;
            c.easy = None;
            if c.late > 4 && (c.step as usize) < STEPS.len() - 1 {
                c.step += 1;
                c.late = 0;
            }
        }
        let far = c.buffer.len() >= AHEAD || (next - now) * sign > stride * AHEAD as i64;
        if far || next < 0 || next >= end {
            if far {
                let since = *c.easy.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(4) && c.step > 0 {
                    c.step -= 1;
                    c.late = 0;
                    c.easy = None;
                }
            }
            s.wake.wait_for(&mut c, Duration::from_secs_f64(0.5 / fps));
            continue;
        }
        c.claimed = Some(next);
        let (turn, scale) = (c.turn, scale_of(&c, size));
        drop(c);
        let options = Options { scale, draft: true, transparent: false, sdr_preview: true };
        let picture = s.core.upgrade().map(|core| Arc::new(core.preview.render(&project, sequence, next, options)));
        c = s.control.lock();
        if c.turn == turn
            && let Some(p) = picture
        {
            c.buffer.insert(next, p);
            s.wake.notify_all();
        }
    }
}

/// Shows drawn frames when their time has come, and handles the end of the sequence.
fn present(s: &Shared, _: usize) {
    let mut last: Option<(u64, i64)> = None;
    let mut c = s.control.lock();
    loop {
        if c.closing {
            return;
        }
        if !c.playing {
            last = None;
            s.wake.wait(&mut c);
            continue;
        }
        let Some((from, to)) = s.span(c.looping) else { return };
        let position = s.position(&c);
        let forward = c.speed >= 0.0;
        if (forward && position >= to as f64) || (!forward && position < from as f64) {
            if c.looping && to > from {
                c.start = if forward { from as f64 } else { (to - 1) as f64 };
            } else {
                c.start = if forward { (to - 1).max(0) as f64 } else { from as f64 };
                c.playing = false;
            }
            c.turn += 1;
            c.claimed = None;
            c.buffer.clear();
            c.changed = Instant::now();
            let stopped = !c.playing;
            drop(c);
            s.wake.notify_all();
            if stopped {
                s.tell();
            }
            c = s.control.lock();
            continue;
        }
        let now = position.floor() as i64;
        let due = if forward { c.buffer.range(..=now).next_back() } else { c.buffer.range(now..).next() }.map(|(k, v)| (*k, v.clone()));
        if let Some((frame, picture)) = due {
            let stride = (c.speed.abs().round() as i64).max(1);
            if let Some((turn, before)) = last
                && turn == c.turn
            {
                c.dropped += (((frame - before).abs() / stride - 1).max(0)) as u64;
            }
            last = Some((c.turn, frame));
            c.buffer.retain(|k, _| if forward { *k > frame } else { *k < frame });
            drop(c);
            s.show(frame, picture);
            s.wake.notify_all();
            c = s.control.lock();
            continue;
        }
        s.wake.wait_for(&mut c, Duration::from_millis(3));
    }
}

/// Reads the mix at any speed and rate. Going backwards reverses it.
struct Tape {
    mixer: Mixer,
    data: Vec<f32>,
    start: i64,
    position: f64,
    levels: Levels,
}

impl Tape {
    fn new(source: Arc<dyn vv_audio::SoundSource>, position: f64) -> Self {
        Tape { mixer: Mixer::new(source), data: vec![], start: position.floor() as i64 - 1, position, levels: Levels::default() }
    }

    fn read(&mut self, project: &Project, sequence: Id, step: f64, out: &mut [[f32; 2]]) {
        let n = out.len();
        if step < 0.0 {
            let len = (n as f64 * -step).ceil() as i64 + 4;
            let from = self.position.floor() as i64 - len;
            self.mixer.seek();
            self.data.resize((len + 4) as usize * 2, 0.0);
            self.levels = self.mixer.render(project, sequence, from, &mut self.data);
            self.start = from;
        } else {
            let end = (self.position + n as f64 * step).ceil() as i64 + 3;
            let drop = ((self.position.floor() as i64 - 1 - self.start).max(0) as usize * 2).min(self.data.len());
            self.data.drain(..drop);
            self.start += drop as i64 / 2;
            let have = self.start + self.data.len() as i64 / 2;
            if end > have {
                let at = self.data.len();
                self.data.resize(at + (end - have) as usize * 2, 0.0);
                self.levels = self.mixer.render(project, sequence, have, &mut self.data[at..]);
            }
        }
        for o in out.iter_mut() {
            let p = self.position - self.start as f64;
            let (i, t) = (p.floor() as usize, p.fract() as f32);
            let at = |k: usize| self.data.get((i + k).saturating_sub(1) * 2..).and_then(|d| d.first_chunk().copied()).unwrap_or_default();
            *o = if t == 0.0 { at(1) } else { between([0, 1, 2, 3].map(at), t) };
            self.position += step;
        }
    }
}

/// The value at `t` between the second and the third of four frames.
pub(crate) fn between([a, b, c, d]: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    [0, 1].map(|ch| {
        let (a, b, c, d) = (a[ch], b[ch], c[ch], d[ch]);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    })
}

/// Turns mixed sound into what the device plays. Starts, stops, jumps and turns of the volume melt into each other
/// instead of clicking, and levels over full scale are rounded off.
#[derive(Default)]
struct Speaker {
    out: Vec<f32>,
    /// What a hand on the playhead lets hear. The film goes first where there are both.
    pieces: Vec<[f32; 2]>,
    /// Where the last frame came from. None is silence.
    from: Option<u64>,
    last: [f32; 2],
    gap: [f32; 2],
    /// Frames until the gap is gone.
    left: usize,
    volume: Option<f32>,
    guard: Guard,
}

impl Speaker {
    /// Takes up to `frames` from `data`. `turn` changes with every jump. Returns how many there were, and stereo to play.
    fn fill(&mut self, turn: u64, data: &mut VecDeque<[f32; 2]>, frames: usize, volume: f32, rate: u32) -> (usize, &[f32]) {
        let size = (rate as usize / 200).max(1);
        let taken = data.len().min(frames);
        let old = self.volume.replace(volume).unwrap_or(volume);
        self.out.clear();
        for i in 0..frames {
            let (film, piece) = (data.pop_front(), self.pieces.get(i).copied());
            let from = film.map(|_| turn).or(piece.map(|_| u64::MAX));
            let v = film.or(piece).unwrap_or_default();
            if from != self.from {
                self.from = from;
                self.gap = [self.last[0] - v[0], self.last[1] - v[1]];
                self.left = size;
            }
            let t = self.left as f32 / size as f32;
            let w = t * t * (3.0 - 2.0 * t);
            self.left = self.left.saturating_sub(1);
            self.last = [v[0] + self.gap[0] * w, v[1] + self.gap[1] * w];
            let g = old + (volume - old) * (i + 1) as f32 / frames as f32;
            self.out.extend(self.last.map(|x| x * g));
        }
        self.guard.apply(&mut self.out);
        (taken, &self.out)
    }

    /// The next `frames` for an output that plays them `delay` seconds from now.
    fn serve(&mut self, s: &Shared, frames: usize, rate: u32, delay: f64) -> &[f32] {
        s.pieces.lock().fill(&mut self.pieces, frames);
        let mut r = s.ring.lock();
        r.delay = delay;
        let (turn, volume) = (r.turn, r.volume);
        let (taken, _) = self.fill(turn, &mut r.data, frames, volume, rate);
        if taken > 0 {
            r.played += taken as i64;
            r.at = Some(Instant::now());
        }
        &self.out
    }
}

struct Output {
    /// None when an [`Ear`] listens.
    _stream: Option<cpal::Stream>,
    rate: u32,
    name: String,
}

/// Stands in the place of the sound output and gets what it would play, so that tests can listen without a sound card.
/// Make it before anything is heard.
#[doc(hidden)]
pub struct Ear {
    shared: Arc<Shared>,
    speaker: Speaker,
    rate: u32,
}

impl Ear {
    /// Takes the next stereo frames, as the sound output does block by block.
    pub fn take(&mut self, frames: usize) -> Vec<[f32; 2]> {
        self.speaker.serve(&self.shared, frames, self.rate, 0.0).as_chunks::<2>().0.to_vec()
    }

    /// Whether a piece for the newest move waits to be heard.
    pub fn ready(&self) -> bool {
        self.shared.pieces.lock().ready()
    }
}

/// Like headphones that are pulled out.
impl Drop for Ear {
    fn drop(&mut self) {
        self.shared.control.lock().ear = None;
    }
}

impl Player {
    #[doc(hidden)]
    pub fn ear(&self, rate: u32) -> Ear {
        self.shared.control.lock().ear = Some(rate);
        Ear { shared: self.shared.clone(), speaker: Speaker::default(), rate }
    }
}

fn open_output(s: &Arc<Mutex<Option<Weak<Shared>>>>) -> Option<Output> {
    if std::env::var_os("VOUY_VIDEO_NO_SOUND").is_some() {
        return None;
    }
    let device = cpal::default_host().default_output_device()?;
    let config = device.default_output_config().ok()?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Default output".into());
    fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, s: Arc<Mutex<Option<Weak<Shared>>>>) -> Option<cpal::Stream> {
        let mut speaker = Speaker::default();
        let rate = config.sample_rate;
        device
            .build_output_stream(
                config,
                move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
                    let shared = s.lock().as_ref().and_then(Weak::upgrade);
                    let Some(shared) = shared else {
                        out.fill(T::from_sample(0.0));
                        return;
                    };
                    let t = info.timestamp();
                    let delay = t.playback.duration_since(t.callback).as_secs_f64().min(0.5);
                    let sound = speaker.serve(&shared, out.len() / channels, rate, delay);
                    for (f, v) in out.chunks_exact_mut(channels).zip(sound.chunks_exact(2)) {
                        for (i, x) in f.iter_mut().enumerate() {
                            *x = T::from_sample(if channels == 1 { (v[0] + v[1]) * 0.5 } else if i < 2 { v[i] } else { 0.0 });
                        }
                    }
                },
                |_| {},
                None,
            )
            .ok()
    }
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, channels, s.clone()),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, channels, s.clone()),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, channels, s.clone()),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, channels, s.clone()),
        cpal::SampleFormat::U8 => build::<u8>(&device, config, channels, s.clone()),
        _ => None,
    }?;
    stream.play().ok()?;
    Some(Output { _stream: Some(stream), rate, name })
}

/// Keeps a little mixed sound ready. Without an output a timer takes it instead.
fn sound(s: &Shared, _: usize) {
    const BLOCK: usize = 1024;
    /// How long an output may take nothing: one that has played, and one that has only been opened.
    const GONE: Duration = Duration::from_secs(2);
    const DEAD: Duration = Duration::from_secs(5);
    let mut output: Option<Output> = None;
    let mut tried = false;
    // The output went away. The turn is one that does not look for another, because none was found that plays.
    let mut lost: Option<u64> = None;
    let link: Arc<Mutex<Option<Weak<Shared>>>> = Arc::default();
    loop {
        let (turn, start, speed, play, ear) = {
            let mut c = s.control.lock();
            while !c.playing && !c.closing && (tried || !c.wanted) {
                s.ring.lock().data.clear();
                s.wake.wait(&mut c);
            }
            if c.closing {
                return;
            }
            (c.turn, c.start, c.speed, c.playing, c.ear)
        };
        let Some(core) = s.core.upgrade() else { return };
        if !tried || play && lost.is_some_and(|t| t != turn) {
            tried = true;
            *link.lock() = Some(core.shared_player());
            output = ear.map(|rate| Output { _stream: None, rate, name: "Ear".into() }).or_else(|| open_output(&link));
            s.control.lock().output = output.as_ref().map(|o| o.name.clone());
            s.pieces.lock().meet(output.as_ref().map(|o| o.rate));
            s.moved.notify_one();
            lost = lost.filter(|_| output.is_none());
        }
        if !play {
            continue;
        }
        let rate = output.as_ref().map_or(48000, |o| o.rate);
        let settings = core.project().active().settings.clone();
        let mut tape = Tape::new(Arc::new(Sound(core.cache.clone())), start / settings.rate.fps() * settings.sample_rate as f64);
        let step = speed * settings.sample_rate as f64 / rate as f64;
        drop(core);
        {
            let volume = s.control.lock().volume;
            let mut r = s.ring.lock();
            *r = Ring { turn, rate, volume, ..Default::default() };
        }
        let mut block = vec![[0.0f32; 2]; BLOCK];
        let mut began: Option<Instant> = None;
        loop {
            {
                let c = s.control.lock();
                if c.closing || c.turn != turn || !c.playing {
                    break;
                }
            }
            if output.is_none() {
                let mut r = s.ring.lock();
                let due = began.map_or(0, |b| (b.elapsed().as_secs_f64() * rate as f64) as i64);
                let take = (due - r.played).clamp(0, r.data.len() as i64);
                r.data.drain(..take as usize);
                r.played += take;
                if began.is_some() {
                    r.at = Some(Instant::now());
                }
            }
            let (full, taken) = {
                let r = s.ring.lock();
                (r.data.len() >= rate as usize / 7, r.at)
            };
            // Headphones were pulled out, say. The film goes on with the next output, or without one.
            if output.is_some() && full && taken.map_or(began.is_some_and(|b| b.elapsed() > DEAD), |t| t.elapsed() > GONE) {
                output = None;
                let mut c = s.control.lock();
                if c.turn == turn && c.playing {
                    c.start = s.position(&c).max(0.0);
                    c.turn += 1;
                    c.claimed = None;
                    c.buffer.clear();
                }
                c.output = None;
                lost = Some(if taken.is_some() { turn } else { c.turn });
                break;
            }
            if !full {
                let Some(core) = s.core.upgrade() else { return };
                let project = core.project();
                let sequence = project.active_sequence;
                drop(core);
                tape.read(&project, sequence, step, &mut block);
                let mut r = s.ring.lock();
                if r.turn == turn {
                    r.data.extend(block.iter());
                    let at = r.mixed;
                    r.levels.push_back((at, tape.levels.clone()));
                    r.mixed += BLOCK as i64;
                }
                began.get_or_insert_with(Instant::now);
            } else {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    }
}

impl Player {
    pub(crate) fn weak(&self) -> WeakPlayer {
        WeakPlayer(Arc::downgrade(&self.shared))
    }
}

/// Lets the sound callback reach the ring without keeping the player alive.
#[derive(Default)]
pub(crate) struct WeakPlayer(Weak<Shared>);

impl Core {
    /// Whether the film plays now.
    pub(crate) fn plays(&self) -> bool {
        self.shared_player().upgrade().is_some_and(|p| p.control.lock().playing)
    }

    fn shared_player(&self) -> Weak<Shared> {
        self.player.lock().0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::MediaItem;

    struct Silent;
    impl vv_audio::SoundSource for Silent {
        fn read(&self, _: &MediaItem, _: i64, _: u32, out: &mut [f32]) {
            out.fill(0.0);
        }
    }

    #[test]
    fn stops_jumps_and_volume_do_not_click() {
        let wave = |f: f32, at: usize| -> VecDeque<[f32; 2]> { (at..at + 4000).map(|i| [(i as f32 * f).sin() * 0.8; 2]).collect() };
        let mut s = Speaker::default();
        let mut out = vec![];
        // It starts in the middle of a wave, jumps, turns the volume down, runs dry and goes on.
        for (turn, mut data, volume) in [(1, wave(0.02, 80), 1.0), (2, wave(0.017, 250), 1.0), (2, wave(0.017, 4250), 0.3), (2, VecDeque::new(), 0.3), (3, wave(0.02, 80), 0.3)] {
            let have = data.len();
            let (taken, sound) = s.fill(turn, &mut data, 4000, volume, 48000);
            assert_eq!(taken, have);
            out.extend(sound.iter().step_by(2).copied());
        }
        let step = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(out[0].abs(), f32::max);
        assert!(step < 0.8 * 0.02 * 1.6, "{step}");
        assert!(out[12300..16000].iter().all(|x| *x == 0.0), "silence is silent");
        assert_eq!(out[2000], wave(0.02, 80)[2000][0], "what does not jump stays as it is");
    }

    #[test]
    fn tape_moves_at_the_asked_speed() {
        let p = Project::new("t");
        for step in [1.0, 0.5, 2.0, 0.91875, -1.0, -2.0] {
            let mut t = Tape::new(Arc::new(Silent), 48000.0);
            let mut out = vec![[0.0; 2]; 700];
            for _ in 0..5 {
                t.read(&p, p.active_sequence, step, &mut out);
            }
            assert!((t.position - (48000.0 + 3500.0 * step)).abs() < 1e-6);
            assert!(t.data.len() < 20000);
        }
    }
}
