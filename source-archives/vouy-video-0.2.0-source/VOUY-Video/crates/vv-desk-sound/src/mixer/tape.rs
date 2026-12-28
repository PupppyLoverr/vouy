//! Listens to one point of the mix while the film plays: what goes into an effect and what comes out of it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use vv_core::edit::Target;
use vv_core::model::{ChannelStrip, MediaItem, Project};
use vv_core::value::Param;
use vv_core::{Id, ops};
use vv_engine::audio::{Mixer, SoundSource};
use vv_engine::media_io::AudioReader;

use super::response;

/// Reads the sound of files for a mix of our own.
#[derive(Default)]
pub struct Files(Mutex<HashMap<(String, u32), Option<AudioReader>>>);

/// Files kept open at once.
const OPEN: usize = 24;

impl SoundSource for Files {
    fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]) {
        out.fill(0.);
        if !media.info.has_audio {
            return;
        }
        let mut open = self.0.lock();
        if open.len() > OPEN {
            open.clear();
        }
        let reader = open.entry((media.path.clone(), rate)).or_insert_with(|| AudioReader::open(Path::new(&media.path), rate).ok());
        if let Some(r) = reader {
            r.read(start, out).ok();
        }
    }
}

/// Where in a chain to listen.
#[derive(Clone, Copy, PartialEq)]
pub enum Spot {
    Before(Id),
    After(Id),
}

fn chain_of(p: &Project, sequence: Id, target: &Target) -> Option<ChannelStrip> {
    let q = p.sequence(sequence)?;
    Some(match target {
        Target::Track { id } => q.track(*id)?.channel.clone(),
        Target::Master { .. } => q.master.clone(),
        Target::ClipAudio { id } => q.find_clip(*id)?.1.audio.clone(),
        Target::Clip { .. } => return None,
    })
}

/// The effects of a strip up to a spot, without volume, pan and fades. What an effect adds to make up for its own cuts is
/// left out, so that the difference between before and after is what it takes away.
fn cut_chain(mut strip: ChannelStrip, spot: Spot) -> ChannelStrip {
    let (id, extra) = match spot {
        Spot::Before(id) => (id, 0),
        Spot::After(id) => (id, 1),
    };
    let at = strip.effects.iter().position(|e| e.id == id).unwrap_or(0);
    strip.effects.truncate(at + extra);
    if extra == 1
        && let Some(e) = strip.effects.last_mut()
    {
        e.enabled = true;
        if matches!(e.kind.as_str(), "compressor" | "multiband") {
            e.params.insert("makeup".into(), Param::from(0.));
        }
    }
    strip.params.clear();
    strip
}

/// A copy of the project in which only that spot can be heard.
pub fn only(p: &Project, sequence: Id, target: &Target, spot: Spot) -> Option<Project> {
    let strip = cut_chain(chain_of(p, sequence, target)?, spot);
    let mut p = p.clone();
    let q = p.sequences.iter_mut().find(|s| s.id == sequence)?;
    let q = Arc::make_mut(q);
    if matches!(target, Target::Master { .. }) {
        q.master = strip;
        return Some(p);
    }
    q.master = ChannelStrip::default();
    let track = match target {
        Target::Track { id } => *id,
        Target::ClipAudio { id } => q.find_clip(*id)?.0.id,
        _ => return None,
    };
    for t in &mut q.tracks {
        // Tracks set aside by solo can still be listened to by ducking.
        let on = t.id == track;
        if !on && !t.solo {
            continue;
        }
        let own = Arc::make_mut(t);
        own.solo = on;
        if !on {
            continue;
        }
        own.muted = false;
        if let Target::ClipAudio { id } = target {
            own.channel = ChannelStrip::default();
            own.clips.retain(|c| c.id == *id);
            own.transitions.clear();
            if let Some(c) = own.clips.first_mut() {
                Arc::make_mut(c).audio = strip.clone();
            }
        } else {
            own.channel = strip.clone();
        }
    }
    Some(p)
}

struct Side {
    project: Project,
    mixer: Mixer,
    /// The last [`response::WINDOW`] samples, as stereo.
    tail: Vec<f32>,
}

impl Side {
    fn new(project: Project, files: &Arc<Files>) -> Side {
        Side { project, mixer: Mixer::new(files.clone()), tail: vec![] }
    }

    fn run(&mut self, sequence: Id, from: i64, to: i64) -> Vec<f32> {
        let mut out = vec![0.; (to - from) as usize * 2];
        self.mixer.render(&self.project, sequence, from, &mut out);
        self.tail.extend_from_slice(&out);
        let extra = self.tail.len().saturating_sub(response::WINDOW * 2);
        self.tail.drain(..extra);
        out
    }

    fn spectrum(&self, rate: f64) -> Vec<f32> {
        let mono: Vec<f32> = self.tail.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
        response::spectrum(&mono, rate, BANDS)
    }
}

pub const BANDS: usize = 120;

/// What was heard around the playhead.
#[derive(Clone)]
pub struct Reading {
    /// Peaks before and after the effect, in dB.
    pub input: f32,
    pub output: f32,
    /// How much the effect takes away, in dB. Never above 0.
    pub cut: f32,
    pub before: Vec<f32>,
    pub after: Vec<f32>,
}

