//! Hearing sounds that are not in the film: their waveforms, their tempo, and a small player of its own.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, Task};
use parking_lot::Mutex;
use vv_core::Command;
use vv_engine::ai::AssetRequest;
use vv_engine::{Folders, NewProject, Session, library, media_io};

use crate::state::{app, transport};
use crate::ui::{Tone, toast};

/// Points of a waveform that is drawn in a list.
const COLUMNS: usize = 240;

/// What is known about a sound after it was read once.
pub struct Heard {
    pub path: PathBuf,
    /// Lowest and highest value of each part, scaled so that the loudest is 1.
    pub wave: Vec<[f32; 2]>,
    pub seconds: f64,
    pub bpm: Option<f64>,
}

/// A second, empty film that plays one sound. It is made when the first sound is listened to.
#[derive(Default)]
struct Booth {
    session: OnceLock<Arc<Session>>,
    /// The sound that is in it. Held while another one is loaded, so that quick clicks load one after the other.
    loaded: Mutex<Option<String>>,
    /// Goes up with every start and stop. Work for an older turn is given up.
    turn: AtomicUsize,
}

impl Booth {
    fn is(&self, turn: usize) -> bool {
        self.turn.load(Ordering::Relaxed) == turn
    }

    /// Loads a sound if needed and plays it. Returns its length in frames, or nothing when something else was asked for meanwhile.
    fn play(&self, main: &Session, key: &str, h: &Heard, from: f32, turn: usize) -> Result<Option<i64>, String> {
        let mut loaded = self.loaded.lock();
        if !self.is(turn) {
            return Ok(None);
        }
        let p = self.session.get_or_init(|| Session::new(Folders::inside(&main.folders().cache.join("listen"))));
        if loaded.as_deref() != Some(key) {
            *loaded = None;
            p.create(NewProject { name: "Listen".into(), settings: Default::default() });
            let out = p.import("user", &[h.path.clone()], None);
            let media = out.added.first().or(out.existing.first()).copied().ok_or("This sound could not be read.")?;
            let clip =
                Command::AddMediaClip { media, video_track: None, audio_track: None, start: 0, src_in: 0., src_out: None, placement: Default::default() };
            p.apply("user", clip).map_err(|e| e.to_string())?;
            *loaded = Some(key.into());
        }
        if !self.is(turn) {
            return Ok(None);
        }
        let long = p.project().active().duration().max(1);
        p.player().set_volume(main.player().state().volume);
        p.player().seek((from as f64 * long as f64) as i64);
        p.player().play();
        Ok(Some(long))
    }
}

pub struct Ears {
    known: HashMap<String, Option<Arc<Heard>>>,
    /// What the rows on screen still want to know. It is emptied after each sound, and the rows that are still seen ask again.
    waiting: VecDeque<String>,
    /// Sounds that are being read: one for the rows, and one that somebody wants to hear.
    now: Vec<String>,
    /// A sound that plays as soon as it is read, and from where.
    wanted: Option<(String, f32)>,
    booth: Arc<Booth>,
    on: Option<String>,
    /// How far the sound is, from 0 to 1.
    at: f32,
    watch: Option<Task<()>>,
}

struct Shared(Entity<Ears>);
impl Global for Shared {}

pub fn ears(cx: &mut App) -> Entity<Ears> {
    if let Some(e) = cx.try_global::<Shared>() {
        return e.0.clone();
    }
    let e = cx.new(|cx| {
        // The film and a sound on its own are never heard together.
        cx.observe(&transport(cx), |e: &mut Ears, t, cx| {
            if e.on.is_some() && t.read(cx).playing {
                e.stop(cx);
            }
        })
        .detach();
        Ears { known: HashMap::new(), waiting: VecDeque::new(), now: vec![], wanted: None, booth: Arc::default(), on: None, at: 0., watch: None }
    });
    cx.set_global(Shared(e.clone()));
    e
}

/// Brings a sound to a file and reads it. `key` is a library id or the path of an own file.
fn read(session: &Session, key: &str) -> Option<Heard> {
    let (path, bpm) = if let Some(spec) = library::music_spec(key) {
        let m = session.toolbox().asset(&AssetRequest::Music { spec }).ok()?;
        (PathBuf::from(&m.path), m.analysis.as_ref().and_then(|a| a.bpm))
    } else if library::asset(key).is_some() {
        (library::write(key, &session.folders().library()).ok()?, None)
    } else {
        (PathBuf::from(key), None)
    };
    let p = media_io::read_peaks(&path, 200, &|_| true).ok()?;
    Some(Heard { wave: squeeze(&p.values, COLUMNS), seconds: p.values.len() as f64 / p.per_second as f64, path, bpm })
}

