//! Several recordings of one event, brought in step: by their sound, by the time they carry, or not at all. A camera
//! without sound never stops the others. It is marked, so that a person can look at it.

use crate::jobs::{Ask, JobHandle};
use crate::media;
use crate::{JobId, Session};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use vv_core::editor::PERSON;
use vv_core::{Id, MediaItem, MediaKind, Project};

/// Enough to hear how two recordings fit.
const RATE: u32 = 8000;
/// From here on the sound decides.
pub const SURE: f64 = 0.3;
/// Under this the sound says nothing at all.
const GUESS: f64 = 0.1;

/// How a camera was put in step with the first one that has sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepBy {
    /// The others were put in step with this one.
    First,
    Sound,
    /// Its timecode or the time of its recording.
    Clock,
    /// Nothing says where it belongs, so it begins with the first.
    Start,
}

/// Where one recording stands beside the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stand {
    pub media: Id,
    pub name: String,
    /// Seconds from the start of the first recording to the start of this one.
    pub start: f64,
    /// How sure the match is, from 0 to 1.
    pub sure: f64,
    pub by: StepBy,
    /// It has no sound of its own.
    pub silent: bool,
}

impl Stand {
    /// How sure the match by sound was, as the camera clip keeps it. None when the sound did not decide.
    pub fn certain(&self) -> Option<f32> {
        (self.by == StepBy::Sound).then(|| self.sure.clamp(0., 1.) as f32)
    }

    /// What a person should look at, or nothing when the match is good.
    pub fn doubt(&self) -> Option<String> {
        let name = &self.name;
        match self.by {
            StepBy::First => None,
            StepBy::Sound if self.sure >= SURE => None,
            StepBy::Sound => Some(format!("'{name}' may be out of step. Its sound hardly matches the first camera.")),
            StepBy::Clock if self.silent => Some(format!("'{name}' has no sound, so it stands at the time of its recording.")),
            StepBy::Clock => Some(format!("The sound of '{name}' does not match, so it stands at the time of its recording.")),
            StepBy::Start if self.silent => Some(format!("'{name}' has no sound to line up with, so it begins with the first camera.")),
            StepBy::Start => Some(format!("The sound of '{name}' does not match, so it begins with the first camera.")),
        }
    }
}

/// The seconds of each file that line up with the start of a camera clip. It begins where the last camera begins, so that
/// every camera has a picture from there on. `keep` holds one camera of a clip that is there already at its place.
pub fn offsets(stands: &[Stand], keep: Option<(usize, f64)>) -> Vec<f64> {
    let zero = match keep.and_then(|(i, offset)| Some(stands.get(i)?.start + offset)) {
        Some(z) => z,
        None => stands.iter().map(|s| s.start).fold(f64::MIN, f64::max),
    };
    stands.iter().map(|s| zero - s.start).collect()
}

/// The camera whose sound the clip keeps when one of them is silent, so that a cut to that one is not a cut to silence.
pub fn sound_from(stands: &[Stand]) -> Option<usize> {
    stands.iter().any(|s| s.silent).then(|| stands.iter().position(|s| !s.silent)).flatten()
}

/// Seconds since the year 0 of a time such as `2026-03-14T09:26:53+01:00`, and whether it names its zone.
fn moment(text: &str) -> Option<(f64, bool)> {
    let (date, time) = text.split_once(['T', ' '])?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (year, month, day) = (d.next()??, d.next()??, d.next()??);
    let (clock, zone) = match time.find(['Z', '+', '-']) {
        Some(i) => time.split_at(i),
        None => (time, ""),
    };
    let mut c = clock.split(':').map(|x| x.parse::<f64>().ok());
    let seconds = c.next()?? * 3600. + c.next()?? * 60. + c.next().flatten().unwrap_or(0.);
    let away = match zone.strip_prefix(['+', '-']) {
        Some(z) => {
            let z: String = z.chars().filter(char::is_ascii_digit).collect();
            let at = |r: std::ops::Range<usize>| z.get(r).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.);
            (at(0..2) * 3600. + at(2..4) * 60.) * if zone.starts_with('-') { -1. } else { 1. }
        }
        None => 0.,
    };
    // Days of the calendar, with the year beginning in March so that the leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + day;
    Some((days as f64 * 86400. + seconds - away, !zone.is_empty()))
}

