//! Works out when each clip of a track is heard, where its sound comes from and how it starts and ends.

use super::{Clock, Scene, active};
use crate::effects;
use std::sync::Arc;
use vv_core::TimeMap;
use vv_core::{Clip, Content, Id, MediaItem, MediaKind, Track};

/// Where the sound of a clip comes from.
#[derive(Clone)]
pub enum Origin {
    Media(Arc<MediaItem>),
    Nested(Id),
}

impl Origin {
    /// Whether both give the same samples.
    pub fn same(&self, other: &Origin) -> bool {
        match (self, other) {
            (Origin::Media(a), Origin::Media(b)) => Arc::ptr_eq(a, b) || a.path == b.path && a.info.duration == b.info.duration,
            (Origin::Nested(a), Origin::Nested(b)) => a == b,
            _ => false,
        }
    }
}

/// Turns samples of the sequence into samples of the source.
#[derive(Clone)]
pub enum Motion {
    /// At its own speed: the source sample is the sequence sample plus this.
    Direct(i64),
    Moving(Box<Moving>),
}

#[derive(Clone)]
pub struct Moving {
    map: TimeMap,
    /// Seconds added to what the map gives.
    shift: f64,
    start: f64,
    width: f64,
    rate: f64,
    pub back: bool,
    pub ramp: bool,
    pub stretch: bool,
    /// Sequence sample where the stretcher counts from. It follows the source, so cutting a clip in two changes nothing.
    pub origin: i64,
}

impl Moving {
    pub fn at(&self, sample: f64) -> f64 {
        (self.map.at((sample - self.start) / self.width) + self.shift) * self.rate
    }

    /// Speed at a sample, never negative.
    pub fn speed(&self, sample: f64) -> f64 {
        self.map.rate_at((sample - self.start) / self.width).abs()
    }
}

