//! Mixes long parts of a sequence on several threads and hands the sound over in order.

use crate::{Mixer, SoundSource};
use parking_lot::{Condvar, Mutex};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use vv_core::{Id, Project};

/// Seconds that one thread mixes in one go.
const PIECE: i64 = 45;
/// Seconds mixed before a piece and thrown away, so that echoes from before it are heard in it. Effects settle by themselves.
const EARLY: i64 = 3;
/// Pieces lie on this grid, which is the mixer's own.
const GRID: i64 = 512;
/// Frames mixed between two looks at whether to go on.
const BLOCK: usize = 8192;

#[derive(Default)]
struct Row {
    ready: BTreeMap<usize, Option<Vec<f32>>>,
    /// Pieces handed over.
    taken: usize,
    stop: bool,
}

/// Lets the others go on, or end, when one thread is gone.
struct Leaving<'a>(&'a Mutex<Row>, &'a Condvar);

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.lock().stop = true;
        }
        self.1.notify_all();
    }
}

/// Makes `count` pieces on several threads and gives them to `each` in order. `most` says how many threads may work now, so
/// that playback keeps its share. A piece is made by `make`, which gives nothing when the work should end.
/// False when it ended early.
pub fn in_order(count: usize, most: &(dyn Fn() -> usize + Sync), make: &(dyn Fn(usize) -> Option<Vec<f32>> + Sync), each: &mut dyn FnMut(Vec<f32>) -> bool) -> bool {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8).min(count);
    if threads <= 1 || most() <= 1 && count <= 1 {
        return (0..count).all(|i| make(i).is_some_and(&mut *each));
    }
    let (row, changed, next) = (Mutex::new(Row::default()), Condvar::new(), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for n in 0..threads {
            let (row, changed, next) = (&row, &changed, &next);
            let work = move || {
                let _leaving = Leaving(row, changed);
                loop {
                    // Threads over the number allowed now stand aside until the next look.
                    while n > 0 && n >= most() {
                        let mut r = row.lock();
                        if r.stop || next.load(Ordering::Relaxed) >= count {
                            return;
                        }
                        changed.wait_for(&mut r, Duration::from_millis(100));
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    {
                        // Sound that waits to be heard takes memory, so nobody runs far ahead.
                        let mut r = row.lock();
                        while !r.stop && i < count && i > r.taken + threads {
                            changed.wait(&mut r);
                        }
                        if r.stop || i >= count {
                            return;
                        }
                    }
                    let made = make(i);
                    row.lock().ready.insert(i, made);
                    changed.notify_all();
                }
            };
            if std::thread::Builder::new().name(format!("mix-{n}")).spawn_scoped(scope, work).is_err() && n == 0 {
                return (0..count).all(|i| make(i).is_some_and(&mut *each));
            }
        }
        // Also when the listener itself panics.
        let _leaving = Leaving(&row, &changed);
        for i in 0..count {
            let piece = {
                let mut r = row.lock();
                loop {
                    if let Some(p) = r.ready.remove(&i) {
                        r.taken = i;
                        break p;
                    }
                    if r.stop {
                        break None;
                    }
                    changed.wait(&mut r);
                }
            };
            changed.notify_all();
            if !piece.is_some_and(&mut *each) {
                row.lock().stop = true;
                changed.notify_all();
                return false;
            }
        }
        true
    })
}

