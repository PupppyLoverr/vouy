//! How loud a file or a nested scene is over its time, for every place that draws a wave.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use vv_core::model::{Clip, Content, Multicam, Project, Sequence};
use vv_core::{Id, Param};
use vv_engine::Session;
use vv_engine::media_io::Peaks;

use crate::edits::sounds_from;

/// Values per second in the wave of a nested scene, as many as files have.
const EACH_SECOND: u32 = vv_engine::media::PEAKS_PER_SECOND;
/// Scenes in scenes deeper than this are not looked into. A scene that holds itself ends here.
const DEEPEST: usize = 4;

/// The peaks of one file or scene, and the loudest of every 2, 4, 8 and more of them, so that a pixel never reads more
/// than a few however much time it covers.
#[derive(Clone)]
pub struct Steps {
    pub of: Arc<Peaks>,
    levels: Vec<Vec<f32>>,
}

impl Steps {
    pub fn new(of: Arc<Peaks>) -> Self {
        let mut levels = vec![of.values.iter().map(|p| p[0].abs().max(p[1].abs())).collect::<Vec<f32>>()];
        while levels.last().is_some_and(|l| l.len() > 256) {
            let last = levels.last().expect("there is one");
            levels.push(last.chunks(2).map(|p| p.iter().fold(0., |a: f32, b| a.max(*b))).collect());
        }
        Self { of, levels }
    }

    /// The loudest between two places, which are counted in values.
    pub fn loudest(&self, from: f64, to: f64) -> Option<f32> {
        let (from, to) = (from.max(0.) as usize, (to.ceil().max(0.) as usize).min(self.levels[0].len()));
        if from >= to {
            return None;
        }
        let k = ((to - from).ilog2() as usize).saturating_sub(1).min(self.levels.len() - 1);
        let l = &self.levels[k];
        Some(l[from >> k..=((to - 1) >> k).min(l.len() - 1)].iter().fold(0., |a: f32, b| a.max(*b)))
    }
}

/// What a level in dB does to a sound. Below this the mixer is silent.
fn gain(db: f64) -> f32 {
    if db <= -95.9 { 0. } else { 10_f64.powf(db.min(24.) / 20.) as f32 }
}

/// What a level does at each frame, with every point it has.
fn level(p: Option<&Param>, fps: f64) -> impl Fn(f64) -> f32 + use<'_> {
    let even = p.is_none_or(|p| !p.animated()).then(|| gain(p.map_or(0., |p| p.value.num())));
    move |f| even.unwrap_or_else(|| gain(p.map_or(0., |p| p.at(f, fps).num())))
}

/// How much of the strength of a clip is left at a frame of it: its volume with every point, and its two fades. The
/// same sums as those of the mixer, so the wave is drawn as it is heard.
pub fn strength(c: &Clip, fps: f64) -> impl Fn(f64) -> f32 + use<'_> {
    let volume = level(c.audio.params.get("volume"), fps);
    let long = c.duration as f64;
    let fade = |k: &str| (c.audio.params.get(k).map_or(0, |p| p.value.num() as i64).clamp(0, c.duration)) as f64;
    let (fi, fo) = (fade("fade_in"), fade("fade_out"));
    let rise = |t: f64| (t.clamp(0., 1.) * std::f64::consts::FRAC_PI_2).sin().powi(2) as f32;
    move |f: f64| {
        let mut left = volume(f);
        if f < fi {
            left *= rise(f / fi);
        }
        if f > long - fo {
            left *= rise((long - f) / fo);
        }
        left
    }
}

/// A nested scene as it sounds, and what that was read from.
struct Nested {
    scenes: Vec<Arc<Sequence>>,
    cameras: Vec<Arc<Multicam>>,
    /// Files whose peaks were not there yet.
    missing: Vec<Id>,
    peaks: Arc<Peaks>,
}

