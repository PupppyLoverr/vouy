//! The loudness of sound clips, and of the tracks of a folded group together.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Hsla, PaintQuad, Window, fill, px};
use vv_core::model::{Clip, Track, TrackRole};
use vv_core::{Id, Param};
use vv_engine::Session;
use vv_engine::media_io::Peaks;

use super::Scene;
use super::pen::{Area, area, quad};
use crate::edits::sounds_from;
use crate::theme::ClipPaint;
use crate::timeline::geometry::{Clips, View, volume, volume_at, volume_place, volume_points, wave_area};
use crate::timeline::shown::{Film, silent};
use crate::timeline::stack::Lane;
use crate::waves::{WaveStore, strength};

/// How high a loudness is drawn. The root shows quiet speech without hiding how loud parts differ.
fn tall_of(amplitude: f32, tall: f32) -> f32 {
    ((amplitude.clamp(0., 1.).sqrt() * tall).round() / 2.).max(0.5)
}

#[derive(Default)]
pub struct Waves {
    sounds: WaveStore,
    sums: HashMap<TrackRole, Sum>,
}

/// What the tracks of a folded group sound like together, kept until the film or the view is another one.
#[derive(Default)]
struct Sum {
    of: Option<(Rc<Film>, View)>,
    /// Whether all files were read. If not, the sum is worked out again for the next picture.
    whole: bool,
    /// For each pixel of the lane the strength of all sounds, squared. Below zero nothing sounds.
    each: Vec<f32>,
}

impl Sum {
    fn holds(&self, film: &Rc<Film>, v: &View) -> bool {
        // Scrolling up and down changes nothing here.
        self.whole && self.of.as_ref().is_some_and(|(f, w)| Rc::ptr_eq(f, film) && View { y: v.y, height: v.height, ..*w } == *v)
    }
}

impl Waves {
    /// Lets go of everything that belongs to other files.
    pub fn keep(&mut self, there: &HashSet<Id>) {
        self.sounds.keep(there);
        self.sums.clear();
    }

    /// Reads the files anew where they have changed.
    pub fn recheck(&mut self) {
        self.sounds.recheck();
        self.sums.clear();
    }

    pub fn take(&mut self, media: Id, peaks: Arc<Peaks>) {
        self.sounds.take(media, peaks);
        self.sums.clear();
    }

    pub fn no_guests(&mut self) {
        self.sounds.no_guests();
    }

    /// Gives the strength of a clip for each pixel from `from` up to `to`, which count from the start of the clip. False
    /// while its file has not been read.
    #[allow(clippy::too_many_arguments)]
    fn each(&mut self, session: &Session, film: &Film, v: &View, c: &Clip, (media, later): (Id, f64), (from, to): (f32, f32), mut f: impl FnMut(f32, f32)) -> bool {
        let Some(s) = self.sounds.steps(session, &film.project, media) else { return false };
        let map = c.time_map(film.sequence.settings.rate);
        let (per, strength) = (s.of.per_second as f64, strength(c, film.sequence.settings.rate.fps()));
        let mut a = (map.at(from as f64 / v.ppf) + later) * per;
        let mut x = from;
        while x < to {
            let b = (map.at((x as f64 + 1.) / v.ppf) + later) * per;
            if let Some(p) = s.loudest(a.min(b), a.max(b).max(a.min(b) + 0.01)) {
                f(x, p * strength(x as f64 / v.ppf));
            }
            a = b;
            x += 1.;
        }
        true
    }

    /// The wave of one clip.
    pub fn paint(&mut self, sc: &Scene, c: &Clip, media: (Id, f64), room: Area, color: Hsla, window: &mut Window) {
        let mask = window.content_mask().bounds;
        let left = f32::from(room.left());
        let from = (f32::from(mask.left()) - left).max(0.).floor();
        let to = (f32::from(mask.right()) - left).min(room.size.width.into());
        let mut runs = Runs::new(room, color);
        self.each(&sc.session, &sc.film, &sc.view, c, media, (from, to), |x, p| runs.add(x, p, window));
        runs.end(window);
    }