impl Motion {
    fn new(clock: Clock, clip: &Clip, offset: f64) -> Self {
        let (rate, width) = (clock.samples as f64, clock.width());
        let start = clip.start as f64 * width;
        if clip.speed.is_normal() {
            // The small push keeps halves from falling either way when a clip is cut.
            return Motion::Direct(((clip.src_in + offset) * rate - start + 1e-5).round() as i64);
        }
        let ramp = clip.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty());
        let back = clip.speed.reverse;
        // The map gives the picture shown during a frame. Going backwards, sound starts at the far end of that frame.
        let frame = if !back { 0.0 } else { clock.rate.den as f64 / clock.rate.num.max(1) as f64 * if ramp { 1.0 } else { clip.speed.rate } };
        let mut m = Moving {
            map: clip.time_map(clock.rate),
            shift: offset + frame,
            start,
            width,
            rate,
            back,
            ramp,
            stretch: clip.speed.keep_pitch && (ramp || clip.speed.rate != 1.0),
            origin: 0,
        };
        let from = m.at(start) / clip.speed.rate.max(1e-3);
        m.origin = if ramp { start } else { start + if back { from } else { -from } }.round() as i64;
        Motion::Moving(Box::new(m))
    }

    fn at(&self, sample: f64) -> f64 {
        match self {
            Motion::Direct(o) => sample + *o as f64,
            Motion::Moving(m) => m.at(sample),
        }
    }

    /// Source positions at both ends of a clip. When they stay the same, so does everything between them, at a given speed.
    pub fn ends(&self, a: i64, b: i64) -> [f64; 2] {
        [self.at(a as f64), self.at(b as f64)]
    }

    /// Whether the sound goes on without a break from one clip to the next.
    fn joins(&self, next: &Motion, cut: f64) -> bool {
        match (self, next) {
            (Motion::Direct(a), Motion::Direct(b)) => a == b,
            (Motion::Moving(a), Motion::Moving(b)) => {
                a.back == b.back && a.stretch == b.stretch && (a.at(cut) - b.at(cut)).abs() < 0.02 && (a.at(cut + 1.0) - b.at(cut + 1.0)).abs() < 0.02
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Power,
    Line,
    Smooth,
}

impl Curve {
    #[inline]
    fn at(self, t: f32) -> f32 {
        match self {
            Curve::Power => (t * std::f32::consts::FRAC_PI_2).sin(),
            Curve::Line => t,
            Curve::Smooth => (t * std::f32::consts::FRAC_PI_2).sin().powi(2),
        }
    }
}

/// Goes from silence to full between two samples, or the other way.
#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub from: i64,
    pub to: i64,
    pub curve: Curve,
}

impl Edge {
    fn hard(at: i64) -> Self {
        Edge { from: at, to: at, curve: Curve::Line }
    }

    #[inline]
    fn rise(&self, n: i64) -> f32 {
        if n >= self.to {
            1.0
        } else if n < self.from {
            0.0
        } else {
            self.curve.at(((n - self.from) as f32 + 0.5) / (self.to - self.from) as f32)
        }
    }

    #[inline]
    fn fall(&self, n: i64) -> f32 {
        if n >= self.to {
            0.0
        } else if n < self.from {
            1.0
        } else {
            self.curve.at(((self.to - n) as f32 - 0.5) / (self.to - self.from) as f32)
        }
    }
}

pub struct Plan {
    pub clip: Arc<Clip>,
    pub origin: Origin,
    pub motion: Motion,
    /// First sample heard, and the one after the last, before echoes.
    pub from: i64,
    pub to: i64,
    /// The latest end of this and all plans before it.
    pub until: i64,
    /// Delay of the effects.
    pub lead: usize,
    /// Samples the effects listen to before the clip is heard.
    pub warm: usize,
    /// It follows the clip before without a crossfade, because neither has sound to spare at the cut.
    pub seam: bool,
    /// In and out. The second pair holds the fades set by hand.
    edges: [[Edge; 2]; 2],
}

impl Plan {
    /// Applies crossfades and fades to sound that starts at sample `at`.
    pub fn shape(&self, at: i64, block: &mut [f32]) {
        let end = at + block.len() as i64 / 2;
        for [rise, fall] in &self.edges {
            if at < rise.to {
                for (i, f) in block.chunks_exact_mut(2).enumerate() {
                    let g = rise.rise(at + i as i64);
                    f[0] *= g;
                    f[1] *= g;
                }
            }
            if end > fall.from {
                for (i, f) in block.chunks_exact_mut(2).enumerate() {
                    let g = fall.fall(at + i as i64);
                    f[0] *= g;
                    f[1] *= g;
                }
            }
        }
    }
}

fn origin(scene: &Scene, content: &Content) -> Option<(Origin, f64)> {
    let media = |id| scene.project.media(id).filter(|m| m.kind == MediaKind::Audio || m.kind == MediaKind::Video && m.info.has_audio).cloned();
    match content {
        Content::Media { media: id } => Some((Origin::Media(media(*id)?), 0.0)),
        Content::Sequence { sequence } => scene.project.sequence(*sequence).map(|s| (Origin::Nested(s.id), 0.0)),
        Content::Multicam { multicam, angle } => {
            let m = scene.project.multicam(*multicam)?;
            let a = m.angles.get(m.audio_angle.unwrap_or(*angle))?;
            Some((Origin::Media(media(a.media)?), a.offset))
        }
        _ => None,
    }
}

struct Part<'a> {
    clip: &'a Arc<Clip>,
    origin: Origin,
    motion: Motion,
    a: i64,
    b: i64,
    /// Samples of sound the source still has before the clip and after it.
    room: [f64; 2],
}

fn part<'a>(scene: &Scene, clock: Clock, clip: &'a Arc<Clip>) -> Option<Part<'a>> {
    if !clip.enabled || clip.speed.freeze || clip.duration <= 0 {
        return None;
    }
    let (origin, offset) = origin(scene, &clip.content)?;
    let motion = Motion::new(clock, clip, offset);
    let (a, b) = (clock.sample(clip.start), clock.sample(clip.end()));
    let length = match &origin {
        Origin::Media(m) if m.info.duration > 0.0 => m.info.duration * clock.samples as f64,
        _ => f64::INFINITY,
    };
    let room = |at: f64, back: bool| {
        let (p, slope) = (motion.at(at), motion.at(at + 1.0) - motion.at(at));
        let left = if (slope < 0.0) == back { p } else { length - p };
        if slope.abs() < 1e-6 { f64::INFINITY } else { (left / slope.abs()).max(0.0) }
    };
    let room = [room(a as f64, false), room(b as f64 - 1.0, true)];
    Some(Part { clip, room, origin, motion, a, b })
}