/// How long after `a` the recording `b` began, by the times the two files carry. Only when they then share a moment.
fn by_clock(a: &MediaItem, b: &MediaItem) -> Option<f64> {
    let recorded = a.info.recorded.as_deref().and_then(moment).zip(b.info.recorded.as_deref().and_then(moment));
    let recorded = recorded.filter(|(a, b)| a.1 == b.1).map(|(a, b)| b.0 - a.0);
    // Cameras that never had their timecode set all begin at zero.
    let timecode = a.info.start.zip(b.info.start).filter(|(a, b)| a.count != 0 || b.count != 0).map(|(a, b)| b.seconds() - a.seconds());
    let shared = |s: &f64| *s < a.info.duration && -*s < b.info.duration;
    match (timecode, recorded) {
        // A timecode that counts what is on the card says nothing about the time of day.
        (Some(t), Some(r)) if (t - r).abs() > 5. => Some(r),
        (Some(t), _) => Some(t),
        (None, r) => r,
    }
    .filter(shared)
}

/// Where `b` begins beside `a`, and how sure that is. Music that repeats itself fits as well one round earlier or later, so
/// a match there is only a guess, however exact it is.
fn fit(a: &[f32], b: &[f32]) -> (f64, f64) {
    let (shift, sure) = vv_audio::analysis::align(a, b, RATE);
    if sure < GUESS {
        return (shift, sure);
    }
    let at = (shift * RATE as f64).round() as i64;
    let (from, to) = (at.max(0), (at + b.len() as i64).min(a.len() as i64));
    if to <= from {
        return (shift, sure);
    }
    // Ten minutes from the middle say enough of a long recording.
    let much = ((to - from) - 600 * RATE as i64).max(0) / 2;
    let (from, to) = (from + much, to - much);
    let (x, y) = (&a[from as usize..to as usize], &b[(from - at) as usize..(to - at) as usize]);
    let here = alike(x, y, 0);
    // The beginning against what follows shows how far a round is, when there are rounds. A long one shows in half of the sound
    // and a short one also in less.
    let there = [2, 3, 5].map(|n| {
        let first = x.len() / n;
        let (lag, _) = vv_audio::analysis::align(&x[first..], &x[..first], RATE);
        let round = first as i64 + (lag * RATE as f64).round() as i64;
        alike(x, y, round).max(alike(x, y, -round))
    });
    let there = there.into_iter().fold(0., f64::max);
    // Notes of one key are a little alike at every place. Only a place that fits as well as this one is a rival.
    let rival = ((there / here.max(1e-6) - 0.8) / 0.15).clamp(0., 1.);
    (shift, sure.min(1. - 0.8 * rival))
}

/// How alike two sounds are when the first one is taken `lag` samples later. Up to 24 seconds of it are compared, each where it
/// fits best within a few hundredths of a second, because two clocks drift apart.
fn alike(x: &[f32], y: &[f32], lag: i64) -> f64 {
    let (size, reach) = (RATE as i64, RATE as i64 / 25);
    let (from, to) = ((reach - lag).max(0), (y.len() as i64).min(x.len() as i64 - lag - reach) - size);
    if to < from {
        return 0.;
    }
    let count = ((to - from) / size + 1).min(24);
    let fits = |start: i64| {
        let b = &y[start as usize..(start + size) as usize];
        let own: f64 = b.iter().map(|b| (*b as f64).powi(2)).sum();
        let one = |off: i64| {
            let a = &x[(start + off) as usize..(start + off + size) as usize];
            let (ab, aa) = a.iter().zip(b).fold((0f64, 1e-9), |s, (a, b)| (s.0 + *a as f64 * *b as f64, s.1 + (*a as f64).powi(2)));
            ab / (aa * (own + 1e-9)).sqrt()
        };
        (lag - reach..=lag + reach).map(one).fold(0., f64::max)
    };
    (0..count).map(|i| fits(from + (to - from) * i / (count - 1).max(1))).sum::<f64>() / count as f64
}