    /// Adds up what the tracks of a folded group sound like.
    fn sum(&mut self, sc: &Scene, role: TrackRole) {
        if self.sums.get(&role).is_some_and(|s| s.holds(&sc.film, &sc.view)) {
            return;
        }
        let mut sum = self.sums.remove(&role).unwrap_or_default();
        sum.of = Some((sc.film.clone(), sc.view));
        sum.whole = true;
        sum.each.clear();
        sum.each.resize(sc.view.width.ceil() as usize, -1.);
        let film = sc.film.clone();
        let (from, to) = sc.view.range();
        for t in film.tracks(role).into_iter().map(|i| &film.sequence.tracks[i]).filter(|t| !silent(&film.sequence, t)) {
            let clips = Clips::Track(t);
            let mut i = clips.first_after(from);
            while let Some(s) = clips.get(i).filter(|s| s.start < to) {
                let (xa, xb) = (sc.view.at(s.start as f64), sc.view.at(s.end as f64));
                i += 1;
                if xb - xa < 1. {
                    // Of clips that share a pixel the first stands for all.
                    i = i.max(clips.first_after(sc.view.frame(xa.floor() + 1.).floor() as i64));
                }
                let Some(media) = sounds_from(&film.project, s.clip) else { continue };
                if !s.clip.enabled {
                    continue;
                }
                // From the first pixel of the clip as it is drawn to its last, which leaves one to the next clip.
                let at = xa.round();
                let part = ((-at).max(0.), (xb.round() - 1. - at).max(1.).min(sc.view.width - at));
                sum.whole &= self.each(&sc.session, &film, &sc.view, s.clip, media, part, |x, p| {
                    if let Some(v) = sum.each.get_mut((at + x) as usize) {
                        *v = v.max(0.) + p * p;
                    }
                });
            }
        }
        self.sums.insert(role, sum);
    }

    pub fn paint_sum(&mut self, sc: &Scene, l: &Lane, place: Area, window: &mut Window) {
        if !sc.waveforms {
            return;
        }
        let role = l.row.role();
        self.sum(sc, role);
        let (top, tall) = wave_area(l.height);
        let room = area(place.left().into(), f32::from(place.top()) + top, place.size.width.into(), tall);
        let mut runs = Runs::new(room, sc.t.clip_paint(Some(role), sc.look).wave);
        for (x, v) in self.sums[&role].each.iter().enumerate().filter(|(_, v)| **v >= 0.) {
            runs.add(x as f32, v.sqrt(), window);
        }
        runs.end(window);
    }

    /// How loud the clips of a group are at a frame, from 0 to 1, as far as the files are known.
    pub fn level(&mut self, session: &Session, film: &Film, role: TrackRole, frame: i64) -> f32 {
        let all: f32 = film.tracks(role).into_iter().map(|i| self.track_level(session, film, &film.sequence.tracks[i], frame).powi(2)).sum();
        all.sqrt().min(1.)
    }

    pub fn track_level(&mut self, session: &Session, film: &Film, t: &Arc<Track>, frame: i64) -> f32 {
        if silent(&film.sequence, t) {
            return 0.;
        }
        let Some(s) = Clips::Track(t).at(frame).filter(|s| s.clip.enabled) else { return 0. };
        let Some((media, later)) = sounds_from(&film.project, s.clip) else { return 0. };
        let Some(steps) = self.sounds.steps(session, &film.project, media) else { return 0. };
        let at = (s.clip.time_map(film.sequence.settings.rate).at((frame - s.start) as f64) + later) * steps.of.per_second as f64;
        // A little time on both sides, as the eye reads a level.
        let near = steps.of.per_second as f64 * 0.1;
        steps.loudest(at - near, at + near).unwrap_or(0.) * strength(s.clip, film.sequence.settings.rate.fps())((frame - s.start) as f64)
    }
}

/// Columns of a wave. Neighbours of the same height become one rectangle.
struct Runs {
    left: f32,
    mid: f32,
    tall: f32,
    color: Hsla,
    now: Option<(f32, f32, f32)>,
}

impl Runs {
    fn new(room: Area, color: Hsla) -> Self {
        let tall: f32 = room.size.height.into();
        Self { left: room.left().into(), mid: f32::from(room.top()) + tall / 2., tall, color, now: None }
    }

    fn add(&mut self, x: f32, amplitude: f32, window: &mut Window) {
        let h = tall_of(amplitude, self.tall);
        match &mut self.now {
            Some((_, to, tall)) if *tall == h && *to == x => *to = x + 1.,
            _ => {
                self.end(window);
                self.now = Some((x, x + 1., h));
            }
        }
    }

    fn end(&mut self, window: &mut Window) {
        if let Some((from, to, h)) = self.now.take() {
            quad(area(self.left + from, self.mid - h, to - from, h * 2.), self.color, window);
        }
    }
}