impl Default for Reading {
    /// Silence.
    fn default() -> Self {
        Reading { input: -120., output: -120., cut: 0., before: vec![], after: vec![] }
    }
}

/// Listens before and after one effect.
pub struct Probe {
    files: Arc<Files>,
    pub target: Target,
    pub effect: Id,
    made_from: Option<Arc<Project>>,
    sides: Option<(Side, Side)>,
    /// The sample after the last one heard.
    at: i64,
}

fn peak(s: &[f32]) -> f32 {
    20. * s.iter().fold(1e-6f32, |m, x| m.max(x.abs())).log10()
}

impl Probe {
    pub fn new(target: Target, effect: Id) -> Probe {
        Probe { files: Arc::default(), target, effect, made_from: None, sides: None, at: 0 }
    }

    /// Hears the sound up to `frame`. Blocks for some milliseconds, so it belongs on another thread.
    pub fn hear(&mut self, project: &Arc<Project>, frame: i64) -> Option<Reading> {
        let q = project.active();
        let (sequence, rate) = (q.id, q.settings.sample_rate);
        if self.made_from.as_ref().is_none_or(|p| !Arc::ptr_eq(p, project)) {
            let (a, b) = (only(project, sequence, &self.target, Spot::Before(self.effect))?, only(project, sequence, &self.target, Spot::After(self.effect))?);
            match &mut self.sides {
                Some((x, y)) => (x.project, y.project) = (a, b),
                None => self.sides = Some((Side::new(a, &self.files), Side::new(b, &self.files))),
            }
            self.made_from = Some(project.clone());
        }
        let (before, after) = self.sides.as_mut()?;
        let now = q.settings.rate.sample(frame, rate);
        let window = response::WINDOW as i64;
        let gap = now - self.at;
        let from = if gap > 0 && gap <= window * 2 { self.at } else { (now - window).max(0) };
        if now <= from {
            return None;
        }
        self.at = now;
        let (a, b) = (before.run(sequence, from, now), after.run(sequence, from, now));
        let e = strip_effect(project, sequence, &self.target, self.effect)?;
        let drive = if e.kind == "limiter" { response::number(&e, "gain", frame as f64, q.settings.rate.fps()) as f32 } else { 0. };
        let (input, output) = (peak(&a), peak(&b));
        let cut = if input > -70. { (output - input - drive).clamp(-60., 0.) } else { 0. };
        Some(Reading { input, output, cut, before: before.spectrum(rate as f64), after: after.spectrum(rate as f64) })
    }
}

pub fn strip_effect(p: &Project, sequence: Id, target: &Target, effect: Id) -> Option<vv_core::model::Effect> {
    chain_of(p, sequence, target)?.effects.into_iter().find(|e| e.id == effect)
}

/// Runs commands on a copy of the project, to try something out.
pub fn tried(p: &Project, commands: &[vv_core::Command]) -> Result<Project, String> {
    let mut p = p.clone();
    for c in commands {
        ops::apply(&mut p, c).map_err(|e| e.to_string())?;
    }
    Ok(p)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use vv_core::model::TrackKind;
    use vv_core::{Command, Editor, Placement};

    /// A project with a tone of -6 dB on its first audio track. Returns the track and the clip as well.
    pub fn with_tone(folder: &str) -> (Editor, Id, Id, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("vouy-{folder}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tone.wav");
        let tone: Vec<f32> = (0..48000 * 4).flat_map(|i| [(i as f32 * 440. * std::f32::consts::TAU / 48000.).sin() * 0.5; 2]).collect();
        vv_engine::write_wav(&file, &tone, 2, 48000).unwrap();
        let mut e = Editor::new(Project::new("Test"));
        let media = vv_engine::media::describe(&file).unwrap();
        let media = e.apply(Command::AddMedia { item: Box::new(media) }).unwrap().created[0];
        let track = e.project().active().tracks_of(TrackKind::Audio).next().unwrap().id;
        let o = e
            .apply(Command::AddMediaClip {
                media,
                video_track: None,
                audio_track: Some(track),
                start: 0,
                src_in: 0.,
                src_out: None,
                placement: Placement::Overwrite,
            })
            .unwrap();
        (e, track, o.created[0], dir)
    }

    #[test]
    fn a_probe_reads_what_a_limiter_takes_away() {
        let (mut e, track, _, dir) = with_tone("probe");
        let params = [("ceiling".to_string(), Param::from(-12.))].into();
        let target = Target::Track { id: track };
        let fx = e.apply(Command::AddEffect { target: target.clone(), kind: "limiter".into(), params, index: None }).unwrap().created[0];
        // A fader after the effect must not count.
        e.apply(Command::SetStripParam { target: target.clone(), path: "volume".into(), value: (-30.).into(), frame: None, ease: None }).unwrap();
        let mut p = Probe::new(target, fx);
        let r = p.hear(e.project(), 30).unwrap();
        assert!((r.input + 6.).abs() < 0.3, "{}", r.input);
        assert!((r.cut + 6.).abs() < 0.5, "{}", r.cut);
        let r = p.hear(e.project(), 32).unwrap();
        assert!((r.cut + 6.).abs() < 0.5, "{}", r.cut);
        let top = r.before.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert!((response::hz_at((top as f64 + 0.5) / BANDS as f64) / 440. - 1.).abs() < 0.1);
        std::fs::remove_dir_all(dir).ok();
    }
}