/// Compares every recording with the first one that has sound.
pub(crate) fn stand(p: &Project, media: &[Id], h: &JobHandle) -> Result<Vec<Stand>, String> {
    let mut items: Vec<Arc<MediaItem>> = vec![];
    for m in media.iter().filter_map(|id| p.media(*id)) {
        if m.kind != MediaKind::Image && !items.iter().any(|x| x.id == m.id) {
            items.push(m.clone());
        }
    }
    if items.len() < 2 {
        return Err("Choose at least two recordings of the same event.".into());
    }
    let first = items.iter().position(|m| m.info.has_audio).unwrap_or(0);
    let parts = items.iter().filter(|m| m.info.has_audio).count().max(1) as f64;
    let read = std::cell::Cell::new(0.);
    let hear = |m: &MediaItem| {
        let told = |x: f64| h.progress((read.get() + x) / parts * 0.95, "Listening to the cameras");
        let s = media::mono(Path::new(&m.path), RATE, &told).map_err(|e| if e == "Cancelled" { e } else { format!("The file of '{}' could not be read. {e}", m.name) });
        read.set(read.get() + 1.);
        s
    };
    // One recording beside the first at a time, because hours of sound are large.
    let base = if items[first].info.has_audio { hear(&items[first])? } else { vec![] };
    let mut out = vec![];
    for (i, m) in items.iter().enumerate() {
        let silent = !m.info.has_audio;
        let (start, sure, by) = if i == first {
            (0., 1., StepBy::First)
        } else {
            let heard = if silent { None } else { Some(fit(&base, &hear(m)?)) };
            match (heard, by_clock(&items[first], m)) {
                (Some((shift, sure)), _) if sure >= SURE => (shift, sure, StepBy::Sound),
                (heard, Some(shift)) => (shift, heard.map_or(0., |h| h.1), StepBy::Clock),
                (Some((shift, sure)), None) if sure >= GUESS => (shift, sure, StepBy::Sound),
                (heard, None) => (0., heard.map_or(0., |h| h.1), StepBy::Start),
            }
        };
        if !h.progress(read.get() / parts * 0.95, "Comparing") {
            return Err("Cancelled".into());
        }
        out.push(Stand { media: m.id, name: m.name.clone(), start, sure, by, silent });
    }
    Ok(out)
}