/// Fewer columns, each with the lowest and highest value of its part.
fn squeeze(all: &[[f32; 2]], columns: usize) -> Vec<[f32; 2]> {
    let n = columns.min(all.len()).max(1);
    let loud = all.iter().fold(0.02f32, |m, v| m.max(-v[0]).max(v[1]));
    (0..n)
        .map(|i| {
            let part = &all[i * all.len() / n..((i + 1) * all.len() / n).min(all.len())];
            part.iter().fold([0f32; 2], |m, v| [m[0].min(v[0] / loud), m[1].max(v[1] / loud)])
        })
        .collect()
}

impl Ears {
    /// What is known about a sound. The first time it is asked for, it is read in the background.
    pub fn heard(&mut self, key: &str, cx: &mut Context<Self>) -> Option<Arc<Heard>> {
        if let Some(h) = self.known.get(key) {
            return h.clone();
        }
        if !self.busy(key) && !self.waiting.iter().any(|w| w == key) {
            self.waiting.push_back(key.into());
            self.next(cx);
        }
        None
    }

    /// Whether a sound is being read or composed now.
    pub fn busy(&self, key: &str) -> bool {
        self.now.iter().any(|n| n == key)
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        // Music takes seconds to compose, and sounds do not wait for it.
        let slow = |k: &str| library::music_spec(k).is_some();
        for kind in [false, true] {
            if !self.now.iter().any(|k| slow(k) == kind)
                && let Some(i) = self.waiting.iter().position(|k| slow(k) == kind)
                && let Some(key) = self.waiting.remove(i)
            {
                self.read(key, cx);
            }
        }
    }

    fn read(&mut self, key: String, cx: &mut Context<Self>) {
        self.now.push(key.clone());
        let session = app(cx).read(cx).session.clone();
        let name = key.clone();
        let task = cx.background_executor().spawn(async move { read(&session, &name).map(Arc::new) });
        cx.spawn(async move |me, cx| {
            let h = task.await;
            me.update(cx, |e, cx| {
                e.now.retain(|n| *n != key);
                e.waiting.clear();
                e.known.insert(key.clone(), h);
                if let Some((_, from)) = e.wanted.take_if(|w| w.0 == key) {
                    e.play(&key, from, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// How far a sound is that is listened to now.
    pub fn playing(&self, key: &str) -> Option<f32> {
        (self.on.as_deref() == Some(key)).then_some(self.at)
    }

    /// The sound that is listened to, or that is about to be heard.
    pub fn on(&self) -> Option<&String> {
        self.on.as_ref()
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.booth.turn.fetch_add(1, Ordering::Relaxed);
        (self.on, self.watch, self.wanted) = (None, None, None);
        if let Some(p) = self.booth.session.get() {
            p.player().pause();
        }
        cx.notify();
    }

    /// Plays a sound from a part of its length, from 0 to 1.
    pub fn play(&mut self, key: &str, from: f32, cx: &mut Context<Self>) {
        transport(cx).update(cx, |t, cx| {
            if t.playing {
                t.pause(cx)
            }
        });
        self.stop(cx);
        let turn = self.booth.turn.load(Ordering::Relaxed);
        (self.on, self.at) = (Some(key.into()), from);
        let h = match self.known.get(key) {
            Some(Some(h)) => h.clone(),
            Some(None) => {
                self.stop(cx);
                return toast(Tone::Warn, "This sound could not be read.", cx);
            }
            None => {
                self.wanted = Some((key.into(), from));
                if !self.busy(key) {
                    self.read(key.into(), cx);
                }
                return cx.notify();
            }
        };
        let (main, booth, name) = (app(cx).read(cx).session.clone(), self.booth.clone(), key.to_string());
        let load = cx.background_executor().spawn(async move { booth.play(&main, &name, &h, from, turn) });
        self.watch = Some(cx.spawn(async move |me, cx| {
            let long = match load.await {
                Ok(Some(l)) => l,
                Ok(None) => return,
                Err(e) => {
                    me.update(cx, |s, cx| {
                        s.stop(cx);
                        toast(Tone::Warn, e, cx);
                    })
                    .ok();
                    return;
                }
            };
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let more = me.update(cx, |s, cx| {
                    let Some(p) = s.booth.session.get().filter(|_| s.booth.is(turn)) else { return false };
                    let state = p.player().state();
                    s.at = state.frame as f32 / long as f32;
                    if !state.playing || state.frame >= long - 1 {
                        p.player().pause();
                        s.on = None;
                    }
                    cx.notify();
                    s.on.is_some()
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_keeps_its_loudest_moment() {
        let mut all = vec![[-0.1f32, 0.1]; 1000];
        all[500] = [-0.5, 0.25];
        let w = squeeze(&all, 100);
        assert_eq!(w.len(), 100);
        assert!((w[50][0] + 1.).abs() < 1e-6 && (w[50][1] - 0.5).abs() < 1e-6);
        assert!((w[10][1] - 0.2).abs() < 1e-6);
        assert_eq!(squeeze(&[], 10).len(), 1);
    }
}