/// True when two states of a scene sound the same. An edit elsewhere in the film may copy a scene and its tracks, but not
/// the clips in them, so this is no comparison of clips.
fn sounds_alike(a: &Arc<Sequence>, b: &Arc<Sequence>) -> bool {
    Arc::ptr_eq(a, b)
        || a.settings.rate == b.settings.rate
            && a.master == b.master
            && a.tracks.len() == b.tracks.len()
            && a.tracks.iter().zip(&b.tracks).all(|(a, b)| {
                Arc::ptr_eq(a, b)
                    || (a.kind, a.muted, a.solo) == (b.kind, b.muted, b.solo)
                        && a.channel == b.channel
                        && a.clips.len() == b.clips.len()
                        && a.clips.iter().zip(&b.clips).all(|(a, b)| Arc::ptr_eq(a, b))
            })
}

impl Nested {
    fn holds(&self, p: &Project, there: impl Fn(Id) -> bool) -> bool {
        self.scenes.iter().all(|s| p.sequences.iter().any(|q| q.id == s.id && sounds_alike(s, q)))
            && self.cameras.iter().all(|m| p.multicams.iter().any(|n| Arc::ptr_eq(m, n)))
            && !self.missing.iter().any(|m| there(*m))
    }
}

/// The waves of the files and the nested scenes of a film, by their ids.
#[derive(Default)]
pub struct WaveStore {
    known: HashMap<Id, Steps>,
    nested: HashMap<Id, Nested>,
    /// Files that are over the timeline and not in the project yet.
    guests: HashMap<Id, Arc<Peaks>>,
}

impl WaveStore {
    /// Lets go of everything that belongs to other files.
    pub fn keep(&mut self, there: &HashSet<Id>) {
        self.known.retain(|id, _| there.contains(id));
        self.nested.clear();
    }

    /// Reads nested scenes anew where files have changed.
    pub fn recheck(&mut self) {
        self.nested.clear();
    }

    pub fn take(&mut self, media: Id, peaks: Arc<Peaks>) {
        self.guests.insert(media, peaks);
    }

    pub fn no_guests(&mut self) {
        for (id, _) in self.guests.drain() {
            self.known.remove(&id);
        }
    }

    /// The wave of a file or of a scene, once it is known.
    pub fn steps(&mut self, session: &Session, p: &Project, of: Id) -> Option<&Steps> {
        self.read(&|media| session.peaks(media), p, of, 0)
    }

    fn read(&mut self, files: &dyn Fn(Id) -> Option<Arc<Peaks>>, p: &Project, of: Id, deep: usize) -> Option<&Steps> {
        let peaks = match p.sequences.iter().find(|s| s.id == of) {
            Some(s) => self.scene(files, p, s, deep)?,
            None => files(of).or_else(|| self.guests.get(&of).cloned())?,
        };
        if peaks.values.is_empty() {
            return None;
        }
        let slot = self.known.entry(of).or_insert_with(|| Steps::new(peaks.clone()));
        if !Arc::ptr_eq(&slot.of, &peaks) {
            *slot = Steps::new(peaks);
        }
        Some(slot)
    }

