//! Decides how the picture moves inside a new frame during one shot. Places are shares of the media picture, 0 to 1.

/// One moment of a shot.
#[derive(Clone, Debug, Default)]
pub(super) struct Sample {
    /// Clip frame.
    pub f: i64,
    pub faces: Vec<[f64; 4]>,
    pub point: [f64; 2],
    /// How clear `point` is.
    pub weight: f64,
}

/// What limits the framing.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    /// Share of the media that is visible across and down when it fills the frame. Above 1 when there is room to spare.
    pub view: [f64; 2],
    /// Part of the media that may be shown, `[x0, y0, x1, y1]`.
    pub part: [f64; 4],
    /// The smallest zoom, at which the whole media is in the frame.
    pub least: f64,
    /// Frame pixels per media width and height at zoom 1.
    pub size: [f64; 2],
    pub fps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Hold,
    Pan,
    Follow,
}

#[derive(Clone, Debug)]
pub(super) struct Framing {
    pub mode: Mode,
    /// 1 fills the frame, less leaves borders.
    pub zoom: f64,
    /// Clip frames with the centre of the view.
    pub keys: Vec<(i64, [f64; 2])>,
    pub faces: usize,
    /// Share of moments with the main face completely in view.
    pub kept: f64,
    /// People who had to be left out because they stand too far apart.
    pub left_out: bool,
    /// How clear the subject was, 0 to 1.
    pub sure: f64,
}

/// Fastest movement, in widths of the media per second.
const SPEED: f64 = 0.15;
/// Keys are left out when the path stays this close without them, in pixels.
const CLOSE: f64 = 3.0;
/// Below this zoom, a border takes more of the frame than it is worth.
const SMALLEST: f64 = 0.4;

/// One face over time, with its place in each sample.
struct Track {
    at: Vec<Option<[f64; 4]>>,
    worth: f64,
}

fn overlap(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (a[2] * a[3] + b[2] * b[3] - w * h) }
}

