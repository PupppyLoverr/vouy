//! A few pictures that show everything a file has to show.

use super::describe::descriptor;
use super::look::Look;
use super::{SIZE, small};
use crate::search::cosine;
use crate::{AiError, Progress, Result};
use rayon::prelude::*;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use vv_core::{ColorMode, Shot};
use vv_frame::Frame;
use vv_media::{MediaError, ReadOptions, VideoReader};

/// Shorter shots are flashes that say little, in seconds.
const FLASH: f64 = 0.2;
/// A longer shot may show several things, so it is looked at more than once, in seconds.
const LONG: f64 = 20.0;
/// A stretch that is shorter is looked at picture by picture, a longer one by its key pictures, in seconds.
const SHORT: f64 = 20.0;
/// How alike the descriptors of two shots of the same thing are. Pictures on both sides of a cut rarely pass 0.85.
const ALIKE: f32 = 0.975;

/// A moment that stands for one shot, or for all shots that show the same.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sight {
    /// Seconds of the picture.
    pub at: f64,
    /// The shot it is from.
    pub start: f64,
    pub end: f64,
    /// Other stretches that show the same, in order.
    pub also: Vec<[f64; 2]>,
}

/// Something to look at: a shot, or a part of a long shot or of a file whose shots are not known.
#[derive(Clone, Default)]
struct Piece {
    sight: Sight,
    /// 0 to 1.
    worth: f32,
    print: Vec<f32>,
    look: Option<Arc<Look>>,
    /// The latest picture that was taken in, and where it ends. A shot that moves is followed from one to the next.
    tail: Option<(Arc<Look>, f64)>,
    /// Number of the shot. Parts of a file without known shots have the same.
    shot: usize,
}

impl Piece {
    fn seconds(&self) -> f64 {
        self.sight.end - self.sight.start + self.sight.also.iter().map(|a| a[1] - a[0]).sum::<f64>()
    }

    /// Whether another piece shows the same.
    fn shows(&self, o: &Piece) -> bool {
        let l = cosine(&self.print, &o.print);
        if l >= ALIKE {
            return true;
        }
        if let (Some(a), Some(b)) = (&self.look, &o.look)
            && l > 0.92
            && a.likeness(b) > 0.8
        {
            return true;
        }
        // What follows without a cut may have moved on, but not by much.
        match (&self.tail, &o.look) {
            (Some((t, end)), Some(b)) if self.shot == o.shot && (o.sight.start - end).abs() < 0.05 => {
                t.likeness(b) > 0.5 || cosine(&descriptor(t), &o.print) > 0.965 || stays(t, b) > 0.6
            }
            _ => false,
        }
    }

    /// Takes in another piece that shows the same. The better one gives the picture.
    fn add(&mut self, mut o: Piece) {
        let tail = o.look.clone().map(|l| (l, o.sight.end));
        if o.worth > self.worth + 0.05 {
            std::mem::swap(self, &mut o);
        }
        self.tail = tail;
        let mut all = vec![[self.sight.start, self.sight.end]];
        all.append(&mut self.sight.also);
        all.push([o.sight.start, o.sight.end]);
        all.append(&mut o.sight.also);
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut whole: Vec<[f64; 2]> = vec![];
        for s in all {
            match whole.last_mut() {
                Some(l) if s[0] - l[1] < 0.05 => l[1] = l[1].max(s[1]),
                _ => whole.push(s),
            }
        }
        let own = whole.iter().position(|s| s[0] <= self.sight.at && self.sight.at <= s[1]).unwrap_or(0);
        [self.sight.start, self.sight.end] = whole.remove(own);
        self.sight.also = whole;
    }
}

/// Picks one moment for each different shot, at most `most`, in order of time. `range` is in seconds.
///
/// It only compares what [`super::analyse`] wrote down, so it takes no time. [`overview`] also looks at the pictures.
pub fn sights(shots: &[Shot], range: Option<[f64; 2]>, most: usize) -> Vec<Sight> {
    let mut list = choose(group(pieces(shots, range, false)), most);
    list.sort_by(|a, b| a.sight.at.total_cmp(&b.sight.at));
    list.into_iter().map(|p| p.sight).collect()
}