    fn scene(&mut self, files: &dyn Fn(Id) -> Option<Arc<Peaks>>, p: &Project, s: &Arc<Sequence>, deep: usize) -> Option<Arc<Peaks>> {
        if deep >= DEEPEST {
            return None;
        }
        if let Some(n) = self.nested.get(&s.id).filter(|n| n.holds(p, |m| files(m).is_some())) {
            return Some(n.peaks.clone());
        }
        let (mut scenes, mut cameras, mut missing) = (vec![s.clone()], vec![], vec![]);
        let (rate, fps) = (s.settings.rate, s.settings.rate.fps());
        let each = fps / EACH_SECOND as f64;
        // Sounds beside each other add up as their strengths do, squared.
        let mut sum: Vec<f32> = vec![];
        for t in s.audible_tracks() {
            let track = level(t.channel.params.get("volume"), fps);
            for c in t.clips.iter().filter(|c| c.enabled && !c.speed.freeze) {
                if let Content::Multicam { multicam, .. } = c.content {
                    cameras.extend(p.multicams.iter().find(|m| m.id == multicam).cloned());
                }
                let Some((of, later)) = sounds_from(p, c) else { continue };
                let heard = self.read(files, p, of, deep + 1).is_some();
                if let Some(n) = self.nested.get(&of) {
                    scenes.extend(n.scenes.iter().cloned());
                    cameras.extend(n.cameras.iter().cloned());
                    missing.extend(&n.missing);
                } else if files(of).is_none() {
                    // A file that was read and has no sound is not missing.
                    missing.push(of);
                }
                let Some(steps) = self.known.get(&of).filter(|_| heard) else { continue };
                let (map, strength, per) = (c.time_map(rate), strength(c, fps), steps.of.per_second as f64);
                let (from, to) = ((c.start.max(0) as f64 / each) as usize, (c.end().max(0) as f64 / each) as usize);
                if sum.len() < to {
                    sum.resize(to, 0.);
                }
                let place = |f: f64| (map.at(f) + later) * per;
                for (i, v) in sum.iter_mut().enumerate().take(to).skip(from) {
                    let at = i as f64 * each - c.start as f64;
                    let (a, b) = (place(at), place(at + each));
                    if let Some(x) = steps.loudest(a.min(b), a.max(b).max(a.min(b) + 0.01)) {
                        *v += (x * strength(at) * track(i as f64 * each)).powi(2);
                    }
                }
            }
        }
        let master = level(s.master.params.get("volume"), fps);
        let values = sum.iter().enumerate().map(|(i, v)| (v.sqrt() * master(i as f64 * each)).min(1.)).map(|v| [-v, v]).collect();
        let peaks = Arc::new(Peaks { per_second: EACH_SECOND, values });
        self.nested.insert(s.id, Nested { scenes, cameras, missing, peaks: peaks.clone() });
        Some(peaks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::model::{Track, TrackKind};
    use vv_core::value::Ease;
    use vv_core::{Rate, Value};

    #[test]
    fn a_pixel_finds_the_loudest_of_any_stretch() {
        let mut values = vec![[0_f32, 0.]; 5000];
        values[1234] = [-0.8, 0.3];
        values[4999] = [0., 0.5];
        let s = Steps::new(Arc::new(Peaks { per_second: 100, values }));
        assert_eq!(s.loudest(1234., 1235.), Some(0.8));
        assert_eq!(s.loudest(1230., 1240.), Some(0.8));
        assert_eq!(s.loudest(0., 5000.), Some(0.8));
        assert_eq!(s.loudest(4990., 9000.), Some(0.5), "past the end");
        assert_eq!(s.loudest(100., 900.), Some(0.));
        assert_eq!(s.loudest(6000., 9000.), None);
    }

    #[test]
    fn every_stretch_agrees_with_reading_all_of_it_nearly() {
        let values: Vec<[f32; 2]> = (0..3000).map(|i| [0., ((i * 7919) % 1000) as f32 / 1000.]).collect();
        let s = Steps::new(Arc::new(Peaks { per_second: 100, values: values.clone() }));
        for (a, b) in [(3, 5), (10, 90), (500, 1500), (0, 3000), (2990, 3000)] {
            let real = values[a..b].iter().fold(0., |m: f32, v| m.max(v[1]));
            let got = s.loudest(a as f64, b as f64).unwrap();
            // It may look at a few neighbours, never at fewer than all.
            assert!(got >= real && got <= 1., "{a} to {b}: {got} and {real}");
        }
    }

    #[test]
    fn a_wave_is_as_strong_as_the_clip_is_heard() {
        let mut c = Clip::new(1, "A", Content::Null, 0, 100);
        c.audio.params.insert("fade_out".into(), Param::from(20.));
        assert_eq!(strength(&c, 25.)(50.), 1.);
        assert!((strength(&c, 25.)(90.) - 0.5).abs() < 0.01);
        assert!(strength(&c, 25.)(100.) < 0.001);
        let mut p = Param::from(0.);
        p.set_key(0, Value::Num(0.), Some(Ease::Linear));
        p.set_key(50, Value::Num(-20.), Some(Ease::Linear));
        c.audio.params.insert("volume".into(), p);
        assert!((strength(&c, 25.)(50.) - 0.1).abs() < 0.001, "a point pulls the wave down");
        c.audio.params.insert("volume".into(), Param::from(-96.));
        assert_eq!(strength(&c, 25.)(10.), 0.);
    }

    /// A film whose first scene stands nested in the second. The scene has a file from 1 s to 3 s, 20 dB lower.
    fn film() -> (Project, Id) {
        let mut p = Project::new("Film");
        let id = p.active_sequence;
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.settings.rate = Rate::new(25, 1);
        let mut c = Clip::new(100, "Sound", Content::Media { media: 7 }, 25, 50);
        c.audio.params.insert("volume".into(), Param::from(-20.));
        let mut t = Track::new(101, TrackKind::Audio, "Voice");
        t.clips.push(Arc::new(c));
        s.tracks = vec![Arc::new(t)];
        (p, id)
    }

    #[test]
    fn a_nested_scene_shows_what_is_heard_in_it() {
        let (mut p, id) = film();
        let mut all = WaveStore::default();
        let none = |_: Id| None;
        assert!(all.read(&none, &p, id, 0).is_none(), "no wave before its file was read");
        let file = Arc::new(Peaks { per_second: 100, values: vec![[-0.5, 0.5]; 1000] });
        let read = move |m: Id| (m == 7).then(|| file.clone());
        let steps = all.read(&read, &p, id, 0).expect("the file is there now");
        assert_eq!(steps.of.values.len(), 300);
        assert_eq!(steps.loudest(0., 99.), Some(0.));
        assert!((steps.loudest(150., 160.).unwrap() - 0.05).abs() < 1e-4);
        let first = steps.of.clone();
        assert!(Arc::ptr_eq(&first, &all.read(&read, &p, id, 0).unwrap().of), "kept while nothing changes");
        // As an edit of another scene leaves it: the same clips in a copy.
        let mut copy = (*p.sequences[0]).clone();
        copy.tracks = copy.tracks.iter().map(|t| Arc::new((**t).clone())).collect();
        p.sequences[0] = Arc::new(copy);
        assert!(Arc::ptr_eq(&first, &all.read(&read, &p, id, 0).unwrap().of), "kept while only another scene changes");
        let s = Arc::make_mut(&mut p.sequences[0]);
        Arc::make_mut(&mut s.tracks[0]).muted = true;
        assert!(all.read(&read, &p, id, 0).is_none(), "a scene without a sound has no wave");
    }

    #[test]
    fn a_silent_file_is_not_waited_for() {
        let (mut p, id) = film();
        let s = Arc::make_mut(&mut p.sequences[0]);
        Arc::make_mut(&mut s.tracks[0]).clips.push(Arc::new(Clip::new(102, "Silent", Content::Media { media: 8 }, 100, 50)));
        let (file, silent) = (Arc::new(Peaks { per_second: 100, values: vec![[-0.5, 0.5]; 1000] }), Arc::new(Peaks { per_second: 100, values: vec![] }));
        let read = move |m: Id| Some(if m == 7 { file.clone() } else { silent.clone() });
        let mut all = WaveStore::default();
        let first = all.read(&read, &p, id, 0).unwrap().of.clone();
        assert!(Arc::ptr_eq(&first, &all.read(&read, &p, id, 0).unwrap().of), "summed once, not for every picture");
    }

    #[test]
    fn a_scene_that_holds_itself_ends() {
        let (mut p, id) = film();
        let s = Arc::make_mut(&mut p.sequences[0]);
        Arc::make_mut(&mut s.tracks[0]).clips.push(Arc::new(Clip::new(102, "Again", Content::Sequence { sequence: id }, 100, 50)));
        let mut all = WaveStore::default();
        assert!(all.read(&|_| Some(Arc::new(Peaks { per_second: 100, values: vec![[-0.5, 0.5]; 1000] })), &p, id, 0).is_some());
    }
}