impl Session {
    /// Finds how recordings of one event lie beside each other, and changes nothing. The result holds "cameras", a list of
    /// [`Stand`]. The window makes a camera clip of it, or puts one in step again.
    pub fn line_up(&self, media: Vec<Id>) -> JobId {
        let p = self.project();
        self.jobs.start(Ask { title: format!("Line up {} cameras", media.len()), kind: "sync", who: PERSON, ..Default::default() }, move |h| Ok(json!({ "cameras": stand(&p, &media, h)? })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: f64, by: StepBy, silent: bool) -> Stand {
        Stand { media: 1, name: "a".into(), start, sure: 1., by, silent }
    }

    #[test]
    fn the_time_of_a_recording_is_read_with_its_zone() {
        let t = |s: &str| moment(s).unwrap();
        assert_eq!(t("2026-03-01T00:00:10Z").0 - t("2026-02-28T23:59:50Z").0, 20.);
        assert_eq!(t("2024-03-01T00:00:00Z").0 - t("2024-02-28T00:00:00Z").0, 2. * 86400.);
        assert_eq!(t("2027-01-01T00:00:00Z").0 - t("2026-12-31T23:59:59.500Z").0, 0.5);
        assert_eq!(t("2026-03-14T10:26:53+01:00").0, t("2026-03-14T09:26:53Z").0);
        assert_eq!(t("2026-03-14T04:26:53-0500").0, t("2026-03-14T09:26:53Z").0);
        assert!(!t("2026-03-14T09:26:53").1 && moment("yesterday").is_none() && moment("2026-03T09").is_none());
    }

    /// Notes of a tune, with a small noise as a microphone adds. `take` changes the noise, `hand` the exact time of each note.
    fn tune(seconds: f64, from: f64, beats: i64, tempo: f64, take: u64, hand: f64, even: bool, drift: f64) -> Vec<f32> {
        let hash = |x: u64| {
            let x = (x ^ (x >> 7) ^ 0x5bd1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            ((x ^ (x >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as f64 / (1u64 << 24) as f64
        };
        (0..(seconds * RATE as f64) as u64)
            .map(|i| {
                let t = from + i as f64 / RATE as f64 * (1. + drift);
                let beat = (t * tempo / 60.).floor();
                let place = (beat as i64).rem_euclid(beats) as u64;
                let since = t - beat * 60. / tempo - hand * hash(beat as u64 * 31 + 5);
                let note = 220. * 2f64.powf((hash(place + 9) * 24.).floor() / 12.);
                let loud = if since < 0. { 0. } else { (-since * 14.).exp() * (0.3 + if even { 0.4 } else { hash(place + 77) }) };
                (loud * 0.5 * ((since * note * std::f64::consts::TAU).sin() + 0.4 * (since * note * 2. * std::f64::consts::TAU).sin()) + 0.01 * (hash(i + take * 1_000_003) - 0.5)) as f32
            })
            .collect()
    }

    #[test]
    fn music_that_repeats_itself_is_a_guess_and_a_tune_that_does_not_is_sure() {
        let whole = |beats: i64, tempo: f64, hand: f64, even: bool, drift: f64| {
            let (a, b) = (tune(40., 0., beats, tempo, 1, hand, even, 0.), tune(30., 5.3, beats, tempo, 2, hand, even, drift));
            (vv_audio::analysis::align(&a, &b, RATE), fit(&a, &b))
        };
        let mut fooled = 0;
        for (beats, tempo) in [(8, 240.), (16, 240.), (32, 240.), (8, 220.), (16, 211.), (32, 233.)] {
            for (even, drift) in [(false, 0.), (true, 0.), (false, 2e-4), (true, 1e-3)] {
                let (plain, now) = whole(beats, tempo, 0., even, drift);
                println!("{beats} beats at {tempo}, even {even}, drift {drift}: {plain:?}, now {now:?}");
                assert!(now.1 < SURE, "{now:?}");
                fooled += (plain.1 > 0.5) as u32;
            }
        }
        assert!(fooled > 0, "the comparison alone would do");
        // Nothing comes back in forty seconds.
        let (plain, now) = whole(9000, 240., 0., false, 2e-5);
        println!("no round: {plain:?}, now {now:?}");
        assert!(now.1 > 0.6 && (now.0 - 5.3).abs() < 0.01, "{now:?}");
        // The same tune again and again, played by hand: the small differences say which round it is.
        let (plain, now) = whole(32, 240., 0.02, false, 2e-5);
        println!("by hand: {plain:?}, now {now:?}");
        assert!(now.1 >= SURE && (now.0 - 5.3).abs() < 0.01, "{now:?}");
    }

    #[test]
    fn a_camera_clip_begins_where_the_last_camera_does_or_stays_where_it_was() {
        let list = [at(0., StepBy::First, false), at(1.5, StepBy::Sound, false), at(-0.5, StepBy::Clock, true)];
        assert_eq!(offsets(&list, None), [1.5, 0., 2.]);
        assert_eq!(offsets(&list, Some((0, 4.))), [4., 2.5, 4.5]);
        assert_eq!((sound_from(&list), sound_from(&list[..2])), (Some(0), None));
    }
}
