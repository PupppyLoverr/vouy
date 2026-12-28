//! Finds where one shot ends and the next begins, from numbers per picture.

/// What the cut search knows about one picture.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Step {
    /// Difference from the picture before, 0 to 255.
    pub change: f32,
    /// Change of light and colour spread from the picture before, 0 to 1.
    pub palette: f32,
    /// Smallest difference between the picture before and the next few pictures. Small after a flash.
    pub back: f32,
    /// Whether the shapes are still where they were, -1 to 1. Only known when the change is large.
    pub like: f32,
    pub light: f32,
    pub contrast: f32,
    /// How much a blend centred here looks like one picture melting into another, 0 to 1.
    pub melt: f32,
}

/// Smallest change that can be a cut.
const LEAST: f32 = 9.0;
/// How much larger than its neighbours a change must be when the colours stay alike.
const RATIO: f32 = 2.6;

/// How sure picture `i` starts a new shot, or 0. `reach` is the number of pictures around it to compare with.
fn cut(s: &[Step], i: usize, reach: usize) -> f32 {
    let c = s[i].change;
    if c < LEAST || s[i].palette < 0.08 {
        return 0.0;
    }
    let around: Vec<f32> = (i.saturating_sub(reach).max(1)..=(i + reach).min(s.len() - 1)).filter(|j| *j != i).map(|j| s[j].change).collect();
    if around.iter().any(|a| *a > c) {
        return 0.0;
    }
    // The way back after a flash is as large as the flash itself.
    if (i.saturating_sub(reach).max(1)..i).any(|j| s[j].change > c * 0.5 && s[j].back < s[j].change * 0.45) {
        return 0.0;
    }
    let mean = around.iter().sum::<f32>() / around.len().max(1) as f32;
    let ratio = c / (mean + 1.0);
    // Between fast shots every change is large, but the colours only jump at the cut.
    let shift = (i.saturating_sub(reach).max(1)..=(i + reach).min(s.len() - 1)).filter(|j| *j != i).map(|j| s[j].palette).fold(0.0, f32::max);
    let jump = s[i].palette > 0.18 && s[i].palette > shift * 2.0 + 0.04 && ratio > 1.15;
    if ratio < RATIO && !jump || s[i].back < c * 0.45 {
        return 0.0;
    }
    // Shapes stay where they are when only the light changes or the camera is moved by hand. A jump inside a still scene
    // keeps most of them too, but stands out far more.
    let like = s[i].like;
    if like > 0.55 && !(ratio > RATIO && like < 0.7) && !(ratio > 4.5 && like < 0.95) {
        return 0.0;
    }
    (c / 25.0).min(2.0) * ratio.min(8.0) * (0.3 + s[i].palette)
}

/// First pictures of new shots, in order. `fps` is the number of steps per second.
pub(super) fn find(s: &[Step], fps: f32) -> Vec<usize> {
    let n = s.len();
    let least = (fps * 0.4).round().max(2.0) as usize;
    let mut marks: Vec<(usize, f32)> = (1..n).map(|i| (i, cut(s, i, 3))).filter(|m| m.1 > 0.0).collect();

    // Plain pictures, such as black between two scenes. The new shot starts in the middle.
    let plain = |x: &Step| x.contrast < 0.016 && (x.light < 0.06 || x.light > 0.94) || x.light < 0.012;
    let mut i = 0;
    while i < n {
        if !plain(&s[i]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && plain(&s[j]) {
            j += 1;
        }
        if i > 0 && j < n && j - i >= 2 {
            marks.retain(|m| m.0 < i || m.0 > j);
            marks.push(((i + j) / 2, 50.0));
        }
        i = j;
    }

    // Slow blends, where no hard cut was found.
    let wide = (fps * 0.5) as usize;
    let hard: Vec<usize> = marks.iter().map(|m| m.0).collect();
    let mut i = 1;
    while i < n {
        if s[i].melt <= 0.0 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && (i..(j + 3).min(n)).any(|k| k >= j && s[k].melt > 0.0) {
            j += 1;
        }
        let run = &s[i..j];
        let top = run.iter().map(|x| x.melt).fold(0.0, f32::max);
        let sum: f32 = run.iter().map(|x| x.melt).sum();
        if run.len() >= 3 && top > 0.25 {
            let at = i + (run.iter().enumerate().map(|(k, x)| k as f32 * x.melt).sum::<f32>() / sum).round() as usize;
            if hard.iter().all(|h| h.abs_diff(at) > wide) {
                marks.push((at, top));
            }
        }
        i = j.max(i + 1);
    }

    // Of marks that are close together the surest stays.
    marks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<usize> = vec![];
    for (at, _) in marks {
        if at >= least && at + least <= n && kept.iter().all(|k| k.abs_diff(at) >= least) {
            kept.push(at);
        }
    }
    kept.sort_unstable();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm(n: usize) -> Vec<Step> {
        (0..n).map(|i| Step { change: 2.0 + (i % 3) as f32 * 0.4, palette: 0.02, back: 3.0, like: 0.95, light: 0.4, contrast: 0.2, melt: 0.0 }).collect()
    }

    #[test]
    fn finds_cuts_and_ignores_flashes() {
        let mut s = calm(200);
        s[60] = Step { change: 40.0, palette: 0.5, back: 38.0, like: 0.1, ..s[60] };
        // One bright picture: away and back again.
        s[120] = Step { change: 60.0, palette: 0.8, back: 3.0, ..s[120] };
        s[121] = Step { change: 60.0, palette: 0.8, back: 58.0, ..s[121] };
        assert_eq!(find(&s, 25.0), [60]);
    }

    #[test]
    fn a_quick_pan_is_not_a_cut() {
        let mut s = calm(100);
        for x in &mut s[40..60] {
            (x.change, x.back) = (30.0, 30.0);
        }
        assert!(find(&s, 25.0).is_empty());
    }

    #[test]
    fn a_cut_into_fast_movement_is_found() {
        let mut s = calm(100);
        for x in &mut s[51..90] {
            (x.change, x.back, x.palette) = (32.0, 36.0, 0.07);
        }
        s[50] = Step { change: 50.0, palette: 0.4, back: 45.0, like: 0.1, ..s[50] };
        assert_eq!(find(&s, 25.0), [50]);
    }

    #[test]
    fn black_between_scenes_is_one_cut() {
        let mut s = calm(120);
        for (i, x) in s[50..70].iter_mut().enumerate() {
            x.light = 0.4 * (i as f32 - 10.0).abs().max(3.0) / 10.0 - 0.12;
            x.contrast = x.light / 2.0;
        }
        for x in &mut s[57..64] {
            (x.light, x.contrast) = (0.01, 0.0);
        }
        assert_eq!(find(&s, 25.0), [60]);
    }

    #[test]
    fn a_melt_is_one_cut() {
        let mut s = calm(120);
        for (i, x) in s[50..61].iter_mut().enumerate() {
            x.melt = 0.8 - (i as f32 - 5.0).abs() * 0.1;
        }
        assert_eq!(find(&s, 25.0), [55]);
    }
}