/// The sound of a sequence from one sample to another, in blocks and in order. `mixer` makes one mixer for each piece and
/// `render` mixes one block with it, or says that the work should end. False when it ended early.
pub fn hear_with(
    project: &Project,
    sequence: Id,
    span: Range<i64>,
    most: &(dyn Fn() -> usize + Sync),
    source: &Arc<dyn SoundSource>,
    render: &(dyn Fn(&mut Mixer, i64, &mut [f32]) -> bool + Sync),
    each: &mut dyn FnMut(&[f32]) -> bool,
) -> bool {
    let Some(s) = project.sequence(sequence) else { return false };
    let rate = s.settings.sample_rate.clamp(8000, 384_000) as i64;
    // A follower without an end remembers the whole film, so such a film is mixed in one go.
    let size = if remembers(project, sequence) { i64::MAX / 4 } else { rate * PIECE / GRID * GRID };
    let first = span.start.div_euclid(GRID) * GRID;
    let count = ((span.end - first).max(0) as u64).div_ceil(size as u64) as usize;
    if count <= 1 {
        let mut mixer = Mixer::new(source.clone());
        let mut buf = vec![0.0; BLOCK * 2];
        let mut at = span.start;
        while at < span.end {
            let n = ((span.end - at) as usize).min(BLOCK);
            if !render(&mut mixer, at, &mut buf[..n * 2]) || !each(&buf[..n * 2]) {
                return false;
            }
            at += n as i64;
        }
        return true;
    }
    let make = |i: usize| {
        let (from, to) = (span.start.max(first + i as i64 * size), span.end.min(first + (i as i64 + 1) * size));
        let mut mixer = Mixer::new(source.clone());
        let mut buf = vec![0.0; BLOCK * 2];
        let mut at = if i == 0 { from } else { (from - (rate * EARLY / GRID + 1) * GRID).max(first) };
        while at < from {
            let n = ((from - at) as usize).min(BLOCK);
            if !render(&mut mixer, at, &mut buf[..n * 2]) {
                return None;
            }
            at += n as i64;
        }
        drop(buf);
        let mut out = vec![0.0; (to - from) as usize * 2];
        for part in out.chunks_mut(BLOCK * 2) {
            if !render(&mut mixer, at, part) {
                return None;
            }
            at += part.len() as i64 / 2;
        }
        Some(out)
    };
    in_order(count, most, &make, &mut |piece| piece.chunks(BLOCK * 2).all(&mut *each))
}