/// Reads one picture for each different shot of a file, at most `most` and no larger than `size`, in order of time.
///
/// `shots` may be empty when nobody looked at the file yet. Then the stretches are only as exact as the looks at the file are
/// far apart, and in more than 20 seconds of film a shot without a key picture of its own is missed. Pictures that show the same
/// are given once.
pub fn overview(path: &Path, shots: &[Shot], range: Option<[f64; 2]>, most: usize, size: (usize, usize), progress: Progress) -> Result<Vec<(Sight, Arc<Frame>)>> {
    let failed = |e: MediaError| if matches!(e, MediaError::Cancelled) { AiError::Cancelled } else { AiError::Failed(e.to_string()) };
    if most == 0 {
        return Ok(vec![]);
    }
    let mut reader = VideoReader::open(path, ReadOptions::default()).map_err(failed)?;
    if !reader.info().has_video {
        return Err(AiError::Invalid("This file has no picture to look at.".into()));
    }
    let long = reader.info().duration.max(0.0);
    let [from, to] = range.map_or([0.0, long], |r| [r[0].clamp(0.0, long), r[1].clamp(0.0, long)]);
    if to - from <= 0.0 {
        let f = reader.frame(from, Some(size), ColorMode::Rec709).map_err(failed)?;
        return Ok(vec![(Sight { at: from, start: from, end: from, also: vec![] }, f)]);
    }
    let known = pieces(shots, Some([from, to]), true);
    let rough = known.is_empty();
    let list = if rough {
        // Quick looks at key pictures first. The chosen moments are read exactly below.
        let n = (((to - from) / 0.5).ceil() as usize).clamp(1, (most * 4).clamp(12, 96));
        let wide = (to - from) / n as f64;
        let mut looks: Vec<(Sight, Arc<Frame>)> = vec![];
        for i in 0..n {
            if !progress(0.6 * i as f64 / n as f64, "Looking at the file") {
                return Err(AiError::Cancelled);
            }
            let start = from + i as f64 * wide;
            let at = start + wide / 2.0;
            // A damaged place should not hide the rest of the file.
            let f = if to - from <= SHORT { reader.frame(at, Some((SIZE, SIZE)), ColorMode::Rec709) } else { reader.keyframe(at, Some((SIZE, SIZE)), ColorMode::Rec709) };
            let Ok(f) = f else { continue };
            match looks.last_mut() {
                // The same key picture once more. Only the moment right after it is sure to show the same.
                Some((s, last)) if Arc::ptr_eq(last, &f) => s.end = start + wide,
                _ => looks.push((Sight { at, start, end: start + wide, also: vec![] }, f)),
            }
        }
        looks.into_par_iter().map(|(sight, f)| read(sight, &f, 0)).collect()
    } else {
        // Shots that look alike on paper need not be read twice. Some more than asked are read, because some will be dropped.
        choose(group(known), most * 2)
    };
    let mut list = choose(group(list), if rough { most } else { most * 2 });
    list.sort_by(|a, b| a.sight.at.total_cmp(&b.sight.at));
    let mut seen = vec![];
    let n = list.len();
    for (i, p) in list.into_iter().enumerate() {
        if !progress(0.6 + 0.4 * i as f64 / n as f64, "Reading pictures") {
            return Err(AiError::Cancelled);
        }
        if let Ok(f) = reader.frame(p.sight.at, Some(size), ColorMode::Rec709) {
            seen.push((p.sight, p.shot, f));
        }
    }
    let read: Vec<Piece> = seen.par_iter().map(|(s, shot, f)| read(s.clone(), f, *shot)).collect();
    let mut out = choose(group(read), most);
    out.sort_by(|a, b| a.sight.at.total_cmp(&b.sight.at));
    let picture = |s: &Sight| seen.iter().find(|x| x.0.at == s.at).map(|x| x.2.clone());
    let out: Vec<(Sight, Arc<Frame>)> = out.into_iter().filter_map(|p| Some((p.sight.clone(), picture(&p.sight)?))).collect();
    if out.is_empty() { Err(AiError::Failed("No picture of this file could be read.".into())) } else { Ok(out) }
}

/// The shots in a range. `parts` cuts up long ones, for when their pictures are compared afterwards.
fn pieces(shots: &[Shot], range: Option<[f64; 2]>, parts: bool) -> Vec<Piece> {
    let [from, to] = range.unwrap_or([f64::MIN, f64::MAX]);
    let inside = |s: &&Shot| s.end > from && s.start < to;
    let cut = |s: &Shot| (s.start.max(from), s.end.min(to));
    let firm = shots.iter().filter(inside).any(|s| cut(s).1 - cut(s).0 >= FLASH);
    let mut out = vec![];
    for (shot, s) in shots.iter().enumerate().filter(|s| inside(&s.1)) {
        let (a, b) = cut(s);
        if firm && b - a < FLASH {
            continue;
        }
        // Parts only help when something changes in the picture.
        let n = if parts && (s.motion > 0.02 || s.camera != "static") { ((b - a) / LONG).ceil().clamp(1.0, 12.0) as usize } else { 1 };
        let wide = (b - a) / n as f64;
        for i in 0..n {
            let start = a + wide * i as f64;
            // Parts of one shot have the same description, so they are told apart by their pictures only.
            let print = if n == 1 { s.descriptor.clone() } else { vec![] };
            out.push(Piece { sight: Sight { at: start + wide / 2.0, start, end: start + wide, also: vec![] }, worth: s.score, print, shot, ..Default::default() });
        }
    }
    out
}