/// The line of the volume with its points. It shows while the pointer is over the clip or it is selected, and always
/// when it has points. `chosen` are the frames of the points that are selected.
pub fn volume_line(sc: &Scene, c: &Clip, room: Area, seen: Area, paint: &ClipPaint, held: bool, chosen: &[i64], over: &mut Vec<PaintQuad>) {
    let (left, top, w, tall): (f32, f32, f32, f32) = (room.left().into(), room.top().into(), room.size.width.into(), room.size.height.into());
    let points = c.audio.params.get("volume").is_some_and(|p| !p.keys.is_empty());
    let moves = c.audio.params.get("volume").is_some_and(Param::animated);
    if !(held || moves) || tall < 14. || w <= 40. {
        return;
    }
    let y = |db: f64| (top + volume_place(db) * tall).round();
    let color = if moves { paint.text } else { paint.dim };
    let (from, to) = (f32::from(seen.left()).max(left), f32::from(seen.right()).min(left + w));
    if !moves {
        over.push(fill(area(from, y(volume(c)), (to - from).max(0.), 1.), color));
        return;
    }
    let fps = sc.film.sequence.settings.rate.fps();
    let at = |x: f32| y(volume_at(c, (x - left) as f64 / sc.view.ppf, fps));
    // Steps of one pixel, joined while they are level. A steep part becomes an upright line.
    let (mut x, mut start, mut last) = (from, from, at(from));
    while x < to {
        x += 1.;
        let now = at(x);
        if now != last {
            over.push(fill(area(start, last, x - start, 1.), color));
            over.push(fill(area(x - 1., now.min(last), 1., (now - last).abs() + 1.), color));
            (start, last) = (x, now);
        }
    }
    over.push(fill(area(start, last, (to - start).max(0.), 1.), color));
    if points {
        for (t, db) in volume_points(c) {
            let x = left + (t as f64 * sc.view.ppf) as f32;
            if x >= from - 4. && x <= to + 4. {
                dot((x, y(db) + 0.5), if chosen.contains(&t) { 10. } else { 7. }, sc, over);
            }
        }
    }
}

/// A round handle with a dark rim, so that it stands out from waves and pictures.
pub fn dot((x, y): (f32, f32), size: f32, sc: &Scene, over: &mut Vec<PaintQuad>) {
    for (size, color) in [(size + 2., sc.t.edge), (size, sc.t.hand)] {
        over.push(fill(area(x - size / 2., y - size / 2., size, size), color).corner_radii(px(size / 2.)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone that is as loud all the time.
    struct Tone;

    const LOUD: f32 = 0.5;

    impl vv_engine::audio::SoundSource for Tone {
        fn read(&self, _: &vv_core::model::MediaItem, start: i64, rate: u32, out: &mut [f32]) {
            for (i, s) in out.chunks_exact_mut(2).enumerate() {
                let t = (start + i as i64) as f32 / rate as f32;
                s.fill((t * 1000. * std::f32::consts::TAU).sin() * LOUD);
            }
        }
    }

    #[test]
    fn the_wave_is_drawn_as_the_mixer_plays_it() {
        use crate::timeline::geometry::tests::{file, sample};
        use vv_core::model::{MediaKind, Project};
        let mut s = sample();
        let own = s.tracks[2].clone();
        s.tracks.retain(|t| t.id == own.id);
        let c = Arc::make_mut(&mut Arc::make_mut(&mut s.tracks[0]).clips[0]);
        (c.start, c.duration) = (0, 200);
        let mut volume = Param::from(0.);
        for (t, db) in [(60, 0.), (90, -18.), (120, -18.), (140, 6.)] {
            volume.set_key(t, db.into(), Some(vv_core::Ease::Linear));
        }
        c.audio.params.insert("volume".into(), volume);
        c.audio.params.insert("fade_in".into(), 40.0.into());
        c.audio.params.insert("fade_out".into(), 30.0.into());
        let c = c.clone();
        let (id, rate, samples) = (s.id, s.settings.rate, s.settings.sample_rate);
        let mut p = Project::new("Test");
        p.media.push(Arc::new(file(9, MediaKind::Audio, 500.)));
        p.active_sequence = id;
        p.sequences = vec![Arc::new(s)];
        let mut mixer = vv_engine::audio::Mixer::new(Arc::new(Tone));
        let mut out = vec![0.; (rate.sample(200, samples) * 2) as usize];
        mixer.render(&p, id, 0, &mut out);
        let drawn = strength(&c, rate.fps());
        // In the fade in, at every point and between them, in the fade out.
        for frame in [8, 20, 33, 60, 75, 90, 105, 130, 150, 185] {
            // One turn of the tone on both sides of the frame.
            let (at, turn) = (rate.sample(frame, samples), samples as i64 / 1000);
            let heard = out[((at - turn) * 2) as usize..((at + turn) * 2) as usize].iter().fold(0., |a: f32, b| a.max(b.abs()));
            let wave = LOUD * drawn(frame as f64);
            assert!((heard - wave).abs() < 0.02 * LOUD.max(heard), "frame {frame}: {heard} is heard and {wave} is drawn");
        }
        assert!((drawn(20.) - 0.5).abs() < 0.01, "half of a fade is half as loud");
    }
}