/// Whether something in the film follows the loudness of all that came before it.
fn remembers(project: &Project, sequence: Id) -> bool {
    let on = |list: &[vv_core::Effect]| list.iter().any(|e| e.enabled && e.kind == "loudness" && e.params.get("gain").is_none_or(|g| !g.animated() && g.value.num() == 0.0));
    let Some(s) = project.sequence(sequence) else { return false };
    let nested = s.tracks.iter().flat_map(|t| &t.clips).any(|c| matches!(c.content, vv_core::Content::Sequence { .. } | vv_core::Content::Multicam { .. }));
    let of = |s: &vv_core::Sequence| on(&s.master.effects) || s.tracks.iter().any(|t| on(&t.channel.effects));
    of(s) || nested && project.sequences.iter().any(|s| of(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::MediaItem;

    /// A tone with a beat in it, so that compressors and echoes have work.
    struct Beat;

    impl SoundSource for Beat {
        fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]) {
            for (i, f) in out.chunks_exact_mut(2).enumerate() {
                let t = (start + i as i64) as f64 / rate as f64;
                let hit = (-(t % 0.7) * 6.0).exp();
                let v = ((t * (180.0 + media.id as f64 * 40.0) * std::f64::consts::TAU).sin() * hit * 0.7) as f32;
                (f[0], f[1]) = (v, v * 0.8);
            }
        }
    }

    fn film(seconds: i64, master: &[&str]) -> (Project, Id) {
        use vv_core::{Clip, Content, Effect, MediaInfo, MediaKind, Track, TrackKind};
        let mut p = Project::new("test");
        let fps = p.active().settings.rate.fps();
        let clips: Vec<Arc<Clip>> = (0..seconds / 5)
            .map(|i| {
                let media = 100 + (i % 3) as Id;
                Arc::new(Clip::new(1000 + i as Id, "c", Content::Media { media }, (i as f64 * 5.0 * fps) as i64, (4.8 * fps) as i64))
            })
            .collect();
        for id in 100..103 {
            p.media.push(Arc::new(MediaItem {
                id,
                name: "beat".into(),
                path: "beat".into(),
                kind: MediaKind::Audio,
                info: MediaInfo { duration: 9000.0, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() },
                bin: None,
                tags: vec![],
                rating: 0,
                label: 0,
                proxy: None,
                transcript: None,
                analysis: None,
                credit: None,
                waiting: None,
                input: None,
                offset: 0.0,
                rights: None,
            }));
        }
        let s = Arc::make_mut(&mut p.sequences[0]);
        let mut t = Track::new(900, TrackKind::Audio, "A");
        t.clips = clips;
        s.tracks = vec![Arc::new(t)];
        s.master.effects = master.iter().enumerate().map(|(i, k)| Effect { id: 800 + i as Id, kind: k.to_string(), enabled: true, params: Default::default(), masks: vec![] }).collect();
        let id = s.id;
        (p, id)
    }

    fn sound(p: &Project, id: Id, span: Range<i64>, threads: usize) -> Vec<f32> {
        let source: Arc<dyn SoundSource> = Arc::new(Beat);
        let mut v = vec![];
        let render = |m: &mut Mixer, at: i64, out: &mut [f32]| {
            m.render(p, id, at, out);
            true
        };
        assert!(hear_with(p, id, span, &|| threads, &source, &render, &mut |b| {
            v.extend_from_slice(b);
            true
        }));
        v
    }

    #[test]
    fn a_film_mixed_in_pieces_sounds_like_one_mixed_in_one_go() {
        let (p, id) = film(150, &["compressor", "reverb", "limiter"]);
        let end = 150 * 48000;
        let mut whole = vec![0.0; end * 2];
        let mut m = Mixer::new(Arc::new(Beat));
        for (i, b) in whole.chunks_mut(9000).enumerate() {
            m.render(&p, id, i as i64 * 4500, b);
        }
        let pieces = sound(&p, id, 0..end as i64, 4);
        assert_eq!(pieces.len(), whole.len());
        let rms = |v: &mut dyn Iterator<Item = f32>| (v.map(|x| (x * x) as f64).sum::<f64>() / whole.len() as f64).sqrt();
        let (level, off) = (rms(&mut whole.iter().copied()), rms(&mut whole.iter().zip(&pieces).map(|(a, b)| a - b)));
        assert!(level > 0.02, "{level}");
        assert!(20.0 * (off / level).log10() < -60.0, "{level} {off}");
        let most = whole.iter().zip(&pieces).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(most < 0.003, "{most}");
        // Where a part starts and how many threads work changes nothing.
        assert_eq!(sound(&p, id, 0..end as i64, 1), pieces);
        let (a, b) = (crate::loudness::measure(&whole, 48000), crate::loudness::measure(&pieces, 48000));
        assert!((a.integrated - b.integrated).abs() < 0.01 && (a.true_peak - b.true_peak).abs() < 0.02, "{a:?} {b:?}");
    }

    #[test]
    fn what_follows_the_whole_film_is_mixed_in_one_go() {
        let (p, id) = film(100, &["loudness"]);
        let mut m = Mixer::new(Arc::new(Beat));
        let mut whole = vec![0.0; 100 * 48000 * 2];
        for (i, b) in whole.chunks_mut(8192).enumerate() {
            m.render(&p, id, i as i64 * 4096, b);
        }
        assert!(sound(&p, id, 0..100 * 48000, 4) == whole);
    }

    #[test]
    fn pieces_come_in_order_and_stop_when_told() {
        let go = |count: usize, most: usize, end: usize| {
            let (made, seen) = (AtomicUsize::new(0), Mutex::new(vec![]));
            let ok = in_order(
                count,
                &|| most,
                &|i| {
                    std::thread::sleep(Duration::from_millis(((i * 7) % 5) as u64));
                    made.fetch_add(1, Ordering::Relaxed);
                    (i < end).then(|| vec![i as f32])
                },
                &mut |v| {
                    seen.lock().push(v[0] as usize);
                    true
                },
            );
            (ok, seen.into_inner(), made.into_inner())
        };
        for most in [1, 2, 9] {
            assert_eq!(go(40, most, 99), (true, (0..40).collect(), 40));
        }
        let (ok, seen, made) = go(200, 4, 20);
        assert!(!ok && seen == (0..20).collect::<Vec<_>>() && made < 60, "{made}");
        assert!(go(0, 4, 9).0);
    }
}