/// Share of the picture in which nothing happens, black left out. A camera that stands still while cars go by keeps most of it.
fn stays(a: &Look, b: &Look) -> f32 {
    if a.y.len() != b.y.len() {
        return 0.0;
    }
    let (mut same, mut all) = (0u32, 0u32);
    for i in 0..a.y.len() {
        if a.y[i].max(b.y[i]) > 24 {
            all += 1;
            same += u32::from(a.y[i].abs_diff(b.y[i]) < 10 && a.cb[i].abs_diff(b.cb[i]) < 6 && a.cr[i].abs_diff(b.cr[i]) < 6);
        }
    }
    same as f32 / all.max(a.y.len() as u32 / 4) as f32
}

fn read(sight: Sight, f: &Arc<Frame>, shot: usize) -> Piece {
    let l = Arc::new(Look::new(&small(f)));
    let clear = (l.stats.contrast / 0.05).min(1.0) * (l.stats.light / 0.06).min(1.0);
    let tail = Some((l.clone(), sight.end));
    Piece { sight, worth: clear * (0.5 + 0.5 * l.stats.sharpness), print: descriptor(&l), look: Some(l), tail, shot }
}

/// Puts what shows the same together, whether it follows directly or comes back later. The list is in order of time.
fn group(list: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    for p in list {
        // The latest first, so that a shot is followed before it is compared with older ones.
        match out.iter_mut().rev().find(|o| o.shows(&p)) {
            Some(o) => o.add(p),
            None => out.push(p),
        }
    }
    // Black or blank moments are only shown when there is nothing else.
    let clear = out.iter().filter(|p| p.worth >= 0.06).count();
    if clear > 0 {
        out.retain(|p| p.worth >= 0.06);
    }
    out
}

/// Keeps `most` pieces that differ as much as possible, long and good ones first.
fn choose(mut list: Vec<Piece>, most: usize) -> Vec<Piece> {
    if list.len() <= most {
        return list;
    }
    let whole = list.iter().map(|p| p.sight.end).fold(0.0, f64::max) - list.iter().map(|p| p.sight.start).fold(f64::MAX, f64::min);
    let even = whole / list.len() as f64;
    let weight = |p: &Piece| (0.4 + 0.6 * (p.seconds() / even).min(2.0) as f32 / 2.0) * (0.4 + 0.6 * p.worth);
    // How far each is from what was chosen, in looks and in time.
    let mut far: Vec<f32> = vec![1.0; list.len()];
    let mut out: Vec<Piece> = vec![];
    while out.len() < most {
        let best = (0..list.len()).max_by(|a, b| (far[*a] * weight(&list[*a])).total_cmp(&(far[*b] * weight(&list[*b])))).expect("more pieces than wanted");
        let p = list.swap_remove(best);
        far.swap_remove(best);
        for (f, o) in far.iter_mut().zip(&list) {
            let time = ((p.sight.at - o.sight.at).abs() / whole.max(1e-3) * most as f64).min(1.0) as f32;
            // Without descriptions the time has to do.
            let look = if p.print.is_empty() || o.print.is_empty() { 0.5 } else { (1.0 - cosine(&p.print, &o.print)) * 2.0 };
            *f = f.min(look.min(1.0) * 0.8 + time * 0.2);
        }
        out.push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(start: f64, end: f64, look: usize) -> Shot {
        let mut descriptor = vec![0.1; 12];
        descriptor[look] = 1.0;
        Shot { start, end, score: 0.5, descriptor, camera: "static".into(), ..Default::default() }
    }

    #[test]
    fn four_shots_give_four_pictures() {
        // Two people in turns are two pictures, however often it cuts.
        let mut shots = vec![shot(0.0, 1.0, 0), shot(1.0, 9.0, 1), shot(9.0, 11.5, 2), shot(11.5, 30.0, 3)];
        assert_eq!(sights(&shots, None, 12).iter().map(|s| s.at).collect::<Vec<_>>(), [0.5, 5.0, 10.25, 20.75]);
        shots.extend((0..20).map(|i| shot(30.0 + i as f64, 31.0 + i as f64, 4 + i % 2)));
        let all = sights(&shots, None, 12);
        assert_eq!(all.len(), 6);
        assert_eq!((all[4].start, all[4].also.len()), (30.0, 9));
        // Fewer than there are: the long ones, still in order.
        let few = sights(&shots, None, 3);
        assert_eq!(few.len(), 3);
        assert!(few.windows(2).all(|w| w[0].at < w[1].at) && few.iter().any(|s| s.at == 20.75));
        let part = sights(&shots, Some([5.0, 12.0]), 12);
        assert_eq!(part.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), [(5.0, 9.0), (9.0, 11.5), (11.5, 12.0)]);
        assert!(sights(&[], None, 12).is_empty() && sights(&shots, None, 0).is_empty());
    }
}