/// How two touching clips without a transition meet: a few milliseconds of crossfade, where both have sound to give.
fn meet(clock: Clock, l: &Part, r: &Part) -> Edge {
    let whole = clock.samples as f64 * 0.005;
    let [before, after] = [r.room[0], l.room[1]];
    let mut early = (whole / 2.0).min(before);
    let late = (whole - early).min(after);
    early = (whole - late).min(before);
    if early + late < whole * 0.2 {
        return Edge::hard(l.b);
    }
    Edge { from: l.b - early as i64, to: l.b + late as i64, curve: if through(l, r) { Curve::Line } else { Curve::Power } }
}

fn through(l: &Part, r: &Part) -> bool {
    l.origin.same(&r.origin) && l.motion.joins(&r.motion, l.b as f64)
}

pub fn plans(scene: &Scene, clock: Clock, track: &Track) -> Vec<Plan> {
    let parts: Vec<Part> = track.clips.iter().filter_map(|c| part(scene, clock, c)).collect();
    let touch = |l: &Part, r: &Part| l.clip.end() == r.clip.start;
    let small = (clock.samples as f64 * 0.002) as i64;
    let mut plans = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let prev = i.checked_sub(1).map(|i| &parts[i]).filter(|l| touch(l, p));
        let next = parts.get(i + 1).filter(|r| touch(p, r));
        let short = small.min((p.b - p.a) / 2);
        let mut rise = match prev {
            Some(l) => meet(clock, l, p),
            // A source that starts here begins as it was recorded.
            None if p.room[0] < clock.samples as f64 * 0.0005 => Edge::hard(p.a),
            None => Edge { from: p.a, to: p.a + short, curve: Curve::Smooth },
        };
        let mut fall = match next {
            Some(r) => meet(clock, p, r),
            None => Edge { from: p.b - short, to: p.b, curve: Curve::Smooth },
        };
        for t in &track.transitions {
            let (incoming, outgoing) = (t.right == Some(p.clip.id), t.left == Some(p.clip.id));
            if !incoming && !outgoing || t.duration <= 0 {
                continue;
            }
            let Some((x, y)) = track.transition_span(t) else { continue };
            let (x, y) = (clock.sample(x), clock.sample(y));
            let mut curve = match t.params.get("curve").map(|c| c.value.text()).as_deref() {
                Some("linear") => Curve::Line,
                Some("s_curve") => Curve::Smooth,
                _ => Curve::Power,
            };
            let other = if incoming { prev.filter(|l| t.left == Some(l.clip.id)) } else { next.filter(|r| t.right == Some(r.clip.id)) };
            // Two halves of the same sound add up by level, not by power.
            if other.is_some_and(|o| if incoming { through(o, p) } else { through(p, o) }) && curve == Curve::Power {
                curve = Curve::Line;
            }
            if incoming {
                let from = if other.is_some() { x.max(p.a - p.room[0].min(1e12) as i64) } else { p.a };
                rise = Edge { from, to: y.clamp(from, p.b.max(from)), curve };
            } else {
                let to = if other.is_some() { y.min(p.b + p.room[1].min(1e12) as i64) } else { p.b };
                fall = Edge { from: x.clamp(p.a.min(to), to), to, curve };
            }
        }
        let length = fall.to - rise.from;
        let fade = |key: &str| {
            let frames = p.clip.audio.params.get(key).map_or(0.0, |v| v.at(0.0, clock.rate.fps()).num()).max(0.0);
            ((frames * clock.width()) as i64).min(length)
        };
        let (fade_in, fade_out) = (fade("fade_in"), fade("fade_out"));
        let lead = super::delay_of(&p.clip.audio, clock.samples);
        let warm = active(&p.clip.audio).take_while(|e| !effects::rings(&e.kind)).map(|e| effects::settle_of(e, clock.samples)).max();
        plans.push(Plan {
            clip: p.clip.clone(),
            origin: p.origin.clone(),
            motion: p.motion.clone(),
            from: rise.from,
            to: fall.to,
            until: 0,
            lead,
            warm: warm.map_or(0, |w| w + lead),
            seam: prev.is_some() && rise.from == rise.to,
            edges: [
                [rise, fall],
                [Edge { from: rise.from, to: rise.from + fade_in, curve: Curve::Smooth }, Edge { from: fall.to - fade_out, to: fall.to, curve: Curve::Smooth }],
            ],
        });
    }
    plans.sort_by_key(|p| p.from);
    let mut until = i64::MIN;
    for p in &mut plans {
        until = until.max(p.to);
        p.until = until;
    }
    plans
}