/// Links faces from moment to moment. Best first.
fn tracks(samples: &[Sample], step: f64) -> Vec<Track> {
    let mut all: Vec<(Track, usize)> = vec![];
    // Faces may be lost for a second.
    let patience = (1.0 / step).ceil() as usize + 1;
    for (i, s) in samples.iter().enumerate() {
        let mut pairs: Vec<(f64, usize, usize)> = vec![];
        for (k, (t, last)) in all.iter().enumerate() {
            let Some(old) = t.at[*last].filter(|_| i - last <= patience) else { continue };
            for (j, f) in s.faces.iter().enumerate() {
                let far = ((f[0] + f[2] / 2.0 - old[0] - old[2] / 2.0) / old[2]).hypot((f[1] + f[3] / 2.0 - old[1] - old[3] / 2.0) / old[3]);
                let size = (f[3] / old[3]).max(old[3] / f[3]);
                if size < 1.8 && (overlap(&old, f) > 0.3 || far < 0.8 + 0.3 * (i - last) as f64) {
                    pairs.push((far + size, k, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut used = vec![false; s.faces.len()];
        for (_, k, j) in pairs {
            if !used[j] && all[k].1 != i {
                used[j] = true;
                all[k].0.at[i] = Some(s.faces[j]);
                all[k].1 = i;
            }
        }
        for (j, f) in s.faces.iter().enumerate().filter(|(j, _)| !used[*j]) {
            let mut at = vec![None; samples.len()];
            at[i] = Some(s.faces[j]);
            all.push((Track { at, worth: f[2] }, i));
        }
    }
    let need = if samples.len() >= 5 { ((0.5 / step).ceil() as usize).clamp(2, samples.len() / 2) } else { 1 };
    let mut out: Vec<Track> = all.into_iter().map(|t| t.0).filter(|t| t.at.iter().flatten().count() >= need).collect();
    for t in &mut out {
        t.worth = t.at.iter().flatten().map(|f| f[3]).sum::<f64>() / samples.len() as f64;
        fill(&mut t.at, patience);
    }
    out.sort_by(|a, b| b.worth.total_cmp(&a.worth));
    out
}

/// Fills short gaps along a line.
fn fill(at: &mut [Option<[f64; 4]>], most: usize) {
    let mut last: Option<usize> = None;
    for i in 0..at.len() {
        let Some(b) = at[i] else { continue };
        if let Some(l) = last.filter(|l| i - l > 1 && i - l <= most) {
            let a = at[l].unwrap();
            for k in l + 1..i {
                let t = (k - l) as f64 / (i - l) as f64;
                at[k] = Some(std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t));
            }
        }
        last = Some(i);
    }
}

/// A face with hair, chin and some air.
fn padded(f: &[f64; 4]) -> [f64; 4] {
    [f[0] - f[2] * 0.3, f[1] - f[3] * 0.4, f[0] + f[2] * 1.3, f[1] + f[3] * 1.3]
}

fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// The value that a share `q` of the numbers stays under.
fn quantile(v: &[f64], q: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(((v.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(0.0)
}

/// Boxes that must be in view, one per sample, for the given faces.
fn needs(list: &[&Track], n: usize) -> Vec<Option<[f64; 4]>> {
    (0..n).map(|i| list.iter().filter_map(|t| t.at[i].as_ref().map(padded)).reduce(join)).collect()
}

/// How much larger than the view the boxes are, for nearly all moments.
fn excess(boxes: &[Option<[f64; 4]>], view: [f64; 2]) -> f64 {
    let v: Vec<f64> = boxes.iter().flatten().map(|b| ((b[2] - b[0]).min(1.0) / view[0]).max((b[3] - b[1]).min(1.0) / view[1])).collect();
    quantile(&v, 0.9)
}

/// Finds the framing for one shot. `samples` are evenly spaced and `span` holds its first and last clip frame.
pub(super) fn frame(samples: &[Sample], span: [i64; 2], room: &Room) -> Framing {
    let step = samples.get(1).map_or(0.2, |s| (s.f - samples[0].f).max(1) as f64 / room.fps);
    let inside = |p: f64, c: usize| p >= room.part[c] - 1e-6 && p <= room.part[c + 2] + 1e-6;
    let samples: Vec<Sample> = samples
        .iter()
        .map(|s| {
            let faces = s.faces.iter().filter(|f| inside(f[0] + f[2] / 2.0, 0) && inside(f[1] + f[3] / 2.0, 1)).copied().collect();
            Sample { faces, ..s.clone() }
        })
        .collect();
    let n = samples.len();
    let mut found = tracks(&samples, step);
    // Faces in less than a tenth of the shot are guests or mistakes. What stands out leads then.
    if (0..n).filter(|i| found.iter().any(|t| t.at[*i].is_some())).count() * 10 < n {
        found.clear();
    }
    // People who are about as large as the first one belong in the picture too.
    let mut cast: Vec<&Track> = found.iter().filter(|t| t.worth > found[0].worth * 0.45).collect();
    let (mut zoom, mut left_out) = (1.0, false);
    if !cast.is_empty() {
        let least = room.least.max(SMALLEST);
        let mut q = excess(&needs(&cast, n), room.view);
        while cast.len() > 1 && q > 1.1 && 1.0 / q < least {
            cast.pop();
            left_out = true;
            q = excess(&needs(&cast, n), room.view);
        }
        // One large face may lose its hair and shoulders. Between people nothing may be lost.
        let loss = if cast.len() > 1 { 1.0 } else { 1.4 };
        if q > loss * 1.08 {
            zoom = (loss / q).max(room.least).min(1.0);
        }
    }
    let boxes = needs(&cast, n);
    let view = room.view.map(|v| v / zoom);

    let mut path = [vec![], vec![]];
    let mut rough = [0.0; 2];
    for c in 0..2 {
        let free = view[c] < 0.999;
        let (low, high) = (room.part[c] + view[c] / 2.0, room.part[c + 2] - view[c] / 2.0);
        let hold = |v: f64| {
            if !free {
                0.5
            } else if low > high {
                ((room.part[c] + room.part[c + 2]) / 2.0).clamp(view[c] / 2.0, 1.0 - view[c] / 2.0)
            } else {
                v.clamp(low, high)
            }
        };
        // Eyes sit above the middle.
        let lift = if c == 1 { 0.06 * view[1].min(1.0) } else { 0.0 };
        let wanted: Vec<(f64, f64)> = samples
            .iter()
            .zip(&boxes)
            .map(|(s, b)| match b {
                Some(b) => (hold((b[c] + b[c + 2]) / 2.0 + lift), 1.0),
                None if cast.is_empty() => (hold(s.point[c]), s.weight.min(1.0) * 0.6),
                None => (0.0, 0.0),
            })
            .collect();
        // Faces may move a little before the view does. A vague subject may move more.
        let wide = quantile(&boxes.iter().flatten().map(|b| b[c + 2] - b[c]).collect::<Vec<_>>(), 0.9);
        let slack = if cast.is_empty() { view[c] * 0.3 } else { ((view[c] - wide) / 2.0).clamp(view[c] * 0.1, view[c] * 0.25) };
        (path[c], rough[c]) = travel(&wanted, slack, step, hold((room.part[c] + room.part[c + 2]) / 2.0));
        path[c].iter_mut().for_each(|v| *v = hold(*v));
    }
    let points: Vec<(i64, [f64; 2])> = samples.iter().enumerate().map(|(i, s)| (s.f, [path[0][i], path[1][i]])).collect();
    let scale = room.size.map(|s| s * zoom);
    let mut keys = thin(&points, scale, CLOSE);
    if let Some(first) = keys.first_mut() {
        first.0 = span[0];
    }
    if keys.len() > 1
        && let Some(last) = keys.last_mut()
    {
        last.0 = span[1].max(last.0);
    }
    let still = keys.iter().all(|k| (0..2).all(|c| ((k.1[c] - keys[0].1[c]) * scale[c]).abs() < CLOSE));
    if still {
        keys.truncate(1);
    }
    let mode = if still {
        Mode::Hold
    } else if keys.len() == 2 && rough.iter().all(|r| *r < 1e-9) {
        Mode::Pan
    } else {
        Mode::Follow
    };
    let main: Vec<bool> = found.first().map_or(vec![], |t| {
        t.at.iter()
            .zip(&points)
            .filter_map(|(f, p)| {
                f.map(|f| {
                    (0..2).all(|c| {
                        view[c] >= 0.999 || f[c].max(0.0) >= p.1[c] - view[c] / 2.0 - 0.005 && (f[c] + f[c + 2]).min(1.0) <= p.1[c] + view[c] / 2.0 + 0.005
                    })
                })
            })
            .collect()
    });
    let kept = if main.is_empty() { 1.0 } else { main.iter().filter(|k| **k).count() as f64 / main.len() as f64 };
    let sure = if found.is_empty() { samples.iter().map(|s| s.weight.min(1.0)).sum::<f64>() / n.max(1) as f64 * 0.7 } else { 0.95 };
    Framing { mode, zoom, keys, faces: cast.len(), kept, left_out, sure }
}

/// The path along one axis: still, a straight line, or a smooth curve. Also says how far it is from a line.
fn travel(wanted: &[(f64, f64)], slack: f64, step: f64, rest: f64) -> (Vec<f64>, f64) {
    let n = wanted.len();
    let clear: Vec<(f64, f64, f64)> = wanted.iter().enumerate().filter(|(_, w)| w.1 > 0.05).map(|(i, w)| (i as f64, w.0, w.1)).collect();
    if clear.is_empty() {
        return (vec![rest; n], 0.0);
    }
    let values: Vec<f64> = clear.iter().map(|c| c.1).collect();
    let middle = (quantile(&values, 0.08) + quantile(&values, 0.92)) / 2.0;
    let typical = quantile(&values, 0.5);
    let near = |f: &dyn Fn(f64) -> f64, by: f64| clear.iter().filter(|c| (c.1 - f(c.0)).abs() <= by).count() as f64 >= clear.len() as f64 * 0.92;
    if near(&|_| typical, slack) {
        return (vec![typical; n], 0.0);
    }
    if near(&|_| middle, slack) {
        return (vec![middle; n], 0.0);
    }
    let w: f64 = clear.iter().map(|c| c.2).sum();
    let (mx, my) = (clear.iter().map(|c| c.0 * c.2).sum::<f64>() / w, clear.iter().map(|c| c.1 * c.2).sum::<f64>() / w);
    let var = clear.iter().map(|c| c.2 * (c.0 - mx).powi(2)).sum::<f64>();
    let slope = if var > 0.0 { clear.iter().map(|c| c.2 * (c.0 - mx) * (c.1 - my)).sum::<f64>() / var } else { 0.0 };
    let line = |i: f64| my + (i - mx) * slope;
    if slope.abs() <= SPEED * step && near(&line, slack * 0.7) {
        return ((0..n).map(|i| line(i as f64)).collect(), 0.0);
    }
    // Someone holding the camera only moves when the subject leaves the middle.
    let calm = slack * 0.4;
    let mut at = clear[0].1;
    let lazy: Vec<(f64, f64)> = wanted
        .iter()
        .map(|w| {
            if w.1 > 0.05 {
                at = at.clamp(w.0 - calm, w.0 + calm);
            }
            (at, w.1.max(0.02))
        })
        .collect();
    let scale = 0.2 / step;
    let smooth = solve(&lazy, 3.0 * scale.powi(2), 120.0 * scale.powi(4));
    (limit(&smooth, SPEED * step), 1.0)
}

/// Minimises distance to the wanted places plus `a` times velocity and `b` times acceleration, both squared.
fn solve(wanted: &[(f64, f64)], a: f64, b: f64) -> Vec<f64> {
    let n = wanted.len();
    // The matrix has two diagonals beside the main one on each side.
    let mut m = vec![[0.0f64; 3]; n];
    let mut x: Vec<f64> = wanted.iter().map(|w| w.0 * w.1).collect();
    for (i, w) in wanted.iter().enumerate() {
        m[i][0] += w.1;
    }
    for i in 1..n {
        m[i - 1][0] += a;
        m[i][0] += a;
        m[i - 1][1] -= a;
    }
    for i in 2..n {
        for (j, p) in [1.0, -2.0, 1.0].into_iter().enumerate() {
            for (k, q) in [1.0, -2.0, 1.0].into_iter().enumerate().skip(j) {
                m[i - 2 + j][k - j] += b * p * q;
            }
        }
    }
    for i in 0..n {
        let d = m[i][0].max(1e-12);
        for j in 1..3.min(n - i) {
            let f = m[i][j] / d;
            for k in j..3 {
                m[i + j][k - j] -= f * m[i][k];
            }
            x[i + j] -= f * x[i];
        }
    }
    for i in (0..n).rev() {
        let later: f64 = (1..3.min(n - i)).map(|j| m[i][j] * x[i + j]).sum();
        x[i] = (x[i] - later) / m[i][0].max(1e-12);
    }
    x
}

/// Slows the path down to `most` per step without lagging behind.
fn limit(v: &[f64], most: f64) -> Vec<f64> {
    let pass = |list: &mut dyn Iterator<Item = &f64>| {
        let mut last: Option<f64> = None;
        list.map(|x| {
            let y = last.map_or(*x, |l| x.clamp(l - most, l + most));
            last = Some(y);
            y
        })
        .collect::<Vec<f64>>()
    };
    let ahead = pass(&mut v.iter());
    let mut back = pass(&mut v.iter().rev());
    back.reverse();
    ahead.iter().zip(&back).map(|(a, b)| (a + b) / 2.0).collect()
}

/// Leaves out keys that a straight line replaces to within `close` pixels.
fn thin(p: &[(i64, [f64; 2])], scale: [f64; 2], close: f64) -> Vec<(i64, [f64; 2])> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; p.len()];
    (keep[0], keep[p.len() - 1]) = (true, true);
    let mut open = vec![(0, p.len() - 1)];
    while let Some((a, b)) = open.pop() {
        let off = |i: usize| {
            let t = (p[i].0 - p[a].0) as f64 / (p[b].0 - p[a].0).max(1) as f64;
            (0..2).map(|c| ((p[a].1[c] + (p[b].1[c] - p[a].1[c]) * t - p[i].1[c]) * scale[c]).abs()).fold(0.0, f64::max)
        };
        let Some((i, far)) = (a + 1..b).map(|i| (i, off(i))).max_by(|x, y| x.1.total_cmp(&y.1)) else { continue };
        if far > close {
            keep[i] = true;
            open.push((a, i));
            open.push((i, b));
        }
    }
    p.iter().zip(keep).filter(|k| k.1).map(|k| *k.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room { view: [0.316, 1.0], part: [0.0, 0.0, 1.0, 1.0], least: 0.316, size: [3413.0, 1920.0], fps: 25.0 };

    fn shot(n: usize, f: impl Fn(f64) -> Vec<[f64; 4]>) -> Vec<Sample> {
        (0..n).map(|i| Sample { f: i as i64 * 5, faces: f(i as f64 / 5.0), point: [0.5, 0.5], weight: 0.0 }).collect()
    }

    fn face(x: f64) -> [f64; 4] {
        [x - 0.05, 0.3, 0.1, 0.2]
    }

    #[test]
    fn holds_on_a_face_that_moves_little() {
        let s = shot(40, |t| vec![face(0.7 + 0.02 * (t * 2.0).sin())]);
        let f = frame(&s, [0, 199], &ROOM);
        assert_eq!((f.mode, f.keys.len(), f.zoom, f.faces), (Mode::Hold, 1, 1.0, 1));
        assert!((f.keys[0].1[0] - 0.7).abs() < 0.03 && f.kept == 1.0, "{f:?}");
    }

    #[test]
    fn pans_with_a_steady_walk() {
        let s = shot(41, |t| vec![face(0.25 + 0.05 * t)]);
        let f = frame(&s, [0, 204], &ROOM);
        assert_eq!((f.mode, f.keys.len()), (Mode::Pan, 2));
        assert!(f.kept > 0.99 && f.keys[1].0 == 204, "{f:?}");
    }

    #[test]
    fn follows_smoothly_and_slowly() {
        // Stands, walks across and stands again. Every third face is missed.
        let place = |t: f64| 0.2 + 0.6 * ((t - 4.0) / 6.0).clamp(0.0, 1.0);
        let s = shot(75, |t| if (t * 5.0).round() as i64 % 3 == 1 { vec![] } else { vec![face(place(t) + 0.004 * (t * 37.0).sin())] });
        let f = frame(&s, [0, 374], &ROOM);
        assert_eq!(f.mode, Mode::Follow);
        assert!(f.kept > 0.97 && f.keys.len() < 30, "{f:?}");
        for k in f.keys.windows(2) {
            let speed = (k[1].1[0] - k[0].1[0]).abs() / ((k[1].0 - k[0].0) as f64 / 25.0);
            assert!(speed < SPEED * 1.05, "{speed}");
        }
    }

    #[test]
    fn makes_room_for_two_people() {
        let f = frame(&shot(20, |_| vec![face(0.35), face(0.6)]), [0, 99], &ROOM);
        assert!(f.zoom < 0.95 && f.zoom > 0.5 && f.faces == 2 && !f.left_out, "{f:?}");
        assert!((f.keys[0].1[0] - 0.475).abs() < 0.03);
        // Too far apart for any useful size.
        let f = frame(&shot(20, |_| vec![[0.05, 0.3, 0.1, 0.22], face(0.92)]), [0, 99], &ROOM);
        assert!(f.zoom == 1.0 && f.faces == 1 && f.left_out && f.keys[0].1[0] < 0.2, "{f:?}");
    }

    #[test]
    fn a_short_visit_does_not_lead() {
        let s = shot(200, |t| if t < 2.0 { vec![face(0.8)] } else { vec![] });
        assert_eq!(frame(&s, [0, 999], &ROOM).faces, 0);
    }

    #[test]
    fn an_empty_shot_keeps_the_middle() {
        let f = frame(&shot(20, |_| vec![]), [0, 99], &ROOM);
        assert_eq!((f.mode, f.keys[0].1), (Mode::Hold, [0.5, 0.5]));
        assert_eq!(frame(&[], [0, 99], &ROOM).keys.len(), 0);
    }

    #[test]
    fn solves_the_band() {
        let w: Vec<(f64, f64)> = (0..30).map(|i| (if i < 15 { 0.0 } else { 1.0 }, 1.0)).collect();
        let x = solve(&w, 0.0, 0.0);
        assert!(x.iter().zip(&w).all(|(a, b)| (a - b.0).abs() < 1e-9));
        let x = solve(&w, 2.0, 10.0);
        // The solution must satisfy the equations: compare the cost with nearby paths.
        let cost = |x: &[f64]| {
            x.iter().zip(&w).map(|(a, b)| (a - b.0).powi(2)).sum::<f64>()
                + 2.0 * x.windows(2).map(|p| (p[1] - p[0]).powi(2)).sum::<f64>()
                + 10.0 * x.windows(3).map(|p| (p[2] - 2.0 * p[1] + p[0]).powi(2)).sum::<f64>()
        };
        for i in 0..30 {
            for d in [-1e-3, 1e-3] {
                let mut y = x.clone();
                y[i] += d;
                assert!(cost(&y) > cost(&x));
            }
        }
    }
}
